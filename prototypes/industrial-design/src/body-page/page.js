// Connects the buttons on the page to the 3D model.
import { make } from '../designs/body.js'
import { FIT } from '../kit/frame.js'
import { Stage } from '../viewer/stage.js'
import { HINTS } from './words.js'
import { FIRST, WHEELS } from './wheels.js'
import { Box3, Vector3 } from 'three'

const $ = (s, el = document) => el.querySelector(s), $$ = (s, el = document) => [...el.querySelectorAll(s)]
const viewer = $('.viewer'), hint = $('.hint'), sizes = JSON.parse($('#sizes').textContent)
const finger = matchMedia('(pointer: coarse)').matches, small = finger || matchMedia('(max-width: 760px)').matches
const press = (list, on) => list.forEach((b) => b.setAttribute('aria-pressed', on(b)))
const say = (words) => { const [title, text] = Array.isArray(words) ? words : [null, words]; hint.replaceChildren(...(title ? [Object.assign(document.createElement('strong'), { textContent: title }), ` ${text ?? ''}`] : [text])) }

const designs = new Map(), design = (w) => designs.get(w) ?? designs.set(w, make(w)).get(w)
const at = { wheel: FIRST, finish: design(FIRST).finishes[0].id, view: 'setup' }
let stage, home = HINTS[finger ? 'finger' : 'mouse']

const tall = () => stage.camera.aspect < 1
/** On a tall narrow screen we look more from above, so the boxes fill more of it. All wheels get the same distance, so you see which one is larger. */
function viewOf(name) {
  const v = { ...design(at.wheel).views[name], fit: FIT[name] }, open = stage.isOpen
  if (name === 'wheel') v.width = WHEELS.at(-1) * 1.25
  if (tall() && name === 'setup') Object.assign(v, { turn: -14, tilt: 52 })
  if (tall() && name === 'player') Object.assign(v, { turn: -16, tilt: 54 })
  if (open && ['player', 'mixer', 'setup'].includes(name)) Object.assign(v, { turn: v.turn * 0.75, tilt: tall() ? 46 : 38 })
  return v
}
const write = () => history.replaceState(null, '', `#${at.wheel}/${at.finish}/${at.view}`)
function read() {
  const [w, f, v] = location.hash.slice(1).split('/')
  if (!WHEELS.includes(+w)) return false
  Object.assign(at, { wheel: +w, finish: design(+w).finishes.some((x) => x.id === f) ? f : at.finish, view: design(+w).views[v] ? v : at.view })
  return true
}
function view(name, seconds = 0.9) { at.view = viewer.dataset.at = name; stage.look(viewOf(name), seconds); press($$('[data-view]'), (b) => b.dataset.view === name); write() }

/** You turned or zoomed the model yourself, so none of the view buttons fits any more. */
function moved() { viewer.dataset.at = 'free'; press($$('[data-view]'), () => false) }

/** Another wheel. The camera stays: only the boxes change. */
function wheel(w) {
  at.wheel = w; stage.change(design(w), at.finish)
  if (!stage.free) stage.look(viewOf(at.view), 0.45)
  press($$('[data-wheel]'), (b) => +b.dataset.wheel === w)
  $('.size b').textContent = `${sizes[w].w} × ${sizes[w].d} mm`
  write()
}
function finish(id) { at.finish = id; stage.finish(id); press($$('[data-finish]'), (b) => b.dataset.finish === id); write() }

