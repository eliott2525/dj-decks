"""The strip of each deck, the effects, the volumes, the headphones and the outputs. What each output channel really gets
is measured in tests/outputs.py, with the real program."""
import math
from hand import asked, drag, expect, load, opens, picture, run, until, work

BOTH = """pretend => {
  const { desk, tracks } = pretend, song = n => ({ ...tracks[n], state: 'playing', busy: true, position: 40, cue: 0, speed: 1,
    tempo: 0, keyLock: false, quantize: true, loop: null, decoded: tracks[n].seconds, missing: 0, damaged: false, at: performance.now() })
  desk.open = true
  desk.decks = [song(11), song(22)]
}"""
PAUSED = BOTH.replace("state: 'playing', busy: true", "state: 'paused', busy: false").replace('speed: 1', 'speed: 0')
SHOWN = 'app.ready && app.state?.output'
POP = '#sound .pop'
BLEND = 'In the headphones: Cue or Master'
QUESTION = 'Do only your headphones play this output?'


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
    page.evaluate('() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(() => setTimeout(done, 30))))')
    all = asked(page, op)
    page.evaluate('() => { pretend.asks.length = 0 }')
    return all


def resize(page, width, height):
    page.set_viewport_size({'width': width, 'height': height})
    until(page, f'innerWidth === {width} && innerHeight === {height}')
    page.evaluate('() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done)))')


def desk(page, name):
    return page.evaluate('name => pretend.desk.controls[name]', name)


@opens(before=PAUSED, begins=SHOWN)
def test_each_knob_turns_its_own_deck(page):
    sent(page)
    for label, control in [('Trim', 'gain'), ('High', 'high'), ('Mid', 'mid'), ('Low', 'low'), ('Filter', 'filter')]:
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


@opens(before=PAUSED, begins=SHOWN)
def test_a_click_moves_no_volume(page):
    sent(page)
    for label in ['Volume, deck A', 'Volume, deck B', 'Master volume']:
        box = named(page, label).bounding_box()
        for part in [.1, .5, .95]:
            page.mouse.click(box['x'] + box['width'] * (part if label == 'Master volume' else .5), box['y'] + box['height'] * part)
        named(page, label).dblclick()
    assert not sent(page)


@opens(before=PAUSED, begins=SHOWN)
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


@opens(before=PAUSED, begins=SHOWN)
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


@opens(before=PAUSED, begins=SHOWN)
def test_a_list_that_rolls_on_turns_nothing(page):
    """No trackpad here: the page makes the events of one stroke, which gets slower after the fingers have left."""
    page.evaluate("""() => {
        const at = () => +fader.getAttribute('aria-valuenow'), rest = time => new Promise(done => setTimeout(done, time))
        const send = (on, deltaY) => on.dispatchEvent(new WheelEvent('wheel', { deltaY, bubbles: true, cancelable: true }))
        // `busy`: so long the page does something else in the middle. What came meanwhile is one large step then.
        // Gives where the volume was in the middle, and at the end.
        window.roll = async (elements, first, busy = 0) => {
            let middle
            for (let n = 0; n < 60; n++) {
                if (n === 20) {
                    middle = at()
                    for (const end = performance.now() + busy; performance.now() < end;);
                }
                send(elements[Math.min(n, elements.length - 1)], first * .93 ** n * (busy && n === 20 ? 6 : 1))
                await rest(8)
            }
            await rest(250)
            return [middle, at()]
        }
        window.push = async () => { for (let n = 0; n < 40; n++) { send(fader, 20); await rest(8) } }
        window.fader = document.querySelector('.chan.a .fader')
    }""")
    for busy in (0, 155, 400):
        assert page.evaluate("busy => roll([document.querySelector('.row'), fader], 40, busy)", busy) == [1, 1], f'The list rolled on and closed the volume, busy for {busy} ms'
    for busy in (0, 155, 400):
        page.evaluate("() => { fader.focus(); fader.onkeydown(new KeyboardEvent('keydown', { key: 'End' })) }")
        middle, end = page.evaluate('busy => roll([fader], 40, busy)', busy)
        assert .6 < middle < .85 and end == middle, f'{middle}, then {end}, busy for {busy} ms'
    # The same way again, by a hand that stays: each step counts.
    page.evaluate('push()')
    assert value(page, 'Volume, deck A') == 0


