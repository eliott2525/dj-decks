"""The strip of each deck, the effects, the volumes, the headphones and the outputs. What each output channel really gets
is measured in tests/outputs.py, with the real program."""
from hand import asked, drag, expect, load, opens, picture, run, until, work

BOTH = """pretend => {
  const { desk, tracks } = pretend, song = n => ({ ...tracks[n], state: 'playing', busy: true, position: 40, cue: 0, speed: 1,
    tempo: 0, keyLock: false, quantize: true, loop: null, decoded: tracks[n].seconds, missing: 0, damaged: false, at: performance.now() })
  desk.open = true
  desk.decks = [song(11), song(22)]
}"""
SHOWN = 'app.ready && app.state?.output'


def named(page, label):
    return page.locator(f'[aria-label="{label}"]:visible')


def value(page, label):
    return float(named(page, label).get_attribute('aria-valuenow'))


def middle(place):
    box = place.bounding_box()
    return box['x'] + box['width'] / 2, box['y'] + box['height'] / 2


def turn(page, label, right, up, steps=8):
    x, y = middle(named(page, label))
    drag(page, (x, y), (x + right, y - up), steps)


def sent(page, op='mixTurn'):
    """What went to the program since the last look."""
    page.wait_for_timeout(60)
    all = asked(page, op)
    page.evaluate('() => { pretend.asks.length = 0 }')
    return all


def desk(page, name):
    return page.evaluate('name => pretend.desk.controls[name]', name)


@opens(begins=SHOWN)
def test_each_knob_turns_its_own_deck(page):
    sent(page)
    for label, control in [('Gain', 'gain'), ('High', 'high'), ('Mid', 'mid'), ('Low', 'low'), ('Filter', 'filter')]:
        for deck in [0, 1]:
            name = f'{label}, deck {"AB"[deck]}'
            turn(page, name, 0, -30)
            turns = sent(page)
            assert turns and {(one['control'], one['deck']) for one in turns} == {(control, deck)}, turns
            values = [one['value'] for one in turns]
            assert abs(values[-1] + 60 / 130) < 1e-6 and values == sorted(values, reverse=True), values
            assert abs(desk(page, control)[deck] - value(page, name)) < 1e-3
            named(page, name).dblclick()
            assert value(page, name) == 0
            assert sent(page)[-1]['value'] == 0


@opens(begins=SHOWN)
def test_a_click_moves_no_volume(page):
    sent(page)
    for label in ['Volume, deck A', 'Volume, deck B', 'Main volume', 'Headphones volume']:
        box = named(page, label).bounding_box()
        for part in [.1, .5, .95]:
            page.mouse.click(box['x'] + box['width'] / 2, box['y'] + box['height'] * part)
        named(page, label).dblclick()
    assert not sent(page)


@opens(begins=SHOWN)
def test_the_volume_follows_the_hand(page):
    name = 'Volume, deck A'
    turn(page, name, 0, -(named(page, name).bounding_box()['height'] - 16) / 2)
    assert abs(value(page, name) - .5) < .02
    until(page, 'Math.abs(pretend.desk.controls.fader[0] - .5) < .02')
    # It stops at both ends.
    turn(page, name, 0, -900)
    assert value(page, name) == 0
    turn(page, name, 0, 900)
    assert value(page, name) == 1
    until(page, 'pretend.desk.controls.fader[0] === 1')


@opens(begins=SHOWN)
def test_the_wheel(page):
    low = named(page, 'Low, deck A')
    page.mouse.move(*middle(low))
    for _ in range(6):
        page.mouse.wheel(0, 20)
    until(page, 'pretend.desk.controls.low[0] < -.2')
    low.dblclick()
    # A slow finger gets out of the middle too.
    for _ in range(12):
        page.mouse.wheel(0, -3)
    until(page, 'pretend.desk.controls.low[0] > .04')


