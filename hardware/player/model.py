"""One player, every part in its place. Change a number in Sizes, or on the command line of build.py, and everything else follows.

All lengths in mm. x runs to the right, y away from the DJ, z up from the table. The origin lies on the table in the middle of the box.
On a sheet: the same three directions, from the middle of its upper face, square to the sheet.

Where the numbers come from, so that none is written down twice:
  hardware/inside/model.ts   the outside of the box, and the place of every part inside, through place.ts
  prototypes/wheel/wheel.py  the whole wheel
  Sizes, below               the case, the caps, the trays and the screws
"""
import importlib.util
import json
import subprocess
import sys
from dataclasses import dataclass, field
from itertools import combinations
from math import atan2, cos, dist, hypot, pi, radians, sin, tan
from pathlib import Path

import cadquery as cq

HERE = Path(__file__).resolve().parent
_spec = importlib.util.spec_from_file_location('player_wheel', HERE.parents[1] / 'prototypes' / 'wheel' / 'wheel.py')
wheel_model = importlib.util.module_from_spec(_spec)
sys.modules['player_wheel'] = wheel_model
_spec.loader.exec_module(wheel_model)


@dataclass
class Sizes:
    # ---- what you choose
    front: float = 45  # height of the front edge above the table. 34 is meant for the box without the test sound card
    screen: str = '9'  # '7', '9' or '10' inch
    sound: str = 'card inside'  # 'card outside': the test sound card stands beside the box, on a USB cable. 'small card': later, a small one on the computer
    wheel: float = 190  # diameter
    move: dict = field(default_factory=dict)  # moves a cap on its sheet: {'K1': (0, 4)} puts Cue 4 further away from the DJ

    # ---- the case
    corner: float = 14  # round corners of the two sheets, on the outside
    corner_joint: float = 0.8  # and at the joint
    loose: float = 0.3  # air around the floor, so that it comes off
    foot: tuple = (11, 34, 20)  # radius of a foot, from the side of the box, from the front and back wall
    side_low: tuple = (10.5, 16.5)  # height of the lower screws in the sides: into the front blocks, into the others
    wall_up: tuple = (4, 4.5)  # the screws of the walls stand higher than those of the sides, so that no two threads meet: front, back
    high: float = 12  # from the top of a back corner block down to its upper screw in the side. The one in the wall is lower
    drill: tuple = (7, 6.5, 8, 10)  # how deep the holes for a thread go: from below, from the slope on top, from the front, into the ends of the bar. The others go through
    front_block: float = 15  # length of a front corner block along the side. The others are square
    wall_screw: float = 6.8  # from the side plate to the screws of the front and back wall: they pass beside the screws of the side
    corner_screw: float = 4.5  # from the side plate to the screws of the sheets
    corner_deep: float = 1  # and from the middle of a corner block outwards
    joint_screw: float = 5.5  # from the joint to the screws that go into the bar
    card_slides: float = 6.5  # how far the test sound card slides towards the DJ before the floor comes down with it
    vent_side: tuple = (3.4, 6.5, 15, 4)  # air holes in the sides: across, from one to the next, how many along, how many rows
    vent_floor: tuple = (4, 6.5)  # air holes in the floor under the wheel: across, from one to the next

    # ---- caps and trays. Heights count from the upper face of the sheet
    gap: float = 0.5  # air between a cap and the sheet
    plate: float = -7  # upper side of the floor of a tray: the switch clicks into it
    tray: float = 1.5  # thickness of that floor, as a Cherry MX switch needs it
    pocket: float = 0.9  # air between a cap and the wall of its tray
    rim: float = 1.0  # thickness of that wall
    cap_wall: float = 1.2
    cap_top: float = 1.5
    cap_over: float = 0.8  # from the stem of the switch up to the inside of the cap
    cap_low: float = -1.7  # lower edge of a cap that nobody presses
    travel: float = 4  # of the switch
    boss: tuple = (4, -10.5)  # where a screw goes into a tray: radius, lower end
    tempo_cap: tuple = (26, 22, 1, 13)  # across the way, along the way, from, to
    browse: tuple = (23, 1, 17.5)  # radius, from, to


# ---- what is bought. Sizes with their source are in PARTS.md
MX = {'hole': 14, 'flange': 15.63, 'flange_high': 1, 'house': 14, 'high': 6.6, 'stem': 10.2, 'below': 5, 'pins': 8.3}  # Cherry MX: heights from the plate it clicks into
STAB = {'at': 11.94, 'w': 6.7, 'd': 13.5, 'up': 5.5, 'down': 5}  # a stabiliser for a wide key: two small houses beside the switch. A guess
FADER = {'w': 16, 'long': 128, 'high': 8, 'pins': 3.5, 'neck': 8, 'tee': 18.5, 'thick': 1.2, 'lever': 8.2, 'tee_high': 4, 'screws': 120, 'travel': 100}  # ALPS RSA0N
ENCODER = {'w': 12.4, 'd': 13.2, 'body': 6, 'collar': 3.4, 'collar_top': 11, 'shaft': 3, 'end': 20, 'flat': 7, 'pins': 3.5, 'push': 0.5}  # ALPS EC12E24244 (the STEC12E08 of the shop), drawing LE212407. Heights from the board it is soldered to. It has no thread and no nut
BROWSE_BOARD = {'w': 34, 'd': 18, 'thick': 1.6, 'screws': 13, 'under': 7}  # ours: the screws left and right of the middle, and how far the board hangs under the sheet
HEAD = {2.5: (2.35, 1.4), 3: (2.85, 1.65), 4: (3.8, 2.2), 5: (4.75, 2.75)}  # ISO 7380: radius and height
NUT = {3: (6.01, 2.4), 4: (7.66, 3.2)}  # across the corners, height
SOUND = {'card inside': 'the test sound card is in the box', 'card outside': 'the test sound card stands beside the box', 'small card': 'later, a small sound card on the computer'}
TAP = {2.5: 2.05, 3: 2.5, 4: 3.3}  # drill for a thread
PASS = {2.5: 2.9, 3: 3.4, 4: 4.5}  # hole that a screw goes through

GUESS, PHOTO, SHOP, DRAWING, OURS = 'guess', 'photo', 'shop', 'drawing', 'ours'  # where the shape of a part comes from


@dataclass
class Part:
    id: str  # the part number. Never used twice, never changed
    n: int  # which one, when there are several
    name: str
    shape: cq.Shape
    module: str  # what it moves with: 'base', 'shell', 'back', 'above', 'screen', 'field', 'wheel', 'cable'
    holder: tuple = ()  # numbers of the parts that it must touch
    source: str = OURS
    note: str = ''  # what is not known
    colour: tuple = (0.72, 0.73, 0.75)
    screw: dict | None = None  # of a screw: thread, long, loc, head, into, nut
    press: float = 0  # how far down it goes when you press it

    @property
    def label(self): return f'{self.id}{f".{self.n}" if self.n else ""} {self.name}'
    @property
    def key(self): return f'{self.id}.{self.n}'


BLACK, GREY, STEEL, PRINT, GREEN, WHITE = (0.13, 0.13, 0.14), (0.72, 0.73, 0.75), (0.55, 0.57, 0.6), (0.24, 0.24, 0.27), (0.1, 0.4, 0.3), (0.86, 0.86, 0.84)


# ---- small tools

def place(choice: dict) -> dict:
    """Asks hardware/inside for the exact places. It takes a tenth of a second."""
    said = subprocess.run(['bun', str(HERE / 'place.ts'), json.dumps(choice)], capture_output=True, text=True, check=False)
    if said.returncode: raise SystemExit(f'place.ts failed: {said.stderr.strip()[-600:]}')
    return json.loads(said.stdout)


