'use strict'

// The mixer. Beside the decks, the strip of each one: trim, High, Mid, Low, filter, volume and headphones. In the top
// bar: the volumes, the effects, and where the sound goes. A mistake there is heard by a whole room, so the program
// decides what is allowed, and this page shows only what the program said last.
app.part('mixer', () => {
  const { now, clamp } = app
  const NAMES = ['A', 'B']
  // The mixer takes everything so close to the middle as the middle. A hand feels it here.
  const MIDDLE = .04
  // Pixels from one end of a knob to the other.
  const WAY = 130
  // The black piece of a slider, along its way. As in base.css.
  const FLAT = 13, UPRIGHT = 16
  // The limiter works in short moments. Its light stays on long enough to see.
  const LIT = 600

  const text = (element, value) => { if (element.textContent !== value) element.textContent = value }
  const mark = (element, name, value) => {
    value = String(value)
    if (element.getAttribute(name) !== value) element.setAttribute(name, value)
  }
  const show = (element, on) => { if (element.hidden === on) element.hidden = !on }

  const PATHS = {
    speaker: 'M4 8.5v5h3l5 4v-13l-5 4zM15 8a4.2 4.2 0 0 1 0 6M17.3 5.5a7.7 7.7 0 0 1 0 11',
    phones: 'M3.5 16v-4a7.5 7.5 0 0 1 15 0v4M3.5 13.5h3v5h-1.5a1.5 1.5 0 0 1-1.5-1.5zM18.5 13.5h-3v5h1.5a1.5 1.5 0 0 0 1.5-1.5z',
    tick: 'M4 12l5 5 9-11', down: 'M6 9l5 5 5-5', close: 'M6 6l10 10M16 6L6 16',
  }
  const icon = (name, small = '') => `<svg class="icon ${small}" viewBox="0 0 22 22" aria-hidden="true"><path d="${PATHS[name]}"/></svg>`

  /* ---------- a control of the program, and all places that show it ---------- */

  const controls = [], grips = new Set()

  function control(name, deck, { least = 0, most = 1, middle } = {}) {
    const faces = [], places = []
    const hand = app.control(value => {
      if (value === it.at) return
      it.at = value
      for (const face of faces) face(value)
    }, value => app.turn(name, deck, value))
    const it = {
      // Not a number until the program has said where it stands.
      at: NaN, least, most, middle, touched: false,
      hold: hand.hold,
      move(value) {
        if (Number.isNaN(it.at)) return
        it.touched = true
        hand.move(clamp(value, least, most))
      },
      face(fn) { faces.push(fn); if (!Number.isNaN(it.at)) fn(it.at) },
      // The program may not have this control yet. Then nothing shows it.
      place(element) { element.hidden = true; places.push(element) },
      take(all, asked) {
        const there = name in all
        for (const element of places) show(element, there)
        if (there) hand.take(deck === undefined ? all[name] : all[name][deck], asked)
      },
    }
    controls.push(it)
    return it
  }

  const deckControls = [0, 1].map(deck => ({
    ...Object.fromEntries(['gain', 'high', 'mid', 'low', 'filter'].map(name =>
      [name, control(name, deck, { least: -1, middle: 0 })])),
    ...Object.fromEntries(['fader', 'cue', 'echo', 'reverb'].map(name => [name, control(name, deck)])),
  }))
  const main = control('main'), phones = control('phones'), blend = control('blend', undefined, { middle: .5 })
  const echoAmount = control('echoAmount', undefined, { middle: .5 }), echoBeats = control('echoBeats', undefined, { least: 1 / 16, most: 4 })
  const reverbAmount = control('reverbAmount', undefined, { middle: .5 }), reverbLength = control('reverbLength', undefined, { middle: .5 })

  /* ---------- hands ---------- */

  // A press with the mouse doesn't take the keys. The next arrow or Space must not turn a volume, but go to the songs
  // and the deck, as before. Tab reaches every control.
  const keepKeys = element => { element.onmousedown = event => event.preventDefault() }
  // What went away under a hand is off too.
  const off = element => element.disabled || element.getAttribute('aria-disabled') === 'true' || !!element.closest('[hidden]')

  // One stroke on the trackpad belongs to where it began. A list that still rolls must not turn a volume that comes under
  // the pointer. The stroke is over after a short silence. A page that was busy hears late what came meanwhile, so it
  // listens a bit longer then.
  let stroke = null, silence = 0
  function listen(wait) {
    const due = now() + wait
    clearTimeout(silence)
    silence = setTimeout(() => { if (wait > 30 || now() - due > 10) listen(30); else stroke = null }, wait)
  }
  addEventListener('wheel', event => {
    stroke ??= { on: event.target.closest?.('[role=slider]') ?? null }
    listen(120)
  }, { capture: true, passive: true })

  // Turns a control with a drag, the wheel, the keys, and a double-click to the middle. The hand moves it from where it
  // is, and a click alone changes nothing: a click beside its aim must not close a volume. `told` hears when the hand
  // turns it, and when that is over.
  function turnable(element, it, { travel = () => WAY, flat = false, say, told = () => {} }) {
    let grip = null, wheel = {}, spoken = 0
    const range = it.most - it.least
    const can = () => !Number.isNaN(it.at) && !off(element)
    const speak = () => {
      told(true)
      clearTimeout(spoken)
      if (!grip) spoken = setTimeout(told, 800, false)
    }
    const move = (value, fine) => {
      const near = it.middle !== undefined && !fine && Math.abs(value - it.middle) < MIDDLE * range / 2
      it.move(near ? it.middle : value)
      speak()
    }
    const drop = () => {
      if (!grip) return
      grip = null
      grips.delete(drop)
      it.hold(false)
      speak()
    }

    keepKeys(element)
    element.onpointerdown = event => {
      if (event.button || !can()) return
      wheel.value = null
      element.setPointerCapture(event.pointerId)
      grip = { x: event.clientX, y: event.clientY, value: it.at }
      grips.add(drop)
      it.hold(true)
      speak()
    }
    element.onpointermove = event => {
      if (!grip) return
      // It was let go where nobody told us, such as over a menu. Or it was switched off under the hand.
      if (!event.buttons || !can()) return drop()
      const way = flat ? event.clientX - grip.x : grip.y - event.clientY
      Object.assign(grip, { x: event.clientX, y: event.clientY })
      if (!way) return
      // Each step counts from the last one, so Shift can come and go on the way.
      const fine = event.shiftKey || event.altKey
      grip.value = clamp(grip.value + way / travel() * range * (fine ? .1 : 1), it.least, it.most)
      move(grip.value, fine)
    }
    element.onpointerup = element.onpointercancel = element.onlostpointercapture = drop
    element.addEventListener('wheel', event => {
      if (event.ctrlKey || !can()) return
      event.preventDefault()
      if (grip || stroke?.on !== element) return
      // With Shift, the wheel goes sideways. On a Mac the picture follows the fingers, and a knob does the same.
      const down = (event.deltaY || event.deltaX) * (event.deltaMode ? 16 : 1)
      const up = event.webkitDirectionInvertedFromDevice ? down : -down
      const size = Math.abs(down), fine = event.shiftKey || event.altKey
      if (wheel.stroke !== stroke) wheel = { stroke, value: null, size, falls: 0, rises: 0 }
      // A Mac rolls on after the fingers have left, slower and slower. Nobody turns the volume then. One larger step is
      // what came while the page was busy. After two of them the fingers are there again.
      if (size < wheel.size) Object.assign(wheel, { falls: wheel.falls + 1, rises: 0 })
      else if (size > wheel.size && (wheel.falls <= 5 || ++wheel.rises > 1)) wheel.falls = 0
      wheel.size = size
      if (wheel.falls > 5) return
      wheel.value = clamp((wheel.value ?? it.at) + clamp(up, -20, 20) / 500 * range * (fine ? .1 : 1), it.least, it.most)
      move(wheel.value, fine)
    }, { passive: false })
    if (it.middle !== undefined) element.ondblclick = () => { if (can()) move(it.middle) }
    element.onkeydown = event => {
      if (event.metaKey || event.ctrlKey || !can()) return
      const way = { ArrowUp: 1, ArrowRight: 1, ArrowDown: -1, ArrowLeft: -1, PageUp: 10, PageDown: -10 }[event.key]
      let to = null
      if (way) {
        to = Math.round((it.at + way * range / 50 * (event.shiftKey || event.altKey ? .1 : 1)) * 1e4) / 1e4
        // Never past the middle without a stop there.
        if ((it.at - it.middle) * (to - it.middle) < 0) to = it.middle
      } else if (event.key === 'Home') to = it.least
      else if (event.key === 'End') to = it.most
      else if (['Enter', 'Backspace'].includes(event.key) && it.middle !== undefined) to = it.middle
      if (to === null) return
      event.preventDefault()
      event.stopPropagation()
      wheel.value = null
      move(to, true)
    }
    mark(element, 'aria-valuemin', it.least)
    mark(element, 'aria-valuemax', it.most)
    it.face(value => {
      mark(element, 'aria-valuenow', +value.toFixed(4))
      mark(element, 'aria-valuetext', say(value))
    })
    return element
  }

  // Everything that a hand still holds. A window that loses the hand must not wait for it.
  function letGo() {
    for (const drop of [...grips]) drop()
    app.flush()
  }

  // Acts when the hand goes down, as on a mixer. A click without a pointer comes from VoiceOver.
  function button(element, act) {
    keepKeys(element)
    element.onpointerdown = event => { if (!event.button && !off(element)) act(event) }
    element.onclick = event => { if (!event.detail && !off(element)) act(event) }
    keys(element, act)
    return element
  }
  // Space and Enter belong to a button that has the keys, and not to the deck. WebKit leaves out buttons on the way of
  // Tab, unless they have a place there.
  function keys(element, act) {
    element.tabIndex = 0
    element.onkeydown = event => {
      if (![' ', 'Enter'].includes(event.key) || event.metaKey || event.ctrlKey) return
      event.preventDefault()
      event.stopPropagation()
      if (!event.repeat && !off(element)) act(event)
    }
  }
  // For what opens at a button: it counts when the hand lets go, and the second half of a double-click never does.
  // Something else may have come under the hand meanwhile.
  function choice(element, act) {
    keepKeys(element)
    element.onclick = event => { if (event.detail < 2 && !off(element)) act(event) }
    keys(element, act)
    return element
  }

  function toggle(element, it, act = () => {}) {
    it.face(value => mark(element, 'aria-pressed', value >= .5))
    return button(element, () => {
      const on = !(it.at >= .5)
      it.move(on ? 1 : 0)
      act(on)
    })
  }
  const pair = (parent, name, label) => [0, 1].map(deck =>
    toggle(app.element(`<button aria-label="${label}, deck ${NAMES[deck]}">${NAMES[deck]}</button>`, parent), deckControls[deck][name]))

  /* ---------- knobs and sliders ---------- */

  const percent = value => Math.round(value * 100) + '%'
  const loud = value => value ? percent(value) : 'Off'
  const signed = value => (value > 0 ? '+' : '−') + percent(Math.abs(value))
  const turned = value => value <= -1 ? 'Off' : value ? signed(value) : 'Middle'
  const filtered = value => value ? `Takes away ${value < 0 ? 'treble' : 'bass'}, ${percent(Math.abs(value))}` : 'Off'

  // It is black while it takes the sound away. Its name says how far it stands while a hand turns it.
  function knob(parent, it, name, deck) {
    const filter = name === 'Filter'
    const element = app.element(`<div class="turn"><svg class="knob" viewBox="0 0 32 32"><title></title><circle cx="16" cy="16" r="14.5"/>
      <path d="M16 8V3.5"/></svg><small></small></div>`, parent)
    const [face, word] = element.children
    mark(face, 'role', 'slider')
    mark(face, 'tabindex', 0)
    mark(face, 'aria-label', `${name}, deck ${NAMES[deck]}`)
    text(face.firstElementChild, (name === 'Trim' ? 'Trim: how loud the song comes in' : name) + '. Drag up or down. Double-click for the middle.')
    text(word, name)
    it.place(element)
    it.face(value => {
      face.style.setProperty('--turn', value.toFixed(4))
      face.classList.toggle('on', filter ? value !== 0 : value <= -1)
    })
    return turnable(face, it, {
      say: filter ? filtered : turned,
      told(on) {
        word.classList.toggle('told', on)
        text(word, !on ? name : !it.at ? filter ? 'Off' : '0' : it.at <= -1 && !filter ? 'Off' : signed(it.at))
      },
    })
  }

  // `word` is the element with its name, which says how far it stands while a hand moves it.
  function slider(parent, it, label, { title = label, say = loud, middle = false, word } = {}) {
    const element = app.element(`<div class="slide${middle ? ' middle' : ''}" role="slider" tabindex="0"><i></i></div>`, parent)
    const rest = word?.textContent
    mark(element, 'aria-label', label)
    element.title = title + (it.middle === undefined ? '' : '. Double-click for the middle.')
    it.face(value => element.style.setProperty('--is', ((value - it.least) / (it.most - it.least)).toFixed(4)))
    return turnable(element, it, {
      flat: true, say, travel: () => Math.max(1, element.clientWidth - FLAT),
      told: on => { if (word) text(word, on ? say(it.at) : rest) },
    })
  }

  // How loud a deck is, from -42 dB to +6 dB. One song with everything in the middle goes up to 0 dB.
  const FLOOR = -42, TOP = 6, FULL = -FLOOR / (TOP - FLOOR)
  function light(element) {
    const top = element.firstElementChild
    let most = 0, since = 0, drawn = -1, held = -1
    return level => {
      const high = level > 0 ? clamp((20 * Math.log10(level) - FLOOR) / (TOP - FLOOR), 0, 1) : 0
      const at = now()
      // The highest place stays for a second.
      if (high >= most || at - since > 1000) { most = high; since = at }
      if (Math.abs(high - drawn) > .002) {
        drawn = high
        element.style.setProperty('--is', high.toFixed(3))
      }
      if (most === held) return
      held = most
      top.style.setProperty('--at', (most * 100).toFixed(1) + '%')
      top.hidden = !most
      element.classList.toggle('hot', most > FULL + .001)
    }
  }

  /* ---------- the strip of each deck ---------- */

  const strips = [0, 1].map(deck => {
    const own = deckControls[deck], name = NAMES[deck]
    const strip = app.piece('chan', deck, `<div class="rack"><b aria-hidden="true">${name}</b></div>`), rack = strip.firstElementChild
    strip.setAttribute('role', 'group')
    strip.setAttribute('aria-label', 'Mixer, deck ' + name)
    const turns = app.element('<div class="turns"></div>', rack)
    for (const [key, label] of [['gain', 'Trim'], ['high', 'High'], ['mid', 'Mid'], ['low', 'Low'], ['filter', 'Filter']]) knob(turns, own[key], label, deck)
    const ride = app.element(`<div class="ride"><div class="fader" role="slider" tabindex="0" aria-orientation="vertical" aria-label="Volume, deck ${name}" title="Volume, deck ${name}"><i></i></div>
      <span class="level" aria-hidden="true"><u hidden></u></span></div>`, rack)
    const fader = ride.firstElementChild
    own.fader.face(value => fader.style.setProperty('--is', value.toFixed(4)))
    turnable(fader, own.fader, { travel: () => Math.max(1, fader.clientHeight - UPRIGHT), say: value => value ? percent(value) : 'Closed' })
    const ear = app.element(`<button class="bare ear" aria-label="Headphones, deck ${name}">${icon('phones')}</button>`, rack)
    toggle(ear, own.cue, on => { if (on) ways.need() })
    return { ear, light: light(ride.lastElementChild) }
  })

  /* ---------- the top bar ---------- */

  const sound = document.getElementById('sound')
  const way = (name, words) => {
    const box = app.element(`<div class="way">${name ? icon(name) : ''}</div>`, sound)
    if (!words) return { box, limited: () => {} }
    // It stands under the slider, where it moves nothing.
    const word = app.element(`<small class="limits" title="${words}" hidden>Limiter</small>`, box)
    let lit = -Infinity
    return { box, limited(held) {
      const at = now()
      if (held < .98) lit = at
      show(word, at - lit < LIT)
    } }
  }

  // Its place in the bar is before the volumes: first where the sound goes, then how loud.
  const spot = app.element('<div class="spot"></div>', sound)
  const room = way('', 'Too loud. The limiter holds it back. Turn down a trim or the master.')
  room.box.prepend(app.element('<small>Master</small>'))
  slider(room.box, main, 'Master volume')
  // What the headphones hear apart from the room. While they hear only the room, there is nothing to turn, so they aren't
  // there. They come last, so that they push nothing away.
  const ears = way('phones', 'Too loud for your headphones. The limiter holds it back.'), mix = way()
  slider(ears.box, phones, 'Headphones volume')
  app.element('<small>Cue</small>', mix.box)
  slider(mix.box, blend, 'In the headphones: Cue or Master', { middle: true,
    say: value => !value ? 'Only Cue' : value === 1 ? 'Only Master' : percent(value) + ' Master' })
  app.element('<small>Master</small>', mix.box)

  /* ---------- effects ---------- */

  // One button, and a line of its own below the bar. The line stays until a hand closes it.
  const fx = button(app.element('<button class="opens" aria-controls="effects"><span class="cut">Effects</span></button>', sound), () => line(!open))
  const drawer = app.element('<div class="drawer" id="effects" role="group" aria-label="Effects" hidden></div>', sound)
  let open = !!window.decksEffects, there = false

  function line(on) {
    open = on
    if (!on && drawer.contains(document.activeElement)) fx.focus()
    // The Mac keeps it for the next start. One that doesn't know these words would take them for a screen.
    if ('decksEffects' in window) window.webkit?.messageHandlers?.window?.postMessage(on ? 'effects' : 'no effects')
    effects()
  }

  // As on a DJM: choose the effect and the channel, set its time and level, and then one button puts it on. The program
  // has a switch for each effect on each deck. This page puts on one effect at a time, and switches off the others.
  const EFFECTS = { echo: { name: 'Echo', amount: echoAmount }, reverb: { name: 'Reverb', amount: reverbAmount } }
  const CHANNELS = [['A', [0]], ['B', [1]], ['A+B', [0, 1]]]
  let chosen = 'echo', channel = CHANNELS[0], choosing = false
  const lit = key => [0, 1].filter(deck => deckControls[deck][key].at >= .5)
  const isOn = () => Object.keys(EFFECTS).some(key => lit(key).length)

  function put(on) {
    choosing = true
    for (const key in EFFECTS) for (const deck of [0, 1]) {
      const it = deckControls[deck][key], want = on && key === chosen && channel[1].includes(deck)
      if (it.at >= .5 !== want) it.move(want ? 1 : 0)
    }
    choosing = false
    // The level stands at nothing until a hand has turned it, and then the button would do nothing. In the middle the
    // effect is as loud as the song. A hand that has turned it down means it.
    const { amount } = EFFECTS[chosen]
    if (on && !amount.at && !amount.touched) amount.move(.5)
    effects()
  }
  // While it is on, another effect or channel takes over at once.
  const pick = change => () => { change(); put(isOn()) }

  function effects() {
    if (choosing) return
    const on = isOn()
    // The program can have one on already, such as after a new start of this page.
    if (on) {
      if (!lit(chosen).length) chosen = Object.keys(EFFECTS).find(key => lit(key).length)
      channel = CHANNELS.find(([, decks]) => decks.join() === lit(chosen).join())
    }
    show(fx, there)
    show(drawer, there && open)
    document.body.classList.toggle('more', there && open)
    const words = `${EFFECTS[chosen].name} ${channel[0]}`
    // While the line is closed, the button says what is on.
    text(fx.firstElementChild, open || !on ? 'Effects' : words)
    mark(fx, 'aria-label', on ? 'Effects, on: ' + words : 'Effects')
    mark(fx, 'aria-expanded', open)
    mark(fx, 'aria-pressed', on && !open)
    for (const [key, { button, parts }] of Object.entries(EFFECTS)) {
      mark(button, 'aria-pressed', key === chosen)
      for (const part of parts) show(part, key === chosen)
    }
    for (const one of channels.children) mark(one, 'aria-pressed', one.textContent === channel[0])
    mark(go, 'aria-pressed', on)
  }

  const BEATS = [1 / 16, 1 / 8, 1 / 4, 1 / 2, 3 / 4, 1, 2, 4], SIGNS = ['1/16', '⅛', '¼', '½', '¾', '1', '2', '4']
  const beats = value => (SIGNS[BEATS.findIndex(one => Math.abs(one - value) < .001)] ?? +value.toFixed(2)) + (value > 1 ? ' beats' : ' beat')
  const seconds = value => (.4 * 20 ** value).toFixed(1) + ' s'

  const kinds = app.element('<div class="seg" role="group" aria-label="Effect"></div>', drawer)
  const channels = app.element('<div class="seg" role="group" aria-label="Channel"></div>', drawer)
  for (const [key, one] of Object.entries(EFFECTS)) {
    one.button = button(app.element(`<button>${one.name}</button>`, kinds), pick(() => { chosen = key }))
    deckControls[0][key].place(one.button)
  }
  for (const one of CHANNELS) button(app.element(`<button aria-label="Effect on ${one[1].length > 1 ? 'both decks' : 'deck ' + one[0]}">${one[0]}</button>`, channels), pick(() => { channel = one }))

  const part = (kind, word) => app.element(`<div class="fx ${kind}"><span>${word}</span></div>`, drawer)
  const echoTime = part('time', 'Time'), reverbTime = part('time', 'Time')
  const time = app.element(`<div class="set" role="group" aria-label="Time between two echoes"><button aria-label="Shorter">−</button><span role="status"></span><button aria-label="Longer">+</button></div>`, echoTime)
  const [less, words, more] = time.children
  button(less, () => echoBeats.move(BEATS.filter(one => one < echoBeats.at - .001).at(-1) ?? BEATS[0]))
  button(more, () => echoBeats.move(BEATS.find(one => one > echoBeats.at + .001) ?? BEATS.at(-1)))
  echoBeats.face(value => {
    text(words, beats(value))
    mark(less, 'aria-disabled', value <= BEATS[0])
    mark(more, 'aria-disabled', value >= BEATS.at(-1))
  })
  slider(reverbTime, reverbLength, 'Length of the reverb', { say: seconds, word: reverbTime.firstElementChild })
  for (const [key, time] of [['echo', echoTime], ['reverb', reverbTime]]) {
    const { name, amount } = EFFECTS[key], level = part('', 'Level')
    slider(level, amount, name + ' level', { middle: true, word: level.firstElementChild })
    EFFECTS[key].parts = [time, level]
  }
  const go = button(app.element('<button class="go" title="The effect on and off">On / Off</button>', drawer), () => put(!isOn()))
  button(app.element(`<button class="bare quiet close" aria-label="Close effects" title="Close. What is on stays on.">${icon('close', 'small')}</button>`, drawer), () => line(false))
  for (const it of deckControls.flatMap(own => [own.echo, own.reverb])) it.face(effects)

  /* ---------- where the sound goes ---------- */

  const ways = (() => {
    const opener = app.element(`<button id="output" class="opens" aria-haspopup="dialog">${icon('speaker')}<span class="cut">Sound</span><em></em>${icon('down', 'small')}</button>`, spot)
    const [, title, how] = opener.children
    const page = app.element(`<div class="pop" role="dialog" aria-label="Where the sound goes" hidden>
      <div class="alarm news" role="alert"><div><b></b><p></p></div></div>
      <h2>Output</h2>
      <div class="places" role="radiogroup" aria-label="Output"></div>
      <div class="alarm sure" role="alertdialog" aria-label="Do only your headphones play this output?"><div><b>Do only your headphones play this output?</b><p>On speakers, everyone would hear your next song.</p></div>
        <div class="entry"><button class="main">Only my headphones</button><button>Cancel</button></div></div>
      <div class="hears"><hr><h2>Your headphones hear</h2><div class="plays" role="radiogroup" aria-label="Your headphones hear"></div>
        <p class="never"></p><p class="rule" role="status"></p>
        <div class="entry cues"><span class="grow">Decks in the headphones</span></div>
        <hr><div class="entry"><b>Late blocks</b><span class="far">0</span></div><p>Sound that wasn’t ready in time. It should stay at 0.</p></div></div>`, spot)
    const find = name => page.querySelector(name)
    const news = find('.news'), [newsTitle, newsMore] = news.firstElementChild.children
    const places = find('.places'), sure = find('.sure'), [yes, no] = sure.lastElementChild.children
    const hears = find('.hears'), never = find('.never'), rule = find('.rule'), count = find('.far')
    // Where the strips aren't on the screen, their headphones buttons are here.
    pair(find('.cues'), 'cue', 'Headphones')

    const PLAYS = [
      // The program calls the first one so when it advises it.
      ['separate', 'Separate outputs', 'Master on outputs 1 and 2, headphones on 3 and 4'],
      ['room', 'Master only', 'You hear what everyone hears'],
      ['phones', 'Headphones mix', 'The decks with the headphones button on. The room is silent'],
      ['split', 'Split', 'Left ear: headphones mix. Right ear: master'],
    ]
    // Whether the headphones mix takes the place of the room.
    const shares = to => to === 'phones' || to === 'split'

    let up = false
    // What the owner wants to hear, until they have said that only headphones play this output.
    let wanted = null
    // The name of an output that is being opened, and since when. Some need seconds, and the program is silent meanwhile.
    let choosing = null, since = 0
    // What the owner must know, until their next choice.
    let said = '', noted = null, unread = false
    let all = [], listing = false, listed = -Infinity, known = '', drawn = ''
    // What was heard before the output was lost, and the output that was asked about headphones already.
    let before = 'room', lost = false, offered = 0, state = null

    function pop(on) {
      if (on === up) return
      if (!on && page.contains(document.activeElement)) opener.focus()
      up = on
      show(page, on)
      if (on) { unread = false; list() }
      else { wanted = null; said = '' }
      draw()
    }
    button(opener, () => pop(!up))
    // A press elsewhere closes this, before the thing under the hand gets it. It works as well. Only the second half of a
    // double-click doesn't: this is lower after the first one, or closed, and a deck under it would jump to another place.
    let last = { at: -Infinity }, second = false
    for (const type of ['pointerdown', 'mousedown', 'pointerup', 'mouseup', 'click', 'dblclick']) addEventListener(type, event => {
      if (type === 'pointerdown') {
        const { clientX: x, clientY: y } = event, inside = page.contains(event.target)
        second = !inside && now() - last.at < 500 && Math.hypot(x - last.x, y - last.y) < 8
        if (inside) last = { at: now(), x, y }
        else if (up && !second && !opener.contains(event.target)) pop(false)
      }
      if (!second) return
      event.preventDefault()
      event.stopImmediatePropagation()
    }, true)
    addEventListener('keydown', event => {
      if (event.key !== 'Escape' || !up) return
      event.preventDefault()
      event.stopPropagation()
      pop(false)
    }, true)
    // The arrows go from one choice to the next. Only Space and Enter take one: on the way there no other output may open.
    page.addEventListener('keydown', event => {
      const way = { ArrowDown: 1, ArrowUp: -1 }[event.key], group = event.target.closest('[role=radiogroup]')
      if (!way || !group) return
      event.preventDefault()
      event.stopPropagation()
      const rows = [...group.querySelectorAll('[role=radio]:not(:disabled)')].filter(row => !row.hidden)
      rows[(rows.indexOf(event.target) + way + rows.length) % rows.length]?.focus()
    })

    const tell = words => { said = words; draw() }
    const row = (title, words) => {
      const one = app.element(`<button class="choice" role="radio"><b class="cut"></b><small></small>${icon('tick', 'small')}</button>`)
      text(one.children[0], title)
      if (words) text(one.children[1], words)
      else one.children[1].remove()
      return one
    }
    const rows = PLAYS.map(([to, title, words]) => {
      const one = row(title, words)
      one.dataset.to = to
      find('.plays').append(one)
      return { row: choice(one, () => listen(to)), to, words }
    })

    async function list() {
      if (listing) return
      listing = true
      listed = now()
      try { all = await app.call('mixOutputs') } catch (error) { tell(error.message) }
      listing = false
      draw()
    }

    // An answer to a question that left after now, and not to one that is on its way already.
    const fresh = () => app.ask().then(app.ask)

    async function choose(output) {
      if (choosing) return
      choosing = output.name
      since = now()
      wanted = null
      const back = lost, heard = before, keys = page.contains(document.activeElement)
      tell('')
      let wrong = ''
      try { await app.call('mixOutput', { id: output.id }) } catch (error) { wrong = error.message }
      await fresh()
      choosing = null
      if (wrong) {
        // The program went back to the output before.
        tell(wrong + (state?.output ? ` The sound still goes to ${state.output.name}.` : ''))
        if (!up) app.say(said)
      } else if (back && state?.output) {
        const next = `The room plays on ${state.output.name}. Press Play to go on.`
        // Whoever had the next song in the headphones wants it there again, so this stays open.
        if (heard === 'room') pop(false)
        if (up) tell(next)
        else app.say(next)
      }
      draw()
      // Nothing could be chosen meanwhile, and the keys were nowhere.
      if (keys && up) places.querySelector('[aria-checked=true]')?.focus()
      list()
    }

    function listen(to, alone) {
      const { output } = state, keys = page.contains(document.activeElement)
      wanted = null
      tell('')
      // One question for each output, before the headphones mix takes the place of the room.
      if (shares(to) && !alone && !output?.alone) {
        wanted = { to, on: output?.opened }
        draw()
        // Enter was pressed to get here. Pressed once more, it must do no harm.
        if (keys) no.focus()
        return
      }
      app.call('mixListen', { to, alone }).catch(error => tell(error.message)).then(fresh)
    }
    choice(no, () => {
      const keys = page.contains(document.activeElement)
      wanted = null
      draw()
      if (keys) opener.focus()
    })
    // The answer names the output that the question was about.
    choice(yes, () => {
      if (!wanted) return
      const keys = page.contains(document.activeElement), { to, on } = wanted
      listen(to, on)
      if (keys) rows.find(one => one.to === to).row.focus()
    })

    const opening = () => choosing && now() - since < 10000
    const cued = () => [0, 1].filter(deck => deckControls[deck].cue.at >= .5)
    const names = decks => decks.length > 1 ? 'Decks A and B are' : `Deck ${NAMES[decks[0]]} is`

    // What goes out: for the button, and in one sentence. `loud` is for what must not be missed.
    function words() {
      if (opening()) return { title: choosing, how: 'Opening…' }
      if (!state) return { title: 'Sound', how: 'Opening…' }
      if (app.stale) return { title: 'No answer', loud: true,
        rule: 'The decks don’t answer. What you see may be old. If it stays like this, quit Decks and open it again.' }
      const { output, listen } = state
      if (!output) return { title: 'Choose an output', loud: true }
      const title = output.name
      // The program isn't always told that a socket has switched to the speakers.
      const plug = ' Choose “Master only” before you unplug or plug in anything.'
      const silent = !blend.at && !state.decks.some((deck, n) => deck?.busy && cued().includes(n))
      if (listen === 'phones') return { title, how: 'Headphones mix', loud: true,
        rule: (silent ? 'It is silent: no deck with the headphones button on is playing.' : 'Everyone on this output hears the headphones mix.') + plug }
      if (listen === 'split') return { title, how: 'Split', loud: true, rule: 'Speakers on this output play both.' + plug }
      return { title, rule: listen === 'room' && cued().length
        ? `${names(cued())} on for the headphones, but this output plays only the room.` : '' }
    }

    // Everything in the button and in what it opens, only when something of it is new.
    function draw() {
      if (wanted && (wanted.on !== state?.output?.opened || state.output.alone)) {
        // Another output plays, or the same one was opened again. A lost one has more to say.
        if (state?.output && !state.output.alone) said ||= 'The output has changed. Choose again what your headphones hear.'
        wanted = null
      }
      const { title: name, how: does = '', loud = false, rule: sentence = '' } = words(), output = state?.output ?? null
      const look = JSON.stringify([name, does, loud, sentence, output, state?.listen, state?.trouble, all, said, unread, wanted, choosing, up])
      if (look === drawn) return
      drawn = look
      text(title, name)
      text(how, does)
      show(how, !!does)
      opener.classList.toggle('loud', loud)
      opener.classList.toggle('unread', unread)
      const plays = PLAYS.find(([to]) => to === state?.listen)?.[1]
      opener.title = [said, sentence].filter(Boolean).join(' ') || (output ? `The sound goes to ${name}. ${plays}.` : name)
      mark(opener, 'aria-label', `Sound output: ${[name, does || (output && plays)].filter(Boolean).join(', ')}`)
      mark(opener, 'aria-expanded', up)

      const trouble = !said && !output && state?.trouble
      show(news, !!(said || trouble))
      text(newsTitle, said || trouble || '')
      show(newsMore, !!trouble)
      text(newsMore, (state?.decks.some(Boolean) ? 'Both decks are paused at their place. ' : '') + 'Choose where the sound goes. What you connect appears here.')
      const key = JSON.stringify(all)
      if (known !== key) {
        known = key
        const had = places.contains(document.activeElement) && document.activeElement.dataset.id
        places.replaceChildren(...all.map(one => {
          const words = [one.channels > 3 && `${one.channels} channels: room and headphones apart`, one.channels === 1 && '1 channel', one.default && 'Used by your Mac']
          const element = row(one.name, words.filter(Boolean).join('. '))
          element.dataset.id = one.id
          // The one that plays already may be chosen too: then nothing changes.
          return choice(element, () => choose(one))
        }))
        if (!all.length) places.append(app.element('<p>No output is connected. Connect one, and it appears here.</p>'))
        // Another one was plugged in while the keys were here.
        if (had) [...places.children].find(one => one.dataset.id === had)?.focus()
      }
      for (const one of places.querySelectorAll('button')) {
        mark(one, 'aria-checked', output?.id === one.dataset.id)
        one.disabled = !!choosing
      }
      show(hears, !!output && !wanted)
      // One reason for everything is said once. With a way of their own, the headphones don't need that of the room.
      const reasons = rows.filter(one => one.to !== 'room').map(one => output?.never[one.to])
      const nothing = !!reasons[0] && reasons.every(one => one === reasons[0]), four = !!output && !output.never.separate
      show(never, nothing)
      text(never, nothing ? reasons[0] : '')
      for (const { row, to, words } of rows) {
        const why = output?.never[to]
        mark(row, 'aria-checked', !!output && state.listen === to)
        row.disabled = !output || !!choosing || !!why
        text(row.children[1], why || words)
        show(row, to === 'room' || !why || !(nothing || four && shares(to)))
      }
      show(sure, !!wanted)
      show(rule, !!sentence)
      text(rule, sentence)
      const alone = !!output && state.listen !== 'room'
      for (const { box } of [ears, mix]) show(box, alone)
      for (const { ear } of strips) ear.title = alone ? 'Hear this deck in the headphones' : 'For the headphones. Now this output plays only the master'
    }

    app.on('state', () => {
      state = app.state
      const { output, listen, note } = state
      // The window says each note for some seconds. Here it stays until the next choice. A page that starts again
      // doesn't repeat an old one.
      if (noted !== null && note.number !== noted && note.text && output) {
        said = note.text
        unread = !up
      }
      noted = note.number
      if (output) { before = listen; lost = false }
      else if (state.trouble && !lost && !choosing) {
        // Nothing else can go on before this choice.
        lost = true
        said = ''
        pop(true)
      }
      // While it waits for a choice, one that is plugged in appears by itself.
      if (now() - listed > (output ? 1000 : 500) && (up || !output)) list()
      draw()

      // Nobody hears one while no deck plays.
      text(count, state.times.whilePlaying.toLocaleString('en'))
    })
    let stale = false
    app.on('frame', () => {
      const is = !!app.stale && !opening()
      if (stale !== is) { stale = is; draw() }
    })
    draw()

    return {
      // A deck was sent to the headphones, and they have no way out. Say so once for each output.
      need() {
        const output = state?.output
        if (!output || state.listen !== 'room' || offered === output.opened) return
        offered = output.opened
        pop(true)
      },
    }
  })()
  // The headphones come after the effects, and the line after everything of the bar on the way of Tab.
  sound.append(ears.box, mix.box, drawer)

  /* ---------- what the program says ---------- */

  app.on('state', asked => {
    const { state } = app, { meters } = state
    for (const it of controls) it.take(state.controls, asked)
    // Without an output nothing measures, and the last numbers would stay.
    const live = !!state.output
    strips.forEach((strip, deck) => strip.light(live ? meters.channels[deck] : 0))
    room.limited(live ? meters.roomHeld : 1)
    ears.limited(live ? meters.phonesHeld : 1)
    const has = 'echo' in state.controls || 'reverb' in state.controls
    if (has !== there) { there = has; effects() }
  })
  app.on('frame', () => { if (app.stale) for (const strip of strips) strip.light(0) })

  // A hand on something that goes away lets go of it. Nothing is sent: what plays stays as it is.
  app.on('view', letGo)
  app.on('closing', letGo)
  addEventListener('blur', letGo)
  document.addEventListener('visibilitychange', letGo)
  // A menu would swallow the moment in which the hand lets go.
  for (const element of [sound, ...document.querySelectorAll('.chan')]) element.oncontextmenu = event => event.preventDefault()
  effects()
})
