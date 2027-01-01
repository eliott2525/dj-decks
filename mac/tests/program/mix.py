"""The new window plays two songs through the real program, and what comes out is measured."""
import sys

from session import MAC, expect, near, run

sys.path.append(str(MAC / 'tests'))
from gaps import page


async def test_transition(s):
    await s.load(0, 'Alpha')
    near(await s.heard(), 0, 0, 0, 0)
    await s.page.get_by_role('button', name='Play, deck A').click()
    await s.until('app.moving(0)')
    room = await s.heard()
    near(room, .39, .39, 0, 0)
    # Deck B waits behind its closed volume.
    await s.load(1, 'Beta')
    await s.page.get_by_role('button', name='Play, deck B').click()
    await s.until('app.moving(1)')
    assert max(abs(a - b) for a, b in zip(room, await s.heard())) < 1e-4
    await s.picture('both')
    for deck, level in [(1, 1), (0, 0)]:
        await s.page.evaluate('([deck, level]) => app.turn("fader", deck, level)', [deck, level])
    near(await s.heard(), .2, .2, 0, 0)
    print('        Deck A alone, then deck B alone in the room')
    # A deck that plays takes no other song, and says so.
    await s.page.evaluate('app.load(1, [...app.songs.keys()][0])')
    await expect(s.page.locator('#decks .name.b')).to_contain_text('Deck B is playing')
    assert await s.page.evaluate('app.decks[1].title') == 'Beta'
    await s.quit()


async def test_the_hands_and_words_of_the_mac(s):
    """A Mac can't run Playwright, so mix_on_a_mac.sh asks this page where its controls are, and pulls at them."""
    await s.page.evaluate('() => { window.reportEvery = 250; ' + (MAC / 'tests/mix_on_a_mac.js').read_text() + ' }')

    async def said(first):
        names = await s.page.evaluate('app.playlists.map(one => one.name)')
        return dict(word.split('=') for word in next(n for n in names if n.startswith(first)).split()[1:] if '=' in word)
    await s.until('app.playlists.some(one => one.name.startsWith("places playA="))')
    places = {name: [int(n) for n in at.split(',')] for name, at in (await said('places')).items()}
    for name in ['playA', 'playB', 'ear']:
        await s.page.mouse.click(*places[name])
    for name, way in [('volume', -50), ('low', 45), ('filter', -45)]:
        x, y = places[name]
        await s.page.mouse.move(x, y)
        await s.page.mouse.down()
        await s.page.mouse.move(x, y + way, steps=8)
        await s.page.mouse.up()
    await s.page.wait_for_timeout(2500)
    told = await said('mix')
    print('       ', told)
    # How many gaps there are says something only on a Mac.
    assert told['playing'] == '2' and told['ear'] == '1' and told['gaps'].isdigit() and int(told['blocks']) > 100
    assert float(told['volume']) > .2 and float(told['low']) < -.3 and float(told['filter']) > .3
    assert float(told['room']) > .05 and float(told['phones']) > .05

    # The lines for gaps.py, after 20 looks and with more gaps than one name can hold. The library refuses a name with more
    # than 200 letters, and then the page would be silent.
    await s.page.evaluate('''() => {
        const real = app.state.times
        for (let n = 1; n <= 30; n++) {
            app.state.times = { ...real, whilePlaying: real.whilePlaying + n * 10, last: { why: 'readyTooLate', ago: n, ms: 12.34 } }
            app.tell('state', 0)
        }
        app.state.times = real
    }''')
    await s.until('app.playlists.some(one => one.name.startsWith("recent now=") && one.name.split(",").length === 20)')
    now = await s.page.evaluate('Date.now() / 1000')
    # A busy machine writes them later. `until` gives up when they have really stopped.
    await s.until(f'''["recent", "lates"].every(line => app.playlists.some(one => one.name.startsWith(line + " ")
        && +one.name.match(/now=([\\d.]+)/)?.[1] >= {now}))''')
    gaps, recent = page(await s.page.evaluate('app.playlists.map(one => one.name)'), since=now)
    print(f'        {len(gaps)} gaps in the lines, and {len(recent)} looks')
    assert len([gap for gap in gaps if gap['ms'] == 12.34]) == 30 and len(recent) == 20
    await s.quit()


async def test_the_place_that_is_shown_is_the_one_that_is_heard(s):
    await s.load(0, 'Alpha')
    await s.page.evaluate('app.press(0, "play")')
    await s.until('app.moving(0)')
    await s.page.wait_for_timeout(500)
    steps = await s.page.evaluate("""() => new Promise(done => {
        const steps = []
        let last = null
        app.on('frame', at => {
            const now = [at, app.place(0)]
            if (last) steps.push([now[0] - last[0], (now[1] - last[1]) * 1000])
            last = now
            if (steps.length === 120) done(steps)
        })
    })""")
    time, way = map(sum, zip(*steps))
    back = max(0, *(-step for _, step in steps))
    print(f'        {way / time:.4f} seconds of music in each second, never more than {back:.2f} ms back')
    assert abs(way / time - 1) < .02 and back < 5
    await s.quit()


async def test_reply_before_the_new_page_installs_its_bridge(s):
    # Hold the page between the section and the script, independent of browser timing.
    await s.page.goto('about:blank')
    await s.page.set_content('<section id="decks"></section>')
    assert await s.page.evaluate('window.decks instanceof HTMLElement')
    await s.receive({'session': 0, 'number': 1})
    await s.load_page()
    await s.quit()


async def test_a_page_that_begins_again_while_a_deck_plays(s):
    await s.load(0, 'Alpha')
    await s.page.evaluate('app.press(0, "play")')
    await s.until('app.moving(0)')
    before = await s.page.evaluate('app.place(0)')
    await s.load_page()
    assert await s.page.evaluate('app.decks[0].title') == 'Alpha'
    assert await s.page.evaluate('app.place(0)') > before
    near(await s.heard(), .39, .39, 0, 0)
    await s.quit()


async def test_an_output_that_is_pulled_out(s):
    await s.load(0, 'Alpha')
    await s.page.evaluate('app.press(0, "play")')
    near(await s.heard(), .39, .39, 0, 0)
    await s.ask('mixTest', device='ears', plugged=False)
    await s.until('!app.state.output && app.state.trouble')
    await expect(s.page.locator('#say')).to_contain_text('Both decks are paused')
    near(await s.heard(1.2), 0, 0, 0, 0)
    assert not await s.page.evaluate('app.moving(0)')
    await s.quit()


if __name__ == '__main__':
    run(globals())
