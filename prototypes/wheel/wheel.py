# /// script
# requires-python = ">=3.11,<3.14"
# dependencies = ["cadquery==2.8.0"]
# ///
"""The wheel of one player: every size in one place, and every part drawn from it.

All lengths in mm. The origin is the middle of the wheel on the TOP face of the front sheet:
x runs right, y away from the DJ, z up, square to the sheet. The front sheet leans 3 degrees, and all of this leans with it.
Change `wheel` in Sizes, or run `build.py --wheel 200`. Everything else follows.
"""
from dataclasses import dataclass, field
from math import cos, pi, radians, sin, sqrt

import cadquery as cq


@dataclass
class Sizes:
    wheel: float = 190  # diameter. The one number to change

    # the box around it, from the second round of the body
    sheet: float = 4  # thickness of the front sheet
    gap: float = 1.3  # free space around the wheel
    high: float = 10  # top of the wheel above the sheet
    room: float = 31.8  # from the top of the sheet down to the floor, in the middle of the wheel
    lean: float = 3  # degrees between the sheet and the floor

    # what turns
    plate: float = 3  # the aluminium top
    tape: float = 0.13  # between the top and the carrier
    seam: float = 1.5  # between the top and the edge
    web: float = 3.5  # height of the lower side of the carrier
    rim_low: float = -2.5  # how far the edge reaches down
    grooves: float = 0.8  # depth of the grooves in the edge
    seat: float = 2.5  # top of the axle's flange: the wheel lies on it
    flange: tuple = (30, 3)  # radius, thickness
    spigot: tuple = (6, 2.2)  # radius, height. It centres the wheel
    clamp: tuple = (13, 3)  # radius, thickness of the disc under the screw
    cap: float = 15  # radius of the cap over the screw
    journal: float = 6  # radius of the axle
    shoulder: tuple = (7.5, 0.5)

    # bearings 61901: 12 x 24 x 6
    bearing: tuple = (6, 12, 6)  # inner radius, outer radius, width
    upper: float = -1  # top of the upper bearing
    apart: float = 14.5  # from the middle of one to the middle of the other
    spring: float = 1.6  # working height of the wave spring: Smalley SSB-0095-S17 pushes with 67 N at 1.57
    clip: tuple = (5.75, 1.1, 1.0, 1.1)  # groove radius, groove width, thickness of the ring, metal left below

    # what stands still
    tube: float = 17  # outer radius of the housing
    foot: tuple = (30, 3.5)  # radius, thickness of the housing's flange
    base_top: float = -9
    base: float = 4  # thickness of the base plate
    touch_in: float = 34  # inner radius of the copper ring
    touch_wide: float = 22  # width of the copper ring. Wider gives more signal, but the touch chip likes less than 20 pF in total
    touch_edge: float = 7  # least space from the copper ring to the edge of the top
    touch_ring: float = 2.5  # thickness of the plastic under the copper
    copper: float = 0.07
    air: float = 1.5  # between the copper and the turning carrier
    mount: float = 11.2  # from the hole in the sheet to a mounting screw
    mount_edge: float = 10

    # magnet, sensor board and touch board
    magnet: tuple = (3, 2.5)  # radius, height
    magnet_gap: float = 1.3  # from the magnet to the top of the chip. It may be 0.5 to 2.5
    chip: tuple = (5, 6.4, 1.2)  # with its legs, height
    sensor: tuple = (20, 7, 8, 1.6)  # board with the AS5048A: width, from the chip to the side with the holes, to the side with the wires, thickness
    sensor_holes: tuple = (7.5, 4.5)  # two holes of 3.0, on the side towards the DJ. The wires leave on the other side
    sensor_small: tuple = ((-2.5, -5, 3.3, 1.6, 1.3), (1, -5, 2.8, 1.1, 0.95), *((x, y, 2.8, 1.1, 0.55) for x in (-7, 7) for y in (-1, 1, 3)))  # the small parts beside the chip: place, size, height
    pins: float = 0.8  # how far the soldered wires may stand out on the side of the chip: trim them
    wires: float = 6  # from the chip to the row of six wires
    solder: float = 2.2  # how far the soldered wires reach below the board
    cup: float = 18.5  # half width of the sensor holder
    cup_floor: float = 1.9
    touch_board: tuple = (25.4, 33.02, 1.6)  # SparkFun board with the AT42QT1011
    touch_holes: tuple = (10.16, 13.97)

    # the brake: a spring plunger that rubs on the flange from below
    plunger: tuple = (2, 23, 15, 0.75, 0.75)  # GN 616-M4-KN: radius of the thread, place, length, radius of the nose, how far the nose stands out when half pressed
    plunger_push: tuple = (4, 16)  # newton, with the nose out and pressed in
    brakes: int = 1  # 0, 1 or 2

    # ---- what follows from the list above

    @property
    def r(self): return self.wheel / 2
    @property
    def plate_r(self): return round(self.r - 7 - self.r * 0.074, 1)  # the same rule as in the body study
    @property
    def rim_in(self): return self.plate_r + self.seam
    @property
    def plate_low(self): return self.high - self.plate
    @property
    def web_top(self): return self.plate_low - self.tape
    @property
    def clamp_low(self): return self.seat + 2.5
    @property
    def dish(self): return 8.5 + self.r * 0.037, self.plate_r * 0.71  # radius and place of the hollow for one finger
    @property
    def lower(self): return self.upper - self.apart  # top of the lower bearing
    @property
    def lower_end(self): return self.lower - self.bearing[2]
    @property
    def axle_low(self): return self.lower_end - self.clip[2] - self.clip[3]
    @property
    def chip_top(self): return self.axle_low - self.magnet_gap
    @property
    def sensor_top(self): return self.chip_top - self.chip[2]
    @property
    def sensor_low(self): return self.sensor_top - self.sensor[3]
    @property
    def base_low(self): return self.base_top - self.base
    @property
    def copper_top(self): return self.web - self.air
    @property
    def touch_out(self): return min(self.touch_in + self.touch_wide, self.plate_r - self.touch_edge)
    @property
    def leg_r(self): return (self.touch_in + self.touch_out) / 2
    @property
    def hole_r(self): return self.r + self.gap
    @property
    def mount_at(self): return round((self.hole_r + self.mount) / sqrt(2), 1)
    @property
    def base_half(self): return self.mount_at + self.mount_edge
    @property
    def mounts(self): return [(a * self.mount_at, b * self.mount_at) for a, b in ((1, 1), (-1, 1), (-1, -1), (1, -1))]
    @property
    def touch_board_x(self): return -min(62, self.base_half - self.touch_board[0] / 2 - 1.3)
    @property
    def touch_wire(self): return self.touch_board_x + self.touch_board[0] / 2 + 4.5, 8  # the hole for the wire from the copper
    @property
    def legs(self): return [polar(self.leg_r, a) for a in (45, 135, 225, 315)]
    @property
    def foot_screws(self): return [polar(25, a) for a in (30, 120, 210, 300)]
    @property
    def cup_screws(self): return [(a * 14.5, b * 14.5) for a, b in ((1, 1), (-1, 1), (-1, -1), (1, -1))]
    @property
    def touch_screws(self): return [(self.touch_board_x + a * self.touch_holes[0], b * self.touch_holes[1]) for a in (-1, 1) for b in (-1, 1)]
    @property
    def brake_low(self): return self.seat - self.flange[1] - self.plunger[4] - self.plunger[2]
    @property
    def brake_at(self): return [(-self.plunger[1], 0), (self.plunger[1], 0)][: self.brakes]


