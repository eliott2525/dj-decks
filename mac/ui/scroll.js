'use strict'

// The two waveforms of the editor: the whole song above, a few beats below, and one playhead on both.
//
// A drag, a scroll to the side and a zoom only move the picture. A click asks `seek` for another place in the sound.
// Nothing here can change a beat, or knows how to save one. While the owner corrects beats, the app keeps the drag for
// itself and only says what to show (`look`).
//
// `seek(time)` is a click. `busy()` is true while the app has a hand on the waveform. `released()` comes after a hand.
function scrollView({ seek, busy, released }) {
  const $ = id => document.getElementById(id)
  const overview = $('overview'), wave = $('wave'), back = $('toPlayhead')
  const sheet = wave.firstElementChild
  const part = $('editor').querySelector('.viewport')
  const [above, below] = $('editor').querySelectorAll('.cursor')
  // While the song plays, the playhead stands here, as a part of the width. The list has its red line at the same place.
  const HOME = .375
  // The canvas is up to three windows wide and slides under the playhead. It is only drawn again near its end. A very
  // large window gets less, because a canvas of 16,000 pixels is too much for some graphics chips.
  const WIDE = 3, LARGEST = 8192
  const [OUT, IN] = [-2, 5]
  const calm = matchMedia('(prefers-reduced-motion: reduce)')
  const clamp = (x, low, high) => Math.min(high, Math.max(low, x))
  const now = () => document.timeline?.currentTime ?? performance.now()

  let song = { seconds: 0, grid: null, wave: null }
  // `center` is the time at HOME. `follow` brings it back to the playhead while the song plays.
  let position = 0, center = 0, zoom = 0, playing = false, follow = true, loop = null
  let hand = null, pinch = 0, zoomed = -Infinity
  // The moments of the last picture and of the last news from the sound, and what that news was.
  let last = 0, alive = 0, said = 0
  let from0 = 0, wide = WIDE, drawn = '', drawnAbove = '', frame = 0
  let slid = 0, slide = 0

  function span() {
    return (song.grid ? 8 * 60 / song.grid.bpm : Math.min(song.seconds || 4, 8)) / 2 ** zoom
  }
  const start = () => center - HOME * span()
  const at = time => (time - start()) / span()
  const inside = () => at(position) >= 0 && at(position) <= 1

  function across(e) {
    const box = wave.getBoundingClientRect()
    return (e.clientX - box.left) / box.width
  }
  const timeAt = e => start() + across(e) * span()

  function put(element, name, value) {
    if (element.style[name] !== value) element.style[name] = value
  }
  const percent = x => +(100 * x).toFixed(3) + '%'

  function draw() {
    cancelAnimationFrame(frame)
    frame = 0
    const width = wave.clientWidth
    if (!width) return
    const s = span(), from = start(), length = song.seconds || 1, scale = devicePixelRatio || 1
    const size = [overview.clientWidth, overview.clientHeight, scale].join()
    if (size !== drawnAbove) drawWave(overview, song.wave, 0, length)
    drawnAbove = size
    const want = [width, wave.clientHeight, scale, s, song.grid && [song.grid.first, song.grid.bpm, song.grid.bar]].join()
    let x = (from0 - from) / s * width
    if (want !== drawn || x > 0 || x < (1 - wide) * width) {
      wide = clamp(LARGEST / (width * scale), 1.5, WIDE)
      put(sheet, 'width', percent(wide))
      // It begins at a whole pixel of the song. A kick then has the same shape after each drawing.
      const pixel = wide * s / Math.round(sheet.clientWidth * scale)
      from0 = Math.round((from - (wide - 1) / (playing ? 8 : 2) * s) / pixel) * pixel
      drawWave(sheet, song.wave, from0, wide * s, song.grid, true)
      drawn = want
      x = (from0 - from) / s * width
    }
    // Between two pixels only while it moves: a still picture stays sharp.
    if (!playing) x = Math.round(x * scale) / scale
    put(sheet, 'transform', `translate3d(${x.toFixed(2)}px, 0px, 0px)`)

    const left = clamp(from / length, 0, 1)
    put(part, 'left', percent(left))
    put(part, 'width', percent(clamp((from + s) / length, 0, 1) - left))
    put(above, 'left', percent(position / length))
    put(below, 'left', percent(at(position)))
    below.hidden = !inside()
    below.classList.toggle('onBeat', !!song.grid?.bar && Math.abs(song.grid.first - position) < .000001)
    back.hidden = playing ? follow : inside()
    $('zoom').textContent = +(2 ** zoom).toFixed(zoom < 0 ? 2 : 1) + '×'
    $('in').disabled = zoom === IN
    $('out').disabled = zoom === OUT
  }

  function wake() {
    if (!frame) frame = requestAnimationFrame(draw)
  }

  // Another song. Nothing of the last one stays: not its place, its picture, its zoom or a hand that still holds it.
  function open(next, time) {
    drop()
    position = center = time
    zoom = pinch = 0
    zoomed = -Infinity
    playing = false
    follow = true
    loop = null
    show(next)
  }

  // Something about the same song has changed.
  function show(next) {
    song = next
    drawn = drawnAbove = ''
    draw()
  }

  function play(time, laps) {
    playing = follow = true
    loop = laps
    last = 0
    place(time, !!laps)
  }

  // Another place in the song. `home` puts it at HOME at once. While the song plays, the picture glides there. A
  // picture that stands still only moves when the place is out of sight.
  function place(time, home = false) {
    position = said = time
    // The sound isn't there yet. The picture waits for it.
    alive = -Infinity
    follow = true
    if (home || (!playing && !inside())) center = time
    draw()
  }

  function rest(time) {
    // The last steps to the exact place are the picture's, and the playhead stays.
    if (playing && follow && !standing()) center += time - position
    position = time
    playing = false
    loop = null
    draw()
  }

  // A loop that fits into the window runs in a still picture. It would jump back at the end of each lap otherwise.
  const standing = () => !!loop && at(loop[0]) >= 0 && at(loop[1]) <= 1

  // The sound says where it is, once for each picture. Its clock goes in small steps, and between them this goes on with
  // the clock of the screen. When the sound stands still, for example while the output changes, so does this.
  function time(heard) {
    const moment = now(), gap = (moment - last) / 1000
    if (heard !== said) alive = moment
    const step = gap < .1 && moment - alive < 100 ? gap : 0
    last = moment
    said = heard
    const guess = position + step
    let off = center - position
    position = Math.abs(heard - guess) < .05 ? guess + (heard - guess) * .1 : heard
    if (follow && !standing()) {
      // A zoom keeps its point for a moment, and then the picture goes home.
      if (moment - zoomed > 250) off = calm.matches || Math.abs(off) > span() ? 0 : off * Math.exp(-step / .12)
      if (Math.abs(off) / span() * wave.clientWidth < .5) off = 0
      center = position + off
    }
    draw()
  }

  // What is at `x`, a part of the width, stays there. On the empty part before or after the song, its nearest end does.
  function zoomTo(next, x) {
    next = clamp(next, OUT, IN)
    if (next === zoom || hand || busy()) return
    const time = clamp(start() + x * span(), 0, song.seconds)
    const place = at(time)
    zoom = next
    center = time - (place - HOME) * span()
    zoomed = now()
    wake()
  }

  // The buttons have no point of their own. They keep the playhead where it is, or the middle when it is out of sight.
  const step = next => zoomTo(next, inside() ? at(position) : .5)
  $('in').onclick = () => step(Math.floor(zoom + 1.000001))
  $('out').onclick = () => step(Math.ceil(zoom - 1.000001))

  // The song never leaves the window. After a zoom, its end can already be further in than a hand may bring it.
  function pan(time) {
    follow = false
    center = clamp(time, Math.min(0, center), Math.max(song.seconds, center))
    draw()
  }

  function drop() {
    hand = null
    wave.classList.remove('held')
  }

  function grab(e) {
    // Control and a click is the other button on a Mac, and its end never comes.
    if (e.button !== 0 || e.ctrlKey || (hand && hand.pointer !== e.pointerId)) return
    // The song can move on under a finger that is still down. What it touched counts.
    hand = { pointer: e.pointerId, x: e.clientX, y: e.clientY, time: timeAt(e), center: null }
    wave.setPointerCapture(e.pointerId)
  }

  wave.addEventListener('pointermove', e => {
    if (hand?.pointer !== e.pointerId) return
    // It was let go where nobody told us.
    if (!(e.buttons & 1)) {
      drop()
      return released()
    }
    if (hand.center === null) {
      if (Math.hypot(e.clientX - hand.x, e.clientY - hand.y) < 4) return
      hand.center = center
      wave.classList.add('held')
    }
    pan(hand.center - (e.clientX - hand.x) / wave.clientWidth * span())
  })
  wave.addEventListener('pointerup', e => {
    if (hand?.pointer !== e.pointerId) return
    const { time, center } = hand
    drop()
    if (center === null) seek(clamp(time, 0, song.seconds))
    released()
  })
  for (const end of ['pointercancel', 'lostpointercapture']) {
    wave.addEventListener(end, e => {
      if (hand?.pointer !== e.pointerId) return
      drop()
      released()
    })
  }

  // Two fingers to the side look around. Up and down stays with the page. Command and a wheel zoom, for a mouse.
  wave.addEventListener('wheel', e => {
    const unit = e.deltaMode ? 16 : 1
    if (e.ctrlKey || e.metaKey) zoomTo(zoom - clamp(e.deltaY * unit / 50, -.5, .5), across(e))
    else if (Math.abs(e.deltaX) <= Math.abs(e.deltaY)) return
    else if (!hand && !busy()) {
      // A finger that rests on a mouse moves a pixel or two. That is no wish to look elsewhere.
      if (now() - slid > 200) slide = 0
      slid = now()
      slide += e.deltaX * unit
      if (Math.abs(slide) > 6) pan(center + e.deltaX * unit / wave.clientWidth * span())
    }
    e.preventDefault()
  }, { passive: false })
  // A pinch on a trackpad. Only WebKit has these events, and the app runs in WebKit.
  wave.addEventListener('gesturestart', e => {
    e.preventDefault()
    pinch = zoom
  })
  wave.addEventListener('gesturechange', e => {
    e.preventDefault()
    if (e.scale > 0) zoomTo(pinch + Math.log2(e.scale), across(e))
  })
  wave.addEventListener('gestureend', e => e.preventDefault())

  back.onclick = () => {
    place(position, !playing)
    // The button is gone now, and the keys stay with the editor.
    $('editor').focus()
  }

  return {
    open, show, play, place, rest, time, grab, drop, span, timeAt,
    center: () => center,
    held: () => !!hand,
    // The app moves the picture, with beats that aren't saved yet.
    look(time, grid) {
      center = time
      song = { ...song, grid }
      draw()
    },
  }
}
