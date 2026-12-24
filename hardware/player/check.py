"""Looks for mistakes in the model of model.py: parts inside each other, parts that hang in the air, screws that hold too little or that no tool reaches,
sheets that do not come off, caps that rub, and fingers that hit a neighbour.

Fast way: every part becomes a mesh of small triangles (0.03 mm exact) and manifold3d compares them. `exact()` compares the true solids with OpenCascade.
"""
from math import cos, pi, radians, sin

import manifold3d as m3
import numpy as np

from model import HEAD, NUT, TAP, Player

TINY = 0.3  # mm³ of overlap that we call touching: the triangles are not exact
NEAR = 0.25  # two parts that are not made to touch stay this far apart
TOUCH = 0.06  # nearer than this is touching
SUNK = 0.16  # a countersunk head has this much air in its hole, so that it never stands proud


def mesh(shape, fine=0.03, turn=0.15):
    out = []
    for s in shape.Solids():
        v, f = s.tessellate(fine, turn)
        points, at = np.unique(np.round(np.array([p.toTuple() for p in v]), 5), axis=0, return_inverse=True)
        f = at.reshape(-1)[np.array(f)]
        f = f[(f[:, 0] != f[:, 1]) & (f[:, 1] != f[:, 2]) & (f[:, 0] != f[:, 2])]
        out.append(m3.Manifold(m3.Mesh(points.astype(np.float32), f.astype(np.uint32))))
    return out[0] if len(out) == 1 else m3.Manifold.batch_boolean(out, m3.OpType.Add)


def matrix(loc):
    t = loc.wrapped.Transformation()
    return np.array([[t.Value(r, c) for c in range(1, 5)] for r in range(1, 4)])


def tube(loc, r, z0, z1): return m3.Manifold.cylinder(z1 - z0, r, r, 32).translate((0, 0, z0)).transform(matrix(loc))


