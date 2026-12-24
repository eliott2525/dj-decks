"""Does the wheel fit together, and does it turn free? Measures the solids of the drawing against each other. Stops with an error when something is wrong."""
import sys
from math import hypot, pi, radians, tan

from sums import bearings, brake, capacitor, sag, touch, weigh
from wheel import Sizes, parts, sheet

FREE = 0.45  # least space between a part that turns and one that stands still
LOOK = 1  # pairs further apart than this are not measured
BITE = 0.85  # a screw must go into its thread at least this many times its own diameter
THREAD = 0.335  # share of a screw that overlaps with a drawn thread hole. More means that its end sits in solid metal
RUB = {frozenset(p) for p in (('A2b', 'A2o'), ('A3b', 'A3o'), ('A1', 'B5'))}  # these touch on purpose: the balls, and the nose of the brake


def near(a, b, limit):
    """False when two boxes around the parts are further apart than `limit`."""
    p, q = a.BoundingBox(), b.BoundingBox()
    return all(lo1 - limit <= hi2 and lo2 - limit <= hi1 for lo1, hi1, lo2, hi2 in ((p.xmin, p.xmax, q.xmin, q.xmax), (p.ymin, p.ymax, q.ymin, q.ymax), (p.zmin, p.zmax, q.zmin, q.zmax)))


def pieces_near(turning, still, limit):
    """The solids of `still` that can be closer than `limit` to a part that turns. That part fills at most a round space as wide and as high as itself, so a solid outside it can be left out for sure."""
    t = turning.BoundingBox()
    r = max(abs(v) for v in (t.xmin, t.xmax, t.ymin, t.ymax))
    out = []
    for solid in still.Solids():
        b = solid.BoundingBox()
        away = hypot(max(b.xmin, -b.xmax, 0), max(b.ymin, -b.ymax, 0)) - r
        if away <= limit and b.zmin <= t.zmax + limit and t.zmin <= b.zmax + limit: out.append(solid)
    return out


def fit(s: Sizes, list_=None):
    """Every pair of parts: do they share space, and is there air between what turns and what stands still?"""
    # Without grooves and hollow the turning parts are the same at every angle, so one position stands for the whole turn.
    list_ = list_ or parts(s, plain=True)
    wrong, least, pairs = [], [], 0
    around = [(p.id, p.name, p.turns, p.shape, p.threads_in) for p in list_] + [('box', 'Front sheet', False, sheet(s), ())]
    for i, (ida, na, ta, a, tha) in enumerate(around):
        if not a.isValid(): wrong.append(f'{na}: the solid is broken')
        for idb, nb, tb, b, thb in around[i + 1:]:
            pairs += 1
            thread = idb in tha or ida in thb
            if not near(a, b, LOOK) and not thread: continue
            shared = a.intersect(b).Volume() if near(a, b, 0) else 0
            if shared > 0.5 and not thread: wrong.append(f'{na} and {nb} share {shared:.1f} mm3')
            if thread: wrong += threads(a.intersect(b) if shared else None, na, nb)
            if ta != tb and frozenset((ida, idb)) not in RUB:
                for solid in pieces_near(a, b, LOOK) if ta else pieces_near(b, a, LOOK):
                    d = solid.distance(a if ta else b)
                    if d < LOOK: least.append((d, na, nb))
                    if d < FREE: wrong.append(f'{na} turns {d:.2f} mm from {nb}, and {FREE} is the least')
    return wrong, sorted(least), pairs


def threads(common, na, nb):
    """Does every screw bite deep enough, and does none of them end in solid metal?"""
    names, wrong = f'{na} in {nb}', []
    if not common: return [f'{names}: the thread bites into nothing']
    for solid in common.Solids():
        b = solid.BoundingBox()
        thick, deep = b.xmax - b.xmin, b.zmax - b.zmin
        if deep < BITE * thick: wrong.append(f'{names}: a screw of {thick:.0f} bites only {deep:.1f} mm')
        if solid.Volume() > THREAD * deep * pi * thick**2 / 4: wrong.append(f'{names}: the hole is too short for the screw')
    return wrong


