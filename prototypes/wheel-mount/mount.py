# /// script
# requires-python = ">=3.11,<3.14"
# dependencies = ["cadquery==2.8.0"]
# ///
"""The middle of the player, to print and try: two bearing seats, the holder of the angle chip, arms to the four screws of the wheel, and small samples to try first.

All lengths in mm, in the same places as in ../wheel/wheel.py: the origin is the middle of the wheel on the top face of the front sheet, z up, y away from the DJ.
What belongs to the wheel (bearings, heights, screw places) is read from there. Only what is new stands in `Mount`.
"""
import sys
from dataclasses import dataclass, field
from math import cos, radians, sqrt
from pathlib import Path

import cadquery as cq

HERE = Path(__file__).resolve().parent
WHEEL = HERE.parent / 'wheel'
sys.path.append(str(WHEEL))  # at the end: the wheel has a draw.py and a check.py too
from wheel import Sizes, bolts, box, cone, countersunk, nuts, polar, ring, rods, sheet, together, turned  # noqa: E402

M3 = {'flat': 5.5, 'high': 2.4}  # nuts, DIN 934: from flat to flat, height
M4 = {'flat': 7.0, 'high': 3.2}


@dataclass
class Mount:
    w: Sizes = field(default_factory=Sizes)

    # ---- the fits. One file is made for each number, so that you can choose without a CAD program
    seats: tuple = (24.0, 24.1, 24.2, 24.3, 24.4)  # drawn width of a bearing seat. The bearing is 24
    pegs: tuple = (11.7, 11.8, 11.9, 12.0, 12.1)  # drawn thickness of the test axle. The bearing has a hole of 12
    collars: tuple = (34.2, 34.3, 34.4)  # drawn width of the holder's hole. The tube of the plate is 34

    # ---- the plate and the cup
    half: float = 50  # half the width of the plate
    corner: float = 8
    ledge: float = 1.75  # the outer ring of a bearing lies on a ledge this wide, as in the housing B1
    lead: float = 0.5  # the mouth of a seat is a little wider, so that the bearing finds its way
    hole3: float = 3.4  # holes for M3 and M4. The free 0.4 lets the cup find its place
    hole4: float = 4.4
    nut_free: float = 0.3  # a nut pocket is this much wider than the nut
    nut_deep: float = 2.6  # pocket of an M3 nut
    grip: float = 3.4  # plastic of the cup between its foot and its four nuts

    # ---- arms and legs. Both use the same two holes in each corner of the plate
    at: tuple = (54.5, 62.5)  # places of the two screws, from the middle
    arm_in: float = 50
    arm_wide: float = 20
    arm_past: float = 8  # how far an arm goes on behind its M4 screw
    step: float = 68  # from here on an arm is as deep as the plate
    leg: tuple = (17, 14, 25)  # along the corner, across, height
    leg_nut: float = 3  # plastic above the nut in a leg

    # ---- the test axle, the bar on it and the post beside it
    pin: tuple = (20, 1.9, 1.5)  # two pins below the bar: place, radius, length
    bar: tuple = (12, 12)  # width, height
    bar_nut: float = 8  # plastic between the axle and the nut in the bar
    bolt: float = 40  # M4, countersunk, from below through cap, axle and bar
    cap_hole: float = 4.6  # radius of the wide mouth in the cap, for the head of that screw. The norm allows a head up to 9 across, and most are 8
    post_gap: float = 1.5  # free space between the post and the bar. With less, a loose axle lets the bar down onto the post, and you measure too little

    # ---- the distance from the magnet to the chip
    shims: tuple = (0.2, 0.2, 0.4)

    # ---- the four samples
    sample_high: float = 6
    nut_try: tuple = (0.2, 0.3, 0.4)

    @property
    def corners(self): return (45, 135, 225, 315)
    @property
    def corner_screws(self): return [polar(r, a) for a in self.corners for r in self.at]
    @property
    def table(self): return self.w.base_low - self.leg[2]
    @property
    def lever(self):
        """How much the edge of the wheel moves up and down for each mm of free space in one seat."""
        return self.w.r / self.w.apart


@dataclass
class Piece:
    id: str
    name: str
    shape: cq.Workplane
    flip: bool = False  # printed upside down
    count: int = 1  # how many to print
    turns: bool = False
    fit: str = ''  # the number of a fit, when there is a file for each
    group: str = 'mount'  # 'samples', 'mount' or 'test'


