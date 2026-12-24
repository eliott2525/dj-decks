# /// script
# requires-python = ">=3.11,<3.14"
# dependencies = ["cadquery==2.8.0"]
# ///
"""Makes the files of the printed mount, and checks them. It stops with an error when something does not fit.

  uv run --with cadquery==2.8.0 build.py                       all files, into out/, and every check
  uv run --with cadquery==2.8.0 build.py --only P5 P6          only the files of these parts, and the check of these files
  uv run --with cadquery==2.8.0 build.py --only player table   only the check that everything fits together. Writes nothing
  uv run --with cadquery==2.8.0 build.py --set seats=24.5,24.6 --out /some/folder

Without --only the work is split in five parts, and two of them run at the same time.
"""
import argparse
import json
import subprocess
import sys
import time
from dataclasses import fields
from pathlib import Path

START = time.time()
HERE = Path(__file__).resolve().parent
FOLDER = {'samples': '1-samples', 'mount': '2-mount', 'test': '3-test'}
SCENES = {'player': 'in the player', 'table': 'on the table'}
JOBS = (['Q1', 'Q2', 'Q3', 'Q4', 'P3', 'P4'], ['P1', 'P2'], ['P5', 'P6', 'P7', 'P8', 'P9', 'P10', 'P11'], ['player', 'table'], ['draw'])
PETG = 1.27e-3  # g for a mm3
# the parts with a fit: between these heights of the file, its width is measured. Here a circle needs many short sides
FITS = {
    'Q1': lambda m: (m.lead - 0.01, m.sample_high - m.lead + 0.01),
    'Q2': lambda m: (2.99, 11 - m.lead + 0.01),
    'Q3': lambda m: (-0.01, m.sample_high + 0.01),
    'P1': lambda m: (m.w.base_top - m.w.lower - m.w.spring - 0.01, m.w.base_top - m.w.lower_end - m.lead + 0.01),
    'P2': lambda m: (m.w.upper - m.w.bearing[2] - m.w.base_top - 0.01, m.w.upper - 0.2 - m.lead - m.w.base_top + 0.01),
    'P3': lambda m: (m.w.lower_end - 0.31 - m.w.sensor_top, m.w.base_low + 0.01 - m.w.sensor_top),
    'P7': lambda m: (m.w.seat - m.w.upper - 0.01, m.w.seat - m.w.lower_end - m.lead + 0.01),
}


def changed(texts):
    """`seats=24.5,24.6` or `half=52`: every number in `Mount` can be set."""
    from mount import Mount
    kinds = {f.name: f.default for f in fields(Mount) if f.name != 'w'}
    out = {}
    for text in texts:
        name, _, value = text.partition('=')
        if name not in kinds: sys.exit(f'{name}: no such size. There is: {", ".join(kinds)}')
        numbers = tuple(float(v) for v in value.split(','))
        out[name] = numbers if isinstance(kinds[name], tuple) else numbers[0]
    return Mount(**out)


def export(m, all_, folder):
    """Writes every file for the printer, reads it back and checks it. Returns the mistakes and one line for each file."""
    import cadquery as cq

    import check
    from mount import file_name, laid
    wrong, rows = [], []
    for p in all_:
        shape, to = laid(p), folder / FOLDER[p.group] / file_name(p)
        to.parent.mkdir(parents=True, exist_ok=True)
        cq.exporters.export(cq.Workplane(obj=shape), str(to), tolerance=0.005, angularTolerance=0.1 if p.id in FITS else 0.3)
        triangles = check.read(to)
        bad, facts = check.printable(to.name, triangles, shape.Volume())
        wrong += bad
        if not shape.isValid(): wrong.append(f'{to.name}: the solid is broken')
        if len(shape.Solids()) != 1: wrong.append(f'{to.name}: it falls into {len(shape.Solids())} pieces')
        if p.id in FITS:
            bad, facts['wide'] = check.wide(to.name, triangles, float(p.fit), *FITS[p.id](m))
            wrong += bad
        rows.append({'file': f'{to.parent.name}/{to.name}', 'id': p.id, 'name': p.name, 'fit': p.fit, 'count': p.count, 'grams': round(shape.Volume() * PETG, 1), **facts})
    return wrong, rows


