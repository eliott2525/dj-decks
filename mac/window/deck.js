'use strict'

// The hands of each deck, what is on it, its tempo, and the repair of its beat lines.
app.part('deck', () => {
  // The keys of the active deck. They do what the button with the same name does.
  const KEYS = {
    ' ': 'play', // play and pause
    c: 'cue', // Cue, as long as the key is down
    b: 'back', // 4 beats back
    n: 'on', // 4 beats on
    l: 'loop', // a loop of 4 beats, and out of it
    h: 'halve', // half the loop
    d: 'double', // twice the loop
    m: 'match', // the tempo of the other deck
    '-': 'slower', // a little slower, as long as the key is down
    '+': 'faster', // a little faster, as long as the key is down
    '=': 'faster', // the same key without Shift
    t: 'tempo', // open and close the tempo slider. The arrow keys move it
    k: 'lock', // key lock
    q: 'quantize',
    g: 'grid', // repair the beat lines
    x: 'other', // the keys work on the other deck from now on
  }
  // The engine changes the speed by at most this much. The slider goes as far when it has to.
  const MOST = .16, USUAL = .1
  // How much slower or faster a deck goes while − or + is held.
  const BEND = .04
  // How wide the black piece of a slider is, in base.css.
  const THUMB = 13
  // How long the deck shows what went wrong, and what was saved.
  const READ = 6000

  const { clamp, clock } = app
  const text = (element, value) => { if (element.textContent !== value) element.textContent = value }
  const mark = (element, name, value) => { if (element.getAttribute(name) !== String(value)) element.setAttribute(name, value) }
  const percent = value => (value > 0 ? '+' : '−') + Math.abs(value * 100).toFixed(2) + '%'
  // The button of the loop keeps its width, so nothing beside it moves under the hand.
  const LOOPS = { .5: 'Loop ½', .25: 'Loop ¼', .125: 'Loop ⅛', .0625: '1/16', .03125: '1/32' }
  const loopOf = n => LOOPS[n] ?? 'Loop ' + +n.toFixed(2)
  const short = title => title.length > 30 ? title.slice(0, 29).trimEnd() + '…' : title
  const typing = element => !!element?.closest?.('input:not([type=range], [type=checkbox], [type=radio]), textarea, select, [contenteditable]')

  /* ---------- hands ---------- */

  // What is held now, and how it ends. It must end also when nobody tells the window that the finger went up.
  const grips = new Map()
  function letGo(by, event) {
    const up = grips.get(by)
    grips.delete(by)
    up?.(event)
  }
  function letAllGo(event) {
    for (const by of [...grips.keys()]) letGo(by, event)
    for (const side of sides) side.flush()
  }
  function start(by, { ready, down, up }, event) {
    if (grips.has(by) || !ready()) return
    if (up) grips.set(by, up)
    down(event)
  }

  // A button that acts when the finger goes down, as on a player. It is never `disabled`: such a button doesn't hear that
  // the finger goes up, and it can't say why it does nothing.
  function wire(button, hand) {
    button.onpointerdown = event => {
      // On a Mac, Control and a click is the other button, and its end never comes.
      if (event.button || event.ctrlKey) return
      // The end comes here, also outside the button.
      if (hand.up) button.setPointerCapture(event.pointerId)
      start(button, hand, event)
    }
    button.onpointermove = event => { if (!event.buttons) letGo(button, event) }
    button.onpointerup = button.onpointercancel = button.onlostpointercapture = event => letGo(button, event)
    button.onkeydown = event => {
      if (![' ', 'Enter'].includes(event.key) || event.metaKey || event.ctrlKey || event.altKey) return
      event.preventDefault()
      if (!event.repeat) start('key ' + event.code, hand, event)
    }
    // A click without a finger comes from VoiceOver.
    button.onclick = event => {
      if (event.detail) return
      start(button, hand, event)
      letGo(button, event)
    }
  }

  // After a press with the mouse, the arrow keys stay with the list.
  function keep(event) { if (!typing(event.target)) event.preventDefault() }
  // Whoever takes a deck has finished typing. It comes before the press itself, which can open a field.
  function finish(event) { if (!typing(event.target) && typing(document.activeElement)) document.activeElement.blur() }

  /* ---------- beat lines ---------- */

  // The corrections that were made here since the last change of a playlist. Undo takes back the last change of all, and
  // here it must not be one of a playlist.
  let steps = 0, fresh = false

  // Of all places with the same lines, the one next to `home`: there the song begins on a deck.
  function nearest(first, step, home) {
    let at = first + Math.round((home - first) / step) * step
    if (at < -1e-9) at += step
    return Math.max(0, at)
  }

  /* ---------- the two decks ---------- */

  const sides = [0, 1].map(deck => {
    const name = 'AB'[deck], far = 'BA'[deck]
    const piece = (kind, html) => {
      const element = app.piece(kind, deck, html)
      element.addEventListener('mousedown', keep)
      element.addEventListener('pointerdown', finish, true)
      element.addEventListener('pointerdown', () => { app.active = deck })
      return element
    }
    const button = (what, label, title, words, more = '') =>
      `<button data-do="${what}" ${more} aria-label="${label}, deck ${name}" title="${title}">${words}</button>`

    const back = app.piece('back', deck)
    back.classList.add('landing')
    const hands = piece('hands', `
      ${button('cue', 'Cue', 'Hold: plays from the cue point. On a paused deck that stands elsewhere, the cue point comes here. (C)', 'CUE', 'class="round cue"')}
      ${button('play', 'Play', 'Play and pause (Space)', '<svg class="go" viewBox="0 0 22 22" aria-hidden="true"><path d="M6 4l13 7-13 7z"/></svg><svg class="rest" viewBox="0 0 22 22" aria-hidden="true"><path d="M5 4h4v14H5zM13 4h4v14h-4z"/></svg>', 'class="round play"')}`)
    const art = piece('art', `<b aria-hidden="true">${name}</b><svg class="icon" viewBox="0 0 22 22" aria-hidden="true"><path d="M8 16V5l10-2v11M8 16a2.6 2.6 0 1 1-5 0 2.6 2.6 0 0 1 5 0ZM18 14a2.6 2.6 0 1 1-5 0 2.6 2.6 0 0 1 5 0Z"/></svg><img class="cover" alt="" hidden>`)
    const who = piece('name', '<b class="cut"></b><span role="status"></span>')
    const tools = piece('tools', `
      <div class="kit usual" role="group" aria-label="Jump, loop and tempo, deck ${name}">
        <span class="set pair">${button('slower', 'A little slower', 'Slower while you hold it (−)', '−')}<em>Nudge</em>${button('faster', 'A little faster', 'Faster while you hold it (+)', '+')}</span>
        ${button('match', 'Match tempo', '', 'Match<span class="wide"> tempo</span>', 'class="pair"')}
        <span class="set">${button('back', '4 beats back', '4 beats back (B)', '◂ 4')}${button('on', '4 beats on', '4 beats on (N)', '4 ▸')}</span>
        <span class="set">${button('halve', 'Half the loop', 'Half the loop (H)', '½')}${button('loop', 'Loop 4 beats', '', 'Loop 4')}${button('double', 'Double the loop', 'Double the loop (D)', '×2')}</span>
        ${button('grid', 'Grid', 'Move the beat lines (G)', 'Grid', 'aria-pressed="false"')}
      </div>
      <div class="kit repair" role="group" aria-label="Beat lines, deck ${name}" hidden>
        ${button('here', 'A bar starts here', 'A bar starts at the blue line', 'Bar starts here')}
        <span class="set">${button('beatBack', 'Bars 1 beat earlier', 'Bars start 1 beat earlier', '◂ beat')}${button('beatOn', 'Bars 1 beat later', 'Bars start 1 beat later', 'beat ▸')}</span>
        ${button('undo', 'Undo', 'Undo the last change of the lines', 'Undo')}
        ${button('reset', 'Back to what Decks found', 'Back to what Decks found', 'Reset')}
        ${button('done', 'Close Grid', 'Back to jump, loop and tempo (G)', 'Grid', 'aria-pressed="true"')}
        <span class="set">${button('ms-10', 'Beat lines 10 milliseconds earlier', 'All lines 10 ms earlier', '−10')}${button('ms-1', 'Beat lines 1 millisecond earlier', 'All lines 1 ms earlier', '−1')}<em>ms</em>${button('ms1', 'Beat lines 1 millisecond later', 'All lines 1 ms later', '+1')}${button('ms10', 'Beat lines 10 milliseconds later', 'All lines 10 ms later', '+10')}</span>
        <span class="set">${button('bpmHalf', 'Half the BPM', 'Half as many lines', '½')}<input inputmode="decimal" maxlength="7" autocomplete="off" spellcheck="false" aria-label="BPM of the song, deck ${name}" title="Type the BPM and press Enter">${button('bpmTwice', 'Twice the BPM', 'Twice as many lines', '×2')}</span>
      </div>`)
    const facts = piece('facts', `
      <button class="fact bpm" aria-haspopup="dialog" aria-expanded="false" title="Tempo (T)"><b></b><small>BPM</small></button>
      <button class="fact key" aria-pressed="false" aria-label="Key lock, deck ${name}"><b></b><small><svg class="icon small" viewBox="0 0 22 22" aria-hidden="true" hidden><path d="M5.5 10.5h11v8h-11zM8 10.5v-3a3 3 0 0 1 6 0v3"/></svg>key</small></button>
      <div class="time"><b></b><small></small></div>`)
    const choose = (what, label, letter, words) => `<div class="entry"><div class="grow">${label}<p>${words}</p></div>
      <button class="switch" data-do="${what}" role="switch" aria-checked="false" aria-label="${label}, deck ${name}" title="${label} (${letter})"></button></div>`
    const panel = app.element(`<div class="pop pace" role="dialog" aria-label="Tempo of deck ${name}" hidden>
      <div class="entry"><h2>Tempo</h2><span class="far"></span><b></b></div>
      <div class="entry"><button data-do="less" aria-label="0.1% slower" title="0.1% slower. With ⌥ 0.01%">−</button>
        <div class="slide middle" role="slider" tabindex="0" aria-label="Tempo of deck ${name}" title="Drag, or use the arrow keys. Double-click for the original tempo"><i></i></div>
        <button data-do="more" aria-label="0.1% faster" title="0.1% faster. With ⌥ 0.01%">+</button></div>
      <div class="entry ends"><small></small><small class="far"></small></div>
      <div class="entry"><button data-do="zero" title="The tempo of the song"></button><small class="far">⌥ for small steps</small></div><hr>
      ${choose('quantize', 'Quantize', 'Q', 'Cue and loops land on the beat lines')}
      ${choose('lock', 'Key lock', 'K', 'The key stays at every tempo')}
    </div>`, document.body)
    panel.addEventListener('mousedown', keep)
    panel.addEventListener('pointerdown', finish, true)
    panel.addEventListener('pointerdown', () => { app.active = deck })

    const key = Object.fromEntries([hands, tools, panel].flatMap(box => [...box.querySelectorAll('[data-do]')])
      .map(one => [one.dataset.do, one]))
    const [title, line] = who.children, picture = art.lastElementChild
    const [usual, repairs] = tools.children, typed = repairs.querySelector('input')
    const [bpm, tone, time] = facts.children
    const slide = panel.querySelector('.slide'), [, exact, ratio] = panel.firstElementChild.children
    const [least, most] = panel.querySelector('.ends').children

    // What went wrong, until when to show that, the song on the deck, and the picture that is shown.
    let wrong = '', until = 0, id = null, source = '', wanted = null
    // The song that was asked for and isn't there yet.
    const coming = () => app.loading[deck]
    // What the hand wants. The answers of the program count when they are newer.
    let looping = false, locked = false, quantized = true, pace = 0
    let hand = null, wish = null, grip = null, before = null
    // The repair of the beat lines: whether it is open, what it has to say, where the song began, and the first beat of a
    // song without a tempo.
    let fixing = false, told = '', home = null, first = null

    function press(what, value, event) {
      // What the hand did with the slider before comes first.
      flush()
      return app.press(deck, what, value, event)
    }
    // The other hand can be on the other deck already, so this doesn't choose a deck.
    function release(what, value, event) {
      const { active } = app
      press(what, value, event)
      app.active = active
    }

    const loop = app.control(value => { looping = value }, value => press(value ? 'loop' : 'loopExit', value ? 4 : undefined, hand))
    const lock = app.control(value => { locked = value }, value => press('keyLock', value, hand))
    const quantize = app.control(value => { quantized = value }, value => press('quantize', value, hand))
    // Only the newest place of the slider counts, so at most one message leaves for each picture.
    const tempo = app.control(value => { pace = value }, value => { wish = value })
    function flush() {
      if (wish === null) return
      const value = wish
      wish = null
      release('tempo', value)
    }

    /* ---------- what can be done now ---------- */

    // The tempo at which the beats of both decks fall together, or why there is none. 87 and 174 BPM fit as they are.
    function matching() {
      const on = app.decks[deck], other = app.decks[1 - deck]
      if (!other) return `Load a song on deck ${far} first.`
      if (!other.grid) return `The song on deck ${far} has no beats to match.`
      const goal = other.grid.bpm * (1 + sides[1 - deck].pace())
      const value = [1, 2, .5].map(by => by * goal / on.grid.bpm - 1).sort((a, b) => Math.abs(a) - Math.abs(b))[0]
      return Math.abs(value) <= MOST ? value
        : `${Math.round(on.grid.bpm)} and ${Math.round(goal)} BPM are too far apart to match.`
    }

    // Why this does nothing now, in words for the owner. Empty when it works.
    function against(what) {
      const on = app.decks[deck]
      if (coming()) return 'The song is still loading.'
      if (!on) return `Deck ${name} is empty.`
      if (['play', 'cue', 'bend', 'tempo', 'lock', 'quantize'].includes(what)) return ''
      const song = app.songs.get(on.id)
      if (what === 'grid' || what === 'repair') return song ? '' : 'This song isn’t in your music any more.'
      if (!on.grid) return song?.waiting ? 'Its beats are on the way.' : 'This song has no beats. Set them with Grid.'
      if ((what === 'halve' || what === 'double') && !looping) return 'Start a loop first.'
      if (what !== 'match') return ''
      const value = matching()
      return typeof value === 'string' ? value : ''
    }

    function complain(words) {
      wrong = words
      until = app.now() + READ
      draw()
    }
    function can(what) {
      const why = against(what)
      // An empty deck says already how it gets a song. A key that was pressed too early is no mistake.
      if (app.decks[deck] || coming()) complain(why)
      return !why
    }

    const simple = (what, down) => ({ ready: () => can(what), down })
    const bends = []
    const bend = value => ({
      ready: () => can('bend'),
      down(event) {
        bends.push(value)
        press('bend', value, event)
        draw()
      },
      // The other one of the two can still be held.
      up(event) {
        bends.splice(bends.indexOf(value), 1)
        release('bend', bends.at(-1) ?? 0, event)
        draw()
      },
    })
    const flip = (what, control, now) => simple(what, event => {
      hand = event
      control.move(!now())
      draw()
    })

    const deeds = {
      play: simple('play', event => press('play', undefined, event)),
      cue: { ...simple('cue', event => press('cueDown', undefined, event)), up: event => release('cueUp', undefined, event) },
      back: simple('back', event => press('jump', -4, event)),
      on: simple('on', event => press('jump', 4, event)),
      halve: simple('halve', event => press('loopHalve', undefined, event)),
      double: simple('double', event => press('loopDouble', undefined, event)),
      loop: flip('loop', loop, () => looping),
      lock: flip('lock', lock, () => locked),
      quantize: flip('quantize', quantize, () => quantized),
      slower: bend(-BEND),
      faster: bend(BEND),
      match: simple('match', () => setTempo(matching())),
      tempo: simple('tempo', () => openPace(panel.hidden)),
      grid: simple('grid', () => openGrid(!fixing)),
      other: { ready: () => app.view !== 'one', down() { app.active = 1 - deck; drawAll() } },
    }
    for (const what of ['play', 'cue', 'back', 'on', 'halve', 'double', 'loop', 'slower', 'faster', 'match']) wire(key[what], deeds[what])
    for (const [one, what] of [[key.lock, 'lock'], [tone, 'lock'], [key.quantize, 'quantize'], [bpm, 'tempo'], [key.grid, 'grid'], [key.done, 'grid']]) {
      one.onclick = event => start(one, deeds[what], event)
    }

    /* ---------- tempo ---------- */

    const reach = () => grip?.reach ?? (Math.abs(pace) > USUAL + 1e-9 ? MOST : USUAL)

    function setTempo(value) {
      tempo.move(clamp(+value.toFixed(6), -MOST, MOST))
      draw()
    }
    // To the next whole step, so that the number is a round one also after Match.
    function step(way, size) {
      const at = pace / size
      if (can('tempo')) setTempo((way > 0 ? Math.floor(at + 1e-6) + 1 : Math.ceil(at - 1e-6) - 1) * size)
    }

    function drop() {
      if (!grip) return
      grip = null
      tempo.hold(false)
      draw()
    }
    slide.onpointerdown = event => {
      if (event.button || event.ctrlKey || !can('tempo')) return
      slide.setPointerCapture(event.pointerId)
      grip = { x: event.clientX, value: pace, reach: reach() }
      tempo.hold(true)
      slide.focus({ preventScroll: true })
    }
    slide.onpointermove = event => {
      if (!grip) return
      // It was let go where nobody told us, such as over a menu.
      if (!event.buttons) return drop()
      const way = event.clientX - grip.x, size = event.altKey ? .0001 : .001
      if (!way) return
      // Every step counts from the last one, so ⌥ can come and go on the way.
      grip.x = event.clientX
      grip.value = clamp(grip.value + way / (slide.clientWidth - THUMB) * 2 * grip.reach * (event.altKey ? .1 : 1), -grip.reach, grip.reach)
      setTempo(Math.round(grip.value / size) * size)
    }
    slide.onpointerup = slide.onpointercancel = slide.onlostpointercapture = drop
    slide.ondblclick = () => { if (can('tempo')) setTempo(0) }
    slide.onkeydown = event => {
      if (event.metaKey || event.ctrlKey || event.shiftKey) return
      if (event.key === 'Backspace') {
        event.preventDefault()
        if (can('tempo')) setTempo(0)
        return
      }
      const way = { ArrowRight: 1, ArrowUp: 1, ArrowLeft: -1, ArrowDown: -1, PageUp: 10, PageDown: -10 }[event.key]
      if (way) step(way, .001 * Math.abs(way) * (event.altKey ? .1 : 1))
      else if (event.key === 'Home' || event.key === 'End') { if (can('tempo')) setTempo(event.key === 'Home' ? -reach() : reach()) }
      else return
      event.preventDefault()
    }
    key.less.onclick = event => step(-1, event.altKey ? .0001 : .001)
    key.more.onclick = event => step(1, event.altKey ? .0001 : .001)
    key.zero.onclick = () => { if (can('tempo')) setTempo(0) }

    function placePace() {
      if (panel.hidden) return
      const box = (facts.offsetWidth ? facts : tools).getBoundingClientRect(), { offsetWidth: wide, offsetHeight: tall } = panel
      if (!box.width) return openPace(false)
      const under = box.bottom - 4
      panel.style.left = clamp(box.right - wide + 10, 8, innerWidth - wide - 8) + 'px'
      panel.style.top = (under + tall > innerHeight - 8 ? Math.max(8, box.top - tall) : under) + 'px'
    }
    function openPace(open) {
      if (open !== panel.hidden) return
      if (open) sides[1 - deck].openPace(false)
      const inside = panel.contains(document.activeElement)
      if (open) before = document.activeElement
      drop()
      panel.hidden = !open
      mark(bpm, 'aria-expanded', open)
      draw()
      if (open) {
        placePace()
        slide.focus({ preventScroll: true })
      } else if (inside) before?.focus?.({ preventScroll: true })
    }

    /* ---------- the repair of the beat lines ---------- */

    function openGrid(open) {
      fixing = open
      told = ''
      home = first = null
      if (repairs.contains(document.activeElement)) document.activeElement.blur()
      draw()
      placePace()
    }

    function tell(words) {
      told = words
      until = app.now() + READ
      draw()
    }

    // `change` gets the song as it is when its turn comes, after the corrections before it.
    function correct(words, field, change) {
      const mine = id
      steps++
      told = ''
      app.change('edit', () => {
        const song = app.songs.get(mine), value = song && change?.(song)
        if (!song || change && !value) return null
        return change ? { id: mine, field, value } : { id: mine, field }
      }).then(answer => {
        if (!answer) steps = Math.max(0, steps - 1)
        else if (mine === id) tell(words)
      }, () => {
        steps = Math.max(0, steps - 1)
        draw()
      })
    }

    // Moves the first beat. The lines go on in both directions, so a whole bar more or less changes none of them.
    const move = (words, by, bar) => correct(words, 'grid', ({ grid, seconds }) => {
      if (!grid) return null
      const beat = 60 / grid.bpm
      home ??= grid.first
      const at = bar ? nearest(grid.first + by * beat, 4 * beat, home) : grid.first + by
      const next = at < 0 ? at + (grid.bar ? 4 : 1) * beat : at
      return next > seconds ? null : { ...grid, first: next, bar: bar || grid.bar }
    })
    const scale = (words, by) => correct(words, 'grid', ({ grid }) => grid && { ...grid, bpm: grid.bpm * by })

    // What the song says about its beats. The deck itself can be a moment behind.
    const lines = () => app.songs.get(id)?.grid ?? null

    const fixes = {
      here(event) {
        const at = app.place(deck, event.timeStamp || undefined)
        if (!lines()) {
          first = at
          return typed.focus()
        }
        correct('A bar starts here now.', 'grid', ({ grid }) => {
          if (!grid) return null
          return { ...grid, first: nearest(at, 240 / grid.bpm, home ??= grid.first), bar: true }
        })
      },
      beatBack: () => move('Bars start 1 beat earlier.', -1, true),
      beatOn: () => move('Bars start 1 beat later.', 1, true),
      'ms-10': () => move('All lines are 10 ms earlier.', -.01, false),
      'ms-1': () => move('All lines are 1 ms earlier.', -.001, false),
      ms1: () => move('All lines are 1 ms later.', .001, false),
      ms10: () => move('All lines are 10 ms later.', .01, false),
      bpmHalf: () => scale('Half as many lines now.', .5),
      bpmTwice: () => scale('Twice as many lines now.', 2),
      reset() {
        home = null
        correct('Back to the lines from before.', 'resetGrid')
      },
      undo() {
        const mine = id
        home = null
        steps--
        app.change('undo', {}).then(answer => {
          const track = answer?.track
          tell(!track ? 'Undone in your playlists.' : track.id === mine ? 'Undone.' : `Undone: ${short(track.title)}.`)
        }, draw)
      },
    }
    // Why a button of the repair does nothing now.
    function unfit(what) {
      const song = app.songs.get(id), grid = song?.grid
      if (what === 'undo') return steps > 0 ? '' : 'There is nothing to undo.'
      if (!song) return 'This song isn’t in your music any more.'
      if (what === 'reset') return song.gridEdited ? '' : 'The lines are as they were.'
      if (what === 'here') return ''
      if (!grid) return 'Type the BPM first.'
      if (what === 'bpmHalf' && grid.bpm < 2 || what === 'bpmTwice' && grid.bpm > 500) return 'A tempo goes from 1 to 1000 BPM.'
      return ''
    }
    for (const what of Object.keys(fixes)) {
      wire(key[what], {
        ready() {
          const why = against('repair') || unfit(what)
          if (why) tell(why)
          return !why
        },
        down: fixes[what],
      })
    }

    const shownBpm = () => { const grid = lines(); return grid ? String(+grid.bpm.toFixed(2)) : '' }
    typed.onfocus = () => { typed.select(); draw() }
    typed.oninput = () => { told = ''; draw() }
    typed.onblur = draw
    typed.onkeydown = event => {
      if (event.isComposing || !['Enter', 'Escape'].includes(event.key)) return
      event.preventDefault()
      const words = typed.value.trim(), value = /^\d+([.,]\d+)?$/.test(words) ? +words.replace(',', '.') : NaN
      const why = against('repair')
      if (event.key === 'Escape' || words === shownBpm()) return typed.blur()
      if (why || !(value >= 1 && value <= 1000)) return tell(why || 'Type a tempo from 1 to 1000 BPM.')
      const at = first ?? app.place(deck, event.timeStamp || undefined)
      first = null
      correct(`Saved with ${+value.toFixed(2)} BPM.`, 'grid', ({ grid }) => grid ? { ...grid, bpm: value } : { first: at, bpm: value, bar: true })
      typed.blur()
    }

    // The line under the title while Grid is open: what to do next, or what was done. Otherwise it is the artist, as always:
    // nobody has to correct anything.
    function advice() {
      const song = app.songs.get(id), grid = song?.grid
      if (told && app.now() < until) return told
      if (!song) return 'This song isn’t in your music any more.'
      if (first !== null) return 'Marked. Type the BPM and press Enter.'
      if (document.activeElement === typed && typed.value.trim() !== shownBpm()) return 'Enter saves it. Escape leaves it as it was.'
      if (!grid) return 'Pause on the first kick, type the BPM and press Enter.'
      return ''
    }

    /* ---------- loading ---------- */

    // The big waveform is a part of the deck for the hand that brings a song. The hand comes to one of the two before it
    // leaves the other.
    const under = new Set()
    for (const place of [back, document.querySelector('#decks .big.' + 'ab'[deck])]) {
      const show = () => back.classList.toggle('over', under.size > 0)
      if (place) app.receive(place, {
        over() {
          const playing = !!app.decks[deck]?.busy
          if (playing) complain(`Deck ${name} is playing. Pause it to load a song.`)
          else under.add(place)
          show()
          return !playing
        },
        leave() {
          under.delete(place)
          show()
        },
        drop: load => app.load(deck, load.id ?? load.ids[0]),
      })
    }

    const want = () => app.covers.want('deck' + deck, [coming(), app.decks[deck]?.id].filter(Boolean))

    /* ---------- the picture ---------- */

    // It plays, and nobody can hear it: its slider is down, as it is at the start for deck B, nothing else plays, and it
    // isn't in the headphones.
    const silent = () => {
      const { listen, controls } = app.state
      return app.decks[deck].busy && controls.fader[deck] < .01 && !app.decks[1 - deck]?.busy && (listen === 'room' || controls.cue[deck] < .5)
    }

    const words = () => {
      const on = app.decks[deck]
      if (coming()) return 'Loading…'
      if (wrong && app.now() < until) return wrong
      if (app.stale) return 'The decks don’t answer. This may be old. If it stays, quit Decks and open it again.'
      if (!on) return ''
      if (fixing) return advice()
      if (silent()) return `The volume of deck ${name} is down.`
      if (on.damaged) return 'Damaged parts of this file are silent.'
      if (!on.busy && on.position > on.seconds - .05) return 'The end of the song. Cue goes back.'
      return ''
    }

    function draw() {
      const on = app.decks[deck], soon = coming(), song = app.songs.get(soon ?? on?.id), grid = on?.grid
      const said = words(), heading = (soon ? song?.title : on?.title) ?? 'Drop a song here', artist = soon ? '' : on ? on.artist : `or press ${name} next to a song`
      text(title, heading)
      text(line, said || artist)
      art.children[1].toggleAttribute('hidden', !on && !soon)
      art.classList.toggle('comes', !on && !!soon)
      mark(who, 'title', on || soon ? [heading, artist, said].filter(Boolean).join('\n') : '')
      for (const [style, is] of [['said', !!said], ['active', app.active === deck && app.view !== 'one' && app.decks.every(Boolean)]]) who.classList.toggle(style, is)
      for (const box of [hands, usual, facts]) box.classList.toggle('waits', !!soon)

      const image = app.covers.get(soon ?? on?.id)?.data ?? ''
      if (image !== source) {
        source = image
        picture.hidden = !image
        if (image) picture.src = image
      }

      mark(key.play, 'aria-pressed', on?.state === 'playing')
      key.cue.classList.toggle('held', on?.state === 'cueing')
      key.slower.classList.toggle('held', bends.includes(-BEND))
      key.faster.classList.toggle('held', bends.includes(BEND))
      for (const what of ['play', 'cue', 'back', 'on', 'halve', 'loop', 'double', 'match', 'grid']) mark(key[what], 'aria-disabled', !!against(what))
      for (const what of ['slower', 'faster']) mark(key[what], 'aria-disabled', !!against('bend'))
      text(key.loop, loopOf(looping && on?.loop?.beats || 4))
      mark(key.loop, 'aria-pressed', looping)
      mark(key.loop, 'title', looping ? 'Leave the loop (L)' : 'Repeat 4 beats from here (L)')
      mark(key.match, 'title', (on && against('match')) || `Take the tempo of deck ${far} (M)`)

      usual.hidden = fixing
      repairs.hidden = !fixing
      for (const box of [art, who, tools, facts]) box.classList.toggle('repairing', fixing)
      if (fixing) {
        for (const what of Object.keys(fixes)) mark(key[what], 'aria-disabled', !!unfit(what))
        if (document.activeElement !== typed && typed.value !== shownBpm()) typed.value = shownBpm()
        typed.placeholder = 'BPM'
      }

      // The tempo of the hand, and not the one of the last answer.
      const changed = Math.abs(pace) >= .00005, played = grid ? grid.bpm * (1 + pace) : 0
      text(bpm.firstElementChild, on ? played ? played.toFixed(1) : '–' : '')
      text(bpm.lastElementChild, on && changed ? percent(pace) : 'BPM')
      mark(bpm, 'aria-label', `Tempo of deck ${name}` + (played ? `, ${played.toFixed(1)} BPM` : '') + (changed ? ', ' + percent(pace) : ''))
      text(tone.firstElementChild, on ? app.songs.get(on.id)?.key ?? '–' : '')
      tone.querySelector('.icon').toggleAttribute('hidden', !locked)
      mark(tone, 'title', locked ? 'Key lock is on: the key stays when the tempo changes (K)' : 'Key lock is off: the key moves with the tempo (K)')
      for (const one of [bpm, tone]) mark(one, 'aria-disabled', !on || !!soon)
      mark(tone, 'aria-pressed', locked)

      if (!panel.hidden) {
        const far = reach()
        slide.style.setProperty('--is', clamp(pace / far / 2 + .5, 0, 1).toFixed(4))
        text(ratio, changed ? percent(pace) : '0%')
        text(exact, played ? played.toFixed(2) + ' BPM' : '')
        text(least, `−${far * 100}%`)
        text(most, `+${far * 100}%`)
        text(key.zero, 'Original' + (grid ? ', ' + grid.bpm.toFixed(1) : ''))
        key.zero.disabled = !changed
        mark(key.lock, 'aria-checked', locked)
        mark(key.quantize, 'aria-checked', quantized)
        mark(slide, 'aria-valuemin', -far * 100)
        mark(slide, 'aria-valuemax', far * 100)
        mark(slide, 'aria-valuenow', +(pace * 100).toFixed(2))
        mark(slide, 'aria-valuetext', (changed ? percent(pace) : '0%') + (played ? `, ${played.toFixed(2)} BPM` : ''))
      }
    }

    return {
      deeds, draw, flush, placePace, openPace, openGrid,
      pace: () => pace,
      close() {
        if (!panel.hidden) openPace(false)
        else if (fixing) openGrid(false)
        else return false
        return true
      },
      loading() {
        want()
        if (coming()) {
          wanted = coming()
          wrong = ''
          openPace(false)
        } else if (app.refused[deck]) {
          // The deck still shows the song before, so say which one it was. A playing deck refuses all of them.
          const song = app.decks[deck]?.busy ? null : app.songs.get(wanted)
          complain((song ? short(song.title) + ': ' : '') + app.refused[deck])
        }
        draw()
      },
      // Another song: nothing of the old one stays, and also the hand that held a control lets it go.
      change() {
        want()
        const on = app.decks[deck]
        if ((on?.id ?? null) === id) return
        id = on?.id ?? null
        wrong = ''
        openGrid(false)
        if (on) take(on, Infinity)
        else openPace(false)
      },
      state(asked) {
        const on = app.decks[deck]
        if (on) take(on, asked)
        draw()
      },
      paint(at) {
        flush()
        const on = app.decks[deck], p = on ? app.place(deck, at) : 0
        text(time.firstElementChild, on ? '−' + clock((on.seconds - p) / (1 + pace)) : '')
        text(time.lastElementChild, on ? clock(p) : '')
      },
    }

    function take(on, asked) {
      tempo.take(on.tempo, asked)
      loop.take(!!on.loop, asked)
      lock.take(on.keyLock, asked)
      quantize.take(on.quantize, asked)
    }
  })

  /* ---------- what changes ---------- */

  const drawAll = () => { for (const side of sides) side.draw() }
  // An empty deck is only a line. It grows at the press that brings its song. At the answer it would move the list later,
  // under a hand that is already on the next song.
  const box = document.getElementById('decks'), list = document.getElementById('list')
  function room() {
    const empty = app.decks.map((on, deck) => !on && !app.loading[deck])
    if (empty.every((is, deck) => box.classList.contains('no-' + 'ab'[deck]) === is)) return
    const row = document.getElementById(list.getAttribute('aria-activedescendant')), before = box.offsetHeight
    const y = row ? row.getBoundingClientRect().top - list.getBoundingClientRect().top : -1, seen = y >= 0 && y < list.clientHeight
    empty.forEach((is, deck) => box.classList.toggle('no-' + 'ab'[deck], is))
    // The chosen song stays at its place in the window. One that the decks would cover goes down with the list.
    const grown = box.offsetHeight - before
    if (seen && grown) list.scrollTop += y >= grown ? grown : y + row.offsetHeight > list.clientHeight ? y : 0
  }
  app.on('loading', deck => { room(); sides[deck].loading() })
  app.on('stale', drawAll)
  app.on('decks', () => { room(); for (const side of sides) side.change() })
  app.on('state', asked => { for (const side of sides) side.state(asked) })
  for (const what of ['song', 'cover']) app.on(what, drawAll)
  app.on('songs', () => { fresh = true; drawAll() })
  app.on('playlists', () => {
    // The list of songs was only read again. Otherwise somebody has changed a playlist.
    if (!fresh) steps = 0
    fresh = false
    drawAll()
  })
  app.on('view', () => {
    if (app.view === 'one') app.active = 0
    letAllGo(new Event('view'))
    // The Library has no room for the repair of the beat lines.
    if (app.view === 'music') for (const side of sides) side.openGrid(false)
    drawAll()
    for (const side of sides) side.placePace()
  })
  app.on('frame', at => { for (const side of sides) side.paint(at) })
  app.on('closing', () => letAllGo(new Event('closing')))

  addEventListener('resize', () => { for (const side of sides) side.placePace() })
  addEventListener('blur', letAllGo)
  document.addEventListener('visibilitychange', event => { if (document.hidden) letAllGo(event) })
  // A menu would swallow the moment in which a held button is let go.
  document.getElementById('decks').addEventListener('contextmenu', event => { if (!typing(event.target)) event.preventDefault() })
  document.addEventListener('pointerdown', event => {
    if (!event.target.closest?.('#decks, .pace')) for (const side of sides) side.openPace(false)
  })

  addEventListener('keyup', event => letGo('key ' + event.code, event))
  addEventListener('keydown', event => {
    // While ⌘ is down, a Mac doesn't tell that another key goes up.
    if (event.key === 'Meta') return letAllGo(event)
    if (event.defaultPrevented || event.isComposing || event.metaKey || event.ctrlKey || event.altKey) return
    if (typing(event.target) || app.closing || document.querySelector('dialog[open]')) return
    const side = sides[app.view === 'one' ? 0 : app.active]
    if (event.key === 'Escape') {
      if (side.close() || sides.some(one => one.close())) event.preventDefault()
      return
    }
    // The button that has the focus takes the space bar.
    if (event.key === ' ' && event.target.closest?.('button, a, summary')) return
    // Shift belongs to others, but on many keyboards + needs it.
    const what = event.shiftKey && event.key !== '+' ? null : KEYS[event.key.toLowerCase()]
    if (!what) return
    // A key of the decks stays theirs, also on a screen without its button. Otherwise the songs would search for it.
    event.preventDefault()
    if (app.view === 'one' && what === 'match' || app.view === 'music' && what === 'grid') return
    if (!event.repeat) start('key ' + event.code, side.deeds[what], event)
  })
  room()
  drawAll()
})