@opens(before=PAUSED, begins=SHOWN)
def test_the_keys_and_small_steps(page):
    name = 'Low, deck A'
    low = named(page, name)
    low.focus()
    for key, there in [('ArrowUp', .04), ('Shift+ArrowUp', .044), ('ArrowDown', .004), ('ArrowDown', 0), ('ArrowDown', -.04),
                       ('End', 1), ('Alt+ArrowDown', .996), ('Home', -1), ('Enter', 0), ('Home', -1), ('Backspace', 0)]:
        page.keyboard.press(key)
        assert abs(value(page, name) - there) < 1e-9, (key, value(page, name))
        if key == 'Home':
            expect(low).to_have_attribute('aria-valuetext', 'Off')
    # Shift makes a drag ten times finer.
    page.keyboard.down('Shift')
    turn(page, name, 0, -65)
    page.keyboard.up('Shift')
    assert abs(value(page, name) + .1) < 1e-3


@opens(before=PAUSED, begins=SHOWN)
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


@opens(before=PAUSED, begins=SHOWN)
def test_the_volumes_of_the_top_bar(page):
    sent(page)
    turn(page, 'Master volume', -30, 0)
    turns = sent(page)
    assert turns and {one['control'] for one in turns} == {'main'} and .2 < turns[-1]['value'] < .8, turns
    # They have no middle, so a double-click can't make them loud.
    named(page, 'Master volume').dblclick()
    named(page, 'Master volume').press('Backspace')
    # The headphones hear what the room hears, so there is nothing to turn for them.
    for name in ['Headphones volume', BLEND]:
        expect(named(page, name)).to_have_count(0)
    assert not sent(page)
    before = [named(page, name).bounding_box() for name in ['Master volume', 'Effects']]
    page.evaluate("() => { pretend.desk.output.alone = true; pretend.desk.listen = 'phones' }")
    expect(named(page, BLEND)).to_have_count(1)
    assert named(page, 'Master volume').bounding_box()['width'] == before[0]['width']
    turn(page, 'Headphones volume', 10, 0)
    turn(page, BLEND, 20, 0)
    assert {one['control'] for one in sent(page)} == {'phones', 'blend'}
    named(page, BLEND).dblclick()
    assert sent(page)[-1] == {'control': 'blend', 'value': .5}
    # The output changes while a hand is on it. It goes away, and the hand holds nothing.
    x, y = middle(named(page, 'Headphones volume'))
    page.mouse.move(x, y)
    page.mouse.down()
    page.evaluate("() => { pretend.desk.listen = 'room' }")
    expect(named(page, 'Headphones volume')).to_have_count(0)
    page.mouse.move(x - 40, y, steps=4)
    page.mouse.up()
    assert not sent(page)
    assert [named(page, name).bounding_box() for name in ['Master volume', 'Effects']] == before


@opens(before=PAUSED, begins=SHOWN)
def test_a_knob_says_what_it_does(page):
    low, trim = page.locator('.chan.a .turns .turn').nth(3), page.locator('.chan.a .turns .turn').first
    expect(low).to_contain_text('Low')
    expect(trim).to_contain_text('Trim')
    # Each value stays for a moment after the hand has let go.
    turn(page, 'Low, deck A', 0, -65)
    expect(low.locator('small')).to_have_text('Off')
    turn(page, 'Trim, deck A', 0, 26)
    expect(trim.locator('small')).to_have_text('+40%')
    # A band that is off is black. So is a filter that is on.
    expect(named(page, 'Low, deck A')).to_have_class('knob on')
    turn(page, 'Filter, deck A', 0, 40)
    expect(named(page, 'Filter, deck A')).to_have_class('knob on')
    expect(low.locator('small')).to_have_text('Low')
    expect(trim.locator('small')).to_have_text('Trim')


@opens(before=PAUSED, begins=SHOWN)
def test_the_headphones_button(page):
    sent(page)
    page.evaluate('() => { app.active = 0 }')
    hear, sheet = named(page, 'Headphones, deck B'), page.locator(POP)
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


@opens(before=PAUSED, begins=SHOWN)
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