@dataclass
class Part:
    id: str
    name: str
    how: str  # 'cut', 'turned', 'printed', 'bought'
    material: str
    turns: bool  # with the wheel
    shape: cq.Shape
    comes_off: bool = False  # when you take the wheel off from above
    count: int = 1
    threads_in: tuple = ()  # parts it is screwed into: there the thread may overlap


DENSITY = {'aluminium': 2.70, 'steel': 7.85, 'PETG': 1.27, 'POM': 1.41, 'copper': 8.96, 'NdFeB': 7.5, 'circuit board': 1.85}  # g/cm3
COLOUR = {'aluminium': (0.72, 0.73, 0.75), 'steel': (0.55, 0.57, 0.6), 'PETG': (0.2, 0.2, 0.22), 'POM': (0.9, 0.9, 0.88), 'copper': (0.85, 0.5, 0.3), 'NdFeB': (0.35, 0.35, 0.4), 'circuit board': (0.1, 0.4, 0.3)}

polar = lambda r, a: (r * cos(radians(a)), r * sin(radians(a)))


def turned(*points):
    """A round part from half its outline: (radius, height) pairs."""
    return cq.Workplane('XZ').polyline(points).close().revolve(360, (0, 0, 0), (0, 1, 0))


def ring(r1, r2, low, high):
    out = cq.Workplane('XY', origin=(0, 0, low)).circle(r2)
    return (out.circle(r1) if r1 else out).extrude(high - low)


