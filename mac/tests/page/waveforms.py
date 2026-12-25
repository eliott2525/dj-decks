"""The big waveform of each deck and the whole song: they move with the music and under the hand.

    python tests/page/waveforms.py                 the tests
    python tests/page/waveforms.py speed 60        what the pictures cost, for 60 seconds, on a sharp screen
"""
import os
import sys
from hand import MAC, begin, deck, load, opens, picture, run, until, work

BEAT = .5
# In every test: what each picture shows, and where the music of the pretend program really is.
METER = """
window.log = []
window.truth = d => {
  let p = d.position + d.speed * (performance.now() - d.at) / 1000
  if (d.loop && d.position < d.loop.end && p >= d.loop.end) p = d.loop.start + (p - d.loop.start) % (d.loop.end - d.loop.start)
  return Math.min(p, d.seconds)
}
window.press = (press, value, deck = 0) => app.press(deck, press, value)
window.wait = ms => new Promise(done => setTimeout(done, ms))
app.on('frame', () => {
  if (!window.logging) return
  log.push({ at: document.timeline.currentTime, shown: [0, 1].map(waves.shown), true: pretend.desk.decks.map(d => d && truth(d)) })
})
// The lines of the beats in the window, as places in it. A song without a waveform has nothing else in its middle row.
window.lines = deck => {
  const big = document.querySelectorAll('.big')[deck], home = big.getBoundingClientRect(), found = []
  for (const canvas of big.querySelectorAll('.sheet:not([hidden]) canvas:not([hidden])')) {
    const box = canvas.getBoundingClientRect(), row = canvas.getContext('2d').getImageData(0, canvas.height >> 1, canvas.width, 1).data
    // The first and last pixel are also in the pieces beside it.
    for (let x = 1; x < canvas.width - 1; x++) {
      if (row[4 * x] < 60 || row[4 * x - 4] >= 60) continue
      const at = box.left - home.left + x * box.width / canvas.width
      if (at >= 0 && at <= home.width) found.push(at)
    }
  }
  return found.sort((a, b) => a - b)
}
"""
few = opens(songs=40)


def song(page, n, id, at=None, first=.5, bpm=60 / BEAT, **more):
    """Loads a song that is as the test wants it."""
    if not page.evaluate('!!window.log'):
        page.evaluate(f'() => {{ {METER} }}')
    grid = {'first': first, 'bpm': bpm, 'bar': True} if bpm else None
    page.evaluate("""async ([deck, id, at, more]) => {
      Object.assign(pretend.tracks[id], more)
      await app.refresh()
      await app.load(deck, String(id))
      if (at !== null) await press('seek', at, deck)
      await wait(100)
    }""", [n, id, at, {'grid': grid, 'seconds': 200, **more}])
    until(page, f'app.waves.get("{id}")')


def play(page, *decks):
    for n in decks:
        page.evaluate('n => press("play", undefined, n)', n)
    page.wait_for_timeout(300)


def shown(page, n=0):
    return page.evaluate('n => waves.shown(n)', n)


def off(page, n=0):
    """How far the picture is from the music, in seconds."""
    return page.evaluate('n => Math.abs(waves.shown(n) - truth(pretend.desk.decks[n]))', n)


def presses(page):
    """What the hand has asked the decks for since the last time."""
    return page.evaluate("pretend.asks.splice(0).filter(([op]) => op === 'mixPress').map(([, a]) => [a.press, a.value])")


def record(page, ms, act='() => {}'):
    """All pictures while something happens."""
    return page.evaluate("""async ms => {
      const act = %s
      log.length = 0
      window.logging = true
      const done = act()
      await wait(ms)
      await done
      window.logging = false
      return log
    }""" % act, ms)