@opens(before=PAUSED, begins=SHOWN)
def test_effects(page):
    sent(page)
    fx, line = page.get_by_role('button', name='Effects', exact=True), page.locator('#effects')
    expect(line).to_be_hidden()
    decks = page.locator('#decks').bounding_box()['y']
    fx.click()
    expect(line).to_be_visible()
    assert page.locator('#decks').bounding_box()['y'] == decks + 44
    # As on a DJM: everything is chosen while it is off, and nothing sounds yet.
    press = lambda name: line.get_by_role('button', name=name, exact=True)
    on, time = press('On / Off'), line.locator('[role=status]')
    expect(press('Echo')).to_have_attribute('aria-pressed', 'true')
    press('Effect on deck B').click()
    assert not sent(page) and on.get_attribute('aria-pressed') == 'false'
    # The first press is heard. A hand that turned the level down is left alone.
    on.click()
    expect(on).to_have_attribute('aria-pressed', 'true')
    assert sent(page) == [{'control': 'echo', 'deck': 1, 'value': 1}, {'control': 'echoAmount', 'value': .5}]
    named(page, 'Echo level').press('Home')
    on.click()
    on.click()
    sent(page)
    assert desk(page, 'echoAmount') == 0 and desk(page, 'echo') == [0, 1]
    turn(page, 'Echo level', 35, 0)
    assert .45 < value(page, 'Echo level') < .55
    # The time of the echo goes from one step to the next, and stops at both ends.
    expect(time).to_have_text('½ beat')
    seen = []
    for name, times in [('Longer', 6), ('Shorter', 9)]:
        for _ in range(times):
            # At the end it is switched off, and Playwright would wait for it.
            page.mouse.click(*middle(named(page, name)))
            seen.append(time.text_content())
    assert seen == ['¾ beat', '1 beat', '2 beats', '4 beats', '4 beats', '4 beats', '2 beats', '1 beat', '¾ beat', '½ beat',
                    '¼ beat', '⅛ beat', '1/16 beat', '1/16 beat', '1/16 beat'], seen
    until(page, 'pretend.desk.controls.echoBeats === 1 / 16')
    picture(page, 'effects')
    # Another channel or effect takes over while it is on. There is never more than one effect.
    press('Effect on both decks').click()
    until(page, "pretend.desk.controls.echo.join() === '1,1'")
    places = [on.bounding_box(), press('Reverb').bounding_box()]
    press('Reverb').click()
    until(page, "pretend.desk.controls.echo.join() === '0,0' && pretend.desk.controls.reverb.join() === '1,1'")
    assert places == [on.bounding_box(), press('Reverb').bounding_box()], 'The buttons moved under the hand'
    turn(page, 'Length of the reverb', 30, 0)
    until(page, 'pretend.desk.controls.reverbLength > .6')
    picture(page, 'reverb')
    on.click()
    until(page, "pretend.desk.controls.reverb.join() === '0,0'")
    expect(press('Reverb')).to_have_attribute('aria-pressed', 'true')


@opens(before=BOTH, begins=SHOWN)
def test_the_line_of_the_effects_stays_until_it_is_closed(page):
    fx, line = page.locator('[aria-controls=effects]'), page.locator('#effects')
    fx.click()
    line.get_by_role('button', name='Reverb').click()
    line.get_by_role('button', name='Effect on both decks').click()
    line.get_by_role('button', name='On / Off').click()
    page.keyboard.press('Escape')
    turn(page, 'Volume, deck A', 0, -30)
    for view in ['one', 'music', 'two']:
        page.evaluate('view => app.show(view)', view)
        expect(line).to_be_visible()
    expect(fx).to_have_text('Effects')
    named(page, 'Close effects').focus()
    page.keyboard.press('Enter')
    expect(line).to_be_hidden()
    # What is on stays on, and the button says so. The keys are on it, and not nowhere.
    expect(fx).to_have_text('Reverb A+B')
    expect(fx).to_have_attribute('aria-pressed', 'true')
    expect(fx).to_be_focused()
    assert desk(page, 'echo') == [0, 0] and desk(page, 'reverb') == [1, 1]
    picture(page, 'effects-closed')
    page.keyboard.press('Enter')
    expect(line).to_be_visible()
    expect(fx).to_have_attribute('aria-pressed', 'false')


@opens(before="pretend => { pretend.desk.controls.reverb = [0, 1] }", begins=SHOWN)
def test_an_effect_that_is_on_already(page):
    """The page can begin again while the decks play on."""
    fx = page.locator('[aria-controls=effects]')
    expect(fx).to_have_text('Reverb B')
    sent(page)
    fx.click()
    page.get_by_role('button', name='On / Off').click()
    assert sent(page) == [{'control': 'reverb', 'deck': 1, 'value': 0}]


