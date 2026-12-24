// The design "Ask". The app works alone. When it needs you, it asks one question, and one key answers it.
import { app, play } from '../core/store.js'
import { SAMPLE, allKeys, bpmOf, keyName, keyOf, keySure, keysFit, search, time } from '../core/library.js'
import { barLength, nearestOne } from '../core/grid.js'
import { css, fit, pointer } from '../core/draw.js'
import { places } from '../core/music.js'
import { WIDE, el, keys, lights, stage } from '../core/stage.js'
import { about, bar, kick, minutes, names, order, shownKey, speed, tone } from './questions.js'
import { ink, piece, readInk, small, wall, wheel } from './pictures.js'
import { held, letGo, rows } from './rows.js'

const BAND = 452, count = (n) => n.toLocaleString('en-US'), many = (n, one, more = `${one}s`) => `${count(n)} ${n === 1 ? one : more}`
const gb = (n) => `${n < 10 ? Math.round(n * 10) / 10 : Math.round(n)} GB`
const long = (s) => { const m = Math.max(1, Math.round(s / 60)); return m < 60 ? `${m} min` : `${Math.floor(m / 60)} h ${m % 60} min` }
const button = (label, f, { k = '', main = false, ...more } = {}) => el('button', { type: 'button', className: main ? 'main' : 'plain', onclick: f, ...more }, label, k && el('kbd', { textContent: k }))

let win, body, nav, field, empty, said, back, right, page = {}, shelf = null
let sort = 'new', words = '', listAt = null
// Your answers of this visit, so that Undo can show the question again with your answer.
let ask = { solo: null, from: null, later: [], trail: [] }
let build = { list: null, no: new Set(), today: new Set() }
// One press too many must do nothing. After a click opened a page, a second click is ignored for 300 ms. After the last question, digits are ignored for a second.
let clickAt = 0, deafClicks = 0, digitAt = 0, deafDigits = 0, toggled = 0
const calm = matchMedia('(prefers-reduced-motion: reduce)')

// ---- The frame of the window ----
function mount(w) {
  win = w; readInk()
  // On a Mac, a click on a button doesn't take the focus. So Enter always belongs to the page.
  win.addEventListener('mousedown', (e) => { if (e.target.closest('button')) { e.preventDefault(); if (document.activeElement?.tagName === 'INPUT') document.activeElement.blur() } })
  let skip = false
  win.addEventListener('pointerdown', (e) => { skip = performance.now() < deafClicks; if (skip) e.stopPropagation() }, true)
  win.addEventListener('click', (e) => { if (!e.detail) return; if (skip) e.stopPropagation(); else clickAt = performance.now() }, true)
  nav = Object.fromEntries([['home', 'Now'], ['tracks', 'Tracks'], ['lists', 'Playlists'], ['stick', 'Stick']].map(([id, label]) => [id, el('button', { type: 'button', textContent: label, onclick: () => { ask.solo = null; go(id) } })]))
  field = el('input', { type: 'text', placeholder: 'Search, or just type', spellcheck: false, aria: { label: 'Search all tracks' }, oninput: () => look(field.value) })
  empty = el('button', { type: 'button', textContent: '×', aria: { label: 'Clear the search' }, onclick: () => { field.value = ''; look('') } })
  body = el('div'); said = el('span', { className: 'said', role: 'status' }); back = button('Undo', undo, { k: '⌘Z' }); right = el('div')
  win.append(el('div', { className: 'top' }, lights(), el('nav', { className: 'nav', aria: { label: 'Pages' } }, Object.values(nav)), el('div', { className: 'find' }, field, empty)), body, el('div', { className: 'foot' }, el('div', {}, back, said), right))
  app.on(heard)
  // One table for all keys: first the page, then what works everywhere, then typing.
  keys(new Proxy({}, { get: (_, k) => (typeof k === 'string' ? handler(k) : undefined) }))
  return { moment, frame: (now) => page.frame?.(now), own: (id) => { ask.from = 'tracks'; wrong(app.track(id)) } }
}
const everywhere = { 'mod+f': () => { field.focus(); field.select() }, 'mod+z': () => undo(), 'mod+n': () => newList(), Escape: () => (words ? (field.value = '', look('')) : page.name !== 'home' && go('home')) }
function handler(k) {
  if (k[0] === '!') {
    if (k === '!mod+f') return everywhere['mod+f']
    if (document.activeElement !== field) return undefined
    return { '!ArrowDown': down, '!Enter': down, '!Escape': () => { field.value = ''; field.blur(); look('') } }[k]
  }
  if (k === 'Escape' && held()) return letGo
  if (shelf) return shelf.keys[k] ?? (k === 'mod+z' ? undefined : () => {})
  if (/^\d$/.test(k)) { const now = performance.now(); if (now < deafDigits) return () => { deafDigits = Math.max(deafDigits, now + 500) }; digitAt = now }
  const f = page.keys?.[k] ?? everywhere[k]
  // Just start typing: the letter goes into the search field. On a question only its own keys work.
  return f ?? (!page.asks && /^[\p{L}\p{N}]$/u.test(k) ? () => { field.focus(); field.setSelectionRange(field.value.length, field.value.length); return false } : undefined)
}
function down() { field.blur(); if (page.rows) page.rows.step(0) }
function look(text) {
  words = text
  if (page.name !== 'tracks') { listAt = page.name === 'ask' || page.name === 'key' ? null : page.name; go('tracks') } else if (!text && listAt) { const to = listAt; listAt = null; go(to); if (document.activeElement === field) field.focus() } else { page.search(); cross() }
}

/** Shows a page. The one before leaves on top of it, and never waits for the next key. */
function show(next, leaving = false) {
  const now = performance.now()
  letGo(); shelf?.close()
  if (now - clickAt < 50) deafClicks = now + 300
  if (page.asks && !next.asks && now - digitAt < 50) deafDigits = now + 1000
  field.placeholder = next.asks ? 'Search' : 'Search, or just type'
  for (const old of body.querySelectorAll('.leaving')) old.remove()
  const old = page.el
  if (play.on && !next.keeps) play.stop()
  page = next; body.append(page.el)
  if (old) { if (leaving && !app.still && !calm.matches) { old.classList.add('leaving'); setTimeout(() => old.remove(), 290) } else old.remove() }
  right.replaceChildren(...(page.foot ?? []).filter(Boolean)); top(); page.after?.()
}
function top() {
  cross()
  const open = page.name === 'ask' && ask.solo === null && app.track(page.id) && !app.needs(app.track(page.id)), n = app.todo.length + open, at = { ask: ask.solo === null ? 'home' : ask.from ?? 'tracks', key: 'tracks', build: 'lists' }[page.name] ?? page.name
  nav.home.textContent = n ? many(n, 'question') : 'Now'
  for (const [id, b] of Object.entries(nav)) id === at ? b.setAttribute('aria-current', 'page') : b.removeAttribute('aria-current')
  back.hidden = !app.canUndo
}
/** The × is only there when there is something to clear. */
const cross = () => { empty.hidden = !field.value }
function say(text) { said.textContent = text; back.hidden = !app.canUndo }
const go = (name) => show(pages[name]())
const again = () => go(page.name)