def goes_on(pictures, name, back=()):
    """The picture never goes back, but for the lap of a loop or a jump of one of these lengths. And each step
    is as long as the time that has passed."""
    worst = 0
    for a, b in zip(pictures, pictures[1:]):
        step, time = b['shown'][0] - a['shown'][0], (b['at'] - a['at']) / 1000
        if step < -.0001:
            assert any(abs(step + long - time) < .05 for long in back), f'{name}: back by {-step * 1000:.1f} ms in a picture of {time * 1000:.1f} ms'
        elif step < .3:
            worst = max(worst, abs(step - time) * 1000)
    assert len(pictures) > 10
    print(f'        {name}: {len(pictures)} pictures, the most uneven step is off by {worst:.1f} ms')
    # Half a picture can be seen.
    assert worst < 8, name


def big(page, name='a'):
    """The middle of the big waveform, and how many pixels a second has."""
    box = page.locator('.big.' + name).bounding_box()
    return box['x'] + box['width'] / 2, box['y'] + box['height'] * .4, box['width'] / 7.6


def test_a_click_in_the_whole_song_goes_there(page):
    load(page, 0, 1)
    box = page.locator('.whole.a').bounding_box()
    page.mouse.click(box['x'] + box['width'] / 2, box['y'] + box['height'] / 2)
    until(page, 'Math.abs(app.place(0) / app.decks[0].seconds - .5) < .02')


def test_both_decks_are_drawn_in_time(page):
    for n in [0, 1]:
        load(page, n, n + 1)
        page.evaluate('n => app.press(n, "play")', n)
    until(page, 'app.moving(0) && app.moving(1) && app.waves.get("1") && app.waves.get("2")')
    pictures, mean, slowest = work(page)
    print(f'        {pictures:.0f} pictures in a second, {mean:.1f} ms each, 99% within {slowest:.1f} ms')
    picture(page, 'both')
    # At 60 pictures a second there are 16.7 ms for each, and the browser needs a part of them.
    assert mean < 8, (mean, slowest)
    assert deck(page, 0)['state'] == deck(page, 1)['state'] == 'playing'


@few
def test_equal_tempos_have_equal_distances(page):
    for n, bpm, tempo in [(0, 120, .05), (1, 126, 0)]:
        song(page, n, 30 + n, 30, first=.3 + n / 10, bpm=bpm, waiting='analysis')
        page.evaluate('([n, tempo]) => press("tempo", tempo, n)', [n, tempo])
    page.wait_for_timeout(700)
    gaps = []
    for zoom in range(3):
        if zoom:
            page.get_by_role('button', name='Zoom in').click()
            page.wait_for_timeout(900)
        for n in (0, 1):
            found = page.evaluate('n => lines(n)', n)
            assert len(found) > 3, found
            gaps.append((found[-1] - found[0]) / (len(found) - 1))
            assert max(abs(b - a - gaps[-1]) for a, b in zip(found, found[1:])) < 1.6, (gaps[-1], found)
        assert abs(gaps[-1] - gaps[-2]) < .4, gaps
    assert 1.95 < gaps[2] / gaps[0] < 2.05, gaps
    print('        pixels between two beats, deck A and deck B:', ', '.join(f'{a:.1f} {b:.1f}' for a, b in zip(gaps[::2], gaps[1::2])))


@few
def test_a_paused_song_goes_with_the_hand(page):
    song(page, 0, 0, 30)
    x, y, second = big(page)
    start, mouse = shown(page), page.mouse
    presses(page)
    mouse.move(x, y)
    mouse.down()
    mouse.move(x - 5, y)
    mouse.move(x - 5 - 1.1 * second, y)
    page.wait_for_timeout(80)
    assert abs(shown(page) - start - 1.1) < .02, 'the song must go with the hand'
    assert not presses(page), 'the program has nothing to do yet'
    mouse.up()
    page.wait_for_timeout(500)
    [[press, value]] = presses(page)
    assert press == 'seek' and abs(value - start - 1.1) < .02
    # The real program goes to the nearest beat. The pretend one goes exactly there.
    assert off(page) < .002

    here = shown(page)
    mouse.click(x + 2 * second, y)
    page.wait_for_timeout(700)
    [[press, value]] = presses(page)
    assert press == 'seek' and abs(value - here - 2) < .02 and off(page) < .002

    # Escape, and nothing has happened.
    here = shown(page)
    mouse.move(x, y)
    mouse.down()
    mouse.move(x - 50, y)
    mouse.move(x - 200, y)
    page.wait_for_timeout(80)
    assert shown(page) > here + .5
    page.keyboard.press('Escape')
    mouse.up()
    page.wait_for_timeout(500)
    assert abs(shown(page) - here) < .002 and not presses(page)