@opens(before='() => { window.decksEffects = true }', begins=SHOWN)
def test_the_mac_keeps_the_line_for_the_next_start(page):
    page.evaluate('() => { window.told = []; webkit.messageHandlers.window = { postMessage: words => { told.push(words) } } }')
    expect(page.locator('#effects')).to_be_visible()
    for _ in range(2):
        page.locator('[aria-controls=effects]').click()
    assert [one for one in page.evaluate('told') if 'effects' in one] == ['no effects', 'effects']


@opens(before=PAUSED, begins=SHOWN)
def test_the_question_before_the_headphones_mix(page):
    sent(page)
    output, sure = page.locator('#output'), page.locator('.sure')
    phones = page.locator('.plays [data-to=phones]')
    output.click()
    # A double-click asks the question and doesn't answer it. Neither does Enter, twice.
    phones.dblclick()
    expect(sure).to_contain_text(QUESTION)
    expect(page.locator('.plays')).to_be_hidden()
    picture(page, 'question')
    sure.get_by_text('Cancel').click()
    expect(sure).to_be_hidden()
    phones.focus()
    page.keyboard.press('Enter')
    expect(sure).to_be_visible()
    page.keyboard.press('Enter')
    expect(sure).to_be_hidden()
    assert not sent(page, 'mixListen') and page.evaluate('pretend.desk.listen') == 'room'
    phones.click()
    opened = page.evaluate('pretend.desk.output.opened')
    sure.get_by_text('Only my headphones').click()
    expect(output).to_contain_text('Headphones mix')
    expect(output).to_have_class('opens loud')
    expect(page.locator('.rule')).to_contain_text('It is silent')
    assert sent(page, 'mixListen') == [{'to': 'phones', 'alone': opened}]
    picture(page, 'headphones')
    # It is asked once for each output.
    page.locator('.plays [data-to=split]').click()
    expect(sure).to_be_hidden()
    expect(output).to_contain_text('Split')
    # The room again: only the name of the output is there.
    page.locator('.plays [data-to=room]').click()
    expect(output).to_have_class('opens')
    expect(output).to_have_text('Headphones')


@opens(before=BOTH, begins=SHOWN)
def test_a_double_click_never_reaches_the_deck_below(page):
    """The first click makes this lower, or closes it. The big waveform is under the second one, and a press there jumps."""
    page.evaluate("""() => { window.through = []
        for (const type of ['pointerdown', 'mousedown', 'click', 'dblclick'])
            document.getElementById('decks').addEventListener(type, () => { through.push(type) }) }""")
    page.locator('#output').click()
    split = page.locator('.plays [data-to=split]')
    x, y = middle(split)
    split.dblclick()
    expect(page.locator('.sure')).to_be_visible()
    box = page.locator(POP).bounding_box()
    assert y > box['y'] + box['height'], 'The second click would have been inside, so this shows nothing'
    assert page.evaluate('through') == []
    # A press of its own at the same place, later or elsewhere, counts.
    page.wait_for_timeout(600)
    page.mouse.click(x, y)
    expect(page.locator(POP)).to_be_hidden()
    assert page.evaluate('through') == ['pointerdown', 'mousedown', 'click']
    page.locator('#output').click()
    split.click()
    page.mouse.click(x - 40, y)
    assert page.evaluate('through').count('pointerdown') == 2


@opens(before=PAUSED, begins=SHOWN)
def test_the_choices_with_the_keys(page):
    """The arrows look at every choice. Only Space or Enter takes one, because another output is heard by everyone."""
    sent(page)
    named(page, 'Sound output: Headphones, Master only').focus()
    page.keyboard.press('Enter')
    places = page.locator('.places button')
    expect(places).to_have_count(2)
    places.first.focus()
    page.keyboard.press('ArrowDown')
    expect(places.nth(1)).to_be_focused()
    page.wait_for_timeout(100)
    assert not sent(page, 'mixOutput')
    page.keyboard.press('Space')
    expect(page.locator('#output')).to_have_text('Sound card')
    assert sent(page, 'mixOutput') == [{'id': 'card'}] and not sent(page, 'mixPress')
    # It has four channels, so the headphones have a way of their own, and the choices for one way are gone.
    expect(places.nth(1)).to_be_focused()
    expect(page.locator('.plays button:visible')).to_have_count(2)
    page.locator('.plays [data-to=separate]').click()
    expect(named(page, 'Sound output: Sound card, Separate outputs')).to_have_count(1)
    expect(named(page, 'Headphones volume')).to_have_count(1)
    picture(page, 'apart')
    page.keyboard.press('Escape')
    expect(page.locator(POP)).to_be_hidden()


