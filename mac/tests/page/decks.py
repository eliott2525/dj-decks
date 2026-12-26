"""The hands of the decks: Play, Cue, jump, loop, match, tempo, key lock, the repair of the beat lines, the keys, and what
is on each deck."""
from hand import asked, deck, drag, expect, load, opens, picture, run, until

# Songs with beats that are easy to count with. The page reads them with its first list.
SONGS = """pretend => {
  const set = (n, bpm, more) => Object.assign(pretend.tracks[n], { seconds: 300, issues: [], review: null, waiting: null,
    available: true, gridEdited: false, grid: bpm && { first: .5, bpm, bar: true }, ...more })
  set(20, 120); set(21, 125); set(22, 87); set(23, 174); set(24, 90); set(25, null)
  set(26, null, { waiting: 'analysis' }); set(27, 120, { available: false })
}"""
hands = opens(before=SONGS)
# The first is the smallest window that `window.m` allows. A Mac whose whole screen is smaller gets the second.
SMALLEST, SMALL_SCREEN = (1180, 680), (1024, 640)
SIZES = [(1440, 900), (1728, 1080), SMALLEST, SMALL_SCREEN]


def near(a, b, by=1e-6):
    assert abs(a - b) <= by, (a, b)


def on(page, n, what):
    """A button of a deck, by its name in the page."""
    return page.locator(f'.{"ab"[n]} [data-do="{what}"]')


def dim(page, n, what):
    """Presses a button that can do nothing now. It is dim, and it says why."""
    expect(on(page, n, what)).to_have_attribute('aria-disabled', 'true')
    on(page, n, what).click(force=True)


def line(page, n):
    """The line under the title: the artist, or what the deck has to say."""
    return page.locator(f'.name.{"ab"[n]} > span')


def put(page, n, song):
    """A song on a deck, and answers that are newer than every hand."""
    load(page, n, song)
    until(page, f'app.decks[{n}]?.id === "{song}" && !app.loading[{n}]')
    rest(page)


def rest(page, wait=230):
    page.wait_for_timeout(wait)


def go(page, n, seconds):
    page.evaluate('([n, to]) => app.press(n, "seek", to)', [n, seconds])


def presses(page, whole=False):
    """The presses since the last time."""
    found = asked(page, 'mixPress')
    page.evaluate('() => { pretend.asks.length = 0 }')
    return found if whole else [(one['deck'], one['press'], one.get('value')) for one in found]


def middle(place):
    box = place.bounding_box()
    return box['x'] + box['width'] / 2, box['y'] + box['height'] / 2


def finger(page, place):
    """Puts the finger on it, and leaves it there."""
    page.mouse.move(*middle(place))
    page.mouse.down()


@hands
def test_play_acts_when_the_finger_goes_down(page):
    put(page, 0, 20)
    presses(page)
    finger(page, on(page, 0, 'play'))
    assert presses(page) == [(0, 'play', None)]
    page.mouse.up()
    until(page, 'app.moving(0)')
    expect(on(page, 0, 'play')).to_have_attribute('aria-pressed', 'true')
    assert presses(page) == []
    # The finger was faster than the page: the program hears how long ago it was.
    page.evaluate("""() => {
        const button = document.querySelector('.a [data-do=play]'), event = new PointerEvent('pointerdown', { button: 0, bubbles: true })
        const until = performance.now() + 40
        while (performance.now() < until);
        button.dispatchEvent(event)
    }""")
    [press] = presses(page, whole=True)
    assert press['press'] == 'play' and 38 < press['age'] <= 100, press


@hands
def test_cue_ends_in_every_way_in_which_a_finger_can_go(page):
    put(page, 0, 20)
    cue = on(page, 0, 'cue')

    def outside():
        # It goes on while the finger is down, wherever that is.
        page.mouse.move(700, 500, steps=4)
        rest(page, 60)
        assert deck(page, 0)['state'] == 'cueing'
        page.mouse.up()

    for name, end in [('up', page.mouse.up), ('up outside', outside),
                      ('the window loses the focus', lambda: page.evaluate('() => { dispatchEvent(new Event("blur")) }')),
                      ('another screen', lambda: page.evaluate('app.show("music")')),
                      ('the window closes', lambda: page.evaluate('app.tell("closing")'))]:
        presses(page)
        finger(page, cue)
        until(page, 'app.decks[0].state === "cueing"')
        end()
        page.wait_for_timeout(30)
        assert deck(page, 0)['state'] == 'paused', name
        page.mouse.up()
        assert presses(page) == [(0, 'cueDown', None), (0, 'cueUp', None)], name
        page.evaluate('app.show("two")')
    # The right button and Control with a click open menus on a Mac, and the end of such a press never comes.
    cue.click(button='right')
    cue.click(modifiers=['Control'])
    assert presses(page) == []


