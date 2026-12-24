"""Does the printed mount fit the wheel, the player and a printer? Measures the solids and the files for the printer. Nothing here says how a real print fits."""
import json
import struct
from collections import Counter, defaultdict
from math import hypot, pi, sqrt

import cadquery as cq

from mount import HERE, rods, screws, sheet, usual

ROOT = HERE.parent.parent
FREE = 0.45  # least space between what turns and what stands still, as in the check of the wheel
BED = 180  # the smallest common printer
BRIDGE = 8  # the widest ceiling that a printer may have to draw through the air
RUB = {frozenset(p) for p in (('A2b', 'A2o'), ('A3b', 'A3o'), ('A1', 'B5'))}  # the balls, and the nose of the brake

solid = lambda s: s if isinstance(s, cq.Shape) else s.val() if s.size() == 1 else cq.Compound.makeCompound(s.vals())


def chosen(all_, fits):
    """One piece of each kind: the one with the wanted fit, or the only one."""
    return {p.id: p for p in all_ if not p.fit or p.fit == fits.get(p.id)}


def around(shape, angles):
    return cq.Compound.makeCompound([s for a in angles for s in shape.rotate(cq.Vector(0, 0, 0), cq.Vector(0, 0, 1), a).Solids()])


def scenes(m, all_, real, fits, shims=0.0):
    """The two ways to use the mount: on a table with the test axle, and in the player with the real axle and wheel. { scene: { id: (shape, turns) } }"""
    P, G, w = chosen(all_, fits), screws(m, shims), m.w
    turning = lambda id: id[0] in 'WA' and id not in ('A2o', 'A3o')
    take = lambda *ids: {i: (solid(real[i][1]), turning(i)) for i in ids}
    held = lambda *ids: {k: (solid(s), i == 'G5') for i in ids for k, s in ((i, G[i][1]), (i + 'n', G[i][2]))}
    down = lambda s: solid(s).translate(cq.Vector(0, 0, -shims))
    core = {i: (solid(P[i].shape), False) for i in ('P1', 'P2')} | {'P3': (down(P['P3'].shape), False)} | held('G1', 'G2') | take('A2i', 'A2o', 'A2b', 'A3i', 'A3o', 'A3b', 'B2')
    sweep = solid(cq.Workplane('XY', origin=(0, 0, w.seat)).circle(w.r).circle(m.pin[0]).extrude(m.bar[1]))  # the space that the bar passes through
    table = core | {'P6': (around(solid(P['P6'].shape), m.corners), False), 'P7': (solid(P['P7'].shape), True), 'P8': (solid(P['P8'].shape), True), 'P9': (solid(P['P9'].shape), True), 'way of the bar': (sweep, True),
                    'P10': (down(P['P10'].shape), False), 'P11': (solid(P['P11'].shape).rotate(cq.Vector(0, 0, 0), cq.Vector(0, 0, 1), 45), False)} | held('G3 legs', 'G5')
    table |= {'S5': (down(real['S5'][1]), False)}
    player = core | {'P5': (around(solid(P['P5'].shape), m.corners), False), 'C6': (sheet(w), False)} | held('G3', 'G4') | {i: (down(real[i][1]), False) for i in ('S2', 'S3', 'S5')}
    player |= take('W1', 'W2', 'W3', 'W4', 'W5', 'A1', 'A4', 'A5', 'T1', 'T2', 'T3', 'B5', 'B6')
    if shims:  # all shims, one under the other, between the plate and the holder
        low, stack = 0.0, []
        for p in all_:
            if p.id == 'P4': low -= float(p.fit.split()[0]); stack.append(solid(p.shape).translate(cq.Vector(0, 0, low)))
        for scene in (table, player): scene['P4'] = (cq.Compound.makeCompound(stack), False)
    return {'on the table': table, 'in the player': player}


def boxes_apart(a, b, limit):
    p, q = a.BoundingBox(), b.BoundingBox()
    return any(lo1 - limit > hi2 or lo2 - limit > hi1 for lo1, hi1, lo2, hi2 in ((p.xmin, p.xmax, q.xmin, q.xmax), (p.ymin, p.ymax, q.ymin, q.ymax), (p.zmin, p.zmax, q.zmin, q.zmax)))


