'use strict'

// The big waveform of each deck, which moves under the hand and with the music, and the whole song above it.
//
// A big waveform is a row of drawn pieces that slides under the playhead. The music only moves the row, so a picture
// costs next to nothing. A piece is drawn when it comes near, or when something on it has changed, one or two for each
// picture. A zoom stretches the row, while a second one is drawn as it will be at the end.
app.part('scroll', () => {
  const { now, clamp } = app
  // The seconds of music in the window, at the speed that is heard: at the start, and at least.
  const NEAR = 7.6, LEAST = 1.2
  // Where the playhead stands, as a part of the width.
  const HEAD = .5
  // Up to so many seconds, equal tempos have equal distances. From twice as many on, a whole song never gets smaller
  // than the window, and the playhead begins to move instead of the song.
  const EVEN = 30
  // The width of a piece in pixels of the screen.
  const PIECE = 512
  // Up to so many seconds, a difference is a late message. More is a jump.
  const SMALL = .12
  // So long, in seconds, the picture takes to go to its place: with the music, and after a hand or a stop.
  const DRIFT = .25, GLIDE = .05
  const calm = matchMedia('(prefers-reduced-motion: reduce)')

  let zoom = NEAR, goal = NEAR, all = false
  // {deck, place, kind, pointer, ...}: what the hand holds, or null.
  let hand = null
  let inks = null

  // The one in each view that counts.
  const shownDecks = () => app.view === 'one' ? [0] : [0, 1]
  const longest = () => Math.max(60, ...shownDecks().map(deck => {
    const on = app.decks[deck]
    return on ? on.seconds / (1 + on.tempo) : 0
  }))

  /* ---------- the clock of the pictures ---------- */

  // Pictures come at even steps, but the clock that a page can read is late by a different bit each time, and WebKit
  // rounds it. So count in steps, and let the clock only lead slowly.
  const steps = []
  let seen = 0, time = 0
  function tick() {
    const at = document.timeline?.currentTime ?? now(), step = at - seen
    seen = at
    // After a long pause, begin again. It counts as a quarter of a second, or a zoom would never end on a slow computer.
    if (!(step > 0 && step < 250)) {
      time = at
      return step > 0 ? .25 : 0
    }
    steps.push(step)
    if (steps.length > 9) steps.shift()
    const usual = [...steps].sort((a, b) => a - b)[steps.length >> 1]
    const guess = time + Math.max(1, Math.round(step / usual)) * usual, before = time
    time = Math.abs(at - guess) > usual ? at : guess + (at - guess) * .1
    return Math.max(0, time - before) / 1000
  }

  /* ---------- a row of pieces ---------- */

  function makeRow(parent) {
    const sheet = app.element('<div class="sheet" hidden></div>', parent)
    const free = [], pieces = new Map()
    // `pace` is how many pixels of the screen a second had when it was drawn. Piece `zero` stands at the left end.
    const row = { sheet, pace: 0, high: 0, whole: false, begin, draw, slide, hide }
    let zero = 0, high = 0, scale = 1, x = '', most = 0, shift = 0
    // The piece that has this pixel of the song in it.
    const pieceAt = pixel => Math.floor((pixel - shift) / PIECE)

    // One piece has `middle` in its middle. After a long zoom out, it fills the whole window for a moment.
    function begin(pace, height, density, width, middle) {
      hide()
      if (height !== high || density !== scale) {
        for (const canvas of free.splice(0)) canvas.remove()
        high = height
        scale = density
      }
      shift = Math.round(middle - PIECE / 2)
      row.pace = pace
      row.high = height
      // Twice what the window shows, so that a loop finds its beginning again.
      most = Math.ceil(2 * width / PIECE) + 4
    }

    function hide() {
      for (const { canvas } of pieces.values()) {
        canvas.hidden = true
        free.push(canvas)
      }
      pieces.clear()
      sheet.hidden = true
      row.whole = false
    }

    // Each piece is a pixel wider on both sides than its place. Between two pixels, the seams would shine through.
    const put = (canvas, n) => { canvas.style.left = ((n - zero) * PIECE - 1) / scale + 'px' }

    function take(n, first, last) {
      const old = pieces.get(n)
      if (old) return old
      if (pieces.size >= most) {
        // The one that wasn't seen for the longest time.
        for (const [key, piece] of pieces) {
          if (key >= first && key <= last) continue
          pieces.delete(key)
          free.push(piece.canvas)
          break
        }
      }
      let canvas = free.pop()
      if (!canvas) {
        canvas = document.createElement('canvas')
        canvas.width = PIECE + 2
        canvas.height = high
        canvas.style.width = (PIECE + 2) / scale + 'px'
        sheet.append(canvas)
      }
      const piece = { canvas, ctx: canvas.getContext('2d', { alpha: false }), look: '' }
      pieces.set(n, piece)
      put(canvas, n)
      return piece
    }

    // Draws what is missing between two pixels of the song, from the middle of the window outwards, and then one more
    // piece on each side. `seen` is what the window shows now, which is something else during a zoom. For one
    // picture it draws one piece, or two when the window has a gap and nothing lies `behind` it. More than that makes the
    // picture late. `look(from, to)` names what a piece shows.
    function draw([from, to], seen, behind, look, paint) {
      const first = pieceAt(from), last = pieceAt(to), middle = ((seen[0] + seen[1]) / 2 - shift) / PIECE - .5
      if (Math.abs(first - zero) > 64) {
        zero = first
        for (const [n, { canvas }] of pieces) put(canvas, n)
      }
      const wanted = Array.from({ length: last - first + 1 }, (_, i) => first + i)
        .sort((a, b) => Math.abs(a - middle) - Math.abs(b - middle))
      const covers = () => {
        for (let n = pieceAt(seen[0]); n <= pieceAt(seen[1]); n++) if (!pieces.has(n)) return false
        return true
      }
      const atOnce = behind || covers() ? 1 : 2
      let made = 0
      for (const n of [...wanted, last + 1, first - 1]) {
        const ahead = n > last || n < first, before = pieces.get(n), left = n * PIECE + shift - 1
        const want = look(left, left + PIECE + 2)
        if (before && !ahead) {
          // It was seen just now, so it goes last.
          pieces.delete(n)
          pieces.set(n, before)
        }
        if (before?.look === want) continue
        if (made && (ahead || made >= atOnce)) continue
        const piece = take(n, first, last)
        paint(piece.ctx, left)
        piece.look = want
        piece.canvas.hidden = false
        made++
      }
      row.whole = covers()
      sheet.hidden = false
    }

    // Brings pixel `from` of the song to the left edge. `stretch` is how much wider a second is now than when it was drawn.
    function slide(from, stretch) {
      const next = `translate3d(${((zero * PIECE + shift - from) * stretch / scale).toFixed(3)}px,0,0) scaleX(${stretch.toFixed(6)})`
      if (next !== x) sheet.style.transform = x = next
    }

    return row
  }

  /* ---------- a deck ---------- */

  const sides = [0, 1].map(deck => {
    const name = 'AB'[deck]
    const whole = app.piece('whole', deck, '<canvas aria-hidden="true"></canvas><b></b><i></i><s hidden></s><u hidden></u>')
    const big = app.piece('big', deck, '<em hidden><i>Cue</i></em><u hidden></u><p hidden></p>')
    const [picture, unread, gone, part, spot] = whole.children
    const [cue, head, words] = big.children
    // The row in front, and the one from before a zoom.
    let row = null, old = null
    for (const [key, value] of Object.entries({ role: 'slider', tabindex: -1, 'aria-disabled': true, 'aria-label': `Place in the song, deck ${name}`, 'aria-valuemin': 0 })) whole.setAttribute(key, value)
    big.setAttribute('role', 'img')
    big.setAttribute('aria-label', `Waveform, deck ${name}`)

    // The sizes, read once and not for each picture.
    const size = { w: 0, h: 0, long: 0 }
    new ResizeObserver(() => {
      size.w = big.clientWidth
      size.h = big.clientHeight
      size.long = whole.clientWidth
      drawn = ''
    }).observe(big)
    new ResizeObserver(() => { size.long = whole.clientWidth; drawn = '' }).observe(whole)

    // `live` is where the music is, `lag` how far the picture is from it, and `shown` what is under the playhead.
    let live = 0, lag = 0, shown = 0
    // After a hand, until the program has done it: how far the music will go, and how long the picture believes in it.
    let landing = null
    let song = '', drawn = '', scale = 1, still = 0, pace = 0, tempo = 0, away = false, start = 0
    const styles = new Map()

    function put(element, name, value) {
      const known = styles.get(element) ?? {}
      if (known[name] === value) return
      styles.set(element, { ...known, [name]: value })
      element.style[name] = value
    }
    // The row goes between two pixels while it moves. What stands on it does too, and is sharp when all stands still.
    const at = (element, x, moving) => put(element, 'transform',
      `translate3d(${moving ? x.toFixed(2) : Math.round(x * scale) / scale}px,0,0)`)

    function another(on) {
      song = on?.id ?? ''
      landing = null
      lag = still = 0
      away = false
      drawn = ''
      if (on) {
        live = shown = app.place(deck, time)
        tempo = on.tempo
      }
      if (hand?.deck === deck) drop()
      row?.hide()
      old?.hide()
    }

    // Where the picture is now. `dt` is the time since the last one.
    function follow(on, dt) {
      const { loop } = on, long = loop ? loop.end - loop.start : 0
      let p = app.place(deck, time)
      // The program says that the music is in the loop, so the picture is too.
      if (loop && on.position < loop.end && p >= loop.end) p = loop.start + (p - loop.start) % long
      let off = p - live - (p === live ? 0 : on.speed * dt)
      if (loop && Math.abs(off) > long / 2) off -= Math.round(off / long) * long
      live = p
      const way = landing?.way ?? 0
      if (landing && (Math.abs(off) > (on.speed ? SMALL : .0005) || time > landing.until)) {
        // It is there, or it won't come any more. Then the picture goes back.
        landing = null
        off -= way
      }
      const base = live + (landing ? way : 0)
      if (hand?.deck === deck && hand.moved) lag = hand.place - base
      else {
        const span = size.w / (pace || 1)
        lag = Math.abs(off) < (away ? span / 2 : SMALL) ? lag - off : 0
        lag *= Math.exp(-dt / (on.speed && !away && Math.abs(lag) < SMALL ? DRIFT : GLIDE))
        if (Math.abs(lag) < .001) away = false
        if (calm.matches || Math.abs(lag) > span / 2 || Math.abs(lag) * pace < .1) lag = 0
      }
      shown = clamp(base + lag, 0, on.seconds)
    }

    // How many seconds fit into the window, and the one at its left edge.
    function view(on, zoom) {
      const want = zoom * (1 + tempo), top = on.seconds / (1 + tempo)
      const near = clamp(Math.log(zoom / EVEN) / Math.LN2, 0, 1)
      const span = want * Math.pow(Math.min(want, on.seconds) / want, near)
      const full = Math.max(2 * EVEN, top), from = Math.min(2 * EVEN, full / 1.5)
      const far = clamp(Math.log(zoom / from) / Math.log(full / from), 0, 1)
      return { span, far, start: (shown - span * HEAD) * (1 - far) + (on.seconds - span) * shown / (on.seconds || 1) * far }
    }

    function paint(dt) {
      const on = app.decks[deck]
      if ((on?.id ?? '') !== song) another(on)
      spot.hidden = !on
      if (big.classList.contains('none') !== !on) {
        for (const element of [big, whole]) element.classList.toggle('none', !on)
        whole.tabIndex = on ? 0 : -1
        whole.setAttribute('aria-disabled', !on)
        for (const name of ['now', 'text']) whole.removeAttribute('aria-value' + name)
      }
      if (!on) {
        head.hidden = cue.hidden = words.hidden = part.hidden = true
        put(unread, 'visibility', 'hidden')
        at(gone, -1e4)
        if (drawn !== 'none') {
          waves.bars(picture, null)
          drawn = 'none'
        }
        return
      }
      follow(on, dt)
      const { w, h, long } = size
      if (!w && !long) return
      const density = devicePixelRatio || 1, wave = app.waves.get(on.id)
      if (density !== scale) {
        scale = density
        drawn = ''
        row?.hide()
        old?.hide()
      }

      // A tempo that the hand moves comes in steps.
      const ease = calm.matches ? 1 : 1 - Math.exp(-dt / .06)
      tempo = !pace || Math.abs(on.tempo - tempo) < 1e-6 ? on.tempo : tempo + (on.tempo - tempo) * ease
      const seconds = on.seconds || 1, { span, far, start: from } = view(on, zoom)
      const moving = !!on.speed || !!lag || !!hand || zoom !== goal
      start = from

      if (w && h) {
        const before = pace
        pace = w / span
        if (Math.abs(pace / before - 1) > 1e-7) still = 0
        else still += dt
        rows(on, wave, w * scale, Math.round(h * scale), from, span)
        const playhead = (shown - from) * pace
        at(head, playhead - 1, moving && far > 0)
        const flag = (on.cue - from) * pace
        cue.hidden = !(flag > -40 && flag < w + 40)
        if (!cue.hidden) at(cue, flag - 1, moving)
        const say = wave?.error ? app.songs.get(on.id)?.waiting === 'analysis'
          ? 'Preparing. You can play it already.' : 'This song has no waveform.' : ''
        words.hidden = !say
        // Without a waveform and without beats, nothing passes the playhead.
        head.hidden = !!say && !on.grid
        if (words.textContent !== say) {
          words.textContent = say
          big.setAttribute('aria-label', `Waveform, deck ${name}. ${say}`.trim())
        }
      }
      if (long) over(on, wave, long, seconds, from, span, moving)
    }

    // Slides the row, and draws what comes into the window. A zoom or a new tempo needs a new row. The old one stays
    // behind it until the window has no gap without it.
    function rows(on, wave, w, h, from, span) {
      row ??= makeRow(big)
      old ??= makeRow(big)
      const zooms = zoom !== goal, end = zooms ? view(on, goal) : { start: from, span }
      const wide = w / span, fit = w / end.span / row.pace, off = Math.abs(fit - 1)
      if (!row.pace || row.high !== h || fit < .6 || fit > 1.7 || (zooms && off > .02) || (still > .12 && off > 1e-7)) {
        if (row.whole || !old.whole) [row, old] = [old, row]
        row.begin(w / end.span, h, scale, w, (from + span / 2) * w / end.span)
        put(row.sheet, 'zIndex', 1)
        put(old.sheet, 'zIndex', 0)
      }
      const { loop, grid, seconds } = on
      // With one song in the picture its waveform goes to both sides. Two of them stand against each other.
      const way = app.view === 'one' || !app.decks[1 - deck] && !app.loading[1 - deck] ? 0 : deck ? -1 : 1
      const same = [h, way, !!wave?.data, seconds, grid && [grid.first, grid.bpm, grid.bar]].join()
      const look = (left, right) => {
        const [a, b] = loop ? [loop.start, loop.end].map(time => clamp(time * row.pace, left - 9, right + 9)) : [0, 0]
        return same + (a < b ? [a, b] : '')
      }
      const stretch = wide / row.pace
      const part = (start, span) => [start * row.pace, (start + span) * row.pace]
      row.draw(part(end.start, end.span), part(from, span), old.whole, look,
        (ctx, first) => waves.piece(ctx, { from: first, pace: row.pace, way, scale, wave, grid, loop, seconds, inks }))
      // A picture that stands still is sharp.
      const left = from * row.pace
      row.slide(on.speed || lag || hand || stretch !== 1 ? left : Math.round(left), stretch)
      if (row.whole) old.hide()
      else if (old.pace) old.slide(from * old.pace, wide / old.pace)
    }

    // The whole song.
    function over(on, wave, long, seconds, from, span, moving) {
      const want = [on.id, !!wave?.data, long, scale].join()
      if (want !== drawn) {
        drawn = want
        waves.bars(picture, wave)
        put(unread, 'backgroundSize', Math.max(3, Math.round(3.6 * scale)) / scale + 'px 2px')
      }
      const place = shown / seconds * long, left = clamp(from / seconds, 0, 1), right = clamp((from + span) / seconds, 0, 1)
      // A quarter of a pixel can't be seen, and most pictures need nothing here then.
      const quarter = x => Math.round(x * 4) / 4
      at(gone, quarter(place) - long, true)
      at(spot, clamp(quarter(place) - 1, 0, long - 2), true)
      part.hidden = right - left > .98
      put(part, 'width', Math.max(3, quarter((right - left) * long)) + 'px')
      at(part, quarter(left * long), true)
      put(unread, 'visibility', on.decoded < seconds - .05 && wave?.data ? 'visible' : 'hidden')
      put(unread, 'clipPath', `inset(0 0 0 ${(clamp(on.decoded / seconds, 0, 1) * 100).toFixed(1)}%)`)
      const second = String(Math.floor(shown))
      if (moving && whole.getAttribute('aria-valuenow') === second && whole.getAttribute('aria-valuemax')) return
      whole.setAttribute('aria-valuemax', Math.round(seconds))
      whole.setAttribute('aria-valuenow', second)
      whole.setAttribute('aria-valuetext', `${app.clock(shown)} of ${app.clock(seconds)}`)
    }

    /* ---------- where a hand wants to go ---------- */

    // The program decides where it is possible, and `aim` knows its rules. A paused deck goes to the nearest beat. A
    // playing one stays in time: it moves by whole beats when the hand could see them, and by whole bars otherwise.
    // Without beats, it goes exactly there. `way` is how far, in seconds.
    function aim(on, place, exact) {
      const to = clamp(place, 0, on.seconds), beat = on.grid && 60 / on.grid.bpm
      const seek = way => ({ press: 'seek', value: to, way })
      if (!beat) return seek(Math.min(to, on.seconds - .1) - live)
      const fits = (way, step, before, after) => clamp(Math.round(way / step), Math.ceil(-before / step), Math.floor(after / step - .01))
      if (!on.busy) {
        const { first } = on.grid
        return seek(first + fits(to - first, beat, first, on.seconds - first) * beat - live)
      }
      const count = fits(to - live, beat, live, on.seconds - live)
      if (exact && Math.abs(count) <= 64) return { press: 'jump', value: count, way: count * beat }
      return seek(fits(to - live, 4 * beat, live, on.seconds - live) * 4 * beat)
    }

    async function land(place, exact) {
      const on = app.decks[deck]
      if (!on) return
      const { press, value, way } = aim(on, place, exact)
      away = true
      if (Math.abs(way) < .001) return
      if (on.busy && live + way + 1 > on.decoded && on.decoded < on.seconds - .05) {
        return app.say('This part of the song is still loading.')
      }
      const mine = landing = { way, until: Infinity }
      const send = (press, value) => app.call('mixPress', { deck, press, value, age: 0 })
      try {
        // A jump would take the loop along.
        await Promise.all([...on.loop && press === 'jump' ? [send('loopExit')] : [], send(press, value)])
        // What is heard follows a moment later.
        mine.until = time + 500
      } catch (error) {
        app.say(error.message)
        mine.until = 0
      }
      app.ask()
    }

    const timeAt = event => start + (event.clientX - big.getBoundingClientRect().left) / pace
    const beatsShown = () => !!app.decks[deck].grid && 60 / app.decks[deck].grid.bpm * pace > waves.CLOSE
    const timeOver = event => {
      const box = whole.getBoundingClientRect()
      return clamp((event.clientX - box.left) / box.width, 0, 1) * app.decks[deck].seconds
    }
    // The control key and a click is the other button on a Mac, and its end never comes.
    const wrong = event => event.button || event.ctrlKey || !app.decks[deck] || !pace

    function grab(event, element, kind, moved) {
      app.active = deck
      hand = { deck, kind, element, moved, pointer: event.pointerId, x: event.clientX, y: event.clientY, place: shown }
      element.setPointerCapture(event.pointerId)
      if (moved) element.classList.add('held')
    }

    big.onpointerdown = event => {
      if (wrong(event) || hand?.pointer) return
      grab(event, big, 'big', false)
    }
    big.onpointermove = event => {
      if (hand?.element !== big || hand.pointer !== event.pointerId) return
      // It was let go where nobody told us.
      if (!(event.buttons & 1)) return drop()
      if (!hand.moved) {
        if (Math.hypot(event.clientX - hand.x, event.clientY - hand.y) < 4) return
        Object.assign(hand, { moved: true, x: event.clientX, place: shown, line: view(app.decks[deck], zoom).far > .5 })
        big.classList.add('held')
      }
      carry(hand.line ? null : (hand.x - event.clientX) / pace, event)
      hand.x = event.clientX
    }
    // The song goes with the hand. When the window shows the whole song, the playhead does.
    function carry(by, event) {
      hand.place = clamp(by === null ? timeAt(event) : hand.place + by, 0, app.decks[deck].seconds)
    }
    big.onpointerup = event => {
      if (hand?.element !== big || hand.pointer !== event.pointerId) return
      const { moved, place } = hand
      drop()
      land(moved ? place : timeAt(event), beatsShown())
    }

    // Two fingers to the side move the song, and up or down zoom. A pinch zooms too.
    let slid = 0, way = 0, rest = 0
    big.addEventListener('wheel', event => {
      event.preventDefault()
      const unit = event.deltaMode ? 16 : 1, dx = event.deltaX * unit, dy = event.deltaY * unit
      if (event.ctrlKey || Math.abs(dy) > Math.abs(dx)) {
        if (!pinch && hand?.kind !== 'wheel') zoomTo(goal * Math.exp(clamp(dy, -60, 60) * (event.ctrlKey ? .012 : .0035)))
        return
      }
      if (!app.decks[deck] || !pace || (hand && (hand.kind !== 'wheel' || hand.deck !== deck))) return
      // A finger that rests on a mouse moves a pixel or two. That is no wish to go elsewhere.
      if (now() - slid > 200) way = 0
      slid = now()
      way += dx
      if (!hand && Math.abs(way) < 6) return
      if (!hand) {
        app.active = deck
        hand = { deck, kind: 'wheel', moved: true, place: shown }
      }
      carry(dx / pace)
      clearTimeout(rest)
      rest = setTimeout(() => {
        if (hand?.kind !== 'wheel' || hand.deck !== deck) return
        const { place } = hand
        drop()
        land(place, beatsShown())
      }, 140)
    }, { passive: false })
    let pinch = 0
    big.addEventListener('gesturestart', event => { event.preventDefault(); pinch = zoom })
    big.addEventListener('gesturechange', event => {
      event.preventDefault()
      if (event.scale > 0) zoomTo(pinch / event.scale)
    })
    big.addEventListener('gestureend', event => { event.preventDefault(); pinch = 0 })

    // On the whole song, the picture shows the place under the hand, and the music goes there when it lets go.
    whole.onpointerdown = event => {
      if (wrong(event) || hand?.pointer) return
      grab(event, whole, 'whole', true)
      hand.place = timeOver(event)
    }
    whole.onpointermove = event => {
      if (hand?.element !== whole || hand.pointer !== event.pointerId) return
      if (!(event.buttons & 1)) return drop()
      hand.place = timeOver(event)
    }
    whole.onpointerup = event => {
      if (hand?.element !== whole || hand.pointer !== event.pointerId) return
      const place = timeOver(event)
      drop()
      land(place, false)
    }
    for (const element of [big, whole]) {
      for (const end of ['pointercancel', 'lostpointercapture']) {
        element.addEventListener(end, event => { if (hand?.element === element && hand.pointer === event.pointerId) drop() })
      }
      // The keys stay with the list.
      element.onmousedown = event => event.preventDefault()
      // A song that is dropped here comes onto this deck.
      app.receive(element, {
        over: () => { element.classList.add('over'); return true },
        leave: () => element.classList.remove('over'),
        drop: load => app.load(deck, load.id ?? load.ids[0]),
      })
    }
    whole.onkeydown = event => {
      const on = app.decks[deck], far = { ArrowRight: 4, ArrowLeft: -4, PageUp: 32, PageDown: -32 }[event.key]
      if (!on || event.metaKey || event.ctrlKey || event.altKey || !(far || event.key === 'Home')) return
      event.preventDefault()
      event.stopPropagation()
      if (!far) app.press(deck, 'seek', 0, event)
      else if (on.grid) app.press(deck, 'jump', far, event)
      else app.press(deck, 'seek', clamp(live + far * 1.25, 0, on.seconds), event)
    }

    return {
      paint,
      shown: () => shown,
    }
  })

  function drop() {
    hand?.element?.classList.remove('held')
    hand = null
  }
  addEventListener('keydown', event => {
    if (event.key !== 'Escape' || !hand) return
    event.stopImmediatePropagation()
    drop()
  }, true)

  /* ---------- zoom, for both decks together ---------- */

  const zoomer = app.piece('zoom', 2, `<button aria-label="Zoom out" title="Zoom out">−</button>
    <button aria-label="Zoom in" title="Zoom in">+</button><button></button>`)
  const [out, near, every] = zoomer.children

  // `soft` is for the buttons. Fingers want it at once.
  function zoomTo(next, soft) {
    const most = longest()
    goal = clamp(next, LEAST, most)
    all = goal >= most * .99
    if (!soft || calm.matches) zoom = goal
  }
  out.onclick = () => zoomTo(goal * 2, true)
  near.onclick = () => zoomTo(goal / 2, true)
  every.onclick = () => zoomTo(all ? NEAR : Infinity, true)

  function zooming(dt) {
    const most = longest()
    if (all || goal > most) goal = most
    if (zoom !== goal) {
      zoom *= Math.pow(goal / zoom, 1 - Math.exp(-dt / .06))
      if (Math.abs(zoom / goal - 1) < .0005) zoom = goal
    }
    const words = all ? 'Beats' : 'Whole song'
    if (every.textContent !== words) every.textContent = words
    out.disabled = all
    near.disabled = goal <= LEAST
  }

  /* ---------- every picture ---------- */

  app.on('decks', () => app.decks.forEach((on, deck) => app.waves.want('deck' + deck, on ? [on.id] : [])))
  app.on('frame', () => {
    const dt = tick()
    if (app.view === 'music') return
    if (!inks) {
      const style = getComputedStyle(document.documentElement), read = name => style.getPropertyValue('--' + name).trim()
      inks = { bg: read('bg'), low: read('low'), mid: read('mid'), high: read('high'), head: read('head'),
        loop: '#3d7bff66', beat: '#ffffff38', bar: '#ffffff80', mark: '#ffffffc0' }
    }
    zooming(dt)
    for (const deck of shownDecks()) sides[deck].paint(dt)
  })

  // The place under the playhead of the big waveform. While a hand holds the song, it is where the hand is.
  waves.shown = deck => sides[deck].shown()
})