def model(m, all_):
    """One 3D file for CAD programs: every printed part once, in its place, with its name. The samples lie beside it."""
    import cadquery as cq

    import check
    from mount import screws
    a = cq.Assembly(name='wheel-mount')
    seen = set()
    for p in all_:
        if p.id in seen: continue
        seen.add(p.id)
        beside = {'Q1': (0, 150), 'Q2': (45, 150), 'Q3': (90, 150), 'Q4': (-55, 150)}.get(p.id, (0, 0))
        a.add(check.solid(p.shape), name=f'{p.id} {p.name}{" " + p.fit if p.fit else ""}', loc=cq.Location(cq.Vector(*beside, 0)), color=cq.Color(0.74, 0.7, 0.98))
    for id, (name, screw, nut) in screws(m).items(): a.add(cq.Compound.makeCompound([check.solid(screw), check.solid(nut)]), name=f'{id} {name}', color=cq.Color(0.6, 0.6, 0.65))
    return a


def part(args):
    """The parts of the work that --only asks for, in this process."""
    import check
    from mount import pieces, real_parts
    m, real = changed(args.set), real_parts()
    wrong, facts, rows = [], {}, []
    ids = {n for n in args.only if n not in (*SCENES, 'draw')}
    if ids:
        bad, rows = export(m, pieces(m, real, ids), args.out)
        wrong += bad
    scenes = [n for n in args.only if n in SCENES]
    if scenes or 'draw' in args.only:
        all_ = pieces(m, real, one=True)
        if scenes: wrong += check.rules(m) + check.places(m)
        for n in scenes:
            bad, found = check.scene(m, all_, real, SCENES[n])
            wrong += bad
            facts |= found
        if 'draw' in args.only:
            import draw
            args.out.mkdir(parents=True, exist_ok=True)
            model(m, all_).export(str(args.out / 'mount.step'))
            draw.pictures(m, all_, real, args.out)
    return {'faults': wrong, 'fit': facts, 'files': rows}


def everything(args):
    """All parts of the work, two at a time, each in its own program."""
    waiting, running, found = list(JOBS), [], {'faults': [], 'fit': {}, 'files': []}
    while waiting or running:
        while waiting and len(running) < 2:
            job = waiting.pop(0)
            running.append((job, subprocess.Popen([sys.executable, __file__, '--json', '--out', str(args.out), *(['--set', *args.set] if args.set else []), '--only', *job], stdout=subprocess.PIPE, text=True)))
        job, program = running.pop(0)
        said, _ = program.communicate()
        if program.returncode not in (0, 1) or not said.strip(): sys.exit(f'{" ".join(job)}: stopped with {program.returncode}')
        said = json.loads(said.strip().splitlines()[-1])
        found['faults'] += said['faults']; found['fit'] |= said['fit']; found['files'] += said['files']
        print(f'{" ".join(job)}: {said["seconds"]:.0f} s, {len(said["faults"])} faults', flush=True)
    found['files'].sort(key=lambda r: r['file'])
    import draw
    (args.out / 'check.json').write_text(json.dumps(found, indent=1) + '\n')
    usual = args.out.resolve() == HERE / 'out'
    (HERE if usual else args.out).joinpath('FILES.md').write_text(draw.listing(changed(args.set), found['files'], 'out/' if usual else ''))
    return found


if __name__ == '__main__':
    ask = argparse.ArgumentParser()
    ask.add_argument('--out', type=Path, default=HERE / 'out')
    ask.add_argument('--only', nargs='+', metavar='part')
    ask.add_argument('--set', nargs='*', default=[], metavar='name=number')
    ask.add_argument('--json', action='store_true', help=argparse.SUPPRESS)
    args = ask.parse_args()
    found = part(args) if args.only else everything(args)
    if args.json: print(json.dumps(found | {'seconds': time.time() - START}))
    else:
        for scene, f in found['fit'].items(): print(f'{scene}: {f["pairs"]} pairs, closest {"; ".join(f["closest"])}')
        if found['files']: print(f'{len(found["files"])} files')
        for line in found['faults']: print('✗', line)
        print(f'{len(found["faults"]) or "no"} faults, {time.time() - START:.0f} s')
    sys.exit(1 if found['faults'] else 0)