def at(x=0.0, y=0.0, z=0.0): return cq.Location(cq.Vector(x, y, z))
def block(x0, x1, y0, y1, z0, z1): return cq.Workplane('XY', origin=((x0 + x1) / 2, (y0 + y1) / 2, min(z0, z1))).rect(abs(x1 - x0), abs(y1 - y0)).extrude(abs(z1 - z0))
def rod(x, y, r, z0, z1): return cq.Workplane('XY', origin=(x, y, min(z0, z1))).circle(r).extrude(abs(z1 - z0))
def rounded(x, y, w, d, r, z0, z1): return block(x - w / 2, x + w / 2, y - d / 2, y + d / 2, z0, z1).edges('|Z').fillet(min(r, min(w, d) / 2 - 0.01))
def sunk(x, y, d, top): return wheel_model.sink([(x, y)], d, top)
def one(shape):
    """The solid inside a work plane, as one shape."""
    if not isinstance(shape, cq.Workplane): return shape
    solids = [s for v in shape.vals() for s in ([v] if isinstance(v, cq.Solid) else v.Solids())]
    return solids[0] if len(solids) == 1 else cq.Compound.makeCompound(solids)
def join(first, *more):
    for m in more: first = first.union(m)
    return first


def hull(points):
    """The convex body around a few points."""
    pts = []
    for p in points:
        if all(dist(p, q) > 1e-6 for q in pts): pts.append(tuple(p))
    V, sides = cq.Vector, {}
    for a, b, c in combinations(pts, 3):
        n = (V(*b) - V(*a)).cross(V(*c) - V(*a))
        if n.Length < 1e-9: continue
        n = n.normalized()
        away = [n.dot(V(*p) - V(*a)) for p in pts]
        if min(away) < -1e-4 and max(away) > 1e-4: continue
        if max(away) > 1e-4: n = n * -1
        sides[tuple(i for i, d in enumerate(away) if abs(d) <= 1e-4)] = n
    faces = []
    for on, n in sides.items():
        mid = sum((V(*pts[i]) for i in on), V(0, 0, 0)) * (1 / len(on))
        u = (V(*pts[on[0]]) - mid).normalized(); v = n.cross(u)
        ring = sorted(on, key=lambda i: atan2((V(*pts[i]) - mid).dot(v), (V(*pts[i]) - mid).dot(u)))
        faces.append(cq.Face.makeFromWires(cq.Wire.makePolygon([V(*pts[i]) for i in ring], close=True)))
    return cq.Solid.makeSolid(cq.Shell.makeShell(faces))


