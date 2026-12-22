// Drawing helpers. Every size is in real pixels, so the words stay readable on a phone.
export const C = { screen: '#1e2427', line: '#39444a', dim: '#7f8d93', text: '#dfe6e8', ours: '#22a866', wait: '#f3ab17', other: '#7b9df5', wrong: '#ff7d69', wave: '#a9b8be' }
export const still = matchMedia('(prefers-reduced-motion: reduce)')
export const $ = (s) => document.querySelector(s)
export const clamp = (v, a, b) => Math.min(b, Math.max(a, v))
export const soft = (x) => { x = clamp(x, 0, 1); return x * x * x * (10 + x * (6 * x - 15)) }

/** Draws on a canvas when its size or its content changes. `moves` tells if it must draw again and again. */
export function canvas(el, draw, moves) {
  const c = el.getContext('2d')
  let visible = false, w = 0, h = 0, waiting = false
  const paint = (t) => {
    waiting = false
    if (!w) return
    const d = Math.min(devicePixelRatio || 1, 2)
    if (el.width !== Math.round(w * d) || el.height !== Math.round(h * d)) { el.width = Math.round(w * d); el.height = Math.round(h * d) }
    c.setTransform(d, 0, 0, d, 0, 0)
    c.clearRect(0, 0, w, h)
    c.font = '13px B612, Verdana, sans-serif'; c.textAlign = 'left'; c.textBaseline = 'alphabetic'; c.lineJoin = 'round'; c.lineCap = 'round'; c.setLineDash([]); c.globalAlpha = 1
    draw(c, w, h, t)
    if (visible && moves?.()) again()
  }
  const again = () => { if (!waiting) { waiting = true; requestAnimationFrame(paint) } }
  new ResizeObserver(() => { w = el.clientWidth; h = el.clientHeight; again() }).observe(el)
  new IntersectionObserver(([e]) => { visible = e.isIntersecting; if (visible) again() }, { rootMargin: '80px' }).observe(el)
  document.fonts?.ready.then(again)
  return again
}
export function line(c, points, color, width = 2, dash = []) {
  c.beginPath(); c.setLineDash(dash)
  let pen = false
  for (const p of points) { if (!p) { pen = false; continue } pen ? c.lineTo(p[0], p[1]) : c.moveTo(p[0], p[1]); pen = true }
  c.strokeStyle = color; c.lineWidth = width; c.stroke(); c.setLineDash([])
}
export function dot(c, x, y, r, color, ring = C.screen) { c.beginPath(); c.arc(x, y, r, 0, 7); c.fillStyle = color; c.fill(); if (ring) { c.strokeStyle = ring; c.lineWidth = 2; c.stroke() } }
export function words(c, text, x, y, color = C.text, align = 'left', size = 13) { c.font = `${size}px B612, Verdana, sans-serif`; c.fillStyle = color; c.textAlign = align; c.fillText(text, x, y) }

/** Buttons where one is pressed in. */
export function choose(box, names, pick) {
  const all = names.map((name, i) => {
    const b = document.createElement('button')
    b.className = 'key'; b.textContent = name
    b.onclick = () => { all.forEach((o) => o.setAttribute('aria-pressed', o === b)); pick(i) }
    box.append(b)
    return b
  })
  all.forEach((b, i) => b.setAttribute('aria-pressed', i === 0))
  return (i) => all[i].click()
}
/** Runs once, when the reader gets near. */
export function near(el, f) {
  const o = new IntersectionObserver(([e]) => { if (e.isIntersecting) { o.disconnect(); f() } }, { rootMargin: '500px' })
  o.observe(el)
}
export function seen(el, f) {
  const o = new IntersectionObserver(([e]) => { if (e.isIntersecting) { o.disconnect(); f() } }, { threshold: 0.45 })
  o.observe(el)
}
