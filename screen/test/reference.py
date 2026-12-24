"""Takes the pictures of the approved prototype that the real screen is compared with: 1280 x 720, laid out for the 7 inch panel.

    uv run --with playwright python screen/test/reference.py OUT

Every state is paused at a known place, so that the real program can be put in the same one. OUT/states.txt says how each was made."""
import asyncio, sys
from pathlib import Path
sys.dont_write_bytecode = True
ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / 'prototypes/deck-screen/screen/test'))
from common import DECKS, all_there, browser, open_page, serve, to_beat

FIT = "() => { for (const s of document.querySelectorAll('.screen')) { s.style.setProperty('--mm', `${1280 / 154.6}px`); s.style.width = '1280px'; s.style.height = '720px' } }"


async def main(out):
    out.mkdir(parents=True, exist_ok=True)
    said = []
    with serve(DECKS) as url:
        async with browser() as b:
            async def start(two=False):
                page = await open_page(b, f'{url}/screen/?panel=7&scale=large{"&two" if two else ""}', view=(2700 if two else 1512, 1100))
                await page.evaluate(FIT); await all_there(page); return page

            async def photo(page, name, how, i=0):
                await page.mouse.move(2, 2); await page.wait_for_timeout(700)
                await page.locator('.screen').nth(i).screenshot(path=str(out / f'{name}.png'))
                said.append(f'{name}: {how}')

            async def touch(page, what, text=None): await page.locator(what, has_text=text).first.dispatch_event('pointerdown') if text else await page.locator(what).first.dispatch_event('pointerdown')

            async def wave():
                page = await start(); await to_beat(page, 126); await photo(page, 'wave', 'song 17, paused on beat 126')
                for _ in range(5): await page.keyboard.press('ArrowUp')
                p = await page.evaluate('deck.players[0].view().n'); await photo(page, 'wave-far', 'the same, 5 steps of the knob against the clock')
                for _ in range(9): await page.keyboard.press('ArrowDown')
                await photo(page, 'wave-near', 'then 9 steps with the clock')
                for _ in range(5): await page.keyboard.press('ArrowUp')
                await page.keyboard.press('s'); await page.keyboard.press('k'); await page.keyboard.press('Shift+Equal'); await page.keyboard.press('Equal'); await photo(page, 'wave-switches', '5 steps back, Slip on, Key lock off, tempo +1.1%')
                await page.keyboard.press('s'); await page.keyboard.press('k'); await page.keyboard.press('r')
                await touch(page, '.opens', 'jump'); await photo(page, 'jumps', 'Beat jump open'); await touch(page, '.opens', 'jump')
                await page.keyboard.down('Enter'); await page.wait_for_timeout(700); await page.keyboard.up('Enter'); await page.keyboard.press('ArrowDown'); await photo(page, 'grid', 'Grid open, one step with the clock')
                await touch(page, '.grids .key', 'Reset'); await touch(page, '.track'); await photo(page, 'details', 'the details open'); await touch(page, '.track')
                await touch(page, '.opens', 'loop'); await page.keyboard.press('i'); await page.wait_for_timeout(300); await photo(page, 'loop-in', 'Loop in pressed on beat 126, Beat loop open')
                await page.keyboard.press('Space'); await page.wait_for_timeout(300); await page.keyboard.press('Space'); await page.wait_for_timeout(200); await to_beat(page, 128)
                await page.keyboard.press('4'); await page.wait_for_timeout(300); await photo(page, 'loop', 'paused on beat 128, then a loop of 4 beats, Beat loop open')
                print('wave', p, page.errors); await page.close()

            async def lists():
                page = await start(); await to_beat(page, 126); await page.keyboard.press('b'); await photo(page, 'browse', 'song 17 on beat 126, Browse')
                for _ in range(4): await page.keyboard.press('ArrowDown'); await page.wait_for_timeout(300)
                await photo(page, 'browse-moved', '4 steps down')
                await touch(page, '.browser .tools .key', 'Preview'); await photo(page, 'browse-preview', 'Preview on')
                await touch(page, '.browser .tools .key', 'Info'); await photo(page, 'browse-preview-wide', 'Info off')
                await touch(page, '.browser .tools .key', 'Preview'); await photo(page, 'browse-wide', 'Preview off')
                await touch(page, '.browser .tools .key', 'Info')
                for kind in ['Artist', 'BPM', 'Key', 'Playlist', 'Matching', 'History', 'Added']:
                    await touch(page, '.kind', kind); await photo(page, f'list-{kind.lower()}', f'the list {kind}')
                await touch(page, '.kind', 'Playlist'); await page.keyboard.press('ArrowDown'); await page.wait_for_timeout(400); await page.keyboard.press('Enter'); await photo(page, 'list-playlist-open', 'Playlist, one step down, pushed')
                await page.keyboard.press('f'); await photo(page, 'search-empty', 'Search')
                for c in 'late':
                    await page.locator('.type:not(.word)', has_text=c.upper()).first.dispatch_event('pointerdown'); await page.wait_for_timeout(60)
                await photo(page, 'search', 'L, A, T, E')
                await page.keyboard.press('b'); await touch(page, '.kind', 'Track'); await page.keyboard.press('ArrowDown'); await page.keyboard.press('w'); await page.keyboard.press('Space'); await page.keyboard.press('b'); await page.wait_for_timeout(200)
                await page.keyboard.down('Enter'); await page.wait_for_timeout(500); await page.keyboard.up('Enter'); await photo(page, 'question', 'Track, one more step down, playing, the knob held (the time runs)')
                print('lists', page.errors); await page.close()

            async def two():
                page = await start(two=True); await to_beat(page, 126, 0); await to_beat(page, 30, 1); await page.evaluate('deck.players[0].press("play")'); await page.wait_for_timeout(1500); await page.evaluate('deck.players[0].press("play")'); await page.wait_for_timeout(300)
                await photo(page, 'two-master', 'two players: 17 played and is the master', 0); await photo(page, 'two-other', 'the other player: song 42, paused on beat 30', 1); print('two', page.errors); await page.close()

            await asyncio.gather(wave(), lists(), two())
    (out / 'states.txt').write_text('\n'.join(sorted(said)) + '\n')

asyncio.run(main(Path(sys.argv[1])))
