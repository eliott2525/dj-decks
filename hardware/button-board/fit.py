"""Puts the board of the KiCad file into the 3D model of the player: what it meets, how much air stays around it, whether it comes out.

  uv run --with cadquery==2.8.0 --with manifold3d==4.0.0 --python 3.12 hardware/button-board/fit.py      the players with 9, 10 and 7 inch
  ... fit.py --screen 9        only this one
  ... fit.py --mistakes        puts in one mistake after the other, to see that the check finds each of them
"""
import argparse
import json
import subprocess
import sys
import time
from dataclasses import replace
from pathlib import Path

import manifold3d as m3
import numpy as np

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / 'player'))
import cadquery as cq  # noqa: E402
import check  # noqa: E402
from check import Checker, matrix, tube  # noqa: E402
from model import BLACK, GREEN, NUT, STAB, STEEL, TAP, WHITE, Part, Player, Sizes, at, block, one, rod  # noqa: E402

MISTAKES = {1: 'the board 2 to the right', 2: 'no spacers, so the board sits 1.5 higher', 3: 'the short screws of today, 10 long', 4: 'the plug turned towards the DJ', 5: 'the board 3 wider on the left', 6: 'the Play switch 1 further away on the board', 7: 'both switches turned a quarter'}
BOARD, CABLE = 'button board', 'its cable'
WINDOW = (4.2, 2.2, 1.6)  # the opening for a light in the foot of the switch: wide, across, deep. A GUESS: Cherry says that it is there, not how big
CLIP = (5, 2.2)  # what a clip of the switch holds on to, beside its hole: as wide as the clip, and so far from the hole. Read from Cherry's drawing, not measured

meshes = {}
def mesh(shape, plain=check.mesh):  # noqa: E302  each shape becomes triangles only once
    if id(shape) not in meshes: meshes[id(shape)] = (plain(shape), shape)
    return meshes[id(shape)][0]
check.mesh = mesh  # noqa: E305


def numbers():
    return json.loads(subprocess.run(['bun', str(HERE / 'shape.ts')], capture_output=True, text=True, check=True).stdout)


