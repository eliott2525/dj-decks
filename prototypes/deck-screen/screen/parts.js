// Small makers that the files of this folder share, and what the two players know about each other.
import { el } from '../core/stage.js'

export const $ = (name, ...inside) => el('div', { className: name }, ...inside)
export const T = (name, words = '') => el('span', { className: name, textContent: words })
/** A key on the glass. It works at the touch itself, so a jump counts from the moment of the finger. */
export function K(name, words, go) {
  const b = el('button', { type: 'button', className: `key ${name}`, tabIndex: -1 }, words)
  b.onpointerdown = (e) => { e.preventDefault(); go(e) }
  return b
}
/** Pixels of the display in one of the 1,280 steps across the panel. A CDJ-3000 has the same 1,280 x 720. */
export const unit = (canvas) => (canvas.closest('.screen')?.clientWidth ?? 1280) / 1280 * (window.devicePixelRatio || 1)

let master = null
/** The player that the other one follows: the one that has been playing the longest. It stays when nothing plays. */
export function masterOf(t) {
  const all = window.deck?.players ?? [], on = all.filter((p) => p.view(t).playing)
  if (!on.includes(master)) master = on[0] ?? (all.includes(master) ? master : all[0])
  return master
}
export const numberOf = (player) => (window.deck?.players.indexOf(player) ?? 0) + 1