# a screw and its nut, and what the frozen wheel already checked itself
def known(a, b):
    if frozenset((a, b)) in RUB or {a, b} == {'P9', 'way of the bar'} or 'way of the bar' in (a, b) and ({a, b} & {'G5', 'G5n', 'P7'}): return True
    if a + 'n' == b or b + 'n' == a: return True
    return a[0] in 'WABTS' and b[0] in 'WABTS'


def meet(s, t):
    """The volume that two parts share. Only the solids whose boxes touch are compared: that is much faster, and misses nothing."""
    return sum(a.intersect(b).Volume() for a in s.Solids() if not boxes_apart(a, t, 0) for b in t.Solids() if not boxes_apart(a, b, 0))


def air(s, t, most=1.0):
    """The least space between two parts, up to `most`."""
    return min((a.distance(b) for a in s.Solids() if not boxes_apart(a, t, most) for b in t.Solids() if not boxes_apart(a, b, most)), default=most)


def fit(parts, only=None):
    """Every new part against every other one: no shared space, and air around what turns. `only`: just the pairs with one of these parts."""
    wrong, least, pairs, names = [], [], 0, list(parts)
    for i, a in enumerate(names):
        for b in names[i + 1:]:
            if known(a, b) or only and not {a, b} & only: continue
            (s, ts), (t, tt) = parts[a], parts[b]
            pairs += 1
            if boxes_apart(s, t, 1): continue
            shared = meet(s, t)
            if shared > 0.05: wrong.append(f'{a} and {b} share {shared:.2f} mm3')
            elif ts != tt and not touches_on_purpose(a, b):
                d = air(s, t)
                least.append((d, a, b))
                if d < FREE: wrong.append(f'{a} turns {d:.2f} mm from {b}, and {FREE} is the least')
    return wrong, sorted(least), pairs


# the inner ring sits on the axle and the outer ring in its seat. The balls run between them
def touches_on_purpose(a, b):
    return bool({a, b} & {'A2o', 'A3o', 'B2'}) and not ({a, b} & {'P7', 'P8', 'A1', 'P9'})


def bites(m, shims=0.0):
    """How many mm of thread each screw has inside its nut."""
    out = {}
    for id, (_, screw, nut) in screws(m, shims).items():
        s, n = solid(screw).Solids()[0].BoundingBox(), solid(nut).Solids()[0].BoundingBox()
        out[id] = min(s.zmax, n.zmax) - max(s.zmin, n.zmin)
    return out


def places(m):
    """Do the four screws lie where the wheel AND the plan of the inside have them? Two files that this one does not read its sizes from."""
    wrong = []
    ours = sorted((round(s.Center().x, 2), round(s.Center().y, 2)) for s in solid(screws(m)['G4'][2]).Solids())
    face = json.loads((ROOT / 'prototypes/wheel/out/wheel-190-interface.json').read_text())
    theirs = sorted((round(x, 2), round(y, 2)) for x, y in face['sheet']['screws']['at'])
    if ours != theirs: wrong.append(f'the arms reach {ours[-1]}, and the sheet of the wheel has its screws at {theirs[-1]}')
    found = defaultdict(list)
    def walk(o):
        if isinstance(o, dict):
            id, what = str(o.get('id', '')), str(o.get('for', ''))
            if 'at' in o and id == 'wheel' and 'across' in what: found['hole'].append(o['at'])
            if 'at' in o and id.startswith('wheel ') and 'M4' in what: found['screw'].append(o['at'])
            for v in o.values(): walk(v)
        elif isinstance(o, list):
            for v in o: walk(v)
    walk(json.loads((ROOT / 'hardware/inside/out/placement.json').read_text()))
    # the plan holds the same sheet once for each size of screen
    found = {k: {tuple(p) for p in v} for k, v in found.items()}
    if len(found.get('screw', ())) != 4 or len(found.get('hole', ())) != 1: return wrong + ['the plan of the inside has no four screws for the wheel']
    (cx, cy), = found['hole']
    theirs = sorted((round(x - cx, 1), round(y - cy, 1)) for x, y in found['screw'])
    if [(round(x, 1), round(y, 1)) for x, y in ours] != theirs: wrong.append(f'the arms reach {ours}, and the plan of the inside has {theirs}')
    return wrong


