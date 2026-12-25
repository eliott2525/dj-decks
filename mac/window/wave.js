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
  // When a pixel stands for more columns than this, a third of a second, there is a kick in each one, and the loudest
  // column looks the same all through the song. From there on, the usual loudness counts more and more. It is lower, so
  // it is drawn taller.
  const MANY = 50
  // When a pixel stands for more columns than this, each one is a bar of its own. The shape would have only spikes then,
  // and those took five times as long in WebKit, and ten times in Chromium.
  const SPIKES = 2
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

  let edge = new Float32Array(0)

  // Pixel n of a song is always the same moment, so a kick keeps its shape in every piece. The piece begins at pixel
  // `from`, and a second has `pace` pixels. `way`: 1 up from the bottom, -1 down from the top, 0 to both sides.
  function piece(ctx, { from, pace, way, scale, wave, grid, loop, seconds, inks }) {
    const { width: w, height: h } = ctx.canvas
    ctx.fillStyle = inks.bg
    ctx.fillRect(0, 0, w, h)
    const x = time => Math.round(time * pace) - from
    if (loop) {
      ctx.fillStyle = inks.loop
      ctx.fillRect(x(loop.start), 0, x(loop.end) - x(loop.start), h)
    }

    const beat = grid ? 60 / grid.bpm : 0, wide = beat * pace / scale, mark = 5 * scale
    // The beats of this piece, also those whose mark only just reaches into it.
    const first = grid && Math.max(Math.ceil((-grid.first - 1e-6) / beat), Math.ceil(((from - mark) / pace - grid.first) / beat))
    const last = grid && (Math.min(seconds, (from + w + mark) / pace) - grid.first) / beat
    const isBar = n => grid.bar && n % 4 === 0
    const line = n => ctx.fillRect(x(grid.first + n * beat), 0, scale, h)
    if (grid && wide > CLOSE) {
      ctx.fillStyle = inks.beat
      for (let n = first; n <= last; n++) if (!isBar(n)) line(n)
    }

    if (wave?.data) sound(ctx, w, h, from, pace, way, wave, inks)

    if (loop) {
      ctx.fillStyle = inks.head
      for (const side of [x(loop.start), x(loop.end) - scale]) ctx.fillRect(side, 0, scale, h)
    }
    if (!grid?.bar) return
    // Far away, only every fourth or sixteenth bar has a mark, and none has a line.
    const every = [4, 16, 64, 256].find(n => wide * n > APART) ?? 1024
    for (let n = Math.ceil(first / every) * every; n <= last; n += every) {
      const at = x(grid.first + n * beat) + scale / 2
      ctx.fillStyle = inks.bar
      if (every === 4) line(n)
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

  // One closed shape for each of the three. The browser fills shapes with its own code. The same thing pixel by pixel in
  // the page took twice as long in Chromium, and four times as long in WebKit.
  function sound(ctx, w, h, from, pace, way, wave, inks) {
    const { data } = wave, per = wave.rate / pace, columns = data.length / 4, loud = level(wave)
    // A corner for each pixel shows the loudest of its columns. When a column is wider than a pixel, it has one corner,
    // in its middle.
    const wide = Math.max(1, 1 / per), begin = per > 1 ? from - 1 : Math.floor((from - 1) * per - .5)
    const left = per > 1 ? -.5 : (begin + .5) / per - from, points = Math.ceil((w - left) / wide) + 2
    if (edge.length < 3 * points) edge = new Float32Array(3 * points)
    const usual = Math.min(.8, Math.max(0, Math.log2(per / MANY) / 2)), grow = 1 + .75 * usual, tops = grow * (1 - usual)
    let some = 0
    for (let k = 0; k < points; k++) {
      const n = begin + k, to = 4 * Math.min(columns, per > 1 ? Math.ceil((n + 1) * per) : n + 1)
      const start = 4 * Math.max(0, per > 1 ? Math.floor(n * per) : n)
      let low = 0, mid = 0, high = 0
      for (let i = start; i < to; i += 4) {
        if (data[i + 1] > low) low = data[i + 1]
        if (data[i + 2] > mid) mid = data[i + 2]
        if (data[i + 3] > high) high = data[i + 3]
      }
      if (usual && to > start) {
        let lows = 0, mids = 0, highs = 0
        for (let i = start; i < to; i += 4) {
          lows += data[i + 1]
          mids += data[i + 2]
          highs += data[i + 3]
        }
        const part = 4 * usual * grow / (to - start)
        low = low * tops + lows * part
        mid = mid * tops + mids * part
        high = high * tops + highs * part
      }
      edge[k] = low
      edge[points + k] = mid
      edge[2 * points + k] = high
      some += low + mid + high
    }
    if (!some) return
    const base = way ? (way > 0 ? h : 0) : h / 2, room = way ? h - 2 : h / 2 - 1
    ;[inks.low, inks.mid, inks.high].forEach((ink, band) => {
      const tall = room * TALL[band] / loud, up = way < 0 ? 1 : -1, first = band * points
      ctx.fillStyle = ink
      if (per > SPIKES) {
        const high = k => Math.round(Math.min(room, edge[first + k] * tall))
        for (let k = 0, next; k < points; k = next) {
          const y = high(k)
          for (next = k + 1; next < points && high(next) === y;) next++
          if (y) ctx.fillRect(k - 1, way < 0 ? base : base - y, next - k, way ? y : 2 * y)
        }
        return
      }
      ctx.beginPath()
      ctx.moveTo(left, base)
      for (let k = 0; k < points; k++) ctx.lineTo(left + k * wide, base + up * Math.min(room, edge[first + k] * tall))
      if (way) ctx.lineTo(left + (points - 1) * wide, base)
      else for (let k = points - 1; k >= 0; k--) ctx.lineTo(left + k * wide, base + Math.min(room, edge[first + k] * tall))
      ctx.fill()
    })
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
