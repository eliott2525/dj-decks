"""Builds the box from out/placement.json as real solid shapes, with every hole cut out. Two uses:
  python cad.py            a second check of the distances, with another program than check.ts (OpenCascade)
  python cad.py --step     also writes out/<box>.step, to open in a CAD program
Add a box name to do only that one. Needs build123d (pip install build123d)."""
import json, math, sys
from itertools import combinations
from pathlib import Path
from build123d import Axis, Box, Compound, Cylinder, Edge, Face, Location, Plane, Pos, Rot, Shell, Solid, Vector, Wire, export_step

HERE = Path(__file__).resolve().parent
OUT = HERE / "out"

def hull(points):
    """The convex body around a few points, from its flat sides."""
    pts = []
    for p in points:
        if all(math.dist(p, q) > 1e-6 for q in pts): pts.append(tuple(p))
    sides = {}
    for a, b, c in combinations(pts, 3):
        n = (Vector(*b) - Vector(*a)).cross(Vector(*c) - Vector(*a))
        if n.length < 1e-9: continue
        n = n.normalized()
        away = [n.dot(Vector(*p) - Vector(*a)) for p in pts]
        if min(away) < -1e-4 and max(away) > 1e-4: continue
        if max(away) > 1e-4: n = n * -1
        on = tuple(i for i, d in enumerate(away) if abs(d) <= 1e-4)
        sides[on] = n
    faces = []
    for on, n in sides.items():
        mid = sum((Vector(*pts[i]) for i in on), Vector()) * (1 / len(on))
        u = (Vector(*pts[on[0]]) - mid).normalized(); v = n.cross(u)
        ring = sorted(on, key=lambda i: math.atan2((Vector(*pts[i]) - mid).dot(v), (Vector(*pts[i]) - mid).dot(u)))
        faces.append(Face(Wire.make_polygon([pts[i] for i in ring], close=True)))
    return Solid(Shell(faces))

def shape(p, frames):
    if "hull" in p: return hull(p["hull"])
    if "box" in p: s = Box(*p["box"])
    else:
        r, l = p["rod"]
        s = Cylinder(r, l)  # along z
        s = {"z": s, "y": Rot(90, 0, 0) * s, "x": Rot(0, 90, 0) * s}[p["along"]]
    s = Pos(*p["at"]) * s
    return frames[p["frame"]] * s if p.get("frame") else s

def tool(h, box, frames):
    """What a hole takes away."""
    if "diameter" in h: s = Cylinder(h["diameter"] / 2, 40)
    else: s = Box(h["width"], h["height"], 40)
    x, v = h["at"]
    if h["in"] == "back wall": return Pos(x, v, box["backWall"]["inside"]) * s
    s = Rot(90, 0, 0) * s
    if h["in"] == "floor": return Pos(x, 5.5, v) * s
    return frames["screen" if h["in"] == "screen sheet" else "field"] * Pos(x, -2, v) * s

def build(box):
    frames = {k: Pos(*f["middle"]) * Rot(f["tilt"], 0, 0) for k, f in box["sheets"].items()}
    things = {}
    for t in box["parts"] + box["case"]:
        c = Compound([x for p in t["shapes"] for x in shape(p, frames).solids()])
        for h in box["holes"]:
            if h["in"] == t["id"]: c = Compound((c - tool(h, box, frames)).solids())
        things[t["id"]] = (c, t)
    return things

def middle(line, first, last):
    """A cable without the piece at an end that sits in its plug."""
    def drop(pts, cut):
        left = cut
        if not cut: return pts
        for a, b in zip(range(len(pts)), pts[1:]):
            l = math.dist(pts[a], b)
            if l > left: return [tuple(p + (q - p) * left / l for p, q in zip(pts[a], b))] + pts[a + 1:]
            left -= l
        return []
    return drop(drop(list(map(tuple, line)), first)[::-1], last)[::-1]

