// The design "Line": the list is the editor. Each row shows the place where its sound changes, and its first beat lies
// on one red line that runs through the whole window. He pulls the row until its edge meets the line.
import { app, play } from '../core/store.js'
import { el, keys, lights, stage } from '../core/stage.js'
import { colorsOf, fit, linesIn, pointer, view as page, whole } from '../core/draw.js'
import { SAMPLE, WHY, allKeys, bpmOf, keyName, keyOf, keySure, likelyKeys, search, time } from '../core/library.js'
import { copy, countAt, nearestOne, shift } from '../core/grid.js'
import { HIGH, LEFT, NEAR, PER, WIDTH, beatLines, late, music, shown, spots } from './picture.js'
import { rows } from './rows.js'
import { renew } from './renew.js'
import { drawing, stickLine, stickPage, count, gb, tracks } from './stick.js'

const TAKEN = 'Correction from the player taken back' // the name of that step in the store
const LINE = 294 + LEFT, SPAN = 130 // where the red line stands in the main area, and the width of the small whole track
const button = (textContent, act, cls = '', more = {}) => el('button', { type: 'button', className: `key ${cls}`, textContent, data: { act }, ...more })
const beats = (n) => `${n} ${n === 1 ? 'beat' : 'beats'}`
const calm = matchMedia('(prefers-reduced-motion: reduce)'), pen = document.createElement('canvas').getContext('2d')
const byName = new Intl.Collator('en', { numeric: true, sensitivity: 'base' }).compare

