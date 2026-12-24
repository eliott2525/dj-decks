"""Counts what a hand can press, touch or turn, on the second round (`strip/`) and on the third (`strip-3/`), and draws a frame around each.
Run from anywhere: uv run --quiet --with playwright python count.py OUT"""
import asyncio, sys
from pathlib import Path
from common import DECKS, all_there, browser, open_page, serve

OUT = Path(sys.argv[1])
# Places to touch that can be seen now. A dead letter of the search can't be touched, but it takes the place of a key, so it counts.
SCREEN = "[...document.querySelectorAll('.screen button')].filter((e) => e.checkVisibility() && e.clientWidth && !e.closest('.load-box:not(.on)'))"
# The two small push buttons and the keys N and M stand in for the edge of the wheel. They aren't buttons of the box.
BOX = "[...document.querySelectorAll('.above .control, .bench .control:not(.is-slower, .is-faster), .dial, .jog, .bench .tempo input')]"


async def main():
    OUT.mkdir(parents=True, exist_ok=True)
    with serve(DECKS) as base:
        async with browser() as b:
            for name, folder, states in (
                ('before', 'strip', {'waveform': None, 'loop sizes open': '.head .tab:nth-last-child(2)', 'jumps open': '.head .tab:last-child', 'lists': 'KeyB', 'search': 'KeyF'}),
                ('after', 'strip-3', {'waveform': None, 'lists': 'KeyB', 'search': 'KeyF'})):
                page = await open_page(b, f'{base}/{folder}/?panel=9&scale=true'); await all_there(page)
                box = await page.evaluate(f'(() => {{ const all = {BOX}; return [all.length, all.map((e) => e.querySelector(".words")?.textContent.trim() || e.className || e.type)] }})()')
                print(f'{name}: {box[0]} on the box: {", ".join(box[1])}')
                for state, way in states.items():
                    if way: await (page.keyboard.press(way) if way.startswith('Key') else page.locator(way).click())
                    await page.wait_for_timeout(250)
                    seen = await page.evaluate(f'{SCREEN}.map((e) => e.textContent.trim())')
                    print(f'  {len(seen):3} keys on the screen, {state}: {", ".join(seen)[:150]}')
                    if state == 'waveform':
                        await page.evaluate(f'for (const e of [...{SCREEN}, ...{BOX}]) {{ const r = e.getBoundingClientRect(), f = document.createElement("div"); f.className = "count-frame"; f.style.cssText = `position:fixed;left:${{r.left - 2}}px;top:${{r.top - 2}}px;width:${{r.width + 4}}px;height:${{r.height + 4}}px;border:3px solid #35d07f;border-radius:6px;z-index:9;pointer-events:none`; document.body.append(f) }}')
                        await page.screenshot(path=str(OUT / f'count-{name}.png'), clip={'x': 340, 'y': 40, 'width': 832, 'height': 790})
                        await page.evaluate('document.querySelectorAll(".count-frame").forEach((e) => e.remove())')
                await page.close()


asyncio.run(main())