@few
def test_a_playing_song_waits_under_the_hand_and_stays_in_time(page):
    song(page, 0, 0, 30)
    play(page, 0)
    x, y, second = big(page)
    mouse = page.mouse
    presses(page)
    mouse.move(x, y)
    mouse.down()
    mouse.move(x - 5, y)
    mouse.move(x - 5 - 1.5 * second, y)
    page.wait_for_timeout(80)
    held = shown(page)
    page.wait_for_timeout(300)
    assert abs(shown(page) - held) < .001, 'the song must stand still under the hand'
    before = page.evaluate('truth(pretend.desk.decks[0])')
    mouse.up()
    page.wait_for_timeout(700)
    [[press, count]] = presses(page)
    assert press == 'jump' and count == round(count) and abs(count * BEAT - (held - before)) < BEAT * .8, (count, held - before)
    assert off(page) < .03

    # A click with a loop on: the loop ends.
    page.evaluate('press("loop", 4)')
    page.wait_for_timeout(200)
    presses(page)
    mouse.click(x + 1.6 * second, y)
    page.wait_for_timeout(700)
    done = presses(page)
    assert [press for press, _ in done] == ['loopExit', 'jump'] and done[1][1] == round(done[1][1]), done
    assert off(page) < .03


@few
def test_the_whole_song_under_the_hand(page):
    song(page, 0, 0, 30)
    play(page, 0)
    presses(page)
    box, mouse = page.locator('.whole.a').bounding_box(), page.mouse
    mouse.move(box['x'] + box['width'] * .5, box['y'] + 10)
    mouse.down()
    mouse.move(box['x'] + box['width'] * .75, box['y'] + 10)
    page.wait_for_timeout(80)
    assert abs(shown(page) - 150) < .5 and not presses(page), 'the picture shows it, and the music waits for the end'
    mouse.up()
    page.wait_for_timeout(700)
    [[press, value]] = presses(page)
    assert press == 'seek' and abs(value - 150) < .5 and off(page) < .03, (press, value, off(page))

    # A place that isn't decoded yet.
    page.evaluate('pretend.desk.decks[0].decoded = 160')
    page.wait_for_timeout(200)
    seen = "getComputedStyle(document.querySelector('.whole.a b')).visibility"
    assert page.evaluate(seen) == 'visible'
    picture(page, 'decoding')
    mouse.click(box['x'] + box['width'] * .95, box['y'] + 10)
    page.wait_for_timeout(400)
    assert not presses(page) and 'still loading' in page.locator('#say').text_content() and off(page) < .03
    page.evaluate('pretend.desk.decks[0].decoded = 200')
    page.wait_for_timeout(200)
    assert page.evaluate(seen) == 'hidden'


