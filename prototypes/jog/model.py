"""J1. Millimetres, Z up, zero on the fixed deck. The same solids feed print, section and viewer."""

from __future__ import annotations

import base64
import json
import math
from pathlib import Path

import numpy as np
import trimesh
from manifold3d import Error, Mesh, OpType
from manifold3d import Manifold as M

OUT = Path("dist")
OUT.mkdir(exist_ok=True)
parts = []
solids = []
segments = 192
# Tune these DIAMETRAL offsets only after checking the matching printer/material.
shaft = 25 - 0.10
seat = 52 + 0.16
pilot = 2.5
magnet_seat = 6.14
cap_radius = 9.0
cap_bore = 5.05
head_radius = 3.0
brake_x = 79
bolt_r = 31
pin_r = 1.2
register_r = 27.9
register_play = 0.08
spring_length = 10.5
spring_rate = 0.60
preload = 2.5
tip = -2.4 - spring_length + preload
gap = 1.6
floor = -33.6
pad = 0.2
angles = (0, 120, 240)


def disk(r, lo, hi, x=0, y=0, n=segments):
    return M.cylinder(hi - lo, r, circular_segments=n).translate((x, y, lo))


def block(x, y, w, d, lo, hi):
    return M.cube((w, d, hi - lo)).translate((x - w / 2, y - d / 2, lo))


def hexagon(af, lo, hi):
    return disk(af / math.sqrt(3), lo, hi, brake_x, n=6)


def ring(ri, ro, lo, hi):
    return disk(ro, lo, hi) - disk(ri, lo - 1, hi + 1)


def radial(shape, a):
    return shape.rotate((0, 0, a))


def around(shape, angles=angles):
    return M.batch_boolean([radial(shape, a) for a in angles], OpType.Add)


def cone(a, b, lo, hi):
    return M.cylinder(hi - lo, a, b, circular_segments=segments).translate((0, 0, lo))


def hex_socket(af, lo, hi):
    return radial(disk(af / math.sqrt(3), lo, hi, n=6), 30).translate((bolt_r, 0, 0))


def bridge(x, r, outer, z, direction):
    # Two printable steps above a recessed head or nut. Each 0.2 mm layer
    # spans the previous slot. The final round hole needs no sacrificial skin.
    a, b, c = z, z + direction * 0.2, z + direction * 0.4
    first = block(x, 0, r * 2, outer * 2, min(a, b), max(a, b))
    second = block(x, 0, r * 2, r * 2, min(b, c), max(b, c))
    return first + second


def mesh_of(s):
    m = s.to_mesh()
    return trimesh.Trimesh(m.vert_properties[:, :3], m.tri_verts, process=False)


def encode(a):
    return base64.b64encode(a.tobytes()).decode()


def section_path(p):
    # Front cut through the centre and the brake. SVG coordinates point down.
    section = p.rotate((-90, 0, 0)).slice(0).to_polygons()
    return " ".join("M" + " ".join(f"{x:.3f},{-y:.3f}" for x, y in path) + "Z" for path in section)


def add(code, name, p, color, explode, *, rot=False, print_face=None, qty=1, ref=None, offset=0):
    assert p.status() == Error.NoError and p.volume() > 0, code
    m = mesh_of(p)
    assert m.is_volume, code
    record = {
        "id": code,
        "name": name,
        "color": color,
        "explode": explode,
        "rot": rot,
        "qty": qty,
        "offset": offset,
        "ref": ref or code,
        "box": list(p.bounding_box()),
    }
    if print_face is not None:
        assert len(p.decompose()) == 1, (code, [v.volume() for v in p.decompose()])
        part = p.rotate((print_face, 0, 0))
        x, y, z, u, v, _ = part.bounding_box()
        part = part.translate((-(x + u) / 2, -(y + v) / 2, -z))
        filename = f"J1-{code}.stl"
        mesh_of(part).export(OUT / filename)
        check = trimesh.load_mesh(OUT / filename)
        assert check.is_volume and check.body_count == 1 and abs(check.volume - p.volume()) < 0.1, (
            code
        )
        record.update(
            file=filename, size=check.extents.round(2).tolist(), cm3=round(p.volume() / 1000, 3)
        )
    record["path"] = section_path(p)
    record["xyz"] = encode(np.rint(m.vertices * 200).astype("<i2"))
    assert len(m.vertices) < 65536 and abs(m.vertices).max() < 163
    record["tri"] = encode(m.faces.astype("<u2"))
    parts.append(record)
    solids.append(p)