// While a moment is being set up, the old page must not draw a half ready store.
let setting = false
const scene = app.scene
app.scene = (name) => { setting = true; try { scene(name) } finally { setting = false } }
function heard(what, more) {
  if (setting) return
  if (what === 'theme' || what === 'size') { readInk(); page.draw?.(); page.rows?.fresh(); return }
  if (what === 'scene' || what === 'play' || !page.el) return
  if (what === 'undo') { back.hidden = !app.canUndo; return }
  if (what === 'scan' && app.scan?.files === 0) return go('home')
  if (what === 'stick' && app.stick.state === 'check' && !['home', 'stick'].includes(page.name)) say(`The stick ${app.stick.name} is in.`)
  page.update?.(what, more); top()
}
function moment(name) {
  // What was begun in one moment never changes anything in the next.
  letGo(); shelf?.close(); deafClicks = deafDigits = 0
  ask = { solo: null, from: null, later: [], trail: [] }; build = { list: null, no: new Set(), today: new Set() }
  words = field.value = ''; listAt = null; sort = 'new'; seen = false; some = false; listsAt = 0; openList = app.playlists[0]?.id; say('')
  if (name === 'doubt') nextQuestion()
  else if (name === 'key') key(app.track(SAMPLE.key), 'tracks')
  else go({ empty: 'home', adding: 'home', analysing: 'home', list: 'tracks', playlist: 'lists' }[name] ?? 'stick')
}

// ---- One page: a sentence, a band or answers, and what you can do ----
const head = (title, sub, side) => el('header', { className: 'head' }, el('div', { className: 'left' }, typeof title === 'string' ? el('h1', { textContent: title, title }) : title, el('p', { className: 'sub' }, sub)), side)
/**
 * The question. answers: [{ label, note, paint(c, w, h) or body, act, line, beat, per, loop, stay, on }]. The keys 1 to 9 answer it.
 * Pointing at an answer, or Space, plays its loop.
 */
function question({ name, id = null, title, sub, side = null, answers, was = -1, foot = [], keys: more = {}, update, after }) {
  const wideRow = answers.length > 7 // more than fit next to each other: they keep a readable width, and the row scrolls
  const gap = answers.length === 2 || answers.length === 4 ? 4 : 3, w = wideRow ? 236 : Math.floor((WIDE - gap * (answers.length - 1)) / answers.length)
  let active = -1
  const cells = answers.map((a, i) => {
    const canvas = a.paint && el('canvas'), now = a.beat !== undefined && el('i', { className: 'now' }), line = a.line && el('i', { className: 'line' })
    if (line) line.style.left = `${a.line(w)}px`
    const e = el('button', { type: 'button', className: `answer${i === was ? ' was' : ''}`, onclick: (e) => press(i, e) }, el('span', { className: 'pic' }, canvas, a.body, now), line,
      el('span', { className: 'keyface' }, el('span', { className: 'digit', textContent: i < 9 ? i + 1 : '' }), el('span', { className: 'words' }, el('strong', { textContent: a.label }), el('span', { textContent: i === was ? 'Your answer before' : a.note ?? '' }))))
    if (a.on !== undefined) e.setAttribute('aria-pressed', String(a.on))
    if (a.beat !== undefined) { e.addEventListener('pointerenter', () => listen(i)); e.addEventListener('pointerleave', () => { if (active === i) quiet() }) }
    return Object.assign(e, { canvas, now })
  })
  const quiet = () => { active = -1; for (const c of cells) { c.classList.remove('on'); if (c.now) c.now.style.opacity = 0 } if (play.on) play.stop() }
  const listen = (i) => { if (active === i) return; quiet(); active = i; if (wideRow) cells[i].scrollIntoView({ block: 'nearest', inline: 'nearest' }); cells[i].classList.add('on'); if (answers[i].beat !== undefined) play.start(id, answers[i].beat, { loop: [answers[i].beat, answers[i].beat + answers[i].loop] }) }
  const choose = (i) => { const a = answers[i]; if (!a) return false; if (!a.stay) { quiet(); cells[i].classList.add('picked') } a.act(i) }
  // An answer that stays on its page is a switch: a double click switches it once, and the next switch can follow at once.
  const press = (i, e) => { const now = performance.now(); if (!answers[i].stay) { choose(i); return } if (e.detail > 1 && now - toggled < 300) return; toggled = now; choose(i); deafClicks = 0 }
  const walk = (d) => listen(active < 0 ? (d > 0 ? 0 : answers.length - 1) : (active + d + answers.length) % answers.length)
  const me = {
    name, asks: true, foot, update, after, answers, choose,
    el: el('section', { className: 'page' }, head(title, sub, side), el('div', { className: 'answers' }, cells)),
    draw() { answers.forEach((a, i) => { if (a.paint) a.paint(fit(cells[i].canvas, w + 3, BAND), w, BAND) }) },
    frame() {
      if (active < 0 || !play.on || play.id !== id) return
      const a = answers[active], x = (play.at() - a.beat) * a.per + a.line(w)
      cells[active].now.style.opacity = x < w ? 1 : 0; cells[active].now.style.transform = `translateX(${x}px)`
    },
    keys: { ...Object.fromEntries(answers.map((_, i) => [String(i + 1), (e) => !e.repeat && choose(i)])), ' ': () => walk(1), ArrowRight: () => walk(1), ArrowLeft: () => walk(-1), Enter: () => (active >= 0 ? choose(active) : false), ...more },
  }
  me.el.querySelector('.answers').style.cssText = `grid-template-columns: repeat(${answers.length - 1}, ${w}px) ${wideRow ? `${w}px` : '1fr'}; column-gap: ${gap}px`
  me.draw(); return me
}
/** A page with one wide picture. picture: { draw(c, all), over(x, y), pick(x, y) } or an element. */
function plain({ name, title, sub, side, band, under = [], foot, keys: more, update, frame, extra = {} }) {
  const canvas = band?.draw && el('canvas'), tip = el('span', { className: 'tip', hidden: true }), box = el('div', { className: `band ${band?.cls ?? ''}` }, canvas, band?.body, tip)
  if (band?.over) { box.addEventListener('pointermove', (e) => { const p = pointer(e, box), text = band.over(p.x, p.y); tip.hidden = !text; if (text) { tip.textContent = text; tip.style.transform = `translate(${Math.min(p.x + 14, WIDE - 380)}px, ${p.y > BAND - 50 ? p.y - 40 : p.y + 16}px)` } }); box.addEventListener('pointerleave', () => { tip.hidden = true }) }
  if (band?.pick) box.addEventListener('click', (e) => { const p = pointer(e, box); band.pick(p.x, p.y) })
  let c
  const me = { name, foot, update, frame, keys: more ?? {}, el: el('section', { className: 'page' }, head(title, sub, side), box, el('div', { className: 'under' }, under)), draw() { if (canvas) { c = fit(canvas, WIDE, BAND); band.draw(c, true) } else band?.redraw?.() }, more() { if (canvas) band.draw(c, false) }, ...extra }
  me.draw(); return me
}

// ---- The questions about beats ----
const waiting = () => { const put = new Map(ask.later.map((id, i) => [id, i])); return app.todo.sort((a, b) => (put.get(a.id) ?? -1) - (put.get(b.id) ?? -1) || order(a) - order(b)) }
function nextQuestion() {
  if (ask.solo !== null) { const id = ask.solo, to = ask.from ?? 'tracks'; ask.solo = null; show(pages[to](), true); page.rows?.pick(id); return }
  const t = waiting()[0]
  if (t) put(about(t)); else show(pages.home(), true)
}
/** This track is wrong: the same question, for a track that the app was sure about. */
function wrong(t) { if (t.state !== 'ready') return; if (page.name !== 'ask') ask.from = page.name === 'lists' ? 'lists' : 'tracks'; ask.solo = t.id; put(about(t)) }

