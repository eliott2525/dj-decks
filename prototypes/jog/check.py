"""Open the generated file offline, with WebGL disabled."""

import base64
import csv
import hashlib
import json
import math
import re
from pathlib import Path

import numpy as np
import trimesh
from playwright.sync_api import sync_playwright
from scipy.spatial import cKDTree

root = Path(__file__).parent.resolve()
out = root / "dist"
with (out / "J1-pieces.csv").open(encoding="utf-8-sig") as file:
    items = list(csv.DictReader(file, delimiter=";"))
with (out / "J1-budget.csv").open(encoding="utf-8-sig") as file:
    costs = list(csv.reader(file, delimiter=";"))[1:]
refs = {
    row[0]
    for row in costs
    if row[0] not in ("Outil", "Total indicatif", "Port", "À vérifier", "Avec port partiel")
}
assert all(row["Référence budget"] in refs for row in items)
assert {row["Fichier"] for row in items if row["Fichier"]} == {
    path.name for path in out.glob("J1-*.stl")
}
assert sum(int(row["Quantité"]) for row in items if row["Quantité"].isdecimal()) == 28
assert sum(int(row["Quantité"]) for row in items if row["Référence budget"] == "07") == 3
assert len([p for p in items if p["Référence budget"] == "08"]) == 2
assert len([p for p in items if p["Référence budget"] == "04"]) == 2
basket = [list(map(float, row[3:7])) for row in costs if row[0] in refs]
setup = sum(float(row[6]) for row in costs if row[0] == "Outil")
actual = [float(row[6]) for row in costs if row[0] == "Total indicatif"]
expected = [sum(n * price / size for n, _, size, price, *_ in basket)]
for wheels, reserve in ((1, False), (1, True), (2, True), (2, False)):
    expected.append(
        sum(
            math.ceil((n * wheels + extra * reserve) / size) * price
            for n, extra, size, price in basket
        )
        + (setup if reserve else 0)
    )
assert actual == [round(price, 2) for price in expected]
shipping = {row[1]: row[13:15] for row in costs if row[0] == "Port"}
assert shipping["digikey.fr"] == ["21.60", "0.00"]
assert all(v == ["", ""] for k, v in shipping.items() if k != "digikey.fr")
assert {row[10] for row in costs if row[0] in refs} == set(shipping)
partial = [float(row[6]) for row in costs if row[0] == "Avec port partiel"]
for i, wheels in enumerate((1, 2)):
    for row in costs:
        if row[0] in refs:
            n, extra, size, price = map(float, row[3:7])
            qty = math.ceil((n * wheels + extra) / size)
            assert int(row[11 + i]) == qty
            assert float(row[13 + i]) == round(price * qty, 2)
    assert round(sum(float(row[13 + i] or 0) for row in costs), 2) == partial[i]
    assert partial[i] == round(actual[2 + i] + sum(float(v[i] or 0) for v in shipping.values()), 2)
assert len({len(r) for r in costs}) == 1
print("Verified quantities, print files and budget scenarios", actual, partial)


