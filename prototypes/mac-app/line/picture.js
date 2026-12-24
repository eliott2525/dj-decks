// The picture of a row: the piece of the music, and the beat lines behind it.
import { linesIn } from '../core/draw.js'
import { loudest, places } from '../core/music.js'
import { nearestOne } from '../core/grid.js'

/** Sizes of the list. The red line is the left edge of beat 0 in each picture: `LEFT` pixels from its start. */
export const PER = 32, NEAR = 250, WIDTH = 640, LEFT = 288, HIGH = 48
const REACH = 1600, one = [0, 0, 0], kept = new Map()

// The columns of the normal zoom are calculated once and kept: scrolling and pulling only draw.
function columns(t, beat) {
  const key = `${t.id}:${beat}`
  let k = kept.get(key)
  if (k && k.t === t) { kept.delete(key); kept.set(key, k); return k }
  k = { t, base: Math.round(beat * PER) - REACH, all: new Float32Array(REACH * 6), got: new Uint8Array(REACH * 2) }
  kept.set(key, k)
  if (kept.size > 260) kept.delete(kept.keys().next().value)
  return k
}
const TALL = [1, .8, .4]
/** Draws the music so that beat `at` stands on the red line. One closed shape for each tone. */
export function music(c, t, { beat, at, per, y, h, colors }) {
  const store = per === PER ? columns(t, beat) : null, start = at * per - LEFT, first = Math.floor(start), slip = first - start, n = WIDTH + 1, v = new Float32Array(n * 3)
  for (let i = 0; i < n; i++) {
    const col = first + i, k = store ? col - store.base : -1
    if (store && k >= 0 && k < REACH * 2) {
      if (!store.got[k]) { loudest(t, col / per, (col + 1) / per, one); store.all.set(one, k * 3); store.got[k] = 1 }
      v[i * 3] = store.all[k * 3]; v[i * 3 + 1] = store.all[k * 3 + 1]; v[i * 3 + 2] = store.all[k * 3 + 2]
    } else { loudest(t, col / per, (col + 1) / per, one); v.set(one, i * 3) }
  }
  const mid = y + h / 2
  colors.forEach((color, tone) => {
    const tall = TALL[tone] * h / 2
    c.fillStyle = color; c.beginPath(); c.moveTo(slip, mid)
    for (let i = 0; i < n; i++) { const a = v[i * 3 + tone] * tall; c.lineTo(i + slip, mid - a); c.lineTo(i + 1 + slip, mid - a) }
    for (let i = n - 1; i >= 0; i--) { const a = v[i * 3 + tone] * tall; c.lineTo(i + 1 + slip, mid + a); c.lineTo(i + slip, mid + a) }
    c.fill()
  })
}
/** The beat lines stay where they are while the music is pulled under them. `target` is the beat that belongs on the red line. */
export function beatLines(c, t, { target, per, y, h, colors }) {
  const from = target - LEFT / per
  for (const l of linesIn(t, t.grid, { from, per, w: WIDTH })) {
    if (Math.abs(l.x - LEFT) < 2) continue
    c.fillStyle = l.count === 1 ? colors.bar : colors.beat; c.fillRect(Math.round(l.x) - 1, y, 1, h)
  }
}
export const late = (t) => t.grid.ms * t.bpm / 60000
/** The places of an open row, or the one place of a closed row. */
export const spots = (t, open) => (open ? places(t) : [places(t)[1]])
/** The first beat that is shown for a place. `hold` keeps the bar that he pulled to the line, also when another bar is closer. */
export const shown = (t, beat, hold) => nearestOne(t.grid, hold.get(`${t.id}:${beat}`) ?? beat)