# ---- the files for the printer

def read(path):
    """The triangles of a binary STL: [(corner, corner, corner)]."""
    data = path.read_bytes()
    count, = struct.unpack_from('<I', data, 80)
    if len(data) != 84 + 50 * count: raise ValueError(f'{path.name}: not a binary STL')
    out = []
    for i in range(count):
        v = struct.unpack_from('<12f', data, 84 + 50 * i)
        out.append((v[3:6], v[6:9], v[9:12]))
    return out


def printable(name, triangles, volume):
    """Is it closed, does it lie on the bed, does it fit, and does it need no support?"""
    wrong = []
    key = lambda p: tuple(round(c, 3) for c in p)
    edges = Counter()
    whole = 0.0
    hanging = []
    for a, b, c in triangles:
        A, B, C = key(a), key(b), key(c)
        if len({A, B, C}) == 3: edges.update(((A, B), (B, C), (C, A)))
        n = cross(minus(b, a), minus(c, a))
        long = sqrt(sum(x * x for x in n)) or 1
        whole += (a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0]) + a[2] * (b[0] * c[1] - b[1] * c[0])) / 6
        if n[2] / long < -0.72 and min(a[2], b[2], c[2]) > 0.05: hanging.append((A, B, C))
    if any(edges[(b, a)] != n for (a, b), n in edges.items()): wrong.append(f'{name}: the surface has a hole')
    if abs(whole - volume) > 0.01 * volume: wrong.append(f'{name}: the file holds {whole:.0f} mm3, and the solid {volume:.0f}')
    xs, ys, zs = zip(*(p for t in triangles for p in t))
    size = max(xs) - min(xs), max(ys) - min(ys), max(zs) - min(zs)
    if abs(min(zs)) > 0.001: wrong.append(f'{name}: it does not lie on the bed')
    slanted = max(size[:2]) > BED
    if slanted and sum(size[:2]) / sqrt(2) > BED: wrong.append(f'{name}: {size[0]:.0f} x {size[1]:.0f} does not fit on a bed of {BED}')
    widest = max([min(max(p[i] for t in g for p in t) - min(p[i] for t in g for p in t) for i in (0, 1)) for g in joined(hanging)], default=0)
    if widest > BRIDGE: wrong.append(f'{name}: a ceiling of {widest:.1f} mm hangs in the air')
    return wrong, {'size': [round(v, 1) for v in size], 'slanted': slanted, 'ceiling': round(widest, 1), 'triangles': len(triangles)}


minus = lambda a, b: (a[0] - b[0], a[1] - b[1], a[2] - b[2])
cross = lambda a, b: (a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0])


def joined(triangles):
    """Groups of triangles that share corners."""
    up = {}
    def top(p):
        while up.setdefault(p, p) != p: p = up[p]
        return p
    for a, b, c in triangles: up[top(a)] = top(b); up[top(b)] = top(c)
    out = defaultdict(list)
    for t in triangles: out[top(t[0])].append(t)
    return out.values()


def across(triangles, want, low, high):
    """The width of a round hole or pin between two heights, from the file: across its nearest corners, its farthest corners, and its flats. A circle in such a file has straight sides, so across the flats it is smaller. Only points within 0.3 of the wanted radius count."""
    near = lambda p: low <= p[2] <= high and abs(hypot(p[0], p[1]) - want / 2) < 0.3
    edges = [(p, q) for t in triangles for p, q in ((t[0], t[1]), (t[1], t[2]), (t[2], t[0])) if near(p) and near(q)]
    if not edges: return 0.0, 0.0, 0.0
    corners = [hypot(p[0], p[1]) for e in edges for p in e]
    return 2 * min(corners), 2 * max(corners), 2 * min(hypot((p[0] + q[0]) / 2, (p[1] + q[1]) / 2) for p, q in edges)


def wide(name, triangles, want, low, high):
    """Has a seat, a pin or a hole the width in its name? The corners must be exact, and the flats at most 0.015 smaller."""
    least, most, flats = across(triangles, want, low, high)
    good = abs(least - want) <= 0.01 and abs(most - want) <= 0.01 and want - flats <= 0.015
    return [] if good else [f'{name}: it is {flats:.3f} to {most:.3f} wide and not {want}'], [round(flats, 3), round(most, 3)]