# Rotor face down on the bed. The circular top has no overhanging disc recess.
# The shallow flutes are negative cuts in a continuous skirt.
rotor = disk(95, gap, gap + 4) + ring(89, 95, -11, gap + 0.1)
rotor -= around(disk(2.5, -12, 6, 96.6, n=24), range(0, 360, 4))
rotor += disk(15.75, -3, gap + 0.1) + disk(shaft / 2, -23.4, -2.9)
# 45° root relief against the proposed inner ring chamfer. Try on the coupon.
rotor += cone(shaft / 2, shaft / 2 + 0.6, -3.6, -3)
# Locate the magnet in the rotor itself. Screw clearance in the cap must
# never determine where the magnet runs.
rotor += disk(4.6, -28.6, -23.3)
rotor -= disk(magnet_seat / 2, -30, -26.6)
rotor -= around(disk(pilot / 2, -24, -10, cap_radius, n=40))
add("01", "Disque alu", disk(75, gap + 4 + pad, gap + 7 + pad), "b8c5d2", 122, rot=True)
add("02", "Roue et axe", rotor, "35465d", 81, rot=True, print_face=180)

# Fixed carrier. Printed top down. Hole opens from the bottom. Four integral
# legs leave room for both modules, the harness and access from underneath.
body = disk(73, -5, 0) + disk(35, -23.35, -5)
# Each opposing pair sits on a bench rail along X. Thread a removable tie
# across the foot in Y and under the rail. No fastener inside the rotor.
foot_at = 62 / math.sqrt(2)
foot = ring(5.5, 10, -44, -5) - block(0, 0, 6, 22, -39, -36)
for x in (-foot_at, foot_at):
    for y in (-foot_at, foot_at):
        body += foot.translate((x, y, 0))
body += block(71, 0, 16, 17, -5, 0) + disk(9, -21.6, 0, brake_x)
body -= disk(23, -25, 1) + disk(seat / 2, -25, -3)
body -= disk(register_r + register_play, -25, -21.35)
body -= around(
    hex_socket(5.8, -5.2, 1) + disk(1.7, -25, 0, bolt_r, n=40) + bridge(bolt_r, 1.7, 2.88, -5.2, -1)
)
body -= disk(6.525, -14, 1, brake_x) + hexagon(10.4, -19, -13.9) + disk(3.3, -23, -18, brake_x)
body -= bridge(brake_x, 3.3, 5.2, -19, -1)
body -= block(24, -50, 7, 5, -6, 1)
add("03", "Socle fixe", body, "547fa1", 0, print_face=180)

# Bounding envelopes, not a reconstruction of the bearing races or balls.
# Keep the inner race separate to show its actual movement.
inner = ring(12.5, 16.25, -23.6, -3) - cone(12.5, 13.25, -3.75, -3)
add("04a", "Roulement · intérieur", inner, "e5ba7b", -35, rot=True, ref="04")
add("04b", "Roulement · extérieur", ring(16.25, 26, -23.6, -3), "97aabc", -35, ref="04", qty=0)

# The cap clamps the inner ring with 0.2 mm nominal clearance to the shaft end.
cap = ring(cap_bore, 15.75, -28.6, -23.6)
cap -= around(
    disk(1.7, -30, -23, cap_radius, n=40) + disk(head_radius, -30, -26.1, cap_radius, n=48)
)
add("05", "Flasque tournant", cap, "e99142", -55, rot=True, print_face=180)
add("06", "Aimant", disk(3, -29.2, -26.7), "dd5163", -76, rot=True)


# DIN 84. Show the root in the tapped part, the shank in the clearance hole.
def screw(x, z, length_free):
    s = disk(2.75, z - 2, z, x, n=48) - block(x, 0, 7, 0.8, z - 2.1, z - 1.25)
    return (
        s
        + disk(1.5, z, z + length_free, x, n=40)
        + disk(pilot / 2, z + length_free, z + 12, x, n=40)
    )


add("07", "Vis du flasque", around(screw(cap_radius, -26.1, 2.7)), "cba263", -64, qty=3, rot=True)
# PCB envelope and its sensing package. Wires leave downwards through the tray.
pcb = block(0, 6.5, 22, 28, floor + pad, floor + pad + 1.6)
for x in (-9, 9):
    for y in (-5.5, 5.5):
        pcb -= disk(1.3, -34, -30, x, y, n=36)
pcb += block(0, 0, 5, 4.4, floor + pad + 1.6, floor + pad + 2.7)
add("08", "Lecture de l’angle", pcb, "26ac99", -90)
tray = disk(35, -36.6, -23.6) - disk(23, floor, -22)
tray -= block(0, 19, 24, 7, -38, -22)
tray += ring(26.4, register_r, -23.7, -21.75)
for x in (-9, 9):
    for y in (-5.5, 5.5):
        tray += disk(pin_r, floor - 0.1, floor + 1.6, x, y, n=36)