let marks = []
function put(q, was = -1) {
  const t = app.track(q.id), n = names(t), rest = waiting(), solo = ask.solo !== null, tell = el('span'), row = el('span', { className: 'marks', aria: { hidden: 'true' } }), strip = el('canvas'), here = el('i')
  const line = () => {
    const now = waiting(), ids = now.map((x) => x.id); if (!ids.includes(q.id)) ids.unshift(q.id)
    tell.textContent = solo ? 'One track' : `${many(ids.length, 'question')}. ${minutes(ids.length)}`
    return ids
  }
  if (!solo) {
    // The mark of the last question goes away. The others stay where they are.
    const ids = line(), gone = marks.filter((id) => !ids.includes(id)).slice(0, 3)
    row.append(...[...gone, ...ids.slice(0, 60)].map((id) => el('i', { className: id === q.id ? 'here' : '', data: { id } })))
    marks = ids
    requestAnimationFrame(() => requestAnimationFrame(() => { for (const m of row.children) if (gone.includes(+m.dataset.id)) m.classList.add('gone') }))
  } else line()
  here.style.left = `${(q.place ?? 0) / t.beats * 420}px`
  const place = el('button', { type: 'button', className: 'place', tabIndex: -1, title: 'Click another place to ask there', onclick: (e) => {
    const b = pointer(e, place).x / 420 * t.beats, c = t.changes.reduce((a, x) => (Math.abs(x.beat - b) < Math.abs(a.beat - b) ? x : a)); put(bar(t, c.beat, q.fromHere))
  } }, strip, here)
  const answer = (a, i) => ({ ...a, act: () => {
    const before = { solo: ask.solo, from: ask.from }
    a.act()
    ask.trail.push({ id: t.id, label: app.canUndo, q, was: i, ...before })
    say(`${t.title}: ${i ? `${a.label.toLowerCase().replace(' bpm', ' BPM').replace(' ms', ' ms')}.` : 'right as it is.'}`)
    const more = q.then(i)
    if (more) put(more); else nextQuestion()
  } })
  const other = [q.kind !== 'bar' && ['The bar starts wrong', bar], q.kind !== 'kick' && ['The lines are beside the kick', kick], q.kind !== 'speed' && ['The speed is wrong', speed]].filter(Boolean)
  const next = question({
    name: 'ask', id: t.id, title: q.title, answers: q.answers.map(answer), was,
    sub: [el('span', { className: 'one-line', style: 'display:block' }, el('strong', { textContent: n.bold }), ` ${n.rest}`), el('span', { className: 'soft', textContent: q.why })],
    side: el('div', { className: 'right' }, el('div', { className: 'left-over' }, tell, !solo && row), place, el('span', { className: 'soft', textContent: q.where, style: 'margin-top:6px' })),
    foot: [...other.map(([label, make]) => button(label, () => put(make(t)))), solo ? button('Leave it', () => nextQuestion(), { k: 'Esc' }) : button('Later', () => later(t, q), { k: 'L' })],
    keys: { l: () => (solo ? nextQuestion() : later(t, q)), Backspace: undo, Escape: () => (solo ? nextQuestion() : go('home')) },
    update: (what) => { if (what === 'work' && !solo) line() },
  })
  const paint = next.draw; next.draw = () => { paint(); small(fit(strip, 420, 42), t, 420, 42) }; next.draw()
  next.id = t.id; show(next, page.name === 'ask')
}
function later(t, q) {
  const old = ask.later
  ask.later = [...old.filter((id) => id !== t.id), t.id]
  app.did('Later', () => { ask.later = old }, { id: t.id }); ask.trail.push({ id: t.id, label: 'Later', q, was: -1, solo: null, from: null })
  say(`${t.title} comes again at the end.`); nextQuestion()
}
function undo() {
  const u = app.undo()
  if (!u) { say('There is nothing to undo.'); return }
  deafDigits = 0 // The question is back on purpose: its keys work at once.
  say(`Back again: ${u.label.toLowerCase()}.`)
  const last = ask.trail.at(-1)
  if (last && last.id === u.id && last.label === u.label) {
    ask.trail.pop(); ask.solo = last.solo; ask.from = last.from
    if (last.q.kind === 'tone') key(app.track(last.id), last.from, last.was); else put(last.q, last.was)
  } else if (page.name === 'build' || page.name === 'lists') again()
}

// ---- Keys: they never ask by themselves ----
function key(t, from = page.name, was = -1) {
  const q = tone(t), n = names(t)
  const set = (k, i) => { app.setKey(t.id, k); ask.trail.push({ id: t.id, label: 'Key changed', q, was: i, solo: null, from }); say(`${t.title}: ${k}, ${keyName(k)}.`); leave() }
  const leave = () => { show((pages[from] ?? pages.tracks)(), true); page.rows?.pick(t.id) }
  const sub = [el('span', { className: 'one-line', style: 'display:block' }, el('strong', { textContent: n.bold }), ` ${n.rest}`), el('span', { className: 'soft', textContent: keySure(t) ? q.why : `The app isn’t sure. ${q.why}` })]
  const all = () => {
    const grid = el('div', { className: 'keys24' }, allKeys.map((k) => { const b = el('button', { type: 'button', onclick: () => set(k, -1) }, el('b', { textContent: k }), el('span', { textContent: keyName(k) })); b.setAttribute('aria-pressed', String(k === keyOf(t))); return b }))
    show({ name: 'key', asks: true, el: el('section', { className: 'page' }, head(q.title, sub), grid), keys: { Escape: () => key(t, from), Backspace: () => key(t, from) }, foot: [button('The four likely keys', () => key(t, from), { k: 'Esc' })] })
  }
  show(question({ name: 'key', id: t.id, title: q.title, sub, was, answers: q.answers.map((a, i) => ({ ...a, act: () => set(a.label.split(',')[0], i) })), keys: { 5: all, Escape: leave }, foot: [button('Another key', all, { k: '5' }), button('Leave it', leave, { k: 'Esc' })] }))
}