def hexes(at, flat, low, high, turn=0):
    return cq.Workplane('XY', origin=(0, 0, low)).pushPoints(list(at)).polygon(6, flat / cos(radians(30))).extrude(high - low) if not turn else \
        together([hexes([(0, 0)], flat, low, high).rotate((0, 0, 0), (0, 0, 1), turn).translate((x, y, 0)) for x, y in at])


def notches(count, r, low, high, middle=-90, apart=9, deep=1.0):
    """Small grooves in a round rim, to tell the files of one part from each other."""
    one = cq.Workplane('XY', origin=(0, 0, low)).center(r, 0).rect(2 * deep, 1.2).extrude(high - low)
    return together([one.rotate((0, 0, 0), (0, 0, 1), middle + (i - (count - 1) / 2) * apart) for i in range(count)])


def edge_notches(count, x, y, low, high, apart=5, deep=1.0):
    """The same in a straight edge that runs along x."""
    return cq.Workplane('XY', origin=(0, 0, low)).pushPoints([(x + (i - (count - 1) / 2) * apart, y) for i in range(count)]).rect(1.2, 2 * deep).extrude(high - low)


def mouth(r, face, inside, lead):
    """The wider mouth of a seat: it opens at height `face` and ends towards `inside`."""
    s = 1 if inside > face else -1
    return turned((0, face - s * 0.01), (r + lead, face - s * 0.01), (r, face + s * lead), (0, face + s * lead))


# ---- the mount

def plate(m, seat, mark=0):
    """P1. The middle of the base plate B3 and the lower half of the housing B1 in one piece."""
    w, H = m.w, m.half
    b, stop = w.bearing[1], w.lower + w.spring
    out = box(2 * H, 2 * H, w.base_low, w.base_top).edges('|Z').fillet(m.corner).union(ring(0, w.tube, w.lower_end, w.base_low + 1))
    out = out.cut(ring(0, b - m.ledge, stop - 1, w.base_top + 1)).cut(ring(0, seat / 2, w.lower_end - 1, stop)).cut(mouth(seat / 2, w.lower_end, stop, m.lead))
    out = out.cut(rods([*w.foot_screws, *w.cup_screws, *w.legs, *m.corner_screws], m.hole3 / 2, w.base_low - 1, w.base_top + 1))
    out = out.cut(hexes(w.cup_screws, M3['flat'] + m.nut_free, w.base_top - m.nut_deep, w.base_top + 1))
    out = out.cut(rods([(-w.plunger[1], 0)], w.plunger[0] + 0.6, w.base_low - 1, w.base_top + 1))
    return out.cut(edge_notches(mark, 0, -H, w.base_low - 1, w.base_top + 1)) if mark else out


def cup(m, seat, mark=0):
    """P2. The upper half of the housing. Four screws in holes that are a little too wide: so the axle can line up both seats before you tighten them."""
    w = m.w
    b, top = w.bearing[1], w.upper - 0.2
    out = ring(b - m.ledge, w.foot[0], w.base_top, top).cut(ring(0, seat / 2, w.upper - w.bearing[2], top + 1)).cut(mouth(seat / 2, top, w.upper - w.bearing[2], m.lead))
    out = out.cut(rods(w.foot_screws, m.hole3 / 2, w.base_top - 1, top + 1)).cut(hexes(w.foot_screws, M3['flat'] + m.nut_free, w.base_top + m.grip, top + 1))
    brake = [(-w.plunger[1], 0)]
    out = out.cut(rods(brake, m.hole4 / 2, w.base_top - 1, top + 1)).cut(hexes(brake, M4['flat'] + m.nut_free, w.base_top - 1, w.base_top + M4['high'] + 0.2))
    return out.cut(notches(mark, w.foot[0], w.base_top - 1, top + 1)) if mark else out


def holder(m, hole, real):
    """P3. The holder S1 of the wheel, as it is. For the wider holes, only more is taken away around the tube."""
    w = m.w
    return real.cut(ring(0, hole / 2, w.lower_end - 0.3, w.base_low + 1))


def shim(m, thick, low):
    w = m.w
    return box(2 * w.cup, 2 * w.cup, low, low + thick).edges('|Z').fillet(3).cut(ring(0, w.tube + 0.3, low - 1, low + thick + 1)).cut(rods(w.cup_screws, m.hole3 / 2, low - 1, low + thick + 1))


