"""Takes the pictures of the screen, webp, 1200 pixels wide.   python look.py OUT [png]. With png it saves both kinds."""
import asyncio, base64, sys
from pathlib import Path
sys.dont_write_bytecode = True
from common import DECKS, all_there, browser, open_page, serve, to_beat

WIDE = 1280
WEBP = '''async ([png, wide]) => { const i = await createImageBitmap(await (await fetch('data:image/png;base64,' + png)).blob()), c = document.createElement('canvas'); c.width = wide; c.height = Math.round(i.height * wide / i.width)
  const g = c.getContext('2d'); g.imageSmoothingQuality = 'high'; g.drawImage(i, 0, 0, c.width, c.height); const b = await new Promise((ok) => c.toBlob(ok, 'image/webp', .9)), r = new FileReader(); return new Promise((ok) => { r.onload = () => ok(r.result.split(',')[1]); r.readAsDataURL(b) }) }'''


async def fit(page):
    await page.evaluate('''(wide) => { for (const s of document.querySelectorAll('.screen')) { const mm = wide / 197.2; s.style.setProperty('--mm', `${mm}px`); s.style.width = `${wide}px`; s.style.height = `${Math.round(114.6 * mm)}px` } }''', WIDE)


async def main(out, raw):
    out.mkdir(parents=True, exist_ok=True)
    with serve(DECKS) as url:
        async with browser() as b:
            async def photo(page, name, i=0):
                await page.mouse.move(2, 2); await page.wait_for_timeout(250)
                png = await page.locator('.screen').nth(i).screenshot()
                if raw: (out / f'{name}.png').write_bytes(png)
                (out / f'{name}.webp').write_bytes(base64.b64decode(await page.evaluate(WEBP, [base64.b64encode(png).decode(), 1200])))
            async def one():
                page = await open_page(b, f'{url}/screen/?panel=9&scale=large', view=(1512, 1000)); await fit(page); await all_there(page)
                await to_beat(page, 126); await photo(page, 'wave')
                await page.keyboard.press('b'); await page.wait_for_timeout(200)
                for _ in range(4): await page.keyboard.press('ArrowDown'); await page.wait_for_timeout(300)
                await photo(page, 'browse')
                await page.locator('.tools .key', has_text='Preview').click(); await photo(page, 'browse-preview')
                await page.locator('.tools .key', has_text='Info').click(); await photo(page, 'browse-wide')
                await page.locator('.browser .tools .key', has_text='Preview').click(); await page.locator('.browser .tools .key', has_text='Info').click()
                await page.locator('.kind', has_text='Artist').click(); await photo(page, 'browse-artists')
                await page.locator('.kind', has_text='BPM').click(); await photo(page, 'browse-bpm')
                await page.keyboard.press('f'); await page.wait_for_timeout(150)
                for c in 'late': await page.locator('.type:not(.word)', has_text=c.upper()).first.click(); await page.wait_for_timeout(60)
                await photo(page, 'search')
                await page.keyboard.press('w'); await page.wait_for_timeout(200)
                await page.locator('.opens').first.click(); await page.keyboard.press('Space'); await page.wait_for_timeout(400); await page.locator('.loops .key').nth(4).click(); await page.wait_for_timeout(2300); await photo(page, 'loop')
                await page.keyboard.press('b'); await page.locator('.kind', has_text='Track').click(); await page.wait_for_timeout(150); await page.keyboard.press('ArrowDown'); await page.wait_for_timeout(100); await page.keyboard.down('Enter'); await page.wait_for_timeout(450); await page.keyboard.up('Enter'); await page.wait_for_timeout(100); await photo(page, 'question')
                if raw: await page.screenshot(path=str(out / 'whole-page.png'))
                await page.keyboard.press('b'); await page.wait_for_timeout(100); await page.keyboard.press('Space')
                await page.locator('.track').click(); await photo(page, 'info')
                print(page.errors)
                # A track with a wrong first beat looks like any other
                await page.evaluate('deck.players[0].load(88)'); await all_there(page); await to_beat(page, 64); await photo(page, 'doubtful')
                await page.close()
            async def seven():
                page = await open_page(b, f'{url}/screen/?panel=7&scale=true', view=(1512, 1000), scale=2); await all_there(page); await to_beat(page, 126); await photo(page, 'seven-wave'); await page.keyboard.press('b'); await photo(page, 'seven-browse'); await page.close()
            async def two():
                page = await open_page(b, f'{url}/screen/?panel=9&scale=large&two', view=(2700, 1000)); await fit(page); await all_there(page)
                await page.evaluate('() => { const [a, b] = deck.players; b.press("tempo", Math.round((a.track.bpm / b.track.bpm - 1) * 1000) / 1000) }')
                await to_beat(page, 126, 0); await to_beat(page, 30, 1)
                await page.evaluate('() => { deck.players[0].press("play"); setTimeout(() => deck.players[1].press("play"), 300) }'); await page.wait_for_timeout(1500)
                await photo(page, 'mix-1', 0); await photo(page, 'mix-2', 1); print(page.errors)
            await asyncio.gather(one(), seven(), two())

asyncio.run(main(Path(sys.argv[1]), 'png' in sys.argv[2:]))