// ---- Which playlist? It comes from below, for a key and for a drag ----
function choose(ids, held = false) {
  shelf?.close()
  if (!ids.length) return
  const give = (p) => { shelf.close(); if (p) { const n = app.addTo(p.id, ids); say(n ? `${many(n, 'track')} added to ${p.name}.` : `Already in ${p.name}.`) } else { newList(ids) } }
  const lists = app.playlists.map((p, i) => Object.assign(el('button', { type: 'button', onclick: () => give(p) }, el('b', { textContent: i < 9 ? i + 1 : '' }), el('strong', { textContent: p.name, className: 'one-line', style: 'display:block' }), el('span', { textContent: many(p.ids.length, 'track') })), { p }))
  const fresh = Object.assign(el('button', { type: 'button', onclick: () => give(null) }, el('b', { textContent: '0' }), el('strong', { textContent: 'A new playlist' }), el('span', { textContent: many(ids.length, 'track') })), { p: null }), to = el('div', { className: 'to' }, lists, fresh)
  to.style.gridAutoColumns = `minmax(${lists.length > 7 ? '180px' : '0'}, 1fr)`
  const box = el('div', { className: 'shelf', role: 'dialog', aria: { label: 'Which playlist?' } }, el('h2', { textContent: `Which playlist? ${ids.length === 1 ? app.track(ids[0]).name : many(ids.length, 'track')}`, className: 'one-line', style: 'max-width:1200px' }), !held && button('Leave it', () => shelf.close(), { k: 'Esc' }), to)
  box.querySelector('.plain')?.classList.add('shut-it')
  win.append(box)
  shelf = {
    close() { box.remove(); shelf = null }, to, give,
    keys: { Escape: () => shelf.close(), 0: () => give(null), ...Object.fromEntries(app.playlists.slice(0, 9).map((p, i) => [String(i + 1), () => give(p)])) },
  }
}
const under = (e, all) => [...all].find((b) => { const r = b.getBoundingClientRect(); return e.clientX >= r.left && e.clientX < r.right && e.clientY >= r.top && e.clientY < r.bottom })
const toShelf = { hit: null, start: (ids) => choose(ids, true), over(e) { if (!shelf) return false; const b = under(e, shelf.to.children); for (const x of shelf.to.children) x.classList.toggle('over', x === b); toShelf.hit = b ?? null; return !!b }, drop() { const b = toShelf.hit; toShelf.hit = null; if (!b || !shelf) return false; shelf.give(b.p); return true }, end: () => shelf?.close() }
let openList = null
function newList(ids = []) { let name = 'New playlist', n = 2; while (app.playlists.some((p) => p.name === name)) name = `New playlist ${n++}`; const p = app.newList(name, ids); openList = p.id; say(`Playlist made${ids.length ? ` with ${many(ids.length, 'track')}` : ''}. Type its name.`); go('lists'); page.name1.focus(); page.name1.select() }

const doing = (compact) => ({
  wrong, ask: (t) => { ask.from = page.name; ask.solo = t.id; put(about(t)) }, key: (t) => key(t), add: compact ? null : (ids) => choose(ids), build: compact ? null : startBuild,
  first: (ids) => { app.first(ids); say(ids.length === 1 ? `${app.track(ids[0]).title} is next.` : `These ${ids.length} tracks are next.`) },
})
/** No letter is a command in a list: typing always searches. */
const rowKeys = (r, d) => new Proxy({}, { get: (_, k) => {
  const f = { ArrowDown: () => r.step(1), ArrowUp: () => r.step(-1), 'shift+ArrowDown': () => r.step(1, true), 'shift+ArrowUp': () => r.step(-1, true), PageDown: () => r.step(11), PageUp: () => r.step(-11) }[k]
  if (f) return f
  const t = r.one
  if (!t) return undefined
  return { Enter: () => (app.needs(t) ? d.ask(t) : d.wrong(t)), ' ': () => sound(t), Escape: () => r.clear(),
    Backspace: d.out && (() => d.out(r.ids())), 'alt+ArrowUp': d.move && (() => r.move(-1)), 'alt+ArrowDown': d.move && (() => r.move(1)) }[k] || undefined
} })
const sound = (t) => { if (t.state === 'ready') play.toggle(t.id, play.id === t.id ? undefined : places(t)[1].beat - 32) }