@opens(before=PAUSED, begins=SHOWN)
def test_a_loudspeaker_says_once_why(page):
    page.evaluate("""() => { const why = 'Mac speakers is a loudspeaker. Connect headphones to hear Cue.'
        Object.assign(pretend.desk.output, { name: 'Mac speakers', never: { room: null, phones: why, split: why, separate: why } }) }""")
    page.locator('#output').click()
    expect(page.locator('.never')).to_have_text('Mac speakers is a loudspeaker. Connect headphones to hear Cue.')
    expect(page.locator('.plays button:visible')).to_have_count(1)
    picture(page, 'speakers')


@opens(before=PAUSED, begins=SHOWN)
def test_a_question_about_an_output_from_before(page):
    sent(page)
    page.locator('#output').click()
    page.locator('.plays [data-to=split]').click()
    expect(page.locator('.sure')).to_be_visible()
    page.evaluate('() => { pretend.desk.output.opened += 1 }')
    expect(page.locator('.sure')).to_be_hidden()
    expect(page.locator('.news b')).to_have_text('The output has changed. Choose again what your headphones hear.')
    assert not sent(page, 'mixListen')


@opens(before=PAUSED, begins=SHOWN)
def test_a_press_elsewhere_closes_it_and_still_counts(page):
    output, pop = page.locator('#output'), page.locator(POP)
    output.click()
    expect(pop).to_be_visible()
    output.click()
    expect(pop).to_be_hidden()
    output.click()
    before = value(page, 'Volume, deck A')
    turn(page, 'Volume, deck A', 0, -30)
    expect(pop).to_be_hidden()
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
    sheet = page.locator(POP)
    expect(sheet).to_be_visible()
    expect(page.locator('#output')).to_have_text('Choose an output')
    expect(page.locator('#output')).to_have_class('opens loud')
    expect(page.locator('.news b')).to_have_text('Headphones was disconnected or changed.')
    expect(page.locator('.news p')).to_have_text(
        'Both decks are paused at their place. Choose where the sound goes. What you connect appears here.')
    expect(page.locator('.plays')).to_be_hidden()
    picture(page, 'lost')
    # One that is plugged in appears, and nothing chooses it.
    page.evaluate("() => { all.push({ id: 'new', name: 'New headphones', channels: 2, default: false }) }")
    expect(page.locator('.places button')).to_have_count(2)
    page.wait_for_timeout(300)
    assert not sent(page, 'mixOutput')
    page.evaluate('() => { all.length = 0 }')
    expect(page.locator('.places')).to_have_text('No output is connected. Connect one, and it appears here.')


CROWDED = """() => {
  const box = element => element.getBoundingClientRect(), wrong = []
  const bar = [...document.querySelectorAll('#sound > .way, #sound > button, #sound > .spot, #screens')].filter(one => box(one).width)
  for (const row of [bar, ...document.querySelectorAll('#effects, #effects .fx')]) {
      const all = Array.isArray(row) ? row : [...row.children].filter(one => box(one).width)
      all.sort((a, b) => box(a).left - box(b).left).slice(1).forEach((one, n) => {
          if (box(all[n]).right > box(one).left + .5) wrong.push(all[n].outerHTML.slice(0, 90) + ' lies on ' + one.outerHTML.slice(0, 90))
      })
  }
  if (box(document.getElementById('screens')).right > innerWidth) wrong.push('The screens leave the window')
  // What the output plays must be read in full.
  const how = document.querySelector('#output em'), output = box(document.getElementById('output'))
  if (how.scrollWidth > how.clientWidth || box(how.nextElementSibling).right > output.right - 2 || box(how).left < output.left) wrong.push('What the output plays is cut')
  // And which effects are on, in every window that a Mac has unless its screen is smaller.
  const on = document.querySelector('[aria-controls=effects] span')
  if (innerWidth >= 1180 && on.scrollWidth > on.clientWidth) wrong.push('Which effects are on is cut')
  return wrong
}"""
FULL = """() => { const { desk } = pretend; desk.times.whilePlaying = 1234; desk.output.name = 'Sound card with a long name'; desk.output.alone = true
  desk.listen = 'phones'; desk.meters.roomHeld = desk.meters.phonesHeld = .5; Object.assign(desk.controls, { echo: [1, 1], reverb: [1, 1] }) }"""


