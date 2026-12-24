"""The drawings of the printed mount and the list of its files. The outlines come from the solids, so a drawing can't disagree with the files for the printer."""
import importlib.util
import json
from collections import OrderedDict

import check
from mount import WHEEL, screws, usual

# the drawing tools of the wheel: its cut and its sheet of paper. This file has the same name as that one, so it is loaded by its place
_spec = importlib.util.spec_from_file_location('wheel_draw', WHEEL / 'draw.py')
tools = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(tools)
Paper, cut, path = tools.Paper, tools.cut, tools.path

FILL = {'print': '#bdb2fb', 'test': '#e3dffd', 'bought': '#ffffff', 'screw': '#b9b6c4', 'chip': '#ff8a5c', 'sheet': '#8f8c9c'}
INK = '#241a40'
CHIP = {'S3'}


def kind(id, group):
    if id in CHIP: return 'chip'
    if id == 'C6': return 'sheet'
    if id[0] == 'G' or id in ('S5', 'M2'): return 'screw'
    if id[0] == 'P': return 'test' if group.get(id) == 'test' else 'print'
    return 'bought'


def outlines(m, all_, real):
    """The cut at 45 degrees, through an arm or a leg and all its screws. { 'table': [(id, kind, loops)], 'player': [...] }. The table stands on the left, the player on the right."""
    group = {p.id: p.group for p in all_}
    out = {}
    for name, scene, angle, side in (('table', 'on the table', 225, -1), ('player', 'in the player', 45, 1)):
        parts = check.scenes(m, all_, real, usual(m))[scene]
        rows = []
        for id, (shape, _) in parts.items():
            if id in ('way of the bar', 'P11') or id[0] in 'WT': continue
            for loops in cut(shape, angle, side): rows.append((id, kind(id, group), loops))
        out[name] = rows
    return out


def section(m, shapes):
    """The mount cut through the middle and two corners: on the table to the left, in the player to the right."""
    w, k = m.w, 1.12
    P = Paper(297, 136)
    X, Y = (lambda x: 148.5 + x * k), (lambda z: 65 - z * k)
    P.add(f'<clipPath id="part"><rect x="10" y="24" width="277" height="90"/></clipPath>')  # the front sheet goes on to the right
    for side in ('table', 'player'):
        for id, what, loops in shapes[side]: P.add(f'<path d="{path(loops, X, Y)}" fill="{FILL[what]}" stroke="{INK}" stroke-width="0.2" stroke-linejoin="round" fill-rule="evenodd" clip-path="url(#part)"/>')
    P.line(X(-96), Y(m.table), X(-40), Y(m.table), 0.4)
    P.text(X(-96), Y(m.table) + 4, 'table', 2.8)
    P.line(X(0), Y(20), X(0), Y(m.table) + 2, 0.13, '6 1.2 1 1.2')
    P.text(10, 10, 'The printed mount, cut through the middle and two of its corners', 5, bold=True)
    P.text(287, 10, 'Drawn from mount.py. Nothing here was printed.', 2.7, 'end')
    P.text(X(-60), 21, 'On the table, with the printed test axle', 3.4, 'middle', True)
    P.text(X(60), 21, 'In the player, with the real axle', 3.4, 'middle', True)
    # part number and words: the place of the dot, then the place of the words. No two lines cross
    left = [(-6, 10, 128, 33, 'P9 test bar'), (-27, 1.3, 107, 40, 'P7 test axle'), (-29, -5, 98, 47, 'P2 cup with the upper seat'), (-41, -11, 88, 54, 'P1 plate with the lower seat'),
            (-64, -30, 68, 92, 'P6 leg'), (-23.8, -21, 112, 116, 'P3 holder of the angle chip'), (-3.6, w.axle_low + 0.7, 131, 122, 'P8 end cap')]
    right = [(4, 2.5, 163, 33, 'A1 turned axle'), (10, -4.5, 180, 40, '2 bearings 61901'), (80, -8, 232, 98, 'P5 arm'), (57, -6, 204, 50, 'G3 screws M3 x 10'), (104, -1.5, 246, 47, 'C6 front sheet of the player'),
             (105, -14, 256, 92, 'G4 screw M4 x 14, as M2'), (20.5, -20, 184, 104, 'G2 screws M3 x 16'), (11, w.lower + 0.8, 176, 113, 'B2 wave spring'), (1.7, w.chip_top - 0.6, 163, 122, 'S3 angle chip')]
    for x, z, tx, ty, words in left: P.point(X(x), Y(z), tx, ty, words, right=False)
    for x, z, tx, ty, words in right: P.point(X(x), Y(z), tx, ty, words)
    for x, what, words in ((10, 'print', 'printed, for the player too'), (62, 'test', 'printed, only for the test'), (112, 'bought', 'bought or turned'), (148, 'screw', 'screws and nuts'), (184, 'chip', 'angle chip'), (212, 'sheet', 'sheet of the player')):
        P.add(f'<rect x="{x}" y="128.4" width="4" height="3" fill="{FILL[what]}" stroke="{INK}" stroke-width="0.2"/>'); P.text(x + 5.5, 131, words, 2.7)
    return P.svg()