def rods(at, r, low, high):
    return cq.Workplane('XY', origin=(0, 0, low)).pushPoints(list(at)).circle(r).extrude(high - low)


def box(x, y, low, high, at=(0, 0)):
    return cq.Workplane('XY', origin=(at[0], at[1], low)).rect(x, y).extrude(high - low)


def bolts(at, d, top, length, head_r, head_h, down=True):
    """Screws with a flat head. `top`: the face of the head. They point down, or up when `down` is False."""
    s = 1 if down else -1
    span = lambda a, b: (min(a, b), max(a, b))
    return rods(at, head_r, *span(top, top - s * head_h)).union(rods(at, d / 2, *span(top, top - s * length)))


def cone(x, y, r1, z1, r2, z2):
    """From radius r1 at height z1 down to radius r2 at height z2."""
    return cq.Workplane(obj=cq.Solid.makeCone(r1, r2, z1 - z2, cq.Vector(x, y, z1), cq.Vector(0, 0, -1)))


def together(shapes):
    out = shapes[0]
    for more in shapes[1:]: out = out.union(more)
    return out


def countersunk(at, d, top, length):
    """ISO 10642 heads: 90 degrees, flush with `top`."""
    return together([cone(x, y, d, top, d / 2, top - d / 2).union(rods([(x, y)], d / 2, top - length, top - d / 2)) for x, y in at])


def sink(at, d, top):
    """What a countersink takes away for such a head, 0.2 wider."""
    return together([cone(x, y, d + 0.3, top + 0.1, d / 2, top - d / 2 - 0.2) for x, y in at])


def nuts(at, r, corners, low, high):
    return cq.Workplane('XY', origin=(0, 0, low)).pushPoints(list(at)).polygon(6, corners).circle(r).extrude(high)


def bearing(s, top, plain):
    a, b, w = s.bearing
    mid, ball, lip = (a + b) / 2, 1.6, 1.4
    groove = cq.Workplane('XZ').center(mid, top - w / 2).circle(ball).revolve(360, (-mid, 0, 0), (-mid, 1, 0))
    # the balls run around: `plain` gives the whole space they pass through
    balls = groove if plain else cq.Workplane('XY', origin=(0, 0, top - w / 2)).polarArray(mid, 0, 360, 11).sphere(ball)
    return ring(a, a + lip + 0.6, top - w, top).cut(groove), ring(b - lip - 0.6, b, top - w, top).cut(groove), balls


def carrier(s, plain=False, grooves=False):
    """The plastic part: the edge that you push, and the floor under the aluminium top. `plain`: without the hollow and the mark, so that it is the same at every angle.
    `grooves`: with the grip on the edge. That takes long to calculate, so only the file for the printer has it."""
    r, c = s.r, s.cap
    body = turned((s.spigot[0] + 0.05, s.seat), (s.flange[0] + 1, s.seat), (s.flange[0] + 2, s.web), (s.rim_in, s.web), (s.rim_in, s.rim_low), (r - 0.8, s.rim_low), (r, s.rim_low + 0.8),
                  (r, s.high - 1.2), (r - 1.2, s.high), (s.rim_in, s.high), (s.rim_in, s.web_top), (c, s.web_top), (c, s.clamp_low), (s.spigot[0] + 0.05, s.clamp_low))
    if plain: return body
    size, at = s.dish
    deep = s.plate + 1.7
    ball = (size**2 + deep**2) / (2 * deep)
    body = body.cut(cq.Workplane('XY', origin=(0, at, s.high - deep + ball)).sphere(ball))
    body = body.cut(box(1.4, (r - s.rim_in) * 0.6, s.high - 0.5, s.high + 1, (0, (r + s.rim_in) / 2)))
    return body.cut(grip(s)) if grooves else body


