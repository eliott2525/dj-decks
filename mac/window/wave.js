'use strict'

// How a waveform is drawn: three colours for the big one, thin bars for a whole song.
const waves = {
  // Makes the canvas as sharp as the screen, and empty.
  fit(canvas) {
    const scale = window.devicePixelRatio || 1
    const w = Math.round(canvas.clientWidth * scale), h = Math.round(canvas.clientHeight * scale)
    if (canvas.width !== w) canvas.width = w
    if (canvas.height !== h) canvas.height = h
    const ctx = canvas.getContext('2d')
    ctx.clearRect(0, 0, w, h)
    return { ctx, w, h, scale }
  },

  // The whole song. `data` has four bytes for each column: peak, low, mid, high.
  bars(canvas, { data }) {
    const { ctx, w, h, scale } = waves.fit(canvas)
    const step = Math.max(3, Math.round(3.6 * scale)), wide = 2 * scale, count = Math.floor(w / step)
    const columns = data.length / 4
    ctx.fillStyle = getComputedStyle(canvas).getPropertyValue('--bar')
    ctx.beginPath()
    for (let n = 0; n < count; n++) {
      let peak = 0
      const to = Math.floor((n + 1) * columns / count)
      for (let i = Math.floor(n * columns / count); i < to; i += 3) peak = Math.max(peak, data[4 * i])
      const tall = Math.max(wide, peak / 255 * h)
      ctx.roundRect(n * step, (h - tall) / 2, wide, tall, wide / 2)
    }
    ctx.fill()
  },
}