@opens(begins=SHOWN)
def test_a_list_that_rolls_on_turns_nothing(page):
    """No trackpad here: the page makes the events of one stroke, which gets slower after the fingers have left."""
    page.evaluate("""() => {
        window.roll = async (elements, first, count = 60) => {
            for (let n = 0; n < count; n++) {
                const on = elements[Math.min(n, elements.length - 1)]
                on.dispatchEvent(new WheelEvent('wheel', { deltaY: first * .93 ** n, bubbles: true, cancelable: true }))
                await new Promise(done => setTimeout(done, 8))
            }
            await new Promise(done => setTimeout(done, 200))
        }
        window.fader = document.querySelector('.chan.a .fader')
    }""")
    page.evaluate("roll([document.querySelector('.row'), fader], 40)")
    assert value(page, 'Volume, deck A') == 1, 'The list rolled on and closed the volume'
    page.evaluate('roll([fader], 40)')
    assert .6 < value(page, 'Volume, deck A') < .85
    # The same way again, by a hand that stays: each step counts.
    page.evaluate('(async () => { for (let n = 0; n < 40; n++) { fader.dispatchEvent(new WheelEvent("wheel", { deltaY: 20, bubbles: true, cancelable: true })); await new Promise(done => setTimeout(done, 8)) } })()')
    assert value(page, 'Volume, deck A') == 0


@opens(begins=SHOWN)
def test_the_keys_and_small_steps(page):
    name = 'Low, deck A'
    low = named(page, name)
    low.focus()
    for key, there in [('ArrowUp', .04), ('Shift+ArrowUp', .044), ('ArrowDown', .004), ('ArrowDown', 0), ('ArrowDown', -.04),
                       ('End', 1), ('Home', -1), ('Enter', 0)]:
        page.keyboard.press(key)
        assert abs(value(page, name) - there) < 1e-9, (key, value(page, name))
        if key == 'Home':
            expect(low).to_have_attribute('aria-valuetext', 'Off')
    # Shift makes a drag ten times finer.
    page.keyboard.down('Shift')
    turn(page, name, 0, -65)
    page.keyboard.up('Shift')
    assert abs(value(page, name) + .1) < 1e-3


@opens(begins=SHOWN)
def test_a_late_answer_moves_nothing(page):
    sent(page)
    page.evaluate("""() => {
        pretend.slow = 400
        window.seen = []
        const fader = document.querySelector('.chan.b .fader')
        const look = () => { seen.push(+fader.getAttribute('aria-valuenow')); window.looking = requestAnimationFrame(look) }
        document.querySelector('.chan.b .fader').addEventListener('pointerdown', () => { seen.length = 0; look() }, { once: true })
    }""")
    named(page, 'Volume, deck B').press('Home')
    x, y = middle(named(page, 'Volume, deck B'))
    page.mouse.move(x, y)
    page.mouse.down()
    for n in range(60):
        page.mouse.move(x, y - n * 1.2)
    page.mouse.up()
    page.wait_for_timeout(1300)
    seen = page.evaluate('() => { cancelAnimationFrame(looking); pretend.slow = 0; return seen }')
    # It never went back, and at most one message left for each picture.
    assert seen == sorted(seen) and seen[-1] > .2, seen
    turns = sent(page)
    assert len(turns) <= len(seen) + 1 and abs(turns[-1]['value'] - value(page, 'Volume, deck B')) < 1e-3, (len(turns), len(seen))


@opens(begins=SHOWN)
def test_the_headphones_button(page):
    sent(page)
    page.evaluate('() => { app.active = 0 }')
    hear, sheet = named(page, 'Headphones, deck B'), page.locator('.sheet.out')
    hear.click()
    expect(hear).to_have_attribute('aria-pressed', 'true')
    assert sent(page) == [{'control': 'cue', 'deck': 1, 'value': 1}]
    # The output plays only the room. The window says so once.
    expect(sheet).to_be_visible()
    expect(page.locator('.rule[role=status]')).to_have_text('Deck B is on for the headphones, but this output plays only the room.')
    page.keyboard.press('Escape')
    expect(sheet).to_be_hidden()
    hear.click()
    hear.click()
    expect(hear).to_have_attribute('aria-pressed', 'true')
    expect(sheet).to_be_hidden()


@opens(begins=SHOWN)
def test_whom_space_belongs_to(page):
    load(page, 0, 11)
    sent(page)
    hear = named(page, 'Headphones, deck B')
    # A click leaves the keys with the deck.
    hear.click()
    page.keyboard.press('Escape')
    page.keyboard.press('Space')
    assert [one['press'] for one in sent(page, 'mixPress')] == ['play']
    hear.focus()
    page.keyboard.press('Space')
    expect(hear).to_have_attribute('aria-pressed', 'false')
    assert not sent(page, 'mixPress')