def arm(m, angle=0):
    """P5. From a corner of the plate to one of the four screws of the wheel (M2). It is spacer M1 and plate in one."""
    w, end = m.w, m.w.mount_at * sqrt(2)
    top, mid, low, W = -w.sheet, w.base_top, w.base_low, m.arm_wide
    long = lambda x1, z1, z2: box(end + m.arm_past - x1, W, z1, z2, ((x1 + end + m.arm_past) / 2, 0)).edges('|Z and >X').fillet(W / 2 - 2)
    out = long(m.arm_in, mid, top).union(long(m.step, low, mid + 0.5))
    out = out.cut(rods([(end, 0)], m.hole4 / 2, low - 1, top + 1)).cut(hexes([(end, 0)], M4['flat'] + m.nut_free, low - 1, mid))
    screws = [(r, 0) for r in m.at]
    out = out.cut(rods(screws, m.hole3 / 2, mid - 1, top + 1)).cut(hexes(screws, M3['flat'] + m.nut_free, top - m.nut_deep, top + 1, 30))
    return out.rotate((0, 0, 0), (0, 0, 1), angle)


def leg(m, angle=0):
    """P6. Stands on the table in place of an arm. The nuts slide in from the side."""
    w, (long, wide, high) = m.w, m.leg
    top, x = w.base_low, m.arm_in + m.leg[0] / 2
    out = box(long, wide, top - high, top, (x, 0)).edges('|Z').fillet(3)
    flat, nut = M3['flat'] + m.nut_free, top - m.leg_nut
    for r in m.at: out = out.cut(rods([(r, 0)], m.hole3 / 2, top - 10, top + 1)).cut(box(flat, wide / 2 + 1 + 3.4, nut - M3['high'] - 0.3, nut, (r, (3.4 - wide / 2 - 1) / 2)))
    return out.rotate((0, 0, 0), (0, 0, 1), angle)


# ---- for the tests: an axle without metal, a bar as long as the wheel is wide, and a post

def axle(m, peg, mark=0):
    """P7. Stands for the turned axle A1: the same flange, shoulder and length. One long M4 bolt presses it together, so its layers can't pull apart."""
    w, r = m.w, peg / 2
    (fr, ft), (sr, sh), top = w.flange, w.shoulder, w.seat
    out = turned((0, top), (fr, top), (fr, top - ft), (sr, top - ft), (sr, w.upper), (r, w.upper), (r, w.lower_end + m.lead), (r - m.lead, w.lower_end), (0, w.lower_end))
    out = out.cut(rods([(0, 0)], m.hole4 / 2, w.lower_end - 1, top + 1)).cut(rods([polar(m.pin[0], a) for a in (0, 90, 180, 270)], m.pin[1] + 0.2, top - ft - 1, top + 1))
    out = out.cut(cone(0, 0, m.hole4 / 2 - 0.01, w.lower_end + 0.5, 2.7, w.lower_end - 0.01))  # room for the head of the long screw
    return out.cut(notches(mark, fr, top - ft - 1, top + 1)) if mark else out


def cap(m):
    """P8. Holds the lower bearing in place of the circlip A4. Its lower face is where the magnet will be."""
    w = m.w
    return ring(m.hole4 / 2, w.shoulder[0], w.axle_low, w.lower_end).cut(cone(0, 0, m.cap_hole - 2.2, w.axle_low + 2.2, m.cap_hole + 0.1, w.axle_low - 0.1))


def bar(m):
    """P9. Reaches the edge of the wheel on both sides. End A has a groove."""
    w, (wide, high), (at, r, long) = m.w, m.bar, m.pin
    low = w.seat
    out = box(w.wheel, wide, low, low + high).edges('|Z').fillet(2).cut(rods([(0, 0)], m.hole4 / 2, low - 1, low + high + 1)).cut(hexes([(0, 0)], M4['flat'] + m.nut_free, low + m.bar_nut, low + high + 1))
    return out.union(rods([(-at, 0), (at, 0)], r, low - long, low + 0.5)).cut(box(2, wide + 2, low + high - 1, low + high + 1, (w.r - 14, 0)))


def board(m):
    """P10. A stand-in for the sensor board S2 with its chip S3, to try the holder before you buy one."""
    w = m.w
    (wide, front, back, thick), (hx, hy), (cx, cy, ch) = w.sensor, w.sensor_holes, w.chip
    return box(wide, front + back, w.sensor_low, w.sensor_top, (0, (back - front) / 2)).cut(rods([(-hx, -hy), (hx, -hy)], 1.6, w.sensor_low - 1, w.sensor_top + 1)).union(box(cx, cy, w.sensor_top - 0.5, w.sensor_top + ch))