const pages = {
  // ---- Now ----
  home() {
    const s = app.scan, w = app.work, todo = waiting(), all = app.tracks.filter((t) => t !== app.own), checked = app.tracks.filter((t) => t.checked)
    if (!app.added && !s) return start()
    if (s && !s.done) {
      const h = el('h1', { className: 'num' }), n = () => { h.textContent = `${count(app.scan.files)} files found.` }; n()
      return plain({ name: 'home', title: h, sub: `${s.folder}. The app first looks at what is there. It changes nothing in your files.`, band: { draw(c, fresh) { if (fresh) { c.fillStyle = ink.panel; c.fillRect(0, 0, WIDE, BAND) } const cols = 72, cw = WIDE / cols, ch = BAND / 28; c.fillStyle = ink.low; for (let i = 0; i < app.scan.files; i++) c.fillRect((i % cols) * cw + 1.5, Math.floor(i / cols) * ch + ch / 2 - .5, cw - 4, 1) } }, update: (what) => { if (app.scan?.done) go('home'); else if (what === 'scan') { n(); page.more() } } })
    }
    const begin = () => { ask.solo = null; nextQuestion() }, running = w.running
    const facts = [
      !app.playlists.length && !app.imported && ['Your playlists', button('Bring my rekordbox playlists', () => go('rekordbox'))],
      app.stick.state !== 'none' && app.stick.state !== 'out' && [`The stick ${app.stick.name} is in`, button(app.stick.state === 'writing' ? 'Look at it' : 'Write it', () => go('stick'))],
      [s?.folder ?? 'Music/DJ', button('Add another folder', () => { if (!app.addFolder()) say(`${s?.folder ?? 'Music/DJ'} is already here. New files in it come in by themselves.`) })],
    ].filter(Boolean).map(([fact, b]) => el('div', { className: 'fact' }, el('div', { textContent: fact }), b))
    if (running) {
      const h = el('h1', { className: 'num' }), sub = el('span'), main = button('', begin, { main: true, k: '↩' }), hold = button('', () => app.pause())
      const line = [...all].sort((a, b) => a.days - b.days), pic = wall(line, WIDE, BAND)
      const words2 = () => {
        const n = app.todo.length
        h.textContent = `${count(w.done)} of ${count(w.total)} tracks are ready.`
        sub.textContent = `${w.paused ? 'The work is paused.' : `About ${long(app.secondsLeft)} left.`} You can play with the ready ones now. You can close the window: the work goes on.`
        main.hidden = !n; main.firstChild.data = `Answer ${many(n, 'question')}`; hold.firstChild.data = w.paused ? 'Go on' : 'Pause'
      }
      words2()
      const left = s ? el('div', {}, `${s.copies} double files were left out. ${s.broken.length} files can’t be read: ${s.broken.join(', ')}.`) : null
      return plain({ name: 'home', title: h, sub: [sub, left && el('span', { style: 'display:block' }, left)], under: [main, el('div', { className: 'fact' }, el('div', { textContent: 'Point at a track. Click it to do it first.' }), hold), facts], keys: { Enter: () => app.todo.length && begin() },
        band: { draw: (c, fresh) => pic.draw(c, (t) => t.state === 'ready', fresh), over: (x, y) => { const t = pic.at(x, y); return t && `${t.name}${t.state === 'ready' ? '' : '. Not ready yet'}` }, pick: (x, y) => { const t = pic.at(x, y); if (!t) return; if (t.state !== 'ready') { app.first([t.id]); say(`${t.title} is next.`) } else { words = field.value = t.title; go('tracks'); page.rows.pick(t.id) } } },
        update: (what) => { if (!app.work.running) go('home'); else { words2(); if (what === 'work') page.more(); if (what === 'lists') go('home') } } })
    }
    const list = todo.length ? todo.slice(0, 16) : checked.slice(-16), wide = Math.min(375, Math.floor((WIDE - 3 * (list.length - 1)) / list.length))
    const pic = wall(all, WIDE, BAND), cells = list.map((t) => { const canvas = el('canvas'); return Object.assign(el('button', { type: 'button', title: t.name, onclick: () => { if (todo.length) { ask.solo = null; put(about(t)) } else wrong(t) } }, canvas), { t, canvas }) })
    const slim = { cls: 'slim', body: cells, redraw() { for (const { t, canvas } of cells) { const at = places(t)[1].beat, w2 = Math.max(wide, 90), line = Math.round(w2 / 3), g = t.grid, n = nearestOne(g, at), one = n - at >= barLength(g) / 2 ? n - barLength(g) : n; canvas.parentNode.style.width = `${w2}px`; piece(fit(canvas, w2, BAND), t, g, { beat: one + g.ms * t.bpm / 60000, w: w2, h: BAND, per: w2 > 150 ? 30 : 12, line, red: true }) } }, over: null }
    const full = { draw: (c, fresh) => pic.draw(c, () => true, fresh), over: (x, y) => pic.at(x, y)?.name, pick: (x, y) => { const t = pic.at(x, y); if (t) { words = field.value = t.title; go('tracks'); page.rows.pick(t.id) } } }
    const stick = () => go('stick')
    return plain({ name: 'home', title: todo.length ? `${many(todo.length, 'question')}. ${minutes(todo.length)}` : 'Nothing needs you.',
      sub: todo.length ? [`${count(app.tracks.length - todo.length)} tracks are ready. For ${todo.length === 1 ? 'this one' : `these ${todo.length}`} the app isn’t sure where the beats are.`, el('br'), el('span', { className: 'soft', textContent: 'The red line is the first beat, as the app has it now.' })]
        : [`${checked.length ? `${many(checked.length, 'track')} repaired or checked by you. ` : ''}All ${count(app.tracks.length)} tracks are ready to play.`, el('br'), el('span', { className: 'soft', textContent: app.stick.state === 'ready' ? 'Next: write the stick.' : 'Next: put a stick in, and write your tracks on it.' })],
      band: list.length ? slim : full, under: [todo.length ? button('Answer them', begin, { main: true, k: '↩' }) : button(app.stick.state === 'ready' ? 'Write the stick' : 'Go to the stick', stick, { main: true, k: '↩' }), facts],
      keys: { Enter: todo.length ? begin : stick }, update: (what) => { if (what === 'stick' && app.stick.state === 'check') go('stick'); else if (what !== 'stick' || app.stick.state !== 'writing') go('home') } })
  },
  rekordbox() {
    return question({ name: 'rekordbox', title: 'Where are your playlists?', sub: ['The app reads the names and the order of the tracks.', el('br'), 'The tracks must be in a folder that you added.'],
      answers: [{ label: 'In rekordbox', note: 'Choose the file that rekordbox made', body: menu(), act: bring }, { label: 'I make them here', note: 'Starts an empty playlist', body: el('span', { className: 'say-in', textContent: 'An empty playlist. Then drag tracks into it from Tracks.' }), act: () => newList() }], foot: [button('Leave it', () => go('home'), { k: 'Esc' })] })
  },

  // ---- All tracks, and the search ----
  tracks() {
    const h = el('h1', { className: 'num' }), box = el('div', { className: 'rows', role: 'listbox', aria: { label: 'Tracks' } })
    const sorts = el('div', { className: 'sorts' }, 'Sort by', [['new', 'New'], ['name', 'Name'], ['bpm', 'BPM'], ['key', 'Key']].map(([id, label]) => el('button', { type: 'button', className: 'plain', textContent: label, data: { id }, onclick: () => { sort = id; fill(); box.scrollTop = 0 } })))
    const d = doing(false), r = rows({ box, win, does: d, drag: toShelf }), none = el('p', { className: 'nothing wide', hidden: true })
    const by = { new: (a, b) => a.days - b.days, name: (a, b) => a.name.localeCompare(b.name), bpm: (a, b) => bpmOf(a) - bpmOf(b), key: (a, b) => parseInt(keyOf(a)) - parseInt(keyOf(b)) || keyOf(a).localeCompare(keyOf(b)) || bpmOf(a) - bpmOf(b) }
    const fill = () => {
      const w = words.trim().toLowerCase(), begins = (t) => (w && !t.title.toLowerCase().startsWith(w) ? 1 : 0), hits = search(app.tracks, words), found = [...hits].sort((a, b) => begins(a) - begins(b) || by[sort](a, b))
      r.set(found); h.textContent = hits.near && found.length ? 'Nothing is called that. Close to it:' : words.trim() ? `${many(found.length, 'track')} with “${words.trim()}”` : many(found.length, 'track')
      for (const b of sorts.querySelectorAll('button')) b.setAttribute('aria-pressed', String(b.dataset.id === sort))
      none.hidden = found.length > 0; none.textContent = app.tracks.length ? `Nothing is called “${words.trim()}”. Try the start of a title, an artist, a key as 8A, or a number for the BPM.` : 'There is no music here yet. Add a folder first.'
    }
    const me = { name: 'tracks', rows: r, el: el('section', { className: 'page' }, head(h, sorts), box, none), keys: rowKeys(r, d), after: () => { r.redraw(); fill() }, search: () => { box.scrollTop = 0; fill() }, frame: r.frame, update: (what) => (what === 'tracks' || what === 'scan' ? fill() : what !== 'stick' && r.redraw()), foot: [el('span', { className: 'soft', textContent: 'The red line is the first beat, as the app has it. It must stand where the new sound begins. Space plays the chosen track.' })] }
    return me
  },

  // ---- Playlists ----
  lists() {
    const p = app.playlist(openList) ?? app.playlists[0]
    openList = p?.id
    if (!p) return plain({ name: 'lists', title: 'No playlists yet.', sub: 'Make one here, or take yours from rekordbox.', band: null, under: [], extra: { el: el('section', { className: 'page' }, head('No playlists yet.', 'Make one here, or take yours from rekordbox.'), el('div', { className: 'under', style: 'top:150px' }, button('New playlist', () => newList(), { main: true, k: '↩' }), !app.imported && button('Bring my rekordbox playlists', () => go('rekordbox')))) }, keys: { Enter: () => newList() }, update: (what) => what === 'lists' && go('lists') })
    const tracks = () => p.ids.map(app.track).filter((t) => app.tracks.includes(t)), own = el('input', { className: 'named', value: p.name, spellcheck: false, title: 'Click to rename', aria: { label: 'Name of the playlist' } })
    const done = () => { if (own.value.trim() && own.value.trim() !== p.name) { app.rename(p.id, own.value); say(`Now called ${p.name}.`) } own.value = p.name }
    own.onblur = done; own.onfocus = () => requestAnimationFrame(() => own.select()); own.onkeydown = (e) => { if (e.key === 'Enter') own.blur(); if (e.key === 'Escape') { own.value = p.name; own.blur() } e.stopPropagation() }
    const box = el('div', { className: 'rows', role: 'listbox', aria: { label: 'Tracks of the playlist' } }), side = el('div', { className: 'side' }), sub = el('span'), none = el('p', { className: 'nothing' })
    const d = { ...doing(true), out: (ids) => { app.takeFrom(p.id, ids); say(`${ids.length === 1 ? app.track(ids[0]).title : many(ids.length, 'track')} taken out of ${p.name}.`) }, move: true }
    let hit = null
    const r = rows({ box, win, compact: true, does: d, order: (ids, at) => { app.addTo(p.id, ids, at); say('Order changed.') }, drag: { over(e) { hit = under(e, side.children) ?? null; if (hit && (!hit.p || hit.p === p)) hit = null; for (const x of side.children) x.classList.toggle('over', x === hit); return !!hit }, drop(ids) { if (!hit) return false; const n = app.addTo(hit.p.id, ids); say(n ? `${many(n, 'track')} added to ${hit.p.name}.` : `Already in ${hit.p.name}.`); return true }, end() { hit = null; for (const x of side.children) x.classList.remove('over') } } })
    const first = button('Do this playlist first', () => { app.first(p.ids); say(`${p.name} is next.`) })
    const fill = () => {
      const all = tracks(), wait = all.filter((t) => t.state !== 'ready').length
      sub.textContent = `${many(p.ids.length, 'track')}${all.length ? `, ${long(all.reduce((s, t) => s + t.seconds, 0))}` : ''}${wait ? `. ${count(wait)} are not ready yet` : ''}`; first.hidden = !wait
      side.replaceChildren(...app.playlists.map((x) => { const b = Object.assign(el('button', { type: 'button', onclick: () => { openList = x.id; go('lists') } }, el('span', { textContent: x.name }), el('span', { className: 'num soft', textContent: x.ids.length })), { p: x }); b.setAttribute('aria-current', String(x === p)); return b }), el('button', { type: 'button', onclick: () => newList() }, 'New playlist', el('span', { className: 'soft', textContent: '⌘N' })))
      if (document.activeElement !== own) own.value = p.name
      r.set(all); none.hidden = all.length > 0; none.textContent = p.ids.length ? `The ${p.ids.length} tracks of this playlist appear when you add the folder that they are in.` : 'This playlist is empty. In Tracks, point at a track and press “Add to a playlist”. Or drag it.'
    }
    return { name: 'lists', name1: own, rows: r, keys: rowKeys(r, d), frame: r.frame, after: () => fill(), update: (what) => { if (!app.playlist(p.id)) go('lists'); else if (what === 'lists') fill(); else r.redraw() },
      el: el('section', { className: 'page two' }, head(own, el('span', { style: 'display:flex;gap:30px;align-items:center' }, sub, button('Build with me', () => buildIn(p)), first, button('Delete this playlist', () => { say(`${p.name} deleted.`); app.removeList(p.id) }))), side, box, none), foot: [el('span', { className: 'soft', textContent: 'Drag a track to move it, or ⌥↑ and ⌥↓. ⌫ takes it out' })] }
  },
  build: () => proposal(),
  stick: () => stickPage(),
}