def rules(s: Sizes, list_):
    """What the wheel must be able to do, as numbers from the sums."""
    wrong, facts = [], {}
    need = lambda ok, text: None if ok else wrong.append(text)
    boxes = [(p.shape.BoundingBox(), p.name) for p in list_]
    facts['depth'] = -min(b.zmin for b, _ in boxes)
    slope = tan(radians(s.lean))
    # the floor comes closer towards the DJ, so look at the front edge of each part
    facts['left'], facts['closest_to_floor'] = min((s.room + b.ymin * slope + b.zmin, name) for b, name in boxes)
    facts['left_under_plate'] = s.room - s.base_half * slope + s.base_low
    need(facts['left'] >= 1.5, f"only {facts['left']:.1f} mm left between the floor and: {facts['closest_to_floor']}")
    need(facts['left_under_plate'] >= 10, f"only {facts['left_under_plate']:.1f} mm left for cables under the base plate")
    facts['weight'] = weigh(list_)
    facts['brake'] = brake(s, facts['weight']['inertia'])
    push, (soft, hard) = facts['brake']['push'], s.plunger_push
    facts['note'] = '' if soft <= push <= hard else f'each brake needs {push:.1f} N, and this spring plunger gives {soft} to {hard}. Take another one, or set brakes = 2'
    facts['sag'] = sag(s)
    facts['bearings'] = bearings(s)
    need(facts['bearings']['most'] >= 150, f"the bearings carry only {facts['bearings']['most']:.0f} N on the edge")
    need(facts['sag']['all'] * s.touch_out / s.r < s.air, 'a push of 50 N on the edge lets the wheel rub on the touch ring')
    t = facts['touch'] = touch(s)
    c = facts['capacitor'] = capacitor(t)
    facts['more load'] = capacitor(t, 8)
    need(t['chip sees at rest'] <= 35, f"the touch chip sees {t['chip sees at rest']:.0f} pF at rest, and it works badly above 35")
    need(c['good'], 'no capacitor lets the touch chip tell a hand on the top from everything else')
    need(facts['more load']['good'], 'the touch works only if the wires load the chip as little as we guessed')
    need(0.8 <= s.magnet_gap <= 2, f'the magnet is {s.magnet_gap} mm above the chip')
    # you can take it off from above: what comes off must pass the hole in the sheet, and the screw must be reachable
    off = [p for p in list_ if p.comes_off]
    widest = max(max(abs(v) for v in (b.xmin, b.xmax, b.ymin, b.ymax)) for b in (p.shape.BoundingBox() for p in off))
    need(widest < s.hole_r, 'the wheel is wider than the hole in the sheet')
    for a in off:
        for b in list_:
            if b.comes_off or b.id == 'A1': continue
            A, B = a.shape.BoundingBox(), b.shape.BoundingBox()
            if B.zmax > A.zmin and max(B.xmax, B.ymax) > 0 and a.shape.moved(lift(A, B)).intersect(b.shape).Volume() > 0.5: wrong.append(f'{a.name} is caught under {b.name}')
    return wrong, facts


def lift(a, b):
    from cadquery import Location, Vector
    return Location(Vector(0, 0, max(1.0, min(6.0, b.zmax - a.zmin))))


def report(s: Sizes):
    wrong, least, pairs = fit(s)
    list_ = parts(s)
    bad, f = rules(s, list_)
    print(f'Wheel of {s.wheel:g} mm: {pairs} pairs looked at')
    print('  closest between turning and still:', '; '.join(f'{d:.2f} {a} / {b}' for d, a, b in least[:3]))
    w = f['weight']
    print(f"  depth {f['depth']:.1f}, least space to the floor {f['left']:.1f} ({f['closest_to_floor']}), under the front of the base plate {f['left_under_plate']:.1f}")
    print(f"  turns {w['turning'] * 1000:.0f} g, all {w['total'] * 1000:.0f} g, inertia {w['inertia'] * 1e3:.2f} g m2, brake push {f['brake']['push']:.1f} N, at the edge {f['brake']['at_edge']:.2f} N. It can be set from {f['brake']['softest'] * 1000:.0f} to {f['brake']['hardest'] * 1000:.0f} ms")
    print(f"  50 N on the edge: down {f['sag']['all']:.2f} mm. The bearings carry up to {f['bearings']['most']:.0f} N there")
    print('  touch, pF:', ', '.join(f'{k} {v:.2f}' for k, v in f['touch'].items()))
    for c, what in ((f['capacitor'], 'as calculated'), (f['more load'], 'with 8 pF more load')):
        print(f"  touch chip, {what}: C2 of {c['cap']} nF, answers after {c['answer']:.0f} ms. Counts, and 10 is a hand:", ', '.join(f'{k} {v:.1f}' for k, v in c['seen'].items()), '' if c['good'] else '(NOT GOOD)')
    if f['note']: print('  !', f['note'])
    for line in wrong + bad: print('  ✗', line)
    return not (wrong + bad)


if __name__ == '__main__':
    wheels = [float(v) for v in sys.argv[1:]] or [Sizes().wheel]
    sys.exit(0 if all([report(Sizes(wheel=w)) for w in wheels]) else 1)