def post(m, angle=0):
    """P11. Stands on the table under one end of the bar."""
    w = m.w
    return box(16, 12, m.table, w.seat - m.post_gap, (w.r - 2, 0)).edges('|Z').fillet(2).rotate((0, 0, 0), (0, 0, 1), angle)


# ---- the samples. Each lies flat at z = 0

def seat_ring(m, seat, mark):
    """Q1. As thick as the tube of the plate, because a printer makes a thin ring in another size than a thick one. Open on both sides: a bearing that sticks comes out again."""
    h, r = m.sample_high, seat / 2
    return ring(r, m.w.tube, 0, h).cut(mouth(r, 0, h, m.lead)).cut(mouth(r, h, 0, m.lead)).cut(notches(mark, m.w.tube, -1, h + 1))


def peg(m, thick, mark):
    """Q2. A piece of the test axle on a foot."""
    r, foot = thick / 2, 3
    return turned((0, 0), (10, 0), (10, foot), (r, foot), (r, foot + 8 - m.lead), (r - m.lead, foot + 8), (0, foot + 8)).cut(rods([(0, 0)], m.hole4 / 2, -1, foot + 9)).cut(notches(mark, 10, -1, foot + 1, apart=22))


def collar(m, hole, mark):
    """Q3. The upper rim of the holder. Try it on the tube of the plate."""
    C, h = m.w.cup, m.sample_high
    return box(2 * C, 2 * C, 0, h).edges('|Z').fillet(3).cut(ring(0, hole / 2, -1, h + 1)).cut(rods(m.w.cup_screws, m.hole3 / 2, -1, h + 1)).cut(edge_notches(mark, C - 6 if mark > 1 else C - 5, -C, -1, h + 1, 3, 0.8))


def nut_tile(m):
    """Q4. Pockets for M3 nuts in front and for M4 nuts behind, from tight on the left to loose on the right."""
    out = box(48, 28, 0, 6).edges('|Z').fillet(3)
    for i, free in enumerate(m.nut_try):
        x = (i - 1) * 15
        out = out.cut(rods([(x, -6.5)], m.hole3 / 2, -1, 7)).cut(hexes([(x, -6.5)], M3['flat'] + free, 6 - m.nut_deep, 7))
        out = out.cut(rods([(x, 6)], m.hole4 / 2, -1, 7)).cut(hexes([(x, 6)], M4['flat'] + free, 6 - M4['high'] - 0.2, 7))
        out = out.cut(edge_notches(i + 1, x, -14, -1, 7, 3))
    return out


# ---- everything together

def real_parts():
    """The parts of the wheel, from its finished 3D file. Nothing is calculated again."""
    a = cq.Assembly.importStep(str(WHEEL / 'out/wheel-190.step'))
    return {c.name.split(' ')[0]: (c.name.split(' ', 1)[1], c.obj) for c in a.children}


def usual(m):
    """The fit in the middle of each row. The check and the drawings use it."""
    return {'P1': f'{m.seats[len(m.seats) // 2]:.1f}', 'P2': f'{m.seats[len(m.seats) // 2]:.1f}', 'P3': f'{m.collars[0]:.1f}', 'P7': f'{m.pegs[len(m.pegs) // 2]:.1f}'}


def pieces(m, real, ids=None, one=False):
    """The parts to print, in their places in the player (the samples at z = 0). `ids`: only these. `one`: of each part only the usual fit."""
    out, low = [], m.w.base_low
    def add(id, name, make, fit='', **more):
        if ids and id not in ids or one and fit and usual(m).get(id, fit) != fit: return
        out.append(Piece(id, name, make(), fit=fit, **more))
    def each(id, name, values, make, **more):
        for i, v in enumerate(values): add(id, name, lambda: make(v, i + 1), f'{v:.1f}' + (' again' if v in values[:i] else ''), **more)
    each('Q1', 'Seat ring', m.seats, lambda v, i: seat_ring(m, v, i), group='samples')
    each('Q2', 'Peg', m.pegs, lambda v, i: peg(m, v, i), group='samples')
    each('Q3', 'Collar', m.collars, lambda v, i: collar(m, v, i), group='samples')
    add('Q4', 'Nut tile', lambda: nut_tile(m), group='samples')
    each('P1', 'Plate with the lower seat', m.seats, lambda v, i: plate(m, v, i), flip=True)
    each('P2', 'Cup with the upper seat', m.seats, lambda v, i: cup(m, v, i))
    each('P3', 'Holder of the angle chip', m.collars, lambda v, i: holder(m, v, cq.Workplane(obj=real['S1'][1])))
    each('P4', 'Shim', m.shims, lambda v, i: shim(m, v, low))
    add('P5', 'Arm', lambda: arm(m), flip=True, count=4)
    add('P6', 'Leg', lambda: leg(m), count=4, group='test')
    each('P7', 'Test axle', m.pegs, lambda v, i: axle(m, v, i), flip=True, turns=True, group='test')
    add('P8', 'End cap of the test axle', lambda: cap(m), flip=True, turns=True, group='test')
    add('P9', 'Test bar', lambda: bar(m), flip=True, turns=True, group='test')
    add('P10', 'Stand-in for the sensor board', lambda: board(m), group='test')
    add('P11', 'Post', lambda: post(m), group='test')
    return out