@hands
def test_letting_go_of_one_deck_leaves_the_keys_on_the_other(page):
    put(page, 0, 20)
    put(page, 1, 21)
    finger(page, on(page, 0, 'cue'))
    page.evaluate('app.press(1, "play")')
    page.mouse.up()
    assert page.evaluate('app.active') == 1 and deck(page, 0)['state'] == 'paused' and deck(page, 1)['state'] == 'playing'


@hands
def test_the_buttons_follow_a_hand_that_is_faster_than_the_answers(page):
    put(page, 0, 20)
    page.evaluate('() => { pretend.slow = 120 }')
    presses(page)
    loop = on(page, 0, 'loop')
    for want in ['true', 'false']:
        loop.click()
        assert loop.get_attribute('aria-pressed') == want
    assert presses(page) == [(0, 'loop', 4), (0, 'loopExit', None)]
    # Half the loop works before anybody has answered that there is a loop.
    loop.click()
    on(page, 0, 'halve').click()
    on(page, 0, 'halve').click()
    assert presses(page) == [(0, 'loop', 4), (0, 'loopHalve', None), (0, 'loopHalve', None)]
    seen = page.evaluate("""async () => {
        const seen = new Set(), button = document.querySelector('.a [data-do=loop]'), until = performance.now() + 700
        while (performance.now() < until) {
            seen.add(button.getAttribute('aria-pressed'))
            await new Promise(requestAnimationFrame)
        }
        return [...seen]
    }""")
    assert seen == ['true'], 'An old answer moved the button back'
    expect(loop).to_have_text('Loop 1')
    key = page.locator('.facts.a .key')
    for want in ['true', 'false']:
        key.click()
        assert key.get_attribute('aria-pressed') == want
    page.evaluate('() => { pretend.slow = 0 }')
    rest(page, 500)
    assert deck(page, 0)['keyLock'] is False and key.get_attribute('aria-pressed') == 'false'


@hands
def test_jump_and_loop(page):
    put(page, 0, 20)
    go(page, 0, 40.5)
    on(page, 0, 'on').click()
    near(deck(page, 0)['position'], 42.5)
    on(page, 0, 'back').click()
    on(page, 0, 'back').click()
    near(deck(page, 0)['position'], 38.5)
    loop = on(page, 0, 'loop')
    loop.click()
    on(page, 0, 'double').click()
    expect(loop).to_have_text('Loop 8')
    for _ in range(5):
        on(page, 0, 'halve').click()
    expect(loop).to_have_text('Loop ¼')
    loop.click()
    rest(page)
    assert deck(page, 0)['loop'] is None
    expect(loop).to_have_text('Loop 4')
    dim(page, 0, 'halve')
    expect(line(page, 0)).to_have_text('Start a loop first.')


@hands
def test_a_little_faster_as_long_as_it_is_held(page):
    # A nudge goes against the other deck, so it needs one.
    put(page, 0, 20)
    expect(on(page, 0, 'faster')).to_be_hidden()
    put(page, 1, 21)
    page.evaluate('() => { app.active = 0 }')
    on(page, 0, 'play').click()
    finger(page, on(page, 0, 'faster'))
    near(deck(page, 0)['speed'], 1.04)
    # With both, the last one counts, and then the one that is still held.
    page.keyboard.down('-')
    near(deck(page, 0)['speed'], .96)
    page.keyboard.up('-')
    near(deck(page, 0)['speed'], 1.04)
    page.mouse.move(600, 600)
    page.mouse.up()
    near(deck(page, 0)['speed'], 1)


@hands
def test_match(page):
    def tempo(n, value):
        page.evaluate('([n, value]) => app.press(n, "tempo", value)', [n, value])
        rest(page, 300)

    def match():
        on(page, 1, 'match').click(force=True)
        rest(page, 60)
        return deck(page, 1)['tempo']

    put(page, 0, 20)
    put(page, 1, 21)
    near(match(), 120 / 125 - 1)
    expect(page.locator('.facts.b .bpm b')).to_have_text('120.0')
    expect(page.locator('.facts.b .bpm small')).to_have_text('−4.00%')
    # The tempo that the other deck has now.
    tempo(0, .05)
    near(match(), 120 * 1.05 / 125 - 1)
    # 87 and 174 BPM fit as they are.
    put(page, 0, 22)
    put(page, 1, 23)
    tempo(0, .02)
    near(match(), .02)
    # Too far apart: it says why, and changes nothing.
    put(page, 0, 20)
    put(page, 1, 24)
    tempo(0, 0)
    tempo(1, 0)
    presses(page)
    near(match(), 0)
    expect(line(page, 1)).to_have_text('90 and 120 BPM are too far apart to match.')
    assert presses(page) == []
    page.evaluate('app.refresh()')
    put(page, 0, 25)
    dim(page, 1, 'match')
    expect(line(page, 1)).to_have_text('The song on deck A has no beats to match.')