def has_room(page, view):
    """Everything that can stand in the top bar at once, with the line of the effects closed and open."""
    page.evaluate(FULL)
    page.evaluate('view => app.show(view)', view)
    until(page, "document.querySelector('#output em').textContent")
    for effects in ['closed', 'open']:
        if effects == 'open':
            page.locator('[aria-controls=effects]').click()
        for width in [960, 1024, 1100, 1179, 1180, 1240, 1280, 1281, 1360, 1361, 1440, 1728]:
            resize(page, width, 680)
            # WebKit can need a moment more for a new size.
            for _ in range(20):
                if not (wrong := page.evaluate(CROWDED)):
                    break
                page.wait_for_timeout(50)
            assert not wrong, (effects, view, width, wrong)
        for width in [1180, 1440]:
            resize(page, width, 760 if width == 1180 else 900)
            picture(page, f'full-{effects}-{view}-{width}')


@opens(before=BOTH, begins=SHOWN)
def test_the_top_bar_has_room_for_everything_in_one_deck(page):
    has_room(page, 'one')


@opens(before=BOTH, begins=SHOWN)
def test_the_top_bar_has_room_for_everything_in_two_decks(page):
    has_room(page, 'two')


@opens(before=BOTH, begins=SHOWN)
def test_the_top_bar_has_room_for_everything_in_the_library(page):
    has_room(page, 'music')


@opens(before=BOTH, begins=SHOWN, size=(1024, 680))
def test_each_slider_says_its_name_on_the_smallest_mac(page):
    """To VoiceOver, and to a mouse that rests on it."""
    for listen in ['room', 'phones']:
        page.evaluate("listen => { pretend.desk.listen = listen; pretend.desk.output.alone = listen === 'phones' }", listen)
        expect(named(page, BLEND)).to_have_count(int(listen == 'phones'))
        for effects in ['the line of the effects closed', 'open']:
            sliders = page.evaluate("""() => [...document.querySelectorAll('#sound [role=slider], .chan [role=slider]')]
                .filter(one => one.getBoundingClientRect().width).map(one => [one.getAttribute('aria-label'), one.title || one.querySelector('title')?.textContent])""")
            assert len(sliders) == 13 + 2 * (listen == 'phones') + (effects == 'open'), sliders
            for name, words in sliders:
                assert name and words and words.startswith(name.split(',')[0]), (listen, name, words)
            names = page.evaluate("() => [...document.querySelectorAll('#sound .way > small:not(.limits)')].filter(one => one.offsetWidth).map(one => one.textContent)")
            assert names == ['Master'] + ['Cue', 'Master'] * (listen == 'phones'), names
            page.locator('[aria-controls=effects]').click()
        picture(page, 'smallest-' + listen)


