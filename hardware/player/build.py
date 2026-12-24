"""Builds one player and writes what other people and other CAD programs need.

  uv run --with cadquery==2.8.0 --with manifold3d==4.0.0 --with reportlab==5.2.0 --python 3.12 hardware/player/build.py
  ... build.py --front 50 --wheel 206 --set browse=20,0.5,17.5 --move K1=0,4 --out somewhere
  ... build.py --only check        one thing only: check, exact, step, views, paper, parts, web (shapes for a drawing in a browser)
"""
import argparse
import json
import subprocess
import sys
import time
from dataclasses import fields
from pathlib import Path

import cadquery as cq

from model import DRAWING, GUESS, HERE, OURS, PHOTO, SHOP, SOUND, Player, Sizes, short, tally

SAY = {OURS: 'ours', DRAWING: 'maker drawing', SHOP: 'shop page', PHOTO: '**measured on a photo**', GUESS: '**guess**'}
GROUPS = {'shell': 'case', 'base': 'base', 'above': 'on the base', 'back': 'back wall', 'screen': 'screen sheet', 'field': 'field sheet', 'wheel': 'wheel', 'cable': 'cables'}


def number(id): return (0 if id[0] == 'C' else 1 if id[0] == 'K' else 2 if id[0] == 'F' else 3 if id[0].isdigit() else 4, id.rstrip('0123456789abion') if not id[0].isdigit() else '', int(''.join(c for c in id if c.isdigit()) or 0), id)


def step(player, file):
    """One STEP file. Every solid carries its number and its name, in one group for each thing that moves together."""
    top = cq.Assembly(name='DJ player')
    for module, name in GROUPS.items():
        group = cq.Assembly(name=name)
        for q in player.parts:
            if q.module == module: group.add(q.shape, name=q.label.replace('/', 'or'), color=cq.Color(*q.colour))
        top.add(group, name=name)
    top.export(str(file), write_pcurves=False)


def back(file):
    """Reads a STEP file again: how many solids, their volume, and the names in it."""
    solids = cq.importers.importStep(str(file)).solids().vals()
    text = Path(file).read_text(errors='replace')
    return len(solids), sum(s.Volume() for s in solids), text


def rows(player, facts):
    """One line for each part number."""
    out = []
    for id, qs in sorted(tally([q for q in player.parts if q.module != 'cable']).items(), key=lambda x: number(x[0])):
        q = qs[0]
        b = (q.shape.moved(player.frame[q.module].inverse) if q.module in player.frame else q.shape).BoundingBox()  # a part of a sheet is measured square to its sheet
        names = {x.name for x in qs}
        tool = facts.get('tools', {}); nut = tool.get(id + 'n')
        out.append({'id': id, 'name': q.name if len(names) == 1 else short(q, 1), 'count': len(qs), 'size': sorted((round(v, 1) for v in (b.xlen, b.ylen, b.zlen)), reverse=True), 'source': q.source, 'note': q.note,
                    'held by': sorted({h for x in qs for h in x.holder if h != 'TAPE'}, key=number),
                    'into': q.screw and sorted({i for x in qs for i in x.screw['into'].split()}, key=number), 'tool': (tool.get(id) or []) + [(w, f'nut: {t}') for w, t in nut or []], 'thread': facts.get('threads', {}).get(id)})
    return out


MEASURE = [  # (part, what to measure on the real one, which holes wait for it)
    ('5', 'its height with and without knobs, its width, its depth with the sockets, how round its corners are', 'the height of the front edge, so **every** wall and side. The window in C2, the two slots and two angle holes in C1'),
    ('9', 'its glass, the places and the depth of its four posts, and the thread in them', 'the window and the four F8 holes in C7, the holes in 12, the length of F9'),
    ('13', 'the body, the narrow front that goes through the sheet, the leads', 'its two holes in C7, the bracket 15 (not drawn yet) and the two F16 holes in C2'),
    ('19', 'one switch in one printed hole of 14.0', 'the trays K11 and K12'),
    ('K13', 'one wide key: a round cap of 40 on a switch and two stabilisers. Does it go down straight when you press the edge?', 'the trays, and the four large key holes in C6. If it fails, the wide keys need another support'),
    ('20', 'its body, the round collar (6.8), the length of its shaft', '20b and the three holes for Browse in C7'),
    ('21', 'the distance of its two threads (120), how deep a screw may go, the way of its lever', 'the slot and the two F7 holes in C6'),
    ('7', 'its round body (24) and its two screw holes', 'four small and two large holes in C2'),
    ('4', 'the plug and the thickness of the power cable', 'its hole in C2 and the clamp 24'),
    ('16', 'nothing to measure yet: the board has no drawing. Only its size is agreed', 'four F12 holes in C1'),
    ('W', 'the finished wheel plate, before its hole is cut', 'the large hole and the four M2 holes in C6'),
    ('C6, C7', 'the real thickness of the 4 mm metal', 'the height of all caps, and the length of F9')]