@hands
def test_the_tempo_goes_in_exact_steps(page):
    put(page, 0, 20)
    bpm, panel = page.locator('.facts.a .bpm'), page.get_by_role('dialog', name='Tempo of deck A')
    slide = panel.get_by_role('slider')
    bpm.click()
    expect(slide).to_be_focused()
    for key, want in [('ArrowRight', .001), ('ArrowUp', .002), ('Alt+ArrowRight', .0021), ('ArrowRight', .003), ('PageUp', .01),
                      ('ArrowLeft', .009), ('Home', -.1), ('Backspace', 0), ('End', .1)]:
        page.keyboard.press(key)
        rest(page, 60)
        near(deck(page, 0)['tempo'], want)
    expect(bpm.locator('b')).to_have_text('132.0')
    slide.dblclick()
    rest(page, 60)
    near(deck(page, 0)['tempo'], 0)
    # A click moves nothing. A drag goes in steps of 0.1%, with at most one message for each picture.
    x, y = middle(slide)
    presses(page)
    page.mouse.click(x + 60, y)
    rest(page, 60)
    assert presses(page) == []
    page.mouse.move(x, y)
    page.mouse.down()
    page.mouse.move(x + 41, y, steps=30)
    held = slide.get_attribute('aria-valuenow')
    rest(page, 400)
    assert held == slide.get_attribute('aria-valuenow') and float(held) > 1, 'An old answer moved the slider back'
    page.mouse.up()
    sent = [value for _, _, value in presses(page)]
    assert 1 <= len(sent) <= 30 and all(abs(v * 1000 - round(v * 1000)) < 1e-6 for v in sent), sent
    near(deck(page, 0)['tempo'], float(held) / 100)
    # Space plays while the slider has the focus.
    page.keyboard.press(' ')
    assert deck(page, 0)['state'] == 'playing'
    picture(page, 'tempo')
    panel.get_by_role('button', name='Original, 120.0').click()
    panel.get_by_role('button', name='0.1% slower').click()
    panel.get_by_role('switch', name='Quantize').click()
    rest(page)
    near(deck(page, 0)['tempo'], -.001)
    assert deck(page, 0)['quantize'] is False
    page.keyboard.press('Escape')
    expect(panel).to_be_hidden()


@hands
def test_the_tempo_slider_stays_open_while_the_decks_are_used(page):
    put(page, 0, 20)
    put(page, 1, 21)
    for n, name in [(0, 'A'), (1, 'B')]:
        bpm, panel = page.locator(f'.facts.{"ab"[n]} .bpm'), page.get_by_role('dialog', name=f'Tempo of deck {name}')
        bpm.click()
        on(page, n, 'on').click()
        expect(panel).to_be_visible()
        page.locator('#count').click()
        expect(panel).to_be_hidden()
        for size in SIZES:
            page.set_viewport_size({'width': size[0], 'height': size[1]})
            for view in ['one', 'music', 'two']:
                page.evaluate('view => app.show(view)', view)
                if view == 'one' and n:
                    continue
                bpm.click()
                box = panel.bounding_box()
                assert box['x'] >= 0 and box['y'] >= 0 and box['x'] + box['width'] <= size[0] and box['y'] + box['height'] <= size[1], (size, view, box)
                bpm.click()
                expect(panel).to_be_hidden()
        page.set_viewport_size({'width': 1440, 'height': 900})
    # Never two of them at once.
    page.locator('.facts.a .bpm').click()
    page.locator('.facts.b .bpm').click()
    expect(page.get_by_role('dialog', name='Tempo of deck A')).to_be_hidden()
    expect(page.get_by_role('dialog', name='Tempo of deck B')).to_be_visible()


SLOW = """() => {
    const real = pretend.answers.mixLoad
    pretend.answers.mixLoad = async args => { await new Promise(done => setTimeout(done, 400)); return real(args) }
}"""