class Checker:
    def __init__(self, player: Player):
        self.p, self.s = player, player.s
        self.parts = {q.key: q for q in player.parts}
        if len(self.parts) != len(player.parts): raise ValueError('two parts have the same number')
        self.m = {k: mesh(q.shape) for k, q in self.parts.items()}
        for k, m in self.m.items():
            if m.status() != m3.Error.NoError or m.is_empty(): raise ValueError(f'{self.parts[k].label}: no closed mesh, {m.status()}')
        self.faults, self.facts = [], {}
        plugs = {'computer': '1', 'control board': '16', 'controls': '19 20 21 K13', 'wheel': 'W', 'screen': '9'}
        self.ends = {f'{c["no"]}.{50 + n}': {i for e in c['ends'] for i in plugs.get(e, '').split()} for n, c in enumerate(player.data['cables'])}

    # ---- helpers
    def named(self, ids): return [k for k, q in self.parts.items() if q.id in ids]
    def of(self, *modules): return [k for k, q in self.parts.items() if q.module in modules]
    def near(self, a, b, d=0.0):
        A, B = a.bounding_box(), b.bounding_box()
        return all(A[i] - d < B[i + 3] and B[i] - d < A[i + 3] for i in range(3))
    def overlap(self, a, b): return (a ^ b).volume() if self.near(a, b) else 0.0
    def crop(self, big, small, d):
        """Only what lies around the other part: much faster, and exact up to a distance of d."""
        if big.num_tri() < 1500: return big
        b = small.bounding_box(); d += 0.5
        return big ^ m3.Manifold.cube([b[i + 3] - b[i] + 2 * d for i in range(3)]).translate([b[i] - d for i in range(3)])
    def gap(self, a, b, up_to=5.0):
        if not self.near(a, b, up_to): return up_to
        a, b = self.crop(a, b, up_to), self.crop(b, a, up_to)
        return up_to if a.is_empty() or b.is_empty() else a.min_gap(b, up_to)
    def hits(self, body, keys, more=TINY):
        """Which parts a body runs into: [(volume, key)], the worst first."""
        return sorted(((v, k) for k in keys if (v := self.overlap(body, self.m[k])) > more), reverse=True)
    def say(self, kind, text): self.faults.append(f'{kind}: {text}')
    def label(self, k): return self.parts[k].label

    def pairs(self, d=0.0):
        """Pairs worth a look. Inside the wheel prototypes/wheel/check.py has looked, between two cables hardware/inside/check.ts."""
        keys = list(self.parts)
        box = np.array([self.m[k].bounding_box() for k in keys])
        for i, a in enumerate(keys):
            close = np.all((box[i, :3] - d < box[i + 1:, 3:]) & (box[i + 1:, :3] - d < box[i, 3:]), axis=1)
            for j in np.nonzero(close)[0]:
                b = keys[i + 1 + j]; A, B = self.parts[a], self.parts[b]
                if A.module == B.module and A.module in ('wheel', 'cable'): continue
                yield a, b

    def related(self, a, b):
        """Two parts that are made to touch, or a screw and its thread."""
        A, B = self.parts[a], self.parts[b]
        if B.id in A.holder or A.id in B.holder: return True
        for s, o in ((A, B), (B, A)):
            if s.screw and (o.id in s.screw['into'].split() or o.id == s.id + 'n'): return True
        return False

    def bites(self, a, b):
        for s, o in ((self.parts[a], self.parts[b]), (self.parts[b], self.parts[a])):
            if s.screw and s.screw['into'] and o.id in s.screw['into'].split(): return True
        return False

    # ---- 1. nothing inside anything else, 2. nothing too near
    # pairs that touch on purpose without holding each other
    TOUCHING = [('C2', 'C4 C5 C7 C1'), ('C3', 'C4 C5 C6'), ('C6', 'C7'), ('C8', 'C4 C5 C10'), ('C1', 'C9 C10 C11'), ('F4', 'C9 C11 F3'), ('K13', '19 K11'), ('5', '25a C1 C2'), ('25', 'C1'), ('13b', 'C2'), ('20n', '20 K9'), ('13', 'C7 15'), ('7', 'C2'), ('M2', 'M1')]

    def on_purpose(self, a, b):
        A, B = self.parts[a].id, self.parts[b].id
        return any((A == x and B in y.split()) or (B == x and A in y.split()) for x, y in self.TOUCHING)

    def plugs(self, a, b):
        """A cable and the part it goes into, or a part that hardware/inside has already compared with it."""
        for c, o in ((self.parts[a], self.parts[b]), (self.parts[b], self.parts[a])):
            if c.module == 'cable': return o.id in THEIRS or o.id in self.ends.get(c.key, ()) or (o.module == 'wheel' and 'W' in self.ends.get(c.key, ()))
        return False

    def inside(self):
        n = 0
        for a, b in self.pairs():
            n += 1
            v = self.overlap(self.m[a], self.m[b])
            if v > TINY and not self.bites(a, b) and not self.plugs(a, b): self.say('INSIDE', f'{self.label(a)} and {self.label(b)} share {v:.1f} mm3')
        self.facts['pairs compared'] = n

    def close(self):
        found = []
        for a, b in self.pairs(1.0):
            if self.related(a, b) or self.on_purpose(a, b) or self.plugs(a, b): continue
            A, B = self.parts[a], self.parts[b]
            if A.screw or B.screw:  # a screw stands in the holes of what it holds
                s = A if A.screw else B; o = B if A.screw else A
                if o.id in s.screw['passes'] or (o.screw and o.id == s.id): continue
            g = self.gap(self.m[a], self.m[b], 1.0)
            if g < 1.0: found.append((g, a, b))
            if g < NEAR - 0.005: self.say('TOO NEAR', f'{g:.2f} between {self.label(a)} and {self.label(b)}')
        self.facts['smallest gaps'] = [(round(g, 2), self.label(a), self.label(b)) for g, a, b in sorted(found)[:14]]

    # ---- 3. every part touches the part that holds it
    def contact(self, a, b, frame):
        """How many mm² of a lie on b: push a 0.1 each way and see how much goes in."""
        a, b = self.crop(a, b, 1), self.crop(b, a, 1)
        axes = matrix(self.p.frame[frame])[:, :3].T if frame in self.p.frame else np.eye(3)
        return max(self.overlap(a.translate(tuple(v * way * 0.1)), b) for v in axes for way in (-1, 1)) / 0.1

    def held(self):
        smallest = []
        for k, q in self.parts.items():
            if q.module in ('wheel', 'cable') and not q.holder: continue
            if q.holder == ('TAPE',): continue
            if not q.holder and q.id not in FREE: self.say('LOOSE', f'{q.label} is held by nothing'); continue
            sunk = q.screw and q.screw['head'] == 'sunk'
            frame = {'wheel': 'field'}.get(q.module, q.module)
            for id in q.holder:
                others = self.named([id])
                if not others: self.say('LOOSE', f'{q.label} should sit on {id}, and there is no {id}'); continue
                # a screw that holds one of two things (the left or the right side) has both in its list
                one_of = [o for i in q.holder for o in self.named([i])] if q.screw and len(q.holder) > 1 else others
                g = min(self.gap(self.m[k], self.m[o]) for o in one_of)
                if g > (SUNK if sunk else TOUCH): self.say('LOOSE', f'{q.label} does not touch {id}: {g:.2f} between them'); continue
                if sunk: continue
                area = max(self.contact(self.m[k], self.m[o], frame) for o in one_of if self.near(self.m[k], self.m[o], 0.2)); smallest.append((round(float(area), 1), q.label, id))
                if area < 2: self.say('LOOSE', f'{q.label} only brushes {id}: {area:.1f} mm2')
        self.facts['smallest contacts, mm2'] = sorted(smallest)[:8]

    # ---- 4. the threads
    def threads(self):
        table = {}
        for k, q in self.parts.items():
            s = q.screw
            if not s or not s['loc']: continue
            d, long = s['d'], s['long']
            if s['nut'] is not None:
                nut = self.parts[f'{q.id}n.{q.n}']
                past = long - s['nut'] - NUT[d][1]
                table.setdefault(q.id, []).append(('nut', past))
                if past < 0: self.say('THREAD', f'{q.label} ends {-past:.1f} before the outside of its nut')
                if nut.shape.Volume() <= 0: self.say('THREAD', f'{nut.label} is empty')
                continue
            into = [self.m[o] for o in self.named(s['into'].split())]
            if not into: self.say('THREAD', f'{q.label}: nothing to screw into'); continue
            tap = TAP[d]
            ring = tube(s['loc'], d / 2 - 0.02, -long, 0) - tube(s['loc'], tap / 2 + 0.06, -long - 1, 1)
            area = pi * ((d / 2 - 0.02) ** 2 - (tap / 2 + 0.06) ** 2)
            bite = max(self.overlap(ring, m) for m in into) / area
            end = max(self.overlap(tube(s['loc'], tap / 2 - 0.1, -long, 0), m) for m in into)
            table.setdefault(q.id, []).append(('thread', bite))
            need = THIN.get(q.id, 0.85) * d
            if bite < need: self.say('THREAD', f'{q.label} holds over {bite:.1f}, it needs {need:.1f}')
            if end > TINY: self.say('THREAD', f'{q.label} meets the end of its hole ({end:.1f} mm3 too long)')
        self.facts['threads'] = {k: (v[0][0], round(min(b for _, b in v), 1), len(v)) for k, v in table.items()}

    # ---- 5. a tool reaches every screw, straight along it
    def tools(self):
        """A key with a shaft 7 across (6 for M2.5), free over 60, and behind it a handle 24 across over 80. For a nut a socket of 9 (M3) or 11 (M4), or a flat spanner from the side."""
        # when a screw is hidden in the closed box, it goes in while only these parts are there
        steps = {'F10': ('screen',), 'F11': ('screen',), 'F13': ('base',), 'F14n': ('back',), 'F16n': ('back',), 'F18n': ('back',), 'F15n': ('base',), 'F17n': ('base',)}
        later = {'F16n': ('13',)}  # these come after it
        out = {}
        for k, q in self.parts.items():
            owner = self.parts.get(f'{q.id[:-1]}.{q.n}') if q.name.startswith('Nut for') else q
            if not owner.screw: continue
            s, nut = owner.screw, owner is not q
            for loc in s.get('places') or [s['loc']]:
                tries = []  # (name, body that must be free, body of the handle)
                if nut:
                    d = s['d']; high = NUT[d][1]; z = -s['nut'] - high
                    tries.append(('socket', tube(loc, {3: 4.6, 4: 5.6}[d], z - 60, z + 0.2), tube(loc, 12, z - 140, z - 60)))
                    jaw = {3: 6, 4: 7.5}[d]
                    for turn in range(0, 360, 15):
                        flat = m3.Manifold.cube((48, 2 * jaw, high - 0.3)).translate((-2.5, -jaw, z + 0.05)).rotate((0, 0, turn)).transform(matrix(loc))
                        tries.append(('flat spanner', flat, None))
                else:
                    top = 0.05 if s['head'] == 'sunk' else HEAD[s['d']][1] + 0.05
                    tries.append(('any key', tube(loc, 3 if s['d'] < 3 else 3.5, top, 60), tube(loc, 12, 60, 140)))
                found, blocker = None, None
                for name, keys in (('box closed', list(self.parts)), ('on the desk', self.of(*steps.get(q.id, (q.module,))) + (self.named(['C2']) if nut else []))):
                    keys = [x for x in keys if x not in (k, owner.key) and self.parts[x].module != 'cable' and self.parts[x].id != 'C12' and self.parts[x].id not in later.get(q.id, ())]
                    for tool, body, handle in tries:
                        hit = self.hits(body, keys, 0.05)
                        if hit: blocker = blocker if name == 'box closed' and blocker else hit[0][1]; continue
                        found = (name, 'short key' if handle and self.hits(handle, keys, 0.05) and tool == 'any key' else tool); break
                    if found: break
                if found: out.setdefault(q.id, set()).add(found)
                else: self.say('TOOL', f'{q.label}: {self.label(blocker)} is in the way, also on the desk')
        self.facts['tools'] = {k: sorted(v) for k, v in out.items()}

    # ---- 6. what moves
    def sweep(self, name, moving, still, moves):
        """Moves a group step by step and looks what it meets."""
        body = m3.Manifold.batch_boolean([self.m[k] for k in moving], m3.OpType.Add)
        rest = m3.Manifold.batch_boolean([self.m[k] for k in still], m3.OpType.Add)
        for what, move in moves:
            v = self.overlap(move(body), rest)
            if v > TINY * 4:
                worst = max(((self.overlap(move(self.m[a]), self.m[b]), a, b) for a in moving for b in still), key=lambda x: x[0])
                self.say('MOVE', f'{name}, {what}: {self.label(worst[1])} meets {self.label(worst[2])}, {worst[0]:.1f} mm3')
                return False
        return True

    def moves(self):
        P, seen = self.p, {}
        up = {k: np.array(matrix(P.frame[k]))[:, 2] for k in P.frame}
        def along(v, steps): return [(f'{s:g} away', lambda b, s=s: b.translate(tuple(np.array(v) * s))) for s in steps]
        steps = (0.3, 1, 2, 4, 7, 11, 16, 22, 30, 40, 50, 65, 80, 100, 120)
        case_screws = self.named(['F3', 'F5'])
        field = [k for k in self.of('field', 'wheel') if k not in case_screws]
        screen = [k for k in self.of('screen') if k not in case_screws]
        low = self.of('shell', 'back', 'base', 'above')
        seen['field sheet with the wheel, straight off, screen sheet still on'] = self.sweep('field sheet off', field, low + screen, along(up['field'], steps))
        # the screen sheet: a little off, then it turns over its back edge or its joint edge
        y, z = P.crease
        def turned(a, off): return lambda b: b.translate(tuple(up['screen'] * off)).translate((0, -y, -z)).rotate((a, 0, 0)).translate((0, y, z))
        off = 5
        seen['screen sheet, 5 off and then turned up 50 degrees, field sheet away'] = self.sweep('screen sheet up', screen, low, along(up['screen'], (0.3, 1, 2, 3.5, 5)) + [(f'{a} degrees', turned(a, off)) for a in (1, 2, 4, 6, 9, 13, 18, 25, 32, 40, 50)])
        # the base: straight down, first without the test card, then with it
        floor_screws = self.named(['F2'])
        base = [k for k in self.of('base') if k not in floor_screws]
        closed = self.of('shell', 'back', 'field', 'wheel', 'screen')
        down = along((0, 0, -1), steps)
        if self.named(['5']):
            # the sockets of the card look out through the back wall, so it first slides towards the DJ
            gone, card, hub, slide = self.named(['25a', 'F15', 'F15n']), self.named(['5']), self.named(['13b', '14', '25']), self.s.card_slides
            seen[f'test card slides {slide:g} towards the DJ, strap, hub and two angles away'] = self.sweep('card slides', card, [k for k in closed + base if k not in gone], along((0, -1, 0), [slide * i / 4 for i in range(1, 5)]))
            kept = {k: self.m[k] for k in card}
            for k in card: self.m[k] = self.m[k].translate((0, -slide, 0))
            seen['base with the test card straight down, box closed'] = self.sweep('base down', base + card, closed, down)
            self.m.update(kept)
        else: seen['base down, box closed'] = self.sweep('base down', base, closed, down)
        # caps
        for id in ['K1', 'K2', 'K3', 'K4', 'K5', 'K6', 'K7', 'K8', 'K9']:
            k = self.named([id])
            if not k: continue
            q = self.parts[k[0]]; v = -up[q.module]
            own = {'19', '20'}  # the stem goes down with the cap
            still = [x for x in self.parts if x != k[0] and self.parts[x].id not in own and self.parts[x].module != 'cable']
            still = [x for x in still if self.parts[x].id != 'K13' and self.near(self.m[x], self.m[k[0]], 8)]
            seen[f'{q.name} pressed {q.press:g}'] = self.sweep(q.name, k, still, along(v, [q.press * i / 4 for i in range(1, 5)]))
            house = self.gap(self.m[k[0]].translate(tuple(v * q.press)), m3.Manifold.batch_boolean([self.m[x] for x in still if self.near(self.m[x], self.m[k[0]], 5)], m3.OpType.Add))
            self.facts.setdefault('air around a pressed cap', {})[q.name] = round(house, 2)
        cap = self.named(['K10'])
        if cap:
            still = [x for x in self.parts if x != cap[0] and self.parts[x].id != '21' and self.parts[x].module != 'cable' and self.near(self.m[x], self.m[cap[0]], 60)]
            a = matrix(P.frame['field'])[:, 1]
            seen['tempo cap over its whole way'] = self.sweep('tempo cap', cap, still, along(a, (-50, -40, -25, 25, 40, 50)))
        self.facts['moves'] = {k: v for k, v in seen.items() if v is not None}

    # ---- 7. rooms that must stay empty, and cables
    def rooms(self):
        mine = [k for k, q in self.parts.items() if q.id not in THEIRS and q.module not in ('cable',)]
        for r in self.p.data['rooms']:
            allowed = r.get('through') or []
            if 'screwdriver' in r['id']: continue  # a tool: see tools()
            for shape in self.p.prims(r['prims']):
                body = mesh(shape)
                for v, k in self.hits(body, mine):
                    q = self.parts[k]
                    if 'wheel' in r['id'] and q.module == 'wheel': continue
                    self.say('ROOM', f'{q.label} stands {v:.0f} mm3 in the room for {r["id"]}')
        near = []
        for c in self.of('cable'):
            for k in mine:
                if self.plugs(c, k) or not self.near(self.m[c], self.m[k], 0.5): continue
                g = self.gap(self.m[c], self.m[k], 0.5)
                if g < 0.5: near.append((g, c, k))
        for g, c, k in near: self.say('CABLE', f'{self.label(c)} is {g:.2f} from {self.label(k)}')

    # ---- 8. air
    def air(self):
        s, P = self.s, self.p
        ins = len(P.floor_vents) * pi * s.vent_floor[0] ** 2 / 4
        out = 2 * len(P.vents) * pi * s.vent_side[0] ** 2 / 4
        self.facts['air holes, mm2'] = {'in, floor': round(ins), 'out, sides': round(out)}
        for name, v in (('floor', ins), ('sides', out)):
            if v < AIR: self.say('AIR', f'the holes in the {name} give {v:.0f} mm2, the plan asks for {AIR}')

    # ---- 9. fingers and hands. Sizes from prototypes/industrial-design/SIZES.md: finger H1, hand H3
    def hands(self):
        """A finger of a large hand presses in the middle of a cap, and comes from the DJ at an angle. Behind it the hand, 96 across."""
        P = self.p
        F = matrix(P.frame['field'])
        near_by = {'the wheel': ['W1', 'W2', 'W3'], 'Loop Out': ['K4'], 'Cue': ['K1'], 'Play': ['K2'], 'the sheet and the front wall': ['C6', 'C3']}
        def body(x, y, z, slope, side, wide, hand=True):
            """Built on the sheet: the tip lies on the cap at (x, y, z)."""
            r = wide / 2
            ball = m3.Manifold.sphere(r, 40)
            a, b = radians(slope), radians(side)
            d = np.array([-sin(b) * cos(a), -cos(b) * cos(a), sin(a)])
            tip = np.array([x, y, z + r])
            finger = m3.Manifold.batch_hull([ball.translate(tuple(tip)), ball.translate(tuple(tip + d * 70))])
            if not hand: return finger.transform(F)
            back = tip + d * 70 + np.array([0, 0, 0])
            ball2 = m3.Manifold.sphere(14, 24)
            palm = m3.Manifold.batch_hull([ball2.translate(tuple(back + np.array([sx * (HAND / 2 - 14) * cos(b), sx * -(HAND / 2 - 14) * sin(b), 3]) + d * e)) for sx in (-1, 1) for e in (0, 85)])
            return (finger + palm).transform(F)
        worst = {}
        rough = {k: mesh(self.parts[k].shape, 0.1, 0.4) for ids in near_by.values() for k in self.named(ids)}
        for id, me in (('K1', 'Cue'), ('K2', 'Play')):
            x, y, w, *_ = P.keys[id]
            for slope in (25, 40, 60):
                for side in (-20, 0, 20):
                    for press, z in (('resting', P.cap_high), ('pressed', P.cap_high - self.s.travel)):
                        b = body(x, y, z, slope, side, FINGER)
                        for who, ids in near_by.items():
                            if who == me: continue
                            g = min(self.gap(b, rough[k], 40) for k in self.named(ids))
                            key = f'{me}, finger at {slope} degrees, to {who}'
                            if key not in worst or g < worst[key][0]: worst[key] = (round(g, 1), press, side)
        self.facts['finger and hand'] = worst
        for key, (g, press, side) in worst.items():
            if g <= 0.5 and 'at 25' not in key: self.say('HAND', f'{key}: touches ({press}, {side} degrees from the side)')
        # from edge to edge on the sheet
        keys = P.keys
        wheel_r = P.wheel.wheel / 2
        edge = {}
        for id, name in (('K1', 'Cue'), ('K2', 'Play')):
            x, y, w, *_ = keys[id]
            edge[f'{name} to the wheel'] = np.hypot(x - P.wx, y) - w / 2 - wheel_r
            edge[f'{name} to the front edge of the sheet'] = y - w / 2 + P.b['d'] / 2
            edge[f'{name} to the left edge of the box'] = x - w / 2 + P.W / 2
        edge['Cue to Loop Out'] = (keys['K4'][1] - keys['K4'][3] / 2) - (keys['K1'][1] + 20)
        edge['Cue to Play'] = keys['K1'][1] - keys['K2'][1] - 40
        edge['middle of Cue to middle of Play'] = keys['K1'][1] - keys['K2'][1]
        self.facts['from edge to edge'] = {k: round(float(v), 1) for k, v in edge.items()}
        for k, v in edge.items():
            if v < 6: self.say('HAND', f'{k}: {v:.1f}, a finger needs at least 6 (SIZES.md, S2)')

    def all(self):
        for f in (self.inside, self.close, self.held, self.threads, self.tools, self.moves, self.rooms, self.air, self.hands): f()
        return self.faults


