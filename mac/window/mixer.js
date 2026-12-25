'use strict'

// The mixer. Beside the decks, the strip of each one: gain, High, Mid, Low, filter, volume and headphones. In the top
// bar: the effects, the volumes, and where the sound goes. A mistake there is heard by a whole room, so the program
// decides what is allowed, and this page shows only what the program said last.
app.part('mixer', () => {
  const { now, clamp } = app
  const NAMES = ['A', 'B']
  // The mixer takes everything so close to the middle as the middle. A hand feels it here.
  const MIDDLE = .04
  // Pixels from one end of a knob to the other.
  const WAY = 130
  // The limiter works in short moments. Its light stays on long enough to see.
  const LIT = 600

  const text = (element, value) => { if (element.textContent !== value) element.textContent = value }
  const mark = (element, name, value) => {
    value = String(value)
    if (element.getAttribute(name) !== value) element.setAttribute(name, value)
  }
  const show = (element, on) => { if (element.hidden === on) element.hidden = !on }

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

  // One stroke on the trackpad belongs to where it began. A list that still rolls must not turn a volume that comes under
  // the pointer.
  const stroke = { on: null, at: -Infinity }
  addEventListener('wheel', event => {
    if (now() - stroke.at > 150) stroke.on = event.target.closest?.('[role=slider]') ?? null
    stroke.at = now()
  }, { capture: true, passive: true })

  // Turns a control with a drag, the wheel, the keys, and a double-click to the middle. The hand moves it from where it
  // is, and a click alone changes nothing: a click beside its aim must not close a volume.
  function turnable(element, it, { travel = () => WAY, across = 0, say }) {
    let grip = null, wheel = { at: -Infinity, value: null, size: 0, falls: 0 }, spoken = 0
    const range = it.most - it.least
    const quiet = () => element.classList.remove('turning')
    const speak = () => {
      element.classList.add('turning')
      clearTimeout(spoken)
      if (!grip) spoken = setTimeout(quiet, 800)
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
      element.classList.remove('held')
      it.hold(false)
      speak()
    }

    keepKeys(element)
    element.onpointerdown = event => {
      if (event.button || Number.isNaN(it.at)) return
      wheel.value = null
      element.setPointerCapture(event.pointerId)
      element.classList.add('held')
      grip = { x: event.clientX, y: event.clientY, value: it.at }
      grips.add(drop)
      it.hold(true)
      speak()
    }
    element.onpointermove = event => {
      if (!grip) return
      // It was let go where nobody told us, such as over a menu.
      if (!event.buttons) return drop()
      const right = event.clientX - grip.x, up = grip.y - event.clientY
      // In the top bar there is no room to go up, so the way to the right counts too.
      const way = across === 2 ? right : across ? up + right : up
      Object.assign(grip, { x: event.clientX, y: event.clientY })
      if (!way) return
      // Each step counts from the last one, so Shift can come and go on the way.
      grip.value = clamp(grip.value + way / travel() * range * (event.shiftKey ? .1 : 1), it.least, it.most)
      move(grip.value, event.shiftKey)
    }
    element.onpointerup = element.onpointercancel = element.onlostpointercapture = drop
    element.addEventListener('wheel', event => {
      if (event.ctrlKey || Number.isNaN(it.at)) return
      event.preventDefault()
      if (grip || stroke.on !== element) return
      // With Shift, the wheel goes sideways. On a Mac the picture follows the fingers, and a knob does the same.
      const down = (event.deltaY || event.deltaX) * (event.deltaMode ? 16 : 1)
      const up = event.webkitDirectionInvertedFromDevice ? down : -down
      const size = Math.abs(down)
      if (now() - wheel.at > 150) Object.assign(wheel, { value: null, falls: 0 })
      else if (size > wheel.size) wheel.falls = 0
      else if (size < wheel.size) wheel.falls++
      Object.assign(wheel, { at: now(), size })
      // A Mac rolls on after the fingers have left, slower and slower. Nobody turns the volume then.
      if (wheel.falls > 5) return
      wheel.value = clamp((wheel.value ?? it.at) + clamp(up, -20, 20) / 500 * range * (event.shiftKey ? .1 : 1), it.least, it.most)
      move(wheel.value, event.shiftKey)
    }, { passive: false })
    if (it.middle !== undefined) element.ondblclick = () => move(it.middle)
    element.onkeydown = event => {
      if (event.metaKey || event.ctrlKey || event.altKey) return
      const way = { ArrowUp: 1, ArrowRight: 1, ArrowDown: -1, ArrowLeft: -1, PageUp: 10, PageDown: -10 }[event.key]
      let to = null
      if (way) {
        to = Math.round((it.at + way * range / 50 * (event.shiftKey ? .1 : 1)) * 1e4) / 1e4
        // Never past the middle without a stop there.
        if ((it.at - it.middle) * (to - it.middle) < 0) to = it.middle
      } else if (event.key === 'Home') to = it.least
      else if (event.key === 'End') to = it.most
      else if (event.key === 'Enter' && it.middle !== undefined) to = it.middle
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
    element.onpointerdown = event => { if (!event.button && !element.disabled) act(event) }
    element.onclick = event => { if (!event.detail && !element.disabled) act(event) }
    keys(element, act)
    return element
  }
  // Space and Enter belong to a button that has the keys, and not to the deck.
  function keys(element, act) {
    element.onkeydown = event => {
      if (![' ', 'Enter'].includes(event.key) || event.metaKey || event.ctrlKey) return
      event.preventDefault()
      event.stopPropagation()
      if (!event.repeat && !element.disabled) act(event)
    }
  }
  // For a choice in a sheet: it counts when the hand lets go, and the second half of a double-click never does. Something
  // else may have come under the hand meanwhile.
  function choice(element, act) {
    keepKeys(element)
    element.onclick = event => { if (event.detail < 2) act(event) }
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

  /* ---------- knobs and sliders ---------- */

  const percent = value => Math.round(value * 100) + '%'
  const loud = value => value ? percent(value) : 'Off'
  const turned = value => value <= -1 ? 'Off' : value ? (value > 0 ? '+' : '−') + percent(Math.abs(value)) : 'Middle'
  const filtered = value => value ? `Takes away ${value < 0 ? 'treble' : 'bass'}, ${percent(Math.abs(value))}` : 'Off'

  // Three quarters of a circle, from 135 degrees to 45. The line shows the way from the rest.
  function knob(parent, it, label, { inside = '', say = turned, across = 0 } = {}) {
    const element = app.element(`<div class="dial" role="slider" tabindex="0"><svg viewBox="0 0 32 32" aria-hidden="true">
      <circle cx="16" cy="16" r="14.5"/><path class="arc" pathLength="270" d="M5.75 26.25A14.5 14.5 0 1 1 26.25 26.25"/><path class="hand" d="M16 8V3.5"/></svg>${inside}</div>`, parent)
    const [, arc, hand] = element.firstElementChild.children
    const zero = it.least < 0 ? 135 : 0
    mark(element, 'aria-label', label)
    element.title = label + (it.middle === undefined ? '. Drag up or down.' : '. Drag up or down. Double-click for the middle.')
    it.face(value => {
      const at = (value - it.least) / (it.most - it.least) * 270
      arc.setAttribute('stroke-dasharray', `0 ${Math.min(at, zero).toFixed(1)} ${Math.abs(at - zero).toFixed(1)} 999`)
      hand.setAttribute('transform', `rotate(${(at - 135).toFixed(1)} 16 16)`)
    })
    return turnable(element, it, { across, say })
  }

  function slider(parent, it, label, say) {
    const element = app.element('<div class="slide" role="slider" tabindex="0"><i></i></div>', parent)
    mark(element, 'aria-label', label)
    element.title = label + '. Double-click for the middle.'
    it.face(value => {
      element.firstElementChild.style.left = `calc((100% - 12px) * ${((value - it.least) / (it.most - it.least)).toFixed(4)})`
    })
    return turnable(element, it, { across: 2, travel: () => Math.max(1, element.clientWidth - 12), say })
  }

  // A light for a volume, from -42 dB to +6 dB. One song with everything in the middle goes up to 0 dB.
  const FLOOR = -42, TOP = 6
  function light(element) {
    const [bar, top] = element.children
    let most = 0, since = 0, drawn = -1, mark = -1
    return level => {
      const high = level > 0 ? clamp((20 * Math.log10(level) - FLOOR) / (TOP - FLOOR), 0, 1) : 0
      const at = now()
      // The highest place stays for a second.
      if (high >= most || at - since > 1000) { most = high; since = at }
      if (Math.abs(high - drawn) > .002) {
        drawn = high
        bar.style.setProperty('--gone', (100 - high * 100).toFixed(1) + '%')
      }
      if (most !== mark) {
        mark = most
        top.style.setProperty('--at', (most * 100).toFixed(1) + '%')
        top.hidden = !most
      }
    }
  }

  const PHONES = '<svg class="phones" viewBox="0 0 22 22" aria-hidden="true"><path d="M4 15V11A7 7 0 0 1 18 11V15M4 13H7V18H5Q4 18 4 17ZM18 13H15V18H17Q18 18 18 17Z"/></svg>'

  /* ---------- the strip of each deck ---------- */

  const strips = [0, 1].map(deck => {
    const own = deckControls[deck], name = NAMES[deck]
    const strip = app.piece('chan', deck, '<div class="rack"></div><div class="level" aria-hidden="true"><i></i><u hidden></u></div>')
    strip.setAttribute('role', 'group')
    strip.setAttribute('aria-label', 'Mixer, deck ' + name)
    const rack = strip.firstElementChild
    knob(rack, own.gain, 'Gain, deck ' + name, { inside: `<b>${name}</b><small>Gain</small>` }).classList.add('gain')
    const turns = app.element('<div class="turns"></div>', rack)
    for (const [key, label] of [['high', 'High'], ['mid', 'Mid'], ['low', 'Low'], ['filter', 'Filter']]) {
      const element = knob(turns, own[key], `${label}, deck ${name}`,
        { inside: `<small>${label}</small><em></em>`, say: key === 'filter' ? filtered : turned })
      own[key].place(element)
      own[key].face(value => text(element.lastElementChild, key === 'filter' && !value ? 'Off' : value ? turned(value) : '0'))
    }
    const fader = app.element(`<div class="fader" role="slider" tabindex="0" aria-label="Volume, deck ${name}"><i></i></div>`, rack)
    own.fader.face(value => { fader.firstElementChild.style.top = `calc((100% - 16px) * ${(1 - value).toFixed(4)})` })
    turnable(fader, own.fader, { travel: () => Math.max(1, fader.clientHeight - 16), say: value => value ? percent(value) : 'Closed' })
    const hear = app.element(`<button class="hear" aria-label="Headphones, deck ${name}">${PHONES}</button>`, rack)
    toggle(hear, own.cue, on => { if (on) ways.need(deck) })
    return { hear, light: light(strip.lastElementChild) }
  })

  /* ---------- the top bar ---------- */

  const sound = app.element('<div class="sound"></div>', document.getElementById('sound'))
  const bar = name => app.element(`<div class="${name}"></div>`, sound)

  // One sheet at a time, under its button.
  const sheets = []
  function sheet(openers, element, fresh = () => {}) {
    const expanded = on => { for (const opener of openers) mark(opener, 'aria-expanded', on) }
    const it = {
      open: false,
      show(on) {
        if (on === it.open) return
        if (on) for (const other of sheets) other.show(false)
        if (!on && element.contains(document.activeElement)) openers.find(opener => opener.offsetParent)?.focus()
        it.open = on
        element.hidden = !on
        expanded(on)
        fresh(on)
      },
      has: target => [element, ...openers].some(one => one.contains(target)),
    }
    element.hidden = true
    expanded(false)
    sheets.push(it)
    return it
  }
  // Before the thing under the hand gets the press. It works as well.
  document.addEventListener('pointerdown', event => {
    for (const it of sheets) if (it.open && !it.has(event.target)) it.show(false)
  }, true)
  addEventListener('keydown', event => {
    if (event.key !== 'Escape' || !sheets.some(it => it.open)) return
    event.preventDefault()
    event.stopPropagation()
    for (const it of sheets) it.show(false)
  }, true)

  const pair = (parent, name, label, act) => {
    const box = app.element(`<div class="pair" role="group" aria-label="${label}"></div>`, parent)
    for (const deck of [0, 1]) {
      toggle(app.element(`<button aria-label="${label}, deck ${NAMES[deck]}">${NAMES[deck]}</button>`, box),
        deckControls[deck][name], on => act(on, deck))
    }
    return box
  }

  /* Effects: a switch for each deck and how much, always there. The time of each opens with a click. */
  const effects = bar('effects')
  const more = app.element('<button class="more" aria-haspopup="dialog"><b>Effects</b></button>', effects)
  const settings = document.createElement('div')
  settings.className = 'sheet times'
  settings.setAttribute('role', 'dialog')
  settings.setAttribute('aria-label', 'Effects')
  const beats = value => value >= 1 ? String(+value.toFixed(2)) : { .75: '3/4' }[value] ?? '1/' + Math.round(1 / value)
  const seconds = value => (.4 * 20 ** value).toFixed(1) + ' s'

  const openers = [more]
  const effect = (key, title, amount, time, words, fill) => {
    const switches = deckControls.map(own => own[key])
    // The amount stands at nothing until a hand has turned it, and then a switch would do nothing. In the middle the
    // effect is as loud as the song. A hand that has turned it down means it.
    const on = pressed => { if (pressed && !amount.at && !amount.touched) amount.move(.5) }
    for (const box of [app.element('<div class="effect"></div>', effects), app.element('<div class="effect"></div>', settings)]) {
      switches[0].place(box)
      if (box.parentElement === effects) {
        const opener = app.element(`<button class="time" aria-haspopup="dialog" title="${title}: how much, and how long"><b>${title}</b><span></span></button>`, box)
        time.face(value => {
          text(opener.lastElementChild, words(value))
          mark(opener, 'aria-label', `${title}, ${words(value)}`)
        })
        openers.push(opener)
      } else app.element(`<h2>${title}</h2>`, box)
      const hand = app.element('<div class="both"></div>', box)
      pair(hand, key, title, on)
      knob(hand, amount, title + ' amount', { say: loud, across: 1 })
      if (box.parentElement === settings) fill(box)
    }
    return () => switches.some(one => one.at >= .5)
  }
  const busy = [
    effect('echo', 'Echo', echoAmount, echoBeats, beats, box => {
      const row = app.element('<div class="seg beats" role="group" aria-label="Beats between two echoes"></div>', box)
      for (const value of [1 / 16, 1 / 8, 1 / 4, 1 / 2, 3 / 4, 1, 2, 4]) {
        const one = app.element(`<button aria-label="An echo each ${beats(value)} beat${value > 1 ? 's' : ''}">${beats(value)}</button>`, row)
        echoBeats.face(at => mark(one, 'aria-pressed', Math.abs(at - value) < .001))
        button(one, () => echoBeats.move(value))
      }
    }),
    effect('reverb', 'Reverb', reverbAmount, reverbLength, seconds, box => {
      const row = app.element('<div class="long"></div>', box)
      slider(row, reverbLength, 'Length of the reverb', seconds)
      const words = app.element('<span></span>', row)
      reverbLength.face(value => text(words, seconds(value)))
    }),
  ]
  effects.append(settings)
  const times = sheet(openers, settings)
  for (const opener of openers) button(opener, () => times.show(!times.open))

  /* The headphones, the room, and how late the sound was. */
  const ears = bar('ears'), room = bar('room')
  // Where the strips aren't on the screen, their headphones buttons are here.
  const cues = pair(ears, 'cue', 'Headphones', (on, deck) => { if (on) ways.need(deck) })
  cues.insertAdjacentHTML('afterbegin', PHONES)
  function volume(parent, it, name, label) {
    knob(parent, it, label, { say: loud, across: 1 })
    const box = app.element(`<div class="volume"><small>${name}</small><div class="level flat" aria-hidden="true"><i></i><u hidden></u></div></div>`, parent)
    const word = box.firstElementChild, level = light(box.lastElementChild)
    let lit = -Infinity
    return (loudness, held) => {
      const at = now()
      if (held < .98) lit = at
      const limited = at - lit < LIT
      level(loudness)
      text(word, limited ? 'Limiter' : name)
      word.classList.toggle('limited', limited)
      word.title = limited ? 'Too loud. The limiter holds it back. Turn a gain or this volume down.' : ''
    }
  }
  const phonesLight = volume(ears, phones, 'Phones', 'Headphones volume')
  const mix = app.element('<div class="mix"><small>Cue</small></div>', ears)
  slider(mix, blend, 'In the headphones: from the cued decks to the room',
    value => !value ? 'Only the cued decks' : value === 1 ? 'Only the room' : percent(value) + ' room')
  app.element('<small>Room</small>', mix)
  const roomLight = volume(room, main, 'Main', 'Main volume')
  let lateSeen = null, lateAt = -Infinity

  /* ---------- where the sound goes ---------- */

  const ways = (() => {
    const box = bar('way')
    const opener = app.element('<button class="goes" aria-haspopup="dialog"><b class="cut">Sound</b><span class="line"><small class="cut"></small><span id="late" hidden></span></span></button>', box)
    const [title, line] = opener.children, [below, late] = line.children
    const page = app.element(`<div class="sheet out" role="dialog" aria-label="Where the sound goes">
      <div class="news" role="alert"><p></p></div>
      <h2>Plays on</h2><div class="places" role="group" aria-label="Output"></div>
      <div class="plays"><h2>What it plays</h2><div role="group" aria-label="What it plays"></div></div>
      <div class="sure" role="alertdialog" aria-label="Only your headphones?"><b>Do only your headphones play this output?</b><p></p>
        <div><button>No, keep the room</button><button>Yes, only my headphones</button></div></div>
      <p class="rule" role="status"></p><p class="rule" hidden></p></div>`, box)
    const [newsBox, , places, plays, sure, rule, delays] = page.children
    const [, risk, answers] = sure.children, [no, yes] = answers.children

    const PLAYS = [
      ['room', 'Room', 'What everyone hears.'],
      ['phones', 'Headphones mix', 'The decks you cue, in place of the room.'],
      ['split', 'Split', 'Left ear: the decks you cue. Right ear: the room.'],
      ['separate', 'Separate outputs', 'Room on 1 and 2, headphones on 3 and 4.'],
    ]
    // Whether the headphones mix takes the place of the room.
    const shares = to => to === 'phones' || to === 'split'

    // What the owner wants to hear, until they have said that only headphones play this output.
    let wanted = null
    // The name of an output that is being opened, and since when. Some need seconds, and the program is silent meanwhile.
    let choosing = null, since = 0
    // What the owner must know, until their next choice.
    let news = '', noted = null, unread = false
    let all = [], listing = false, listed = -Infinity, known = '', drawn = ''
    // What was heard before the output was lost, and the output that was asked about headphones already.
    let before = 'room', lost = false, offered = 0, state = null

    const it = sheet([opener], page, on => {
      if (on) { unread = false; list() }
      else { wanted = null; news = '' }
      draw()
    })
    button(opener, () => it.show(!it.open))

    const tell = words => { news = words; draw() }

    const rows = PLAYS.map(([to, title, words]) => {
      const row = app.element(`<button data-to="${to}"><b>${title}</b><small></small></button>`, plays.lastElementChild)
      choice(row, () => { if (!row.disabled) listen(to) })
      return { row, to, words }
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
      const back = lost, heard = before
      tell('')
      let wrong = ''
      try { await app.call('mixOutput', { id: output.id }) } catch (error) { wrong = error.message }
      await fresh()
      choosing = null
      if (wrong) {
        // The program went back to the output before.
        tell(wrong + (state?.output ? ` The sound still goes to ${state.output.name}.` : ''))
        if (!it.open) app.say(news)
      } else if (back && state?.output) {
        const next = `The room plays on ${state.output.name}. Press Play to go on.`
        // Whoever had the next song in the headphones wants it there again, so the sheet stays.
        if (heard === 'room') it.show(false)
        if (it.open) tell(next)
        else app.say(next)
      }
      list()
    }

    function listen(to, alone) {
      const { output } = state
      wanted = null
      tell('')
      // One question for each output, before the headphones mix takes the place of the room.
      if (shares(to) && !alone && !output?.alone) {
        wanted = { to, on: output?.opened }
        draw()
        // Enter was pressed to get here. Pressed once more, it must do no harm.
        if (page.contains(document.activeElement)) no.focus()
        return
      }
      app.call('mixListen', { to, alone }).catch(error => tell(error.message)).then(fresh)
    }
    choice(no, () => {
      wanted = null
      draw()
      if (page.contains(document.activeElement)) opener.focus()
    })
    // The answer names the output that the question was about.
    choice(yes, () => {
      if (!wanted) return
      const keys = page.contains(document.activeElement)
      listen(wanted.to, wanted.on)
      if (keys) rows[0].row.focus()
    })

    const opening = () => choosing && now() - since < 10000
    const cued = () => [0, 1].filter(deck => deckControls[deck].cue.at >= .5)
    const names = decks => decks.length > 1 ? 'Decks A and B are' : `Deck ${NAMES[decks[0]]} is`

    // What goes out, for the button and in one sentence. `loud` is for what must not be missed.
    function words() {
      if (opening()) return { title: choosing, small: 'Opening…', rule: '' }
      if (!state) return { title: 'Sound', small: 'Opening…', rule: '' }
      if (app.stale) return { title: 'No answer', small: 'This may be old', loud: true,
        rule: 'The decks don’t answer. What you see may be old. If it stays like this, quit Decks and open it again.' }
      const { output, listen, trouble } = state
      if (!output) return { title: 'No sound', small: 'Choose an output', loud: true,
        rule: trouble ? '' : 'No output is open.' }
      const title = output.name
      // The program isn't always told that a socket has switched to the speakers.
      const plug = ' Choose Room before you unplug or plug in anything.'
      const silent = !blend.at && !state.decks.some((deck, n) => deck?.busy && cued().includes(n))
      if (listen === 'phones') return { title, small: silent ? 'Phones, silent' : 'Phones, no room', loud: true,
        rule: (silent ? 'It is silent: no deck that you cue is playing.' : 'Everyone on this output hears the headphones mix.') + plug }
      if (listen === 'split') return { title, small: 'Split: cue, room', loud: true,
        rule: 'Speakers on this output play both.' + plug }
      if (listen === 'separate') return { title, small: 'Room and phones', rule: 'The room is on 1 and 2, the headphones are on 3 and 4.' }
      return { title, small: 'Room', rule: cued().length
        ? `${names(cued())} on for the headphones, but this output plays only the room.` : '' }
    }

    // Everything in the button and the sheet, only when something of it is new.
    function draw() {
      if (wanted && (wanted.on !== state?.output?.opened || state.output.alone)) {
        // Another output plays, or the same one was opened again. A lost one has more to say.
        if (state?.output && !state.output.alone) news ||= 'The output has changed. Choose again what it plays.'
        wanted = null
      }
      const { title: name, small, loud = false, rule: sentence } = words(), output = state?.output ?? null
      const look = JSON.stringify([name, small, loud, sentence, output, state?.listen, state?.trouble, all, news, unread, wanted, choosing, it.open])
      if (look === drawn) return
      drawn = look
      text(title, name)
      text(below, small)
      opener.classList.toggle('loud', loud)
      opener.classList.toggle('unread', unread)
      opener.title = [news, sentence].filter(Boolean).join(' ') || `The room plays on ${name}.`
      mark(opener, 'aria-label', `Sound output: ${name}, ${small}`)

      const paused = state?.decks.some(Boolean) ? ' Both decks are paused.' : ''
      const top = news || (!output && state?.trouble ? `${state.trouble}${paused} Choose where the sound goes.` : '')
      show(newsBox, !!top)
      text(newsBox.firstElementChild, top)
      const key = JSON.stringify(all)
      if (known !== key) {
        known = key
        places.replaceChildren(...all.map(one => {
          const row = app.element('<button><b class="cut"></b><small></small></button>')
          row.dataset.id = one.id
          text(row.firstElementChild, one.name)
          text(row.lastElementChild, one.channels + (one.channels === 1 ? ' channel' : ' channels') + (one.default ? ', used by your Mac' : ''))
          // The one that plays already may be chosen too: then nothing changes.
          return choice(row, () => { if (!row.disabled) choose(one) })
        }))
        if (!all.length) places.append(app.element('<p>No output is connected. Connect one, and it appears here.</p>'))
      }
      for (const row of places.querySelectorAll('button')) {
        mark(row, 'aria-pressed', output?.id === row.dataset.id)
        row.disabled = !!choosing
      }
      show(plays, !!output && !wanted)
      for (const { row, to, words } of rows) {
        const never = output?.never[to]
        mark(row, 'aria-pressed', !!output && state.listen === to)
        row.disabled = !output || !!choosing || !!never
        text(row.lastElementChild, never || words)
      }
      show(sure, !!wanted)
      if (wanted) text(risk, `If a speaker plays ${output.name} too, everyone hears your next song.`)
      show(rule, !!sentence && !wanted)
      text(rule, sentence)
      const unheard = !output || state.listen === 'room'
      for (const { hear } of strips) hear.title = unheard ? 'Now this output plays only the room' : 'Hear this deck in the headphones'
      for (const one of [cues, ...strips.map(strip => strip.hear)]) one.classList.toggle('unheard', unheard)
    }

    app.on('state', () => {
      state = app.state
      const { output, listen, note } = state
      // The window says each note for some seconds. Here it stays until the next choice. A page that starts again
      // doesn't repeat an old one.
      if (noted !== null && note.number !== noted && note.text && output) {
        news = note.text
        unread = !it.open
      }
      noted = note.number
      if (output) { before = listen; lost = false }
      else if (state.trouble && !lost && !choosing) {
        // Nothing else can go on before this choice.
        lost = true
        news = ''
        it.show(true)
      }
      // While it waits for a choice, one that is plugged in appears by itself.
      if (now() - listed > (output ? 1000 : 500) && (it.open || !output)) list()
      draw()
    })
    let stale = false
    app.on('frame', () => {
      const is = !!app.stale && !opening()
      if (stale !== is) { stale = is; draw() }
    })

    return {
      // It stands there quietly. Only a new one is dark for a moment.
      late(count, fresh) {
        show(late, count > 0)
        show(delays, count > 0)
        if (!count) return
        late.classList.toggle('fresh', fresh)
        text(late, (count > 999 ? '999+' : count) + ' late')
        text(delays, count === 1 ? 'One block of sound came too late since Decks was opened. It can be a click.'
          : `${count.toLocaleString()} blocks of sound came too late since Decks was opened. Each one can be a click.`)
      },
      // A deck was sent to the headphones, and they have no way out. Say so once for each output.
      need() {
        const output = state?.output
        if (!output || state.listen !== 'room' || offered === output.opened) return
        offered = output.opened
        it.show(true)
      },
    }
  })()

  /* ---------- what the program says ---------- */

  app.on('state', asked => {
    const { state } = app, { meters } = state
    for (const it of controls) it.take(state.controls, asked)
    // Without an output nothing measures, and the last numbers would stay.
    const live = !!state.output
    strips.forEach((strip, deck) => strip.light(live ? meters.channels[deck] : 0))
    phonesLight(live ? meters.phones : 0, live ? meters.phonesHeld : 1)
    roomLight(live ? meters.room : 0, live ? meters.roomHeld : 1)
    more.classList.toggle('busy', busy.some(on => on()))
    show(effects, 'echo' in state.controls || 'reverb' in state.controls)

    if (lateSeen !== null && state.late > lateSeen) lateAt = now()
    lateSeen = state.late
    ways.late(state.late, now() - lateAt < 3000)
  })
  app.on('frame', () => {
    if (!app.stale) return
    for (const strip of strips) strip.light(0)
    phonesLight(0, 1)
    roomLight(0, 1)
  })

  // A hand on something that goes away lets go of it. Nothing is sent: what plays stays as it is.
  app.on('view', letGo)
  app.on('closing', letGo)
  addEventListener('blur', letGo)
  document.addEventListener('visibilitychange', letGo)
  // A menu would swallow the moment in which the hand lets go.
  for (const element of [sound, ...document.querySelectorAll('.chan')]) element.oncontextmenu = event => event.preventDefault()
})