# Two perpendicular sight lines from -X and -Y. No screw crosses either.
tray -= block(-30, 0, 16, 7, -31.8, -28.8) + block(0, -30, 7, 16, -31.8, -28.8)
tray -= around(
    disk(1.7, -38, -23, bolt_r, n=40)
    + disk(3.1, -38, -27, bolt_r, n=48)
    + (bridge(bolt_r, 1.7, 3.1, -27, 1) ^ disk(3.1, -28, -26, bolt_r, n=48))
)
add("09", "Support du capteur", tray, "729bbd", -106, print_face=0)
through = disk(2.75, -29, -27, bolt_r, n=48) - block(bolt_r, 0, 7, 0.8, -30, -28.25)
through += disk(1.5, -27, -2, bolt_r, n=40)
add("10", "Vis traversantes", around(through), "cba263", -137, qty=3)
add(
    "19",
    "Écrous du support",
    around(hex_socket(5.5, -5.2, -2.8) - disk(1.5, -6, -2, bolt_r, n=40)),
    "cba263",
    13,
    qty=3,
)

# One electrically joined electrode. At the overlap the second pair of
# strips rises by one foil thickness. Nominal adhesive included in 0.08 mm.
strips = around(block(47.5, 0, 25, 75, 0, 0.08), (0, 180))
bridge = block(0, 47.5, 70, 25, 0, 0.08)
for sign in (-1, 1):
    bridge += block(sign * 36.2, 47.5, 2.6, 25, 0.08, 0.16)
strips += around(bridge, (0, 180))
add("11", "Électrode cuivre", strips, "cf7940", 30, qty=4)
add("12", "Mesure du toucher", block(0, -50, 33, 20, -17.2, -5.2), "26ac99", -60, offset=-90)

# Loaded at the nominal setting. The commercial spring's wire is drawn
# schematically. Check the full cylindrical envelope independently below.
add("13", "Feutre", disk(5, -0.4, gap, brake_x, n=64), "eedab5", 44)
plunger = disk(6.4, -11.4, -0.4, brake_x, n=96) - disk(3.2, -12, -2.4, brake_x, n=72)
add("14", "Poussoir creux", plunger, "e99142", 31, print_face=180)
nut = hexagon(10, -19, -14) - disk(3, -20, -13, brake_x)
add("15", "Écrou prisonnier", nut, "92a2b3", 9)
add("16", "Contre-écrou", nut.translate((0, 0, -7.6)), "92a2b3", -22, ref="15")


def adjuster(end):
    return hexagon(10, end - 24, end - 20) + disk(3, end - 20, end, brake_x)


add("17", "Réglage du frein", adjuster(tip), "bccad4", -40)


def spring(end):
    # Faceted helical winding for the viewer. Closed ends are simplified.
    turn = np.linspace(0, 13 * np.pi, 261)
    h = np.linspace(end + 0.2, -2.6, len(turn))
    phi = np.arange(12) * np.pi / 6
    r = 2.5 + 0.2 * np.cos(phi)
    mesh = trimesh.Trimesh(
        vertices=np.stack(
            [
                brake_x + np.outer(np.cos(turn), r),
                np.outer(np.sin(turn), r),
                h[:, None] + 0.2 * np.sin(phi),
            ],
            axis=2,
        ).reshape(-1, 3),
        faces=helix_faces(len(turn)),
        process=False,
    )
    mesh.fix_normals()
    assert mesh.is_volume

    return M(Mesh(np.array(mesh.vertices, dtype=np.float32), np.array(mesh.faces, dtype=np.uint32)))


def helix_faces(n):
    faces = []
    end = (n - 1) * 12
    for i in range(n - 1):
        for j in range(12):
            a, b = i * 12 + j, i * 12 + (j + 1) % 12
            faces.extend([[a, b, b + 12], [a, b + 12, a + 12]])
    for i in range(1, 11):
        faces.extend([[0, i + 1, i], [end, end + i, end + i + 1]])
    return faces


add("18", "Ressort de frein", spring(tip), "bb8836", 20)


# Calibration sample only, not a part of the assembly. Includes the real
# shoulder, 3 pilot holes and a spigot of the same diameter as the rotor.
def coupon():
    boss = disk(15.75, 0, 4.6) + disk(shaft / 2, 4.6, 11)
    boss += cone(shaft / 2 + 0.6, shaft / 2, 4.6, 5.2)
    boss -= around(disk(pilot / 2, -1, 12, cap_radius, n=40))
    boss += disk(4.6, 10.9, 16.2)
    boss -= disk(magnet_seat / 2, 14.2, 17)
    gauge = ring(23, 30, 0, 3) + ring(seat / 2, 30, 3, 10)
    path = OUT / "TEST-fit.stl"
    mesh_of(boss + gauge).export(path)
    c = trimesh.load_mesh(path)
    assert c.is_volume and c.body_count == 2
    # Cut a foot back out of the finished carrier so this view includes
    # the actual printed openings, even after subsequent body operations.
    leg = body ^ block(foot_at, foot_at, 21, 21, -45, -5)
    leg_path = section_path(radial(leg.translate((-foot_at, -foot_at, 0)), 90))
    assert leg_path.count("M") == 4
    sample = {
        "boss": section_path(boss),
        "seat": section_path(gauge),
        "post_d": shaft,
        "housing_d": seat,
        "foot": leg_path,
        "rail_spacing": round(2 * foot_at, 2),
    }
    (OUT / "sample.json").write_text(json.dumps(sample))