@hands
def test_a_deck_says_at_once_that_a_song_comes(page):
    put(page, 0, 20)
    page.evaluate(SLOW)
    presses(page)
    page.evaluate('() => { app.load(0, "21") }')
    expect(line(page, 0)).to_have_text('Loading…', timeout=100)
    assert page.locator('.name.a b').text_content() == page.evaluate('pretend.tracks[21].title')
    # Play would start the old song now.
    dim(page, 0, 'play')
    page.keyboard.press(' ')
    assert presses(page) == []
    until(page, '!app.loading[0]')
    assert deck(page, 0)['id'] == '21'
    expect(line(page, 0)).to_have_text(deck(page, 0)['artist'])
    # The second wish wins, and the first one says nothing any more.
    page.evaluate('() => { app.load(0, "27"); app.load(0, "20") }')
    until(page, 'app.decks[0].id === "20" && !app.loading[0]')
    rest(page, 500)
    assert page.locator('.name.a b').text_content() == deck(page, 0)['title']
    expect(line(page, 0)).to_have_text(deck(page, 0)['artist'])


@hands
def test_a_song_that_does_not_come(page):
    # First on an empty deck.
    expect(line(page, 0)).to_have_text('or press A next to a song')
    expect(page.locator('.tools.a')).to_be_hidden()
    expect(page.locator('.facts.a')).to_be_hidden()
    # A key that was pressed too early is no mistake.
    page.keyboard.press(' ')
    page.keyboard.press('c')
    rest(page, 60)
    expect(line(page, 0)).to_have_text('or press A next to a song')
    assert presses(page) == []
    small = page.locator('#decks').bounding_box()
    load(page, 0, 27)
    expect(line(page, 0)).to_contain_text('The file of this track is missing.')
    expect(page.locator('.name.a b')).to_have_text('Drop a song here')
    assert page.locator('#decks').bounding_box() == small
    put(page, 0, 20)
    load(page, 0, 27)
    expect(line(page, 0)).to_contain_text('The file of this track is missing.')
    assert deck(page, 0)['id'] == '20' and page.locator('.name.a b').text_content() == deck(page, 0)['title']
    # A playing deck refuses, and its song goes on.
    on(page, 0, 'play').click()
    load(page, 0, 21)
    expect(line(page, 0)).to_contain_text('Pause it')
    assert deck(page, 0)['id'] == '20' and deck(page, 0)['state'] == 'playing'


@hands
def test_songs_are_dropped_on_decks(page):
    put(page, 0, 20)
    on(page, 0, 'play').click()
    until(page, 'app.moving(0)')
    row = page.locator('.row').nth(2)
    drag(page, row, page.locator('.back.a'))
    expect(line(page, 0)).to_have_text('Deck A is playing. Pause it to load a song.')
    assert deck(page, 0)['id'] == '20' and asked(page, 'mixLoad')[1:] == []
    on(page, 0, 'play').click()
    until(page, '!app.decks[0].busy')
    # Onto the deck, onto an empty one, and onto the big waveform.
    for n, place in [(0, '.back.a'), (1, '.back.b'), (1, '.big.b')]:
        if place == '.big.b':
            put(page, 1, 21)
        page.mouse.move(*middle(row))
        page.mouse.down()
        page.mouse.move(*middle(page.locator(place)), steps=5)
        # The whole deck, or only its waveform when that part takes songs by itself.
        expect(page.locator('#decks .over')).to_have_count(1)
        picture(page, 'drop' + place)
        page.mouse.up()
        until(page, f'app.decks[{n}]?.id === "2"')
        expect(page.locator('#decks .over')).to_have_count(0)
    # The cover of the song, and a plain place for one without a cover.
    until(page, '!!document.querySelector(".art.a img").src')
    expect(page.locator('.art.a img')).to_be_visible()
    put(page, 0, 29)
    rest(page)
    expect(page.locator('.art.a img')).to_be_hidden()


@hands
def test_a_song_without_beats_says_why(page):
    put(page, 0, 25)
    put(page, 1, 21)
    # Only a hand that wants something hears about it.
    expect(line(page, 0)).to_have_text(deck(page, 0)['artist'])
    presses(page)
    for what in ['back', 'on', 'loop', 'match']:
        dim(page, 0, what)
        expect(line(page, 0)).to_have_text('This song has no beats. Set them with Grid.')
    page.evaluate('() => { app.active = 0 }')
    page.keyboard.press('l')
    assert presses(page) == []
    on(page, 0, 'play').click()
    assert deck(page, 0)['state'] == 'playing'


