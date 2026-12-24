"""Every fault that a tester found, as a test. It drives the page with keys and touches, as a person does.
Run from anywhere: uv run --quiet --with playwright python faults.py loops|lines|lists|words [OUT]. With OUT it also saves a few pictures."""
import asyncio, sys
from pathlib import Path
from common import DECKS, all_there, browser, open_page, serve, to_beat

PART = sys.argv[1]
OUT = Path(sys.argv[2]) if len(sys.argv) > 2 else None
rows = []
def say(name, ok, saw=''): rows.append(ok); print(f'{"PASS" if ok else "FAIL"}  {name}  {saw}')


async def main():
    if OUT: OUT.mkdir(parents=True, exist_ok=True)
    with serve(DECKS) as base:
        async with browser() as b:
            async def start(q=''): 
                page = await open_page(b, f'{base}/strip-3/?panel=9&scale=large{q}')
                await page.mouse.click(5, 855); await all_there(page)
                return page
            page = await start()
            see = lambda what: page.evaluate(f'() => {{ const p = deck.players[0], v = p.view(), s = deck.faces[0].seen; return {what} }}')
            wait = page.wait_for_timeout
            async def key(k, ms=140): await page.keyboard.press(k); await wait(ms)
            async def hold(k, ms, after=140): await page.keyboard.down(k); await wait(ms); await page.keyboard.up(k); await wait(after)
            async def load(id): await page.evaluate(f'deck.players[0].load({id})'); await all_there(page); await wait(120)
            tab = lambda name: page.locator(f'.to-{name}').click()
            pic = lambda n: page.locator('.screen').first.screenshot(path=str(OUT / f'{n}.png')) if OUT else asyncio.sleep(0)

            if PART == 'loops':
                # The loop knob and its size
                await key('Space', 900)
                for gap in (20, 60, 150, 250):
                    await key('l', gap); await key('l', 200); on = await see('v.loop?.beats')
                    await wait(320); await key('l', gap); await key('l', 200); off = await see('v.loop')
                    say(f'a loop knob that bounces after {gap} ms', on == 4 and off is None, f'on {on}, then {off}'); await wait(320)
                await key('l', 200)
                for _ in range(7): await key('x', 60)
                await wait(150); most = await see('v.loop.beats'); was = await see('v.loop.start'); await key('ArrowRight', 250)
                say('a loop stops at 64 beats, and the arrows still move it', most == 64 and await see('v.loop.start') > was, f'{most} beats')
                await wait(200); await key('l', 200)
                await page.evaluate('() => { const d = document.querySelectorAll(".dial")[0]; d.dispatchEvent(new WheelEvent("wheel", { deltaY: -78, cancelable: true })) }'); await wait(100)
                say('three steps of the loop knob in one go count as three', await see('p.loopSize') == .5, str(await see('p.loopSize')))
                await page.evaluate('deck.players[0].loopSize = 4')

                # Loop in by mistake
                await key('i', 600); open_ = await see('Boolean(v.would)'); await key('l', 200)
                say('the loop knob forgets a Loop in', open_ and await see('!v.would && !v.loop && v.mark === null'))
                await wait(320); await key('i', 300); await page.evaluate('deck.players[0].press("jump", 64)'); await wait(1600)
                say('a Loop in is forgotten after 64 beats', await see('!v.would && !v.loop'))
                await key('i', 700); await key('o', 60); await key('o', 200)
                say('Loop out that bounces keeps the loop', await see('v.loop?.beats') is not None); await wait(500); await key('o', 200)
                say('Loop out again leaves', await see('v.loop') is None)
                await key('Space', 200)

            if PART == 'lines':
                # The red lines. 88: wrong by two beats, and the track says so. 131: the analysis isn't sure.
                await load(88); first = await see('p.barShift')
                await hold('Enter', 700); moved = await see('p.barShift'); await pic('grid')
                await tab('browse'); await wait(120)
                say('leaving by a tab puts the red lines back', moved != first and await see('p.barShift') == first and await see('v.grid') == 'doubtful', f'{first}, {moved}, {await see("p.barShift")}, {await see("v.grid")}')
                await key('w'); await page.keyboard.down('Enter'); await wait(100); await page.keyboard.press('ArrowDown'); await page.keyboard.up('Enter'); await wait(150)
                say('hold and turn does one thing', await see('p.changesFallOn()') == 1 and await see('s.grid'), f'the parts begin on beat {await see("p.changesFallOn()")}')
                await key('Enter'); say('a push keeps them', await see('v.grid') == 'set' and not await see('s.grid'))
                await load(131); await hold('Enter', 700); await tab('wave'); await wait(120)
                say('a warning stays when nobody answered it', await see('v.grid') == 'unsure' and not await see('s.grid'), await see('v.grid'))
                await hold('Enter', 700); await page.evaluate('deck.players[0].load(88)'); await wait(200)
                say('a new track closes the red lines', not await see('s.grid') and await see('p.barShift') == first)
                await load(88); await key('Space', 400); await key('l', 250); loop = await see('v.loop.start')
                await hold('Enter', 700); await key('Enter'); say('repairing the red lines leaves the loop alone', await see('v.loop?.start') == loop and await see('v.grid') == 'set')
                await wait(200); await key('l', 200); await key('Space', 200)

            if PART == 'lists':
                # Lists
                await page.evaluate('deck.players[0].load(17)'); await all_there(page); await key('b'); await page.locator('.entry').nth(2).click(); await wait(400)
                here = await see('v.track.id'); await key('Enter', 60); await key('Enter', 300)
                say('two pushes on a playlist open it and load nothing', await see('v.track.id') == here and await see('s.list.crate') != '')
                await wait(300); await key('Enter', 300); say('a push after that loads', await see('v.track.id') != here)
                alone = await page.evaluate("async () => { const { tracks, find } = await import('../core/library.js'); return tracks.find((t) => !find({ near: { bpm: t.bpm * .88, reach: .05 }, fits: t }).length && find({ near: { bpm: t.bpm, reach: .05 }, fits: t }).length)?.id }")
                await page.evaluate(f'() => {{ deck.players[0].load({alone}); deck.players[0].press("tempo", -.12) }}'); await wait(250); await key('b'); await page.locator('.entry').nth(1).click(); await wait(200)
                none = await see('s.list.ids.length'); await page.evaluate('deck.players[0].press("tempo", 0)'); await wait(300)
                say('an empty “Fits now” fills itself when the tempo changes', alone is not None and none == 0 and await see('s.list.ids.length') > 0, f'track {alone}: {none}, then {await see("s.list.ids.length")}')
                await key('f'); 
                for c in 'northernpressureribbon':
                    k = page.locator('.board .key:not(.dead)', has_text=c.upper()).first
                    if await k.count(): await k.click(); 
                for _ in range(24): await page.evaluate('document.querySelectorAll(".board .word")[1].dispatchEvent(new PointerEvent("pointerdown", { bubbles: true }))')
                await wait(100); say('Delete until nothing is left', await see('s.list.text') == '' and await see('s.list.ids.length') == 0)

            if PART == 'words':
                # Words that must fit, on both panels
                await key('w'); await key('Space', 300)
                for panel in '97':
                    await page.locator('.choice button', has_text=f'{panel} inch').click(); await wait(150)
                    bad = []
                    for beats in (1 / 32, 13 / 16, 13 / 128, 1.75, 3.5, 64, 4):
                        r = await page.evaluate('''async (n) => { const p = deck.players[0]; p.loopSize = n; await new Promise((f) => setTimeout(f, 60))
                          const inner = (a, b) => { const x = document.querySelector(a), r = document.createRange(); r.selectNodeContents(x); const s = r.getBoundingClientRect(), o = document.querySelector(b).getBoundingClientRect(); return s.left >= o.left && s.right <= o.right && r.getClientRects().length === 1 }
                          return [document.querySelector('.size').textContent, inner('.size', '.loop'), inner('.jump .label', '.screen')] }''', beats)
                        if not all(r[1:]): bad.append(r[0])
                    await page.evaluate('() => { const p = deck.players[0]; p.press("quantize", false); p.press("loopIn") }'); await wait(2200); await page.evaluate('deck.players[0].press("loopOut")'); await wait(250)
                    free = await page.evaluate("[document.querySelector('.size').textContent, document.querySelector('.size').getClientRects().length, document.querySelector('.size').scrollWidth <= document.querySelector('.loop').clientWidth]")
                    say(f'sizes fit on {panel} inch', not bad and free[1] == 1 and free[2], f'too wide: {bad or "none"}. Without beats: {free[0]}')
                    await pic(f'{panel}-free'); await page.evaluate('() => { const p = deck.players[0]; p.press("loopExit"); p.press("quantize", true) }'); await wait(150)
            say('no page error', not page.errors, str(page.errors[:2]))
    print(f'{sum(rows)} of {len(rows)} pass')
    sys.exit(0 if all(rows) else 1)


asyncio.run(main())
