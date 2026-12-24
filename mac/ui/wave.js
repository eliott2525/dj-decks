// The colours of a whole track, or the reason why there are none.
async function fetchWave(id) {
  try {
    const wave = await decks.call('wave', { id })
    if (!wave) return { error: 'No waveform' }
    const raw = atob(wave.data)
    const data = new Uint8Array(raw.length)
    for (let i = 0; i < raw.length; i++) data[i] = raw.charCodeAt(i)
    return { data, rate: wave.rate }
  } catch (error) {
    return { error: error.message }
  }
}

// Waveforms or covers. One request per track, even when a playlist contains it
// twice. Scrolling replaces the waiting list so old rows never build up on the
// native worker.
function songCache(fetchOne, redraw, most = 64) {
  const cache = new Map(), pending = new Set()
  const queue = new Set()
  let generation = 0, bytes = 0
  const capacity = 32 * 1024 * 1024

  async function load(id, version) {
    pending.add(id)
    const result = await fetchOne(id)
    pending.delete(id)
    if (version === generation) {
      queue.delete(id)
      cache.set(id, result)
      bytes += result.data?.length || 0
      // Keep at least the last result, even for an unusually long recording.
      while (cache.size > most || (bytes > capacity && cache.size > 1)) {
        const oldest = cache.keys().next().value
        bytes -= cache.get(oldest).data?.length || 0
        cache.delete(oldest)
      }
      redraw(id)
    }
    pump()
  }

  function pump() {
    for (const id of queue) {
      if (pending.size >= 3) break
      if (!pending.has(id)) load(id, generation)
    }
  }

  return {
    reset() { generation++; cache.clear(); bytes = 0; queue.clear() },
    get(id) { return cache.get(id) },
    // There was none, and now there may be one.
    again(id) { if (cache.get(id)?.error) cache.delete(id) },
    show(ids) {
      queue.clear()
      for (const id of new Set(ids)) {
        if (!cache.has(id)) {
          queue.add(id)
          continue
        }
        const wave = cache.get(id)
        cache.delete(id)
        cache.set(id, wave)
      }
      pump()
    },
  }
}

// Draw at screen resolution. A pixel spanning many columns shows the largest
// peak in that interval. Peak controls the outline, the bands only its shade.
// `detail` is true in the editor, and 'deck' for a deck of the Mix view: the same
// lines without words, because there they move.
function drawWave(canvas, wave, start, span, grid, detail = false) {
  const scale = window.devicePixelRatio || 1
  const w = Math.round(canvas.clientWidth * scale)
  const h = Math.round(canvas.clientHeight * scale)
  if (!w || !h) return
  if (canvas.width !== w) canvas.width = w
  if (canvas.height !== h) canvas.height = h
  const ctx = canvas.getContext('2d')
  ctx.clearRect(0, 0, w, h)
  const colors = getComputedStyle(canvas)
  const ink = colors.getPropertyValue('--wave')
  const red = colors.getPropertyValue('--red')
  const mid = h / 2
  const margin = detail === true ? 25 * scale : Math.min(6 * scale, h / 6)
  const x = t => Math.round((t - start) / span * w)

  if (wave?.data) {
    const { data, rate } = wave
    const step = rate * span / w
    const marker = grid && !detail ? x(grid.first) : 0
    ctx.fillStyle = ink
    for (let i = Math.max(0, x(0)); i < w; i++) {
      const from = Math.max(0, Math.floor(start * rate + i * step) * 4)
      if (from >= data.length) break
      const to = Math.min(data.length, Math.ceil(start * rate + (i + 1) * step) * 4)
      let peak = 0, low = 0, high = 0
      for (let j = from; j < to; j += 4) {
        peak = Math.max(peak, data[j])
        low = Math.max(low, data[j+1])
        high = Math.max(high, data[j+2], data[j+3])
      }
      const half = Math.round((mid - margin) * peak / 255)
      ctx.globalAlpha = (.52 + .46 * low / (low + high || 1)) * (i < marker ? .55 : 1)
      ctx.fillRect(i, mid - half, 1, Math.max(1, half * 2))
    }
    ctx.globalAlpha = 1
  }

  if (!grid) return
  const beat = 60 / grid.bpm
  const firstIndex = Math.ceil((start - grid.first) / beat)
  const lastIndex = Math.floor((start + span - grid.first) / beat)
  const spacing = beat / span * w
  ctx.font = '500 ' + (11 * scale) + 'px -apple-system, system-ui'
  for (let n = firstIndex; n <= lastIndex; n++) {
    const time = grid.first + n * beat
    if (time < 0) continue
    const at = x(time), bar = grid.bar && n % 4 === 0
    const anchor = n === 0 && detail
    ctx.fillStyle = bar ? red : ink
    if (!detail && !n) continue // One continuous marker is drawn over the list.
    ctx.globalAlpha = anchor && bar ? 1 : bar ? .50 : detail ? .18 : .11
    const inset = detail ? 0 : 6 * scale
    ctx.fillRect(at, inset, anchor && bar ? 2 * scale : Math.max(1, scale * .6), h - 2 * inset)
    if (detail === true && (anchor || (grid.bar && spacing > scale * 26))) {
      ctx.globalAlpha = 1
      ctx.fillText(anchor ? (bar ? 'First beat' : 'Beat') : String((n % 4 + 4) % 4 + 1),
        at + 7 * scale, 17 * scale)
    }
  }
  ctx.globalAlpha = 1
}