@hands
def test_beats_that_come_later_move_nothing(page):
    put(page, 0, 26)
    expect(line(page, 0)).to_have_text(deck(page, 0)['artist'])
    dim(page, 0, 'loop')
    expect(line(page, 0)).to_have_text('Its beats are on the way.')
    on(page, 0, 'play').click()
    until(page, 'app.moving(0)')
    rest(page)
    jump = page.evaluate("""async () => {
        const song = pretend.tracks[26], from = app.place(0), at = performance.now()
        Object.assign(song, { grid: { first: 1, bpm: 120, bar: true }, waiting: null })
        pretend.desk.decks[0].grid = song.grid
        pretend.tell({ song: structuredClone(song) })
        await new Promise(done => setTimeout(done, 200))
        const now = performance.now()
        return app.place(0, now) - from - (now - at) / 1000
    }""")
    assert abs(jump) < .03, jump
    expect(on(page, 0, 'loop')).to_have_attribute('aria-disabled', 'false')
    expect(page.locator('.facts.a .bpm b')).to_have_text('120.0')


def grid(page, n=20):
    return page.evaluate('n => pretend.tracks[n].grid', n)


@hands
def test_the_beat_lines_move_to_the_hand(page):
    put(page, 0, 20)
    on(page, 0, 'grid').click()
    expect(on(page, 0, 'loop')).to_be_hidden()
    picture(page, 'grid')
    # Far in the song: the lines go there, and the song still begins where it did.
    go(page, 0, 101.3)
    until(page, 'app.decks[0].position > 100')
    until(page, 'app.place(0) === 101.3')
    on(page, 0, 'here').click()
    rest(page)
    near(grid(page)['first'], 1.3)
    # By beats, and four of them change nothing.
    for want in [1.8, .3, .8, 1.3]:
        on(page, 0, 'beatOn').click()
        rest(page, 60)
        near(grid(page)['first'], want)
    on(page, 0, 'beatBack').click()
    rest(page, 60)
    near(grid(page)['first'], .8)
    # Quick presses all count.
    page.evaluate('() => { pretend.slow = 40 }')
    for what, times in [('ms1', 5), ('ms10', 2), ('ms-1', 3), ('ms-10', 1)]:
        for _ in range(times):
            on(page, 0, what).click()
    page.evaluate('() => { pretend.slow = 0 }')
    rest(page, 900)
    near(grid(page)['first'], .812)
    expect(line(page, 0)).to_have_text('All lines are 10 ms earlier.')
    # Never before the song: the same lines, a bar later.
    page.evaluate('app.change("edit", { id: "20", field: "grid", value: { first: .004, bpm: 120, bar: true } })')
    on(page, 0, 'ms-10').click()
    rest(page, 60)
    near(grid(page)['first'], 1.994)


@hands
def test_the_bpm_is_typed_halved_and_doubled(page):
    put(page, 0, 20)
    on(page, 0, 'grid').click()
    typed = page.locator('.tools.a input')
    on(page, 0, 'bpmTwice').click()
    rest(page, 60)
    assert grid(page)['bpm'] == 240
    on(page, 0, 'bpmHalf').click()
    rest(page, 60)
    typed.fill('128')
    expect(line(page, 0)).to_have_text('Enter saves it. Escape leaves it as it was.')
    # Space and the letters belong to the text while somebody types.
    presses(page)
    for key in ['c', ' ', 'l']:
        page.keyboard.press(key)
    assert presses(page) == []
    typed.fill('127,98')
    page.keyboard.press('Enter')
    rest(page, 60)
    assert grid(page) == {'first': .5, 'bpm': 127.98, 'bar': True}
    expect(typed).to_have_value('127.98')
    for words in ['0', 'x', '1001']:
        typed.fill(words)
        page.keyboard.press('Enter')
        expect(line(page, 0)).to_have_text('Type a tempo from 1 to 1000 BPM.')
        assert grid(page)['bpm'] == 127.98
    page.keyboard.press('Escape')
    expect(typed).to_have_value('127.98')


@hands
def test_beats_are_undone_and_found_again(page):
    put(page, 0, 20)
    page.evaluate("""() => {
        Object.assign(pretend.tracks[20], { grid: { first: .5, bpm: 120, bar: false }, issues: ['The first beat of the bar is unknown.'] })
        return app.refresh()
    }""")
    on(page, 0, 'grid').click()
    # No doubt of the program becomes a task.
    expect(line(page, 0)).to_have_text(deck(page, 0)['artist'])
    on(page, 0, 'ms10').click()
    on(page, 0, 'bpmTwice').click()
    rest(page, 60)
    on(page, 0, 'undo').click()
    rest(page, 60)
    near(grid(page)['first'], .51)
    assert grid(page)['bpm'] == 120
    on(page, 0, 'reset').click()
    rest(page, 60)
    assert grid(page) == {'first': .5, 'bpm': 120, 'bar': False}, grid(page)
    # Undo takes back the last change of all. Here it must never be one of a playlist.
    page.evaluate('app.change("playlistMake", { name: "Other" })')
    dim(page, 0, 'undo')
    expect(line(page, 0)).to_have_text('There is nothing to undo.')
    assert len(asked(page, 'undo')) == 1