def check(name, box):
    things, wrong = build(box), []
    cables = {c["id"]: c for c in box["cables"]}
    def ends(k, other):
        """Which ends of cable k go into the other thing."""
        names = {other, things[other][1]["belongsTo"]} if other in things else {other}
        return tuple(bool(names & set(cables[k]["plugsInto"][e])) for e in ("first", "last"))
    lines = {c["id"]: (Wire.make_polygon(c["line"], close=False), c["thick"] / 2) for c in box["cables"] if "line" in c}
    said = {frozenset(d[:2]): d[2] for d in box["distances"]}
    worst, compared = 0.0, 0
    def between(a, b):
        r = 0
        s = []
        for k in (a, b):
            if k in lines:
                other = b if k == a else a
                at = ends(k, other); cut = cables[k]["plugEnd"]
                s.append(Wire.make_polygon(middle(cables[k]["line"], cut * at[0], cut * at[1]), close=False) if any(at) else lines[k][0]); r += lines[k][1]
            elif k in things: s.append(things[k][0])
            else: return None  # a room of air
        return s[0].distance_to(s[1]) - r
    # 1. The same distances as check.ts, measured on real shapes.
    for pair, mm in said.items():
        if len(pair) < 2: continue
        a, b = sorted(pair); d = between(a, b)
        if d is None: continue
        compared += 1
        # check.ts makes a round thing up to 0.9 % too large and does not know the holes, so it may only be too strict.
        if d < mm - 0.05: wrong.append(f"{a} and {b}: {d:.2f}, but check.ts says {mm:.2f}")
        worst = max(worst, d - mm if d - mm < 3 else 0)
    # 2. Nothing goes through anything, also where a part passes a wall. The holes are cut out, so only air may be left.
    ids = list(things)
    cut = 0
    for a, b in combinations(ids, 2):
        (sa, ta), (sb, tb) = things[a], things[b]
        if ta in box["case"] and tb in box["case"]: continue
        if {a, b} == {"flat cable", "screen"}: continue  # its end sits in the socket of the screen
        through = b in ta.get("goesThrough", []) or a in tb.get("goesThrough", [])
        if ta["belongsTo"] == tb["belongsTo"] and not through: continue
        if ta["belongsTo"] == "controls" or tb["belongsTo"] == "controls":
            if through: continue  # the openings of the keys belong to the case
        if not sa.bounding_box().overlaps(sb.bounding_box()): continue
        both = [x.volume for x in (sa.intersect(sb) or [])] if through else []
        cut += 1
        if sum(both) > 0.5: wrong.append(f"{a} goes through the metal of {b}: {sum(both):.0f} cubic mm")
    print(f"{name}: {compared} distances measured again, {cut} pairs looked at for metal in metal, {'nothing wrong' if not wrong else f'{len(wrong)} WRONG'}. check.ts was at most {worst:.2f} mm too strict")
    for w in wrong: print("  -", w)
    return things, lines, wrong

def step(name, box, things, lines):
    out = []
    for t in box["parts"] + box["case"]:
        c = things[t["id"]][0]; c.label = f"{t.get('no', 0):02d} {t['id']}" if t.get("no") else t["id"]; out.append(c)
    for c in box["cables"]:
        if "line" not in c: continue
        pieces = []
        for a, b in zip(c["line"], c["line"][1:]):
            d = Vector(*b) - Vector(*a)
            if d.length > 1e-3: pieces.append(Solid.make_cylinder(c["thick"] / 2, d.length, Plane(origin=a, z_dir=d)))
        k = Compound(pieces); k.label = f"{c['no']:02d} cable {c['id']}"; out.append(k)
    whole = Compound(children=out); whole.label = name
    export_step(whole, str(OUT / f"{name}.step"))
    print(f"  wrote out/{name}.step, {(OUT / f'{name}.step').stat().st_size // 1024} KB")

if __name__ == "__main__":
    names = [a for a in sys.argv[1:] if not a.startswith("--")]
    data, bad = json.loads((OUT / "placement.json").read_text())["boxes"], 0
    for name, box in data.items():
        if names and name not in names: continue
        things, lines, wrong = check(name, box); bad += len(wrong)
        if "--step" in sys.argv and "test-card-inside" in name: step(name, box, things, lines)
    sys.exit(1 if bad else 0)