def drivers(m, parts, scene):
    """Can a hex key 5 across come straight to each head?"""
    w, low, wrong = m.w, m.w.base_low, []
    ways = {'G1': (w.foot_screws, low - 1.7, -1), 'G2': (w.cup_screws, low + 3.5 - 16 - 1.7, -1)}
    ways |= {'G3 legs': (m.corner_screws, w.base_top + 1.7, 1)} if scene == 'on the table' else {'G3': (m.corner_screws, low - 1.7, -1), 'G4': (w.mounts, 0, 1)}
    # the post is not there while you build, and the wheel comes off before the four screws from above. The long screw goes in before the holder
    skip = {'P11', 'P9', 'way of the bar'} | {i for i in parts if i[0] == 'W'}
    if scene == 'on the table': ways['G5'] = ([(0, 0)], w.axle_low, -1)
    for id, (at, z, way) in ways.items():
        path = solid(rods(at, 2.5, min(z + way * 0.1, z + way * 25), max(z + way * 0.1, z + way * 25)))
        for other, (shape, _) in parts.items():
            if other in skip or other.startswith(id) or boxes_apart(path, shape, 0): continue
            if id == 'G5' and other in ('P3', 'P10', 'S5', 'G2'): continue
            if meet(path, shape) > 0.05: wrong.append(f'{scene}: {other} stands in the way of the key for {id}')
    return wrong


def held(m, parts, scene):
    """Is there something behind each bearing? Each ring is pushed 0.2 mm the way it could leave, and must meet its stop on a ring at least 0.8 wide."""
    ways = {'A2o': (-0.2, 'P2'), 'A3o': (m.w.spring + 0.2, 'P1')} | ({'A2i': (0.2, 'P7'), 'A3i': (-0.2, 'P8')} if scene == 'on the table' else {})
    wrong = []
    for id, (way, stop) in ways.items():
        shape = parts[id][0]
        r = 11 if id.endswith('o') else 7
        if meet(shape.translate(cq.Vector(0, 0, way)), parts[stop][0]) < 2 * pi * r * 0.8 * 0.2: wrong.append(f'{scene}: {stop} does not hold {id}')
    return wrong


def rules(m):
    wrong, w = [], m.w
    most = sum(m.shims)
    for shims in (0.0, most):
        for id, deep in bites(m, shims).items():
            need = 2.2 if id in ('G4', 'G5') else 1.2 if id == 'G2' else 1.9
            if deep < need: wrong.append(f'{id} has only {deep:.1f} mm of thread in its nut with {shims:.1f} of shims')
    far = w.magnet_gap + most
    near = w.sensor_top + w.cup_floor - w.chip_top + FREE  # nearer than this, the axle comes too close to the floor of the holder
    if not (near <= w.magnet_gap and far <= 2.5): wrong.append(f'the chip is {w.magnet_gap:.2f} to {far:.2f} from the magnet, and {near:.2f} to 2.5 is allowed')
    left = w.sensor_low - w.solder - most - m.table
    if left < 5: wrong.append(f'only {left:.1f} mm are left for wires between the sensor board and the table')
    if not all(abs(v - n) <= 1.01 for v, n in [*((s, 24) for s in m.seats), *((p, 12) for p in m.pegs)]): wrong.append('a sample is far away from its bearing')
    return wrong


def scene(m, all_, real, name, most=True, first=None):
    """One way to use the mount: first without shims, then with all of them, where only the holder and what hangs on it have moved. `first`: compare only the pairs with these parts, for a quick look."""
    wrong, facts = [], {}
    for shims, only in ((0.0, first), (sum(m.shims), {'P3', 'P4', 'G2', 'S2', 'S3', 'S5', 'P10'}))[:2 if most else 1]:
        parts = scenes(m, all_, real, usual(m), shims)[name]
        bad, least, pairs = fit(parts, only)
        wrong += [f'{name}, shims {shims:.1f}: {t}' for t in bad] + ([] if shims else drivers(m, parts, name) + held(m, parts, name))
        facts[f'{name}, shims {shims:.1f}'] = {'pairs': pairs, 'closest': [f'{d:.2f} {a} / {b}' for d, a, b in least[:3]]}
    return wrong, facts
