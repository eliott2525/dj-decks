// Drawing waveforms on a canvas. Each design brings its own colours.
import { lines } from './grid.js'
import { loudest, overview } from './music.js'

/** The scale of the window on the page. stage.js keeps it. */
export const view = { scale: 1 }

/** Makes a canvas sharp for its size, clears it, and gives its context in ordinary pixels. */
export function fit(canvas, w, h) {
  const d = Math.min(3, (window.devicePixelRatio || 1) * Math.max(1, view.scale)), W = Math.round(w * d), H = Math.round(h * d)
  if (canvas.width !== W || canvas.height !== H) { canvas.width = W; canvas.height = H; canvas.style.width = `${w}px`; canvas.style.height = `${h}px` }
  const c = canvas.getContext('2d')
  c.setTransform(d, 0, 0, d, 0, 0); c.clearRect(0, 0, w, h)
  return c
}
/** Where the pointer is inside an element, in pixels of the design (1512 x 860), whatever the scale of the page. */
export function pointer(e, el) { const r = el.getBoundingClientRect(); return { x: (e.clientX - r.left) / view.scale, y: (e.clientY - r.top) / view.scale } }

const one = [0, 0, 0]
/**
 * A piece of a track, close by.
 *   from      the beat at x = 0           per     pixels for one beat
 *   x y w h   where on the canvas         colors  { low, mid, high }: three css colours, drawn in this order
 *   mirror    true: up and down from the middle. false: up from the bottom
 *   step      pixels for one column (1 is a closed shape, 3 with `gap` 1 gives bars)
 */
export function wave(c, track, { from, per, x = 0, y = 0, w, h, colors, mirror = true, step = 1, gap = 0 }) {
  const base = mirror ? y + h / 2 : y + h, tall = mirror ? h / 2 : h, paths = [colors.low, colors.mid, colors.high]
  const n = Math.ceil(w / step), all = new Float32Array(n * 3)
  // The columns stick to the music, so that nothing shimmers while the picture moves.
  const first = Math.floor(from * per / step), slip = first * step - from * per
  for (let i = 0; i < n + 1 && i < n; i++) { const b = (first + i) * step / per; loudest(track, b, b + step / per, one); all.set(one, i * 3) }
  paths.forEach((color, k) => {
    if (!color) return
    c.fillStyle = color; c.beginPath()
    for (let i = 0; i < n; i++) { const v = all[i * 3 + k] * [1, .8, .62][k] * tall; if (v > .3) c.rect(x + i * step + slip, base - v, step - gap, mirror ? v * 2 : v) }
    c.fill()
  })
}
/** The whole track in a small space. `done` (0 to 1) draws the part after it in `rest`. */
export function whole(c, track, { x = 0, y = 0, w, h, colors, mirror = true, step = 2, gap = .5 }) {
  const n = Math.floor(w / step), all = overview(track, n), base = mirror ? y + h / 2 : y + h, tall = mirror ? h / 2 : h
  ;[colors.low, colors.mid, colors.high].forEach((color, k) => {
    if (!color) return
    c.fillStyle = color; c.beginPath()
    for (let i = 0; i < n; i++) { const v = all[i * 3 + k] * [1, .8, .62][k] * tall; if (v > .3) c.rect(x + i * step, base - v, step - gap, mirror ? v * 2 : v) }
    c.fill()
  })
}
/** The lines of a grid that fall in a piece: [{ x, count, beat }]. Draw them as your design wants. */
export const linesIn = (track, grid, { from, per, w, x = 0 }) => lines(grid, from, from + w / per, track.bpm).map((l) => ({ ...l, x: x + (l.beat - from) * per }))
export const css = (name, el = document.documentElement) => getComputedStyle(el).getPropertyValue(name).trim()
/** Reads a set of colours from css names: colorsOf({ low: '--low' }). Call it again when the theme changes. */
export const colorsOf = (names) => Object.fromEntries(Object.entries(names).map(([k, v]) => [k, css(v)]))

/**
 * A long list that only builds the rows you can see.
 *   list({ box, height, make: () => element, paint: (element, item, index) => {} })
 *   .set(items)  .show(index)  .redraw()  .first  .last
 */
export function list({ box, height, make, paint }) {
  const space = document.createElement('div'), pool = []
  space.style.position = 'relative'; box.append(space)
  const me = { items: [], first: 0, last: 0, height,
    set(items) { me.items = items; space.style.height = `${items.length * height}px`; me.redraw() },
    redraw() {
      me.first = Math.max(0, Math.floor(box.scrollTop / height) - 1); me.last = Math.min(me.items.length, Math.ceil((box.scrollTop + box.clientHeight) / height) + 1)
      const need = Math.max(0, me.last - me.first)
      while (pool.length < need) { const el = make(); el.style.position = 'absolute'; el.style.left = el.style.right = '0'; el.style.height = `${height}px`; space.append(el); pool.push(el) }
      // Each item keeps the same element while you scroll: what you hold with the pointer never changes under your hand.
      pool.forEach((el) => { el.hidden = true })
      for (let i = me.first; i < me.last; i++) { const el = pool[i % pool.length]; el.hidden = false; el.style.top = `${i * height}px`; el.index = i; paint(el, me.items[i], i) }
    },
    show(i) { const top = i * height; if (top < box.scrollTop) box.scrollTop = top; else if (top + height > box.scrollTop + box.clientHeight) box.scrollTop = top + height - box.clientHeight; me.redraw() },
    /** The element of a row that is visible now, or undefined. */
    row: (i) => pool.find((el) => !el.hidden && el.index === i),
  }
  box.addEventListener('scroll', () => me.redraw(), { passive: true })
  return me
}
