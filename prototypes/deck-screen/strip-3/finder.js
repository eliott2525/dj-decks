// First sketch, to be replaced.
import { find } from '../core/library.js'
import { Rows } from '../core/list.js'
import { $ } from './parts.js'
export function finder({ player, onload }) {
  const box = $('list'), root = $('finder', box), rows = new Rows(box, { rowMm: 9.4, lead: 3 })
  let ids = [], at = 0
  return {
    root,
    open(on, v) { ids = find({}); at = 0; rows.show(ids, at, v.with) },
    knob(e, v) { if (e.kind === 'turn') { at = Math.max(0, Math.min(ids.length - 1, at + e.steps)); rows.show(ids, at, v.with) } else if (e.kind === 'up' && !v.playing) { player.load(ids[at]); onload() } return true },
    frame() {},
  }
}