function mount(win) {
  // What is on the screen now
  let view = { kind: 'all' }, sort = { by: 'new', down: false }, text = '', queue = [], news = false
  let chosen = new Set(), lead = null, strip = 0
  const opened = new Set(), shut = new Set() // opened or closed by hand
  const base = new Map() // the lines of a track before he touched it in this visit: for "what was done", and to put them back
  const hold = new Map() // the bar that he pulled to the line
  let asking = null      // { id, what: 'key' | 'bpm' }: the row that shows a choice
  let changedKey = null  // { id, was }
  let visit = 0, pressedIn = 0, touched = 0 // `visit` counts the places that he opened
  const takenBack = []   // corrections of the player that he undid, the last one at the end
  let pull = null, carry = null, pressing = false, near = null, over = null, theme = 0, tones = {}
  const poses = new Map(), moving = new Set(), later = new Set()

  // ---- The window ----
  const side = el('aside', { className: 'side' }), title = el('h1'), name = el('input', { className: 'name', spellcheck: false, aria: { label: 'Name of the playlist' } }), sub = el('span', { className: 'sub' }), acts = el('span', { className: 'acts' })
  const playing = el('button', { type: 'button', className: 'key play', title: 'Listen (Space)', aria: { label: 'Listen' }, data: { act: 'play' } }), beat = el('span', { className: 'four', aria: { hidden: 'true' } }, [1, 2, 3, 4].map((n) => el('i', { textContent: n }))), what = el('span', { className: 'what' })
  const back = el('button', { type: 'button', className: 'key undo', data: { act: 'undo' }, title: 'Undo (Command Z)' }), find = el('input', { className: 'find', type: 'search', placeholder: 'Search', spellcheck: false, aria: { label: 'Search' } })
  const top = el('div', { className: 'top' }, el('div', { className: 'before' }, title, name, sub, acts), el('div', { className: 'after' }, playing, beat, what, back, find))
  const note = el('div', { className: 'banner', hidden: true }), heads = el('div', { className: 'heads' }), box = el('div', { className: 'box', role: 'listbox', tabIndex: -1, aria: { label: 'Tracks', multiselectable: 'true' } }), empty = el('div', { className: 'empty', hidden: true })
  const foot = el('div', { className: 'foot' }), other = el('div', { className: 'sheet', hidden: true }), line = el('div', { className: 'line' }), mark = el('div', { className: 'mark', hidden: true })
  const main = el('main', { className: 'main' }, top, note, heads, el('div', { className: 'middle' }, box, empty, mark), foot, other, line)
  const pop = el('div', { className: 'pop', hidden: true }), ghost = el('div', { className: 'ghost', hidden: true })
  win.append(side, main, pop, ghost)
  main.style.setProperty('--line', `${LINE}px`)
  const hint = (k, words) => el('span', {}, el('kbd', { textContent: k }), words)
  /** Only the keys that work in this place. */
  function hints() {
    if (!list.items.length) return renew(foot, [])
    const t = lead1(), need = view.kind === 'need', fine = t && t.why === 'lines' && here(t)
    renew(foot, [el('div', { className: 'before' }, hint('← →', fine ? 'Pull by 1 ms' : 'Pull by one beat'), hint('Return', need ? 'It’s right, next one' : 'Open or close')),
      el('div', { className: 'after' }, hint('Space', 'Listen'), hint('Option', 'Hold it to pull in milliseconds'), need
        ? [hint('O', 'Open'), hint('K', 'Key'), hint('P', 'Add to playlist'), fine && offMs(t) && hint('L', 'Lines on the kick'), t?.why === 'tempo' && app.needs(t) && hint('T', `${Math.round(bpmOf(t) * 2)} BPM`)]
        : [hint('A to Z', 'Search'), view.kind === 'list' && hint('⌫', 'Take out of the playlist')])])
  }

  // ---- The list ----
  const list = rows({ box, make: makeRow, tall: (t) => (isOpen(t) ? HIGH * 3 : HIGH), paint: paintRow })
  const here = (t) => app.needs(t) || base.has(t.id)
  const isOpen = (t) => t.state === 'ready' && !shut.has(t.id) && (opened.has(t.id) || (t.why === 'turn' && here(t) && (view.kind === 'need' || (lead === t.id && chosen.size < 2 && !pressing))))
  const isNear = (t) => near === t.id || (t.why === 'lines' && here(t))
  const ms = (t) => (t.why === 'lines' && here(t)) || near === t.id
  /** The first strip of an open row where the sound changes beside the red line, or -1. */
  const misfit = (t) => (!t.mine && t.grid.tempo === 1 && (t.why === 'turn' || t.grid.parts.length > 1) ? spots(t, true).findIndex((s) => nearestOne(t.grid, s.beat) !== s.beat) : -1)
  const half = (t) => (app.needs(t) || !t.why) && misfit(t) >= 0
  /** The strip that the arrows move first: the one that needs him. */
  const firstStrip = (t) => (t?.why !== 'turn' ? 0 : misfit(t) < 0 ? 1 : misfit(t))
  /** Command Z would bring in this correction of the player again: then a button in the row does it too. */
  const canUseBack = (t) => app.canUndo === TAKEN && takenBack.at(-1) === t.id
  const lead1 = () => (lead === null ? null : app.track(lead))

  function makeRow() {
    const canvas = el('canvas'), small = el('canvas'), e = el('div', { className: 'row', role: 'option' })
    Object.assign(e, { canvas, small, num: el('span', { className: 'num' }), add: el('button', { type: 'button', className: 'add', textContent: '+', title: 'Add to a playlist', aria: { label: 'Add to a playlist' }, data: { act: 'add' } }), t1: el('b'), t2: el('span'), head: el('i', { className: 'head', hidden: true }), tick: el('i', { className: 'tick', hidden: true }), names: el('div', { className: 'names' }),
      bpm: el('button', { type: 'button', className: 'cell bpm', data: { act: 'askbpm' }, title: 'Half or double' }), key_: el('button', { type: 'button', className: 'cell key8', data: { act: 'askkey' } }), len: el('span', { className: 'cell len' }), note: el('div', { className: 'note' }) })
    e.small.className = 'mini'; e.small.dataset.act = 'from'
    e.wave = el('div', { className: 'wave' }, canvas, e.names, e.head)
    e.append(e.num, e.add, el('div', { className: 'who' }, e.t1, e.t2), e.wave, e.small, e.tick, e.bpm, e.key_, e.len, e.note)
    return e
  }
  function paintRow(e, t, i, fresh) {
    const on = chosen.has(t.id), ready = t.state === 'ready', open = isOpen(t), put = (node, words) => { if (node.textContent !== words) node.textContent = words }
    e.className = `row ${on ? 'on' : ''} ${on && lead === t.id ? 'lead' : ''} ${open ? 'open' : ''} ${ready ? '' : 'wait'} ${isNear(t) ? 'near' : ''} ${ms(t) ? 'ms' : ''}`; e.setAttribute('aria-selected', String(on))
    put(e.num, view.kind === 'list' ? String(i + 1) : ''); put(e.t1, t.name); put(e.t2, t.artist); e.t1.title = t.name
    const mode = asking?.id === t.id ? 'ask' : noteOf(t)
    e.dataset.mode = mode ?? ''
    put(e.bpm, ready ? String(Math.round(bpmOf(t))) : ''); put(e.len, ready || t.state ? time(t.seconds) : '')
    const k = !ready ? '' : t.mine && !t.key.yours ? '?' : keyOf(t) + (keySure(t) ? '' : '?')
    if (e.k !== k) { e.k = k; e.key_.replaceChildren(k.replace('?', ''), k.endsWith('?') ? el('i', { textContent: '?' }) : ''); e.key_.title = k ? `${k === '?' ? 'No key' : keyName(keyOf(t))}${k.endsWith('?') ? '. Not sure' : ''}` : '' }
    const sig = [t.id, mode, view.kind, lead === t.id, open, mode === 'ask' ? asking.what + keyOf(t) + t.grid.tempo : done(t), misfit(t), t.grid.ms, t.grid.tempo, app.work.queue[2] === t.id, app.back.map((b) => b.undone), canUseBack(t)].join()
    if (e.sig !== sig) { e.sig = sig; e.note.replaceChildren(...noteParts(t, mode, open)) }
    if (e.opens !== open) { e.opens = open; e.names.replaceChildren(...(open ? spots(t, true).map((s) => el('span', { textContent: s.name })) : [])) }
    if (open) [...e.names.children].forEach((x, n) => { x.className = lead === t.id && chosen.size < 2 && strip === n ? 'now' : '' })
    if (fresh) { poses.delete(t.id); e.drawn = ''; later.add(t.id) }
    e.small.hidden = !ready
    if (e.smallOf !== t.id || e.smallTheme !== theme) { const c = e.small.getContext('2d'); c.clearRect(0, 0, 9999, 9999); later.add(t.id) }
    if (!play.on || play.id !== t.id) e.head.hidden = e.tick.hidden = true
    drawRow(e, t, performance.now())
  }

  // ---- What a row says on its right side ----
  const offMs = (t) => Math.abs(t.grid.ms) > 3
  /** What changed since he touched this track. */
  function done(t) {
    const b = base.get(t.id), g = t.grid
    if (!b) return ''
    if (b.tempo !== g.tempo) return `Now ${Math.round(bpmOf(t))} BPM`
    if (b.ms !== g.ms) return `Moved ${Math.round(Math.abs(g.ms - b.ms))} ms`
    const n = g.parts[0].one - b.parts[0].one
    if (n) return `Moved ${beats(Math.abs(n))}`
    if (JSON.stringify(b.parts) !== JSON.stringify(g.parts)) return 'Moved from here on'
    return t.checked ? 'Marked as right' : ''
  }
  function noteOf(t) {
    if (t.state !== 'ready') return t.state === 'work' ? 'work' : lead === t.id ? 'wait' : null
    if (view.kind === 'back') return 'back'
    if (base.has(t.id) && done(t)) return half(t) ? 'half' : 'done'
    if (app.needs(t)) return view.kind === 'need' || lead === t.id ? 'need' : 'why'
    if (changedKey?.id === t.id) return 'keyed'
    return lead === t.id && offMs(t) ? 'ms' : null
  }
  function noteParts(t, mode, open) {
    const say = (words) => el('p', { textContent: words }), key = (title) => (view.kind === 'need' ? { title } : {}), offer = offMs(t) ? button('Put the lines on the kick', 'lines', '', key('L')) : null
    const strips = open ? [el('p', { className: 's2', textContent: 'Only from here on' }), el('p', { className: 's3', textContent: 'Only from here on' })] : []
    const why = t.why === 'lines' ? `Lines ${Math.round(Math.abs(t.grid.ms))} ms ${t.grid.ms > 0 ? 'late' : 'early'}` : WHY[t.why]
    if (mode === 'work') return [say('Finding beats')]
    if (mode === 'wait') return [app.work.queue.indexOf(t.id) < 3 ? say('This one is next') : button('Do this one first', 'first')]
    if (mode === 'why') return [say(why), ...strips]
    if (mode === 'need') return [say(why), t.why === 'lines' ? offer : t.why === 'tempo' ? button(`${Math.round(bpmOf(t) * 2)} instead of ${Math.round(bpmOf(t))}`, 'tempo', '', key('T')) : null, button('It’s right', 'ok', '', key('Return')), ...strips].filter(Boolean)
    if (mode === 'half') return [say(`${spots(t, true)[misfit(t)].name} doesn’t fit yet`), button('Undo', 'putback'), app.needs(t) ? button('It’s right', 'ok') : null, ...strips].filter(Boolean)
    if (mode === 'done') return [say(done(t)), button('Undo', 'putback'), view.kind === 'need' && lead === t.id ? button('Next', 'next', '', { title: 'Return' }) : null, ...strips].filter(Boolean)
    if (mode === 'keyed') return [say('Key changed'), button('Undo', 'oldkey')]
    if (mode === 'ms') return [offer]
    if (mode === 'back') { const b = app.back.find((x) => x.id === t.id); if (!b) return []; return [say(b.undone ? `${b.what}: as it was before` : b.what === 'Key' ? `Key: now ${keyOf(t)}, it was ${t.key.heard}` : 'First beat repaired on the player'), !b.undone ? button('Undo', 'undoback') : canUseBack(t) ? button('Use it again', 'useback') : null].filter(Boolean) }
    if (mode === 'ask' && asking.what === 'key') return [...likelyKeys(t.key.heard).map((k, i) => el('button', { type: 'button', className: 'choice8', aria: { pressed: String(k === keyOf(t) && (!t.mine || !!t.key.yours)) }, title: i ? `${i + 1}` : '1. The answer of the app', data: { act: 'setkey', key: k } }, el('b', { textContent: k }), el('span', { textContent: keyName(k) }))), el('button', { type: 'button', className: 'choice8 all', data: { act: 'allkeys' } }, el('b', { textContent: 'All' }), el('span', { textContent: '24' }))]
    if (mode === 'ask') return [.5, 1, 2].map((x) => el('button', { type: 'button', className: 'choice8', aria: { pressed: String(x === t.grid.tempo) }, data: { act: 'setbpm', key: String(x) } }, el('b', { textContent: Math.round(t.bpm * x) }), el('span', { textContent: x === t.grid.tempo ? 'Now' : x < t.grid.tempo ? 'Slower' : 'Faster' })))
    return strips
  }

  // ---- Drawing a row: the music glides to its place, or follows the pointer ----
  function drawRow(e, t, now) {
    const open = isOpen(t), h = open ? HIGH * 3 : HIGH, on = chosen.has(t.id)
    if (t.state !== 'ready') { const sig = `wait${theme}${page.scale}`; if (e.drawn !== sig) { e.drawn = sig; const c = fit(e.canvas, WIDTH, h); c.fillStyle = tones.hair; c.fillRect(0, h / 2 - .5, WIDTH, 1) } return }
    const places = spots(t, open), to = places.map((s) => shown(t, s.beat, hold) + late(t)), per = isNear(t) ? NEAR : PER
    let p = poses.get(t.id)
    if (!p || p.to.length !== to.length) { p = { from: to, to, at: to, per, fromPer: per, toPer: per, t0: -1e9 }; poses.set(t.id, p) }
    if (p.toPer !== per || to.some((x, i) => x !== p.to[i])) { p.from = p.at; p.to = to; p.fromPer = p.per; p.toPer = per; p.t0 = now }
    const k = calm.matches ? 1 : Math.min(1, (now - p.t0) / 160), ease = 1 - (1 - k) ** 3
    p.per = p.fromPer * (p.toPer / p.fromPer) ** ease
    const mine = pull?.moved && pull.ids.includes(t.id)
    p.at = p.to.map((x, i) => (mine && (!pull.here || i >= pull.strip) ? x - pull.dx / p.per : p.from[i] + (x - p.from[i]) * ease))
    if (k < 1) moving.add(t.id); else moving.delete(t.id)
    const showLines = on || t.why === 'tempo' && here(t), sig = [t.id, theme, page.scale, h, p.per, p.at, showLines, lead === t.id && strip, t.grid.tempo, t.grid.ms, t.grid.parts.map((x) => x.one)].join()
    if (e.drawn === sig) return
    e.drawn = sig
    const c = fit(e.canvas, WIDTH, h)
    places.forEach((s, i) => {
      const y = i * HIGH
      if (open && lead === t.id && chosen.size === 1 && strip === i) { c.fillStyle = tones.strip; c.fillRect(0, y, WIDTH, HIGH) }
      if (showLines) beatLines(c, t, { target: p.to[i], per: p.per, y, h: HIGH, colors: tones })
      music(c, t, { beat: s.beat, at: p.at[i], per: p.per, y: y + 3, h: HIGH - 6, colors: [tones.low, tones.mid, tones.high] })
    })
  }
  const redraw = (move = false) => list.measure(move)

  // ---- The rows of each place ----
  function sorted(all) {
    const f = { new: (a, b) => a.days - b.days, name: (a, b) => byName(a.name, b.name), bpm: (a, b) => bpmOf(a) - bpmOf(b), key: (a, b) => parseInt(keyOf(a)) - parseInt(keyOf(b)) || (keyOf(a) < keyOf(b) ? -1 : keyOf(a) > keyOf(b) ? 1 : 0), len: (a, b) => a.seconds - b.seconds }[sort.by], way = sort.down ? -1 : 1
    return [...all].sort((a, b) => (b.mine ? 1 : 0) - (a.mine ? 1 : 0) || way * f(a, b) || a.id - b.id)
  }
  function sync(move = false) {
    let all = []
    if (view.kind === 'all') all = sorted(app.tracks)
    if (view.kind === 'list') all = app.added ? app.playlist(view.id).ids.map(app.track) : []
    if (view.kind === 'back') all = app.back.map((b) => app.track(b.id))
    if (view.kind === 'need') {
      // Tracks that were repaired stay until he moves on. New ones come at the end, so that nothing moves under his hand.
      const known = new Set(queue = queue.filter((id) => here(app.track(id))))
      queue.push(...app.todo.filter((t) => !known.has(t.id)).map((t) => t.id)); all = queue.map(app.track)
    }
    list.set(search(all, text), move); emptyWords()
  }
  const typed = () => (text.length > 40 ? `${text.slice(0, 40)}…` : text)
  function emptyWords() {
    const none = !list.items.length && !['add', 'stick'].includes(view.kind), wait = app.work.queue.length
    empty.hidden = !none
    if (!none) return
    const counting = app.scan && !app.scan.done, bare = !app.tracks.length
    const words = text ? [`Nothing with “${typed()}”`, 'Try a part of the title, the artist, a key or a BPM.'] : bare && view.kind !== 'list' ? counting ? ['The files are counted first', 'Then the tracks come here by themselves.'] : ['No music yet', 'Add the folder that holds your tracks.']
      : view.kind === 'need' ? wait ? ['Nothing to check now', `${tracks(wait)} still wait for the analysis. New ones come here by themselves.`] : ['Nothing to check', `All ${count(app.tracks.length)} tracks have a first beat. Look down the line in All music: when an edge stands beside it, pull it.`]
      : view.kind === 'list' ? app.added ? ['This playlist is empty', 'Drag tracks here from All music, or choose some and press the + beside them.'] : [`${tracks(app.playlist(view.id).ids.length)} are in this playlist`, 'Now add the folder that holds them.'] : ['', '']
    empty.replaceChildren(el('div', {}, el('h2', { textContent: words[0] }), el('p', { textContent: words[1] }), text ? button('Clear the search', 'clear') : counting ? null : bare || (view.kind === 'list' && !app.added) ? button('Add music', 'goadd') : view.kind === 'need' || view.kind === 'list' ? button('All music', 'goall') : null))
  }

  // ---- Choosing ----
  /** Leaves the tracks that are no longer chosen: what was repaired is finished now. */
  function tidy(move = true) {
    for (const id of base.keys()) if (!chosen.has(id)) base.delete(id)
    for (const k of hold.keys()) if (!chosen.has(+k.split(':')[0])) hold.delete(k)
    if (changedKey && !chosen.has(changedKey.id)) changedKey = null
    if (view.kind === 'need') sync(move); else redraw(move)
  }
  function choose(ids, to = ids.at(-1) ?? null, { show = true, at = null, wait = false, middle = false } = {}) {
    if (to !== lead) asking = null
    chosen = new Set(ids); lead = to
    const t = lead1()
    strip = at ?? firstStrip(t)
    if (wait) redraw(); else tidy()
    if (show && t) { list.show(list.items.indexOf(t), middle); list.draw(true) }
    head()
  }
  /** With the mouse the list stands still: in "To check" the repaired rows stay in their places until he goes on with a key. */
  const pick = (t) => { if (lead !== t.id || chosen.size > 1) choose([t.id], t.id, { show: false, wait: view.kind === 'need' }) }
  const settle = () => (view.kind === 'need' ? redraw(true) : tidy())
  const inView = (t) => { const i = list.items.indexOf(t), y = list.top(i) + (isOpen(t) ? strip * HIGH : 0) - box.scrollTop; return i >= 0 && y > -HIGH / 2 && y < box.clientHeight - HIGH / 2 }
  /** Shows the chosen row again. True when it was out of view. */
  function bring() { const t = lead1(); if (!t || inView(t)) return false; list.show(list.items.indexOf(t)); list.draw(); return true }
  function step(d, more = false) {
    const all = list.items
    if (!all.length) return
    let i = all.indexOf(lead1())
    if (!more && i >= 0 && isOpen(all[i]) && strip + d >= 0 && strip + d < 3) { strip += d; redraw(); return }
    i = i < 0 ? Math.max(0, list.at(box.scrollTop + 10)) : Math.max(0, Math.min(all.length - 1, i + d))
    const id = all[i].id
    if (more) { chosen.add(id); choose([...chosen], id) } else choose([id])
  }
  /** Goes to the next track that needs him. */
  function next() {
    const all = list.items, i = all.indexOf(lead1()), rest = [...all.slice(i + 1), ...(view.kind === 'need' ? all.slice(0, Math.max(0, i)) : [])], t = rest.find(app.needs) ?? (view.kind === 'need' ? null : all[i + 1])
    choose(t ? [t.id] : [])
  }
  function range(id) {
    const all = list.items.map((t) => t.id), a = Math.max(0, all.indexOf(lead)), b = all.indexOf(id)
    return all.slice(Math.min(a, b), Math.max(a, b) + 1)
  }

  // ---- Moving the first beat ----
  const remember = (ids) => { for (const id of ids) if (!base.has(id)) { base.set(id, { ...copy(app.track(id).grid), checked: app.track(id).checked }); touched++ } }
  /** The first beat goes `d` beats later. `here`: only from this place on. */
  function move(ids, at, d, only) {
    ids = ids.filter((id) => app.track(id).state === 'ready')
    if (!d || !ids.length) return
    remember(ids); const where = new Map()
    for (const id of ids) { const t = app.track(id); spots(t, isOpen(t)).forEach((s, i) => { if (!only || i >= at) where.set(`${id}:${s.beat}`, shown(t, s.beat, hold) + d) }) }
    if (only) {
      const t = app.track(ids[0]), s = spots(t, true)[at], one = shown(t, s.beat, hold) + d, g = copy(t.grid), from = Math.min(one, Math.round(s.beat))
      g.parts = g.parts.filter((p, i) => !i || p.from < from - 16); g.parts.push({ from, one })
      for (const [k, v] of [...where].slice(0, 1)) hold.set(k, v)
      app.setGrid(t.id, g, 'First beat moved from here on')
    } else {
      for (const [k, v] of where) hold.set(k, v)
      if (ids.length > 1) app.many(`First beat moved, ${tracks(ids.length)}`, ids, (t) => shift(t.grid, d)); else app.shiftOne(ids[0], d)
    }
    // When one strip fits and another one doesn't, the track isn't finished: it goes on waiting for him.
    const left = ids.map(app.track).filter((t) => t.why && misfit(t) >= 0)
    for (const t of left) t.checked = false
    if (left.length) app.tell('grid', { ids: left.map((t) => t.id) })
  }
  const forget = (id) => { for (const k of hold.keys()) if (k.startsWith(`${id}:`)) hold.delete(k) }
  /** Puts one track back as it was before he touched it, also when he repaired others after it. */
  function putBack(t) {
    const b = base.get(t.id)
    pick(t); forget(t.id); app.setGrid(t.id, { ms: b.ms, tempo: b.tempo, parts: b.parts.map((p) => ({ ...p })) }, 'Put back as it was'); t.checked = b.checked; app.tell('grid', { id: t.id })
  }
  function moveMs(id, by) { by = Math.round(by * 10) / 10; if (!by) return; remember([id]); app.nudge(id, by) }
  const hereOnly = (t) => isOpen(t) && strip > 0 && chosen.size < 2
  function arrow(way) {
    const t = lead1()
    if (!t || t.state !== 'ready') return step(1)
    // The picture moves with the arrow, so the first beat goes the other way in the music.
    if (chosen.size < 2 && t.why === 'lines' && here(t)) moveMs(t.id, -way); else move([...chosen], strip, -way, hereOnly(t))
  }
  function right(t) {
    // Return after a repair goes to the strip that doesn't fit yet. A second Return says that it is right.
    if (base.has(t.id) && done(t) && half(t) && strip !== misfit(t)) { strip = misfit(t); redraw(); return }
    if (app.needs(t)) { remember([t.id]); app.confirm(t.id) }
    next()
  }
  function undo() {
    if (pull || carry) return
    const u = app.undo()
    if (!u) return
    const ids = u.ids ?? (u.id === undefined ? [] : [u.id])
    ids.forEach(forget)
    if (u.label === 'Key changed') changedKey = null
    if (u.label === TAKEN) takenBack.pop()
    if (view.kind === 'back') redraw()
    if (view.kind === 'need') for (const id of ids) if (app.needs(app.track(id)) && !queue.includes(id)) queue.splice(Math.max(0, queue.indexOf(lead)), 0, id)
    if (['need', 'all', 'list'].includes(view.kind)) { sync(true); const seen = ids.filter((id) => list.items.some((t) => t.id === id)); if (seen.length) choose(seen, seen[0], { wait: view.kind === 'need' }) }
  }
  function listen(t = lead1() ?? list.items[0]) {
    if (play.on) return play.stop()
    if (!t || t.state !== 'ready') return
    if (lead !== t.id) choose([t.id])
    const one = shown(t, spots(t, isOpen(t))[isOpen(t) ? strip : 0].beat, hold); play.start(t.id, Math.max(0, one - 8), { loop: loopAt(one) })
  }
  const loopAt = (one) => [Math.max(0, one - 8), Math.max(8, one + 8)]

  // ---- The words around the list ----
  const widen = () => { const f = getComputedStyle(name); pen.font = `${f.fontWeight} ${f.fontSize} ${f.fontFamily}`; name.style.width = `${Math.min(330, Math.ceil(pen.measureText(name.value).width) + 20)}px` }
  name.oninput = widen
  function head() {
    const p = view.kind === 'list' ? app.playlist(view.id) : null, n = list.items.length, running = app.work.running && p?.ids.some((id) => app.track(id).state === 'wait')
    title.hidden = !!p; name.hidden = !p; if (p && document.activeElement !== name) { name.value = p.name; widen() }
    title.textContent = { all: 'All music', need: 'To check', back: 'From the player', add: 'Add music', stick: app.stick.name ?? 'Stick' }[view.kind] ?? ''
    sub.textContent = view.kind === 'stick' ? (app.stick.size ? `${app.stick.size} GB` : '') : view.kind === 'add' ? '' : chosen.size > 1 ? `${chosen.size} chosen` : view.kind === 'need' ? (app.todo.length ? tracks(app.todo.length) : n ? 'Everything is checked' : '') : `${tracks(p && !app.added ? p.ids.length : n)}${p && n && !running ? `, ${Math.floor(list.items.reduce((s, t) => s + t.seconds, 0) / 3600)} h ${Math.round(list.items.reduce((s, t) => s + t.seconds, 0) / 60) % 60} min` : ''}`
    renew(acts, p ? [running ? button('Analyse it first', 'listfirst') : null, button('Delete', 'dellist', '', { title: 'Delete this playlist. The tracks stay' })] : [])
    back.hidden = !app.canUndo; back.textContent = `Undo: ${app.canUndo ?? ''}`
    const t = play.on ? app.track(play.id) : null
    playing.classList.toggle('stop', !!t); beat.hidden = !t; what.textContent = t ? t.title : ''; playing.title = t ? 'Stop (Space or Escape)' : 'Listen (Space)'; playing.setAttribute('aria-label', t ? 'Stop' : 'Listen')
    playing.hidden = !t && (!n || ['add', 'stick'].includes(view.kind)) // what sounds can be stopped everywhere
    const by = (id, words) => (view.kind === 'all' ? el('button', { type: 'button', className: `by ${id}`, data: { act: 'sort', key: id }, aria: { pressed: String(sort.by === id) }, textContent: words + (sort.by === id ? (sort.down ? ' ↓' : ' ↑') : '') }) : el('span', { className: `by ${id}`, textContent: id === 'new' ? '' : words }))
    const few = ['need', 'back'].includes(view.kind), learn = view.kind === 'need' && n && touched < 3
    renew(heads, [by('new', 'Newest'), by('name', 'Title'), el('span', { className: 'by first', textContent: 'First beat' }), learn ? el('span', { className: 'by how', textContent: `Pull the waveform until the ${document.documentElement.dataset.theme === 'dark' ? 'bright' : 'dark'} part starts at the red line.` }) : null, few ? null : [el('span', { className: 'by span', textContent: 'Whole track' }), by('bpm', 'BPM'), by('key', 'Key'), by('len', 'Length')]].flat())
    hints()
    // The banner has two halves, so that no word lies under the red line.
    const s = app.scan, words = list.items.near && n ? [`Nothing is called “${typed()}”. Close to it:`, '', button('Clear the search', 'clear')]
      : view.kind === 'back' ? [((k) => `${k} ${k === 1 ? 'repair' : 'repairs'} from the player ${k === 1 ? 'is' : 'are'} in your library.`)(app.back.filter((b) => !b.undone).length), 'You made them on the player. Each one can be undone here.', button('Go to the stick', 'gostick')]
      : view.kind === 'all' && s?.done && news ? [`${count(app.list.length)} tracks added from ${s.folder}. ${s.copies} double files left out.`, `${s.broken.length} files can’t be read: ${s.broken.join(', ')}`, button('OK', 'gotit')] : null
    if (words) renew(note, [el('div', { className: 'before', textContent: words[0] }), el('div', { className: 'after' }, el('span', { textContent: words[1] }), words[2])])
    if (note.hidden !== !words) { note.hidden = !words; list.draw() } // the list is taller or lower now
  }
  const work = el('div', { className: 'work' }), port = el('button', { type: 'button', className: 'port', data: { act: 'gostick' } }), items = el('nav', { aria: { label: 'Places' } })
  side.append(el('div', { className: 'bar' }, lights()), items, el('div', { className: 'low' }, work, port))
  function sidebar() {
    const n = app.todo.length, open = (k, id) => view.kind === k && view.id === id, item = (act, words, number, on, data = {}) => el('button', { type: 'button', className: 'item', aria: { current: String(on) }, data: { act, ...data } }, el('span', { textContent: words }), el('b', { textContent: number }))
    const undone = app.back.filter((b) => !b.undone).length
    renew(items, [item('goall', 'All music', app.tracks.length ? count(app.tracks.length) : '', open('all')), item('goneed', 'To check', n ? String(n) : '', open('need')), app.back.length ? item('goback', 'From the player', String(undone || ''), open('back')) : null, item('goadd', 'Add music', '', open('add')),
      el('div', { className: 'title' }, 'Playlists', el('button', { type: 'button', className: 'plus', textContent: '+', title: 'New playlist. You can also drop tracks here', aria: { label: 'New playlist' }, data: { act: 'newlist', drop: 'new' } })),
      el('div', { className: 'lists' }, app.playlists.map((p) => item('golist', p.name, String(p.ids.length), open('list', p.id), { key: p.id, drop: p.id })), app.playlists.length ? null : el('p', { textContent: 'No playlists yet.' }), app.playlists.length || app.imported ? null : el('button', { type: 'button', className: 'link', textContent: 'Bring them from rekordbox', data: { act: 'goadd' } }))])
    const w = app.work, left = app.secondsLeft, sum = w.done + w.queue.length; work.hidden = !w.running
    if (w.running) {
      if (!work.firstChild) work.append(el('p', {}, el('b')), el('div', { className: 'gauge' }, el('i')), el('p', { className: 'left' }), el('div', {}, button('Pause', 'pause'), el('span', { textContent: 'You can close the window. The work goes on.' })))
      work.querySelector('b').textContent = w.paused ? 'Paused' : 'Finding beats'; work.querySelector('i').style.transform = `scaleX(${w.done / sum})`
      work.querySelector('.left').textContent = `${count(w.done)} of ${count(sum)} tracks\n${left > 3600 ? `About ${Math.floor(left / 3600)} h ${Math.floor(left / 60) % 60} min left` : `About ${Math.max(1, Math.round(left / 60))} min left`}`; work.querySelector('.key').textContent = w.paused ? 'Go on' : 'Pause'
    }
    const [a, b] = stickLine(), pic = `${drawing(184, 34)}`
    if (port.pic !== pic + a + b) { port.pic = pic + a + b; port.innerHTML = pic; port.append(el('span', {}, el('b', { textContent: a }), el('em', { textContent: b }))) }
    port.setAttribute('aria-current', String(view.kind === 'stick'))
  }
  function frameFor() { const on = ['add', 'stick'].includes(view.kind); other.hidden = !on; main.classList.toggle('noline', view.kind === 'stick'); main.classList.toggle('nolist', on); main.classList.toggle('needview', view.kind === 'need' || view.kind === 'back'); return on }
  /** The two pages that are no list: adding music, and the stick. */
  function pages() {
    if (frameFor()) renew(other, [view.kind === 'stick' ? stickPage(does.goneed) : addPage()])
  }
  let told = ''
  function addPage() {
    const s = app.scan, i = app.imported
    const folder = s && !s.done ? [el('h2', { className: 'counted', textContent: `${count(s.files)} files` }), el('p', { textContent: `Counting what is in ${s.folder}. Then the analysis begins by itself.` })]
      : app.added ? [el('h2', { textContent: `${s?.folder ?? 'Music/DJ'} is in the app` }), el('p', { textContent: `${count(app.list.length)} tracks. New files in this folder come in by themselves.` }), button('Add another folder', 'addfolder'), told ? el('p', { textContent: told }) : null]
        : [el('h2', { textContent: 'Add a folder with music' }), el('p', { textContent: 'Drop it on this window, or choose it. The files stay where they are, and the app doesn’t change them.' }), button('Choose a folder', 'addfolder', 'chief')]
    const lists = i ? [el('h2', { textContent: `${i.playlists} playlists are here` }), el('p', { textContent: `${count(i.found)} tracks found, ${i.missing} tracks not found.${app.added || s ? '' : ' Now add the folder that holds the tracks.'}` })]
      : [el('h2', { textContent: 'Bring my rekordbox playlists' }), el('ol', {}, el('li', { textContent: 'In rekordbox, choose File, then Export Collection in xml format.' }), el('li', { textContent: 'Choose that file here.' })), el('p', { textContent: 'It brings the playlists only. The tracks must be in a folder that you added.' }), button('Choose the xml file', 'importlists')]
    return el('div', { className: 'addpage' }, el('div', { className: 'before' }, el('p', { textContent: 'Each track gets a row.' }), el('p', { textContent: 'The sound that starts on its first beat' }), el('p', { textContent: 'will stand on this red line.' })), el('div', { className: 'after' }, el('section', {}, folder.filter(Boolean)), el('section', {}, lists)))
  }
  /** Lets go of everything that he holds. */
  function loose() {
    pull = carry = null; pressing = false; win.classList.remove('pulling', 'carrying'); ghost.hidden = mark.hidden = true
    for (const x of side.querySelectorAll('.into')) x.classList.remove('into')
  }
  /** What was begun in one place never changes anything in the next one. */
  function cancel() { visit++; loose(); near = over = asking = null; closePop() }
  function go(kind, id) {
    cancel(); view = { kind, id }; queue = []; text = find.value = ''; box.scrollTop = other.scrollTop = 0; told = ''
    chosen = new Set(); lead = null; base.clear(); hold.clear(); changedKey = null; all()
  }
  function all() { frameFor(); head(); sync(); head(); sidebar(); pages() }

  // ---- The choice of a playlist, and all keys ----
  const closePop = () => { pop.hidden = true; pop.replaceChildren() }
  function openPop(x, y, cls, ...inside) {
    pop.className = `pop ${cls}`; pop.replaceChildren(...inside.flat().filter(Boolean)); pop.hidden = false
    pop.style.left = `${Math.min(x, 1512 - pop.offsetWidth - 10)}px`; pop.style.top = `${Math.min(y, 860 - pop.offsetHeight - 10)}px`
  }
  const placeOf = (e) => { const p = pointer({ clientX: e.getBoundingClientRect().left, clientY: e.getBoundingClientRect().bottom }, win); return p }
  function askList() {
    const ids = [...chosen], e = list.live.get(lead)
    if (!ids.length || !e) return
    const p = placeOf(e.add), line = (n, words, f, sum = '') => el('button', { type: 'button', className: 'item', onclick: () => { closePop(); f() } }, el('kbd', { textContent: n }), el('span', { textContent: words }), el('b', { textContent: sum }))
    openPop(p.x, p.y + 2, 'which', el('p', { textContent: `Add ${ids.length > 1 ? tracks(ids.length) : `“${lead1().title}”`} to` }), el('div', { className: 'many' }, app.playlists.map((l, i) => line(i < 9 ? i + 1 : '', l.name, () => { const fresh = app.addTo(l.id, ids); if (!fresh) app.undo() }, ids.every((id) => l.ids.includes(id)) ? 'In it' : ''))), line('N', 'New playlist', () => newList(ids)),
      view.kind === 'list' ? line('⌫', 'Take out of this playlist', takeOut) : null)
  }
  function newList(ids = []) { const p = app.newList('New playlist', ids); go('list', p.id); name.focus(); name.select() }
  function takeOut() { if (view.kind !== 'list' || !chosen.size) return; const i = list.items.indexOf(lead1()), ids = [...chosen]; app.takeFrom(view.id, ids); sync(true); const t = list.items[Math.min(i, list.items.length - 1)]; choose(t ? [t.id] : []) }
  function askKeys(t) {
    const e = list.live.get(t.id), p = placeOf(e.note)
    openPop(p.x - 400, p.y + 2, 'keys24', allKeys.map((k) => el('button', { type: 'button', className: 'choice8', aria: { pressed: String(k === keyOf(t) && (!t.mine || !!t.key.yours)) }, onclick: () => { closePop(); setKey(t, k) } }, el('b', { textContent: k }), el('span', { textContent: keyName(k) }))))
  }
  function setKey(t, k) { asking = null; changedKey = { id: t.id, was: t.key.yours }; app.setKey(t.id, k) }

  // ---- Buttons ----
  const does = {
    goall: () => go('all'), goneed: () => { go('need'); if (list.items[0]) choose([list.items[0].id]) }, goback: () => go('back'), goadd: () => go('add'), gostick: () => go('stick'), golist: (_, b) => go('list', b.dataset.key),
    ok: (t) => { pick(t); if (app.needs(t)) { remember([t.id]); app.confirm(t.id) } }, putback: putBack, oldkey: (t) => { const { was } = changedKey; changedKey = null; app.setKey(t.id, was) }, next, undo, play: () => listen(), clear: () => { text = find.value = ''; sync(); head() },
    lines: (t) => { pick(t); remember([t.id]); app.nudge(t.id, -t.grid.ms) }, tempo: (t) => { pick(t); remember([t.id]); app.setTempo(t.id, t.grid.tempo * 2) },
    first: (t) => app.first([...chosen, t.id]), listfirst: () => app.first(app.playlist(view.id).ids), pause: () => app.pause(), gotit: () => { news = false; head() },
    askkey: (t) => { pick(t); if (t.mine && !t.key.yours) askKeys(t); else if (t.state === 'ready') { asking = { id: t.id, what: 'key' }; redraw() } }, askbpm: (t) => { pick(t); if (t.state === 'ready') { asking = { id: t.id, what: 'bpm' }; redraw() } },
    setkey: (t, b) => setKey(t, b.dataset.key), allkeys: askKeys, setbpm: (t, b) => { asking = null; if (+b.dataset.key === t.grid.tempo) return redraw(); remember([t.id]); app.setTempo(t.id, +b.dataset.key) },
    add: (t) => { if (chosen.has(t.id)) lead = t.id; else pick(t); askList() }, undoback: (t) => { takenBack.push(t.id); app.undoBack(app.back.findIndex((b) => b.id === t.id)) }, useback: undo,
    from: (t, b, e) => { if (t.state !== 'ready') return; pick(t); const n = Math.max(0, pointer(e, b).x / SPAN * t.beats); play.start(t.id, Math.floor(n / 4) * 4 + ((t.grid.parts[0].one % 4) + 4) % 4) },
    sort: (_, b) => { const by = b.dataset.key; sort = { by, down: sort.by === by && !sort.down }; box.scrollTop = 0; sync(); head() },
    newlist: () => newList(), dellist: () => { const id = view.id; go('all'); app.removeList(id) },
    addfolder: () => { if (!app.addFolder()) told = 'In this prototype there is only one folder, and it is already in the app.'; pages() }, importlists: () => app.importRekordbox(),
  }
  win.addEventListener('click', (e) => { const b = e.target.closest('[data-act]'), row = e.target.closest('.row'); if (b && !carry?.moved) does[b.dataset.act]?.(row?.track, b, e) })
  // A press that was begun in another place is no click here.
  win.addEventListener('click', (e) => { if (e.detail && pressedIn !== visit) { e.stopPropagation(); e.preventDefault() } }, true)
  // A click never takes the keyboard away from the list.
  win.addEventListener('mousedown', (e) => { if (e.target.closest('input')) return; e.preventDefault(); if (win.contains(document.activeElement)) document.activeElement.blur() })
  win.addEventListener('pointerdown', (e) => { pressing = true; pressedIn = visit; if (!pop.contains(e.target)) closePop() }, true)
  const lift = () => { pressing = false }
  addEventListener('pointerup', lift, true); addEventListener('pointercancel', lift, true)
  find.oninput = () => { const t = find.value; if (['add', 'stick'].includes(view.kind)) go('all'); text = find.value = t; asking = null; box.scrollTop = 0; chosen = new Set(); lead = null; sync(); head() }
  name.onchange = () => { const p = app.playlist(view.id), words = name.value.trim(); if (p && words && words !== p.name) app.rename(p.id, words); else if (p) { name.value = p.name; widen() } }

  // ---- Pulling the music, and carrying rows ----
  box.addEventListener('pointerdown', (e) => {
    const row = e.target.closest('.row')
    if (e.button || !row || e.target.closest('button, .mini')) return
    const t = row.track, wave = e.target.closest('.wave'), more = e.shiftKey || e.metaKey || e.ctrlKey, at = isOpen(t) && wave ? Math.min(2, Math.max(0, Math.floor(pointer(e, row).y / HIGH))) : firstStrip(t)
    if (more) { const ids = e.shiftKey ? range(t.id) : chosen.has(t.id) ? [...chosen].filter((x) => x !== t.id) : [...chosen, t.id]; choose(ids, e.shiftKey ? lead ?? t.id : ids.includes(t.id) ? t.id : ids.at(-1) ?? null, { show: false, wait: view.kind === 'need' }); return }
    const kept = chosen.has(t.id) && chosen.size > 1
    if (kept) lead = t.id
    else if (lead !== t.id || strip !== at) choose([t.id], t.id, { show: false, at, wait: true })
    box.setPointerCapture(e.pointerId)
    const p = pointer(e, box)
    if (wave && t.state === 'ready') pull = { ids: kept ? [...chosen] : [t.id], id: t.id, x: p.x, dx: 0, moved: false, strip: at, open: isOpen(t), here: isOpen(t) && at > 0 && !kept, kept }
    else carry = { ids: kept ? [...chosen] : [t.id], id: t.id, x: p.x, y: p.y, moved: false, kept }
  })
  box.addEventListener('pointermove', (e) => {
    const row = e.target.closest?.('.row')
    over = !pull && row?.track && e.target.closest('.wave') ? row.track.id : over
    if (pull) {
      const dx = pointer(e, box).x - pull.x
      if (!pull.moved && Math.abs(dx) < 3) return
      pull.moved = true; pull.dx = dx; win.classList.add('pulling')
    } else if (carry) carryTo(e)
  })
  box.addEventListener('pointerleave', () => { over = null })
  const drop = (e, keep = true) => {
    const p = pull, c = carry, here_ = visit; loose()
    if (p) {
      const t = app.track(p.id), pose = poses.get(p.id), per = pose?.per ?? PER, d = Math.round(-p.dx / per)
      for (const id of p.ids) { const q = poses.get(id); if (q) { q.from = q.at; q.t0 = performance.now(); moving.add(id) } }
      if (p.moved && keep) {
        if (ms(t) && !p.kept) moveMs(t.id, -p.dx / per * 60000 / t.bpm)
        // The app itself says that the start is right here and the end isn't: then the pull counts from the break on.
        else if (!p.open && t.why === 'turn' && app.needs(t) && !p.kept) { opened.add(t.id); strip = 1; move([t.id], 1, d, true) } else move(p.ids, p.strip, d, p.here)
      } else if (!p.moved && p.kept) choose([p.id], p.id, { show: false, wait: true })
      settle()
    } else if (c) { if (c.moved && keep) c.to?.(); else if (!c.moved && c.kept) choose([c.id], c.id, { show: false, wait: true }); settle(); if (c.moved && here_ === visit) { carry = c; setTimeout(() => { carry = null }) } }
    head()
  }
  box.addEventListener('pointerup', (e) => { if (pull || carry) drop(e) }); box.addEventListener('pointercancel', (e) => { if (pull || carry) drop(e, false) })
  box.addEventListener('dblclick', (e) => { const row = e.target.closest('.row'); if (row && !e.target.closest('button, .mini')) toggle(row.track) })
  function toggle(t) { if (!t || t.state !== 'ready') return; const was = isOpen(t); opened.delete(t.id); shut.delete(t.id); if (was) { if (isOpen(t)) shut.add(t.id) } else opened.add(t.id); strip = was ? 0 : firstStrip(t); redraw(true); list.show(list.items.indexOf(t)) }
  function carryTo(e) {
    const c = carry, p = pointer(e, box), w = pointer(e, win)
    if (!c.moved && Math.hypot(p.x - c.x, p.y - c.y) < 5) return
    if (!c.moved) { c.moved = true; win.classList.add('carrying'); ghost.textContent = c.ids.length > 1 ? tracks(c.ids.length) : app.track(c.id).title; ghost.hidden = false }
    ghost.style.transform = `translate(${w.x + 12}px, ${w.y + 10}px)`; c.y1 = p.y; c.to = null; mark.hidden = true
    for (const x of side.querySelectorAll('.into')) x.classList.remove('into')
    const goal = document.elementFromPoint(e.clientX, e.clientY)?.closest('[data-drop]')
    if (goal) { goal.classList.add('into'); c.to = () => { if (goal.dataset.drop === 'new') newList(c.ids); else if (!app.addTo(goal.dataset.drop, c.ids)) app.undo() } }
    else if (view.kind === 'list' && !text && p.x > 0 && p.y > 0 && p.y < box.clientHeight) {
      const y = p.y + box.scrollTop, i = Math.min(list.items.length - 1, list.at(y)), at = i + (y > list.top(i) + HIGH / 2 ? 1 : 0)
      mark.hidden = false; mark.style.transform = `translateY(${list.top(at) - box.scrollTop - 1}px)`; c.to = () => app.addTo(view.id, c.ids, at)
    }
  }

  // ---- Keys ----
  const digit = (n) => { if (!pop.hidden) pop.querySelectorAll('.item')[n - 1]?.click(); else if (asking) list.live.get(asking.id)?.note.querySelectorAll('.choice8')[n - 1]?.click(); else return false }
  const inList = (f) => () => (['add', 'stick'].includes(view.kind) ? false : pull || carry ? undefined : f())
  // Letters are keys only in "To check". In every other list they search.
  const inNeed = (f) => inList(() => (view.kind === 'need' ? f() : false))
  // A key never changes a track that he can't see: the first press only shows it.
  const seen = (f) => () => { if (!bring()) return f() }, shown1 = (f) => () => { bring(); return f() }
  keys({
    ArrowDown: inList(() => step(1)), ArrowUp: inList(() => step(-1)), 'shift+ArrowDown': inList(() => step(1, true)), 'shift+ArrowUp': inList(() => step(-1, true)), ArrowLeft: inList(seen(() => arrow(-1))), ArrowRight: inList(seen(() => arrow(1))),
    'alt+ArrowLeft': inList(seen(() => { if (lead1()?.state === 'ready') moveMs(lead, 1) })), 'alt+ArrowRight': inList(seen(() => { if (lead1()?.state === 'ready') moveMs(lead, -1) })),
    Enter: inList(seen(() => { const t = lead1(); if (view.kind !== 'need') { if (t) toggle(t); else step(1) } else if (t) right(t); else next() })), ' ': () => (play.on ? play.stop() : inList(shown1(() => listen()))()), 'mod+z': undo, 'mod+a': inList(() => choose(list.items.map((t) => t.id), lead ?? list.items[0]?.id, { show: false })),
    o: inNeed(shown1(() => toggle(lead1()))), k: inNeed(shown1(() => { if (lead1()) does.askkey(lead1()) })), t: inNeed(seen(() => { const t = lead1(); if (t?.why === 'tempo' && app.needs(t)) does.tempo(t); else if (t) does.askbpm(t) })), l: inNeed(seen(() => { const t = lead1(); if (t && offMs(t)) does.lines(t) })), p: inNeed(shown1(askList)), n: () => (pop.hidden ? false : digit(app.playlists.length + 1)),
    Backspace: inList(seen(takeOut)), Delete: inList(seen(takeOut)), '/': () => find.focus(), '!mod+f': () => find.focus(),
    '!Escape': () => { if (pull || carry) return drop(null, false); if (!pop.hidden) return closePop(); if (asking) { asking = null; return redraw() } if (document.activeElement === find) { text = find.value = ''; find.blur(); sync(); head(); return } if (document.activeElement === name) { name.value = app.playlist(view.id).name; widen(); name.blur(); return } if (play.on) play.stop(); else if (chosen.size) choose([]); else if (text) does.clear() },
    '!ArrowDown': () => { find.blur(); step(1) }, '!Enter': () => { const e = document.activeElement; e.blur(); if (e === find) step(1) },
    ...Object.fromEntries([1, 2, 3, 4, 5, 6, 7, 8, 9].map((n) => [String(n), () => digit(n)])),
  })
  // Typing in a list searches. The letter goes into the field, because the field has the focus before the letter is written.
  addEventListener('keydown', (e) => {
    if (e.defaultPrevented || win.hidden || e.key.length !== 1 || e.key === ' ' || e.metaKey || e.ctrlKey || e.altKey || !['all', 'list', 'back'].includes(view.kind) || !pop.hidden || pull || carry || e.target.closest?.('input, select, textarea')) return
    find.focus(); find.select()
  })
  // Option brings the row under the pointer closer, and pulling moves the lines in milliseconds.
  addEventListener('keydown', (e) => { if (e.key !== 'Alt' || pull || near !== null || win.hidden || ['add', 'stick'].includes(view.kind)) return; const t = app.track(over ?? lead); if (t?.state === 'ready') { near = t.id; redraw() } e.preventDefault() })
  const far = () => { if (near === null) return; if (pull?.moved) drop(null); near = null; redraw() }
  addEventListener('keyup', (e) => { if (e.key === 'Alt') far() }); addEventListener('blur', far)

  // ---- What happens in the app ----
  const dress = () => { theme++; tones = colorsOf({ low: '--low', mid: '--mid', high: '--high', bar: '--bar', beat: '--beat', hair: '--hair', strip: '--strip', span: '--span', span2: '--span2' }) }
  dress()
  app.on((what_, more) => {
    if (what_ === 'scene') return // moment() comes next and begins again
    if (view.kind === 'list' && !app.playlist(view.id)) go('all') // the playlist is gone
    if (what_ === 'theme') { dress(); all() } else if (what_ === 'size') redraw()
    else if (what_ === 'scan') { if (!app.scan) return; if (app.scan.done) { news = true; if (view.kind === 'add') go('all'); else all() } else if (view.kind === 'add') pages(); else if (!app.scan.files) go('add') } // later he may look elsewhere while it counts
    else if (what_ === 'grid' || what_ === 'key') {
      if (play.on && what_ === 'grid' && (more?.id === play.id || more?.ids?.includes(play.id)) && app.playing.loop) { const t = app.track(play.id), one = shown(t, spots(t, isOpen(t))[isOpen(t) ? strip : 0].beat, hold), loop = loopAt(one), b = play.at(); play.start(t.id, b >= loop[0] && b < loop[1] ? b : loop[0], { loop }) }
      redraw(true); sidebar(); head()
    } else if (what_ === 'lists') { if (view.kind === 'list' && !app.playlist(view.id)) go('all'); else { sync(true); head(); sidebar(); pages() } }
    else if (what_ === 'work') { if (view.kind === 'need') { const none = !list.items.length; sync(); if (none && lead === null && list.items[0]) choose([list.items[0].id]) } else if (more?.ids?.some((id) => list.live.has(id)) || !more) list.measure(); else list.draw(); sidebar(); head(); if (view.kind === 'stick') pages() }
    else if (what_ === 'stick') { sidebar(); head(); if (view.kind === 'stick') pages() }
    else if (what_ === 'tracks') all()
    else if (what_ === 'own') { go('all'); choose([more.id]); listen(app.track(more.id)) } // his own file: in its row, playing round the red line
    else if (what_ === 'play' || what_ === 'undo') { head(); if (what_ === 'play') redraw() }
  })

  function frame(now) {
    const ids = pull?.moved ? [...new Set([...moving, ...pull.ids])] : [...moving]
    for (const id of ids) { const e = list.live.get(id); if (e) drawRow(e, e.track, now); else moving.delete(id) }
    // The small pictures of whole tracks cost more: they are drawn when there is time.
    const stop = performance.now() + 5
    for (const id of later) {
      later.delete(id); const e = list.live.get(id)
      if (e && e.track.state === 'ready') { e.smallOf = id; e.smallTheme = theme; whole(fit(e.small, SPAN, 22), e.track, { w: SPAN, h: 22, colors: { low: tones.span2, mid: tones.span }, step: 2, gap: .5 }) }
      if (performance.now() > stop) break
    }
    if (play.on) {
      const b = play.at(), t = app.track(play.id), e = list.live.get(play.id), n = countAt(t.grid, b - late(t))
      if (beat.n !== n) { beat.n = n; [...beat.children].forEach((x, i) => { x.className = i + 1 === n ? 'now' : '' }) }
      const p = poses.get(play.id)
      if (e && p) {
        const at = p.at.findIndex((x) => Math.abs(b - x) * p.per < LEFT), x = at < 0 ? -1 : LEFT + (b - p.at[at]) * p.per
        e.head.hidden = at < 0; e.head.style.transform = `translate(${x}px, ${at * HIGH}px)`; e.tick.hidden = false; e.tick.style.transform = `translateX(${b / t.beats * SPAN}px)`
      }
    }
    if (carry?.moved) { const d = carry.y1 < 30 ? -9 : carry.y1 > box.clientHeight - 30 ? 9 : 0; if (d) box.scrollTop += d }
  }

  return {
    frame,
    moment(m) {
      cancel(); play.stop(); opened.clear(); takenBack.length = touched = 0; shut.clear(); poses.clear(); news = false; sort = { by: 'new', down: false }; near = null
      go({ empty: 'add', adding: 'add', doubt: 'need', write: 'stick', full: 'stick', pulled: 'stick', back: 'back', playlist: 'list' }[m] ?? 'all', m === 'playlist' ? app.playlists[0].id : undefined)
      if (m === 'analysing') { list.show(app.work.done + 6, true); list.draw() } // so that he sees the edge grow
      if (m === 'doubt') choose([SAMPLE.one])
      if (m === 'key') choose([SAMPLE.key], SAMPLE.key, { middle: true })
    },
    own() {}, // the store tells it: see 'own' above
  }
}

stage({
  name: 'Line', line: 'All first beats on one red line. You see the wrong one.', mount,
  tries: {
    empty: 'Choose a folder. Your rekordbox playlists can come first or later.',
    adding: 'The files are counted. The double and broken files are named when it is finished.',
    analysing: 'Edges grow while it works. Choose a waiting track and press “Do this one first”. Open “To check” meanwhile.',
    list: 'Scroll, and look only at the red line. Search “hollow engine”: the app was sure of it, and it is wrong. Pull its waveform.',
    doubt: 'Pull each waveform left or right until the dark part starts at the red line (in dark: the bright part). Or use ← and →, then Return.',
    key: 'Click on 8B? in the row, then on the right key: 8A.',
    playlist: 'Drag a row by its title to give it a new place, or onto a playlist. The + beside a row adds it to a playlist, Backspace takes it out.',
    write: 'Write the stick, and pull it out before it is finished with the button above.',
    full: 'Everything doesn’t fit. Choose what goes on the stick.',
    pulled: 'Put the stick back with the button above. It is repaired, and the writing goes on.',
    back: 'Three repairs came home from the player. Undo one.',
  },
})
