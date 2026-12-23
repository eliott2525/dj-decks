// Connects the buttons on the page to the 3D stage.
import designs from '../designs/index.js'
import { FIT } from '../kit/frame.js'
import { Stage } from '../viewer/stage.js'

const $ = (s, el = document) => el.querySelector(s), $$ = (s, el = document) => [...el.querySelectorAll(s)]
const viewer = $('.viewer'), hint = $('.hint'), small = matchMedia('(max-width: 760px), (pointer: coarse)').matches
const press = (list, on) => list.forEach((b) => b.setAttribute('aria-pressed', on(b)))
const first = small ? 'Drag to turn it. Press the keys, move the sliders, spin the wheel.' : 'Drag to turn it. Point at a control to see what it does, and try it.'
const say = (title, text) => { hint.replaceChildren(...(title ? [Object.assign(document.createElement('strong'), { textContent: title }), ` ${text ?? ''}`] : [text])) }

const at = { design: designs[0].id, finish: null, view: 'setup' }
function read() {
  const [d, f, v] = location.hash.slice(1).split('/')
  const design = designs.find((x) => x.id === d)
  if (!design) return false
  Object.assign(at, { design: d, finish: design.finishes.some((x) => x.id === f) ? f : null, view: design.views[v] ? v : 'setup' })
  return true
}
const write = () => history.replaceState(null, '', `#${at.design}/${at.finish}/${at.view}`)

let stage
const current = () => designs.find((d) => d.id === at.design)
/** The whole setup always fits in the window. On a tall narrow screen we look more from above, so it fills more of it. */
const viewOf = (name) => { const v = { ...current().views[name], fit: FIT[name] }, tall = stage.camera.aspect < 1.1; return tall && name === 'setup' ? { ...v, turn: v.turn * 0.7, tilt: 48 } : v }

function finishes() {
  const d = current(), box = $('.finishes')
  box.replaceChildren(...d.finishes.map((f) => { const b = document.createElement('button'); b.type = 'button'; b.dataset.finish = f.id; b.innerHTML = `<i style="background:${f.swatch}"></i>`; b.append(f.name); b.setAttribute('aria-pressed', f.id === at.finish); return b }))
}
function show(id, finish) {
  at.design = id
  const d = current(); at.finish = d.finishes.some((f) => f.id === finish) ? finish : d.finishes[0].id
  stage.show(d, at.finish); finishes()
  press($$('[data-design]'), (b) => b.dataset.design === id)
  document.fonts.load(`600 20px "${d.screen.font}"`).then(() => { for (const b of ['A', 'M', 'B']) stage.repaint(b); stage.draw() })
}
function view(name, seconds) { at.view = name; stage.look(viewOf(name), seconds); press($$('[data-view]'), (b) => b.dataset.view === name); write() }

async function start() {
  try {
    await Promise.all(designs.flatMap((d) => [500, 600].map((w) => document.fonts.load(`${w} 20px "${d.screen.font}"`))))
    stage = new Stage($('canvas'), { small, onHover: (c) => (c ? say(c.name, c.help) : say(null, first)) })
  } catch (e) {
    console.error(e); $('.wait').textContent = 'The 3D model can’t be shown: this browser has no WebGL. The pictures and the text below still work.'
    return
  }
  stage.margin = { top: 6, bottom: 56 }
  read(); show(at.design, at.finish); view(at.view, 0); say(null, first)
  $('.wait').remove(); viewer.classList.add('ready')
  // Outside the window there is nothing to draw.
  new IntersectionObserver(([e]) => { stage.paused = !e.isIntersecting; stage.draw() }).observe(viewer)
  window.stage = stage
}

const go = (id) => { show(id, null); view(at.view === 'setup' ? 'setup' : at.view) }
document.addEventListener('click', (e) => {
  const b = e.target.closest('button'); if (!b || !stage) return
  const d = b.dataset
  if (d.design) go(d.design)
  if (d.show) { go(d.show); view('setup', 0); viewer.scrollIntoView({ behavior: matchMedia('(prefers-reduced-motion: reduce)').matches ? 'auto' : 'smooth', block: 'start' }) }
  if (d.view) view(d.view)
  if (d.finish) { at.finish = d.finish; stage.finish(d.finish); finishes(); write() }
  if (d.zoom) stage.zoom(+d.zoom)
  if (d.tool === 'club') { const on = stage.mood !== 'club'; stage.setMood(on ? 'club' : 'day'); viewer.classList.toggle('club', on); b.setAttribute('aria-pressed', on) }
  if (d.tool === 'size') { const on = !stage.comparing; stage.compare(on); b.setAttribute('aria-pressed', on); view(on ? 'top' : 'setup') }
  if (d.tool === 'full') document.fullscreenElement ? document.exitFullscreen() : viewer.requestFullscreen()
})
document.addEventListener('fullscreenchange', () => { const on = !!document.fullscreenElement, b = $('[data-tool=full]'); b.setAttribute('aria-pressed', on); b.textContent = on ? 'Leave full screen' : 'Full screen' })
if (!viewer.requestFullscreen) $('[data-tool=full]').remove()
addEventListener('hashchange', () => { if (stage && read()) { show(at.design, at.finish); view(at.view) } })

// One frame first, so the text is on the screen before the model is built.
requestAnimationFrame(() => setTimeout(start, 0))