def put(p, b, wrong=0):
    """Adds the board to the parts of a player. Returns what does not agree between the drawing and the panel."""
    p.parts = list(p.parts)
    b = json.loads(json.dumps(b)); H = b['height']; faults, frame = [], p.frame['field']
    posts = p.tray_screws['field']; between = [q for q in posts if p.keys['K2'][1] < q[1] < p.keys['K1'][1]]
    cx, cy = p.keys['K1'][0], between[0][1]
    if wrong == 1: cx += 2
    if wrong == 5: b['outline'] = [(x - 3 if x < -20 else x, y) for x, y in b['outline']]
    if wrong == 6: b['keys']['SW2']['at'][1] += 1
    if wrong == 7:
        for k in b['keys'].values(): k['turned'] = 90
    for ref, cap in (('SW1', 'K1'), ('SW2', 'K2')):
        (x, y), (X, Y) = b['keys'][ref]['at'], p.keys[cap][:2]
        if max(abs(cx + x - X), abs(cy + y - Y)) > 0.01: faults.append(f'{ref} is {cx + x - X:.2f} and {cy + y - Y:.2f} away from the middle of {cap}')
    for x, y in b['screws']:
        if min(np.hypot(cx + x - X, cy + y - Y) for X, Y in posts) > 0.01: faults.append(f'the screw hole at {x:g}, {y:g} is not under a screw of the tray')
    # a switch holds on with two clips: on the side of its legs, and on the side of its light. There must be floor of the tray
    floor = one(cq.Workplane(obj=next(q.shape for q in p.parts if q.id == 'K11')))
    for ref, cap in (('SW1', 'K1'), ('SW2', 'K2')):
        X, Y = p.keys[cap][:2]; w, deep = CLIP
        for side in (1, -1):
            u, v = sorted((side * 7.01, side * (7 + deep))); a = (u, v, -w / 2, w / 2) if b['keys'][ref]['turned'] % 180 else (-w / 2, w / 2, u, v)
            want = one(block(X + a[0], X + a[1], Y + a[2], Y + a[3], p.s.plate - p.s.tray, p.s.plate)).moved(frame); have = (check.mesh(want) ^ check.mesh(floor)).volume() / check.mesh(want).volume()
            if have < 0.99: faults.append(f'a clip of {ref} has only {have * 100:.0f}% of the floor that it needs')
    # the outlines round the board, which the paper shows too
    want = [('cap', [p.keys[k][:2]], p.keys[k][2] / 2) for k in ('K1', 'K2')] + [('post of the tray', [q], p.s.boss[0]) for q in between]
    want += [('stabiliser', [(p.keys[k][0] + a * STAB['at'] + e * STAB['w'] / 2, p.keys[k][1] + f * STAB['d'] / 2) for e in (-1, 1) for f in (-1, 1)], 0) for k in ('K1', 'K2') for a in (-1, 1)]
    wall = max(v.toTuple()[0] for q in p.parts if q.id == 'C4' for v in q.shape.Vertices())
    drawn = [([(cx + x, cy + y) for x, y in m['pts']], m['r']) for m in b['around']]
    for name, pts, r in want:
        if not any(abs(R - r) < 0.01 and all(min(np.hypot(x - X, y - Y) for X, Y in ring) < 0.01 for x, y in pts) for ring, R in drawn): faults.append(f'the drawing has no {name} at {pts[0]}')
    if not any(len(ring) == 2 and all(abs(x - wall) < 0.01 for x, _ in ring) for ring, _ in drawn): faults.append(f'the drawing has the side plate elsewhere, it is at {wall - cx:g} from the middle')
    top = H['top'] + (H['spacer'] if wrong == 2 else 0); low = top - b['thick']
    def add(id, n, name, shape, module=BOARD, colour=GREEN): p.parts.append(Part(id, n, name, one(shape).moved(frame), module, colour=colour))
    def box(a, z0, z1): return block(cx + a[0], cx + a[1], cy + a[2], cy + a[3], z0, z1)
    plate = cq.Workplane('XY', origin=(0, 0, low)).polyline([(cx + x, cy + y) for x, y in b['outline']]).close().extrude(b['thick'])
    for h in b['holes']: plate = plate.cut(rod(cx + h['at'][0], cy + h['at'][1], h['r'], low - 1, top + 1))
    add('19b', 0, 'Play and Cue board', plate)
    for i, (ref, k) in enumerate(b['keys'].items()):
        s = box(k['socket'], low - H['socket'], low)
        for q in k['pads']: s = s.union(box(q, low - 0.4, low))
        for x, y in k['legs']: s = s.cut(rod(cx + x, cy + y, 0.9, low - 9, top))  # the clip inside: the leg of the switch slides in
        add('19c', i + 1, f'Plug-in socket {ref}', s, colour=BLACK)
    for i, (ref, a) in enumerate(b['lights'].items()): add('19d', i + 1, f'Light {ref}', box(a, top, top + H['light']), colour=WHITE)
    x0, x1, y0, y1 = b['plug']['body']
    if wrong == 4: y0, y1 = y0 - (y1 - y0) + 4.6, y0 + 4.6
    add('19e', 0, 'Plug J1', box((x0, x1, y0, y1), low - H['plug'], low), colour=WHITE)
    legs = None
    for x, y in b['plug']['pins']: q = rod(cx + x, cy + y, 0.8, top, top + H['solder']); legs = q if legs is None else legs.union(q)
    add('19e', 1, 'Solder of J1 on the upper side', legs, colour=STEEL)
    add('19f', 0, 'Way of the cable plug, pulled right out, and of its wires', box((x0, x1, *((y0 - H['plugOut'], y0 - 0.1) if wrong == 4 else (y1 + 0.1, y1 + H['plugOut']))), low - H['plug'], low - 0.3), CABLE, WHITE)
    # two of the screws of the tray are longer now, and hold the board with a nut
    away = lambda q: min(np.hypot(*(np.array(matrix(frame.inverse * q.screw['loc']))[:2, 3] - (cx + x, cy + y))) for x, y in b['screws'])
    if wrong != 3:
        old = [q for q in p.parts if q.id == 'F6' and q.module == 'field' and away(q) < 2.5]
        p.parts = [q for q in p.parts if all(q is not o for o in old)]
        if len(old) != len(b['screws']): faults.append(f'{len(old)} screws of the tray replaced, not {len(b["screws"])}')
    place = [at(X, Y) for x, y in b['screws'] for X, Y in [min(posts, key=lambda q: np.hypot(cx + x - q[0], cy + y - q[1]))]]
    boss = p.s.boss[1]
    if abs(boss - (H['top'] + H['spacer'])) > 0.01: faults.append(f'the post ends at {boss}, the spacer begins at {H["top"] + H["spacer"]}')
    if wrong == 3: faults.append(f'the screw ends at -10, the board begins at {top:g}: nothing holds it')
    else:
        flat = NUT[3]; NUT[3] = (flat[0], H['nut'])  # a lock nut is higher
        p.screw('F21', f'Screw M3 x {H["screw"]}, countersunk, for the tray and the board', 3, H['screw'], place, 'field', 'K11', 'sunk', through=('C6',), passes=('K11', 'F22', '19b'), nut=-low, on='field')
        NUT[3] = flat
        past = H['screw'] + low - H['nut']
        if past < 0.5: faults.append(f'the screw sticks out {past:.1f} behind its nut, it must be 0.5')
    if wrong != 2:
        for i, l in enumerate(place): p.parts.append(Part('F22', i + 1, 'Spacer 1.5 (three washers M3)', one(rod(0, 0, 3.5, H['top'], H['top'] + H['spacer']).cut(rod(0, 0, 1.6, -20, 0))).moved(frame * l), 'field', colour=STEEL))
    # the two switches have a window for the light, on the side of the DJ
    for i, q in enumerate(p.parts):
        if q.id == '19' and q.n in (1, 2):
            X, Y = p.keys[f'K{q.n}'][:2]; l, w, d = WINDOW; foot = p.s.plate - 5
            p.parts[i] = replace(q, shape=one(cq.Workplane(obj=q.shape).cut(cq.Workplane(obj=one(block(X - l / 2, X + l / 2, Y - 5.08 - w / 2, Y - 5.08 + w / 2, foot - 1, foot + d)).moved(frame)))))
    return faults