@opens(begins=SHOWN)
def test_effects(page):
    sent(page)
    # The first press is heard. A hand that turned the amount down is left alone.
    named(page, 'Echo, deck A').click()
    assert sent(page) == [{'control': 'echo', 'deck': 0, 'value': 1}, {'control': 'echoAmount', 'value': .5}]
    named(page, 'Echo amount').press('Home')
    named(page, 'Echo, deck A').click()
    named(page, 'Echo, deck A').click()
    sent(page)
    assert desk(page, 'echoAmount') == 0
    # At the upper edge of the screen there is no room to go up, so the way to the right counts too.
    turn(page, 'Echo amount', 40, 25)
    assert .45 < value(page, 'Echo amount') < .55
    opener = page.locator('.effects .time').first
    opener.click()
    named(page, 'An echo each 3/4 beat').click()
    turn(page, 'Length of the reverb', 60, 0)
    until(page, 'pretend.desk.controls.echoBeats === .75 && pretend.desk.controls.reverbLength > .6')
    assert desk(page, 'reverb') == [0, 0]
    picture(page, 'effects')
    opener.click()
    expect(page.locator('.sheet.times')).to_be_hidden()


@opens(begins=SHOWN)
def test_the_question_before_the_headphones_mix(page):
    sent(page)
    goes, sure = page.locator('.goes'), page.locator('.sure')
    phones = page.locator('.plays [data-to=phones]')
    goes.click()
    # A double-click asks the question and doesn't answer it. Neither does Enter, twice.
    phones.dblclick()
    expect(sure).to_contain_text('Do only your headphones play')
    picture(page, 'question')
    sure.get_by_text('No, keep the room').click()
    expect(sure).to_be_hidden()
    phones.focus()
    page.keyboard.press('Enter')
    expect(sure).to_be_visible()
    page.keyboard.press('Enter')
    expect(sure).to_be_hidden()
    assert not sent(page, 'mixListen') and page.evaluate('pretend.desk.listen') == 'room'
    phones.click()
    opened = page.evaluate('pretend.desk.output.opened')
    sure.get_by_text('Yes, only my headphones').click()
    expect(goes).to_contain_text('Phones, silent')
    assert sent(page, 'mixListen') == [{'to': 'phones', 'alone': opened}]
    picture(page, 'headphones')
    # It is asked once for each output.
    page.locator('.plays [data-to=split]').click()
    expect(sure).to_be_hidden()
    expect(goes).to_contain_text('Split: cue, room')


@opens(begins=SHOWN)
def test_a_question_about_an_output_from_before(page):
    sent(page)
    page.locator('.goes').click()
    page.locator('.plays [data-to=split]').click()
    expect(page.locator('.sure')).to_be_visible()
    page.evaluate('() => { pretend.desk.output.opened += 1 }')
    expect(page.locator('.sure')).to_be_hidden()
    expect(page.locator('.news')).to_have_text('The output has changed. Choose again what it plays.')
    assert not sent(page, 'mixListen')


@opens(begins=SHOWN)
def test_a_sheet_closes_and_the_press_still_counts(page):
    goes, sheet = page.locator('.goes'), page.locator('.sheet.out')
    goes.click()
    expect(sheet).to_be_visible()
    goes.click()
    expect(sheet).to_be_hidden()
    page.locator('.effects .time').first.click()
    goes.click()
    expect(page.locator('.sheet.times')).to_be_hidden()
    expect(sheet).to_be_visible()
    before = value(page, 'Volume, deck A')
    turn(page, 'Volume, deck A', 0, -60)
    expect(sheet).to_be_hidden()
    assert value(page, 'Volume, deck A') < before


@opens(before=BOTH, begins=SHOWN)
def test_a_lost_output(page):
    page.evaluate("""() => {
        const { desk, answers } = pretend
        window.all = [{ id: 'card', name: 'Sound card', channels: 4, default: true }]
        answers.mixOutputs = () => all
        desk.output = null
        desk.trouble = 'Headphones was disconnected or changed.'
        for (const deck of desk.decks) Object.assign(deck, { state: 'paused', busy: false, speed: 0 })
    }""")
    sent(page)
    sheet = page.locator('.sheet.out')
    expect(sheet).to_be_visible()
    expect(page.locator('.goes')).to_contain_text('No sound')
    expect(page.locator('.news')).to_have_text(
        'Headphones was disconnected or changed. Both decks are paused. Choose where the sound goes.')
    expect(page.locator('.plays')).to_be_hidden()
    picture(page, 'lost')
    # One that is plugged in appears, and nothing chooses it.
    page.evaluate("() => { all.push({ id: 'new', name: 'New headphones', channels: 2, default: false }) }")
    expect(page.locator('.places button')).to_have_count(2)
    page.wait_for_timeout(300)
    assert not sent(page, 'mixOutput')
    page.evaluate('() => { all.length = 0 }')
    expect(page.locator('.places')).to_have_text('No output is connected. Connect one, and it appears here.')


