'use strict'

// How a waveform is drawn: one piece of the big one in three greys, and a whole song as thin bars.
// A wave is {data, rate}, with four bytes for each column: peak, low, mid, high.
const waves = (() => {
  // How tall the low, middle and high sounds stand against each other. High ones are never as loud as a kick, so they
  // get more. With these, each of the three can be seen in front of the others.
  const TALL = [.96, .84, 1.3]
  // Below this, the loudest place doesn't fill the height: a song that is nearly silent looks silent.
  const LOUD = 90
  // Beat lines closer than this, in points, are left out.
  const CLOSE = 9
  // And a mark on the first beat of a bar has this much room, at least.
  const APART = 30
  const levels = new WeakMap()

  // How loud the song gets, but for its few loudest moments. One click doesn't make all the rest small.
  function level(wave) {
    if (levels.has(wave)) return levels.get(wave)
    const { data } = wave, step = 4 * Math.max(1, Math.floor(data.length / 400000)), count = new Uint32Array(256)
    for (let i = 0; i < data.length; i += step) count[Math.max(data[i + 1], data[i + 2], data[i + 3])]++
    let left = data.length / step * .001, loud = 255
    while (loud > LOUD && (left -= count[loud]) > 0) loud--
    levels.set(wave, loud)
    return loud
  }

  // Makes the canvas as sharp as the screen, and empty.
  function fit(canvas) {
    const scale = window.devicePixelRatio || 1
    const w = Math.round(canvas.clientWidth * scale), h = Math.round(canvas.clientHeight * scale)
    if (canvas.width !== w) canvas.width = w
    if (canvas.height !== h) canvas.height = h
    const ctx = canvas.getContext('2d')
    ctx.clearRect(0, 0, w, h)
    return { ctx, w, h, scale }
  }

  /* ---------- one piece of the big waveform ---------- */

  // Every pixel of a piece is worked out here, and the browser gets a finished picture. A shape with a thousand corners
  // takes a browser anything from 1 to 80 milliseconds, without a graphics card for example, and the page can't see it.
  // `dots` are the pixels of `paper`, `under` is one row of what is behind the sound, and `edge` how tall it is.
  let paper = null, dots = null, under = null, edge = null

  function newPaper(ctx, w, h) {
    paper = ctx.createImageData(w, h)
    dots = new Uint32Array(paper.data.buffer)
    under = new Uint32Array(w)
    edge = new Float32Array(3 * (w + 1))
  }

  // An ink as red, green, blue, and how much it covers. The canvas knows how to read all ways to write one.
  const inkParts = new Map()
  function partsOf(ctx, ink) {
    if (!inkParts.has(ink)) {
      ctx.fillStyle = ink
      const plain = ctx.fillStyle
      inkParts.set(ink, plain[0] === '#' ? [1, 3, 5].map(at => parseInt(plain.slice(at, at + 2), 16)).concat(1) : plain.match(/[\d.]+/g).map(Number))
    }
    return inkParts.get(ink)
  }

  // The number of a pixel, when `part` of it gets this ink and the rest stays.
  function over(dot, [red, green, blue], part) {
    const r = dot & 255, g = dot >> 8 & 255, b = dot >> 16 & 255
    return 255 << 24 | b + (blue - b) * part + .5 << 16 | g + (green - g) * part + .5 << 8 | r + (red - r) * part + .5
  }

  // Pixel n of a song is always the same moment, so a kick keeps its shape in every piece. The piece begins at pixel
  // `from`, and a second has `pace` pixels. `way`: 1 up from the bottom, -1 down from the top, 0 to both sides.
  function piece(ctx, { from, pace, way, scale, wave, grid, loop, seconds, inks }) {
    const { width: w, height: h } = ctx.canvas
    if (paper?.width !== w || paper.height !== h) newPaper(ctx, w, h)
    const x = time => Math.round(time * pace) - from
    const behind = (left, right, ink) => {
      const parts = partsOf(ctx, ink)
      for (let i = Math.max(0, left); i < Math.min(w, right); i++) under[i] = over(under[i], parts, parts[3])
    }
    behind(0, w, inks.bg)
    if (loop) behind(x(loop.start), x(loop.end), inks.loop)

    const beat = grid ? 60 / grid.bpm : 0, wide = beat * pace / scale, mark = 5 * scale
    // The beats of this piece, also those whose mark only just reaches into it.
    const first = grid && Math.max(Math.ceil((-grid.first - 1e-6) / beat), Math.ceil(((from - mark) / pace - grid.first) / beat))
    const last = grid && (Math.min(seconds, (from + w + mark) / pace) - grid.first) / beat
    const isBar = n => grid.bar && n % 4 === 0
    if (grid && wide > CLOSE) {
      for (let n = first; n <= last; n++) if (!isBar(n)) behind(x(grid.first + n * beat), x(grid.first + n * beat) + scale, inks.beat)
    }
    for (let y = 0; y < h; y++) dots.set(under, y * w)
    if (wave?.data) sound(w, h, from, pace, way, wave, [inks.low, inks.mid, inks.high].map(ink => partsOf(ctx, ink)))
    ctx.putImageData(paper, 0, 0)

    if (loop) {
      ctx.fillStyle = inks.head
      for (const side of [x(loop.start), x(loop.end) - scale]) ctx.fillRect(side, 0, scale, h)
    }
    if (!grid?.bar) return
    // Far away, only every fourth or sixteenth bar has a mark, and none has a line.
    const every = [4, 16, 64, 256].find(n => wide * n > APART) ?? 1024
    for (let n = Math.ceil(first / every) * every; n <= last; n += every) {
      const left = x(grid.first + n * beat), at = left + scale / 2
      ctx.fillStyle = inks.bar
      if (every === 4) ctx.fillRect(left, 0, scale, h)
      ctx.fillStyle = inks.mark
      ctx.beginPath()
      for (const [y, tip] of [[0, 1.5 * mark], [h, h - 1.5 * mark]]) {
        ctx.moveTo(at - mark, y)
        ctx.lineTo(at + mark, y)
        ctx.lineTo(at, tip)
      }
      ctx.fill()
    }
  }

  // The three colours, one in front of the other.
  function sound(w, h, from, pace, way, wave, colours) {
    const { data } = wave, per = wave.rate / pace, count = data.length / 4, points = w + 1, loud = level(wave)
    // How tall each is at the left side of every pixel, and at the end.
    let some = 0
    for (let k = 0; k < points; k++) {
      const middle = (from + k) * per
      let low = 0, mid = 0, high = 0
      if (per > 1) {
        // The loudest column around this place.
        const to = 4 * Math.min(count, Math.ceil(middle + per / 2))
        for (let i = 4 * Math.max(0, Math.floor(middle - per / 2)); i < to; i += 4) {
          if (data[i + 1] > low) low = data[i + 1]
          if (data[i + 2] > mid) mid = data[i + 2]
          if (data[i + 3] > high) high = data[i + 3]
        }
      } else {
        // Between the middles of two columns goes a straight line.
        const at = middle - .5, i = Math.floor(at), part = at - i
        if (i >= -1 && i < count) {
          const a = 4 * i, b = a + 4
          low = (data[a + 1] ?? 0) * (1 - part) + (data[b + 1] ?? 0) * part
          mid = (data[a + 2] ?? 0) * (1 - part) + (data[b + 2] ?? 0) * part
          high = (data[a + 3] ?? 0) * (1 - part) + (data[b + 3] ?? 0) * part
        }
      }
      edge[k] = low
      edge[points + k] = mid
      edge[2 * points + k] = high
      some += low + mid + high
    }
    if (!some) return
    // Up from the bottom or from the middle, or down from the top. Row d is that far from there.
    const base = way < 0 ? 0 : way ? h - 1 : (h >> 1) - 1, up = way < 0 ? w : -w, room = way ? h - 2 : (h >> 1) - 1
    colours.forEach((colour, band) => {
      const tall = room * TALL[band] / loud, full = over(0, colour, 1), begin = band * points
      for (let i = 0; i < w; i++) {
        const a = Math.min(room, edge[begin + i] * tall), b = Math.min(room, edge[begin + i + 1] * tall)
        const least = Math.min(a, b), most = Math.max(a, b), steep = most - least, top = Math.ceil(most)
        let d = 0, dot = base * w + i
        for (const solid = Math.floor(least); d < solid; d++, dot += up) dots[dot] = full
        // Where the edge goes through a pixel, only a part of it is covered.
        for (; d < top; d++, dot += up) {
          const part = steep > 1 ? (most - d - .5) / steep : (a + b) / 2 - d
          if (part > 0) dots[dot] = over(dots[dot], colour, Math.min(1, part))
        }
      }
    })
    if (!way) for (let d = 0; d < room + 1; d++) dots.copyWithin((base + 1 + d) * w, (base - d) * w, (base - d + 1) * w)
  }

  /* ---------- the whole song ---------- */

  const heights = new WeakMap()

  // How tall each bar is, from 0 to 1. The kick and the bass count most, so a break is easy to see.
  function heightsOf(wave, count) {
    const known = heights.get(wave)
    if (known?.length === count) return known
    const { data } = wave, columns = data.length / 4, all = new Float32Array(count)
    let most = 0
    for (let n = 0; n < count; n++) {
      const from = Math.floor(n * columns / count), to = Math.max(from + 1, Math.floor((n + 1) * columns / count))
      // Some 40 places tell enough of a bar, also when it stands for a whole minute.
      const step = Math.max(1, Math.floor((to - from) / 40))
      let sum = 0, seen = 0
      for (let i = from; i < to && i < columns; i += step, seen++) sum += 1.5 * data[4 * i + 1] + .7 * data[4 * i + 2] + .5 * data[4 * i + 3]
      all[n] = seen ? sum / seen : 0
      if (all[n] > most) most = all[n]
    }
    for (let n = 0; n < count; n++) all[n] /= Math.max(most, 60)
    heights.set(wave, all)
    return all
  }

  const waiting = new Map()

  // Reads the sizes of all canvases first and draws then, still before the next picture. Otherwise the page would
  // work out its layout again for every song of a list.
  function drawBars() {
    const all = [...waiting].map(([canvas, wave]) => ({
      canvas, wave, w: canvas.clientWidth, h: canvas.clientHeight, ink: getComputedStyle(canvas).getPropertyValue('--bar'),
    }))
    waiting.clear()
    const scale = window.devicePixelRatio || 1, wide = 2 * scale, step = Math.max(3, Math.round(3.6 * scale))
    for (const { canvas, wave, ink, ...size } of all) {
      const w = Math.round(size.w * scale), h = Math.round(size.h * scale)
      if (!w || !h) continue
      if (canvas.width !== w) canvas.width = w
      if (canvas.height !== h) canvas.height = h
      const ctx = canvas.getContext('2d'), count = Math.floor(w / step)
      ctx.clearRect(0, 0, w, h)
      if (!wave?.data?.length || !count) continue
      const tall = heightsOf(wave, count)
      ctx.fillStyle = ink
      ctx.beginPath()
      for (let n = 0; n < count; n++) {
        const high = Math.max(wide, tall[n] * h)
        ctx.roundRect(n * step, (h - high) / 2, wide, high, wide / 2)
      }
      ctx.fill()
    }
  }

  // The whole song in the colour --bar. Without a waveform, the canvas gets empty.
  function bars(canvas, wave) {
    if (!waiting.size) queueMicrotask(drawBars)
    waiting.set(canvas, wave)
  }

  return { CLOSE, fit, piece, bars }
})()
