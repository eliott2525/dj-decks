'use strict'

// The eyes of break_hands.py inside the page. It writes down every message to the program and every answer, can lose,
// refuse or hold them back, and says what is wrong in the window at this moment. It finds everything by role and name.
window.hands = (() => {
  const now = () => performance.now(), round = n => Math.round(n)
  const program = window.pretend
  const hands = {
    step: 0, sent: [], errors: [], harmless: 0,
    // What stands between the hand and the program: {op: words}, {op: true} and {op: milliseconds}.
    refuse: {}, never: {}, hold: {},
  }
  for (const op of new URLSearchParams(location.search).getAll('fail')) hands.refuse[op] = 'The library can’t be read.'

  /* ---------- what the program was asked, and what it said ---------- */

  const truth = { songs: new Map(), playlists: [], deleted: [], state: null, found: null }
  // The Mac window has a port of its own, with single words. Nothing there reaches the program.
  const asked = new Map(), ports = new Set(['library', 'choose', 'exportTo'].map(name => webkit.messageHandlers[name]).filter(Boolean))
  for (const port of ports) {
    const post = port.postMessage.bind(port)
    port.postMessage = raw => {
      const { session, number, op, args } = JSON.parse(raw)
      const one = { op, args, step: hands.step, at: now(), end: null, error: null }
      asked.set(number, one)
      if (op !== 'mixState') hands.sent.push(one)
      if (hands.never[op]) return
      const go = () => hands.refuse[op] ? decks.receive({ session, number, error: hands.refuse[op] }) : post(raw)
      if (hands.hold[op] || hands.refuse[op]) setTimeout(go, hands.hold[op] ?? 0)
      else return go()
    }
  }

  const receive = decks.receive
  decks.receive = message => {
    const one = asked.get(message.number)
    if (one && ('result' in message || 'error' in message)) {
      asked.delete(message.number)
      one.end = now()
      one.error = message.error ?? null
      if (!message.error) learn(one, message.result)
    }
    if (message.song) truth.songs.set(message.song.id, message.song)
    receive(message)
  }

  function learn({ op, args }, result) {
    if (op === 'mixState') truth.state = result
    if (op === 'search') truth.found = { args, ids: result.ids }
    if (Array.isArray(result?.tracks)) truth.songs = new Map(result.tracks.map(song => [song.id, song]))
    if (result?.track) truth.songs.set(result.track.id, result.track)
    if (Array.isArray(result?.playlists)) Object.assign(truth, { playlists: result.playlists, deleted: result.deleted })
  }

  // One part that fails is caught by the page and only written to the console, so a fault there is a fault here.
  const wrong = words => {
    // The browser says this when a list is measured while it changes. It measures again in the next frame.
    if (/ResizeObserver loop/.test(words)) hands.harmless++
    else hands.errors.push(words)
  }
  addEventListener('error', event => wrong(event.message + (event.error?.stack ? ' ' + event.error.stack.split('\n').slice(0, 3).join(' ') : '')))
  addEventListener('unhandledrejection', event => wrong('Nobody caught: ' + (event.reason?.message ?? event.reason)))
  const complain = console.error
  console.error = (...words) => { wrong(words.map(word => word?.stack ?? word).join(' ')); complain(...words) }

  /* ---------- names, roles and places ---------- */

  const CONTROLS = 'button, a[href], input, select, textarea, [tabindex], [role=button], [role=slider], [role=option], [role=checkbox], [role=switch], [role=tab], [role=radio], [role^=menuitem], [role=combobox], [role=listbox], [role=spinbutton], [role=textbox]'
  const role = e => e.getAttribute('role') ?? (e.tagName === 'INPUT'
    ? { range: 'slider', search: 'searchbox', checkbox: 'checkbox', radio: 'radio', button: 'button', number: 'spinbutton' }[e.type] ?? 'textbox'
    : { BUTTON: 'button', A: 'link', SELECT: 'combobox', TEXTAREA: 'textbox' }[e.tagName] ?? '')
  const flat = text => (text ?? '').replace(/\s+/g, ' ').trim()
  function name(e) {
    const by = e.getAttribute('aria-labelledby')?.split(' ').map(id => document.getElementById(id)?.textContent).join(' ')
    const inside = /^(button|option|link|tab|radio|menuitem\w*|checkbox|switch)$/.test(role(e)) ? e.textContent : ''
    return flat(by) || flat(e.getAttribute('aria-label')) || flat(e.labels?.[0]?.textContent) || flat(inside) || flat(e.title) || flat(e.placeholder)
  }
  const shown = e => e.checkVisibility({ visibilityProperty: true, opacityProperty: true, contentVisibilityAuto: true })
  const short = (text, most = 60) => text.length > most ? text.slice(0, most) + '…' : text
  const call = e => `${role(e) || e.tagName.toLowerCase()} "${short(name(e))}"`

  // Which part of the team an element belongs to: see mac/window/README.md.
  const PARTS = [['.chan, .fader, #sound', 'Mixer'], ['.whole, .big, .zoom', 'Waveforms'], ['#in', 'Music in'], ['#out, #send', 'Music out'],
    ['#side, #screens, #top, #decks .other', 'Window'], ['.pace', 'Decks'], ['#music', 'Songs'], ['#decks', 'Decks'], ['#say, #carried', 'Shared']]
  const part = e => PARTS.find(([where]) => e?.closest?.(where))?.[1] ?? 'Shared'

  // The piece of an element that can be seen, and whether scrolling can bring the rest.
  function seen(e) {
    const r = e.getBoundingClientRect()
    let [left, top, right, bottom] = [r.left, r.top, r.right, r.bottom], scrolls = false
    for (let at = e; at && at !== document.body; at = at.parentElement) {
      const style = getComputedStyle(at)
      if (at !== e) {
        const box = at.getBoundingClientRect()
        if (style.overflowX !== 'visible') { left = Math.max(left, box.left); right = Math.min(right, box.right) }
        if (style.overflowY !== 'visible') { top = Math.max(top, box.top); bottom = Math.min(bottom, box.bottom) }
        scrolls ||= (/auto|scroll/.test(style.overflowY) && at.scrollHeight > at.clientHeight + 1)
          || (/auto|scroll/.test(style.overflowX) && at.scrollWidth > at.clientWidth + 1)
      }
      if (style.position === 'fixed') break
    }
    left = Math.max(left, 0); top = Math.max(top, 0); right = Math.min(right, innerWidth); bottom = Math.min(bottom, innerHeight)
    const w = Math.max(0, right - left), h = Math.max(0, bottom - top)
    return { left, top, w, h, scrolls, whole: r.width * r.height, share: r.width && r.height ? w * h / (r.width * r.height) : 0 }
  }

  const FLOATS = 'dialog[open], [role=dialog], [role=alertdialog], [role=menu], [role=tooltip], [popover]:popover-open, [aria-modal=true]'
  // What lies on top of an element at five places, when it isn't the element itself.
  function covers(e, box) {
    for (const [x, y] of [[.5, .5], [.22, .22], [.78, .22], [.22, .78], [.78, .78]]) {
      const top = document.elementFromPoint(box.left + box.w * x, box.top + box.h * y)
      if (top && top !== e && !e.contains(top) && !top.contains(e) && !top.closest('label')?.contains(e)) return top
    }
    return null
  }

  // Everything that a hand can reach now, in an order that doesn't depend on places.
  hands.controls = () => {
    const found = []
    for (const e of document.querySelectorAll(CONTROLS)) {
      if (!shown(e) || e.closest('[inert]')) continue
      const box = seen(e), r = role(e)
      if (box.share < .3 || box.w < 3 || box.h < 3 || covers(e, box)) continue
      found.push({ role: r, name: name(e), off: !!e.disabled || e.getAttribute('aria-disabled') === 'true', x: box.left + box.w / 2, y: box.top + box.h / 2,
        left: box.left, top: box.top, w: box.w, h: box.h, part: part(e), row: !!e.closest('[role=option]') })
    }
    return found.sort((a, b) => a.role < b.role ? -1 : a.role > b.role ? 1 : a.name < b.name ? -1 : a.name > b.name ? 1 : 0)
  }
  hands.loose = () => {
    const found = {}
    for (const e of document.querySelectorAll('button:not([tabindex])')) if (shown(e)) found[part(e)] = (found[part(e)] ?? 0) + 1
    return found
  }
  const matches = (e, want, called) => want.split('|').includes(role(e))
    && (called instanceof RegExp ? called.test(name(e)) : name(e) === called)
  hands.find = (want, called, regex) => {
    const test = regex ? new RegExp(called, 'i') : called
    // Two can have the same name, such as Stop in the sidebar and in a sheet over it. The hand takes the free one.
    const all = Array.from(document.querySelectorAll(CONTROLS)).filter(e => matches(e, want, test) && shown(e))
    const e = all.find(e => { const box = seen(e); return box.w && !covers(e, box) }) ?? all[0]
    if (!e) return null
    const box = seen(e)
    return { x: box.left + box.w / 2, y: box.top + box.h / 2, left: box.left, top: box.top, w: box.w, h: box.h, share: box.share,
      off: !!e.disabled || e.getAttribute('aria-disabled') === 'true', value: value(e), name: name(e), covered: !!(box.w && covers(e, box)),
      // It takes no click for a moment.
      rests: getComputedStyle(e).pointerEvents === 'none' }
  }
  // A place to let go of a song: the name of the song on this deck. `app.piece` in core.js gives its pieces the class a or b.
  hands.deckPlace = deck => {
    const pieces = Array.from(document.querySelectorAll(`#decks .name.${'ab'[deck]}, #decks .${'ab'[deck]}`)).filter(shown).map(seen).filter(box => box.w > 8 && box.h > 8
      && document.elementFromPoint(box.left + box.w / 2, box.top + box.h / 2)?.closest('#decks'))
    return pieces.length ? { x: pieces[0].left + pieces[0].w / 2, y: pieces[0].top + pieces[0].h / 2 } : null
  }

  /* ---------- the list ---------- */

  const listbox = () => document.querySelector('[role=listbox][aria-label="Songs"], [role=grid][aria-label="Songs"], [role=table][aria-label="Songs"]')
  // A spot on a song where a press means the song itself: on its first words, and never on a button or a waveform.
  function spot(e, box) {
    const words = Array.from(e.querySelectorAll('*')).find(one => !one.children.length && one.textContent.trim() && !one.closest('button') && shown(one))
    const at = words && seen(words), tries = at?.w > 4 && at.h > 4 ? [[at.left + Math.min(24, at.w / 2), at.top + at.h / 2]] : []
    for (const y of [.5, .85, .15]) for (const x of [.3, .5, .15, .7, .05, .95]) tries.push([box.left + box.w * x, box.top + box.h * y])
    return tries.find(([x, y]) => { const top = document.elementFromPoint(x, y); return top && e.contains(top) && !top.closest('button, canvas') })
  }
  hands.rows = () => {
    const list = listbox()
    if (!list) return []
    return Array.from(list.querySelectorAll('[role=option], [role=row]')).filter(shown).map(e => ({ e, box: seen(e) }))
      .filter(({ box }) => box.share > .55).sort((a, b) => Math.abs(a.box.top - b.box.top) > 3 ? a.box.top - b.box.top : a.box.left - b.box.left)
      .map(({ e, box }) => {
        const at = spot(e, box)
        return { text: e.textContent, name: name(e), picked: e.getAttribute('aria-selected') === 'true', free: !!at, x: at?.[0], y: at?.[1], top: box.top, h: box.h }
      })
  }
  const open = () => typeof app === 'undefined' ? 'all' : app.open
  const words = () => {
    const box = Array.from(document.querySelectorAll('input')).find(e => /search/i.test(name(e)) && shown(e))
    return box ? box.value.trim() : ''
  }
  // The ids that this list must show now, as the program knows them. Null when only the program can say it.
  function wanted() {
    const key = open(), list = truth.playlists.find(one => one.key === key), text = words()
    if (!text) return list ? list.ids : [...truth.songs.keys()]
    if (program) return program.answers.search({ words: text, playlist: list?.key }).ids
    const { args, ids } = truth.found ?? {}
    return args?.words?.trim() === text && (args.playlist ?? 'all') === key ? ids : null
  }
  const has = (row, id) => {
    const song = truth.songs.get(id)
    return !song || (row.text.includes(song.title) && row.text.includes(song.artist ?? ''))
  }
  // The number of the first of these rows in the wanted ids, when they are a piece of them.
  function pieceOf(rows, ids) {
    for (let k = 0; k + rows.length <= ids.length; k++) if (rows.every((row, n) => has(row, ids[k + n]))) return k
    return -1
  }
  // Whether the owner may have sorted them: up or down, by something that a song has.
  function sortedBy(rows) {
    // “Broken Cinder (Dub)” has the name of “Broken Cinder” in it, so the longest name that fits is the song.
    const songs = rows.map(row => [...truth.songs.values()].filter(song => row.text.includes(song.title) && row.text.includes(song.artist ?? ''))
      .reduce((best, song) => best?.title.length >= song.title.length ? best : song, null))
    if (songs.includes(null)) return false
    const less = (a, b) => typeof a === 'string' ? a.localeCompare(b, undefined, { sensitivity: 'base', numeric: true }) : a - b
    return [s => s.title, s => s.artist, s => s.grid && Math.round(s.grid.bpm), s => s.wheel, s => s.key, s => Math.floor(s.seconds)].some(by => {
      const has = songs.map(by).filter(one => one !== null && one !== undefined && one !== '')
      return has.length > 1 && [1, -1].some(way => has.every((one, n) => !n || less(has[n - 1], one) * way <= 0))
    })
  }
  function list() {
    const faults = [], rows = hands.rows(), ids = wanted()
    if (!listbox() || !ids || !truth.songs.size && !rows.length) return faults
    const say = what => faults.push({ kind: 'wrong list', what, part: 'Songs' })
    if (typeof app !== 'undefined' && open() !== 'all' && !truth.playlists.some(one => one.key === open())) say('a playlist is open that the program doesn’t have')
    const box = listbox().getBoundingClientRect()
    if (!rows.length && ids.length && box.height > 60) say(`no songs, and the program has ${ids.length} for “${short(words() || open(), 30)}”`)
    if (rows.length > ids.length) say(`${rows.length} rows for ${ids.length} songs (“${short(words() || open(), 30)}”)`)
    else if (rows.length && pieceOf(rows, ids) < 0) {
      // Another order is fine when the owner sorted it. Every row must still be a song of this list.
      const all = new Map(ids.map(id => [truth.songs.get(id), id]))
      const stranger = rows.find(row => ![...all.keys()].some(song => song && row.text.includes(song.title) && row.text.includes(song.artist ?? '')))
      if (stranger) say(`“${short(flat(stranger.text), 40)}” isn’t in ${open() === 'all' ? 'the music' : 'this playlist'}${words() ? ` for “${short(words(), 20)}”` : ''}`)
      else if (!sortedBy(rows) && pieceOf(rows, [...ids].reverse()) < 0) say('the songs are in another order than in the program')
    }
    const count = flat(document.querySelector('#music')?.textContent).match(/([\d.,\u202f’]+) songs?\b/)
    if (count && rows.length && +count[1].replace(/\D/g, '') !== ids.length) say(`it says “${count[0]}”, and the program has ${ids.length}`)
    return faults
  }

  // A field for the name of a playlist is open.
  hands.naming = () => Array.from(document.querySelectorAll('input')).some(e => /^name of/i.test(name(e)) && shown(e))
  function sidebar() {
    const box = Array.from(document.querySelectorAll('[role=group]')).find(e => name(e) === 'Playlists' && shown(e))
    if (!box || hands.naming()) return []
    const rows = Array.from(box.querySelectorAll('[role=link]')).filter(shown).map(name), own = truth.playlists.filter(one => one.kind === 'own').map(one => flat(one.name))
    return rows.length === own.length && rows.every((row, n) => row.startsWith(own[n])) ? []
      : [{ kind: 'wrong list', what: `the sidebar has ${rows.length} playlists (“${short(rows.join(', '), 80)}”), the program has ${own.length} (“${short(own.join(', '), 80)}”)`, part: 'Window' }]
  }
  hands.sheets = () => Array.from(document.querySelectorAll(FLOATS)).filter(shown).map(e => `${role(e)} “${name(e)}”`)

  /* ---------- the decks and the knobs ---------- */

  const deckOf = called => ({ a: 0, b: 1 })[called.match(/deck ([ab])\b/i)?.[1].toLowerCase()] ?? null
  hands.deckOf = deckOf
  const KNOBS = [[/^volume, deck/i, 'fader', 0], [/^(high|treble)/i, 'high', -1], [/^mid/i, 'mid', -1], [/^(low|bass)/i, 'low', -1], [/^filter/i, 'filter', -1],
    [/^(gain|trim)/i, 'gain', -1], [/^(main|master)/i, 'main', 0], [/^(headphones? volume|volume.*headphones?|headphones?$|phones)/i, 'phones', 0],
    [/^(headphones? (mix|blend)|blend|cue mix|in the headphones)/i, 'blend', 0], [/^echo( amount| level)?$/i, 'echoAmount', 0], [/^reverb( amount| level)?$/i, 'reverbAmount', 0], [/^(reverb length|length of the reverb)/i, 'reverbLength', 0]]
  hands.knob = called => { const found = KNOBS.find(([test]) => test.test(called)); return found && { control: found[1], least: found[2] } }
  const value = e => e.getAttribute('aria-valuenow') !== null ? +e.getAttribute('aria-valuenow') : e.type === 'range' ? +e.value : null
  const range = e => [+(e.getAttribute('aria-valuemin') ?? e.min ?? 0), +(e.getAttribute('aria-valuemax') ?? e.max ?? 100)]
  // Where the control stands, from 0 to 1.
  const stands = e => { const [least, most] = range(e); return (value(e) - least) / (most - least) }
  const sliders = () => Array.from(document.querySelectorAll('[role=slider], input[type=range]')).filter(shown)
  hands.stands = called => { const e = sliders().find(e => name(e) === called); return e ? stands(e) : null }

  function knobs() {
    const faults = [], state = truth.state
    if (!state) return faults
    for (const e of sliders()) {
      const called = name(e), deck = deckOf(called), knob = hands.knob(called)
      const say = what => faults.push({ kind: 'wrong knob', what: `${called} ${what}`, part: part(e) })
      if (value(e) === null || Number.isNaN(value(e))) { if (deck === null || state.decks[deck]) say('has no value for a screen reader'); continue }
      if (/^tempo/i.test(called) && deck !== null && state.decks[deck]) {
        const [least, most] = range(e), percent = Math.max(Math.abs(least), Math.abs(most)) > 1.5
        const is = value(e) / (percent ? 100 : 1)
        if (Math.abs(is - state.decks[deck].tempo) > .0015) say(`shows ${is.toFixed(4)}, the program has ${state.decks[deck].tempo.toFixed(4)}`)
      } else if (/^place in the song/i.test(called) && deck !== null && state.decks[deck]) {
        const { position, seconds } = state.decks[deck]
        if (Math.abs(value(e) - position) > 2 && Math.abs(value(e) - position) < seconds - 2) say(`says ${value(e)} s, the program is at ${position.toFixed(0)} s`)
      } else if (knob) {
        const all = state.controls[knob.control], has = Array.isArray(all) ? all[deck] : all
        if (has === undefined) continue
        const should = (has - knob.least) / (1 - knob.least)
        if (Math.abs(stands(e) - should) > .012) say(`stands at ${stands(e).toFixed(3)}, the program has ${should.toFixed(3)}`)
      }
    }
    return faults
  }

  const before = [null, null]
  function onDecks() {
    const faults = []
    truth.state?.decks.forEach((on, deck) => {
      const say = what => faults.push({ kind: 'wrong deck', what: `deck ${'AB'[deck]}: ${what}`, part: 'Decks' })
      const pieces = Array.from(document.querySelectorAll('#decks .name.' + 'ab'[deck])).filter(shown)
      const text = pieces.map(e => e.textContent).join(' ')
      // The name of a song that is on its way stands there already.
      if (on && pieces.length && !text.includes(on.title) && !app.loading?.[deck]) say(`shows “${short(flat(text), 40)}”, the program has “${short(on.title, 40)}”`)
      if (!on && before[deck] && text.includes(before[deck])) say('still shows a song that is gone')
      before[deck] = on?.title || null
      for (const e of document.querySelectorAll('button, [role=button]')) {
        if (!shown(e) || deckOf(name(e)) !== deck || !/^(play|pause)\b/i.test(name(e))) continue
        const plays = on?.state === 'playing', pressed = e.getAttribute('aria-pressed')
        if (pressed !== null && pressed !== String(plays)) say(`Play is ${pressed === 'true' ? 'on' : 'off'}, and the program is ${on?.state ?? 'empty'}`)
        if (on && e.disabled) say('Play can’t be pressed, and a song is on it')
      }
    })
    return faults
  }

  /* ---------- places ---------- */

  function places() {
    const faults = [], modal = document.querySelector('dialog:modal, [aria-modal=true]')
    const page = document.scrollingElement
    if (page.scrollTop || page.scrollLeft || document.body.scrollTop || document.body.scrollLeft) faults.push({ kind: 'moved', what: 'the whole window has scrolled away', part: 'Window' })
    for (const e of document.body.querySelectorAll('*')) {
      if (!e.scrollTop && !e.scrollLeft) continue
      const style = getComputedStyle(e)
      if ((e.scrollTop && style.overflowY === 'hidden') || (e.scrollLeft && style.overflowX === 'hidden'))
        if (e.tagName !== 'INPUT') faults.push({ kind: 'moved', what: `what is in ${e.id ? '#' + e.id : '.' + e.className} has scrolled away, and nobody can scroll it back`, part: part(e) })
    }
    for (const e of document.querySelectorAll(CONTROLS)) {
      if (!shown(e) || e.closest('[inert]') || (modal && !modal.contains(e))) continue
      const box = seen(e)
      if (box.whole < 9) {
        if (role(e)) faults.push({ kind: 'no size', what: `${call(e)} has no size`, part: part(e) })
        continue
      }
      if (box.share < .97 && !box.scrolls) {
        const r = e.getBoundingClientRect(), out = r.right > innerWidth + 1 || r.bottom > innerHeight + 1 || r.left < -1 || r.top < -1
        faults.push({ kind: out ? 'outside the window' : 'cut off', what: `${call(e)}: ${round(box.share * 100)}% of it can be seen`, part: part(e) })
      }
      if (box.share < .3 || box.w < 3 || box.h < 3) continue
      const top = covers(e, box), float = top?.closest(FLOATS)
      if (!top || (float && !float.contains(e))) continue
      // The field for a name lies over its own row. And words in an empty list belong there.
      if (top.matches('input') && hands.naming() || e === listbox() && part(top) === 'Songs' && !top.closest(CONTROLS)) continue
      const message = top.closest('[role=status], [role=alert]')
      faults.push({ kind: message ? 'under a message' : 'covered', part: part(top),
        what: `${call(e)} lies under ${message ? `a message (“${short(flat(message.textContent), 50)}”)` : top.closest(CONTROLS) ? call(top.closest(CONTROLS)) : top.id ? '#' + top.id : '.' + (top.getAttribute('class') || top.tagName)}` })
    }
    return faults
  }

  // Words over other words, and words that stick out of their button.
  // Whether an opaque sheet lies over all of these words. Then nobody sees them.
  function hidden({ left, right, top, bottom, e }) {
    if (getComputedStyle(e).pointerEvents === 'none') return false
    return [.02, .25, .5, .75, .98].every(part => {
      let over = document.elementFromPoint(left + (right - left) * part, (top + bottom) / 2)
      for (; over && !over.contains(e); over = over.parentElement) {
        const color = getComputedStyle(over).backgroundColor
        if (/^rgb\(/.test(color) && !e.contains(over)) return true
      }
      return false
    })
  }
  function writing() {
    const faults = [], found = [], walk = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT)
    for (let node = walk.nextNode(); node; node = walk.nextNode()) {
      const e = node.parentElement
      if (!node.data.trim() || !shown(e) || e.closest(FLOATS + ', #say, #carried, script, style, select')) continue
      const range = document.createRange()
      range.selectNodeContents(node)
      const r = range.getBoundingClientRect(), box = seen(e)
      const button = e.closest('button')
      if (button) {
        const b = button.getBoundingClientRect()
        // A small line that stands beside its button on purpose is placed by hand. What it covers is seen by places().
        if (e !== button && getComputedStyle(e).position === 'absolute') continue
        if (getComputedStyle(e).overflowX === 'visible' && (r.left < b.left - 1 || r.right > b.right + 1 || r.top < b.top - 3 || r.bottom > b.bottom + 3))
          faults.push({ kind: 'sticks out', what: `the words of ${call(button)} are larger than it`, part: part(e) })
      }
      const style = getComputedStyle(e), clips = style.overflowX !== 'visible', own = e.getBoundingClientRect()
      const left = Math.max(r.left, box.left, clips ? own.left : -1e9), right = Math.min(r.right, clips ? own.right : 1e9, innerWidth)
      const top = Math.max(r.top, clips ? own.top : -1e9, box.scrolls ? box.top : -1e9), bottom = Math.min(r.bottom, clips ? own.bottom : 1e9, box.scrolls ? box.top + box.h : 1e9)
      if (right - left > 2 && bottom - top > 4) found.push({ left, right, top, bottom, e, text: short(flat(node.data), 30) })
    }
    for (let i = 0; i < found.length; i++) {
      for (let j = i + 1; j < found.length; j++) {
        const a = found[i], b = found[j]
        const wide = Math.min(a.right, b.right) - Math.max(a.left, b.left), tall = Math.min(a.bottom, b.bottom) - Math.max(a.top, b.top)
        if (wide > 3 && tall > .45 * Math.min(a.bottom - a.top, b.bottom - b.top) && !hidden(a) && !hidden(b))
          faults.push({ kind: 'words over words', what: `“${a.text}” and “${b.text}”`, part: part(b.e) })
      }
    }
    return faults
  }

  function names() {
    const faults = []
    for (const e of document.querySelectorAll(CONTROLS)) if (shown(e) && role(e) && !name(e)) faults.push({ kind: 'no name', what: `${role(e)} .${e.className || e.id} says nothing to a screen reader`, part: part(e) })
    if (document.querySelector('#injected, img[src="x"]') || hands.ran) faults.push({ kind: 'html', what: 'the title of a song became part of the page', part: 'Shared' })
    return faults
  }

  /* ---------- all of it ---------- */

  hands.look = () => [...list(), ...sidebar(), ...onDecks(), ...knobs(), ...places(), ...writing(), ...names()]
  // What is still wrong after this time. Right at once is the normal answer.
  hands.settle = async (most = 300) => {
    const start = now()
    let faults = hands.look()
    while (faults.length && now() - start < most) {
      await new Promise(done => setTimeout(done, 25))
      faults = hands.look()
    }
    return { faults, took: round(now() - start) }
  }
  hands.truth = () => ({
    decks: truth.state?.decks.map(on => on && { id: on.id, title: on.title, state: on.state, tempo: on.tempo }) ?? [null, null],
    playlists: truth.playlists.filter(one => one.kind === 'own').map(({ key, name, ids, items }) => ({ key, name, ids, items })),
    deleted: truth.deleted, songs: truth.songs.size, controls: truth.state?.controls,
  })
  hands.idsOf = text => [...truth.songs.values()].filter(song => text.includes(song.title) && text.includes(song.artist ?? '')).map(song => song.id)
  hands.message = () => Array.from(document.querySelectorAll('[role=status], [role=alert], [role=alertdialog]')).filter(shown).map(e => flat(e.textContent)).filter(Boolean).join(' | ')
  // How far a control moves away from where the hand left it, for some time.
  hands.drift = async (called, time) => {
    const start = now(), first = hands.stands(called)
    let most = 0, at = 0
    while (now() - start < time) {
      const off = Math.abs(hands.stands(called) - first)
      if (off > most) { most = off; at = round(now() - start) }
      await new Promise(requestAnimationFrame)
    }
    return { most, at }
  }
  // The time between pictures.
  hands.pace = async time => {
    const gaps = [], start = now()
    let last = start
    while (last - start < time) {
      await new Promise(requestAnimationFrame)
      gaps.push(now() - last)
      last = now()
    }
    gaps.sort((a, b) => a - b)
    return { pictures: gaps.length, middle: gaps[gaps.length >> 1], slow: gaps[Math.floor(gaps.length * .95)], worst: gaps.at(-1) }
  }

  /* ---------- songs that nobody expected ---------- */

  const AWKWARD = [
    { title: 'W'.repeat(500), artist: 'Unbreakable'.repeat(40) },
    { title: '<img src=x onerror="hands.ran=1"><b id="injected">bold</b>', artist: '<script>hands.ran=1</script>&amp;' },
    { title: 'ليلة في الصحراء (ريمكس)', artist: 'فيروز والأصدقاء' },
    { title: '👩🏽‍🎤🏳️‍🌈 Ünïcödé 🇫🇷 e\u0301\u0323\u0301', artist: '夜の Drive ‮gnp.exe' },
    { title: '', artist: '', album: '', seconds: 0, grid: null, key: null, wheel: null },
    { title: 'Zeile eins\nZeile zwei\tTab', artist: ' ' },
    { title: '%s {0} \\n null undefined NaN', artist: 'constructor' },
    { title: 'A name in many words that goes on and on '.repeat(12).trim(), artist: 'The band with a name that never ends '.repeat(12).trim() },
  ]
  /* ---------- a window that is broken on purpose, to know that all of this would be seen ---------- */

  const every = (time, fn) => setInterval(() => { try { fn() } catch {} }, time)
  const between = change => { const real = decks.call; decks.call = (op, args = {}) => change(op, args, real) }
  const add = style => { const e = document.createElement('div'); e.style.cssText = style; document.body.append(e); return e }
  const slider = () => document.querySelector('[role=slider][aria-label^="Volume"]')
  let count = 0
  const SABOTAGE = {
    'doubled press': () => between((op, args, real) => { if (op === 'mixPress') real(op, args); return real(op, args) }),
    'lost press': () => between((op, args, real) => op === 'mixPress' && args.press === 'play' && ++count % 2 ? Promise.resolve(null) : real(op, args)),
    'nobody asked': () => every(500, () => decks.call('mixTurn', { control: 'low', deck: 1, value: 0 }).catch(() => {})),
    'wrong song': () => between((op, args, real) => real(op, op === 'mixLoad' ? { ...args, id: String((+args.id + 1) % 40) } : args)),
    'wrong deck': () => every(10, () => { for (const e of document.querySelectorAll('#decks .name.a')) if (truth.state?.decks[0]) e.textContent = 'Another song' }),
    'wrong list': () => every(10, () => { const rows = document.querySelectorAll('[role=listbox] [role=option]'); if (rows[4]) rows[4].textContent = 'A song from another playlist' }),
    'wrong knob': () => every(10, () => slider()?.setAttribute('aria-valuenow', '.777')),
    'jumps back': () => addEventListener('pointerup', () => setTimeout(() => slider()?.setAttribute('aria-valuenow', '.05'), 60), true),
    covered: () => every(200, () => { if (!document.querySelector('#veil')) add('position:fixed;inset:20% 0 0 0;z-index:99').id = 'veil' }),
    'outside the window': () => every(50, () => { document.querySelector('#screens').style.transform = 'translateX(120px)' }),
    'words over words': () => every(50, () => { const e = document.querySelector('#music h1'); if (e) Object.assign(e.style, { overflow: 'visible', width: '20px' }); const c = document.querySelector('#count'); if (c) c.style.marginLeft = '-40px' }),
    moved: () => every(200, () => { if (!document.querySelector('#tall')) add('position:absolute;top:0;height:4000px;width:1px').id = 'tall'; document.body.scrollTop = document.scrollingElement.scrollTop = 40 }),
    'no name': () => every(100, () => {
      const e = Array.from(document.querySelectorAll('#side button')).find(one => shown(one))
      for (const from of ['aria-label', 'aria-labelledby', 'title']) e?.removeAttribute(from)
      e?.replaceChildren()
    }),
    html: () => every(300, () => { if (!document.querySelector('#injected')) add('display:none').id = 'injected' }),
    error: () => addEventListener('pointerdown', () => { throw Error('A fault on purpose') }),
    hangs: () => every(20, () => { window.decksBeforeQuit = () => new Promise(() => {}) }),
  }
  const broken = new URLSearchParams(location.search).get('sabotage')
  if (broken) addEventListener('load', () => SABOTAGE[broken]())
  hands.sabotage = Object.keys(SABOTAGE)

  if (program && new URLSearchParams(location.search).has('awkward')) AWKWARD.forEach((more, n) => program.tracks[n] && Object.assign(program.tracks[n], { available: true, waiting: null }, more))

  return hands
})()
