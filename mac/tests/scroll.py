"""The moving waveform of the editor: looking, listening and correcting are three things. A pretend library and a
pretend sound clock, all silent. What the page asks the program for shows from where the sound would come."""
from pathlib import Path
from playwright.sync_api import sync_playwright, expect
import os
import sys
from list import PAGE, STUB, check_layout

RATE = 8000
# 120 BPM, the first beat at 1.5 s, and 8 beats in the window.
FIRST, BEAT, SPAN, SECONDS, HOME = 1.5, .5, 4, 180, .375

# The program answers with silence. Nothing goes to a sound card: the clock is ours, and `run` lets it go or stops it.
SOUND = """
window.sound = []
window.held = []
window.holdFrames = false
// Up to where the pretend decoder has come, in seconds.
window.decoded = 180
window.resumed = 0
const inner = transport.postMessage
transport.postMessage = raw => {
  const { session, number, op, args } = JSON.parse(raw)
  if (!['audio', 'frames', 'stop'].includes(op)) return inner(raw)
  sound.push([op, args])
  const frames = Math.max(0, Math.min(args.count, 180 * 8000 - args.first))
  const result = op === 'audio' ? {rate:8000} : op === 'stop' ? null
    : {data:btoa('\\0'.repeat(8 * frames)), last:args.first + args.count >= 180 * 8000}
  if (op === 'frames' && args.first / 8000 >= window.decoded) {
    return setTimeout(() => decks.receive({session, number, result:{later:true}}), 50)
  }
  const answer = () => decks.receive({session, number, result})
  if (op === 'frames' && window.holdFrames) window.held.push(answer)
  else queueMicrotask(answer)
}
window.letGo = () => { window.holdFrames = false; for (const answer of window.held.splice(0)) answer() }
let base = 0, since = 0, going = false
// The steps of 10 ms are coarser than those of a real sound card.
const clock = () => base + (going ? Math.floor((performance.now() - since) / 10) / 100 : 0)
window.run = on => { base = clock(); since = performance.now(); going = on }
window.sources = []
window.AudioContext = class {
  destination = {}
  get currentTime() { return clock() }
  resume() { window.resumed++; return Promise.resolve() }
  createBuffer(channels, length, rate) {
    const data = [new Float32Array(length), new Float32Array(length)]
    return {length, duration:length / rate, getChannelData:n => data[n]}
  }
  createBufferSource() {
    const source = {on:false, connect() {}, disconnect() {}, start(when) { this.when = when; this.on = true }, stop() { this.on = false }}
    sources.push(source)
    return source
  }
}
const ends = () => {
  for (const one of sources) {
    if (!one.on || clock() < one.when + one.buffer.duration) continue
    one.on = false
    one.onended?.()
  }
  requestAnimationFrame(ends)
}
requestAnimationFrame(ends)
// Which columns in the window have the colour of a bar line, as places in the window. The highest line of pixels has
// no waveform in it.
window.bars = () => {
  const canvas = document.querySelector('#wave canvas'), box = canvas.getBoundingClientRect()
  const wave = document.querySelector('#wave').getBoundingClientRect(), scale = canvas.width / box.width
  const line = canvas.getContext('2d').getImageData(0, 1, canvas.width, 1).data, found = []
  for (let x = 0; x < canvas.width; x++) {
    const [red, , blue, alpha] = line.subarray(4 * x, 4 * x + 4), at = box.left + (x + .5) / scale - wave.left
    if (alpha > 90 && red > blue + 60 && at >= 0 && at <= wave.width) found.push(at)
  }
  return found
}
"""