@few
def test_fingers_and_keys(page):
    song(page, 0, 0, 30)
    x, y, second = big(page)
    # Two fingers to the side, and one message when they rest.
    here = shown(page)
    presses(page)
    page.mouse.move(x, y)
    for _ in range(8):
        page.mouse.wheel(20, 0)
        page.wait_for_timeout(15)
    page.wait_for_timeout(500)
    [[press, value]] = presses(page)
    assert press == 'seek' and abs(value - here - 160 / second) < .02, (value - here, 160 / second)

    # Up and down zooms at both decks together, and so does a pinch.
    part = 'document.querySelector(".whole.a s").getBoundingClientRect().width'
    wide = page.evaluate(part)
    page.mouse.wheel(0, 60)
    page.wait_for_timeout(100)
    assert page.evaluate(part) > wide * 1.15
    page.evaluate("""() => { for (const [name, scale] of [['gesturestart', 1], ['gesturechange', 2], ['gestureend', 2]]) {
      document.querySelector('.big.b').dispatchEvent(Object.assign(new Event(name, { cancelable: true }), { scale })) } }""")
    page.wait_for_timeout(100)
    assert page.evaluate(part) < wide * .75

    whole = page.locator('.whole.a')
    whole.focus()
    for key in ['ArrowRight', 'PageDown', 'Home']:
        page.keyboard.press(key)
    assert presses(page) == [['jump', 4], ['jump', -32], ['seek', 0]]
    page.wait_for_timeout(300)
    assert whole.get_attribute('aria-label') == 'Place in the song, deck A'
    assert whole.get_attribute('aria-valuetext') == '0:00 of 3:20'
    empty = page.locator('.whole.b')
    assert [empty.get_attribute(name) for name in ('aria-disabled', 'tabindex')] == ['true', '-1']

    # The song in the hand is taken off the deck.
    page.mouse.move(x, y)
    page.mouse.down()
    page.mouse.move(x - 60, y)
    song(page, 0, 1)
    # Far enough for some beats, or the hand would ask for nothing anyway.
    page.mouse.move(x - 60 - 2 * second, y)
    page.wait_for_timeout(80)
    assert off(page) < .002, 'the new song must not go with the old hand'
    page.mouse.up()
    page.wait_for_timeout(300)
    assert not presses(page) and off(page) < .002