@hands
def test_beats_are_repaired_while_the_song_plays(page):
    put(page, 0, 20)
    on(page, 0, 'grid').click()
    on(page, 0, 'play').click()
    until(page, 'app.moving(0)')
    rest(page, 300)
    # The place that was heard when the finger went down.
    place = page.evaluate("""() => {
        const event = new PointerEvent('pointerdown', { button: 0, bubbles: true }), place = app.place(0, event.timeStamp)
        document.querySelector('.a [data-do=here]').dispatchEvent(event)
        return place
    }""")
    rest(page, 80)
    bars = (place - grid(page)['first']) / 2
    near(bars, round(bars), 1e-4)
    assert deck(page, 0)['state'] == 'playing'


@hands
def test_a_song_without_beats_gets_them_by_hand(page):
    put(page, 0, 25)
    on(page, 0, 'grid').click()
    go(page, 0, 12.25)
    until(page, 'app.place(0) === 12.25')
    on(page, 0, 'here').click()
    typed = page.locator('.tools.a input')
    expect(typed).to_be_focused()
    # The first beat stays where the finger was.
    go(page, 0, 30)
    typed.fill('100')
    page.keyboard.press('Enter')
    rest(page)
    assert grid(page, 25) == {'first': 12.25, 'bpm': 100, 'bar': True}
    expect(page.locator('.facts.a .bpm b')).to_have_text('100.0')
    page.keyboard.press('Escape')
    expect(on(page, 0, 'loop')).to_have_attribute('aria-disabled', 'false')


@hands
def test_the_keys_work_on_the_active_deck(page):
    put(page, 1, 21)
    put(page, 0, 20)
    page.locator('#list').focus()
    go(page, 0, 40.5)
    presses(page)
    for key in [' ', ' ', 'b', 'n', 'l', 'h', 'd', 'l', 'm', 'k', 'q', 'k', 'q', 'x', ' ', ' ', 'x']:
        page.keyboard.press(key)
    rest(page, 60)
    got = presses(page)
    [tempo] = [one for one in got if one[1] == 'tempo']
    assert tempo[0] == 0
    near(tempo[2], 125 / 120 - 1)
    assert [one for one in got if one[1] != 'tempo'] == [
        (0, 'play', None), (0, 'play', None), (0, 'jump', -4), (0, 'jump', 4), (0, 'loop', 4), (0, 'loopHalve', None),
        (0, 'loopDouble', None), (0, 'loopExit', None), (0, 'keyLock', True), (0, 'quantize', False), (0, 'keyLock', False),
        (0, 'quantize', True), (1, 'play', None), (1, 'play', None)], got
    # With one deck on the screen, never on the other one.
    page.evaluate("() => addEventListener('keydown', event => { window.mine = event.defaultPrevented })")
    page.evaluate('() => { app.active = 1; app.show("one") }')
    for key in ['x', 'm', ' ', ' ']:
        page.keyboard.press(key)
    assert presses(page) == [(0, 'play', None), (0, 'play', None)]
    # A key without a button on this screen does nothing, and the songs don't take it as a letter to search for.
    page.keyboard.press('m')
    assert presses(page) == [] and page.evaluate('() => mine')


@hands
def test_a_held_key_always_ends(page):
    put(page, 0, 20)
    presses(page)
    # The computer repeats a key that is held.
    page.keyboard.down('c')
    page.keyboard.down('c')
    assert deck(page, 0)['state'] == 'cueing'
    page.keyboard.up('c')
    assert presses(page) == [(0, 'cueDown', None), (0, 'cueUp', None)]
    # A Mac doesn't tell that a key goes up while ⌘ is down.
    page.keyboard.down('c')
    page.keyboard.down('Meta')
    assert deck(page, 0)['state'] == 'paused'
    page.keyboard.up('Meta')
    page.keyboard.up('c')
    # The search takes the focus while the key is down.
    page.keyboard.down('c')
    page.locator('#search').focus()
    page.keyboard.up('c')
    assert deck(page, 0)['state'] == 'paused'


