// The lists of tracks, laid out like a CDJ-3000 (manual, page 19): the kinds of lists on the left, the tracks in the middle, and on
// the right everything about the track you are on. The knob moves and loads. A finger can do the same.
import { CRATES, find, fitsKey, letterOf, nextLetters, shape, tracks } from '../core/library.js'
import { put } from '../core/list.js'
import { el, reach } from '../core/stage.js'
import { mini } from '../core/wave.js'
import { card, cover } from './cover.js'
import { icon } from './icons.js'
import { $, K, masterOf, numberOf, T } from './parts.js'

/** How long to hold before the screen asks. Short, because the question already protects the track that plays. */
const HOLD = 350
/** Two pushes for one, from a contact that bounces or a nervous hand, must not open a list and load from it. */
const BOUNCE = 300
const between = (x, least, most) => Math.max(least, Math.min(most, x))
const saved = (name, or) => { try { return localStorage.getItem(`deck-screen:${name}`) ?? or } catch { return or } }
const save = (name, value) => { try { localStorage.setItem(`deck-screen:${name}`, value) } catch { /* private window */ } }

/** Each kind of list. `names` gives a first list to choose from, and `of` the tracks behind a name. Without it, the tracks come at once. */
const KEYS = Array.from({ length: 24 }, (_, i) => `${1 + (i >> 1)}${i % 2 ? 'B' : 'A'}`)
const group = (get) => { const all = new Map(); for (const t of tracks) { const k = get(t); if (!all.has(k)) all.set(k, []); all.get(k).push(t.id) } return all }
const ARTISTS = group((t) => t.artist), TEMPOS = group((t) => String(Math.floor(t.bpm))), KEYED = group((t) => t.key)
const KINDS = {
  track: { words: 'Track', sort: 'title' },
  artist: { words: 'Artist', sort: 'title', names: [...ARTISTS.keys()].sort((a, b) => a.localeCompare(b)), of: ARTISTS },
  bpm: { words: 'BPM', sort: 'title', names: [...TEMPOS.keys()].sort((a, b) => a - b), of: TEMPOS },
  key: { words: 'Key', sort: 'bpm', names: KEYS.filter((k) => KEYED.has(k)), of: KEYED },
  playlist: { words: 'Playlist', sort: 'title', names: CRATES, of: new Map(CRATES.map((c) => [c, find({ crate: c })])) },
  matching: { words: 'Matching', sort: 'bpm' },
  history: { words: 'History', sort: null },
  added: { words: 'Added', sort: 'added' },
}
const HEADS = { title: 'Track', artist: 'Artist', bpm: 'BPM', key: 'Key' }
const LETTERS = [...'abcdefghijklmnopqrstuvwxyz'], DIGITS = [...'0123456789']
const played = new Set()

