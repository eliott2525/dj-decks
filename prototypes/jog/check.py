"""Open the generated file offline, with WebGL disabled."""

import csv
import json
import math
from pathlib import Path

from playwright.sync_api import sync_playwright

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
assert sum(int(row["Quantité"]) for row in items if row["Quantité"].isdecimal()) == 24
assert sum(int(row["Quantité"]) for row in items if row["Référence budget"] == "07") == 6
assert len([p for p in items if p["Référence budget"] == "08"]) == 2
assert len([p for p in items if p["Référence budget"] == "04"]) == 2
basket = [list(map(float, row[3:7])) + [row[10], row[11]] for row in costs if row[0] in refs]
setup = sum(float(row[6]) for row in costs if row[0] == "Outil")
actual = [float(row[6]) for row in costs if row[0] == "Total indicatif"]
expected = [sum(n * price / size for n, _, size, price, *_ in basket)]
for wheels, reserve in ((1, False), (1, True), (2, True), (2, False)):
    expected.append(
        sum(
            min(
                math.ceil((n * wheels + extra * reserve) / size) * price,
                math.ceil((n * wheels + extra * reserve) / float(bulk)) * float(rate)
                if bulk
                else math.inf,
            )
            for n, extra, size, price, bulk, rate in basket
        )
        + (setup if reserve else 0)
    )
assert actual == [round(price, 2) for price in expected]
shipping = [float(row[6]) for row in costs if row[0] == "Port" and row[6]]
partial = [float(row[6]) for row in costs if row[0] == "Avec port partiel"]
assert partial == [round(price + sum(shipping), 2) for price in actual[2:4]]
assert len({len(r) for r in costs}) == 1
print("Verified quantities, print files and budget scenarios", actual, partial)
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
    assert [p["id"] for p in data["parts"]] == [row["Repère"] for row in items]
    for p in data["parts"]:
        assert p["xyz"] and p["tri"] and data["notes"][p["id"]]

    def shot(name):
        page.screenshot(path=out / (mode + "-" + name + ".png"), full_page=True)

    def click(selector):
        page.locator(selector).click(timeout=3000)

    shot("open")
    assert page.locator(".part").count() == 18
    assert page.locator("#scene").is_visible()
    assert page.locator("#scene").get_attribute("data-renderer") == mode
    for view in ("whole", "cut", "axis", "open"):
        click("[data-view=" + view + "]")
        if view != "open":
            shot(view)
    click("[data-view=axis]")
    click('g[data-id="02"] text')
    assert "J1-02.stl" in page.locator("#more").inner_text()
    click("#isolate")
    assert page.locator("#scene").is_visible()
    click("#isolate")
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
    for i in [1, 2, 5, 9, 14]:
        page.locator(".part").nth(i).click()
        assert ".stl" in page.locator("#more").inner_text()
        if i == 1:
            shot("rotor")
    click("#isolate")
    page.set_viewport_size({"width": 375, "height": 770})
    click("[data-view=open]")
    shot("phone")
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
    assert str(partial[0]).replace(".", ",") in page.locator("#reads b").first.inner_text()
    page.locator("#reads summary").first.click()
    assert page.locator("#reads details a").count() == len([r for r in costs if r[0] == "Port"])
    page.locator("#reads summary").last.click()
    page.locator("#reads input[type=checkbox]").first.check()
    page.locator("#bench").screenshot(path=out / "cpu-bench.png")
    page.locator("#reads").screenshot(path=out / "cpu-budget.png")
    assert page.locator("tbody tr").count() == len(refs)
    assert page.evaluate("document.documentElement.scrollWidth <= innerWidth")
    assert not errors, errors
    print(mode, "offline desktop + mobile interaction OK")
    b.close()
