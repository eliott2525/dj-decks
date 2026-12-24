# /// script
# requires-python = ">=3.11,<3.14"
# dependencies = ["cadquery==2.8.0"]
# ///
"""Puts mistakes into the mount on purpose. The check must find every one, or it can't be trusted.

  uv run --with cadquery==2.8.0 test.py            all of them, two groups at a time
  uv run --with cadquery==2.8.0 test.py sizes      only one group: sizes, table, player or files
"""
import subprocess
import sys
import time
from dataclasses import replace
from pathlib import Path

# name: (what is changed, a word that the check must say, the parts that change: only pairs with them are compared)
SIZES = {
    'arms for a wheel that hangs 2 mm further out': (dict(w=dict(mount=13.2)), 'the arms reach'),
    'a screw that is too short for the bar': (dict(bolt=32), 'G5 has only'),
    'nuts of the cup too high for their screws': (dict(grip=5.4), 'G1 has only'),
    'too many shims for the screws of the holder': (dict(shims=(0.4, 0.4, 0.4)), 'G2 has only'),
    'shims that move the chip out of its range': (dict(shims=(0.5, 0.5, 0.5)), 'from the magnet'),
    'a chip that is too near': (dict(w=dict(magnet_gap=1.0)), 'from the magnet'),
    'legs that let the wires touch the table': (dict(leg=(17, 14, 19)), 'left for wires'),
    'a sample made for another bearing': (dict(seats=(22.0, 24.1, 24.2, 24.3, 24.4)), 'far away from its bearing'),
}
SCENES = {
    'table': {
        'a seat smaller than the bearing': (dict(seats=(23.6, 23.7, 23.8, 23.9, 24.0)), 'share', {'P1', 'P2'}),
        'a post that is too high': (dict(post_gap=0.2), 'P11', {'P11', 'P9'}),
        'screw holes that are too narrow': (dict(hole3=2.8), 'share', {'P1', 'P2'}),
        'a ledge too narrow to hold a bearing': (dict(ledge=0.05), 'does not hold', {'P1'}),
        'a cap that lets the screw through': (dict(cap_hole=6.6), 'does not hold G5', {'P8'}),
    },
    'player': {
        'arms that begin too far inside': (dict(arm_in=46.0), 'P5', {'P5'}),
        'nuts of the cup that stick out': (dict(grip=6.6), 'G1n', {'P2', 'G1n'}),
        'a ledge that reaches the inner ring': (dict(ledge=5.0), 'turns', {'P1', 'P2'}),
    },
}


def of(change):
    from mount import Mount
    m = Mount()
    return replace(m, **{k: replace(m.w, **v) if k == 'w' else v for k, v in change.items()})


def group(name):
    """[(name, was it found, what the check said)]"""
    import check
    out = []
    if name == 'sizes':
        for what, (change, word) in SIZES.items():
            m = of(change)
            said = check.rules(m) + check.places(m)
            out.append((what, any(word in s for s in said), said))
    elif name == 'files':
        # files that are broken on purpose, made of a plain box
        import tempfile

        import cadquery as cq
        def file(shape):
            with tempfile.TemporaryDirectory() as d:
                to = Path(d) / 'x.stl'
                cq.exporters.export(shape, str(to))
                return check.read(to), shape.val().Volume()
        good, volume = file(cq.Workplane().box(20, 20, 10, centered=(True, True, False)))
        out.append(('a good box is not called wrong', not check.printable('x', good, volume)[0], []))
        table, tv = file(cq.Workplane().box(4, 4, 10, centered=(True, True, False)).union(cq.Workplane('XY', origin=(0, 0, 10)).box(30, 30, 3, centered=(True, True, False))))
        for what, (triangles, v), word in (('a file with one triangle missing', (good[1:], volume), 'has a hole'), ('a part that floats above the bed', ([tuple((x, y, z + 1) for x, y, z in t) for t in good], volume), 'on the bed'),
                                           ('a part that is too long', ([tuple((x * 14, y, z) for x, y, z in t) for t in good], volume * 14), 'does not fit'), ('a table top without support', (table, tv), 'hangs in the air')):
            said = check.printable('x', triangles, v)[0]
            out.append((what, any(word in s for s in said), said))
        # a ring like Q1: once good, once with too few sides, once with the wrong number in its name
        def seat(across, angle):
            with tempfile.TemporaryDirectory() as d:
                to = Path(d) / 'x.stl'
                cq.exporters.export(cq.Workplane().circle(17).circle(across / 2).extrude(6), str(to), tolerance=0.005, angularTolerance=angle)
                return check.wide('x', check.read(to), 24.2, -0.01, 6.01)[0]
        out.append(('a good seat is not called wrong', not seat(24.2, 0.1), []))
        for what, across, angle in (('a seat with too few sides', 24.2, 0.3), ('a seat of 24.1 in the file for 24.2', 24.1, 0.1), ('a seat that is far too small', 23.0, 0.1)):
            said = seat(across, angle)
            out.append((what, bool(said), said))
    else:
        from mount import pieces, real_parts
        real, full = real_parts(), {'player': 'in the player', 'table': 'on the table'}[name]
        for what, (change, word, parts) in SCENES[name].items():
            m = of(change)
            said = check.scene(m, pieces(m, real, one=True), real, full, most=False, first=parts)[0]
            out.append((what, any(word in s for s in said), said))
        if name == 'table':
            m = of(dict(hole3=2.8))
            said = check.fit(check.scenes(m, pieces(m, real, one=True), real, check.usual(m), sum(m.shims))[full], {'P4'})[0]
            out.append(('shims with holes that are too narrow', any('P4' in s for s in said), said))
    return out


if __name__ == '__main__':
    start = time.time()
    if len(sys.argv) > 1:
        results = [r for name in sys.argv[1:] for r in group(name)]
        for what, found, said in results: print('found ' if found else 'MISSED', what, '|', (said or ['nothing'])[0])
        print(f'{sum(f for _, f, _ in results)} of {len(results)} as expected, {time.time() - start:.0f} s')
        sys.exit(0 if all(f for _, f, _ in results) else 1)
    bad = 0
    for two in (('table', 'player'), ('sizes', 'files')):
        running = [subprocess.Popen([sys.executable, __file__, name]) for name in two]
        bad += sum(p.wait() != 0 for p in running)
    sys.exit(1 if bad else 0)