def parts_page(player, facts, file):
    s = player.s; r = rows(player, facts)
    L = ['# Parts of one player', '', '*Written by `build.py` from the model. Do not change it by hand.*', '',
         f'Front edge {s.front:g} mm, screen {s.screen} inch, wheel {s.wheel:g} mm, sound: {SOUND[s.sound]}. A number never changes and is never used for something else.', '',
         'Numbers 1 to 27 come from [the plan of the inside](../inside/PARTS.md), where you also find the shops and prices. W, A, B, T, S and M are [the wheel](../../prototypes/wheel/PARTS.md). C, K and F are new here.', '']
    def table(title, pick, head, line):
        L.extend(['', f'## {title}', '', '| ' + ' | '.join(head) + ' |', '|' + '---|' * len(head)])
        for x in r:
            if pick(x): L.append('| ' + ' | '.join(str(v) for v in line(x)) + ' |')
    metal = {'C1': 'aluminium 3', 'C2': 'aluminium 3', 'C3': 'aluminium 3', 'C4': 'aluminium 4', 'C5': 'aluminium 4', 'C6': 'aluminium 4', 'C7': 'aluminium 4', 'C8': 'aluminium', 'C9': 'aluminium 15 x 10', 'C10': 'aluminium 10 x 10', 'C11': 'aluminium 10 x 10', 'C12': 'rubber', 'C13': 'aluminium 2'}
    size = lambda x: ' x '.join(f'{v:g}' for v in x['size'])
    table('C, the case', lambda x: x['id'][0] == 'C', ['No', 'Part', 'Pieces', 'Room it takes, mm', 'Made of', 'Touches', 'Open'], lambda x: (x['id'], x['name'], x['count'], size(x), metal.get(x['id'], ''), ', '.join(x['held by']), x['note']))
    table('K, what you touch and what holds it', lambda x: x['id'][0] == 'K', ['No', 'Part', 'Pieces', 'Room it takes, mm', 'Touches', 'Shape from', 'Open'], lambda x: (x['id'], x['name'], x['count'], size(x), ', '.join(x['held by']), SAY[x['source']], x['note']))
    ways = lambda x: '; '.join(f'{t}, {w}' for w, t in x['tool'])
    holds = lambda x: '' if not x['thread'] else f'{x["thread"][1]:g} of thread' if x['thread'][0] == 'thread' else 'nut'
    table('F, screws and spacers', lambda x: x['id'][0] == 'F' and not x['id'].endswith('n'), ['No', 'Part', 'Pieces', 'Holds', 'Goes into', 'Grip, mm', 'Tool', 'Open'], lambda x: (x['id'], x['name'], x['count'], ', '.join(x['held by']), ', '.join(x['into'] or []), holds(x), ways(x), x['note']))
    table('What is bought', lambda x: x['id'][0].isdigit(), ['No', 'Part', 'Pieces', 'Shape from', 'Not known'], lambda x: (x['id'], x['name'], x['count'], SAY[x['source']], x['note']))
    L.extend(['', '## Every placeholder', '', 'A placeholder is a part whose real size nobody has measured. Measure or draw it before metal is cut.', ''])
    for x in r:
        if x['source'] in (GUESS, PHOTO): L.append(f'- **{x["id"]} {x["name"]}**, {SAY[x["source"]].strip("*")}: {x["note"]}')
    L.extend(['', '## Measure before you cut', '', 'Nobody has held one of these parts. Buy or make the part first, measure it, change the number in the model, and build the pages again.', '', '| No | Measure | What waits for it |', '|---|---|---|'])
    L.extend(f'| {a} | {b} | {c} |' for a, b, c in MEASURE)
    Path(file).write_text('\n'.join(L) + '\n')