class Near(Checker):
    """The checker of the player, but only for what lies round the board."""
    def __init__(self, p):
        boxes = {q.key: q.shape.BoundingBox() for q in p.parts}; mine = [boxes[q.key] for q in p.parts if q.module in (BOARD, CABLE) or q.id in ('F21', 'F21n')]
        lo, hi = ([f(getattr(b, k + e) for b in mine) for k in 'xyz'] for f, e in ((min, 'min'), (max, 'max')))
        def close(q):
            b = boxes[q.key]; r = 12
            return all(getattr(b, k + 'min') < h + r and getattr(b, k + 'max') > l - r for k, l, h in zip('xyz', lo, hi)) or q.module in ('field', 'wheel', 'shell', 'back')
        whole, p.parts = p.parts, [q for q in p.parts if close(q)]
        super().__init__(p); p.parts = whole


def look(p, faults):
    c = Near(p); mine = c.of(BOARD); fixing = c.named(['F21', 'F21n', 'F22']); cable = c.of(CABLE); rest = [k for k in c.parts if k not in mine + fixing + cable and c.parts[k].module != 'cable']
    meant = lambda a, b: {c.parts[a].id, c.parts[b].id} in ({'19b', 'F22'}, {'19b', 'F21n'}, {'F21', 'F21n'}, {'F21', 'K11'}, {'F21', 'C6'}, {'F22', 'K11'}, {'F21', 'F22'}, {'F21', '19b'}, {'19b', '19'}, {'19c', '19'}, {'19b', 'K13'}) or c.parts[a].module == c.parts[b].module == BOARD
    air, new = {}, mine + fixing + cable
    for i, a in enumerate(new):
        for b in rest + new[i + 1:]:
            v = c.overlap(c.m[a], c.m[b])
            pair = f'{c.label(a)} / {c.label(b)}'
            if v > 0.3 and {c.parts[a].id, c.parts[b].id} not in ({'F21', 'K11'}, {'F21', 'F21n'}) and not (c.parts[a].module == c.parts[b].module == BOARD): faults.append(f'INSIDE: {pair}, {v:.1f} mm3')
            elif not meant(a, b) and (g := c.gap(c.m[a], c.m[b], 20.0)) < 20: air[(a, b)] = round(g, 2)
    for (a, b), g in air.items():
        if g < 0.25 and {c.parts[a].id, c.parts[b].id} != {'19f', '19e'}: faults.append(f'TOO NEAR: {g:.2f} between {c.label(a)} and {c.label(b)}')
    # the houses of the stabilisers may stand on the board, as in Cherry's drawing "with frame"
    thread = {c.label(k): round(sum(c.overlap(c.m[k], c.m[t]) for t in c.named(['K11'])) / (np.pi * (1.5 ** 2 - (TAP[3] / 2) ** 2)), 1) for k in c.named(['F21'])}
    for k, v in thread.items():
        if v < 4.5: faults.append(f'{k} has only {v:.1f} of thread in the tray, it must be 4.5')
    houses = {c.label(k): round(c.gap(c.m['19b.0'], c.m[k], 20), 2) for k in c.named(['K13']) if c.parts[k].n in (1, 2)}
    # the cables that the player plans today. This board changes the one for Play and Cue, so this is only told
    planned = {c.label(k): {'mm': g, 'inside mm3': round(sum(c.overlap(c.m[a], c.m[k]) for a in new), 1)} for k in c.of('cable') if (g := round(min(c.gap(c.m[a], c.m[k], 10) for a in new), 2)) < 5}
    least = {}
    for (a, b), g in air.items():
        if a in new and b in rest: k = f'{c.parts[b].id} {c.parts[b].name.split(" under ")[0].split(",")[0]}' + (' (its window for the light is a guess)' if c.parts[b].id == '19' else ''); least[k] = min(least.get(k, (99, '')), (g, c.parts[a].name))
    up = np.array(matrix(p.frame['field']))[:, 2]
    # rooms that the plan keeps free, with the box closed
    rooms = {}
    for r in p.data['rooms']:
        if not r['id'].startswith('spare'): continue
        body = m3.Manifold.batch_boolean([mesh(one(s)) for s in p.prims(r['prims'])], m3.OpType.Add) if 'prims' in r else None
        if body is None: rooms[r['id']] = 'no shape'; continue
        rooms[r['id']] = {'overlap mm3': round(sum(c.overlap(c.m[k], body) for k in new), 1), 'air': round(min(c.gap(c.m[k], body, 40) for k in new), 2)}
    # out: the field sheet lies upside down, the nuts are off, the cable is out. The board goes straight away from the sheet
    down = lambda s: (lambda m, s=s: m.translate(tuple(-up * s)))
    still = [k for k in rest if c.parts[k].module in ('field', 'wheel')] + c.named(['F21', 'F22'])
    out = c.sweep('board out', mine, still, [(f'{s:g} away', down(s)) for s in (0.5, 1, 2, 3, 4, 6, 8, 12, 16, 25, 40, 60)])
    # the box is opened: the field sheet goes straight up, with the wheel, the board and its cable. The test of the player did this without the board
    lift = c.sweep('field sheet up with the board', new, [k for k in rest if c.parts[k].module in ('shell', 'back')], [(f'{s:g} up', down(-s)) for s in (0.3, 1, 2, 4, 7, 11, 16, 22, 30, 40, 50, 65, 80, 100, 120)])
    # a tube key for the nuts, 9.2 across, and its handle 24 across, from below
    key = {}
    for k in c.named(['F21']):
        s = c.parts[k].screw; z = c.m[k.replace('F21.', 'F21n.')].transform(matrix(s['loc'].inverse)).bounding_box()[2]
        others = [q for q in still + mine if q != k]
        hit = c.hits(tube(s['loc'], 4.6, z - 60, z + 0.2), others, 0.05) + c.hits(tube(s['loc'], 12, z - 140, z - 60), others, 0.05); key[c.label(k)] = 'free' if not hit else c.label(hit[0][1])
        if hit: faults.append(f'TOOL: {c.label(hit[0][1])} is in the way of the key for {c.label(k)}')
    faults += c.faults
    lowest = min(c.m[k].bounding_box()[2] for k in mine + fixing)
    return {'air round the board': {k: {'mm': g, 'from': w} for k, (g, w) in sorted(least.items(), key=lambda x: x[1][0]) if g < 20}, 'thread in the tray': thread, 'board under the stabilisers': houses, 'cables planned today': planned, 'spare rooms': rooms, 'sheet comes up with the board': lift, 'board comes straight out': out, 'air round the way of the cable plug': min([g for (a, b), g in air.items() if '19f.0' in (a, b) and not {'19e.0', '19b.0'} & {a, b}], default=20), 'key for the nuts': key, 'lowest point above the table': round(lowest, 1)}