@opens(before=BOTH, begins=SHOWN)
def test_the_top_bar_has_room_for_everything(page):
    page.evaluate('() => { pretend.desk.late = 1234 }')
    for view in ['one', 'music', 'two']:
        page.evaluate('view => app.show(view)', view)
        for width in range(960, 1800, 60):
            page.set_viewport_size({'width': width, 'height': 560})
            page.wait_for_timeout(40)
            over = page.evaluate("""() => {
                const box = element => element.getBoundingClientRect()
                const parts = [...document.querySelector('.sound').children, document.getElementById('screens')].filter(one => box(one).width)
                return Math.max(...parts.slice(1).map((one, n) => box(parts[n]).right - box(one).left))
            }""")
            assert over <= 0, (view, width, over)
            if view != 'music':
                assert named(page, 'Volume, deck A').bounding_box()['height'] >= 80, (view, width)


@opens(before=BOTH, begins=SHOWN)
def test_nothing_in_a_strip_lies_on_something_else(page):
    page.evaluate("""() => Object.assign(pretend.desk.controls, { echo: [1, 0], echoAmount: .5, low: [-1, 0], filter: [0, .4],
        fader: [.7, .6], gain: [.2, 0], blend: .4, cue: [0, 1] })""")
    for width, height in [(960, 560), (1180, 760), (1440, 900), (1728, 1080)]:
        page.set_viewport_size({'width': width, 'height': height})
        for view in ['two', 'one', 'music']:
            page.evaluate('view => app.show(view)', view)
            page.wait_for_timeout(120)
            picture(page, f'{width}-{view}')
            over = page.evaluate("""() => {
                const wrong = []
                for (const strip of document.querySelectorAll('.chan')) {
                    const all = strip.getBoundingClientRect()
                    if (!all.width) continue
                    const parts = [...strip.querySelectorAll('.gain svg, .turns svg, .turns small, .fader, .hear, .level')].map(one => [one, one.getBoundingClientRect()])
                    for (const [n, [one, a]] of parts.entries()) {
                        if (a.top < all.top - 1 || a.bottom > all.bottom + 1) wrong.push(one.outerHTML.slice(0, 60) + ' leaves the strip')
                        for (const [other, b] of parts.slice(n + 1))
                            if (Math.min(a.right, b.right) - Math.max(a.left, b.left) > .5 && Math.min(a.bottom, b.bottom) - Math.max(a.top, b.top) > .5)
                                wrong.push(one.outerHTML.slice(0, 60) + ' lies on ' + other.outerHTML.slice(0, 60))
                    }
                }
                return wrong
            }""")
            assert not over, (width, height, view, over)


@opens(size=(960, 560), before=BOTH, begins=SHOWN)
def test_what_the_output_plays_is_never_cut(page):
    page.evaluate('() => { pretend.desk.late = 1234 }')
    below = page.locator('.goes small')
    for view in ['one', 'music', 'two']:
        page.evaluate('view => app.show(view)', view)
        for listen, words in [('room', 'Room'), ('separate', 'Room and phones'), ('split', 'Split: cue, room'), ('phones', 'Phones, silent')]:
            page.evaluate('listen => { pretend.desk.listen = listen }', listen)
            expect(below).to_have_text(words)
            assert below.evaluate('one => one.scrollWidth <= one.clientWidth'), (view, words)
    page.evaluate('() => { pretend.desk.controls.cue[0] = 1 }')
    expect(below).to_have_text('Phones, no room')
    assert below.evaluate('one => one.scrollWidth <= one.clientWidth')
    page.evaluate('() => { pretend.desk.output = null; pretend.desk.trouble = "Headphones was disconnected or changed." }')
    expect(below).to_have_text('Choose an output')
    assert below.evaluate('one => one.scrollWidth <= one.clientWidth')
    # Everything of the sheet can be reached in the lowest window.
    expect(page.locator('.sheet.out')).to_be_visible()
    picture(page, 'lost-small')
    box = page.locator('.sheet.out').bounding_box()
    assert box['x'] >= 0 and box['y'] + box['height'] <= 560


