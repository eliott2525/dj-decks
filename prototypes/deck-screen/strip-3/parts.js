// Small makers that the files of this folder share.
import { el } from '../core/stage.js'

export const $ = (name, ...inside) => el('div', { className: name }, ...inside)
export const T = (name, words = '') => el('span', { className: name, textContent: words })
/** A key on the glass. It works at the touch itself, so a jump counts from the moment of the finger. */
export function K(name, words, go) {
  const b = el('button', { type: 'button', className: `key ${name}`, tabIndex: -1 }, words)
  b.onpointerdown = (e) => { e.preventDefault(); go(e) }
  return b
}