// ---- First start ----
const listNames = () => el('span', { className: 'say-in' }, app.playlists.slice(0, 6).map((p) => el('p', {}, el('strong', { textContent: p.name }), el('br'), el('span', { textContent: many(p.ids.length, 'track'), style: 'color:var(--panel-soft)' }))), app.playlists.length > 6 && el('p', { textContent: `and ${app.playlists.length - 6} more` }))
const menu = () => el('span', { className: 'say-in' }, el('p', { textContent: 'In rekordbox, open the menu File. Choose Export Collection in xml format. Then choose that file here.' }), el('span', { className: 'path' }, ['File', 'Export Collection in xml format'].map((t, i) => el('span', { textContent: t, className: i ? 'pick' : '' }))))
function bring() { app.importRekordbox(); const n = app.imported; say(app.added ? `${n.playlists} playlists came in with ${n.found} tracks. ${n.missing} tracks are not in your folders.` : `${n.playlists} playlists came in. Their tracks appear when you add the folder.`); openList = app.playlists[0]?.id; go(app.added ? 'lists' : 'home') }
function start() {
  const has = app.imported
  return question({ name: 'home', title: 'Where is your music?', sub: ['The app finds the beats, the key and the waveform of each track. Your files stay where they are.', el('br'), has ? `${has.playlists} playlists came from rekordbox. Now add the folder that holds the tracks.` : 'It works alone, and only asks when it isn’t sure.'],
    answers: [{ label: 'In a folder', note: 'Choose the folder, or drop it on this window', body: el('span', { className: 'hole' }, el('strong', { textContent: 'Drop a folder here' })), act: () => app.addFolder() },
      has ? { label: 'The playlists are here', note: 'Look at them', body: listNames(), act: () => go('lists') } : { label: 'Bring my rekordbox playlists', note: 'Choose the file that rekordbox made', body: menu(), act: bring }] })
}

// ---- Build a playlist: the app proposes the next track ----
function startBuild(t) { const p = app.newList(`From ${t.title}`, [t.id]); say(`Playlist made: ${p.name}.`); buildIn(p) }
function buildIn(p) { build.list = p.id; openList = p.id; if (!p.ids.length) { say('Add a first track. Then the app proposes the next one.'); return }
  if (app.track(p.ids.at(-1)).state !== 'ready') { say('The last track isn’t ready yet. Its BPM and key are needed first.'); return }
  go('build') }
function next(p) {
  // Your own track has no key: then only the BPM decides.
  const last = app.track(p.ids.at(-1)), b = bpmOf(last), k = shownKey(last), far = (t) => Math.abs(bpmOf(t) - b) / b, points = (t) => far(t) * 100 + (!k || keyOf(t) === k ? 0 : .7) + (keySure(t) ? 0 : .8) + t.days / 900
  let best = null, n = 0
  for (const t of app.tracks) if (t.state === 'ready' && !t.mine && !app.needs(t) && !p.ids.includes(t.id) && far(t) <= .04 && (!k || keysFit(k, keyOf(t))) && !build.today.has(t.id) && !build.no.has(`${last.id}>${t.id}`)) { n++; if (!best || points(t) < points(best)) best = t }
  return { last, best, n }
}
function proposal() {
  const p = app.playlist(build.list)
  if (!p?.ids.length) return pages.lists()
  const { last, best, n } = next(p), leave = () => go('lists'), total = `${p.name}: ${many(p.ids.length, 'track')}, ${long(p.ids.reduce((s, i) => s + app.track(i).seconds, 0))}`
  if (!best) return { name: 'build', keys: { Enter: leave, Escape: leave }, el: el('section', { className: 'page' }, head('No other track fits here.', `The BPM must be within 4%, and the keys must go together. ${total}.`), el('div', { className: 'under', style: 'top:150px' }, button('Go to the playlist', leave, { main: true, k: '↩' }))) }
  const out = last.parts.find((x) => x.kind === 'outro')?.from ?? places(last)[2].beat, half = (BAND - 4) / 2, per = 48, line = 360
  const step = (set, value, text) => { set.add(value); app.did(text, () => set.delete(value)); say(`${best.title}: ${text.toLowerCase()}.`); go('build') }
  const label = (t, y, text) => el('span', { className: 'names', style: `top:${y}px` }, el('strong', { textContent: t.name }), el('span', { textContent: `${t.artist}, ${[`${bpmOf(t)} BPM`, shownKey(t)].filter(Boolean).join(', ')}` }), el('span', { textContent: text }))
  const band = el('canvas'), box = el('div', { className: 'band' }, band, label(last, 14, 'Here it goes out'), label(best, 14 + half + 4, 'Here it comes in'), el('i', { className: 'line', style: `left:${line}px` }))
  const q = question({ name: 'build', title: `Is ${best.title} next?`, sub: [el('span', { className: 'one-line', style: 'display:block' }, `${total}. The last one is `, el('strong', { textContent: last.name }), '.'), el('span', { className: 'soft', textContent: `${many(n, 'track')} ${n === 1 ? 'fits' : 'fit'}: the BPM is within 4%${shownKey(last) ? ', and the keys go together' : '. Your own track has no key here'}.` })],
    answers: [{ label: 'Yes', note: 'Put it in the playlist', act: () => { app.addTo(p.id, [best.id]); say(`${best.title} is in ${p.name}.`); go('build') } }, { label: 'No', note: `Not after ${last.title}`, act: () => step(build.no, `${last.id}>${best.id}`, 'Not after this one') }, { label: 'Not today', note: 'Don’t propose it again now', act: () => step(build.today, best.id, 'Not today') }],
    keys: { Backspace: undo, Escape: leave, Enter: leave }, foot: [button('Finished', leave, { k: '↩' })] })
  q.el.append(box)
  const at = nearestOne(last.grid, out), one = nearestOne(best.grid, best.parts[0].from)
  q.draw = () => { const c = fit(band, WIDE, BAND); piece(c, last, last.grid, { beat: at, w: WIDE, h: half, per, line, all: true }); piece(c, best, best.grid, { beat: one, w: WIDE, h: half, y: half + 4, per, line }) }
  q.draw(); return q
}