def main():
    a = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    a.add_argument('--screen', choices=['7', '9', '10']); a.add_argument('--mistakes', action='store_true'); a.add_argument('--out', default=str(HERE / 'out' / 'fit.json'))
    o = a.parse_args(); b, said, bad = numbers(), {}, 0
    for screen in [o.screen] if o.screen else ['9'] if o.mistakes else ['9', '10', '7']:
        t = time.time(); p = Player(Sizes(screen=screen)); whole = p.parts
        for w in sorted(MISTAKES) if o.mistakes else [0]:
            p.parts = whole; faults = put(p, b, w); facts = look(p, faults)
            if w: bad += not faults; print(f'{"found " if faults else "MISSED"} {MISTAKES[w]}  ->  {faults[0] if faults else ""}'); continue
            said[f'{screen} inch'] = {'faults': faults, **facts}; bad += len(faults)
            near = ', '.join(f'{k} {v["mm"]:.2f}' for k, v in list(facts['air round the board'].items())[:6])
            print(f'{"✗" if faults else "✓"} {screen} inch, {time.time() - t:.0f} s. Air: {near}. Sheet up: {facts["sheet comes up with the board"]}, board out: {facts["board comes straight out"]}, air round the cable plug: {facts["air round the way of the cable plug"]:.2f}')
            print('    under the stabilisers', facts['board under the stabilisers'], 'thread', facts['thread in the tray'], 'cables planned today', facts['cables planned today'], 'spare rooms', facts['spare rooms'], 'nuts', facts['key for the nuts'], 'lowest', facts['lowest point above the table'])
            for f in faults: print('   ', f)
    if said and not o.screen:
        Path(o.out).parent.mkdir(exist_ok=True); Path(o.out).write_text(json.dumps(said, indent=1, ensure_ascii=False) + '\n')
    sys.exit(1 if bad else 0)


if __name__ == '__main__': main()