@hands
def test_the_keys_never_act_while_somebody_types(page):
    put(page, 0, 20)
    presses(page)
    search = page.locator('#search')
    search.focus()
    for key in [' ', 'c', 'l', 'm', 'g']:
        page.keyboard.press(key)
    search.fill('')
    page.locator('#list').focus()
    for key in ['Meta+l', 'Control+b', 'Alt+n', 'Shift+L']:
        page.keyboard.press(key)
    assert presses(page) == []
    # Whoever takes a deck has finished typing.
    search.focus()
    on(page, 0, 'on').click()
    page.keyboard.press(' ')
    assert presses(page) == [(0, 'jump', 4), (0, 'play', None)]
    page.keyboard.press(' ')
    # The list keeps the focus, so its arrow keys go on working.
    page.locator('#list').focus()
    on(page, 0, 'on').click()
    assert page.evaluate('document.activeElement.id') == 'list'


@hands
def test_a_button_with_the_focus_takes_the_space_bar_itself(page):
    put(page, 0, 20)
    presses(page)
    on(page, 0, 'on').focus()
    page.keyboard.press(' ')
    page.keyboard.press('Enter')
    assert presses(page) == [(0, 'jump', 4), (0, 'jump', 4)]
    # Off the cue point, this only sets it.
    on(page, 0, 'cue').focus()
    page.keyboard.press(' ')
    page.keyboard.down(' ')
    assert deck(page, 0)['state'] == 'cueing'
    page.keyboard.up(' ')
    assert [one[1] for one in presses(page)] == ['cueDown', 'cueUp'] * 2
    # VoiceOver clicks without a finger.
    page.evaluate('() => { document.querySelector(".a [data-do=back]").click() }')
    assert presses(page) == [(0, 'jump', -4)]


@hands
def test_grid_in_a_narrow_window_and_in_the_library(page):
    put(page, 0, 20)
    put(page, 1, 21)
    # The buttons of the other deck stay under the hand.
    for width in [1024, 1100, 1180, 1260, 1290, 1440]:
        page.set_viewport_size({'width': width, 'height': 700})
        places = []
        for n in [0, 1]:
            rest(page, 80)
            places.append(on(page, 1, 'loop').bounding_box()['x'])
            on(page, 0, 'done' if n else 'grid').click()
        assert abs(places[0] - places[1]) < 1, (width, places)
    page.evaluate('() => { app.active = 0 }')
    page.set_viewport_size({'width': 1180, 'height': 680})
    page.keyboard.press('g')
    expect(on(page, 0, 'here')).to_be_visible()
    # The facts are away, and the tempo still opens next to the deck.
    expect(page.locator('.facts.a')).to_be_hidden()
    page.keyboard.press('t')
    panel = page.get_by_role('dialog', name='Tempo of deck A')
    box = panel.bounding_box()
    assert box['x'] > 500 and box['y'] < 200, box
    page.keyboard.press('Escape')
    expect(panel).to_be_hidden()
    expect(on(page, 0, 'here')).to_be_visible()
    # The Library has no place for it, so it closes and G does nothing.
    page.evaluate('() => app.show("music")')
    page.keyboard.press('g')
    page.evaluate('() => app.show("two")')
    expect(on(page, 0, 'here')).to_be_hidden()
    expect(page.locator('.facts.a')).to_be_visible()


@hands
def test_the_decks_cost_little_for_each_picture(page):
    for n, song in [(0, 20), (1, 21)]:
        put(page, n, song)
        on(page, n, 'play').click()
    on(page, 0, 'grid').click()
    page.locator('.facts.b .bpm').click()
    # All parts that show an answer of the program, 30 times a second.
    count, middle_, most = page.evaluate("""async () => {
        const times = [], tell = app.tell
        app.tell = (what, detail) => {
            const from = performance.now()
            tell(what, detail)
            if (what === 'state') times.push(performance.now() - from)
        }
        await new Promise(done => setTimeout(done, 2000))
        app.tell = tell
        times.sort((a, b) => a - b)
        return [times.length, times[times.length >> 1], times.at(-1)]
    }""")
    print(f'        {count} answers, each shown in {middle_:.2f} ms, at most {most:.2f} ms')
    assert count > 15 and middle_ < 3