def grip(s):
    """What the grooves take away from the edge: one comb of small blocks, all apart from each other."""
    r, count = s.r, int(round(s.r * 1.26))
    wide = 2 * pi * r / count * 0.42
    one = cq.Solid.makeBox(2, wide, s.high - s.rim_low - 4.5, cq.Vector(r - s.grooves, -wide / 2, s.rim_low + 2))
    return cq.Workplane(obj=cq.Compound.makeCompound([one.rotate(cq.Vector(0, 0, 0), cq.Vector(0, 0, 1), i * 360 / count) for i in range(count)]))


def parts(s, plain=False):
    """Every part in its place."""
    out = []
    def add(id, name, how, material, turns, shape, **more):
        shape = shape.val() if isinstance(shape, cq.Workplane) and shape.size() == 1 else cq.Compound.makeCompound(shape.vals()) if isinstance(shape, cq.Workplane) else shape
        out.append(Part(id, name, how, material, turns, shape, **more))

    # ---- what turns, from the top down
    size, at = s.dish
    plate = ring(s.cap + 0.4, s.plate_r, s.plate_low, s.high).edges('>Z').chamfer(0.4)
    if not plain: plate = plate.cut(cq.Workplane('XY', origin=(0, at, 0)).circle(size).extrude(s.high + 1))
    add('W1', 'Top, the part you touch', 'cut', 'aluminium', True, plate, comes_off=True)
    add('W2', 'Carrier with the edge', 'printed', 'PETG', True, carrier(s, plain), comes_off=True)
    c, top = s.cap, s.clamp_low + s.clamp[1]
    cap = turned((0, top + 0.2), (c - 1.1, top + 0.2), (c - 1.1, s.clamp_low + 0.4), (c - 0.1, s.clamp_low + 0.4), (c - 0.1, s.web_top + 0.1), (c + 0.1, s.web_top + 0.1), (c + 0.1, s.high), (0, s.high))
    add('W3', 'Cap over the screw', 'printed', 'PETG', True, cap if plain else cap.cut(box(7, 1.6, s.high - 1, s.high + 1, (0, -c))), comes_off=True)  # with a notch for a fingernail
    add('W4', 'Clamp disc', 'cut', 'steel', True, ring(2.75, s.clamp[0], s.clamp_low, top).cut(sink([(0, 0)], 5, top)), comes_off=True)
    add('W5', 'Screw M5 x 12, countersunk', 'bought', 'steel', True, countersunk([(0, 0)], 5, top, 12), comes_off=True, threads_in=('A1',))
    # the axle
    j, seat, up = s.journal, s.seat, s.upper
    sr, sh = s.shoulder
    groove = s.lower_end + s.clip[1] - s.clip[2]  # the spring presses the circlip on the lower side of its groove
    axle = turned((0, seat + s.spigot[1]), (s.spigot[0], seat + s.spigot[1]), (s.spigot[0], seat), (s.flange[0], seat), (s.flange[0], seat - s.flange[1]), (sr, seat - s.flange[1]), (sr, up), (j, up),
                  (j, groove), (s.clip[0], groove), (s.clip[0], groove - s.clip[1]), (j, groove - s.clip[1]), (j, s.axle_low), (0, s.axle_low))
    axle = axle.cut(rods([(0, 0)], 2.1, seat + s.spigot[1] - 15, seat + s.spigot[1])).cut(rods([(0, 0)], s.magnet[0] + 0.05, s.axle_low, s.axle_low + s.magnet[1]))
    add('A1', 'Axle with its flange', 'turned', 'aluminium', True, axle)
    for id, name, level in (('A2', 'Upper bearing 61901', s.upper), ('A3', 'Lower bearing 61901', s.lower)):
        inner, outer, balls = bearing(s, level, plain)
        add(id + 'i', name + ', inner ring', 'bought', 'steel', True, inner)
        add(id + 'o', name + ', outer ring', 'bought', 'steel', False, outer)
        add(id + 'b', name + ', balls', 'bought', 'steel', True, balls)
    cr, cw, ct, _ = s.clip
    clip = ring(cr, cr + 2.6, groove - cw, groove - cw + ct)
    add('A4', 'Circlip 12 x 1', 'bought', 'steel', True, clip if plain else clip.cut(box(4, 4, groove - 2, groove + 1, (cr + 1.5, 0))))
    add('A5', 'Magnet 6 x 2.5, across', 'bought', 'NdFeB', True, ring(0, s.magnet[0], s.axle_low, s.axle_low + s.magnet[1]))

    # ---- what stands still
    a, b, w = s.bearing
    low, stop = s.lower_end, s.lower + s.spring
    foot_low = s.base_top
    housing = turned((b, up - 0.2), (s.tube - 0.5, up - 0.2), (s.tube, up - 0.7), (s.tube, foot_low + s.foot[1]), (s.foot[0], foot_low + s.foot[1]), (s.foot[0], foot_low), (s.tube, foot_low), (s.tube, low), (b, low), (b, stop), (b - 1.75, stop), (b - 1.75, up - w), (b, up - w))
    add('B1', 'Housing of the bearings', 'turned', 'aluminium', False, housing.cut(rods(s.foot_screws, 1.25, foot_low - 1, foot_low + s.foot[1] + 1)).cut(rods([(-s.plunger[1], 0), (s.plunger[1], 0)], s.plunger[0] - 0.35, foot_low - 1, foot_low + s.foot[1] + 1)))
    add('B2', 'Wave spring for a 24 mm ring', 'bought', 'steel', False, ring(b - 2.4, b - 0.3, s.lower, stop))
    H = s.base_half
    base = box(2 * H, 2 * H, s.base_low, s.base_top).edges('|Z').fillet(8)
    base = base.cut(ring(0, s.tube + 0.1, s.base_low - 1, s.base_top + 1)).cut(rods(s.mounts, 1.65, s.base_low - 1, s.base_top + 1)).cut(rods(s.foot_screws, 1.7, s.base_low - 1, s.base_top + 1)).cut(rods(s.legs, 1.7, s.base_low - 1, s.base_top + 1))
    base = base.cut(rods(s.cup_screws, 1.25, s.base_low - 1, s.base_top + 1)).cut(rods([(-s.plunger[1], 0), (s.plunger[1], 0)], s.plunger[0] + 0.6, s.base_low - 1, s.base_top + 1)).cut(rods([s.touch_wire], 1.6, s.base_low - 1, s.base_top + 1)).cut(rods(s.touch_screws, 1.25, s.base_low - 1, s.base_top + 1))
    add('B3', 'Base plate', 'cut', 'aluminium', False, base)
    add('B4', 'Screws M3 x 8 for the housing', 'bought', 'steel', False, bolts(s.foot_screws, 3, s.base_low - 1.7, 1.7 + 8, 2.85, 1.7, down=False), count=4, threads_in=('B1',))
    if s.brakes:
        tip = seat - s.flange[1]
        pr, _, long, nose, out_ = s.plunger
        add('B5', 'Brake: spring plunger M4 with a plastic nose', 'bought', 'steel', False, rods(s.brake_at, pr, tip - out_ - long, tip - out_).union(rods(s.brake_at, nose, tip - out_, tip)), count=s.brakes, threads_in=('B1',))
        add('B6', 'Thin nut M4, holds the brake where you set it', 'bought', 'steel', False, nuts(s.brake_at, pr, 8.08, s.base_low - 2.2, 2.2), count=s.brakes)

    # the touch ring
    t, legs = s.copper_top, s.legs
    under = t - s.copper - s.touch_ring
    touch = ring(s.touch_in, s.touch_out, under, t - s.copper).union(rods(legs, 4, s.base_top, under + 0.5)).cut(rods(legs, 1.25, s.base_top - 1, t - s.copper - 0.8))
    add('T1', 'Touch ring', 'printed', 'PETG', False, touch)
    add('T2', 'Copper on the touch ring', 'bought', 'copper', False, ring(s.touch_in, s.touch_out, t - s.copper, t))
    add('T3', 'Screws M3 x 10 for the touch ring', 'bought', 'steel', False, bolts(legs, 3, s.base_low - 1.7, 1.7 + 10, 2.85, 1.7, down=False), count=4, threads_in=('T1',))
    w, d, h = s.touch_board
    add('T4', 'Touch board', 'bought', 'circuit board', False, box(w, d, s.base_low - 3 - h, s.base_low - 3, (s.touch_board_x, 0)).cut(rods(s.touch_screws, 1.65, s.base_low - 4 - h, s.base_low - 2)))
    add('T5', 'Spacers under the touch board, 3 long', 'printed', 'PETG', False, rods(s.touch_screws, 2.9, s.base_low - 3, s.base_low).cut(rods(s.touch_screws, 1.65, s.base_low - 4, s.base_low + 1)), count=4)
    add('T6', 'Screws M3 x 8 for the touch board', 'bought', 'steel', False, bolts(s.touch_screws, 3, s.base_low - 3 - h - 1.7, 1.7 + 8, 2.85, 1.7, down=False), count=4, threads_in=('B3',))

    # the sensor under the axle. Its board is screwed to the holder first, from above, because the axle covers these screws later
    C, (sw, front, back, st), (hx, hy) = s.cup, s.sensor, s.sensor_holes
    floor = s.sensor_top + s.cup_floor
    cup = box(2 * C, 2 * C, s.sensor_top, s.base_low).edges('|Z').fillet(3).cut(ring(0, s.tube + 0.1, s.lower_end - 0.3, s.base_low + 1)).cut(ring(0, 13, floor, s.lower_end))
    cup = cup.cut(box(17.6, 9.8, s.sensor_top - 1, floor + 1, (0, 3.3))).cut(box(8.8, 5.2, s.sensor_top - 1, floor + 1, (0, -4))).cut(rods(s.cup_screws, 1.7, s.sensor_top - 1, s.base_low + 1))
    long = 16
    head = s.base_low + 3.5 - long  # the heads of these screws lie in hollows in the corners
    cup = cup.cut(rods(s.cup_screws, 3.1, s.sensor_top - 1, head))
    holes = [(-hx, -hy), (hx, -hy)]
    cup = cup.cut(rods(holes, 1.6, s.sensor_top - 1, floor + 1)).cut(sink(holes, 3, floor))
    add('S1', 'Holder of the sensor', 'printed', 'PETG', False, cup)
    add('S2', 'Sensor board, AS5048A', 'bought', 'circuit board', False, box(sw, front + back, s.sensor_low, s.sensor_top, (0, (back - front) / 2)).cut(rods(holes, 1.5, s.sensor_low - 1, s.sensor_top + 1)).union(box(15.2, 1.8, s.sensor_low - s.solder, s.sensor_low, (0, s.wires)))
        .union(together([box(15.2, 1.8, s.sensor_top, s.sensor_top + s.pins, (0, s.wires)), *(box(w, d, s.sensor_top, s.sensor_top + h, (x, y)) for x, y, w, d, h in s.sensor_small)])))
    cx, cy, ch = s.chip
    add('S3', 'Sensor chip', 'bought', 'circuit board', False, box(cx, cy, s.sensor_top, s.chip_top))
    add('S5', 'Screws M3 x 5 with thin nuts, for the board', 'bought', 'steel', False, countersunk(holes, 2.95, floor, 5).union(nuts(holes, 1.475, 6.35, s.sensor_low - 1.8, 1.8)), count=2)
    add('S4', 'Screws M3 x 16 for the holder', 'bought', 'steel', False, bolts(s.cup_screws, 3, head - 1.7, long + 1.7, 2.85, 1.7, down=False), count=4, threads_in=('B3',))

    # how it hangs from the front sheet. The sheet itself belongs to the box and is only drawn here
    top = -s.sheet
    add('M1', 'Spacer M4, 5 long', 'bought', 'steel', False, rods(s.mounts, 4, s.base_top, top).cut(rods(s.mounts, 2.15, s.base_top - 1, top + 1)), count=4)
    add('M2', 'Screws M4 x 14, countersunk', 'bought', 'steel', False, countersunk(s.mounts, 4, 0, 14), count=4, threads_in=('B3',))
    return out


def sheet(s):
    """A piece of the front sheet, only to check against."""
    H = max(s.base_half, s.hole_r) + 10
    return box(2 * H, 2 * H, -s.sheet, 0).cut(ring(0, s.hole_r, -s.sheet - 1, 1)).cut(rods(s.mounts, 2.2, -s.sheet - 1, 1)).cut(sink(s.mounts, 4, 0)).val()
