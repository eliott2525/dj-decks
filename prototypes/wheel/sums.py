"""The calculations about the wheel: weight, spin, brake, wobble, touch. Everything here is arithmetic from the drawing. Nothing was measured on a real wheel."""
from math import pi, sqrt

from wheel import DENSITY, Sizes

E0 = 8.854e-3  # pF per mm: capacitance of 1 mm2 at 1 mm in air, times 1
TURN = 1.8  # seconds of music in one turn, as on a CDJ
NORMAL = 2 * pi / TURN  # rad/s at normal speed
STEPS = 16384  # one turn of a 14-bit sensor


def weigh(list_):
    """Mass in kg and spin inertia in kg m2 of the parts that turn. The rest of a part's mass counts for the total only."""
    total = turning = inertia = 0
    for p in list_:
        rho = DENSITY[p.material] * 1e-6  # kg per mm3
        m = p.shape.Volume() * rho
        total += m
        if p.turns:
            turning += m
            # the matrix is about the middle of the mass, so move it to the axis
            c = p.shape.Center()
            inertia += (moment(p.shape) * rho + m * (c.x**2 + c.y**2)) * 1e-6
    return {'total': total, 'turning': turning, 'inertia': inertia}


def moment(shape):
    from OCP.BRepGProp import BRepGProp
    from OCP.GProp import GProp_GProps
    g = GProp_GProps()
    BRepGProp.VolumeProperties_s(shape.wrapped, g)
    return g.MatrixOfInertia().Value(3, 3)


def brake(s: Sizes, inertia, seconds=0.170, rub=0.25, own=0.003):
    """The push that each brake needs to slow the wheel from 3 to 1.5 times normal speed in `seconds`.
    Pioneer's service manual asks 170 ms of a CDJ-2000NXS2 with its knob at maximum. `rub`: friction of plastic on aluminium, `own`: drag of the bearings in Nm, both guesses."""
    torque = inertia * 1.5 * NORMAL / seconds
    grip = max(1, s.brakes) * rub * s.plunger[1] / 1000
    after = lambda push: inertia * 1.5 * NORMAL / (grip * push + own)  # seconds, for a brake that pushes so hard
    return {'torque': torque, 'push': max(0, torque - own) / grip, 'at_edge': torque / (s.r / 1000), 'free': inertia * NORMAL / own, 'softest': after(s.plunger_push[0]), 'hardest': after(s.plunger_push[1])}


def bearings(s: Sizes, load=50, limit=1460):
    """What a push of `load` newton on the edge does to the two bearings. `limit`: static load of one 61901 in newton."""
    moment = load * s.r / 1000
    side = moment / (s.apart / 1000)
    return {'moment': moment, 'side': side, 'most': limit * s.apart / s.r}


def sag(s: Sizes, load=50):
    """How far the edge goes down, in mm, when you push it with `load` newton. Rough: three simple cases added up."""
    M = load * s.r / 1000
    # the base plate, as a strip 100 wide that rests on the four screws and is twisted in its middle
    span, wide = 2 * s.mount_at / 1000, 0.1
    base = M * span / (12 * 70e9 * wide * (s.base / 1000) ** 3 / 12) * s.r
    # the top bends from the axle's flange outwards, as a strip as wide as that flange. Aluminium only, the plastic is left out
    # the push is on the edge, outside the aluminium: the edge follows the slope of the top
    arm, out, w = (s.plate_r - s.flange[0]) / 1000, (s.r - s.plate_r) / 1000, 2 * s.flange[0] / 1000
    stiff = 70e9 * w * (s.plate / 1000) ** 3 / 12
    top = (load * arm**3 / 3 + load * out * arm**2 / 2 + (load * arm**2 / 2 + load * out * arm) * out) / stiff * 1000
    # the bearings give a little: 2 microns each way at the balls for this load, a guess
    play = 2 * 0.002 / s.apart * s.r
    return {'base': base, 'top': top, 'bearings': play, 'all': base + top + play}