def measure(m):
    """How to measure the wobble and the distance to the chip. Not to scale: the free spaces would be too small to see."""
    w = m.w
    P = Paper(297, 118)
    thing = lambda x, y, wide, high, fill=FILL['print']: P.add(f'<rect x="{x}" y="{y}" width="{wide}" height="{high}" fill="{fill}" stroke="{INK}" stroke-width="0.25"/>')
    P.text(10, 10, 'Measure the wobble', 5, bold=True)
    P.line(12, 92, 150, 92, 0.4); P.text(140, 97, 'table', 2.8)
    for x in (48, 108): thing(x, 60, 9, 32, FILL['test'])
    thing(44, 52, 77, 8); thing(66, 40, 33, 12); thing(60, 34, 45, 4, FILL['test']); thing(20, 24, 125, 10, FILL['test']); thing(24, 40, 9, 50, FILL['test'])
    for y in (90.4, 91.2): P.line(22, y, 35, y, 0.35, color='#ff8a5c')
    P.point(28.5, 37, 14, 60, ''); P.line(14, 60, 14, 101, 0.15)
    P.text(14, 105, 'count the strips of paper that fit between the post P11 and the bar P9', 2.8)
    P.point(33, 90.8, 39, 97, 'paper under the post')
    P.line(28.5, 14, 28.5, 23, 0.4); P.head(28.5, 23.4, 90, 2.4); P.text(31.5, 19, 'the weight goes here first', 2.8)
    P.line(138, 14, 138, 23, 0.4); P.head(138, 23.4, 90, 2.4); P.text(135, 19, 'then here', 2.8, 'end')
    P.text(172, 10, 'Measure the distance to the chip', 5, bold=True)
    # both are measured from the top of the same ruler, so its thickness falls out. The mount lies upside down, the holder with its open side up
    ruler = lambda y: thing(176, y, 50, 2.5, '#ffffff')
    ruler(22); thing(196, 24.5, 10, 6, FILL['test']); thing(192, 30.5, 18, 12); thing(178, 42.5, 46, 7)
    P.upright(22, 42.5, 231, f'A, about {w.base_low - w.axle_low:.1f} and the ruler', 226, 224)
    P.text(201, 55, 'the plate P1 upside down, the cap P8 on the axle', 2.8, 'middle')
    ruler(66); thing(178, 68.5, 5, 26); thing(219, 68.5, 5, 26); thing(183, 90.5, 36, 4, FILL['test']); thing(197, 86.5, 8, 4, FILL['chip'])
    P.upright(66, 86.5, 231, f'B, about {w.base_low - w.chip_top:.1f} and the ruler', 226, 205)
    P.text(201, 100, 'the holder P3 with its board and the chip', 2.8, 'middle')
    near = w.sensor_top + w.cup_floor - w.chip_top + check.FREE
    P.text(172, 110, f'distance = B - A + shims.  Drawn: {w.magnet_gap:g}.  Keep it between {near + 0.049:.1f} and {w.magnet_gap + sum(m.shims):.1f}', 3.2, bold=True)
    return P.svg()


def listing(m, rows, to='out/'):
    """FILES.md: what to print, how large it is, and what else is needed. `to`: where the files are, seen from the list."""
    out = ['# Files to print', '', 'Made by `build.py`. Don’t change this file by hand. All lengths in mm.', '',
           f'Weights are for solid plastic (PETG), so a real print is lighter. Everything fits on a bed of {check.BED} x {check.BED}, and nothing needs support. The widest place that the printer has to bridge is {max(r["ceiling"] for r in rows)} mm.', '']
    for folder, title, words in (('1-samples', 'First: the samples', 'Print one of each. Notches tell them apart: one notch is the smallest number.'), ('2-mount', 'The mount', 'Of P1, P2 and P3 you print one, with the number that your samples gave you.'), ('3-test', 'Only for the test', 'Not used in the player. Of P7 you print one.')):
        out += [f'## {title}', '', words, '', '| Part | What | Numbers to choose from | How many | Size as printed | Grams each |', '|---|---|---|---|---|---|']
        by = OrderedDict()
        for r in rows:
            if r['file'].startswith(folder): by.setdefault(r['id'], []).append(r)
        for id, group in sorted(by.items(), key=lambda g: (g[0][0], int(g[0][1:]))):
            g = group[0]
            link = ', '.join(f'[{r["fit"] or "file"}]({to}{r["file"]})' for r in group)
            many = 'one of each' if id in ('Q1', 'Q2', 'Q3', 'P4') else f'{g["count"]}' + (' (you choose)' if len(group) > 1 else '')
            size = ' x '.join(f'{v:g}' for v in g['size']) + (', put it slanted' if g['slanted'] else '')
            out.append(f'| {id} | {g["name"]} | {link} | {many} | {size} | {g["grams"]:g} |')
        out.append('')
    out += ['## Screws', '', 'Button heads (ISO 7380) unless it says countersunk (ISO 10642). Each screw has a normal nut, 2.4 high for M3 and 3.2 for M4. G3 is counted once: arms and legs use the same eight. The brake B5 is only for the player.', '', '| No | What |', '|---|---|']
    out += [f'| {id} | {name}, with nuts |' for id, (name, *_) in screws(m).items() if id != 'G3 legs']
    out += ['| G6 | 1 x nut M4 for the brake B5. It goes into the foot of the cup, from below |', '| S5 | 2 x M3 x 5, countersunk, with thin nuts 1.8 high: the same as in the wheel, for the sensor board |', '']
    return '\n'.join(out)


def small(shapes):
    """The outlines as numbers for a page: { side: [[id, kind, path]] }, in mm with y down."""
    return {side: [[id, what, path(loops, lambda x: x, lambda z: -z).replace('.000', '')] for id, what, loops in rows] for side, rows in shapes.items()}


def pictures(m, all_, real, folder):
    shapes = outlines(m, all_, real)
    (folder / 'section.svg').write_text(section(m, shapes))
    (folder / 'measure.svg').write_text(measure(m))
    (folder / 'outlines.json').write_text(json.dumps(small(shapes)) + '\n')
