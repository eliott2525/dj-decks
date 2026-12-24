// A list of tracks: choose with the mouse or the arrows, drag, and the actions of one track.
import { app, play } from '../core/store.js'
import { bpmOf, keySure, time } from '../core/library.js'
import { fit, list, pointer } from '../core/draw.js'
import { el } from '../core/stage.js'
import { ink, near, small } from './pictures.js'
import { shownKey } from './questions.js'

// The drag that goes on now. letGo() ends it, and nothing changes.
let drop = null
export const held = () => drop !== null
export const letGo = () => drop?.()

/**
 * rows({ box, compact, does, order })
 *   does   { wrong(t), add(ids), build(t), key(t), out(ids), first(ids), ask(t) }: an action that is missing has no button
 *   order  (ids, at) => {}  makes the rows movable
 *   drag   { start(ids), over(x, y) => bool, drop() => bool, end() }: other places where you can let go
 */
export function rows({ box, win, compact = false, does, order = null, drag }) {
  const wide = compact ? 130 : 190, close = compact ? 150 : 300, chosen = new Set(), late = new Set()
  let at = -1, anchor = -1, held = null
  const act = (label, k, f, cls = '') => el('button', { type: 'button', className: `plain act ${cls}`, tabIndex: -1, onclick: (e) => { e.stopPropagation(); f() } }, label, k && el('kbd', { textContent: k }))
  const make = () => {
    const r = el('div', { className: 'row-t', role: 'option' }), canvas = el('canvas'), look = el('canvas', { className: 'near', title: 'The clearest change of the sound. The red line is the first beat, as the app has it' }), place = el('i', { hidden: true }), name = el('strong'), by = el('span')
    const bpm = el('span', { className: 'num' }), key = el('button', { type: 'button', className: 'keyof', tabIndex: -1, title: 'Change the key', onclick: (e) => { e.stopPropagation(); does.key(r.t) } }), long = el('span', { className: 'num soft' })
    const wave = el('span', { className: 'wavebox', title: 'Click to play from here' }, canvas, place), state = el('span', { className: 'state' })
    r.ask = act('Answer its question', '↩', () => does.ask(r.t)); r.wrong = act('This is wrong', '↩', () => does.wrong(r.t)); r.first = act('Do this one first', '', () => does.first(mine(r)))
    r.more = [does.add && act('Add to a playlist', '', () => does.add(mine(r))), does.out && act('Take out', '⌫', () => does.out(mine(r))), does.build && act('Build from it', '', () => does.build(r.t))].filter(Boolean)
    r.n = compact && el('span', { className: 'num soft' })
    r.append(...[r.n, wave, el('span', { className: 'who' }, name, by), bpm, key, long, el('span', { className: 'does' }, look, state, r.ask, r.wrong, r.first, r.more)].flat().filter(Boolean))
    Object.assign(r, { canvas, look, place, name, by, bpm, key, long, state, wave })
    r.addEventListener('pointerdown', (e) => {
      if (e.button || e.target.closest('button')) return
      if (e.target.closest('.wavebox') && r.t.state === 'ready') { const t = r.t; play.start(t.id, pointer(e, wave).x / wide * t.beats) }
      const i = r.index
      if (e.shiftKey && anchor >= 0) range(anchor, i)
      else if (e.metaKey || e.ctrlKey) { chosen.has(r.t.id) ? chosen.delete(r.t.id) : chosen.add(r.t.id); at = anchor = i }
      else if (!chosen.has(r.t.id)) { chosen.clear(); chosen.add(r.t.id); at = anchor = i } else at = i
      me.redraw(); begin(e, r.t, e.shiftKey || e.metaKey || e.ctrlKey)
    })
    return r
  }
  const mine = (r) => (chosen.has(r.t.id) ? me.ids() : [r.t.id])
  const paint = (r, t, i) => {
    const on = chosen.has(t.id), ready = t.state === 'ready', asks = app.needs(t), key = ready ? shownKey(t) : '', keys = `${key}${key && !keySure(t) ? '?' : ''}`
    r.classList.toggle('on', on); r.setAttribute('aria-selected', String(on)); r.classList.toggle('later', !ready)
    if (r.n) r.n.textContent = i + 1
    r.name.textContent = r.name.title = t.name; r.by.textContent = t.artist; r.bpm.textContent = ready ? bpmOf(t) : ''; r.long.textContent = time(t.seconds)
    // Only when it changed: a click on an element that is made again in the middle would be lost.
    if (r.keys !== keys) { r.keys = keys; r.key.replaceChildren(key, ...(keys === key ? [] : [el('i', { textContent: '?', title: 'Not sure' })])); r.key.disabled = !key }
    r.state.textContent = asks ? 'Has a question' : t.state === 'work' ? 'Working on it' : ready ? '' : 'Waiting'
    r.ask.hidden = !asks; r.wrong.hidden = !ready || asks; r.first.hidden = ready; for (const b of r.more) b.hidden = !ready && b.textContent.startsWith('Build')
    if (r.t !== t || r.ready !== ready || r.grid !== t.grid) { if (r.t !== t || r.ready !== ready) r.canvas.hidden = true; r.look.hidden = true; r.t = t; r.ready = ready; r.grid = t.grid; late.add(r) } // the picture comes in the next frame, so that scrolling stays smooth
    r.place.hidden = play.id !== t.id || !play.on
  }
  // A track that waits has no waveform yet: a flat line.
  const draw = (c, t) => { if (t.state === 'ready') small(c, t, wide, 30); else { c.fillStyle = ink.glow; c.fillRect(0, 14.5, wide, 1) } }
  const l = list({ box, height: 48, make, paint })
  const range = (a, b) => { chosen.clear(); for (let i = Math.min(a, b); i <= Math.max(a, b); i++) if (l.items[i]) chosen.add(l.items[i].id); at = b }

  // ---- Drag: inside the list it changes the order, outside it is given to the page ----
  function begin(e, t, more) {
    letGo()
    const from = pointer(e, win), off = () => { removeEventListener('pointermove', move); removeEventListener('pointerup', end); removeEventListener('pointercancel', end); drop = null; const h = held; held = null; h?.tag.remove(); h?.line.remove(); return h }
    const move = (e) => {
      const p = pointer(e, win)
      if (!held) { if (Math.hypot(p.x - from.x, p.y - from.y) < 6) return; const ids = me.ids(); held = { ids, tag: el('div', { className: 'held', textContent: ids.length > 1 ? `${ids.length} tracks` : t.name }), line: el('div', { className: 'place-in', hidden: true }), at: null }; win.append(held.tag); if (order) box.firstChild.append(held.line); drag.start?.(ids) }
      held.y = pointer(e, box).y; held.tag.style.transform = `translate(${p.x + 14}px, ${p.y + 12}px)`
      const out = drag.over?.(e, p), q = pointer(e, box), inside = order && !out && q.x > 0 && q.y > -20 && q.y < box.clientHeight + 20
      held.at = inside ? Math.max(0, Math.min(l.items.length, Math.round((q.y + box.scrollTop) / 48))) : null
      held.line.hidden = held.at === null; held.line.style.top = `${(held.at ?? 0) * 48}px`
    }
    const end = (e) => {
      const h = off()
      if (!h) { if (!more && chosen.size > 1) { chosen.clear(); chosen.add(t.id); me.redraw() } return }
      if (e.type === 'pointerup' && !drag.drop?.(h.ids) && h.at !== null) order(h.ids, h.at)
      drag.end?.()
    }
    drop = () => { if (off()) drag.end?.() }
    addEventListener('pointermove', move); addEventListener('pointerup', end); addEventListener('pointercancel', end)
  }

  const me = {
    get items() { return l.items },
    ids: () => l.items.filter((t) => chosen.has(t.id)).map((t) => t.id),
    get one() { return chosen.size ? l.items[at] && chosen.has(l.items[at].id) ? l.items[at] : l.items.find((t) => chosen.has(t.id)) : null },
    set(items) { l.set(items); const all = new Set(items.map((t) => t.id)); for (const id of chosen) if (!all.has(id)) chosen.delete(id); at = items.findIndex((t) => chosen.has(t.id)); me.redraw() },
    redraw: () => l.redraw(),
    /** Draws all pictures again: the theme or the scale changed. */
    fresh() { for (const r of box.firstChild.children) if (r.t && !r.hidden) late.add(r) },
    pick(id) { at = anchor = l.items.findIndex((t) => t.id === id); chosen.clear(); if (at >= 0) { chosen.add(id); l.show(at) } l.redraw() },
    step(d, more = false) {
      if (!l.items.length) return
      const i = Math.max(0, Math.min(l.items.length - 1, chosen.size ? at + d : 0))
      if (more && anchor >= 0) range(anchor, i); else { chosen.clear(); chosen.add(l.items[i].id); at = anchor = i }
      l.show(i)
    },
    /** Moves the chosen tracks one place up or down. */
    move(d) { const ids = me.ids(), all = l.items.map((t) => t.id), a = all.indexOf(ids[0]), z = all.indexOf(ids.at(-1)); if (!ids.length || (d < 0 ? a === 0 : z === all.length - 1)) return; order(ids, d < 0 ? a - 1 : z + 2); at = l.items.findIndex((t) => chosen.has(t.id)); l.show(at) },
    clear() { const had = chosen.size; chosen.clear(); l.redraw(); return had > 0 },
    frame() {
      const stop = performance.now() + 5
      for (const r of late) { late.delete(r); if (r.hidden) { r.t = null; continue } r.canvas.hidden = false; draw(fit(r.canvas, wide, 30), r.t); if (r.ready) { r.look.hidden = false; near(fit(r.look, close, 36), r.t, close, 36) } if (performance.now() > stop) break }
      if (held && order) { if (held.y < 30) box.scrollTop -= 9; else if (held.y > box.clientHeight - 30) box.scrollTop += 9 }
      if (play.id === null) return
      const b = play.on ? play.at() : 0, i = l.items.findIndex?.((t) => t.id === play.id) ?? -1, r = i >= l.first && i < l.last ? l.row(i) : null
      if (r) { r.place.hidden = !play.on; if (play.on) r.place.style.transform = `translateX(${b / r.t.beats * wide}px)` }
    },
  }
  return me
}