def screws(m, shims=0.0):
    """The screws and nuts as solids: { id: (name, shape, where it must go through) }."""
    w, low = m.w, m.w.base_low
    head = lambda at, d, long, r, h: bolts(at, d, low - h, h + long, r, h, down=False)
    nut3 = lambda at, z: nuts(at, 1.5, M3['flat'] / cos(radians(30)), z, M3['high'])
    nut4 = lambda at, z: nuts(at, 2, M4['flat'] / cos(radians(30)), z, M4['high'])
    s1_head = low + 3.5 - 16  # as S4 in the wheel
    deep = w.axle_low + m.cap_hole - 4  # a head 8 across goes this far into the cap
    # in an arm or a leg a nut stands as its pocket does, turned with its corner
    turned_nut = lambda at, z, size, r, turn: together([nuts([(x, 0)], r, size['flat'] / cos(radians(30)), z, size['high']).rotate((x, 0, 0), (x, 0, 1), turn).rotate((0, 0, 0), (0, 0, 1), a) for a in m.corners for x in at])
    return {
        'G1': ('4 x M3 x 10 for the cup', head(w.foot_screws, 3, 10, 2.85, 1.7), nut3(w.foot_screws, w.base_top + m.grip)),
        'G2': ('4 x M3 x 16 for the holder', bolts(w.cup_screws, 3, s1_head - 1.7 - shims, 17.7, 2.85, 1.7, down=False), nut3(w.cup_screws, w.base_top - m.nut_deep)),
        'G3': ('8 x M3 x 10 for the arms', head(m.corner_screws, 3, 10, 2.85, 1.7), turned_nut(m.at, -w.sheet - m.nut_deep, M3, 1.5, 30)),
        'G3 legs': ('8 x M3 x 10 for the legs', bolts(m.corner_screws, 3, w.base_top + 1.7, 11.7, 2.85, 1.7), turned_nut(m.at, low - m.leg_nut - M3['high'], M3, 1.5, 30)),
        'G4': ('4 x M4 x 14, countersunk, the same as M2', countersunk(w.mounts, 4, 0, 14), turned_nut([w.mount_at * sqrt(2)], w.base_top - M4['high'], M4, 2, 0)),
        'G5': ('1 x M4 x 40, countersunk, through the test axle', cone(0, 0, 2, deep + 2, 4, deep).union(rods([(0, 0)], 2, deep + 1.9, deep + m.bolt)), nut4([(0, 0)], w.seat + m.bar_nut)),
    }


def laid(p):
    """A part as it lies on the printer: the right way up and on z = 0. A part around the axle keeps the axle at x = 0, y = 0, so its seat can be measured in the file."""
    s = p.shape.val() if isinstance(p.shape, cq.Workplane) else p.shape
    if p.flip: s = s.rotate(cq.Vector(0, 0, 0), cq.Vector(1, 0, 0), 180)
    b = s.BoundingBox()
    beside = p.id in ('P5', 'P6', 'P11')
    return s.translate(cq.Vector(-(b.xmin + b.xmax) / 2 if beside else 0, -(b.ymin + b.ymax) / 2 if beside else 0, -b.zmin))


def file_name(p): return f"{p.id}-{p.name.lower().replace(' ', '-')}{'-' + p.fit.replace(' ', '-') if p.fit else ''}{f'-print-{p.count}' if p.count > 1 else ''}.stl"


def wobble(m, seat_gap=0.0, inside=0.0):
    """How far the edge of the wheel goes up and down, by calculation, when no spring takes the free space away. `seat_gap`: free space in ONE seat, across. `inside`: free space inside EACH bearing, across."""
    return (seat_gap + 2 * inside) * m.lever