// ---- The stick ----
let seen = false, some = false, listsAt = 0
/** Tracks that you leave out. The core only knows playlists, so this page takes them out of what is written. */
const plan = Object.getOwnPropertyDescriptor(app, 'toWrite').get
Object.defineProperty(app, 'toWrite', { configurable: true, get() { const ids = plan.call(app), home = app.stick.home; return home ? ids.filter((id) => !home.has(id)) : ids } })
const amount = (ids) => app.gb(ids)
function stickPage() {
  const s = app.stick, { state } = s, all = () => app.tracks.filter((t) => !t.mine && t.state === 'ready'), key = () => `${app.stick.state}${app.stick.step ?? ''}`, was = key()
  const update = (what) => { if (what === 'stick' && key() !== was) go('stick') }, known = app.known
  const words1 = (title, sub, more = {}) => plain({ name: 'stick', title, sub, update, band: null, ...more })
  const wallOf = (tracks, lit) => { const pic = wall(tracks, WIDE, BAND); return { draw: (c, fresh) => pic.draw(c, lit, fresh), over: (x, y) => pic.at(x, y)?.name } }
  if (s.state === 'none' || s.state === 'out') {
    const out = s.state === 'out', half = out && s.unfinished, on = s.written ?? 0
    const what = !out ? 'Put one in. The app sees it by itself, and asks what goes on it.' : half ? [on < s.total ? `Only ${count(on)} of ${many(s.total, 'track')} are on it.` : `All ${many(s.total, 'track')} are on it, but the playlists and beat lines aren’t complete.`, el('br'), `${s.gone ? '' : 'You can take it out now. '}Put it in again to go on where it stopped.`] : s.total ? `${many(s.total, 'track')} are on it. Nothing is missing.` : 'Nothing new was written on it.'
    return words1(half ? `${s.name} isn’t complete.` : !out ? 'No stick in this Mac.' : s.gone ? `${s.name} is out.` : 'You can take it out now.', what, { band: wallOf(all(), (t) => out && !!known?.have?.has(t.id)), under: [button('Look at the playlists', () => go('lists'))] })
  }
  if (s.state === 'check') return words1('Looking at the stick.', 'This takes a second.', { band: wallOf(all(), () => false) })
  if (s.state === 'repair') return words1('Repairing the stick.', ['It was pulled out while something was writing on it. Nothing is lost on this Mac.', el('br'), s.total ? 'After that, the app goes on where it stopped.' : 'After that, you can use it as always.'], { band: wallOf(s.ids?.map(app.track) ?? all(), (t, i) => s.ids && i < s.written) })
  if (s.state === 'writing' || s.state === 'pulled') {
    const list = s.ids.map(app.track), h = el('h1', { className: 'num' }), n = () => { h.textContent = s.state === 'pulled' ? 'The stick was pulled out too early.' : s.step === 'library' ? 'Writing playlists and beat lines.' : s.step === 'read' ? 'Reading everything back.' : `${count(app.stick.written)} of ${many(s.total, 'track')} written.` }
    const parts = [['music', 'Tracks'], ['library', 'Playlists and beat lines'], ['read', 'Reading back']].map(([id, label]) => el('span', { textContent: label, data: { id } })), steps = el('div', { className: 'right steps' }, el('div', { className: 'left-over' }, parts))
    const step = () => { n(); for (const p of parts) p.classList.toggle('at', p.dataset.id === app.stick.step) }
    step()
    const forget = () => { app.forgetStick(); say('The app forgot this stick.') }, stop = () => { app.stopWriting(); say(`Stopped. ${many(app.stick.written, 'track')} are on the stick.`) }
    return plain({ name: 'stick', title: h, side: s.state === 'writing' && steps, band: wallOf(list, (t, i) => i < app.stick.written),
      sub: s.state === 'pulled' ? [`Nothing is lost on this Mac. ${count(s.written)} of ${count(s.total)} tracks were written.`, el('br'), 'Put the stick back. The app repairs it first, then it goes on where it stopped.'] : 'Leave the stick in until it is ready. You can go on working.',
      under: s.state === 'pulled' ? [button('Don’t go on with this stick', forget)] : [button('Stop writing', stop)], update: (what) => { if (what !== 'stick') return; if (app.stick.state !== state) go('stick'); else { step(); page.more() } } })
  }
  if (s.state === 'done') return words1('The stick is ready.', [`${many(s.total, 'track')} written and read back. Nothing is missing.`, el('br'), 'It is safe to take it out.'], { band: wallOf(s.ids.map(app.track), () => true), under: [button('Take it out', () => app.eject(), { main: true, k: '↩' })], keys: { Enter: () => app.eject() } })
  // Ready: first what comes back from the player, then what goes on it.
  if (app.back.length && !seen) return fromPlayer()
  if (some) return whichLists()
  const out = button('Take it out', () => app.eject()), room = app.room, todo = app.todo.length, note = todo ? [el('br'), el('span', { className: 'soft', textContent: `${many(todo, 'track')} still ${todo === 1 ? 'has' : 'have'} a question. ${todo === 1 ? 'It goes' : 'They go'} on the stick as ${todo === 1 ? 'it is' : 'they are'} now.` })] : ''
  const ready = all().map((t) => t.id), lists = new Set(app.playlists.flatMap((p) => p.ids)), inLists = ready.filter((id) => lists.has(id)), size = amount(ready), more = size - room
  const write = (f) => { app.stick.home = null; f(); if (!app.write()) { say('There is nothing to write.'); again() } else say('') }
  // What goes with you stands on top, the rest are flat lines below: you see at once how much it is.
  const field = (lit) => { const list = ready.map(app.track), sorted = [...list.filter(lit), ...list.filter((t) => !lit(t))]; return (c, w, h) => wall(sorted, w, h).draw(c, lit, true) }
  const listsOnly = { label: 'Only my playlists', note: `${many(inLists.length, 'track')}, ${gb(amount(inLists))}`, paint: field((t) => lists.has(t.id)), act: () => write(() => { for (const p of app.playlists) app.choose({ list: p.id, on: true }) }) }
  const pickSome = { label: 'Let me choose playlists', note: 'Then press Enter to write them', body: listNames(), act: () => { some = true; for (const p of app.playlists) app.choose({ list: p.id, on: true }); go('stick') } }
  if (more > 0) {
    // Each answer solves it: tracks that are in no playlist are left out, until the rest fits.
    const loose = ready.filter((id) => !lists.has(id)).map(app.track), until = (sorted) => { const home = new Set(); let sum = 0; for (const t of sorted) { if (sum >= more + .05) break; home.add(t.id); sum += amount([t.id]) } return { home, sum } }
    const largest = until([...loose].sort((a, b) => b.mb - a.mb)), oldest = until([...loose].sort((a, b) => b.days - a.days)), stays = ({ home }) => () => { app.choose({ all: true }); app.stick.home = home; if (app.write()) say('') }
    const enough = ({ sum }) => sum >= more
    return question({ name: 'stick', title: `${gb(more)} too much. What do you leave out?`, sub: [`${s.name} has room for ${gb(room)}. Your ${many(ready.length, 'track')} need ${gb(size)}. Your other files on the stick stay.`, note], update, foot: [out],
      answers: [enough(largest) && { label: `The ${many(largest.home.size, 'largest file')}`, note: `${gb(largest.sum)} less. The fewest tracks are left out`, paint: field((t) => !largest.home.has(t.id)), act: stays(largest) }, enough(oldest) && { label: `The ${many(oldest.home.size, 'oldest track')}`, note: `${gb(oldest.sum)} less. The ones you added first`, paint: field((t) => !oldest.home.has(t.id)), act: stays(oldest) }, amount(inLists) <= room && inLists.length && { ...listsOnly, label: 'All that is in no playlist', note: `${gb(size - amount(inLists))} less. ${many(inLists.length, 'track')} go with you` }, app.playlists.length && pickSome].filter(Boolean) })
  }
  return question({ name: 'stick', title: 'What goes on this stick?', sub: [`${s.name}, ${s.size} GB, has room for ${gb(room)}. ${s.repaired ? 'It is repaired. ' : ''}${s.have?.size ? `${many(s.have.size, 'track')} are already on it${s.unfinished ? ', but it isn’t complete' : ''}. ` : ''}Your answer starts the writing.`, note], update, foot: [out],
    answers: [{ label: ready.length < app.tracks.length ? 'All that is ready' : 'Everything', note: `${many(ready.length, 'track')}, ${gb(size)}`, paint: field(() => true), act: () => write(() => app.choose({ all: true })) }, inLists.length && listsOnly, app.playlists.length && pickSome].filter(Boolean) })
}
function whichLists() {
  const s = app.stick, ids = app.toWrite, need = amount(ids), too = app.tooMuch, go2 = () => { app.stick.home = null; if (app.tooMuch) say(`${gb(app.tooMuch)} too much. Take one more playlist off.`); else if (app.write()) { some = false; say('') } else say('Choose at least one playlist.') }, back2 = () => { some = false; app.choose({ all: true }); go('stick') }
  const main = button('Write them', go2, { main: true, k: '↩' }), shown = app.playlists
  const q = question({ name: 'stick', title: 'Which playlists?', sub: [`${many(app.playlists.filter((p) => s.chosen.has(p.id)).length, 'playlist')}, ${many(ids.length, 'track')}, ${gb(need)}. The stick has room for ${gb(app.room)}.`, el('br'), el('span', { className: 'soft', textContent: too ? `${gb(too)} too much.` : 'A track that is in two playlists is written once.' })], side: el('div', { className: 'right', style: 'padding-top:12px' }, main), foot: [button('Another answer', back2, { k: 'Esc' })],
    answers: shown.map((p) => { const t = p.ids.map(app.track), on = s.chosen.has(p.id); let pic; return { label: p.name, note: `${many(t.length, 'track')}, ${gb(amount(p.ids))}`, on, stay: true, paint: (c, w, h) => { pic = wall(t, w, h); pic.draw(c, () => true, true) }, act: () => { app.choose({ list: p.id, on: !on }); go('stick') } } }), keys: { Enter: go2, Escape: back2 }, update: (what) => { if (what === 'stick' && app.stick.state !== 'ready') go('stick') } })
  // All playlists, side by side: the row scrolls, and stays where it was after an answer.
  const line = q.el.querySelector('.answers')
  line.onscroll = () => { listsAt = line.scrollLeft }; line.addEventListener('wheel', (e) => { if (Math.abs(e.deltaY) > Math.abs(e.deltaX)) line.scrollLeft += e.deltaY }, { passive: true })
  q.after = () => { line.scrollLeft = listsAt }
  return q
}
/** Three repairs that you made on the player. Each picture shows before (above) and now (below), on the same red line. */
function fromPlayer() {
  const left = app.back.filter((b) => !b.undone).length, on = () => { seen = true; go('stick') }, n = app.back.length
  const answers = app.back.map((b, i) => {
    const t = app.track(b.id), at = b.what === 'Key' ? 0 : places(t)[1].beat, now = b.now ??= b.what === 'Key' ? keyOf(t) : t.grid
    const paint = (c, w, h) => {
      if (b.what === 'Key') { wheel(c, b.undone ? t.key.heard : now, w, h, b.undone ? `${keyName(t.key.heard)}, as before` : `${keyName(now)}, was ${t.key.heard}`); return }
      const half = (h - 4) / 2, near = (g) => { const x = nearestOne(g, at); return x - at >= 2 ? x - 4 : x }
      c.fillStyle = css('--ground'); c.fillRect(0, 0, w, h)
      piece(c, t, b.grid, { beat: near(b.grid), w, h: half, per: 36, line: w - 288, red: true }); piece(c, t, now, { beat: near(now), w, h: half, y: half + 4, per: 36, line: w - 288, red: true })
      if (b.undone) { c.globalAlpha = .72; c.fillStyle = ink.panel; c.fillRect(0, half + 4, w, half); c.globalAlpha = 1 }
      c.fillStyle = ink.high; c.font = '15px -apple-system, "SF Pro Text", Inter, system-ui, sans-serif'; c.textBaseline = 'top'
      for (const [text, y] of [['Before', 14], [b.undone ? 'Undone' : 'Now', half + 18]]) { c.fillStyle = ink.panel; c.fillRect(20, y - 4, c.measureText(text).width + 16, 26); c.fillStyle = ink.high; c.fillText(text, 28, y) }
    }
    return { label: t.name, note: b.undone ? 'Undone. It is as before' : `${b.what === 'Key' ? 'Key' : 'First beat'}. Press ${i + 1} to undo it`, stay: true, paint, act: () => { if (b.undone) { say('This one is already undone.'); return } app.undoBack(i); say(`${t.title} is as it was before.`) } }
  })
  return question({ name: 'stick', title: `${many(left, 'correction')} from the player.`, sub: ['You made them on the player. They are already in the app.', el('br'), el('span', { className: 'soft', textContent: 'If one is wrong, undo it here.' })], side: el('div', { className: 'right', style: 'padding-top:12px' }, button('Good', on, { main: true, k: '↩' })), answers, keys: { Enter: on }, foot: [button('Take the stick out', () => app.eject())],
    update: (what) => { if (what === 'stick' || what === 'grid' || what === 'key') go('stick') } })
}

stage({
  name: 'Ask', line: 'It works alone. When it needs you, one key answers.', mount,
  tries: {
    empty: 'Press 1 to add a folder, or drop one on the window. Or press 2 first.',
    adding: 'Look: it counts the files, then it starts by itself.',
    analysing: 'Each small wave is a track that is ready. Point at one, click a flat line, or press Enter for the first questions.',
    list: 'Just type a name. Then press the arrow down, and Return when its first beat is wrong. Try “hollow engine”.',
    doubt: 'Press 1, 2, 3 or 4. The right picture starts with the new sound at the red line. ⌘Z goes back, L is for later.',
    key: 'Press 2, or 5 for all keys. In a list, click the key of a track.',
    playlist: 'Drag tracks, click the name to change it, or press “Build with me” and answer with 1, 2 and 3.',
    write: 'Press 1, 2 or 3. While it writes, pull the stick out above.',
    full: 'Press a number: each answer makes it fit.',
    pulled: 'Put the stick back above. It repairs itself and goes on.',
    back: 'Press 1, 2 or 3 to undo a correction, or Enter to go on.',
  },
})