def assembled_glb():
    # GLTF uses metres and Y up. One node for each selectable object.
    scene = trimesh.Scene()
    for part, solid in zip(parts, solids):
        mesh = mesh_of(solid.rotate((-90, 0, 0)))
        mesh.apply_scale(0.001)
        mesh.visual.face_colors = list(bytes.fromhex(part["color"])) + [255]
        name = part["id"] + " " + part["name"]
        scene.add_geometry(mesh, node_name=name, geom_name=name)
    path = OUT / "J1.glb"
    scene.export(path)
    saved = trimesh.load_scene(path)
    assert len(saved.geometry) == len(parts)
    assert np.allclose(saved.bounds, scene.bounds, atol=1e-6)


def check():
    count = 0
    # Bench, excluded from the wheel count. Check four straight tie paths
    # and both 25 × 25 mm rails against the finished assembly.
    for y in (-foot_at, foot_at):
        rail = block(0, y, 300, 25, -69, -44)
        for solid in solids:
            assert (solid ^ rail).volume() < 1e-4
        for x in (-foot_at, foot_at):
            strap = block(x, y, 4.8, 26, -39, -37.5)
            assert (strap ^ body).volume() < 1e-4
            assert (block(x, y, 21, 21, -45, -5) ^ body).volume() > 8000
    # Preserve two 0.4 mm roads between a counterbore and the centre opening.
    assert cap_radius - head_radius - cap_bore >= 0.8
    assert shaft / 2 - cap_radius - 1.5 >= 1.8
    for compression in (0, preload, 4):
        end = -2.4 - spring_length + compression
        assert -2.4 - end >= 3.2
        moving_brake = adjuster(end) + disk(2.7, end, -2.4, brake_x)
        for part, solid in zip(parts, solids):
            if part["id"] not in ("17", "18"):
                assert (solid ^ moving_brake).volume() < 1e-4, part["id"]
        print(
            "Spring compression mm, nominal force N:",
            compression,
            round(compression * spring_rate, 2),
        )
    for window in (block(-18, 0, 36, 3, -30.6, -29.3), block(0, -18, 3, 36, -30.6, -29.3)):
        for part, solid in zip(parts, solids):
            assert (solid ^ window).volume() < 1e-4, part["id"]
    worst = 0
    for i, a in enumerate(solids):
        for j, b in enumerate(solids[:i]):
            v = (a ^ b).volume()
            worst = max(v, worst)
            assert v < 1e-4, (parts[i]["id"], parts[j]["id"], v)
            count += 1
    print("Nominal intersections:", count, "pairs, max volume", worst, "mm³")
    for p in parts:
        if "file" in p:
            print(p["file"], p["size"], p["cm3"], "cm³")
    print("Pieces:", sum(p["qty"] for p in parts))
    # A test of residual play before fabrication, not a tolerance guarantee.
    print(
        "Radial clearance stack, excluding manufacture and play in the bearing:",
        round((25 - shaft + seat - 52 + magnet_seat - 6) / 2 + register_play + (1.3 - pin_r), 3),
        "mm",
    )
    print(
        "Magnet relative to inner race, nominal radial clearance sum:",
        round((25 - shaft + magnet_seat - 6) / 2, 3),
        "mm",
    )

    # Each moving body lies in its own axisymmetric envelope. Check a full
    # turn by filling even the flutes, counterbores and holes in that sweep.
    sweep = (
        disk(95, gap, gap + 4)
        + ring(89, 95, -11, gap + 0.1)
        + disk(75, gap + 4, gap + 7 + pad)
        + disk(15.75, -28.6, gap)
        + disk(16.25, -23.6, -3)
        + disk(3, -29.2, -28.6)
    )
    for p, solid in zip(parts, solids):
        overlap = (solid - sweep if p["rot"] else solid ^ sweep).volume()
        assert overlap < 1e-4, (p["id"], overlap)
    print(
        "360° envelope clear. Magnet to IC:",
        round(-29.2 - pcb.bounding_box()[-1], 3),
        "mm. Min foil clearance:",
        gap - strips.bounding_box()[-1],
        "mm.",
    )


if __name__ == "__main__":
    check()
    coupon()
    assembled_glb()
    parts.sort(key=lambda part: part["id"])
    (OUT / "parts.json").write_text(json.dumps(parts, ensure_ascii=False, separators=(",", ":")))
