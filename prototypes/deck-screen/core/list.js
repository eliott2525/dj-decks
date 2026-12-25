// A list of thousands of tracks that only makes the rows you can see.
import { fitsKey, goesWith, shape, stretchTo, tracks } from './library.js'
import { mini } from './wave.js'
import { percent } from './player.js'

/** Writes words only when they changed, so a picture costs nothing when nothing moves. */
export function put(e, words) { if (e.textContent !== words) e.textContent = words }

/** Says at which ends of a line more is hidden, so that the look can fade them. */
export function fade(e) { e.dataset.more = `${e.scrollLeft > 2 ? 'left' : ''} ${e.scrollLeft < e.scrollWidth - e.clientWidth - 2 ? 'right' : ''}`.trim() }

/**
 * `root` must have a fixed height. `rowMm` is the height of a row, `lead` how many rows stay visible above the chosen one.
 * Each row has the parts .title .artist .mini .bpm .tempo .key: hide what you don't want with CSS.
 * The chosen row has the class `on`, a key that goes well with the playing track `fits`, and a track that goes with it in key and tempo `goes`.
 * With `ids.fits` (from `fitsFirst`), a line stands under the last of those.
 */
export class Rows {
  constructor(root, { rowMm = 10, lead = 2, onrow } = {}) { this.root = root; this.rowMm = rowMm; this.lead = lead; this.onrow = onrow; this.rows = []; this.top = 0; root.classList.add('rows') }

  /** How many rows fit. They share the whole height, so none is cut. */
  get visible() { return Math.max(1, Math.round(this.root.clientHeight / (this.rowMm * parseFloat(getComputedStyle(this.root).getPropertyValue('--mm'))))) }

  /** Shows `ids` with `chosen` (a place in that list) lit. `with_`: { track, bpm }, what plays now. */
  show(ids, chosen, with_) {
    const n = this.visible
    while (this.rows.length < n) this.rows.push(this.#row())
    this.rows.forEach((r, i) => { r.e.hidden = i >= n; r.e.style.height = `${100 / n}%` })
    this.top = this.free ?? Math.max(0, Math.min(chosen - Math.min(this.lead, n - 1), ids.length - n))
    this.top = Math.max(0, Math.min(this.top, ids.length - n))
    for (let i = 0; i < n; i++) this.#fill(this.rows[i], ids[this.top + i], this.top + i, this.top + i === chosen, with_)
    this.root.classList.toggle('fits-first', ids.fits > 0)
    this.root.style.setProperty('--seen', String(Math.min(1, n / Math.max(1, ids.length))))
    this.root.style.setProperty('--from', String(this.top / Math.max(1, ids.length)))
  }

  #row() {
    const e = document.createElement('div'), part = (name, tag = 'span') => { const x = document.createElement(tag); x.className = name; e.append(x); return x }
    e.className = 'row'
    const r = { e, title: part('title'), artist: part('artist'), mini: part('mini', 'canvas'), bpm: part('bpm'), tempo: part('tempo'), key: part('key') }
    if (this.onrow) e.addEventListener('click', () => { if (r.id !== undefined) this.onrow(r.at, r.id) })
    this.root.append(e)
    return r
  }

  #fill(r, id, at, on, now) {
    r.at = at
    r.e.classList.toggle('on', on)
    if (id === undefined) { r.id = undefined; r.e.classList.add('none'); return }
    const t = tracks[id]
    r.e.classList.remove('none')
    r.e.classList.toggle('fits', Boolean(now && fitsKey(t, now.track)))
    r.e.classList.toggle('goes', Boolean(now && goesWith(t, now)))
    r.e.classList.toggle('playing', Boolean(now && now.track.id === id))
    if (r.id !== id || r.wide !== r.mini.clientWidth) { r.id = id; r.wide = r.mini.clientWidth; put(r.title, t.full); put(r.artist, t.artist); put(r.bpm, String(t.bpm)); put(r.key, t.key); mini(r.mini, shape(t)) }
    const change = now ? stretchTo(t, now.bpm) : 0
    put(r.tempo, now ? percent(change, Math.abs(change) < .0995 ? 1 : 0) : '')
    r.e.classList.toggle('far', Math.abs(change) > .06)
  }
}