def touch(s: Sizes, plastic=2.9):
    """The signal of the touch ring, in pF. Two plates that face each other: area / distance."""
    area = pi * (s.touch_out**2 - s.touch_in**2)
    couple = E0 * area / (s.air + (s.web_top - s.web + s.tape) / plastic)
    hub = E0 * pi * (s.flange[0] ** 2 - (s.cap + 0.4) ** 2) / ((s.plate_low - s.seat) / plastic)  # from the top to the axle, which is joined to ground through the bearings
    rest = E0 * pi * s.plate_r**2 / (s.high - s.base_top) + 5  # from the top to the plate and the box, and 5 for the edges, a guess
    seen = lambda more: couple * (hub + rest + more) / (couple + hub + rest + more)
    empty = seen(0)
    under = E0 * area / (s.copper_top - s.base_top - s.touch_ring + s.touch_ring / plastic)  # from the copper down to the base plate: always there
    out = {'couple': couple, 'to_ground': hub + rest, 'empty': empty, 'chip sees at rest': empty + under + 3}  # 3 for the wire and the board, a guess
    palm = E0 * 10000  # a flat hand of 100 cm2 at 1 mm
    cases = {
        'hand on the top': 100,  # a person against ground, a common value
        'hand on the top, player not earthed': 40,  # a guess for a player on a small power brick without earth
        'hand 10 mm above the top': 100 * palm / 10 / (100 + palm / 10),
        'four fingers on the plastic edge': E0 * 400 * plastic / 6,  # 4 cm2 of skin, 6 mm of plastic to the top
        'axle loses its ground': -hub + hub * 50 / (hub + 50),  # a film of grease in the bearings, 50 pF as a guess
        'edge wobbles by 0.1 mm': 0,
    }
    for name, more in cases.items(): out[name] = seen(more) - empty
    closer = E0 * area / (s.air - 0.1 * s.leg_r / s.r + (s.web_top - s.web + s.tape) / plastic)
    out['edge wobbles by 0.1 mm'] = closer * (hub + rest) / (closer + hub + rest) - empty
    return out


def counts(load, more, cap):
    """How many counts the touch chip sees when `more` pF come on top of a `load`, and after how many ms it answers. It says "hand" from 10 counts on. `cap`: the capacitor C2 on its board, in nF.
    From the datasheet of the AT42QT1011: with 4.7 nF and 5 pF one burst lasts 2.45 ms, at 3.05 + 9.0 microseconds for a count. Bursts are 1.2 ms apart, and four in a row must agree.
    A burst gets longer with the capacitor and shorter with the load: that is how this kind of chip works, and a model, not a measurement."""
    count = 2.45e3 / 12.05 * (cap / 4.7) * (5 / load)
    return count * more / (load + more), 4 * (1.2 + count * 12.05e-3)


HAND = ('hand on the top', 'hand on the top, player not earthed')
OTHER = ('hand 10 mm above the top', 'four fingers on the plastic edge', 'axle loses its ground', 'edge wobbles by 0.1 mm')


def capacitor(t, extra=0):
    """The smallest common capacitor with which a hand gives at least 15 counts and everything else at most 9, and the counts with it. The board comes with 10 nF. `extra`: more load than calculated, in pF."""
    load = t['chip sees at rest'] + extra
    for cap in (10, 12, 15, 18, 22, 27, 33):
        seen = {k: counts(load, abs(t[k]), cap)[0] for k in HAND + OTHER}
        if min(seen[k] for k in HAND) >= 15: break
    return {'cap': cap, 'seen': seen, 'answer': counts(load, 0, cap)[1], 'good': min(seen[k] for k in HAND) >= 15 and max(seen[k] for k in OTHER) <= 9}


def music(s: Sizes):
    """What the hand and the sensor mean in music."""
    return {'ms_per_mm': TURN * 1000 / (2 * pi * s.plate_r), 'ms_per_step': TURN * 1000 / STEPS, 'steps_per_ms_at_5_turns': STEPS * 5 / 1000, 'mm_per_step': 2 * pi * s.plate_r / STEPS}