def compare_models(data):
    for name, digest in data["digests"].items():
        assert hashlib.sha256((out / name).read_bytes()).hexdigest() == digest, name
    rev = hashlib.sha256(json.dumps(data["digests"], separators=(",", ":")).encode()).hexdigest()[
        :12
    ]
    assert data["revision"] == rev
    assert {row["Modèle"] for row in items} == {rev} == {row[-1] for row in costs}
    scene = trimesh.load_scene(out / "J1.glb")
    assert len(scene.geometry) == len(items)

    def matches(a, b):
        for x, y in ((a, b), (b, a)):
            assert cKDTree(x).query(y)[0].max() < 0.005

    for p in data["parts"]:
        name = p["id"] + " " + p["name"]
        mesh = scene.geometry[name]
        vertices = np.array(mesh.vertices)[:, [0, 2, 1]] * [1000, -1000, 1000]
        xyz = np.frombuffer(base64.b64decode(p["xyz"]), dtype="<i2").reshape(-1, 3) / 200
        matches(vertices, xyz)
        if p.get("file"):
            print_mesh = trimesh.load_mesh(out / p["file"])
            print_xyz = vertices.copy()
            if p["id"] != "09":
                print_xyz *= [1, -1, -1]
            print_xyz[:, :2] -= (print_xyz[:, :2].max(axis=0) + print_xyz[:, :2].min(axis=0)) / 2
            print_xyz[:, 2] -= print_xyz[:, 2].min()
            matches(print_mesh.vertices, print_xyz)
            assert abs(print_mesh.volume - mesh.volume * 1e9) < 0.2
        # Compare actual filled SVG area and a fresh cut of the exported solid.
        polygons = [
            np.fromstring(t.replace(",", " "), sep=" ").reshape(-1, 2)
            for t in re.findall("M(.*?)Z", p["path"])
        ]

        def det(a, b):
            return a[:, 0] * b[:, 1] - a[:, 1] * b[:, 0]

        area = abs(sum(det(a, np.roll(a, -1, axis=0)).sum() / 2 for a in polygons))
        lines, facets = trimesh.intersections.mesh_plane(
            mesh, [0, 0, 1], [0, 0, 0], return_faces=True
        )
        measured = 0
        if len(lines):
            a, b = lines[:, :, :2].transpose(1, 0, 2) * 1000
            sign = np.sign(det(mesh.face_normals[facets, :2], b - a))
            measured = abs(np.sum(sign * det(a, b)) / 2)
        assert abs(area - measured) < 0.12, (name, area, measured)
    print("Matching model", rev, "HTML, STL, GLB, cross sections and CSVs")