class Player:
    """Builds every part. `parts` is the list."""

    def __init__(self, sizes: Sizes | None = None, grooves=False):
        self.s = s = sizes or Sizes()
        self.data = d = place({'front': s.front, 'screen': s.screen, 'sound': 'card inside' if s.sound == 'card inside' else 'card outside'})
        if s.sound == 'card outside':  # the plan always puts the small sound card into the lower box
            for what in ('parts', 'rooms'): d[what] = [p for p in d[what] if 'small sound card' not in p['id'] and p['id'] != 'tall spacers']
        self.parts: list[Part] = []
        b, B = d['body'], d['BODY']
        self.t, self.e, self.W = B['sheet'], b['inner'], b['w']
        self.foot, self.floor = B['foot'], d['FLOOR']
        self.near, self.rear, self.wall_front, self.wall_back = -b['near'], -b['rear'], -b['wallFront'], -b['wallBack']  # y of the inner and outer faces of the two walls
        self.frame = {k: cq.Location(cq.Vector(0, -f['z'], f['y']), cq.Vector(1, 0, 0), f['tilt']) for k, f in b['frames'].items()}
        self.B, self.b = B, b
        self.crease = (-b['crease']['z'], b['crease']['y'])
        self.wx = d['wheelAt']
        self.wheel = wheel_model.Sizes(wheel=s.wheel)
        self.caps = {c['id']: c for c in d['caps']}
        self.case(); self.inside(); self.controls(); self.hang_wheel(grooves); self.cables()

    # ---- helpers that know the box

    def under(self, sheet, deep, y):
        """Height of the plane that lies `deep` under a sheet, straight above y."""
        f = self.b['frames'][sheet]; a = radians(f['tilt'])
        return f['y'] - deep / cos(a) + (f['z'] + y) * tan(a)

    def along(self, sheet, deep, y):
        """Where on the sheet the line `deep` under it meets y."""
        f = self.b['frames'][sheet]; a = radians(f['tilt'])
        return (y + f['z'] - deep * sin(a)) / cos(a)

    def add(self, id, name, shape, module, holder=(), n=0, on=None, **more):
        shape = one(shape)
        if on: shape = shape.moved(self.frame[on])
        self.parts.append(Part(id, n, name, shape, module, holder, **more))

    def screw(self, id, name, d, long, places, module, into, head='button', through=(), passes=(), nut=None, on=None, note='', source=DRAWING):
        """A screw for each place. A place is a Location: its origin lies under the head (countersunk: on the face), and the screw goes to its -z.
        `through`: what the head lies on. `passes`: what else it goes through. `nut`: how far down the nut begins; it lies on the last part of `passes`."""
        r, high = HEAD.get(d, (d, d / 2))
        shaft = cq.Workplane('XY').circle(d / 2).extrude(-long)
        if head == 'sunk': body = wheel_model.countersunk([(0, 0)], d, 0, long)
        else: body = shaft.union(cq.Workplane('XY').circle(r).extrude(high))
        first = sum(p.id == id for p in self.parts)
        for i, loc in enumerate(places):
            if on: loc = self.frame[on] * loc
            self.parts.append(Part(id, first + i + 1, name, one(body).moved(loc), module, tuple(through) or (into,), source, note, STEEL, {'d': d, 'long': long, 'loc': loc, 'head': head, 'into': into, 'nut': nut, 'passes': tuple(through) + tuple(passes)}))
            if nut is not None:
                across, tall = NUT[d]
                ring = cq.Workplane('XY', origin=(0, 0, -nut - tall)).polygon(6, across).circle(d / 2).extrude(tall)
                self.parts.append(Part(id + 'n', first + i + 1, f'Nut for {id}', one(ring).moved(loc), module, (id, (tuple(through) + tuple(passes))[-1]), DRAWING, '', STEEL))

    def prims(self, prims):
        """The simple bodies of hardware/inside, in the axes of this model."""
        out = []
        for p in prims:
            if 'hull' in p: out.append(hull([(x, -z, y) for x, y, z in p['hull']])); continue
            x, y, z = p['at']
            if 'box' in p:
                w, h, d = p['box']; s = cq.Workplane('XY').box(w, d, h)
            else:
                r, l = p['rod']; s = cq.Workplane({'x': 'YZ', 'y': 'XY', 'z': 'XZ'}[p['along']]).circle(r).extrude(l / 2, both=True)
            s = one(s).moved(at(x, -z, y))
            out.append(s.moved(self.frame[p['frame']]) if p.get('frame') else s)
        return out

    def of(self, id): return next((p for p in self.data['parts'] if p['id'] == id), None)
    def holes(self, where): return [h for h in self.data['holes'] if h['in'] == where]

    def cut(self, shape, holes, z0, z1, wall=False):
        """Cuts holes of hardware/inside. On a sheet and on the floor they go along z, on a wall along y."""
        for h in holes:
            (x, v), s = h['at'], h['shape']
            if h['id'] == 'front of the sound card': s = {**s, 'r': 2}  # with the 3 of the plan the corners of the card touch
            y = v if wall else -v
            tool = rod(x, y, s['d'] / 2, z0, z1) if 'd' in s else rounded(x, y, s['w'], s['h'], s.get('r') or 0.5, z0, z1)
            if wall: tool = cq.Workplane(obj=one(tool).moved(cq.Location(cq.Vector(0, self.rear, 0), cq.Vector(1, 0, 0), 90)))
            shape = shape.cut(tool)
        return shape

    # ---- the case

    def case(self):
        s, e, t, B, low = self.s, self.e, self.t, self.B, self.foot
        plate, wall, K = B['plate'], B['wall'], B['block']
        yc, zc = self.crease
        meet = zc - t
        self.bar_low = meet - B['bar']['h']
        deep = t + B['under']  # the top of a corner block lies this deep under the face of its sheet
        ys = {'front': self.near + K / 2, 'middle': yc, 'back': self.rear - K / 2}
        floor_y = {**ys, 'front': self.near + s.front_block - 4}  # the front block is longer: its screw from below stands behind the other three
        # where the lower faces of both sheets meet, seen from the side
        f, g = self.b['frames']['field'], self.b['frames']['screen']
        tf, tg = tan(radians(f['tilt'])), tan(radians(g['tilt']))
        y0 = (self.under('field', t, 0) - self.under('screen', t, 0)) / (tg - tf)
        ridge = (y0, self.under('field', t, y0))
        self.steel_way = []

        # the two screws of the outer corners of each sheet, on the sheet
        self.corner_at = {
            'field': self.along('field', deep, ys['front'] - s.corner_deep),
            'screen': self.along('screen', deep + 3, ys['back'] + s.corner_deep)}
        self.over = e - s.corner_screw  # x of all screws of the sheets
        joint = {'field': self.b['d'] / 2 - s.joint_screw, 'screen': -self.b['lean'] / 2 + s.joint_screw}

        # C9 C10 C11, the corner blocks. Front and back are sawn off along the slope of their sheet
        side_at = []  # (y, z) of the screws of a side plate
        back_top = min(self.under('screen', deep, ys['back'] + a * K / 2) for a in (-1, 1))
        wall_z = {'front': [s.side_low[0] + s.wall_up[0]], 'back': [s.side_low[1] + s.wall_up[1], back_top - s.high - s.wall_up[1]]}
        for i, sx in enumerate((-1, 1)):
            lr = 'left' if sx < 0 else 'right'
            x0, x1 = sorted((sx * (e - K), sx * e))
            for id, where, sheet in (('C9', 'front', 'field'), ('C10', 'middle', None), ('C11', 'back', 'screen')):
                y = ys[where]
                top = [self.under(sheet, deep, y + a * K / 2) for a in (-1, 1)] if sheet else [self.bar_low] * 2
                far = y - K / 2 + (s.front_block if where == 'front' else K)
                if where == 'front': top[1] = self.under(sheet, deep, far)
                b = cq.Workplane('YZ', origin=(x0, 0, 0)).polyline([(y - K / 2, self.floor), (far, self.floor), (far, top[1]), (y - K / 2, top[0])]).close().extrude(K)
                b = b.cut(rod(sx * (e - K / 2), floor_y[where], TAP[3] / 2, self.floor - 1, self.floor + s.drill[0]))  # floor screw
                for z in [s.side_low[0 if where == 'front' else 1]] + ([back_top - s.high] if where == 'back' else []):
                    b = b.cut(cq.Workplane('YZ', origin=(sx * e, y, z)).circle(TAP[3] / 2).extrude(-sx * K))  # side screw, its hole goes through
                    if not i: side_at.append((y, z))
                for z in wall_z.get(where, ()): b = b.cut(cq.Workplane('XZ', origin=(sx * (e - s.wall_screw), self.near if where == 'front' else self.rear, z)).circle(TAP[3] / 2).extrude(-s.drill[2] if where == 'front' else K))
                if sheet: b = b.cut(cq.Workplane(obj=one(rod(sx * self.over, self.corner_at[sheet], TAP[3] / 2, -deep - s.drill[1], -deep + 3)).moved(self.frame[sheet])))
                self.add(id, f'Corner block, {where} {lr}', b, 'shell', ('C4' if sx < 0 else 'C5',), n=i + 1)
        self.side_at, self.back_top, self.ys = side_at, back_top, ys

        # C8, the bar under the joint
        bf, bb = yc - B['bar']['front'], yc + B['bar']['back']
        bar = cq.Workplane('YZ', origin=(-e, 0, 0)).polyline([(bf, self.bar_low), (bb, self.bar_low), (bb, self.under('screen', t, bb)), ridge, (bf, self.under('field', t, bf))]).close().extrude(2 * e)
        self.bar_screw = (yc, self.bar_low + B['bar']['h'] / 2)
        for sx in (-1, 1):
            bar = bar.cut(cq.Workplane('YZ', origin=(sx * e, *self.bar_screw)).circle(TAP[3] / 2).extrude(-sx * s.drill[3]))
            for sheet in ('field', 'screen'): bar = bar.cut(cq.Workplane(obj=one(rod(sx * self.over, joint[sheet], TAP[3] / 2, -t - 16, -t + 3)).moved(self.frame[sheet])))
        self.add('C8', 'Bar under the joint', bar, 'shell', ('C4', 'C5', 'C10'), note='two slopes on top: milled, or printed for the first rough player')

        # C4 C5, the sides, over the whole depth. The walls stand between them
        top_back = self.under('screen', t, self.wall_back)
        out = [(self.wall_front, low), (self.wall_back, low), (self.wall_back, top_back), ridge, (self.wall_front, self.under('field', t, self.wall_front))]
        d, pitch, along_, rows = s.vent_side
        self.vents = [(y, z) for i in range(along_) for j in range(rows) for y in [self.wall_back - 22 - i * pitch] for z in [self.under('screen', t, y) - 13 - j * pitch]
                      if y > yc + 24 and z > 17 and all(hypot(y - a, z - c) > 5.5 for a, c in side_at + [self.bar_screw])]
        for i, sx in enumerate((-1, 1)):
            b = cq.Workplane('YZ', origin=(sx * e if sx > 0 else -e - plate, 0, 0)).polyline(out).close().extrude(plate)
            hole = cq.Workplane('YZ', origin=(sx * e - 10, 0, 0))
            b = b.cut(hole.pushPoints(side_at + [self.bar_screw]).circle(PASS[3] / 2).extrude(20)).cut(hole.pushPoints(self.vents).circle(d / 2).extrude(20))
            self.add('C4' if sx < 0 else 'C5', f'{"Left" if sx < 0 else "Right"} side', b, 'shell', ('C9', 'C10', 'C11', 'C8'))

        # C3 C2, the two walls
        front = block(-e, e, self.wall_front, self.near, low, self.under('field', t, self.wall_front))
        back = block(-e, e, self.rear, self.wall_back, low, self.under('screen', t, self.rear))
        self.wall_at = {where: [(sx * (e - s.wall_screw), z) for sx in (-1, 1) for z in zs] for where, zs in wall_z.items()}
        through = lambda pts, r: cq.Workplane('XZ').pushPoints(pts).circle(r).extrude(400, both=True)
        spare = next((h for h in self.holes('back wall') if h['id'].startswith('kept for later')), None)
        self.cover_at = [(spare['at'][0] + a * 9.5, spare['at'][1] + a * 12) for a in (-1, 1)] if spare else []
        back = self.cut(back, self.holes('back wall'), -20, 20, wall=True).cut(through(self.wall_at['back'] + self.cover_at, PASS[3] / 2))
        self.add('C3', 'Front wall', front.cut(through(self.wall_at['front'], PASS[3] / 2)), 'shell', ('C9',))
        self.add('C2', 'Back wall', back, 'shell', ('C11',))

        # C1, the floor: the base that comes off
        loose, (fr, fx, fy) = s.loose, s.foot
        floor = block(-e + loose, e - loose, self.near + loose, self.rear - loose, low, self.floor)
        floor = self.cut(floor, self.holes('floor'), 0, 20)
        block_at = [(sx * (e - K / 2), y) for sx in (-1, 1) for y in floor_y.values()]
        for x, y in block_at: floor = floor.cut(rod(x, y, PASS[3] / 2, 0, 20))
        vd, vp = s.vent_floor
        mid = self.frame['field'].toTuple()[0][1]
        nx, ny = 6, int((self.B['field']['d'] / 2 - 26) // vp)
        self.floor_vents = [(-6 + (i - (nx - 1) / 2) * vp, mid + 14 - j * vp) for i in range(nx) for j in range(ny)]
        self.floor_vents = [p for p in self.floor_vents if p[1] > self.near + 24]
        floor = floor.cut(cq.Workplane('XY').pushPoints(self.floor_vents).circle(vd / 2).extrude(20))
        self.add('C1', 'Floor, the base that comes off', floor, 'base', ('C9', 'C10', 'C11'))
        feet = [(a * (self.W / 2 - fx), y) for a in (-1, 1) for y in (self.wall_front + fy, self.wall_back - fy)]
        for i, (x, y) in enumerate(feet): self.add('C12', 'Foot, stuck on', rod(x, y, fr, 0, low), 'base', ('C1',), n=i + 1, source=GUESS, note='any rubber foot 22 across and 4 high', colour=BLACK)

        # C6 C7, the two sheets
        self.sheet_holes = {}
        for id, name, sheet, deep_, out_ in (('C6', 'Field sheet', 'field', self.b['d'], -1), ('C7', 'Screen sheet', 'screen', self.b['lean'], 1)):
            W, D = self.W, deep_
            b = block(-W / 2, W / 2, -D / 2, D / 2, -t, 0)
            b = b.edges('|Z').edges('<Y' if out_ < 0 else '>Y').fillet(s.corner).edges('|Z').edges('>Y' if out_ < 0 else '<Y').fillet(s.corner_joint)
            for sx in (-1, 1):
                for y in (self.corner_at[sheet], joint[sheet]): b = b.cut(rod(sx * self.over, y, PASS[3] / 2, -t - 1, 1)).cut(sunk(sx * self.over, y, 3, 0))
            self.sheet_holes[sheet] = b
        self.joint_at = joint

        # the screws of the case
        turn = lambda x, y, z, axis, angle: cq.Location(cq.Vector(x, y, z), cq.Vector(*axis), angle)
        sides = [turn(sx * (e + plate), y, z, (0, 1, 0), sx * 90) for sx in (-1, 1) for y, z in side_at]
        self.screw('F1', 'Screw M3 x 8, button head', 3, 8, sides[:4] + sides[4:], 'shell', 'C9 C10 C11', through=('C4', 'C5'))
        self.screw('F1', 'Screw M3 x 8, button head', 3, 8, [turn(sx * (e + plate), *self.bar_screw, (0, 1, 0), sx * 90) for sx in (-1, 1)], 'shell', 'C8', through=('C4', 'C5'))
        self.screw('F1', 'Screw M3 x 8, button head', 3, 8, [turn(x, self.wall_front, z, (1, 0, 0), 90) for x, z in self.wall_at['front']], 'shell', 'C9', through=('C3',))
        self.screw('F1', 'Screw M3 x 8, button head', 3, 8, [turn(x, self.wall_back, z, (1, 0, 0), -90) for x, z in self.wall_at['back']], 'shell', 'C11', through=('C2',))
        self.screw('F2', 'Screw M3 x 8, button head, for the floor', 3, 8, [turn(x, y, low, (1, 0, 0), 180) for x, y in block_at], 'base', 'C9 C10 C11', through=('C1',))
        for sheet, id, corner in (('field', 'C6', 'C9'), ('screen', 'C7', 'C11')):
            module, B_ = sheet, B['under']
            self.screw('F3', 'Screw M3 x 16, countersunk', 3, 16, [at(sx * self.over, self.corner_at[sheet]) for sx in (-1, 1)], module, corner, 'sunk', through=(id,), on=sheet)
            for sx in (-1, 1):
                n = sum(p.id == 'F4' for p in self.parts) + 1
                self.add('F4', f'Spacer for M3, {B_:g} long, 6 across', rod(sx * self.over, self.corner_at[sheet], 3, -t - B_, -t).cut(rod(sx * self.over, self.corner_at[sheet], 1.6, -t - B_ - 1, 0)), 'shell', (id, corner), n=n, on=sheet, source=DRAWING, colour=STEEL)
            self.screw('F5', 'Screw M3 x 8, countersunk, at the joint', 3, 8, [at(sx * self.over, joint[sheet]) for sx in (-1, 1)], module, 'C8', 'sunk', through=(id,), on=sheet)
        if spare:
            x, z = spare['at']
            cover = block(x - 13, x + 13, self.wall_back, self.wall_back + 2, z - 15.5, z + 15.5).cut(through(self.cover_at, PASS[3] / 2))
            self.add('C13', 'Cover of the spare round hole', cover, 'back', ('C2',))
            self.screw('F18', 'Screw M3 x 8 with a nut, for the cover', 3, 8, [turn(x, self.wall_back + 2, z, (1, 0, 0), -90) for x, z in self.cover_at], 'back', '', through=('C13',), passes=('C2',), nut=5)

    # ---- what hardware/inside has placed

    def inside(self):
        t, low = self.t, self.foot
        up = lambda x, z, y=low: cq.Location(cq.Vector(x, -z, y), cq.Vector(1, 0, 0), 180)
        def take(name, id, title, module, holder, source, note='', colour=GREEN, keep=lambda p: True, cut=None):
            p = self.of(name)
            if not p: return
            shape = cq.Workplane(obj=cq.Compound.makeCompound(self.prims([q for q in p['prims'] if keep(q)])))
            solids = shape.vals()[0].Solids()
            whole = cq.Workplane(obj=solids[0])
            for more in solids[1:]: whole = whole.union(cq.Workplane(obj=more))
            if cut is not None: whole = whole.cut(cut)
            self.add(id, title, whole, module, holder, source=source, note=note, colour=colour)

        floor_holes = {h['id']: h for h in self.holes('floor')}
        spots = lambda word: [h['at'] for k, h in floor_holes.items() if k.startswith(word)]
        pi_at, board_at = spots('computer'), spots('control board')
        pins = lambda list_, d: join(*[rod(x, -z, d / 2, -5, 80) for x, z in list_])

        take('computer', '1', 'Computer, Raspberry Pi 5', 'base', ('22',), DRAWING, 'outline only', cut=pins(pi_at, 2.7))
        take('cooler', '2', 'Cooler', 'base', ('1',), DRAWING, 'outline only', GREY)
        lift = 6
        for i, (x, z) in enumerate(pi_at + board_at):
            self.add('22', 'Spacer M2.5, 6 long', rod(x, -z, 2.75, self.floor, self.floor + lift).cut(rod(x, -z, TAP[2.5] / 2, 0, 40)), 'base', ('C1',), n=i + 1, source=GUESS, note='5.5 across is a guess, the length is from the shop', colour=(0.8, 0.65, 0.3))
        self.screw('F12', 'Screw M2.5 x 6, button head, from below', 2.5, 6, [up(x, z) for x, z in pi_at + board_at], 'base', '22', through=('C1',))
        tall = self.of('small sound card'); over = 16 if tall else 0
        if tall:
            for i, (x, z) in enumerate(pi_at):
                z0 = self.floor + lift + 1.4
                self.add('27a', 'Tall spacer M2.5, 16 long, with a thread below', rod(x, -z, 2.75, z0, z0 + over).cut(rod(x, -z, TAP[2.5] / 2, z0 + 8, z0 + 40)), 'base', ('1',), n=i + 1, source=GUESS, note='5.5 across is a guess. Its thread below, into 22, is not drawn', colour=(0.8, 0.65, 0.3))
            computer = next(p for p in self.parts if p.id == '1').shape
            take('small sound card', '27', 'Small sound card on the computer', 'base', ('27a', '1'), DRAWING, 'outline only. Its sound cables, the 5 V of the screen and the way of the flat cable (10) are not worked out', cut=pins(pi_at, 2.7).union(join(*[rod(x, -z, 3, self.floor + lift + 19, 80) for x, z in pi_at])).union(cq.Workplane(obj=computer)))  # 6 across around each hole stays free, as on every such board
        self.screw('F13', 'Screw M2.5 x 4, button head, on top', 2.5, 4, [at(x, -z, self.floor + lift + 1.4 + (over + 1.6 if tall else 0)) for x, z in pi_at], 'base', '27a' if tall else '22', through=('27',) if tall else ('1',))
        self.screw('F13', 'Screw M2.5 x 4, button head, on top', 2.5, 4, [at(x, -z, self.floor + lift + 1.6) for x, z in board_at], 'base', '22', through=('16',))

        # 16, the button board. Nobody has drawn its carrier: a plain board of the agreed size, with the Pico and the six plugs on it
        xs, zs = [a for a, _ in board_at], [b for _, b in board_at]
        x0, x1, y0, y1, z0 = min(xs) - 4, max(xs) + 4, -max(zs) - 4, -min(zs) + 4, self.floor + lift
        board = block(x0, x1, y0, y1, z0, z0 + 1.6).cut(pins(board_at, 2.7))
        wide = x1 - x0 > y1 - y0
        pico = block(x0 + 1, x0 + 52, (y0 + y1) / 2 - 10.5, (y0 + y1) / 2 + 10.5, z0 + 1.6, z0 + 12) if wide else block((x0 + x1) / 2 - 10.5, (x0 + x1) / 2 + 10.5, y0 + 1, y0 + 52, z0 + 1.6, z0 + 12)
        self.add('16', 'Button board: Pico 2 H on a carrier', board.union(pico), 'base', ('22',), source=GUESS, note='nobody has drawn the carrier. Its size, holes and plugs are agreed, not real', colour=GREEN)

        clamp = floor_holes['power clamp']['at']
        take('power clamp', '24', 'Clamp of the power cable, on a spacer of 5', 'base', ('C1',), GUESS, 'the thickness of the cable is from a photo. One screw holds it, so a pull can turn it: a drop of glue under it stops that', WHITE, keep=lambda q: 'rod' not in q, cut=rod(clamp[0], -clamp[1], 2.15, 0, 60))
        self.screw('F17', 'Screw M4 x 16 with a nut, for the power clamp', 4, 16, [up(*clamp)], 'base', '', through=('C1',), passes=('24',), nut=11)

        if self.of('sound card'):
            take('sound card', '5', 'Test sound card, Behringer UM2', 'above', ('C1',), PHOTO, 'height, depth and sockets from a photo, 1 to 2 more or less. Measure it before anything is cut', BLACK)
            take('strap', '25', 'Strap over the sound card', 'above', ('5',), GUESS, 'thickness', BLACK)
            stops = spots('stop')
            take('stops', '25a', 'Two small angles behind the sound card', 'above', ('C1',), GUESS, 'any angle 15 x 15 x 2', GREY, cut=pins(stops, 3.4))
            self.screw('F15', 'Screw M3 x 8 with a nut, for the angles', 3, 8, [up(x, z) for x, z in stops], 'above', '', through=('C1',), passes=('25a',), nut=5)
        take('hub', '13b', 'Small USB hub', 'above', ('TAPE',), PHOTO, 'its size comes from one photo. Tape holds it on the strap', BLACK)
        take('joint in the cable of the hub', '14', 'Joint in the cable of the hub', 'above', (), GUESS, 'two plugs in each other', BLACK)
        ports = [h for h in self.holes('screen sheet') if h['id'].endswith('for music')]
        if ports:  # the plan draws them as blocks that are wider than their holes: here a narrower nose goes through the sheet
            above = one(block(-300, 300, -300, 300, -t - 0.2, 20)).moved(self.frame['screen'])
            noses = one(join(*[rounded(h['at'][0], -h['at'][1], h['shape']['w'] - 0.6, h['shape']['h'] - 0.6, h['shape']['r'], -20, 40) for h in ports])).moved(self.frame['screen'])
            shave = cq.Workplane(obj=above).cut(noses)
            take('music sockets', '13', 'Music sockets, USB-A and USB-C', 'back', ('15',), PHOTO, 'every size comes from one photo. The nose in the sheet is a guess: the plan makes the socket 18 x 11 and its hole 16.8 x 10. Measure the real ones before the holes are cut', BLACK, cut=shave)
        sockets = self.of('music sockets')
        bracket_at = [h['at'] for h in self.holes('back wall') if h['id'].startswith('socket clamp')]
        across = lambda pts, r: cq.Workplane('XZ').pushPoints(pts).circle(r).extrude(400, both=True)
        if sockets:
            tool = across(bracket_at, 1.8)
            for q in self.prims(sockets['prims']): tool = tool.union(cq.Workplane(obj=q))
            take('socket clamp', '15', 'Bracket of the music sockets', 'back', ('C2',), GUESS, 'a room that holds the sockets. Draw it after they are measured. Its strength is not calculated', PRINT, cut=tool)
            self.screw('F16', 'Screw M3 x 10 with a nut, for the bracket', 3, 10, [cq.Location(cq.Vector(x, self.wall_back, z), cq.Vector(1, 0, 0), -90) for x, z in bracket_at], 'back', '', through=('C2',), passes=('15',), nut=7)
        sound = [h['at'] for h in self.holes('back wall') if h['id'].startswith('screw of the')]
        sound_at = [cq.Location(cq.Vector(x, self.wall_back + 5, z), cq.Vector(1, 0, 0), -90) for x, z in sound]
        take('sound sockets', '7', 'Two sound sockets for the mixer', 'back', ('C2',), DRAWING, 'outline only', BLACK, keep=lambda q: not ('rod' in q and q['rod'][0] < 2), cut=join(across(sound, 1.65), *[cq.Workplane(obj=one(sunk(0, 0, 3, 0)).moved(l)) for l in sound_at]))
        self.screw('F14', 'Screw M3 x 12, countersunk, with a nut, for the sound sockets', 3, 12, sound_at, 'back', '', 'sunk', through=('7',), passes=('C2',), nut=8)

        # 9 12, the screen on its two bars, with F8 to F11
        
        spots_ = [(h['at'][0], -h['at'][1]) for h in self.holes('screen sheet') if h['id'].startswith('bar ')]
        posts = self.data['screen']['posts']; deep = posts['deep']
        px = [self.data['glassAt'] + posts['at'][0] + a * 29 for a in (-1, 1)]
        post_y = sorted({y for _, y in spots_})
        G = self.data['screen']; gx = self.data['glassAt']
        ring = block(gx - G['w'] / 2 - 1, gx + G['w'] / 2 + 1, -G['d'] / 2 - 1, G['d'] / 2 + 1, -3, 2).cut(rounded(gx, 0, G['w'], G['d'], 3, -4, 3))  # corners of the glass
        threads = join(ring, *[rod(x, y, TAP[2.5] / 2, -deep - 1, -deep + 4) for x in px for y in post_y])
        take('screen', '9', f"Screen, {G['name']}", 'screen', ('12',), DRAWING, 'outline only. The size of the screen is still open. The depth of the threads in its posts is a guess', BLACK, cut=cq.Workplane(obj=one(threads).moved(self.frame['screen'])))
        for i, y in enumerate(sorted({y for _, y in spots_}, reverse=True)):
            xs = sorted(x for x, yy in spots_ if yy == y)
            bar = block(xs[0] - 3.4, xs[1] + 3.4, y - 7.5, y + 7.5, -deep - 3, -deep)
            for x in xs + px: bar = bar.cut(rod(x, y, 1.6, -deep - 4, 0))
            self.add('12', f'Steel bar behind the screen, {"back" if not i else "front"}', bar, 'screen', ('F9', '9'), n=i + 1, on='screen', colour=STEEL)
        for i, (x, y) in enumerate(spots_): self.add('F9', f'Spacer with an M3 thread, {deep - t:.1f} long', rod(x, y, 3.2, -deep, -t).cut(rod(x, y, TAP[3] / 2, -deep - 1, 0)), 'screen', ('C7',), n=i + 1, on='screen', source=GUESS, note='cut to length after the posts of the real screen are measured', colour=STEEL)
        behind = lambda x, y: cq.Location(cq.Vector(x, y, -deep - 3), cq.Vector(1, 0, 0), 180)
        self.screw('F8', 'Screw M3 x 8, countersunk, for the screen', 3, 8, [at(x, y) for x, y in spots_], 'screen', 'F9', 'sunk', through=('C7',), on='screen')
        self.screw('F10', 'Screw M3 x 8, button head, bar onto its spacer', 3, 8, [behind(x, y) for x, y in spots_], 'screen', 'F9', through=('12',), on='screen')
        self.screw('F11', 'Screw M2.5 x 6, bar onto the screen', 2.5, 6, [behind(x, y) for x in px for y in sorted({y for _, y in spots_})], 'screen', '9', through=('12',), on='screen', source=GUESS, note='M2.5 or M3, as the maker of the screen says')
        c7 = self.sheet_holes['screen']
        c7 = self.cut(c7, [h for h in self.holes('screen sheet')], -t - 1, 1)
        for x, y in spots_: c7 = c7.cut(sunk(x, y, 3, 0))
        self.sheet_holes['screen'] = c7

        p = self.of('flat cable')
        # the plan draws it into the socket CAM/DISP 0 of the computer. The maker of the screen uses CAM/DISP 1, 6.3 further to the right
        first = max(q[0] for h in p['prims'] for q in h['hull'])
        p = {'prims': [{**h, 'hull': [[q[0] + (6.3 if q[0] > first - 1 else 0), *q[1:]] for q in h['hull']]} for h in p['prims']]}
        for i, q in enumerate(self.prims(p['prims'])): self.add('10', 'Flat cable of the screen', q, 'cable', (), n=i + 1, source=GUESS, note='its way is a plan', colour=WHITE)

    # ---- caps, trays, switches, knob and slider

    def cap_place(self, id, key):
        c = self.caps[key]; dx, dy = self.s.move.get(id, (0, 0))
        return c['at'][0] + dx, -c['at'][1] + dy, c['w'], c['d'], c['round']

    def pocket(self, x, y, w, d, round_, more, z0, z1, r=4):
        return rod(x, y, w / 2 + more, z0, z1) if round_ else rounded(x, y, w + 2 * more, d + 2 * more, min(r + more, (min(w, d) / 2 + more) * 0.95), z0, z1)

    def controls(self):
        s, t = self.s, self.t
        names = {'K1': ('key Cue', 'Cue'), 'K2': ('key Play', 'Play'), 'K3': ('key Loop in', 'Loop In'), 'K4': ('key Loop out', 'Loop Out / Exit'), 'K5': ('key 4 beat', '4 beat / halve'), 'K6': ('key 8 beat', '8 beat / double'), 'K7': ('key Jump back', 'Jump back'), 'K8': ('key Jump ahead', 'Jump ahead')}
        c6, c7 = self.sheet_holes['field'], self.sheet_holes['screen']
        stem_top = s.plate + MX['stem']
        ceiling = stem_top + s.cap_over  # inside of the cap
        high = ceiling + s.cap_top
        self.cap_high = high
        keys, on_field, on_screen = {}, [], []
        for id, (key, name) in names.items():
            x, y, w, d, round_ = keys[id] = self.cap_place(id, key)
            sheet = 'field' if key not in ('key Jump back', 'key Jump ahead') else 'screen'
            opening = self.pocket(x, y, w, d, round_, s.gap, -t - 1, 1)
            if sheet == 'field': c6 = c6.cut(opening); on_field.append(id)
            else: c7 = c7.cut(opening); on_screen.append(id)
            wide = w > 30
            cap = self.pocket(x, y, w, d, round_, 0, s.cap_low, high).edges('>Z').chamfer(0.5).cut(self.pocket(x, y, w, d, round_, -s.cap_wall, s.cap_low - 1, ceiling, r=1.6))  # nearly sharp corners inside: the switch is square
            stems = [x] + ([x - STAB['at'], x + STAB['at']] if wide else [])
            for sx in stems: cap = cap.union(rod(sx, y, 2.8, stem_top - 3.6, ceiling + 0.1)).cut(block(sx - 2.05, sx + 2.05, y - 0.65, y + 0.65, 0 - 20, stem_top)).cut(block(sx - 0.65, sx + 0.65, y - 2.05, y + 2.05, -20, stem_top))
            self.add(id, f'Cap, {name}', cap, sheet, ('19', 'K13') if wide else ('19',), on=sheet, colour=(0.95, 0.55, 0.2) if id == 'K1' else (0.35, 0.75, 0.4) if id == 'K2' else PRINT, press=s.travel, note='no legend and no light drawn yet' if id in ('K1', 'K2') else 'no legend drawn yet')
            p = s.plate
            switch = block(x - 7, x + 7, y - 7, y + 7, p - MX['below'], p).union(block(x - MX['flange'] / 2, x + MX['flange'] / 2, y - MX['flange'] / 2, y + MX['flange'] / 2, p, p + MX['flange_high'])).union(block(x - 7, x + 7, y - 7, y + 7, p, p + MX['high']).edges('>Z').chamfer(1.4))
            switch = switch.union(block(x - 2, x + 2, y - 0.6, y + 0.6, p + 6, stem_top)).union(block(x - 0.6, x + 0.6, y - 2, y + 2, p + 6, stem_top))
            for px_, py_ in ((-3.81, 2.54), (2.54, 5.08)): switch = switch.union(rod(x + px_, y + py_, 0.75, p - MX['pins'], p - MX['below'] + 0.5))
            tray = 'K11' if sheet == 'field' else 'K12'
            self.add('19', f'Switch under {name}', switch, sheet, (tray,), n=int(id[1:]), on=sheet, source=DRAWING, note='simple outline', colour=(0.75, 0.2, 0.2))
            if wide:
                stab = join(*[block(x + a * STAB['at'] - STAB['w'] / 2, x + a * STAB['at'] + STAB['w'] / 2, y - STAB['d'] / 2, y + STAB['d'] / 2, p - STAB['down'], p + STAB['up'] - 1.5) for a in (-1, 1)], *[block(x + a * STAB['at'] - STAB['w'] / 2 - 0.5, x + a * STAB['at'] + STAB['w'] / 2 + 0.5, y - STAB['d'] / 2 - 0.5, y + STAB['d'] / 2 + 0.5, p, p + 0.6) for a in (-1, 1)],
                            *[block(x + a * STAB['at'] - u, x + a * STAB['at'] + u, y - v, y + v, p, stem_top) for a in (-1, 1) for u, v in ((2, 0.6), (0.6, 2))])
                self.add('K13', f'Stabiliser under {name}', stab, sheet, (tray,), n=int(id[1:]), on=sheet, source=GUESS, note='a cap wider than two keys tilts on one switch. This is how keyboards solve it. Try it before anything is made', colour=WHITE)
        self.keys = keys

        def tray(ids, extra, bosses, z=-t):
            """Pockets for the caps in one printed piece, with a floor for the switches."""
            low = s.plate - s.tray
            body = join(*[self.pocket(*keys[i], s.pocket + s.rim, low, z) for i in ids], *extra(low, z), *[rod(x, y, s.boss[0], s.boss[1], z) for x, y in bosses])
            for i in ids:
                x, y, w, *_ = keys[i]
                body = body.cut(self.pocket(*keys[i], s.pocket, s.plate, z + 1)).cut(block(x - 7, x + 7, y - 7, y + 7, low - 5, 0))
                if w > 30:
                    for a in (-1, 1): body = body.cut(block(x + a * STAB['at'] - STAB['w'] / 2 - 0.1, x + a * STAB['at'] + STAB['w'] / 2 + 0.1, y - STAB['d'] / 2 - 0.1, y + STAB['d'] / 2 + 0.1, low - 5, 0))
            for x, y in bosses: body = body.cut(rod(x, y, TAP[3] / 2, s.boss[1] - 1, z + 1))
            return body

        click = f'the switches click into square holes of 14.0 in a floor of {s.tray:g}. Print one hole and try one switch first'
        # K11, one tray for the six keys on the left
        col = self.data['column']; K = keys
        half = 20 + s.pocket + s.rim
        rows = lambda a, b: (min(K[a][1], K[b][1]), max(K[a][1], K[b][1]))
        between = lambda a, b: (K[a][1] - K[a][3] / 2 + K[b][1] + K[b][3] / 2) / 2  # the middle of the free metal between two rows
        gaps = {'beats': between('K5', 'K3'), 'loops': between('K3', 'K4'), 'cue': between('K4', 'K1'), 'play': between('K1', 'K2')}
        near_play = K['K2'][1] - 18
        bosses = [(col - 15, gaps['beats']), (col + 15, gaps['beats']), (col, gaps['loops']), (col - 17, gaps['cue']), (col + 17, gaps['cue']), (col - 17.5, gaps['play']), (col + 17.5, gaps['play']), (K['K2'][0] + 18, near_play)]
        spine = lambda low, z: [block(col - half, col + half, rows('K1', 'K2')[0], K['K5'][1], low, z), block(K['K2'][0], K['K2'][0] + 18 + 2, near_play - 2, K['K2'][1], low, z)]
        self.add('K11', 'Tray under the six left keys', tray(on_field, spine, bosses), 'field', ('C6',), on='field', colour=PRINT, note=click)
        # K12, one for the two jump keys
        jy, ax = K['K7'][1], self.data['browse']
        jb = [(ax, jy - 6), (ax - 24, jy + 8.5 + 7), (ax + 24, jy + 8.5 + 7)]
        way = block(ax - 4.5, ax + 4.5, jy - 2, jy + 30, -20, -t)  # the cable of Browse passes here
        self.add('K12', 'Tray under the two jump keys', tray(on_screen, lambda low, z: [block(ax - 17.5, ax + 17.5, jy - 10.4, jy + 10.4, low, z), block(ax - 28, ax + 28, jy + 8, jy + 8.5 + 7, low, z)], jb).cut(way), 'screen', ('C7',), on='screen', colour=PRINT, note=click)
        self.screw('F6', 'Screw M3 x 10, countersunk, for the trays', 3, 10, [at(*b) for b in bosses], 'field', 'K11', 'sunk', through=('C6',), on='field')
        self.screw('F6', 'Screw M3 x 10, countersunk, for the trays', 3, 10, [at(*b) for b in jb], 'screen', 'K12', 'sunk', through=('C7',), on='screen')
        for b in bosses: c6 = c6.cut(rod(*b, PASS[3] / 2, -t - 1, 1)).cut(sunk(*b, 3, 0))
        for b in jb: c7 = c7.cut(rod(*b, PASS[3] / 2, -t - 1, 1)).cut(sunk(*b, 3, 0))
        self.tray_screws = {'field': bosses, 'screen': jb}

        # 21 K10, the tempo slider and its cap
        F = FADER; dx, dy = s.move.get('K10', (0, 0)); x, y = self.data['slider'] + dx, dy
        top = -t
        fader = block(x - F['w'] / 2, x + F['w'] / 2, y - F['long'] / 2, y + F['long'] / 2, top - F['high'], top)
        for a in (-1, 1): fader = fader.cut(rod(x, y + a * F['screws'] / 2, TAP[3] / 2, top - 5, top + 1))
        lever = block(x - F['thick'] / 2, x + F['thick'] / 2, y - F['neck'] / 2, y + F['neck'] / 2, top - 1, top + F['lever'] - F['tee_high'] + 0.5).union(block(x - F['thick'] / 2, x + F['thick'] / 2, y - F['tee'] / 2, y + F['tee'] / 2, top + F['lever'] - F['tee_high'], top + F['lever']))
        fader = fader.union(lever)
        for py_ in (-60, 60): fader = fader.union(block(x - 4, x + 4, y + py_ - 1, y + py_ + 1, top - F['high'] - F['pins'], top - F['high'] + 0.5))
        self.add('21', 'Tempo slider, ALPS RSA0N12, travel 100', fader, 'field', ('C6',), on='field', source=DRAWING, note='what is under its frame at the two screws is not in the drawing: look before you put in longer screws', colour=STEEL)
        self.screw('F7', 'Screw M3 x 6, countersunk, for the slider', 3, 6, [at(x, y + a * F['screws'] / 2) for a in (-1, 1)], 'field', '21', 'sunk', through=('C6',), on='field', source=GUESS, note='the maker warns that a long screw blocks the lever, and gives no length. Measure the metal with the thread on the real slider')
        slot = F['travel'] + F['neck'] + 2
        c6 = c6.cut(rounded(x, y, 3, slot, 1.4, -t - 1, 1))
        for a in (-1, 1): c6 = c6.cut(rod(x, y + a * F['screws'] / 2, PASS[3] / 2, -t - 1, 1)).cut(sunk(x, y + a * F['screws'] / 2, 3, 0))
        w, l, z0, z1 = s.tempo_cap
        tee = top + F['lever']
        cap = rounded(x, y, w, l, 2, z0, z1).edges('>Z').chamfer(0.7).cut(block(x - F['thick'] / 2 - 0.05, x + F['thick'] / 2 + 0.05, y - F['tee'] / 2 - 0.1, y + F['tee'] / 2 + 0.1, z0 - 1, tee + 0.1))
        self.add('K10', 'Tempo cap', cap, 'field', ('21',), on='field', colour=PRINT)
        self.fader_at = (x, y)

        # 20 K9, Browse. The knob inside has no thread, so it is soldered to a small board, and two screws under the knob hold the board
        E, O = ENCODER, BROWSE_BOARD; dx, dy = s.move.get('K9', (0, 0)); x, y = ax + dx, -self.caps['Browse knob']['at'][1] + dy
        self.browse_at = (x, y); z = -t - O['under']; w, d = E['w'], E['d']  # z: the upper side of the board
        enc = block(x - w / 2, x + w / 2, y - d / 2, y + d / 2, z, z + E['body']).union(rod(x, y, E['collar'], z, z + E['collar_top']))
        enc = enc.union(rod(x, y, E['shaft'], z, z + E['end']).cut(block(x - 4, x + 4, y + 1.5, y + 4, z + E['end'] - E['flat'], z + E['end'] + 1)))
        pins = [(-2.5, -7.5), (0, -7.5), (2.5, -7.5), (-2.5, 7), (2.5, 7)]
        for a, b in pins: enc = enc.union(rod(x + a, y + b, 0.4, z - E['pins'], z + 1)).union(block(x + a - 0.25, x + a + 0.25, y + (b if b < 0 else 6), y + (-6 if b < 0 else b), z + 0.3, z + 0.8))
        for a in (-1, 1): enc = enc.union(block(x + a * 6.1, x + a * 7, y - 1, y + 1, z - E['pins'], z + 3))
        self.add('20', 'Turn and push knob inside Browse, ALPS EC12E', enc, 'screen', ('20b',), on='screen', source=DRAWING, note='it has no thread and no nut: it must be soldered to 20b. One with a thread of its own would need no board, but another hole', colour=GREEN)
        board = block(x - O['w'] / 2, x + O['w'] / 2, y - O['d'] / 2, y + O['d'] / 2, z - O['thick'], z)
        for a, b in pins: board = board.cut(rod(x + a, y + b, 0.5, z - 5, z + 1))
        screws = [(x - O['screws'], y), (x + O['screws'], y)]
        for a in (-1, 1): board = board.cut(block(x + a * 5.6, x + a * 7.6, y - 1.05, y + 1.05, z - 5, z + 1)).cut(rod(x + a * O['screws'], y, PASS[3] / 2, z - 5, z + 1))
        self.add('20b', 'Small board under Browse', board, 'screen', ('F20',), on='screen', source=OURS, note='circuit board 1.6 thick, holes as in the drawing of the maker. Its copper is not drawn: solder the five wires to the pins', colour=GREEN)
        for i, (a, b) in enumerate(screws):
            self.add('F20', f"Spacer for M3, {O['under']:g} long, 6 across", rod(a, b, 3, z, -t).cut(rod(a, b, 1.6, z - 1, 1)), 'screen', ('C7',), n=i + 1, on='screen', source=DRAWING, colour=STEEL)
            c7 = c7.cut(rod(a, b, PASS[3] / 2, -t - 1, 1)).cut(sunk(a, b, 3, 0))
        self.screw('F19', 'Screw M3 x 16, countersunk, with a nut, for the board of Browse', 3, 16, [at(*b) for b in screws], 'screen', '', 'sunk', through=('C7',), passes=('F20', '20b'), nut=t + O['under'] + O['thick'], on='screen')
        r, z0, z1 = s.browse; top_ = z + E['end']
        bore = rod(x, y, E['shaft'] + 0.05, z0 - 1, top_).cut(block(x - 4, x + 4, y + 1.55, y + 4, top_ - E['flat'], top_ + 1))
        knob = rod(x, y, r, z0, z1).edges('>Z').chamfer(0.8).cut(rod(x, y, E['collar'] + 0.5, z0 - 1, z + E['collar_top'] + E['push'] + 0.7)).cut(bore)
        self.add('K9', 'Browse knob, 46 across', knob, 'screen', ('20',), on='screen', colour=GREY, press=E['push'])
        c7 = c7.cut(rod(x, y, E['collar'] + 0.6, -t - 1, 1))
        self.sheet_holes.update(field=c6, screen=c7)

    # ---- the wheel of prototypes/wheel, and the sheets with all their holes

    def hang_wheel(self, grooves):
        t, w = self.t, self.wheel
        c6 = self.sheet_holes['field'].cut(rod(self.wx, 0, w.hole_r, -t - 1, 1))
        for x, y in w.mounts: c6 = c6.cut(rod(self.wx + x, y, 2.2, -t - 1, 1)).cut(sunk(self.wx + x, y, 4, 0))
        self.add('C6', 'Field sheet', c6, 'field', ('C3', 'C4', 'C5', 'C8'), on='field')
        self.add('C7', 'Screen sheet', self.sheet_holes['screen'], 'screen', ('C2', 'C4', 'C5', 'C8'), on='screen')
        hang = self.frame['field'] * at(self.wx, 0, 0)
        self.wheel_parts = wheel_model.parts(w)
        for p in self.wheel_parts:
            shape = wheel_model.carrier(w, grooves=True).val() if grooves and p.id == 'W2' else p.shape
            self.parts.append(Part(p.id, 0, p.name, shape.moved(hang), 'wheel', ('C6',) if p.id == 'M1' else (), DRAWING if p.how == 'bought' else OURS, '', wheel_model.COLOUR[p.material]))
        self.parts[-1].screw = {'passes': ('C6', 'M1'), 'd': 4, 'long': 14, 'loc': None, 'head': 'sunk', 'into': 'B3', 'nut': None, 'places': [hang * at(x, y) for x, y in w.mounts]}

    # ---- cables: round, along the way that hardware/inside gives them

    def cables(self):
        for n, c in enumerate(self.data['cables']):
            pts = [cq.Vector(x, -z, y) for x, y, z in c['points']]
            for id, sheet in {'Browse and Jump': [('K9', 'screen')], 'tempo': [('K10', 'field')]}.get(c['id'], ()):  # the end follows a control that was moved
                away = (self.frame[sheet] * at(*self.s.move.get(id, (0, 0)))).toTuple()[0]; zero = self.frame[sheet].toTuple()[0]
                pts[0] = pts[0] + cq.Vector(*away) - cq.Vector(*zero)
            pieces = [cq.Solid.makeCylinder(c['r'], (b - a).Length, a, b - a) for a, b in zip(pts, pts[1:]) if (b - a).Length > 1e-3]
            self.parts.append(Part(str(c['no']), 50 + n, f"Cable: {c['id']}", cq.Compound.makeCompound(pieces), 'cable', (), GUESS, 'its way is a plan, its smallest bend is a guess', BLACK))


def tally(parts):
    """How many of each number there are."""
    out = {}
    for p in parts: out.setdefault(p.id, []).append(p)
    return out


def short(q, count):
    """A short name for one number, without left, right or the name of one key."""
    name = q.name.removeprefix('Cap, ') if q.name.startswith('Cap, ') else q.name.split(',')[0].replace(' with a nut', '')
    if q.id == '19': name = 'Key switch'
    if q.id == 'K13': name = 'Stabiliser'
    if q.id in ('C9', 'C10', 'C11'): name = q.name.replace(' left', '').replace(' right', '')
    return f'{name}{f", {count} pieces" if count > 1 else ""}'
