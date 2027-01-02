"""Open the generated file offline, with WebGL disabled."""

from pathlib import Path

from playwright.sync_api import sync_playwright

root = Path(__file__).parent.resolve()
out = root / "dist"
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
    click("details#shop summary")
    assert page.locator("tbody tr").count() == 13
    assert page.evaluate("document.documentElement.scrollWidth <= innerWidth")
    assert not errors, errors
    print(mode, "offline desktop + mobile interaction OK")
    b.close()