let before = null // The view to go back to when the box closes.
function open(on) {
  const free = stage.free
  stage.open(on); press([$('[data-tool=open]')], () => on)
  home = on ? HINTS[finger ? 'openFinger' : 'open'] : HINTS[finger ? 'finger' : 'mouse']; say(home)
  if (on) { before = at.view; if (!free) margins(), view(at.view === 'mixer' ? 'mixer' : tall() ? 'player' : 'setup') } else if (!free) margins(), view(before ?? at.view)
}
/** The room that the largest box needs, so the camera never has to move when the wheel changes. */
function reach() {
  const all = new Map()
  for (const w of WHEELS) {
    const { size, w: wide, mixer, between } = design(w).params, step = wide / 2 + mixer.w / 2 + between
    for (const [id, x, half] of [['A', -step, wide / 2], ['M', 0, mixer.w / 2], ['B', step, wide / 2]]) {
      const b = new Box3(new Vector3(x - half, 0, -size.d / 2), new Vector3(x + half, size.h + 8, size.d / 2)); all.set(id, all.get(id)?.union(b) ?? b)
    }
  }
  return all
}
/** Builds the other two models while nobody touches anything, so that the first switch is quick too. */
function ahead() {
  let quiet = performance.now()
  for (const e of ['pointerdown', 'pointermove', 'scroll', 'keydown']) addEventListener(e, () => { quiet = performance.now() }, { passive: true, capture: true })
  const next = () => {
    const w = [...WHEELS].reverse().find((x) => x !== at.wheel && !stage.models.has(`body${x}`))
    if (!w) return
    if (performance.now() - quiet > 350 && !stage.tween && !stage.turning && !stage.held) stage.prepare(design(w))
    setTimeout(next, 200)
  }
  setTimeout(next, 500)
}

const margins = () => { // The words and the buttons lie on the model. Leave them free.
  const all = viewer.getBoundingClientRect(), over = matchMedia('(min-width: 901px)').matches, deck = all.bottom - $('.deck').getBoundingClientRect().top
  viewer.style.setProperty('--deck', `${deck}px`)
  stage.margin = over ? { top: stage.isOpen ? 60 : 44, bottom: deck + 24 } : { top: 8, bottom: 14 }
}

async function start() {
  try {
    await Promise.all(['500 20px "Hanken Grotesk"', '400 20px B612', '700 20px "B612 Bold"'].map((f) => document.fonts.load(f)))
    stage = new Stage($('canvas'), { small, keep: true, onHover: (c) => say(c ? [c.name, c.help] : home), onTurn: moved })
  } catch (e) {
    console.error(e); viewer.classList.add('flat'); $('.wait').textContent = 'The 3D model can’t be shown, because this browser has no WebGL. The drawings and the text below still work.'
    return
  }
  stage.reach = reach()
  const resize = stage.resize; stage.resize = () => { margins(); resize() }; margins()
  if (tall()) at.view = 'player'
  read(); wheel(at.wheel); finish(at.finish); view(at.view, 0); say(home)
  $('.wait').remove(); viewer.classList.add('ready')
  new IntersectionObserver(([e]) => { stage.paused = !e.isIntersecting; stage.draw() }).observe($('.stage')) // Outside the window there is nothing to draw.
  window.stage = stage; ahead()
}

const top = () => viewer.scrollIntoView({ behavior: matchMedia('(prefers-reduced-motion: reduce)').matches ? 'auto' : 'smooth', block: 'start' })
document.addEventListener('click', (e) => {
  const b = e.target.closest('button'); if (!b || !stage) return
  const d = b.dataset, on = b.getAttribute('aria-pressed') !== 'true', again = () => { if (!stage.free) view(at.view) }
  if (d.wheel) wheel(+d.wheel)
  if (d.show) { stage.paused = false; if (d.show === 'open') { if (!stage.isOpen) open(true) } else wheel(+d.show); top() }
  if (d.view) view(d.view)
  if (d.finish) finish(d.finish)
  if (d.zoom) { stage.zoom(+d.zoom); moved() }
  if (d.tool === 'open') open(on)
  if (d.tool === 'beside') { stage.beside(on); press([b], () => on); say(on ? HINTS.beside(sizes) : home); again() }
  if (d.tool === 'hand') { stage.handOnWheel(on); press([b], () => on); say(on ? HINTS.handOn(sizes) : home) }
  if (d.tool === 'club') { stage.setMood(on ? 'club' : 'day'); viewer.classList.toggle('club', on); press([b], () => on) }
  if (d.tool === 'full') document.fullscreenElement ? document.exitFullscreen() : viewer.requestFullscreen()
})
document.addEventListener('fullscreenchange', () => { const on = !!document.fullscreenElement, b = $('[data-tool=full]'); press([b], () => on); b.textContent = on ? 'Leave full screen' : 'Full screen' })
if (!viewer.requestFullscreen) $('[data-tool=full]').remove()
addEventListener('hashchange', () => { if (stage && read()) { wheel(at.wheel); finish(at.finish); view(at.view) } })

// One picture first, so the text is on the screen before the model is built.
requestAnimationFrame(() => setTimeout(start, 0))
