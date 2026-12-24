// Browse and Search. The knob does one thing here: it moves through the list. A finger does the rest.
// A track that plays is only replaced by a hold of the knob, or by a touch on the word Load.
import { CRATES, find, fitsFirst, letterOf, nextLetters, tracks } from '../core/library.js'
import { put, Rows } from '../core/list.js'
import { reach } from '../core/stage.js'
import { $, K, T } from './parts.js'

const HOLD = 600
/** Two pushes for one, from a contact that bounces or a nervous hand, must not open a list and load from it. */
const BOUNCE = 300
const VIEWS = { all: 'All tracks', fits: 'Fits now', lists: 'Playlists' }
/** The keys of the search. After the digits come a space, which begins the next word, and delete. */
const LETTERS = [...'abcdefghijklmnopqrstuvwxyz'], DIGITS = [...'0123456789']
const HEADS = { title: 'Track', artist: 'Artist', bpm: 'BPM', key: 'Key' }
const count = (n) => `${n.toLocaleString('en')} ${n === 1 ? 'track' : 'tracks'}`
const between = (x, least, most) => Math.max(least, Math.min(most, x))

export function finder({ player, onload }) {
  // The column on the left. An open playlist has its name under the word Playlists.
  const crateName = T('of'), side = Object.fromEntries(Object.entries(VIEWS).map(([id, words]) => [id, K('entry', [T('', words), id === 'lists' ? crateName : null].filter(Boolean), () => show(id))]))
  const heads = Object.fromEntries(Object.entries(HEADS).map(([by, words]) => [by, K(`by-${by}`, words, () => { s.sorts[s.view] = by; delete s.places[place()]; refresh(); paint() })]))
  // The rows, and what stands on them
  const list = $('list'), loadKey = K('load', 'Load', () => {}), loadBox = $('load-box', loadKey), letter = $('letter'), empty = $('empty')
  const names = $('names', CRATES.map((name) => { const e = $('row', T('title', name), T('many', count(find({ crate: name }).length))); e.onclick = () => { if (!s.dragged) enter(name) }; return e }))
  const box = $('tracks', list, loadBox, letter, empty)
  // Search: what you typed, and the keys
  const typed = T('typed'), many = T('many'), keys = new Map()
  const cell = (c, words = c.toUpperCase(), name = '') => { const k = K(name, T('', words), () => { if (!k.classList.contains('dead')) type(c) }); keys.set(c, k); return k }
  const board = $('board', $('line', LETTERS.slice(0, 13).map((c) => cell(c))), $('line', LETTERS.slice(13).map((c) => cell(c))), $('line last', DIGITS.map((c) => cell(c)), cell(' ', 'Next word', 'word'), cell('delete', 'Delete', 'word')))
  const help = T('help'), where = T('where'), foot = $('foot', $('text', typed, many), help, where)
  const root = $('finder', $('side', Object.values(side)), $('heads', Object.values(heads)), box, names, board, foot)

  const rows = new Rows(list, { rowMm: 9.4, onrow: (at) => touchRow(at) })
  const s = {
    on: 'browse', view: 'all', crate: '', sorts: { all: 'artist', fits: 'bpm', lists: 'artist' }, places: {},
    ids: [], at: 0, top: 0, basis: '', text: '', name: 0, nameTop: 0,
    pressed: 0, load: false, loadAt: 0, runs: 0, saidTill: 0, erase: 0, serial: player.serial, looks: '', drag: null, dragged: false,
  }

  // Which list
  const naming = () => s.on === 'browse' && s.view === 'lists' && !s.crate
  const sort = () => s.on === 'search' ? 'title' : s.sorts[s.view]
  const place = () => s.on === 'search' ? 'search' : `${s.view} ${s.crate}`
  function make(w) {
    if (s.on === 'search') return s.text ? find({ text: s.text, sort: 'title' }) : []
    if (s.view === 'all') return find({ sort: sort() })
    if (s.view === 'fits') return find({ near: { bpm: w.bpm, reach: .05 }, fits: w.track, sort: sort() })
    const ids = find({ crate: s.crate, sort: sort() })
    // By BPM and by key the list begins at what plays now, so what fits is near already.
    return sort() === 'bpm' || sort() === 'key' ? ids : fitsFirst(ids, w)
  }
  /** Makes the list again. It only happens after a touch: an order that changes by itself puts another track under your finger. */
  function refresh() {
    calm()
    if (naming()) return
    const w = player.view().with, by = sort()
    s.ids = make(w); s.basis = w.track.title
    const last = s.ids.length - 1, kept = s.places[place()], old = kept ? s.ids.indexOf(kept.id) : -1
    let at = old
    if (old < 0) {
      at = by === 'bpm' ? s.ids.findIndex((id) => tracks[id].bpm >= w.bpm - .05) : by === 'key' ? s.ids.findIndex((id) => tracks[id].key === w.track.key) : 0
      // Everything is slower than what plays now: the fastest is the nearest.
      if (at < 0) at = by === 'bpm' ? last : 0
    }
    s.at = Math.max(0, at); s.top = s.at - (old >= 0 ? kept.row : 2)
  }
  const keep = () => { if (s.ids.length) s.places[place()] = { id: s.ids[s.at], row: s.at - s.top } }
  /** Forgets a hold that was going on, the word Load, and what the line at the bottom said. */
  function calm() { s.pressed = 0; s.load = false; s.saidTill = 0 }

  function show(view) {
    // The names of the playlists are one touch away from an open one.
    if (view === 'lists' && s.view === 'lists') { if (s.crate) s.name = CRATES.indexOf(s.crate); s.crate = '' }
    s.view = view; refresh(); paint()
  }
  function enter(name) { s.entered = performance.now(); s.crate = name; s.name = CRATES.indexOf(name); refresh(); paint() }
  function type(c) {
    s.text = c === 'delete' ? s.text.slice(0, -1) : s.text + c
    if (c === 'delete') s.erase = performance.now() + 500
    delete s.places.search
    refresh(); paint()
  }
  function load() {
    const id = s.ids[s.at]
    calm()
    if (id === undefined) return
    keep(); player.load(id); onload()
  }

  // The finger. A row works when the finger leaves it, so the same touch never presses what comes in its place.
  function touchRow(at) {
    if (s.dragged) return
    // First touch: choose. Second: the word Load. A touch on that word loads.
    if (at !== s.at) { s.at = at; s.load = false; keep() } else if (!s.load) { s.load = true; s.loadAt = performance.now() }
    paint()
  }
  // A double tap must not load: the word takes a touch a moment after it came.
  loadKey.onclick = () => { if (s.load && !s.dragged && performance.now() - s.loadAt > 350) load() }
  const nameRows = () => Math.min(CRATES.length, Math.max(1, Math.floor(names.clientHeight / (9 * mm()))))
  const mm = () => parseFloat(getComputedStyle(root).getPropertyValue('--mm'))
  // Any touch ends a hold of the knob.
  root.addEventListener('pointerdown', () => { s.pressed = 0; s.saidTill = 0; s.dragged = false }, true)
  for (const e of [list, names]) {
    e.addEventListener('pointerdown', (m) => { const n = naming(); s.drag = { y: m.clientY, top: n ? s.nameTop : s.top, high: e.clientHeight / (n ? nameRows() : rows.visible) } })
    // A finger that moves pulls the list. The chosen row stays in sight, because the knob loads it.
    e.addEventListener('pointermove', (m) => {
      if (!s.drag || !m.buttons) return
      const far = m.clientY - s.drag.y
      if (!s.dragged && Math.abs(far) < 4 * mm()) return
      s.dragged = true; s.load = false
      const top = s.drag.top - Math.round(far / s.drag.high)
      if (naming()) { s.nameTop = between(top, 0, CRATES.length - nameRows()); s.name = between(s.name, s.nameTop, s.nameTop + nameRows() - 1) }
      else if (s.ids.length) { s.top = between(top, 0, Math.max(0, s.ids.length - rows.visible)); s.at = Math.min(s.ids.length - 1, between(s.at, s.top, s.top + rows.visible - 1)); keep() }
      paint()
    })
  }
  for (const kind of ['pointerup', 'pointercancel', 'pointerleave']) root.addEventListener(kind, () => { s.drag = null; s.erase = 0 })

  /** The first row to show, so that `at` is in sight with `margin` rows around it. It only moves when it must. */
  const windowOf = (top, at, n, length, margin) => { const m = Math.min(margin, Math.floor((n - 1) / 2)); return between(between(top, at - (n - 1 - m), at - m), 0, Math.max(0, length - n)) }

  /** Which tracks sound now: this player and the other one. */
  function sounding(v) {
    const out = new Map(), all = window.deck?.players ?? [], mark = (p, x) => { if (x?.playing) out.set(x.track.id, all.length > 1 ? `▶ ${all.indexOf(p) + 1}` : '▶') }
    mark(player.partner, player.partner?.view()); mark(player, v)
    return out
  }

  /** The thin line on the right says which part of the list you see. */
  function rail(e, top, seen, length) { e.classList.toggle('more', length > seen); e.style.setProperty('--seen', String(seen / length)); e.style.setProperty('--from', String(top / length)) }

  function paint(v = player.view(), margin = 0) {
    const search = s.on === 'search', n = naming()
    root.dataset.on = s.on; root.classList.toggle('naming', n); root.classList.toggle('none', !n && !s.ids.length)
    for (const id in side) side[id].classList.toggle('on', id === s.view)
    for (const by in heads) heads[by].classList.toggle('on', by === sort())
    put(crateName, s.view === 'lists' ? s.crate : '')
    if (n) {
      const seen = nameRows()
      s.nameTop = windowOf(s.nameTop, s.name, seen, CRATES.length, margin)
      names.childNodes.forEach((e, i) => { e.hidden = i < s.nameTop || i >= s.nameTop + seen; e.classList.toggle('on', i === s.name) })
      rail(names, s.nameTop, seen, CRATES.length)
      put(where, `${CRATES.length} playlists`)
    } else {
      s.top = rows.free = windowOf(s.top, s.at, rows.visible, s.ids.length, margin)
      rows.show(s.ids, s.at, v.with)
      rail(list, s.top, rows.visible, s.ids.length)
      const now = sounding(v)
      for (const r of rows.rows) {
        const mark = now.get(r.id) ?? '', t = tracks[r.id]
        if (r.title.dataset.mark !== mark) r.title.dataset.mark = mark
        // The name of the mix is short and quieter than the title, and the first to be cut.
        if (t && t.full !== t.title && r.title.textContent === t.full) r.title.replaceChildren(t.title, T('mix', t.mix.replace(' Mix', '')))
      }
      loadBox.style.top = `${(s.at - s.top) / rows.visible * 100}%`; loadBox.style.height = `${100 / rows.visible}%`
      letter.classList.toggle('high', s.at - s.top >= rows.visible / 2)
      put(empty, s.ids.length ? '' : search ? 'Touch the first letters of a title or an artist' : `No track fits ${v.with.track.key} at ${v.with.bpm.toFixed(1)} BPM`)
      put(where, search ? '' : s.view === 'all' ? `All ${count(s.ids.length)}` : `${s.view === 'fits' ? `Goes with ${s.basis}` : s.crate}, ${count(s.ids.length)}`)
    }
    loadBox.classList.toggle('on', s.load && !n)
    if (!search) return
    // The end of a long text is what you are typing.
    put(typed, (s.text.length > 14 ? `…${s.text.slice(-13)}` : s.text).toUpperCase()); put(many, s.text ? count(s.ids.length) : count(tracks.length))
    if (s.lit === s.text) return
    // A key is lit when it leads to a track.
    s.lit = s.text
    const next = nextLetters(s.text)
    for (const [c, k] of keys) k.classList.toggle('dead', !(c === 'delete' ? s.text : c === ' ' ? s.text && !s.text.endsWith(' ') && s.ids.length > 1 && nextLetters(`${s.text} `).size : next.has(c)))
  }

  return {
    root,
    // For tests: what is on the screen now.
    get seen() { return { ...s, id: s.ids[s.at], sort: sort(), naming: naming(), visible: rows.visible } },
    open(on, v) {
      // The text stays when you only looked at the waveform. After a load, a new search begins empty.
      if (s.serial !== player.serial) { s.text = ''; delete s.places.search }
      s.serial = player.serial; s.on = on; s.runs = 0; s.erase = 0
      // The rows must be on the page to know how many fit.
      root.dataset.on = on
      refresh(); paint(v)
    },
    knob(e, v) {
      const t = performance.now()
      if (e.kind === 'turn') {
        calm()
        if (naming()) s.name = between(s.name + e.steps, 0, CRATES.length - 1)
        else if (s.ids.length) {
          const step = reach(e.rate, s.ids.length)
          s.at = between(s.at + e.steps * step, 0, s.ids.length - 1)
          if (step > 1) { put(letter, letterOf(s.ids[s.at], sort())); s.runs = t }
        }
        paint(v, 2); if (!naming()) keep()
      } else if (e.kind === 'down') s.pressed = t - (s.entered ?? -BOUNCE) < BOUNCE ? 0 : t
      else if (s.pressed) {
        s.pressed = 0
        if (naming()) enter(CRATES[s.name])
        else if (!s.ids.length) return true
        // What counts is what is true now, not when the knob went down.
        else if (v.playing) { s.load = false; s.saidTill = t + 4000; paint(v) } else load()
      }
      return true
    },
    frame(v, t) {
      const held = s.pressed && !naming() && s.ids.length ? between((t - s.pressed) / HOLD, 0, 1) : 0
      if (held >= 1) { load(); return }
      if (s.erase && t > s.erase) { if (s.text) type('delete'); s.erase = s.text ? t + 110 : 0 }
      // The tempo, a start or a stop change what the rows say, never their order.
      const mate = player.partner?.view(t), screen = root.closest('.screen'), looks = [player.serial, v.playing, v.with.track.id, v.with.bpm.toFixed(1), mate?.track.id, mate?.playing, screen?.dataset.panel, screen?.style.width].join()
      if (looks !== s.looks) {
        s.looks = looks
        // An empty list has no order that could change under a finger, and what it says must be true.
        if (s.on === 'browse' && s.view === 'fits' && !s.ids.length) refresh()
        paint(v)
      }
      const bar = v.playing ? held.toFixed(3) : '0'
      if (bar !== s.bar) { s.bar = bar; list.style.setProperty('--held', bar) }
      letter.classList.toggle('on', t - s.runs < 450)
      const alarm = t < s.saidTill
      foot.classList.toggle('alarm', alarm)
      put(help, alarm ? 'A track is playing. Hold the knob to replace it' : naming() ? 'Push the knob to open' : !s.ids.length ? '' : v.playing ? 'Hold the knob to load' : 'Push the knob to load')
    },
  }
}