class Editor:
    def __init__(self, browser, theme, width=1200, height=720, scale=1):
        self.page = browser.new_page(viewport={'width': width, 'height': height}, color_scheme=theme,
                                     device_scale_factor=scale)
        self.page.set_default_timeout(4000)
        self.errors = []
        self.page.on('pageerror', lambda e: self.errors.append(str(e)))
        self.page.add_init_script(STUB + SOUND)
        self.page.goto(PAGE)
        self.at, self.run, self.keys, self.mouse = self.page.locator, self.page.evaluate, self.page.keyboard, self.page.mouse
        expect(self.at('#total')).to_have_text('2,000')
        self.before = self.run('JSON.stringify(tracks)')

    def open(self, n):
        self.run("n => { document.querySelector('#list').scrollTop = 52 * n - 104 }", n)
        self.at(f'#row-{n} canvas').click()
        expect(self.at('#title')).to_have_text(f'Étude {n + 1:04}')
        expect(self.at('#waveInfo')).to_be_empty()

    def box(self, what='#wave'):
        return self.at(what).bounding_box()

    def point(self, x, what='#wave'):
        """A place in the window, from the part of the width."""
        box = self.box(what)
        return box['x'] + x * box['width'], box['y'] + box['height'] * .6

    def click(self, x, what='#wave'):
        self.mouse.click(*self.point(x, what))

    def drag(self, start, end, up=True):
        self.mouse.move(*self.point(start))
        self.mouse.down()
        self.mouse.move(*self.point(end), steps=6)
        if up:
            self.mouse.up()

    def zoom(self, x, much):
        """Command and the wheel, at this part of the width."""
        self.run("""([x, y, much]) => document.querySelector('#wave canvas').dispatchEvent(new WheelEvent('wheel',
            {deltaY:-50 * much, metaKey:true, clientX:x, clientY:y, bubbles:true, cancelable:true}))""",
                 [*self.point(x), much])

    def heads(self):
        """Where both playheads stand, as parts of the width. None is out of sight."""
        return self.run("""() => Array.from(document.querySelectorAll('#editor .cursor'),
            one => one.hidden ? null : parseFloat(one.style.left) / 100)""")

    def view(self):
        """The time at the left edge and the length of the window, from the frame on the whole song."""
        left, width = self.run("""() => { const { left, width } = document.querySelector('.viewport').style
            return [parseFloat(left) / 100, parseFloat(width) / 100] }""")
        return left * SECONDS, width * SECONDS

    def position(self):
        minutes, seconds = self.at('#position').text_content().split(':')
        return int(minutes) * 60 + float(seconds)

    def asked(self, op):
        return self.run('op => sound.filter(one => one[0] === op).map(one => one[1])', op)

    def edits(self):
        return self.run("asks.filter(one => one[0] === 'edit').map(one => one[1])")

    def until(self, true, why):
        for _ in range(150):
            if true():
                return
            self.page.wait_for_timeout(20)
        raise AssertionError(why() if callable(why) else why)

    def still(self):
        """The clock of the sound stops, and the picture comes to rest at the same place."""
        self.run('run(false)')
        self.page.wait_for_timeout(500)

    def home(self):
        self.until(lambda: (head := self.heads()[1]) is not None and abs(head - HOME) < .0015,
                   lambda: f'the playhead stands at {self.heads()}')

    def untouched(self):
        """Nothing was saved, and nothing waits to be saved."""
        assert not self.edits(), self.edits()
        assert self.run('JSON.stringify(tracks)') == self.before, 'a song has changed'
        expect(self.at('#undoFocus')).to_be_disabled()
        expect(self.at('#saved')).to_be_empty()

    def shot(self, name):
        if folder := os.getenv('DECKS_PICTURES'):
            self.page.screenshot(path=str(Path(folder) / f'{name}.png'))

    def close(self):
        assert not self.errors, self.errors
        self.page.close()


def near(a, b, most, why=''):
    assert abs(a - b) <= most, (why, a, b)