export function browser({ player, onload, onleave }) {
  const s = {
    on: 'browse', kind: 'track', name: null, sorts: {}, places: {}, ids: [], at: 0, top: 0, text: '',
    preview: saved('preview', '') === 'on', info: saved('info', 'on') === 'on',
    pressed: 0, entered: -BOUNCE, load: false, loadAt: 0, runs: 0, serial: player.serial, looks: '', drag: null, dragged: false, erase: 0, history: [],
  }
  // The top: back, what this list is, and two keys
  const back = K('back', icon('back'), () => up()), where = T('where'), typed = T('typed'), much = T('much')
  const preview = K('tool', 'Preview', () => { s.preview = !s.preview; save('preview', s.preview ? 'on' : ''); paint() }), info = K('tool', 'Info', () => { s.info = !s.info; save('info', s.info ? 'on' : ''); paint() })
  const head = $('head', $('source', icon('usb'), T('', 'USB')), back, where, typed, much, $('tools', preview, info))
  const side = Object.fromEntries(Object.entries(KINDS).map(([id, k]) => [id, K('kind', [icon(id), T('', k.words)], () => { s.kind = id; s.name = null; refresh(); paint() })]))
  const total = T('total')
  const heads = Object.fromEntries(Object.entries(HEADS).map(([by, words]) => [by, K(`cell ${by}`, [T('', words), by === 'title' ? total : null, T('arrow')].filter(Boolean), () => sortBy(by))]))
  const titles = $('titles', $('cell pre', T('', 'Preview')), Object.values(heads)), list = $('list'), letter = $('letter'), empty = $('empty'), rail = $('rail')
  const loadKey = K('load here', 'Load', () => {}), loadBig = K('load', [T('fill'), T('say', 'Load')], () => {}), about = card(loadBig)
  const inside = $('inside'), side2 = $('pane', about.root, inside)
  // Search
  const keys = new Map(), cell = (c, words = c.toUpperCase(), name = '') => { const k = K(`type ${name}`, T('', words), () => { if (!k.classList.contains('dead')) type(c) }); keys.set(c, k); return k }
  const board = $('board', $('line', DIGITS.map((c) => cell(c)), cell('delete', 'Delete', 'word')), $('line', LETTERS.slice(0, 13).map((c) => cell(c))), $('line', LETTERS.slice(13).map((c) => cell(c)), cell(' ', 'Space', 'word')))
  // The question before a track that plays is replaced
  const askArt = el('canvas', { className: 'art' }), askNow = T('ask-now'), askNext = T('ask-next'), no = K('answer', 'Cancel', () => answer(false)), yes = K('answer', 'Load', () => answer(true))
  const box = $('box', askNow, $('ask-track', askArt, askNext), $('answers', no, yes)), question = $('question', box)
  const root = $('browser', head, $('kinds', Object.values(side)), $('middle', titles, list, rail, letter, empty), side2, board, question)
  const rows = []
  const k = () => root.clientWidth / 1280

  const kind = () => KINDS[s.kind], naming = () => s.on === 'browse' && Boolean(kind().names) && s.name === null
  const place = () => s.on === 'search' ? 'search' : `${s.kind} ${s.name ?? ''}`
  const sort = () => s.sorts[place()] ?? { by: s.on === 'search' ? null : kind().sort, down: false }
  const length = () => naming() ? kind().names.length : s.ids.length
  const visible = () => Math.max(1, Math.floor(list.clientHeight / (48 * k())))

  function make(w) {
    const { by, down } = sort()
    let ids
    if (s.on === 'search') { ids = s.text ? find({ text: s.text, sort: by ?? 'title' }) : []; if (by) ids = find({ sort: by }).filter((id) => ids.includes(id)) }
    else if (s.kind === 'history') ids = by ? find({ sort: by }).filter((id) => s.history.includes(id)) : [...s.history]
    else if (s.kind === 'matching') ids = find({ near: { bpm: w.bpm, reach: .05 }, fits: w.track, sort: by })
    else if (s.name !== null) { const here = new Set(kind().of.get(s.name)); ids = find({ sort: by }).filter((id) => here.has(id)) }
    else ids = find({ sort: by })
    return down ? ids.reverse() : ids
  }
  /** Makes the list again. It only happens after a touch: an order that changes by itself puts another track under your finger. */
  function refresh() {
    s.pressed = 0; s.load = false
    const v = player.view(), w = v.with, kept = s.places[place()]
    if (naming()) {
      // Lists of tempos and keys begin at what plays now.
      const names = kind().names, now = s.kind === 'bpm' ? String(Math.floor(w.bpm)) : s.kind === 'key' ? w.track.key : null
      s.at = Math.max(0, names.indexOf(kept?.id ?? now)); s.top = s.at - (kept?.row ?? 3); return
    }
    s.ids = make(w)
    const old = kept ? s.ids.indexOf(kept.id) : -1
    s.at = Math.max(0, old); s.top = s.at - (old >= 0 ? kept.row : 0)
  }
  const keep = () => { const id = naming() ? kind().names[s.at] : s.ids[s.at]; if (id !== undefined) s.places[place()] = { id, row: s.at - s.top } }
  function sortBy(by) { if (naming()) return; const now = sort(); s.sorts[place()] = { by, down: now.by === by && !now.down }; delete s.places[place()]; refresh(); paint() }
  function open(name) { keep(); s.entered = performance.now(); s.name = name; refresh(); paint() }
  function up() { if (s.on === 'search' || s.name === null) { onleave(); return } keep(); s.name = null; refresh(); paint() }
  function type(c) {
    s.text = c === 'delete' ? s.text.slice(0, -1) : s.text + c
    if (c === 'delete') s.erase = performance.now() + 500
    delete s.places.search; refresh(); paint()
  }
  function load() {
    const id = s.ids[s.at]; s.pressed = 0; s.load = false
    if (naming() || id === undefined) return
    keep(); played.add(id); s.history = [id, ...s.history.filter((x) => x !== id)].slice(0, 100); player.load(id); onload()
  }

  /** Loads at once when nothing plays. Otherwise it asks first. */
  function request(v) { if (v.playing) ask(); else load() }
  function ask() {
    const id = s.ids[s.at]; s.pressed = 0; s.load = false; s.finger = false
    if (naming() || id === undefined) return
    s.question = { id, at: performance.now(), yes: true }
    question.classList.add('on'); put(askNow, `Player ${numberOf(player)} is playing. Replace the track?`); put(askNext, tracks[id].full); cover(askArt, tracks[id]); choose(true)
  }
  function choose(sure) { s.question.yes = sure; yes.classList.toggle('on', sure); no.classList.toggle('on', !sure) }
  function answer(sure) {
    // The end of the hold, or a contact that bounces, is no answer.
    if (!s.question || performance.now() - s.question.at < BOUNCE) return
    close(); if (sure) load()
  }
  function close() { s.question = null; question.classList.remove('on') }
  question.addEventListener('pointerdown', (e) => { if (e.target === question) answer(false) })

  // The finger. A row works when the finger leaves it, so the same touch never presses what comes in its place.
  function touchRow(at) {
    if (s.dragged || at >= length()) return
    if (naming()) { if (at === s.at) open(kind().names[at]); else { s.at = at; keep(); paint() } return }
    if (at !== s.at) { s.at = at; s.load = false; keep() } else if (!s.load) { s.load = true; s.loadAt = performance.now() }
    paint()
  }
  // A double tap must not load: the word takes a touch a moment after it came.
  loadKey.onclick = () => { if (s.load && !s.dragged && performance.now() - s.loadAt > 350) request(player.view()) }
  loadBig.onpointerdown = (e) => { e.preventDefault(); e.stopPropagation(); s.pressed = performance.now(); s.finger = true }
  root.addEventListener('pointerdown', () => { s.pressed = 0; s.dragged = false }, true)
  list.addEventListener('pointerdown', (m) => { s.drag = { y: m.clientY, top: s.top, high: list.clientHeight / visible() } })
  // A finger that moves pulls the list. The chosen row stays in sight, because the knob loads it.
  list.addEventListener('pointermove', (m) => {
    if (!s.drag || !m.buttons) return
    const far = m.clientY - s.drag.y
    if (!s.dragged && Math.abs(far) < 24 * k()) return
    s.dragged = true; s.load = false
    const n = visible()
    s.top = between(s.drag.top - Math.round(far / s.drag.high), 0, Math.max(0, length() - n)); s.at = Math.min(length() - 1, between(s.at, s.top, s.top + n - 1)); keep(); paint()
  })
  for (const e of ['pointerup', 'pointercancel', 'pointerleave']) root.addEventListener(e, () => { s.drag = null; s.erase = 0; if (s.finger) { release(player.view()); s.finger = false } })

  /** The knob or the finger lets go of Load. While a track plays, a push only says that it needs a hold. */
  function release(v) {
    if (!s.pressed) return
    s.pressed = 0
    if (naming()) { open(kind().names[s.at]); return }
    if (v.playing) { s.asked = performance.now(); return }
    load()
  }

  function row() {
    const small = el('canvas', { className: 'small' }), art = el('canvas', { className: 'art' }), r = { small, art, title: T('title'), artist: T('artist'), bpm: T('bpm'), key: T('key-of'), mark: icon('note') }
    r.e = $('row', $('pre', small, art), $('song', r.mark, r.title), r.artist, r.bpm, r.key)
    r.e.onclick = () => touchRow(r.at)
    list.append(r.e); rows.push(r); return r
  }
  /** The first row to show, so that the chosen one is in sight with `margin` rows around it. It only moves when it must. */
  const windowOf = (n, margin) => { const m = Math.min(margin, Math.floor((n - 1) / 2)); return between(between(s.top, s.at - (n - 1 - m), s.at - m), 0, Math.max(0, length() - n)) }

  function paint(v = player.view(), margin = 0) {
    const search = s.on === 'search', n = naming(), w = v.with, many = length(), pane = s.info && !search
    root.dataset.on = s.on
    root.classList.toggle('naming', n); root.classList.toggle('paned', pane); root.classList.toggle('previewed', s.preview && !n)
    preview.classList.toggle('on', s.preview); info.classList.toggle('on', s.info)
    for (const id in side) side[id].classList.toggle('on', id === s.kind)
    put(where, search ? 'Search' : s.name === null ? kind().words : `${s.kind === 'bpm' ? 'BPM ' : ''}${s.name}`)
    put(total, search && !s.text ? '' : many.toLocaleString('en'))
    const { by, down } = sort()
    for (const h in heads) { heads[h].classList.toggle('on', h === by && !n); heads[h].classList.toggle('down', h === by && down) }
    put(heads.title.firstChild, n ? kind().words : HEADS.title)

    const seen = visible(); s.top = windowOf(seen, margin)
    while (rows.length < seen) row()
    const now = new Set((window.deck?.players ?? []).map((p) => p.track.id)), with_ = w.track, master = masterOf(performance.now())
    // The rows share the whole height, so none is cut.
    list.style.setProperty('--row', `${list.clientHeight / seen}px`)
    const mark = n ? s.kind : 'note'
    rows.forEach((r, i) => {
      if (r.of !== mark) { r.of = mark; const next = icon(mark); r.mark.replaceWith(next); r.mark = next }
      r.e.hidden = i >= seen; r.at = s.top + i
      const there = r.at < many, chosen = there && r.at === s.at
      r.e.classList.toggle('none', !there); r.e.classList.toggle('on', chosen); r.e.classList.toggle('odd', r.at % 2 === 1); r.e.classList.toggle('loading', chosen && s.load)
      if (!there) { r.id = undefined; return }
      if (n) { const name = kind().names[r.at]; r.id = undefined; put(r.title, name); put(r.artist, ''); put(r.bpm, ''); put(r.key, String(kind().of.get(name).length)); r.e.classList.remove('live', 'was'); r.key.classList.toggle('fits', false); return }
      const id = s.ids[r.at], t = tracks[id]
      if (r.id !== id) { put(r.title, t.full); put(r.artist, t.artist); put(r.bpm, t.bpm.toFixed(1)); put(r.key, t.key) }
      const drawn = `${id} ${s.preview} ${r.small.clientWidth}`
      if (s.preview && r.drawn !== drawn) { mini(r.small, shape(t, 64)); cover(r.art, t) }
      r.id = id; r.drawn = drawn
      r.e.classList.toggle('live', now.has(id)); r.e.classList.toggle('was', played.has(id))
      // As on a CDJ: green when the key goes well with the track of the master.
      r.key.classList.toggle('fits', id !== with_.id && fitsKey(t, master?.track ?? with_))
    })
    if (s.load) rows[s.at - s.top]?.e.append(loadKey)
    rail.classList.toggle('more', many > seen); rail.style.setProperty('--seen', String(seen / many)); rail.style.setProperty('--from', String(s.top / many))
    put(empty, many ? '' : search ? 'Title, artist or BPM' : s.kind === 'history' ? 'No track played yet' : s.kind === 'matching' ? `Nothing goes with ${w.track.key} at ${w.bpm.toFixed(1)} BPM` : '')

    // The right side: the track you are on, or what is behind the name you are on
    about.root.hidden = n || !many; inside.hidden = !n
    if (pane && !n && many) about.show(tracks[s.ids[s.at]], master?.track)
    if (pane && n) { const name = kind().names[s.at]; if (inside.dataset.name !== s.kind + name) { inside.dataset.name = s.kind + name; inside.replaceChildren(...kind().of.get(name).slice(0, 14).map((id) => $('one', icon('note'), T('title', tracks[id].full)))) } }

    if (!search) return
    // The end of a long text is what you are typing.
    put(typed, (s.text.length > 22 ? `…${s.text.slice(-21)}` : s.text).toUpperCase()); put(much, s.text ? '' : '')
    if (s.lit === s.text) return
    s.lit = s.text
    const next = nextLetters(s.text)
    for (const [c, key] of keys) key.classList.toggle('dead', !(c === 'delete' ? s.text : c === ' ' ? s.text && !s.text.endsWith(' ') && s.ids.length > 1 && nextLetters(`${s.text} `).size : next.has(c)))
  }

  return {
    root,
    // For tests: what is on the screen now.
    get seen() { return { ...s, id: naming() ? undefined : s.ids[s.at], sort: sort(), naming: naming(), visible: visible() } },
    up() { if (s.question) close(); else up() },
    open(on, v) {
      // The text stays when you only looked at the waveform. After a load, a new search begins empty.
      if (s.serial !== player.serial) { s.text = ''; delete s.places.search }
      s.serial = player.serial; s.on = on; s.runs = 0; s.erase = 0; close()
      // The rows must be on the page to know how many fit.
      root.dataset.on = on
      if (!s.history.length) { s.history.push(player.track.id); played.add(player.track.id) }
      refresh(); paint(v)
    },
    knob(e, v) {
      const t = performance.now()
      if (s.question) { if (e.kind === 'turn') choose(e.steps > 0); else if (e.kind === 'down') answer(s.question.yes); return true }
      if (e.kind === 'turn') {
        s.pressed = 0; s.load = false
        const many = length()
        if (many) {
          const step = reach(e.rate, many)
          s.at = between(s.at + e.steps * step, 0, many - 1)
          const by = sort().by
          if (step > 1 && (naming() ? s.kind === 'artist' : by)) { put(letter, naming() ? kind().names[s.at][0].toUpperCase() : letterOf(s.ids[s.at], by)); s.runs = t }
        }
        paint(v, 2); keep()
      } else if (e.kind === 'down') s.pressed = t - s.entered < BOUNCE ? 0 : t
      else release(v)
      return true
    },
    frame(v, t) {
      const held = s.pressed && !naming() && length() && v.playing ? between((t - s.pressed) / HOLD, 0, 1) : 0
      if (held >= 1) { ask(); return }
      // The track stopped by itself, or somebody paused it: nothing is left to protect.
      if (s.question && !v.playing) close()
      if (s.erase && t > s.erase) { if (s.text) type('delete'); s.erase = s.text ? t + 110 : 0 }
      const mate = player.partner?.view(t), screen = root.closest('.screen'), looks = [player.serial, v.playing, v.with.track.id, v.with.bpm.toFixed(1), mate?.track.id, mate?.playing, screen?.dataset.panel, screen?.style.width].join()
      if (looks !== s.looks) { s.looks = looks; paint(v) }
      const bar = held.toFixed(3)
      if (bar !== s.bar) { s.bar = bar; root.style.setProperty('--held', bar) }
      put(loadBig.lastChild, v.playing ? 'Hold to load' : 'Load')
      loadBig.classList.toggle('asked', t - (s.asked ?? -9999) < 1200)
      root.classList.toggle('alarm', t - (s.asked ?? -9999) < 1200)
      letter.classList.toggle('on', t - s.runs < 450)
    },
  }
}