@opens(before=BOTH, begins=SHOWN)
def test_nothing_in_a_strip_lies_on_something_else(page):
    page.evaluate("""() => Object.assign(pretend.desk.controls, { echo: [1, 0], echoAmount: .5, low: [-1, 0], filter: [0, .4],
        fader: [.7, .6], gain: [.2, 0], blend: .4, cue: [0, 1] })""")
    for width, height in [(960, 560), (1180, 680), (1180, 760), (1440, 900), (1728, 1080)]:
        resize(page, width, height)
        for view in ['two', 'one', 'music']:
            page.evaluate('view => app.show(view)', view)
            page.wait_for_timeout(120)
            picture(page, f'{width}-{view}')
            over = page.evaluate("""() => {
                const wrong = []
                for (const strip of document.querySelectorAll('.chan')) {
                    const all = strip.getBoundingClientRect()
                    if (!all.width) continue
                    const parts = [...strip.querySelectorAll('.rack > b, .knob, .turns small, .fader, .ear, .level')].map(one => [one, one.getBoundingClientRect()])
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
            if view != 'music':
                way = named(page, 'Volume, deck A').bounding_box()['height']
                assert way >= 75, f'At {width} by {height} the volume has only {way} pixels in the screen {view}'


@opens(size=(960, 560), before=BOTH, begins=SHOWN)
def test_everything_can_be_reached_in_a_low_window(page):
    page.locator('#output').click()
    page.locator('.plays [data-to=phones]').click()
    for state in ['question', 'lost']:
        if state == 'lost':
            page.evaluate('() => { pretend.desk.output = null; pretend.desk.trouble = "Headphones was disconnected or changed." }')
            expect(page.locator('.news')).to_be_visible()
        picture(page, 'low-' + state)
        box = page.locator(POP).bounding_box()
        assert box['x'] >= 0 and box['x'] + box['width'] <= 960 and box['y'] + box['height'] <= 560, box


@opens(before=BOTH, begins=SHOWN)
def test_another_screen_sends_nothing(page):
    named(page, 'Headphones, deck B').click()
    page.keyboard.press('Escape')
    turn(page, 'Master volume', -30, 0)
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
    # The headphones buttons are at the output now.
    page.locator('#output').click()
    expect(named(page, 'Headphones, deck B')).to_have_attribute('aria-pressed', 'true')
    picture(page, 'library-output')


@opens(before="pretend => { (" + BOTH + ")(pretend); for (const name of ['filter', 'echo', 'reverb', 'echoAmount', 'echoBeats', 'reverbAmount', 'reverbLength']) delete pretend.desk.controls[name] }", begins=SHOWN)
def test_what_the_program_does_not_have_is_not_shown(page):
    expect(named(page, 'Low, deck A')).to_have_count(1)
    expect(named(page, 'Filter, deck A')).to_have_count(0)
    expect(page.locator('[aria-controls=effects]')).to_be_hidden()
    expect(page.locator('#effects')).to_be_hidden()


@opens(before=BOTH, begins=SHOWN)
def test_late_blocks_the_limiter_and_silence(page):
    limits, output = page.locator('.limits'), page.locator('#output')
    expect(limits.first).to_be_hidden()
    # The program counts those in silence too, but there is nothing to hear.
    page.evaluate('() => { pretend.desk.late = 5; pretend.desk.times.whilePlaying = 3 }')
    output.click()
    expect(page.locator(POP)).to_contain_text('Late blocks3')
    page.keyboard.press('Escape')
    before = named(page, 'Master volume').bounding_box()
    page.evaluate('() => { pretend.desk.meters.roomHeld = .6 }')
    expect(limits.first).to_be_visible()
    expect(limits.last).to_be_hidden()
    # Nothing moves under the hand.
    assert named(page, 'Master volume').bounding_box() == before
    page.evaluate("() => { pretend.desk.meters.roomHeld = 1; pretend.desk.meters.phonesHeld = .6; pretend.desk.output.alone = true; pretend.desk.listen = 'phones' }")
    expect(limits.last).to_be_visible()
    expect(limits.first).to_be_hidden()
    page.evaluate("() => { pretend.desk.listen = 'room' }")
    page.evaluate('() => { window.good = pretend.answers.mixState; pretend.answers.mixState = () => new Promise(done => { window.late = done }) }')
    expect(output).to_have_text('No answer')
    page.evaluate('() => { pretend.answers.mixState = good; late(good()) }')
    expect(output).to_have_text('Headphones')


@opens(before=BOTH, begins=SHOWN)
def test_the_levels(page):
    """Half as loud is 6 dB less. What is over 0 dB is black, and stays so for a moment."""
    page.evaluate("""() => { window.at = [.5, 1]; const state = pretend.answers.mixState
        pretend.answers.mixState = () => { const is = state(); is.meters.channels = at; return is } }""")
    level = 'n => +document.querySelectorAll(".chan .level")[n].style.getPropertyValue("--is")'
    until(page, f'({level})(1) > .87')
    assert abs(page.evaluate(level, 0) - (42 + 20 * math.log10(.5)) / 48) < .003 and abs(page.evaluate(level, 1) - 42 / 48) < .003
    a = page.locator('.chan.a .level')
    expect(a).to_have_class('level')
    page.evaluate('() => { at = [1.4, 1] }')
    expect(a).to_have_class('level hot')
    page.evaluate('() => { at = [.1, 1] }')
    page.wait_for_timeout(300)
    expect(a).to_have_class('level hot')
    expect(a).to_have_class('level')
    page.evaluate('() => { pretend.desk.output = null }')
    until(page, f'({level})(0) === 0 && ({level})(1) === 0')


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