def options(argv=None):
    a = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    a.add_argument('--front', type=float); a.add_argument('--screen', choices=['7', '9', '10']); a.add_argument('--sound', choices=['card inside', 'card outside', 'small card']); a.add_argument('--wheel', type=float)
    a.add_argument('--move', action='append', default=[], metavar='K1=dx,dy'); a.add_argument('--set', action='append', default=[], metavar='name=value')
    a.add_argument('--out', default=str(HERE / 'out')); a.add_argument('--only', action='append', choices=['check', 'exact', 'step', 'views', 'paper', 'parts', 'web']); a.add_argument('--half', type=int, choices=[0, 1]); a.add_argument('--stamp', default='')
    o = a.parse_args(argv)
    kw = {k: getattr(o, k) for k in ('front', 'screen', 'sound', 'wheel') if getattr(o, k) is not None}
    known = {f.name: f for f in fields(Sizes)}
    for item in o.set:
        k, _, v = item.partition('=')
        if k not in known: a.error(f'there is no size called {k}. There are: {", ".join(known)}')
        old = known[k].default; new = tuple(float(x) for x in v.split(','))
        if isinstance(old, tuple) != (len(new) > 1) or (isinstance(old, tuple) and len(old) != len(new)): a.error(f'{k} is {old}: give as many numbers')
        kw[k] = tuple(type(b)(n) for b, n in zip(old, new)) if isinstance(old, tuple) else new[0]
    kw['move'] = {k: tuple(float(x) for x in v.split(',')) for k, _, v in (m.partition('=') for m in o.move)}
    return o, Sizes(**kw)


def main(argv=None):
    o, sizes = options(argv); out = Path(o.out); out.mkdir(parents=True, exist_ok=True)
    want = set(o.only or ['check', 'step', 'views', 'paper', 'parts']); t = time.time()
    player = Player(sizes, grooves=False)
    print(f'{len(player.parts)} parts, {len(tally(player.parts))} numbers, {time.time() - t:.0f} s'); facts, faults = {}, []
    if 'exact' in want:
        from check import exact
        n, found = exact(player, o.half); print(f'exact solids: {n} pairs compared, {len(found)} faults'); faults += found
    if want & {'check', 'parts'}:
        from check import Checker
        c = Checker(player); faults += c.all(); facts = c.facts
        (out / 'check.json').write_text(json.dumps({'faults': faults, **facts}, indent=1, default=str) + '\n')
        print(f'check: {len(faults)} faults, {time.time() - t:.0f} s')
    for f in faults: print('  ', f)
    if 'parts' in want: parts_page(player, facts, HERE / 'PARTS.md' if out == HERE / 'out' else out / 'PARTS.md')
    if 'step' in want:
        step(player, out / 'player.step'); n, v, text = back(out / 'player.step')
        want_n = sum(len(q.shape.Solids()) for q in player.parts); want_v = sum(s.Volume() for q in player.parts for s in q.shape.Solids())
        missing = [q.label for q in player.parts if q.label.replace('/', 'or') not in text]
        print(f'step: {n} of {want_n} solids, volume {v / want_v:.6f} of the model, {len(missing)} names missing, {(out / "player.step").stat().st_size / 1e6:.1f} MB, {time.time() - t:.0f} s')
        if n != want_n or abs(v / want_v - 1) > 1e-6 or missing: faults.append(f'the STEP file is not the same as the model: {missing[:5]}')
    if 'views' in want:
        import draw
        for name, title, parts, moves, tags, look in draw.views(player):
            hidden = draw.exploded(parts, moves, tags, title, out / f'{name}.svg', look=look)
            hidden = [h for h in hidden if h.split()[0] not in ('F12', 'F15', 'F17')]  # they are in the picture from below
            if hidden: print(f'   {name}: not visible, so without a name: {hidden}')
        print(f'views: {time.time() - t:.0f} s')
    if 'paper' in want:
        import draw
        log = draw.paper(player, out / 'templates-a4.pdf', o.stamp); print(f'paper: {len(log["pages"]) + 1} pages, {time.time() - t:.0f} s')
        m = draw.measure(out / 'templates-a4.pdf', log); off = max(abs(v - 100) for b in m['bars'] for v in b)
        print(f'paper measured: {2 * len(m["bars"])} lines of 100 mm, the worst is {off:.2f} off; {m["holes"]} holes, the worst is {m["worst hole"]:.2f} off')
        if off > 0.15 or m['worst hole'] > 0.2: faults.append('the A4 pages are not at full size')
    if 'web' in want:
        import draw
        n = draw.web(player, out / 'player-web.json'); print(f'web: {n} triangles, {(out / "player-web.json").stat().st_size / 1e6:.2f} MB')
    return 1 if faults else 0


if __name__ == '__main__': sys.exit(main())