@opens(before=BOTH, begins=SHOWN)
def test_another_screen_sends_nothing(page):
    named(page, 'Headphones, deck B').click()
    turn(page, 'Main volume', 0, -30)
    sent(page)
    out = 'JSON.stringify(pretend.desk.controls) + pretend.desk.listen'
    before = page.evaluate(out)
    for view in ['one', 'music', 'two', 'music', 'one', 'two']:
        page.evaluate('view => app.show(view)', view)
        page.wait_for_timeout(30)
    x, y = middle(named(page, 'Volume, deck B'))
    page.mouse.move(x, y)
    page.mouse.down()
    page.evaluate("app.show('music')")
    page.mouse.move(x, y + 200, steps=5)
    page.mouse.up()
    page.wait_for_timeout(60)
    assert not [op for op, _ in asked(page) if op in ('mixTurn', 'mixListen', 'mixOutput', 'mixPress')], asked(page)
    assert before == page.evaluate(out)
    # The headphones buttons are in the top bar now.
    expect(named(page, 'Headphones, deck B')).to_have_attribute('aria-pressed', 'true')


@opens(before="pretend => { for (const name of ['filter', 'echo', 'reverb', 'echoAmount', 'echoBeats', 'reverbAmount', 'reverbLength']) delete pretend.desk.controls[name] }", begins=SHOWN)
def test_what_the_program_does_not_have_is_not_shown(page):
    expect(named(page, 'Low, deck A')).to_have_count(1)
    expect(named(page, 'Filter, deck A')).to_have_count(0)
    expect(page.locator('.effects')).to_be_hidden()
    # The rest stays beside the buttons of the screens.
    goes, screens = page.locator('.goes').bounding_box(), page.locator('#screens').bounding_box()
    assert 0 <= screens['x'] - goes['x'] - goes['width'] < 30, (goes, screens)


@opens(before=BOTH, begins=SHOWN)
def test_late_blocks_the_limiter_and_silence(page):
    expect(page.locator('#late')).to_be_hidden()
    page.evaluate('() => { pretend.desk.late = 3 }')
    expect(page.locator('#late')).to_have_text('3 late')
    page.locator('.goes').click()
    expect(page.locator('.sheet.out')).to_contain_text('3 blocks of sound came too late')
    page.evaluate('() => { pretend.desk.meters.roomHeld = .6 }')
    expect(page.locator('.room small')).to_have_text('Limiter')
    page.evaluate('() => { pretend.desk.meters.roomHeld = 1 }')
    expect(page.locator('.room small')).to_have_text('Main')
    page.evaluate('() => { window.good = pretend.answers.mixState; pretend.answers.mixState = () => new Promise(done => { window.late = done }) }')
    expect(page.locator('.goes')).to_contain_text('No answer')
    page.evaluate('() => { pretend.answers.mixState = good; late(good()) }')
    expect(page.locator('.goes')).not_to_contain_text('No answer')


@opens(before=BOTH, begins=SHOWN)
def test_what_the_mixer_costs(page):
    """Both decks play, 5,000 songs, and the meters move. The mixer's own part of each answer, and the whole page."""
    page.evaluate("""() => {
        const { meters } = pretend.desk, state = pretend.answers.mixState
        pretend.answers.mixState = () => {
            const loud = () => .2 + .8 * Math.random()
            Object.assign(meters, { channels: [loud(), loud()], room: loud(), phones: loud() })
            return state()
        }
        const tell = app.tell
        window.spent = []
        app.tell = (what, detail) => { const from = performance.now(); tell(what, detail); if (what === 'state') spent.push(performance.now() - from) }
    }""")
    pictures, mean, slowest = work(page, 3)
    spent = sorted(page.evaluate('spent'))
    print(f'        {pictures:.0f} pictures/s, {mean:.2f} ms for one, {slowest:.2f} ms for the slowest hundredth. '
          f'{len(spent) / 3:.0f} answers/s, {sum(spent) / len(spent):.2f} ms for all parts with one')
    assert mean < 8


if __name__ == '__main__':
    run(globals())