def steady(page, slow):
    song(page, 0, 0, 30)
    song(page, 1, 1, 30)
    page.evaluate('slow => { pretend.slow = slow }', slow)
    play(page, 0, 1)
    page.wait_for_timeout(700)
    goes_on(record(page, 2000), 'playing')
    # The way of the message is the same for both decks, so they stay together.
    apart = [(p['shown'][0] - p['shown'][1]) - (p['true'][0] - p['true'][1]) for p in record(page, 400)]
    assert max(map(abs, apart)) < .005, f'the decks are {max(map(abs, apart)) * 1000:.1f} ms apart'
    goes_on(record(page, 1200, 'async () => { for (let n = 0; n <= 20; n++) { await press("tempo", n / 400); await wait(20) } }'), 'tempo')
    page.evaluate('press("tempo", 0)')
    page.evaluate('press("loop", 2)')
    goes_on(record(page, 3200), 'loop', back=[2 * BEAT])
    # A loop that gets shorter in its second half. The real engine goes back by a lap then.
    halved = record(page, 2800, """async () => {
      const d = pretend.desk.decks[0], half = (d.loop.end - d.loop.start) / 2
      while ((truth(d) - d.loop.start) % (2 * half) < half * 1.3) await wait(3)
      pretend.answers.mixState()
      d.position -= half
      d.loop = { start: d.loop.start, end: d.loop.start + half, beats: 1 }
    }""")
    goes_on(halved, 'halved loop', back=[BEAT])
    loop = deck(page, 0)['loop']
    outside = [p['shown'][0] for p in halved[len(halved) // 2:] if not loop['start'] - .02 <= p['shown'][0] <= loop['end'] + .02]
    assert not outside, f'the picture left the loop {loop}: {outside[:3]}'
    page.evaluate('press("loopExit")')
    page.wait_for_timeout(300)
    goes_on(record(page, 1200, 'async () => { await press("jump", 4); await wait(300); await press("jump", -4) }'), 'jump', back=[4 * BEAT])
    # A stop: the picture may come to rest, and then it is exact.
    page.evaluate('press("play")')
    page.wait_for_timeout(500 + 2 * slow)
    assert off(page) < .001


@few
def test_the_picture_never_goes_back(page):
    steady(page, 0)


@few
def test_the_picture_never_goes_back_with_late_answers(page):
    steady(page, 80)


@few
def test_uncertain_answers_dont_shake_the_picture(page):
    """Each answer is wrong by up to 50 ms, much more than the clock of the sound ever is."""
    song(page, 0, 0, 30)
    page.evaluate("""() => {
      const { mixState } = pretend.answers
      pretend.answers.mixState = () => {
        const answer = structuredClone(mixState())
        for (const d of answer.decks) if (d?.speed) d.position += Math.random() / 10 - .05
        return answer
      }
    }""")
    play(page, 0)
    goes_on(record(page, 3000), 'uncertain')
    assert off(page) < .05


@few
def test_no_gaps_after_a_zoom_or_a_jump(page):
    """How much of the big waveforms has no piece, in each picture after a click on a zoom button, or a jump far away."""
    # In their middle, because before a song and after it there is nothing to draw.
    song(page, 0, 0, 5400, bpm=126, seconds=10800)
    song(page, 1, 1, 113, bpm=126, seconds=227)
    play(page, 0, 1)
    page.wait_for_timeout(700)
    for button, name in [(0, 'out')] * 4 + [(1, 'in')] * 4 + [(2, 'whole song'), (2, 'beats'), (None, 'jump')]:
        bare = page.evaluate("""async button => {
          const seen = []
          let on = true
          const look = () => {
            if (!on) return
            seen.push(Math.max(...[...document.querySelectorAll('.big')].map(big => {
              const home = big.getBoundingClientRect(), parts = big.querySelectorAll('.sheet:not([hidden]) canvas:not([hidden])')
              let to = home.left, gap = 0
              for (const { left, right } of [...parts].map(part => part.getBoundingClientRect()).sort((a, b) => a.left - b.left)) {
                gap += Math.max(0, Math.min(left, home.right) - to)
                to = Math.max(to, Math.min(right, home.right))
              }
              return (gap + home.right - to) / home.width
            })))
            requestAnimationFrame(look)
          }
          requestAnimationFrame(look)
          if (button === null) await press('seek', 3000)
          else document.querySelectorAll('.zoom button')[button].click()
          await wait(900)
          on = false
          return seen
        }""", button)
        gaps = [part for part in bare if part > .002]
        print(f'        {name}: {len(bare)} pictures, {len(gaps)} with a gap, at most {max(bare) * 100:.0f}% of the width')
        # There, everything is new: two pieces for each picture.
        assert (len(gaps) <= 3 if button is None else len(gaps) <= 1 and max(bare) < .2) and bare[-1] < .002, (name, [round(part, 2) for part in bare[:12]])


@few
def test_a_loop_that_runs_for_long(page):
    """Small loops, so that many answers come near an end."""
    song(page, 0, 0, 30)
    play(page, 0)
    page.evaluate('press("loop", .5)')
    page.wait_for_timeout(200)
    loop = deck(page, 0)['loop']
    pictures = record(page, 12000)
    outside = [round(p['shown'][0] - loop['end'], 3) for p in pictures if not loop['start'] - .02 <= p['shown'][0] <= loop['end'] + .02]
    assert not outside, f'{len(outside)} of {len(pictures)} pictures are outside of the loop: {outside[:5]}'


@few
def test_songs_without_waveform_or_beats_very_short_and_very_long(page):
    song(page, 0, 7, waiting='analysis', bpm=None)
    assert 'play it already' in page.locator('.big.a p').text_content()
    song(page, 0, 9, 1, first=.1, seconds=2.5)
    song(page, 1, 10, 5000, first=.1, bpm=128, seconds=3 * 3600)
    pieces = 'document.querySelectorAll(".big.b .sheet:not([hidden]) canvas:not([hidden])").length'
    until(page, pieces + ' >= 3')
    # Also far in a very long song, the picture is where the music is.
    play(page, 1)
    assert off(page, 1) < .03
    for button in (2, 2, 0, 0, 1):
        page.locator('.zoom button').nth(button).click()
        page.wait_for_timeout(300)
    for view in ('one', 'music', 'two'):
        page.evaluate('view => app.show(view)', view)
        page.wait_for_timeout(200)
    play(page, 0)
    page.wait_for_timeout(1900)
    assert abs(shown(page) - 2.5) < .001, 'the end of a short song'
    # No beats: the hand goes exactly there.
    song(page, 0, 3, 20, bpm=None)
    play(page, 0)
    presses(page)
    x, y, second = big(page)
    page.mouse.click(x + second, y)
    page.wait_for_timeout(500)
    [[press, _]] = presses(page)
    assert press == 'seek' and off(page) < .03


@few
def test_three_hours_still_show_where_the_music_is_empty(page):
    # A kick twice a second in the first half, and one in five seconds in the second. All are equally loud.
    tall = page.evaluate("""() => {
      const seconds = 10800, data = new Uint8Array(seconds * 600), canvas = document.createElement('canvas')
      for (let i = 0; i < seconds * 150; i++) {
        const since = i % (i < seconds * 75 ? 75 : 750)
        data[4 * i + 1] = 250 * Math.exp(-since / 25)
      }
      canvas.width = 514
      canvas.height = 200
      const ctx = canvas.getContext('2d'), inks = { bg: '#000', low: '#fff', mid: '#fff', high: '#fff' }
      waves.piece(ctx, { from: 0, pace: 514 / seconds, way: 1, scale: 2, wave: { rate: 150, data }, grid: null, loop: null, seconds, inks })
      return [128, 385].map(x => {
        const column = ctx.getImageData(x, 0, 1, 200).data
        let white = 0
        for (let y = 0; y < 200; y++) white += column[4 * y] > 127
        return white
      })
    }""")
    assert tall[0] > 100 and tall[1] < .7 * tall[0], tall


def test_the_bars_of_many_songs(page):
    """The list draws these for each row. All of them are there before the next picture, also when they were asked twice."""
    song(page, 0, 0)
    drawn = page.evaluate("""async () => {
      const wave = app.waves.get('0'), box = document.createElement('div')
      document.body.append(box)
      const all = Array.from({ length: 200 }, () => {
        const canvas = document.createElement('canvas')
        canvas.style.cssText = 'width:370px;height:28px;--bar:#bcbcc2'
        box.append(canvas)
        return canvas
      })
      const own = all.map(() => ({ rate: 150, data: wave.data.slice() })), began = performance.now()
      all.forEach((canvas, n) => { waves.bars(canvas, own[0]); waves.bars(canvas, n % 2 ? own[n] : null) })
      await null
      const took = performance.now() - began
      const some = canvas => canvas.getContext('2d').getImageData(0, 0, canvas.width, canvas.height).data.some(x => x)
      const right = all.every((canvas, n) => canvas.width === Math.round(370 * devicePixelRatio) && some(canvas) === !!(n % 2))
      box.remove()
      return { right, took }
    }""")
    print(f"        the bars of 100 songs in {drawn['took']:.1f} ms")
    assert drawn['right']


# Both decks play, a deck gets another song every four seconds, and the zoom goes near, far and back.
SPEED = """async seconds => {
  // The pretend program makes its waveforms in the page. The real one has them ready.
  const { wave } = pretend.answers, ready = new Map(), costs = []
  for (let n = 20; n < 40; n++) ready.set(String(n), wave({ id: n }))
  pretend.answers.wave = ask => ready.get(ask.id) ?? wave(ask)
  let now = ''
  const tell = app.tell
  app.tell = (what, detail) => {
    const began = performance.now()
    tell(what, detail)
    if (what === 'frame') costs.push([document.timeline.currentTime, performance.now() - began, now])
  }
  await wait(500)
  costs.length = 0
  const end = performance.now() + seconds * 1000, buttons = document.querySelectorAll('.zoom button')
  for (let n = 0; performance.now() < end; n++) {
    now = 'playing'
    await wait(700)
    now = 'zoom'
    for (const button of [1, 0, 2, 2]) {
      buttons[button].click()
      await wait(500)
    }
    now = 'another song'
    await press('play', undefined, 1)
    await app.load(1, String(20 + n % 20))
    await press('play', undefined, 1)
    await wait(1000)
  }
  app.tell = tell
  const sorted = list => list.sort((a, b) => a - b), at = (list, part) => list[Math.floor(part * (list.length - 1))]
  const steps = costs.slice(1).map(([time, , what], i) => [time - costs[i][0], what]), long = sorted(steps.map(([step]) => step))
  const took = sorted(costs.map(([, cost]) => cost)), usual = at(long, .5), late = {}
  for (const [step, what] of steps) if (step > usual * 1.5) late[what] = (late[what] ?? 0) + 1
  // What the browser does later is only done for sure when a pixel is read back.
  const canvas = document.createElement('canvas'), song = app.waves.get('0')
  canvas.width = 514
  canvas.height = 208
  const ctx = canvas.getContext('2d', { alpha: false }), inks = { bg: '#1d1d1f', low: '#57575d', mid: '#9d9da4', high: '#fff' }
  const draw = n => waves.piece(ctx, { from: 60 * 270 + 512 * n, pace: 270, way: 1, scale: 2, wave: song, grid: null, loop: null, seconds: 400, inks })
  draw(0)
  ctx.getImageData(0, 0, 1, 1)
  const began = performance.now()
  for (let n = 1; n <= 40; n++) draw(n)
  ctx.getImageData(0, 0, 1, 1)
  return { pictures: costs.length, usual, longest: at(long, 1), late, took: at(took, .5), most: at(took, .99), worst: at(took, 1),
    piece: (performance.now() - began) / 40 }
}"""


def speed(kind, folder, seconds):
    browser = begin(kind)
    if not browser:
        return print(f'NOT TRIED in {kind.name}: it isn\'t installed here.')
    page = browser.new_page(viewport={'width': 1440, 'height': 900}, device_scale_factor=2)
    page.goto((folder / 'index.html').as_uri())
    until(page, 'app.ready && app.state')
    for n in (0, 1):
        song(page, n, n, 30, seconds=400)
    play(page, 0, 1)
    r = page.evaluate(SPEED, seconds)
    browser.close()
    late = ', '.join(f'{count} in {what}' for what, count in r['late'].items()) or 'none'
    print(f"{kind.name}: {r['pictures']} pictures in {seconds} s, one every {r['usual']:.1f} ms, the longest {r['longest']:.1f} ms. Late: {late}.\n"
          f"  All scripts of the window for one picture: {r['took']:.2f} ms, 1 in 100 over {r['most']:.2f}, at most {r['worst']:.1f}.\n"
          f"  One piece of a big waveform: {r['piece']:.2f} ms, and {os.getloadavg()[0]:.1f} programs at work beside it.", flush=True)


if __name__ == '__main__':
    if sys.argv[1:2] == ['speed']:
        from pathlib import Path
        from playwright.sync_api import sync_playwright
        import subprocess
        import tempfile
        with tempfile.TemporaryDirectory() as folder, sync_playwright() as playwright:
            subprocess.run(['bash', MAC / 'tests/try.sh', folder], check=True, stdout=subprocess.DEVNULL)
            for name in os.getenv('BROWSERS', 'chromium,webkit').split(','):
                speed(getattr(playwright, name), Path(folder), int((sys.argv[2:] or [60])[0]))
    else:
        run(globals())