FINGER, HAND = 23, 96  # H1 and H3 of a large man
AIR = 615  # mm² in, and as much out: hardware/inside/README.md
FREE = {'14'}  # lies on the cable
THIN = {'F7': 0.6, 'F13': 0.85}  # threads in the thin frame of the slider: 2 mm is all there is
THEIRS = {'1', '2', '5', '7', '9', '10', '13', '13b', '14', '15', '25', '25a', '12', '24'}  # compared with each other and with the cables by hardware/inside/check.ts


def exact(player, half=None):
    """The same question as inside(), asked of the true solids. Slow, so it can be asked in two halves."""
    c = Checker(player)
    found, n = [], 0
    for i, (a, b) in enumerate(c.pairs()):
        if half is not None and i % 2 != half: continue
        n += 1
        v = c.parts[a].shape.intersect(c.parts[b].shape).Volume()
        fast = c.overlap(c.m[a], c.m[b])
        if v > TINY and not c.bites(a, b) and not c.plugs(a, b): found.append(f'{c.label(a)} and {c.label(b)} share {v:.2f} mm3')
        if abs(v - fast) > max(1.0, 0.08 * max(v, fast)): found.append(f'the two ways disagree about {c.label(a)} and {c.label(b)}: exact {v:.2f}, fast {fast:.2f}')
    return n, found