def listening(browser, theme):
    """While it plays, the song moves and the playhead stands still. A click is another place in the sound."""
    w = Editor(browser, theme)
    w.open(24)
    pixel = SPAN / w.box()['width']
    near(w.position(), FIRST, .001)
    near(w.heads()[1], HOME, .0001)
    w.run('run(true)')
    w.at('#play').click()
    w.until(lambda: w.position() > 2.4, 'the song does not play')
    assert [args['first'] for args in w.asked('frames')][0] == FIRST * RATE
    near(w.heads()[1], HOME, .0015, 'the playhead walks')
    w.shot(f'{theme}-playing')

    # The clock of the sound goes in steps of 10 ms, 2.7 pixels. The picture doesn't.
    seen = w.run("""() => new Promise(done => {
        const seen = [], canvas = document.querySelector('#wave canvas')
        const look = () => {
            seen.push([document.timeline.currentTime / 1000, new DOMMatrix(getComputedStyle(canvas).transform).e])
            seen.length < 60 ? requestAnimationFrame(look) : done(seen)
        }
        requestAnimationFrame(look)
    })""")
    # A new drawing puts the canvas back to its beginning. Between two of them, the way is a straight line.
    speed, off, jumps = 1 / pixel, [], 0
    for (t0, x0), (t1, x1) in zip(seen, seen[1:]):
        if x1 > x0 + 100:
            jumps += 1
        else:
            off.append(abs((x0 - x1) - (t1 - t0) * speed))
    assert jumps <= 1 and sorted(off)[len(off) // 2] < 1, ('the picture trembles', sorted(off)[-5:])

    # The picture and the playhead say the same: the line of each bar is where its time is.
    w.still()
    w.home()
    start, span = w.view()
    near(span, SPAN, .01)
    near(start, w.position() - HOME * SPAN, .01)
    for bar in w.run('bars()'):
        beats = (start + bar * pixel - FIRST) / (4 * BEAT)
        near(beats, round(beats), 2.5 * pixel / (4 * BEAT), 'a bar line is off')

    # A click: the sound comes from there. The file stays open, and what was still to come is silent.
    for what, x in [('#wave', .7), ('#wave', .1), ('#overview', .5), ('#wave', .9)]:
        start, span = w.view()
        want = x * SECONDS if what == '#overview' else start + x * span
        count, woken = len(w.asked('frames')), w.run('resumed')
        old = w.run('sources.length')
        w.click(x, what)
        if what == '#wave':
            # The picture waits for the sound, and then it glides.
            for _ in range(8):
                near(w.heads()[1], x, .002, 'the picture jumps after a click')
                near(w.view()[0], start, .002, 'the picture moves before the sound does')
                w.page.wait_for_timeout(20)
        assert w.run('resumed') == woken + 1, 'an output that sleeps is not woken'
        w.until(lambda: len(w.asked('frames')) >= count + 3, 'no sound was asked for')
        first = w.asked('frames')[count]['first'] / RATE
        near(first, want, 1.5 * (SECONDS / w.box()['width'] if what == '#overview' else pixel), 'the sound comes from another place')
        near(w.position(), first, .002, 'the playhead stands at another place than the sound')
        assert w.run('n => sources.slice(0, n).every(one => !one.on) && sources.slice(n).some(one => one.on)', old)
        w.run('run(true)')
        w.home()
        w.still()
        expect(w.at('#play')).to_have_text('Pause')
    assert len(w.asked('audio')) == 1 and not w.asked('stop'), 'the track was opened again'

    # A hand that is faster than the program: only the last place is read.
    w.page.wait_for_timeout(200)
    w.run('holdFrames = true')
    count = len(w.asked('frames'))
    for x in [.1, .3, .5, .7, .2]:
        w.click(x, '#overview')
    w.run('letGo()')
    w.until(lambda: len(w.asked('frames')) >= count + 4, 'no sound was asked for')
    firsts = [args['first'] / RATE for args in w.asked('frames')[count:]]
    near(firsts[0], .1 * SECONDS, .5)
    near(firsts[1], .2 * SECONDS, .5)
    near(w.position(), .2 * SECONDS, .5)

    # A place that isn't decoded yet doesn't keep a later click waiting.
    w.run('decoded = 100')
    w.click(.9, '#overview')
    w.page.wait_for_timeout(200)
    assert w.run('sources.every(one => !one.on)') and w.asked('frames')[-1]['first'] / RATE > 150
    w.click(.3, '#overview')
    w.until(lambda: w.run('sources.some(one => one.on)'), 'the first click blocks the second one')
    near(w.asked('frames')[-1]['first'] / RATE, .3 * SECONDS, 3.5)
    w.click(.8, '#overview')
    w.page.wait_for_timeout(120)
    w.run('decoded = 180')
    w.until(lambda: w.run('sources.some(one => one.on)'), 'it does not go on when the decoder has come there')
    near(w.position(), .8 * SECONDS, .5)
    w.click(.2, '#overview')

    # A finger that rests on a mouse moves a pixel. That is no look elsewhere.
    w.run('run(true)')
    w.home()
    w.mouse.move(*w.point(.5))
    w.mouse.wheel(2, 0)
    w.page.wait_for_timeout(100)
    expect(w.at('#toPlayhead')).to_be_hidden()
    w.home()

    # Looking around leaves the sound alone. One press goes back.
    w.run('run(true)')
    w.home()
    count = w.run('sources.filter(one => one.on).length')
    w.drag(.3, .8)
    start, _ = w.view()
    expect(w.at('#toPlayhead')).to_be_visible()
    place = w.position()
    w.until(lambda: w.position() > place + .4, 'the sound stopped')
    near(w.view()[0], start, .001, 'the picture moves under the hand that looks')
    # It is about to leave the window, so it can be gone at a second look.
    head = w.heads()[1]
    assert head is None or head > HOME
    assert count and len(w.asked('audio')) == 1
    w.at('#toPlayhead').click()
    w.home()
    expect(w.at('#toPlayhead')).to_be_hidden()
    w.keys.press('Space')
    expect(w.at('#play')).to_have_text('Play')
    w.home()

    # A loop of four beats fits into the window. The picture stands still, and the playhead runs.
    w.at('#loop').click()
    near(w.view()[0], FIRST - HOME * SPAN, .002)
    places = []
    for _ in range(40):
        places.append(w.heads()[1])
        near(w.view()[0], 0, .002)
        w.page.wait_for_timeout(60)
    assert min(places) < .45 and max(places) > .8 and max(places) <= .876, places
    # A click ends the loop, and it plays on from there.
    w.click(.6)
    expect(w.at('#loop')).to_have_attribute('aria-pressed', 'false')
    expect(w.at('#play')).to_have_text('Pause')
    w.home()
    w.untouched()

    # The end of the song: it stops there, and Play begins again.
    w.click(.9999, '#overview')
    expect(w.at('#play')).to_have_text('Play')
    near(w.position(), SECONDS, .2)
    w.at('#play').click()
    w.until(lambda: w.position() < 5, 'it does not begin again')
    w.close()
    print(browser.browser_type.name, 'the song moves, a click changes the place of the sound, and looking does not')


def zooming(browser, theme):
    """What is under the pointer stays there, up to the deepest zoom and back."""
    w = Editor(browser, theme)
    w.open(24)
    w.click(.5, '#overview')
    width = w.box()['width']

    def closest(x):
        return min((abs(bar - x * width) for bar in w.run('bars()')), default=999)

    for n in [0, -1]:
        # The pointer goes to the line in the deepest zoom, where a pixel is a tenth of a millisecond.
        x = w.run('bars()')[n] / width
        for _ in range(20):
            w.zoom(x, .5)
            w.page.wait_for_timeout(18)
            x = min(w.run('bars()'), key=lambda bar: abs(bar - x * width)) / width
        expect(w.at('#zoom')).to_have_text('32×')
        expect(w.at('#in')).to_be_disabled()
        w.shot(f'{theme}-zoom')
        for much in [-.3] * 26 + [.3] * 26 + [-.5] * 20:
            w.zoom(x, much)
            w.page.wait_for_timeout(18)
            assert closest(x) <= 2, ('the bar line has left the pointer', w.at('#zoom').text_content(), closest(x))
        expect(w.at('#zoom')).to_have_text('0.25×')
        expect(w.at('#out')).to_be_disabled()
        for _ in range(4):
            w.zoom(x, .5)
        expect(w.at('#zoom')).to_have_text('1×')
        assert closest(x) <= 2

    # A pinch. Only the window of a Mac has it, so its events are made here.
    bar = x * width
    w.run("""x => { const wave = document.querySelector('#wave')
        const say = (name, scale) => wave.dispatchEvent(Object.assign(new Event(name, {cancelable:true}), {scale, clientX:x}))
        say('gesturestart', 1); say('gesturechange', 1.5); say('gesturechange', 4); say('gestureend', 4) }""", w.box()['x'] + bar)
    expect(w.at('#zoom')).to_have_text('4×')
    assert closest(bar / width) <= 2

    # The buttons keep the playhead where it is, and stop at whole steps.
    w.click(.62)
    w.page.wait_for_timeout(50)
    place = w.heads()[1]
    for button, name in [('#in', '8×'), ('#out', '4×'), ('#out', '2×'), ('#out', '1×')]:
        w.at(button).click()
        expect(w.at('#zoom')).to_have_text(name)
        near(w.heads()[1], place, .001, 'the playhead moved in a zoom')
    w.zoom(.5, .3)
    expect(w.at('#zoom')).to_have_text('1.2×')
    w.at('#in').click()
    expect(w.at('#zoom')).to_have_text('2×')

    # Near the beginning too, and the empty part before the song never takes it away.
    w.at('#locate').click()
    for x in [.9, .02]:
        for much in [-.5] * 6 + [.5] * 6:
            w.zoom(x, much)
        w.page.wait_for_timeout(40)
        assert w.run('bars().length'), 'the song left the window'
    # A zoom while it plays: the point stays for a moment, and then the picture goes home.
    w.at('#locate').click()
    w.at('#play').click()
    w.page.wait_for_timeout(300)
    x = w.run('bars()')[-1] / width
    w.zoom(x, .5)
    w.page.wait_for_timeout(40)
    assert closest(x) <= 2.5
    w.home()
    w.run('run(true)')
    w.page.wait_for_timeout(200)
    w.home()
    w.untouched()
    w.close()
    print(browser.browser_type.name, 'a zoom keeps what is under the pointer, from 0.25× to 32×')


def correcting(browser, theme):
    """No way of looking or listening saves anything. Only Edit beats, and the buttons that say so, do."""
    w = Editor(browser, theme)
    w.open(24)
    at, keys, width = w.at, w.keys, w.box()['width']
    expect(at('#edit')).to_have_attribute('aria-pressed', 'false')
    expect(at('#wave')).to_have_attribute('aria-label', 'Waveform, seek')
    for playing in [False, True]:
        if playing:
            w.run('run(true)')
            at('#play').click()
        w.drag(.8, .2)
        w.drag(.2, .7)
        w.click(.3)
        w.mouse.dblclick(*w.point(.6))
        w.mouse.move(*w.point(.5))
        w.mouse.wheel(300, 0)
        w.mouse.wheel(-120, 10)
        for much in [.5, .5, -.5]:
            w.zoom(.4, much)
        for key in ['ArrowRight', 'ArrowRight', 'ArrowLeft', 'Alt+ArrowRight', 'Alt+ArrowLeft']:
            keys.press(key)
        w.click(.4, '#overview')
        for key in ['ArrowRight', 'Alt+ArrowLeft']:
            at('#overview').press(key)
            at('#wave').press(key)
        for button in ['#in', '#out', '#locate', '#loop', '#play', '#play']:
            at(button).click()
        w.page.wait_for_timeout(100)
        w.untouched()
        at('#play').click()
    expect(at('#play')).to_have_text('Play')

    # Left and Right go from line to line, and Option one millisecond.
    at('#locate').click()
    keys.press('ArrowRight')
    near(w.position(), FIRST + BEAT, .001)
    keys.press('Alt+ArrowRight')
    near(w.position(), FIRST + BEAT + .001, .0005)
    keys.press('ArrowLeft')
    near(w.position(), FIRST + BEAT, .001)
    keys.press('ArrowLeft')
    keys.press('ArrowLeft')
    near(w.position(), FIRST - BEAT, .001)
    for _ in range(5):
        keys.press('ArrowLeft')
    near(w.position(), 0, .0001)
    w.untouched()

    # A zoom in the middle of a drag would take the picture out of the hand.
    at('#overview').click()
    w.drag(.6, .5, up=False)
    before = w.view()
    w.zoom(.5, .5)
    w.page.wait_for_timeout(50)
    assert w.view() == before
    w.mouse.up()
    at('#locate').click()

    # A look far away while it stands still, and back.
    w.mouse.move(*w.point(.5))
    w.mouse.wheel(5000, 0)
    expect(at('#toPlayhead')).to_be_visible()
    assert w.heads()[1] is None and w.view()[0] > 5
    at('#toPlayhead').click()
    near(w.heads()[1], HOME, .001)
    expect(at('#toPlayhead')).to_be_hidden()
    w.untouched()

    # Now on purpose. The lines stay under the hand, and the music slides by one beat.
    at('#locate').click()
    keys.press('e')
    expect(at('#edit')).to_have_attribute('aria-pressed', 'true')
    expect(at('#wave')).to_have_attribute('aria-label', 'Waveform, move first beat')
    w.shot(f'{theme}-edit-beats')
    check_layout(w.page)
    w.click(.6)
    w.zoom(.5, .2)
    w.zoom(.5, -.2)
    w.untouched()
    # Escape takes a drag back that isn't finished.
    w.drag(.6, .6 - 1 / 8, up=False)
    expect(at('#locate')).to_have_text('0:02.000')
    keys.press('Escape')
    w.mouse.up()
    expect(at('#locate')).to_have_text('0:01.500')
    w.untouched()
    # Control and a click is the other button on a Mac. And an end that nobody told us about is no end of a drag.
    w.keys.down('Control')
    w.drag(.6, .3)
    w.keys.up('Control')
    w.untouched()
    lost = "document.querySelector('#wave').dispatchEvent(new PointerEvent('pointermove', {pointerId:1, buttons:0, bubbles:true}))"
    for x in [.3, .4]:
        w.drag(.6, x, up=False)
        expect(at('#locate')).not_to_have_text('0:01.500')
        w.run(lost)
        expect(at('#locate')).to_have_text('0:01.500')
        w.mouse.move(*w.point(.2))
        w.mouse.up()
        w.untouched()
    w.drag(.6, .6 - 1 / 8)
    expect(at('#locate')).to_have_text('0:02.000')
    expect(at('#saved')).to_have_text('Saved')
    assert [one['value']['first'] for one in w.edits()] == [2]
    near(w.position(), 2, .001)
    near(w.heads()[1], HOME, .001)
    keys.press('ArrowLeft')
    expect(at('#locate')).to_have_text('0:01.500')
    keys.press('Alt+ArrowRight')
    expect(at('#locate')).to_have_text('0:01.501')
    assert len(w.edits()) == 3
    # The first Escape only ends this. Then the keys look around again.
    keys.press('Escape')
    expect(at('#editor')).to_be_visible()
    expect(at('#edit')).to_have_attribute('aria-pressed', 'false')
    keys.press('ArrowRight')
    w.drag(.6, .3)
    assert len(w.edits()) == 3
    expect(at('#locate')).to_have_text('0:01.501')

    # The end of a preparation reads the library again. A beat stays in the hand, and is saved when it is let go.
    lists = "asks.filter(one => one[0] === 'list').length"
    for start in ['before', 'meanwhile']:
        at('#resume').evaluate('button => button.click()')
        w.run("say({progress:{stage:'Analysing', done:1, total:2, name:'A song'}})")
        w.until(lambda: not at('#progress').is_hidden(), 'no preparation')
        w.page.wait_for_timeout(50)
        first, seen, edits = at('#locate').text_content(), w.run(lists), len(w.edits())
        keys.press('e')
        if start == 'before':
            w.drag(.6, .6 - 1 / 8, up=False)
            w.run('endScan({stopped:false, warnings:[]})')
            w.page.wait_for_timeout(100)
            assert w.run(lists) == seen, 'the library was read under a hand'
        else:
            w.run('window.holdList = true; endScan({stopped:false, warnings:[]})')
            w.until(lambda: w.run(lists) == seen + 1, 'the library was not read')
            w.drag(.6, .6 - 1 / 8, up=False)
            w.run('window.holdList = false; endList()')
            w.page.wait_for_timeout(100)
        pulled = at('#locate').text_content()
        assert pulled != first and len(w.edits()) == edits, (first, pulled)
        w.mouse.up()
        w.until(lambda: len(w.edits()) == edits + 1, 'the beat was not saved')
        expect(at('#saved')).to_have_text('Saved')
        expect(at('#locate')).to_have_text(pulled)
        assert w.run(lists) == seen + (1 if start == 'before' else 2)
        keys.press('Escape')
    saved = len(w.edits())

    # An update of an export also brings what a player had corrected. A hand that hasn't seen it doesn't undo it.
    at('#resume').evaluate('button => button.click()')
    w.run("say({progress:{stage:'Analysing', done:1, total:2, name:'A song'}})")
    w.until(lambda: not at('#progress').is_hidden(), 'no preparation')
    w.page.wait_for_timeout(50)
    keys.press('e')
    w.drag(.6, .6 - 1 / 8, up=False)
    w.run('''tracks[24].grid = {...tracks[24].grid, first:1.62}; tracks[24].gridEdited = true
        endScan({stopped:false, warnings:[]})''')
    w.page.wait_for_timeout(100)
    w.mouse.up()
    expect(at('#notice')).to_contain_text('corrected somewhere else')
    expect(at('#locate')).to_have_text('0:01.620')
    assert len(w.edits()) == saved, 'the correction of a player was undone'
    # Now it is on the screen, so a hand counts again.
    w.drag(.6, .6 - 1 / 8)
    expect(at('#locate')).to_have_text('0:02.120')
    assert len(w.edits()) == saved + 1
    saved += 1
    keys.press('Escape')

    # The next song begins without it. A song without beats has nothing to edit.
    at('#edit').click()
    at('#next').click()
    expect(at('#title')).to_have_text('Étude 0026')
    expect(at('#edit')).to_have_attribute('aria-pressed', 'false')
    w.drag(.6, .3)
    assert len(w.edits()) == saved
    keys.press('Escape')
    w.open(4)
    expect(at('#edit')).to_be_disabled()
    keys.press('e')
    w.drag(.6, .3)
    keys.press('ArrowRight')
    assert len(w.edits()) == saved
    expect(at('#edit')).to_have_attribute('aria-pressed', 'false')
    w.close()
    print(browser.browser_type.name, 'drags, clicks, zooms, scrolls and arrows save nothing until Edit beats is on')


def switching(browser, theme):
    """Another song: nothing of the last one stays, also when the program answers late."""
    w = Editor(browser, theme)
    w.open(24)
    at = w.at

    def fresh(title):
        expect(at('#title')).to_have_text(title)
        near(w.position(), FIRST, .0001, 'the place of the last song')
        whole, part = w.heads()
        near(whole, FIRST / SECONDS, .0001)
        near(part, HOME, .0001)
        near(w.view()[0], 0, .002)
        expect(at('#zoom')).to_have_text('1×')
        expect(at('#play')).to_have_text('Play')
        expect(at('#toPlayhead')).to_be_hidden()

    w.run('run(true)')
    at('#play').click()
    w.click(.6, '#overview')
    w.page.wait_for_timeout(200)
    w.zoom(.7, .5)
    # The answer for the old song is still on its way.
    w.run('holdFrames = true')
    w.click(.8, '#overview')
    at('#next').click()
    fresh('Étude 0026')
    w.run('letGo()')
    w.page.wait_for_timeout(300)
    fresh('Étude 0026')
    assert w.run('sources.every(one => !one.on)'), 'the old song plays on'

    # Back to the first one, which has the same number as the one that played.
    at('#play').click()
    w.click(.3, '#overview')
    w.page.wait_for_timeout(100)
    w.keys.press('Escape')
    at('#row-24 canvas').click()
    fresh('Étude 0025')
    w.page.wait_for_timeout(200)
    fresh('Étude 0025')

    # A finger is still on the waveform when the editor closes. Its end is no click on the list.
    count = len(w.asked('audio'))
    for moved in [False, True]:
        w.mouse.move(*w.point(.7))
        w.mouse.down()
        if moved:
            w.mouse.move(*w.point(.5), steps=3)
        w.keys.press('Escape')
        expect(at('#editor')).to_be_hidden()
        w.mouse.up()
        expect(at('#editor')).to_be_hidden()
        at('#row-24 canvas').click()
        fresh('Étude 0025')
    # In the list, the preview begins at the first beat.
    w.click(.6, '#overview')
    w.keys.press('Escape')
    at('#listen').click()
    w.until(lambda: len(w.asked('audio')) == count + 1, 'it does not play')
    w.until(lambda: w.asked('frames')[-3]['first'] == FIRST * RATE, lambda: w.asked('frames')[-3:])
    w.keys.press('ArrowDown')
    expect(at('#listen')).to_have_attribute('aria-label', 'Play')
    w.keys.press('ArrowUp')
    w.keys.press('Enter')
    fresh('Étude 0025')
    w.untouched()
    w.close()
    print(browser.browser_type.name, 'another song begins at its own first beat, also with a late answer or a hand that is still down')


def fitting(browser, theme):
    """Every size of the window, with the longest words."""
    w = Editor(browser, theme)
    for width, height in [(960, 560), (1200, 720), (1520, 920)]:
        w.page.set_viewport_size({'width': width, 'height': height})
        w.open(24)
        for keys in [[], ['e'], ['e', ' '], ['e', ' ']]:
            for key in keys:
                w.keys.press(key)
            check_layout(w.page)
            overlap = w.run("""() => { const [a, b] = ['#seekHint', '#edit'].map(it => document.querySelector(it).getBoundingClientRect())
                const left = document.querySelector('.readout').getBoundingClientRect()
                return a.right > b.left + 1 || a.left < left.right - 1 }""")
            assert not overlap, ('words lie on each other', width, w.at('#seekHint').text_content())
        near(w.heads()[1], HOME, .002)
        w.shot(f'{theme}-{width}')
        w.keys.press('Escape')
        if w.at('#editor').is_visible():
            w.keys.press('Escape')
    w.close()
    # The canvas of a very large window stays small enough for a graphics chip.
    w = Editor(browser, theme, 2560, 1400, 2)
    w.open(24)
    size = "document.querySelector('#wave canvas').width"
    assert 2 * w.box()['width'] < w.run(size) <= 8194, w.run(size)
    w.drag(.9, .1)
    w.drag(.1, .9)
    near(w.heads()[1], HOME, .001)
    assert min(abs(bar - HOME * w.box()['width']) for bar in w.run('bars()')) <= 1.5
    w.close()
    print(browser.browser_type.name, 'every size of the window')


if __name__ == '__main__':
    with sync_playwright() as pw:
        for engine, theme in [(pw.webkit, 'light'), (pw.chromium, 'dark')]:
            if len(sys.argv) > 1 and engine.name != sys.argv[1]:
                continue
            browser = engine.launch(executable_path=os.getenv('DECKS_CHROMIUM') if engine == pw.chromium else None)
            for check in [listening, zooming, correcting, switching, fitting]:
                if check.__name__ in sys.argv[2:] or not sys.argv[2:]:
                    check(browser, theme)
            browser.close()