@hands
def test_an_empty_deck_is_one_line_and_the_second_song_moves_nothing(page):
    box = lambda what: page.locator(what).bounding_box()
    for size in SIZES:
        page.set_viewport_size({'width': size[0], 'height': size[1]})
        for view in ['one', 'two', 'music']:
            page.evaluate('view => app.show(view)', view)
            assert box('#decks')['height'] < 80, (size, view)
            expect(page.locator('#decks :is(button, [role=slider]):visible')).to_have_count(0)
    page.evaluate('() => app.show("two")')
    for first, size in [(0, SIZES[0]), (1, SIZES[0]), (0, SMALLEST), (1, SMALLEST)]:
        page.set_viewport_size({'width': size[0], 'height': size[1]})
        if first or size == SMALLEST:
            page.reload()
            until(page, 'app.ready && app.state')
        name, places = 'ab'[first], []
        parts = [f'.{part}.{name}' for part in ['hands', 'art', 'name', 'whole']] + ['#music']
        for n in [first, 1 - first]:
            put(page, n, 20 + n)
            expect(page.locator('.chan:visible')).to_have_count(len(places) + 1)
            places.append([(box(part)['x'], box(part)['y']) for part in parts])
        # Heights are rounded to a 64th of a pixel.
        assert all(abs(p - q) < .1 for one, two in zip(*places) for p, q in zip(one, two)), (first, size, places)


@hands
def test_the_first_song_moves_the_list_only_at_the_press(page):
    """Not at the answer: a fast hand is on the next song by then. And the chosen song stays under the hand."""
    top = lambda n: page.evaluate('n => document.getElementById("song-" + n).getBoundingClientRect().top', n)
    page.locator('#list').focus()
    for n in range(10):
        page.keyboard.press('ArrowDown')
    lead = page.locator('#list').get_attribute('aria-activedescendant').removeprefix('song-')
    before = top(lead)
    rest(page, 200)
    page.evaluate('() => { pretend.slow = 1200 }')
    page.keyboard.press('Enter')
    # The list answers what was asked before.
    until(page, 'app.loading[0]')
    now = page.evaluate('() => [document.getElementById("decks").offsetHeight > 200, !!app.loading[0], !app.decks[0]]')
    assert now == [True, True, True], now
    assert abs(top(lead) - before) < 1, (top(lead), before)
    after = page.locator('#music').bounding_box()
    until(page, 'app.decks[0] && !app.loading[0]', 10)
    rest(page, 100)
    assert page.locator('#music').bounding_box() == after and abs(top(lead) - before) < 1


@hands
def test_a_deck_that_nobody_hears_says_so(page):
    """The volume of deck B is down at the start, as on a mixer."""
    put(page, 1, 21)
    on(page, 1, 'play').click()
    expect(line(page, 1)).to_have_text('The volume of deck B is down.')
    page.evaluate('() => app.turn("fader", 1, .5)')
    expect(line(page, 1)).to_have_text(deck(page, 1)['artist'])
    # Before a mix, the next song is meant to be silent in the room.
    page.evaluate('() => app.turn("fader", 1, 0)')
    put(page, 0, 20)
    on(page, 0, 'play').click()
    expect(line(page, 1)).to_have_text(deck(page, 1)['artist'])


@hands
def test_pictures_of_all_states(page):
    names = ['one', 'two', 'music', 'one grid', 'music', 'two grid', 'music']
    page.evaluate('() => { pretend.tracks[21].title = "A song with a very long title that never ends".repeat(4) }')
    all_states(page, ['one', 'two', 'music'], 'empty')
    put(page, 1, 25)
    all_states(page, ['one', 'two', 'music'], 'b')
    put(page, 0, 20)
    all_states(page, names, 'both')


def all_states(page, names, songs):
    for size in SIZES:
        page.set_viewport_size({'width': size[0], 'height': size[1]})
        for view in names:
            page.evaluate("view => app.show(view.split(' ')[0])", view)
            if view.endswith('grid'):
                on(page, 0, 'grid').click()
            rest(page, 80)
            picture(page, f'{songs}-{view}-{size[0]}')
            # Nothing of a deck lies on something else of it, or outside of the window.
            wrong = page.evaluate("""() => {
                const boxes = [...document.querySelectorAll('.name, .kit, .facts, .hands, .art, .whole, .big')].filter(one => one.offsetWidth)
                    .map(one => [one.className, one.getBoundingClientRect(), one])
                const wrong = []
                for (const [name, box, element] of boxes) {
                    if (box.right > innerWidth + 1 || box.bottom > innerHeight + 1) wrong.push(name + ' is outside')
                    if (name.startsWith('name') && box.width < 90) wrong.push(name + ' has only ' + box.width)
                    if (!name.startsWith('big') && element.scrollWidth > element.clientWidth + 13) wrong.push(name + ' is too wide by ' + (element.scrollWidth - element.clientWidth))
                    for (const [other, it] of boxes) {
                        if (name < other && box.left < it.right - 13 && it.left < box.right - 13 && box.top < it.bottom - 1 && it.top < box.bottom - 1) wrong.push(name + ' on ' + other)
                    }
                }
                return wrong
            }""")
            assert not wrong, (songs, size, view, wrong)


if __name__ == '__main__':
    run(globals())