with sync_playwright() as pw:
    mode = "cpu"
    b = pw.chromium.launch(args=["--disable-webgl"])
    page = b.new_page(viewport={"width": 1000, "height": 810}, offline=True)
    errors = []
    page.on("pageerror", lambda e: errors.append(str(e)))
    page.on(
        "console", lambda m: print(m.type, m.text[:125]) if m.type in ("error", "warning") else None
    )
    page.goto((out / "J1.html").as_uri())
    page.wait_for_selector(".part")
    data = json.loads(page.locator("#data").text_content())
    compare_models(data)
    assert [p["id"] for p in data["parts"]] == [row["Repère"] for row in items]
    for p in data["parts"]:
        assert p["xyz"] and p["tri"] and data["notes"][p["id"]]

    def shot(name):
        page.screenshot(path=out / (mode + "-" + name + ".png"), full_page=True)

    def click(selector):
        page.locator(selector).click(timeout=3000)

    assert page.locator(".part").count() == len(items)
    assert page.locator("#slice").is_visible()
    assert page.locator("[data-view=axis]").get_attribute("aria-pressed") == "true"
    assert data["revision"] in page.locator("#revision").inner_text()
    assert page.locator("#scene").get_attribute("data-renderer") == mode
    for view in ("axis", "brake", "whole", "cut", "open"):
        click("[data-view=" + view + "]")
        shot(view)
        if view not in ("open", "whole"):
            for label in page.locator("#slice g[data-id]").all():
                ident = label.get_attribute("data-id")
                assert label.evaluate("""el => {
                    const path = el.ownerSVGElement.querySelector('path[data-id="' + el.dataset.id + '"]')
                    const dot = el.querySelector('circle')
                    return path.isPointInFill(new DOMPoint(+dot.getAttribute('cx'), +dot.getAttribute('cy')))
                }"""), (view, ident)
                click(f'g[data-id="{ident}"] text')
                assert page.locator("#partName").inner_text().startswith(ident)
                assert (
                    page.locator(f'#slice > path[data-id="{ident}"]').get_attribute("opacity")
                    == "1"
                )
                click(f'g[data-id="{ident}"] text')
    click("[data-view=axis]")
    click("#motion")
    assert page.locator('path[data-id="04a"]').get_attribute("fill") == "#d07524"
    assert page.locator('path[data-id="04b"]').get_attribute("fill") == "#427598"
    shot("motion")
    click('g[data-id="06"] text')
    click("[data-view=cut]")
    assert page.locator("#partName").inner_text().startswith("06")
    click("[data-view=axis]")
    click('g[data-id="02"] text')
    assert "J1-02.stl" in page.locator("#more").inner_text()
    click("#isolate")
    assert page.locator("#scene").is_visible()
    page.locator("#scene").click()
    assert page.locator("#isolate").inner_text() == "Replacer"
    click("#flip")
    click("#rotate")
    page.wait_for_selector('#scene[data-marker="02"]', timeout=4000)
    click("#rotate")
    click("#isolate")
    assert page.locator("[data-view=axis]").get_attribute("aria-pressed") == "true"
    click("g[data-id='02'] text")
    click("#motion")
    click("[data-view=open]")
    box = page.locator("#scene").bounding_box()
    x, y = box["x"] + box["width"] / 2, box["y"] + box["height"] / 2
    before = page.locator("#scene").screenshot()
    page.mouse.move(x, y)
    page.mouse.down()
    page.mouse.move(x + 55, y + 86, steps=6)
    page.mouse.up()
    assert before != page.locator("#scene").screenshot()
    click("#reset")
    click("#plus")
    click("#minus")
    click("#flip")
    assert page.locator("#flip").inner_text() == "Dessus"
    click("#flip")
    assert page.locator("#flip").inner_text() == "Dessous"
    click("#motion")
    click("#rotate")
    assert page.locator("#rotate").get_attribute("aria-pressed") == "true"
    click("#rotate")
    page.locator("#explode").fill("0")
    assert page.locator("#amount").inner_text() == "0 %"
    click("#reset")
    page.mouse.click(x, y)
    assert page.locator("#partName").inner_text().startswith("01")
    click("#isolate")
    assert page.locator("#isolate").inner_text() == "Replacer"
    for i in [2, 3, 5, 9, 14]:
        click(f'[data-part="{i:02}"]')
        assert ".stl" in page.locator("#more").inner_text()
        if i == 2:
            shot("rotor")
    click("#isolate")
    page.set_viewport_size({"width": 375, "height": 770})
    click("[data-view=open]")
    shot("phone")
    click('[data-part="14"]')
    for v in ("axis", "brake", "cut"):
        click(f"[data-view={v}]")
        page.locator("#slice").screenshot(path=out / ("cpu-phone-" + v + ".png"))
    click("details#sample summary")
    assert page.locator("#gauge path").count() == 2
    assert "24,90" in page.locator("#gauge").text_content()
    assert "52,16" in page.locator("#gauge").text_content()
    shot("sample")
    click("details#how summary")
    assert page.locator("#foot").get_attribute("d").startswith("M")
    assert "87,68" in page.locator("#spacing").text_content()
    assert page.evaluate("document.documentElement.scrollWidth <= innerWidth")
    click("details#shop > summary")

    def check_orders():
        headline = page.locator("#reads b").first.inner_text()
        assert all(f"{v:.2f}".replace(".", ",") in headline for v in partial)
        assert page.locator("#reads .purchases").count() == len(shipping)
        assert page.locator("#reads tr[data-id]").count() == len(refs)
        for row in costs:
            if row[0] in refs:
                listing = page.locator(f'#reads tr[data-id="{row[0]}"]')
                assert listing.locator("a").get_attribute("href") == row[7]
                for i, cell in enumerate(listing.locator("td.num").all()):
                    assert cell.inner_text().startswith("× " + row[11 + i] + "\n")
                    assert row[13 + i].replace(".", ",") in cell.inner_text()
        click("#freight summary")
        assert page.locator("#freight a").count() == len(shipping)
        click("#equipment summary")
        page.locator("#reads input[type=checkbox]").first.check()
        click("#alternatives summary")
        assert page.locator('#alternatives a[href*="aliexpress.com"]').count() >= 5
        assert page.locator('#alternatives a[href*="temu.com"]').count() == 1
        assert page.evaluate("document.documentElement.scrollWidth <= innerWidth")

    check_orders()
    page.locator("#bench").screenshot(path=out / "cpu-bench.png")
    page.locator("#reads").screenshot(path=out / "cpu-budget.png")
    page.goto((out / "J1-achats.html").as_uri())
    assert data["revision"] in page.locator("body").inner_text()
    check_orders()
    page.set_viewport_size({"width": 960, "height": 900})
    shot("orders")
    assert not errors, errors
    print(mode, "offline desktop + mobile interaction OK")
    b.close()
