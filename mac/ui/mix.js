// The Mix view: two decks and a mixer above the list. The program makes the
// sound. This page shows its state and sends what the hands do.
function mixView({ notice, quiet, loaded, unfinished }) {
  const $ = id => document.getElementById(id)
  const names = ['A', 'B']
  const clamp = (x, least, most) => Math.min(most, Math.max(x, least))
  const now = () => performance.now()

  // Pixels for one second of sound as it is played, so equal tempos have equal
  // distances between their beats, and where the playhead stands.
  const PACE = 100, HEAD = .375
  // The engine changes the speed by at most this much.
  const MOST = .16
  // An older answer never moves a control back.
  const SETTLE = 150
  // After so long without an answer, the picture stops. It must not show music that may have ended.
  const SILENT = 1000
  // How much faster or slower a deck goes while a nudge is held.
  const NUDGE = .04

  let open = false, gone = false, state = null, asking = false, timer = 0, frame = 0
  let noteSeen = null, outputs = '', shown = '', answered = 0, lost = false
  // What the owner wants to hear, until they have said that only headphones play this output. And when the list of
  // outputs was asked for last.
  let wanted = null, listed = 0, choosing = false

  function text(element, value) {
    if (element.textContent !== value) element.textContent = value
  }

  function mark(element, name, value) {
    value = String(value)
    if (element.getAttribute(name) !== value) element.setAttribute(name, value)
  }

  function call(op, args) {
    return decks.call(op, args)
  }

  // A plain message under the controls, for what concerns no deck. In the
  // Prepare view, the page's own bar takes it.
  function tell(message) {
    if (!open && message) return notice(message)
    text($('note').firstElementChild, message)
    $('note').hidden = !message
  }
  $('note').lastElementChild.onclick = () => tell('')

  // Knobs, faders and the tempo. Drag, arrow keys, and a double-click to rest.
  // Only the newest place counts, so at most one request leaves per frame.
  const turns = new Map()

  function flush() {
    for (const [slider, send] of turns) send(slider.value)
    turns.clear()
  }

  function slider(element, { least = 0, rest, step = .02, travel, across, draw, say, send }) {
    let grip = null, sent = -Infinity
    const it = { value: NaN, take, show }

    function show(value) {
      if (value === it.value) return
      it.value = value
      draw(value)
      mark(element, 'aria-valuenow', +value.toFixed(4))
      mark(element, 'aria-valuetext', say(value))
    }

    function take(value, asked) {
      if (!grip && asked > sent + SETTLE) show(value)
    }

    function move(value) {
      show(clamp(value, it.least ?? least, it.most ?? 1))
      sent = now()
      turns.set(it, send)
      wake()
    }

    const drop = () => { grip = null; element.classList.remove('held') }
    // The keys stay with the list. Otherwise the next arrow would move this instead of the selection.
    element.onmousedown = e => e.preventDefault()
    element.onpointerdown = e => {
      if (e.button || element.getAttribute('aria-disabled') === 'true') return
      element.setPointerCapture(e.pointerId)
      element.classList.add('held')
      grip = { x: e.clientX, y: e.clientY, value: it.value }
    }
    element.onpointermove = e => {
      if (!grip) return
      // Let go where nobody told us, such as over a menu.
      if (!e.buttons) return drop()
      const way = across ? e.clientX - grip.x : grip.y - e.clientY
      if (!way && grip.value === it.value) return
      const all = (it.most ?? 1) - (it.least ?? least)
      // Every step counts from the last one, so ⌥ can be taken and let go on the way.
      move(it.value + way / travel() * all * (e.altKey ? .1 : 1))
      grip.x = e.clientX
      grip.y = e.clientY
    }
    element.onpointerup = element.onpointercancel = element.onlostpointercapture = drop
    element.ondblclick = () => {
      if (rest !== undefined && element.getAttribute('aria-disabled') !== 'true') move(rest)
    }
    element.onkeydown = e => {
      if (e.metaKey || e.ctrlKey || e.shiftKey || element.getAttribute('aria-disabled') === 'true') return
      const way = { ArrowUp: 1, ArrowRight: 1, ArrowDown: -1, ArrowLeft: -1, PageUp: 10, PageDown: -10 }[e.key]
      if (way) move(it.value + way * step * (e.altKey ? .1 : 1))
      else if (e.key === 'Home') move(it.least ?? least)
      else if (e.key === 'End') move(it.most ?? 1)
      else return
      e.preventDefault()
    }
    mark(element, 'aria-valuemin', least)
    mark(element, 'aria-valuemax', 1)
    return it
  }

  function percent(value) {
    return (value > 0 ? '+' : value < 0 ? '−' : '') + Math.abs(value * 100).toFixed(2) + '%'
  }

  // A thin ring with the way from its rest, and a hand.
  function knob(element, control, deck, { least = 0, rest, say }) {
    const art = document.createElementNS('http://www.w3.org/2000/svg', 'svg')
    art.setAttribute('viewBox', '0 0 28 28')
    art.setAttribute('aria-hidden', 'true')
    const path = 'M6.2 21.8A11 11 0 1 1 21.8 21.8'
    const [, arc, hand] = ['ring', 'arc', 'hand'].map(name => {
      const line = document.createElementNS('http://www.w3.org/2000/svg', 'path')
      line.setAttribute('class', name)
      line.setAttribute('d', name === 'hand' ? 'M14 9V4.5' : path)
      art.append(line)
      return line
    })
    const length = 51.84 // three quarters of the circle
    element.prepend(art)
    element.title = 'Drag up or down. Double-click to reset.'
    const zero = least < 0 ? .5 : 0
    return slider(element, {
      least, rest, say, travel: () => 130,
      draw(value) {
        const at = (value - least) / (1 - least)
        const from = Math.min(at, zero) * length, part = Math.abs(at - zero) * length
        arc.setAttribute('stroke-dasharray', `0 ${from.toFixed(2)} ${part.toFixed(2)} 99`)
        hand.setAttribute('transform', `rotate(${(at * 270 - 135).toFixed(1)} 14 14)`)
      },
      send: value => turn(control, deck, value),
    })
  }

  function turn(control, deck, value) {
    call('mixTurn', { control, deck, value }).catch(error => tell(error.message))
  }

  // A button that acts when the hand goes down, as on a player. A click without
  // a pointer comes from the keyboard or from VoiceOver.
  function down(button, act) {
    button.onpointerdown = e => { if (!e.button && !button.disabled) act(e) }
    button.onkeydown = e => {
      if (![' ', 'Enter'].includes(e.key)) return
      e.preventDefault()
      if (!e.repeat && !button.disabled) act(e)
    }
    button.onclick = e => { if (!e.detail) act(e) }
  }

  const held = new Set()

  function hold(button, press, release) {
    const up = e => {
      if (!held.delete(up)) return
      button.classList.remove('held')
      release(e)
    }
    let pointer = false
    const start = e => {
      if (held.has(up) || button.disabled) return
      held.add(up)
      button.classList.add('held')
      press(e)
    }
    button.onpointerdown = e => {
      if (e.button) return
      button.setPointerCapture(e.pointerId)
      pointer = true
      start(e)
    }
    button.onpointermove = e => { if (pointer && !e.buttons) up(e) }
    button.onpointerup = button.onpointercancel = button.onlostpointercapture = button.onblur = up
    button.onkeydown = e => {
      if (![' ', 'Enter'].includes(e.key)) return
      e.preventDefault()
      if (e.repeat) return
      pointer = false
      start(e)
    }
    button.onkeyup = e => {
      if (![' ', 'Enter'].includes(e.key)) return
      e.preventDefault()
      up(e)
    }
    button.onclick = e => {
      if (e.detail) return
      start(e)
      up(e)
    }
  }

  function letGo(event) {
    for (const up of [...held]) up(event)
    flush()
  }

  function clock(seconds) {
    const whole = Math.max(0, Math.floor(seconds))
    return Math.floor(whole / 60) + ':' + String(whole % 60).padStart(2, '0')
  }

  const beats = n => n >= 1 ? String(+n.toFixed(3)) : '1/' + Math.round(1 / n)

  function makeDeck(name, deck) {
    const from = (template, parent, before = null) => {
      const box = document.createElement('div')
      box.innerHTML = $(template).innerHTML.replaceAll('%', name)
      parent.insertBefore(box, before)
      return box
    }
    const top = from('tape', $('tapes'), $('playhead'))
    const keys = from('deckKeys', $('desk'), deck ? null : $('middle'))
    const strip = from('strip', $('desk'), deck ? keys : $('middle'))
    top.className = 'side'
    keys.className = 'keys'
    strip.className = 'strip-' + name.toLowerCase() + ' channel'
    for (const box of [keys, strip]) {
      box.setAttribute('role', 'group')
      box.setAttribute('aria-label', box === keys ? 'Deck ' + name : 'Channel ' + name)
    }
    const [info, whole, tape] = top.children
    const [title, artist, numbers] = info.lastElementChild.children
    const say = tape.lastElementChild
    const sheet = tape.firstElementChild
    const key = Object.fromEntries([keys, strip].flatMap(box => Array.from(box.querySelectorAll('[data-key]')))
      .map(button => [button.dataset.key, button]))
    const nudge = key.slower.parentElement

    // What the program said last, and the drawing that belongs to it.
    let on = null, wave = null, drawn = '', from0 = 0, width = 0, sheetWidth = 0, pps = PACE
    let motion = { at: 0, place: 0, speed: 0 }
    let wish = 0, busy = '', wrong = '', until = 0
    const waits = {}

    function complain(message, stays = false) {
      wrong = message
      until = message && !stays ? now() + 7000 : 0
      wake()
    }

    function press(what, value, event) {
      // The preview of the Prepare view and the decks never sound together.
      if (what === 'play' || what === 'cueDown') {
        quiet()
        // What it says about paused decks or the room is over now.
        tell('')
      }
      const age = event ? clamp(now() - event.timeStamp, 0, 100) : 0
      return call('mixPress', { deck, press: what, value, age })
        .catch(error => complain(error.message))
    }

    function load(track) {
      const mine = ++wish
      busy = 'Loading ' + track.title + '…'
      complain('')
      return call('mixLoad', { deck, id: track.id })
        .then(done => { if (done && mine === wish) busy = '' }, error => {
          if (mine !== wish) return
          busy = ''
          // Say which track, because the deck still shows the one before.
          const name = track.title.length > 30 ? track.title.slice(0, 29) + '…' : track.title
          const message = on?.busy ? error.message : name + ': ' + error.message
          if (open) complain(message, !on)
          else notice(message)
        }).then(wake)
    }

    const tempo = slider(keys.querySelector('.tempo'), {
      least: -.1, rest: 0, step: .001, across: true, travel: () => tempoWay(),
      draw(value) {
        // Match can go further than the hand usually does. Then the whole slider does.
        const most = Math.abs(value) > .1 ? MOST : .1
        if (most !== tempo.most && !keys.querySelector('.tempo').classList.contains('held')) reach(most)
        const at = clamp((value + tempo.most) / (2 * tempo.most), 0, 1)
        keys.querySelector('.tempo i').style.left = `calc(${(at * 100).toFixed(3)}% - ${(at * 14).toFixed(2)}px)`
        text(keys.querySelector('output'), percent(value))
      },
      say: percent,
      send: value => press('tempo', value),
    })
    function reach(most) {
      tempo.most = most
      tempo.least = -most
      mark(keys.querySelector('.tempo'), 'aria-valuemin', -most)
      mark(keys.querySelector('.tempo'), 'aria-valuemax', most)
    }
    reach(.1)
    const tempoWay = () => Math.max(1, keys.querySelector('.tempo').clientWidth - 14)

    const turned = value => value <= -1 ? 'Off' : value ? percent(value).replace('.00', '') : 'Middle'
    const knobs = Object.fromEntries(Array.from(strip.querySelectorAll('.knob')).map(element =>
      [element.dataset.turn, knob(element, element.dataset.turn, deck, { least: -1, rest: 0, say: turned })]))
    const fader = strip.querySelector('.fader')
    knobs.fader = slider(fader, {
      travel: () => Math.max(1, fader.clientHeight - 14),
      draw(value) { fader.firstElementChild.style.top = `calc(${(100 - value * 100).toFixed(2)}% - ${(14 - value * 14).toFixed(2)}px)` },
      say: value => value ? Math.round(value * 100) + '%' : 'Closed',
      send: value => turn('fader', deck, value),
    })

    // A switch shows the hand at once, until an answer that is new enough.
    function flip(button, name, value, send) {
      waits[name] = { value, sent: now() }
      mark(button, 'aria-pressed', value)
      send(value)
    }
    function flipped(button, name, value, asked) {
      if (waits[name] && asked <= waits[name].sent + SETTLE) return
      mark(button, 'aria-pressed', value)
    }
    const pressed = button => button.getAttribute('aria-pressed') === 'true'

    down(key.play, e => press('play', undefined, e))
    hold(key.cue, e => press('cueDown', undefined, e), e => press('cueUp', undefined, e))
    hold(key.slower, e => press('bend', -NUDGE, e), e => press('bend', 0, e))
    hold(key.faster, e => press('bend', NUDGE, e), e => press('bend', 0, e))
    down(key.back, e => press('jump', -4, e))
    down(key.on, e => press('jump', 4, e))
    down(key.halve, e => press('loopHalve', undefined, e))
    down(key.double, e => press('loopDouble', undefined, e))
    down(key.loop, e => on?.loop ? press('loopExit', undefined, e) : press('loop', 4, e))
    key.lock.onclick = () => flip(key.lock, 'lock', !pressed(key.lock), value => press('keyLock', value))
    key.hear.onclick = () => flip(key.hear, 'hear', !pressed(key.hear), value => turn('cue', deck, Number(value)))
    key.match.onclick = () => {
      const value = matching()
      if (typeof value === 'string') return
      turns.delete(tempo)
      press('tempo', value)
    }

    // The tempo at which the beats of both decks fall together, or why there is none. 87 and 174 BPM fit as they are.
    function matching() {
      const other = state?.decks[1 - deck]
      if (!on || !other) return 'Load both decks first'
      if (!on.grid || !other.grid) return 'Both tracks need a beat grid'
      const value = [1, 2, .5].map(by => by * other.grid.bpm * (1 + other.tempo) / on.grid.bpm - 1)
        .sort((a, b) => Math.abs(a) - Math.abs(b))[0]
      return Math.abs(value) > MOST ? 'More than 16% apart' : value
    }

    function goTo(e) {
      if (!on || e.button) return
      const box = whole.getBoundingClientRect()
      press('seek', clamp((e.clientX - box.left) / box.width, 0, 1) * on.seconds, e)
    }
    whole.onpointerdown = goTo
    // Up and Down stay with the list: they must never move a deck that plays.
    whole.onmousedown = e => e.preventDefault()
    whole.onkeydown = e => {
      const way = { ArrowRight: 1, ArrowLeft: -1 }[e.key]
      if (!way || !on || e.metaKey || e.ctrlKey || e.shiftKey) return
      e.preventDefault()
      if (on.grid) press('jump', way * 4, e)
      else press('seek', clamp(place(now()) + way * 5, 0, on.seconds), e)
    }

    // Where the track is heard at this moment. The program's place belongs to a
    // moment that has passed, so go on from there with its speed.
    function place(at) {
      let p = motion.place + motion.speed * Math.min(at - motion.at, SILENT) / 1000
      const loop = on?.loop
      if (loop && motion.place < loop.end && p >= loop.end) p = loop.start + (p - loop.start) % (loop.end - loop.start)
      return clamp(p, 0, on?.seconds ?? 0)
    }

    // The question left at `asked` and the answer came at `at`. The program read
    // its clock in between, most likely halfway.
    function take(next, asked, at) {
      const before = on, sameTrack = before && next?.id === before.id
      const guess = sameTrack ? place(at) : 0
      on = next
      if (!on) return
      if (!sameTrack) {
        busy = ''
        wave = null
        tempo.take(on.tempo, Infinity)
        fetch()
      }
      // A deck that has stopped or started answers most complaints by itself.
      if (sameTrack && until && on.busy !== before.busy) complain('')
      const middle = on.position + on.speed * (at - asked) / 2000
      let off = middle - guess
      if (on.loop) {
        const length = on.loop.end - on.loop.start
        if (Math.abs(off) > length / 2 && Math.abs(off) < length * 1.5) off -= Math.sign(off) * length
      }
      // A small difference is the way of the message, a big one is a jump.
      const small = sameTrack && on.speed && motion.speed && Math.abs(off) < Math.max(.06, (at - asked) / 1000)
      motion = { at, place: small ? guess + off * .15 : middle, speed: on.speed }
    }

    async function fetch() {
      const id = on.id
      const found = await fetchWave(id)
      if (on?.id !== id) return
      wave = found
      drawn = ''
      wake()
    }

    // The words and buttons, after each answer.
    function show(asked) {
      const c = state.controls, m = state.meters
      for (const name of ['gain', 'high', 'mid', 'low', 'fader']) knobs[name].take(c[name][deck], asked)
      flipped(key.hear, 'hear', c.cue[deck] >= .5, asked)
      const level = state.output ? m.channels[deck] : 0
      // From -42 dB to +6 dB. One track in the middle peaks at 0.
      const high = level > 0 ? clamp((20 * Math.log10(level) + 42) / 48, 0, 1) : 0
      const bar = strip.querySelector('.meter i')
      bar.style.transform = `scaleY(${high.toFixed(3)})`
      bar.classList.toggle('loud', level > 1.01)

      text(title, on ? on.title : 'No track')
      title.title = on?.title ?? ''
      text(artist, on?.artist ?? '')
      artist.title = on?.artist ?? ''
      info.classList.toggle('none', !on)
      text(numbers.firstElementChild, !on ? '' : on.grid ? (on.grid.bpm * (1 + on.tempo)).toFixed(2) + ' BPM' : 'No grid')
      if (on) tempo.take(on.tempo, asked)
      else tempo.show(0)
      mark(keys.querySelector('.tempo'), 'aria-disabled', !on)
      flipped(key.lock, 'lock', !!on?.keyLock, asked)
      const running = on?.state === 'playing'
      key.play.classList.toggle('primary', running)
      mark(key.play, 'aria-label', (running ? 'Pause deck ' : 'Play deck ') + name)
      mark(key.play.querySelector('use'), 'href', running ? '#pauseIcon' : '#playIcon')
      key.play.title = running ? 'Pause' : 'Play'
      for (const which of ['cue', 'play', 'lock', 'slower', 'faster']) key[which].disabled = !on
      nudge.classList.toggle('off', !on)
      // The program hasn't finished with it, so there is nothing to do for the owner.
      const early = !!on && unfinished(on.id)
      const why = !on ? 'Load a track first' : on.grid ? '' : early ? 'Its beats are on the way.'
        : 'Needs a beat grid. Set the first beat in Prepare.'
      for (const which of ['back', 'on', 'loop', 'halve', 'double']) {
        key[which].disabled = !!why || (['halve', 'double'].includes(which) && !on.loop)
        key[which].title = why || { back: 'Jump back 4 beats', on: 'Jump on 4 beats', halve: 'Half the loop',
          double: 'Twice the loop', loop: on.loop ? 'Leave the loop' : 'Repeat 4 beats from here' }[which]
      }
      key.back.parentElement.classList.toggle('off', !!why)
      const long = on?.loop ? beats(on.loop.beats) : '4'
      text(key.loop, 'Loop ' + long)
      mark(key.loop, 'aria-label', `Loop ${long} beats, deck ${name}`)
      mark(key.loop, 'aria-pressed', !!on?.loop)
      const match = matching()
      key.match.disabled = typeof match === 'string'
      key.match.title = key.match.disabled ? match : `Play deck ${name} at the tempo of deck ${names[1 - deck]}`
      whole.classList.toggle('off', !on)
      mark(whole, 'aria-disabled', !on)
      mark(whole, 'aria-valuemax', on ? Math.round(on.seconds) : 1)
      whole.querySelector('.unread').style.transform =
        `scaleX(${on ? clamp(1 - on.decoded / on.seconds, 0, 1).toFixed(3) : 0})`

      if (until && now() > until) complain('')
      const reason = busy || wrong || (!on ? `Press ${name} on a track below to load it here.`
        : early && (wave?.error || !on.grid) ? 'This track is still being analysed.'
        : wave?.error ? 'No waveform yet. Prepare this track to see it.'
          : on.damaged ? 'Damaged parts of this file are silent.'
            : !on.grid ? 'No beat grid: no loops, jumps or Match. Set the first beat in Prepare.'
              : !on.busy && on.position > on.seconds - .05 ? 'End of the track. Press Cue to go back.'
              : match === 'More than 16% apart' ? 'The tempos are too far apart to match.'
                : '')
      text(say, reason)
      say.hidden = !reason
      say.classList.toggle('problem', !busy && !!wrong)
      say.classList.toggle('free', !on?.busy && !busy && !!wrong)
      say.setAttribute('role', wrong && !busy ? 'alert' : 'status')
    }

    // The sheet is three windows wide and slides under the playhead. It is only
    // drawn again near its end, or when something on it has changed.
    function paint(at) {
      if (!on) {
        if (drawn !== 'none') {
          for (const canvas of [sheet, whole.firstElementChild]) drawWave(canvas, null, 0, 1)
          drawn = 'none'
        }
        text(numbers.lastElementChild, '')
        whole.lastElementChild.hidden = true
        return
      }
      const p = place(at), { loop, grid } = on
      pps = PACE / (1 + tempo.value)
      const want = [on.id, !!wave, width, on.seconds, on.cue, tempo.value.toFixed(5), devicePixelRatio,
        loop && [loop.start, loop.end], grid && [grid.first, grid.bpm, grid.bar]].join()
      let x = HEAD * width - (p - from0) * pps
      if (want !== drawn || x > 0 || x + sheetWidth < width) {
        if (!drawn.startsWith(on.id + ',' + !!wave + ',' + width)) {
          drawWave(whole.firstElementChild, wave, 0, on.seconds)
        }
        drawn = want
        from0 = p - (HEAD + .25) * width / pps
        x = -.25 * width
        drawSheet()
      }
      // Between two pixels only while it moves: a still picture stays sharp.
      if (!motion.speed) x = Math.round(x * devicePixelRatio) / devicePixelRatio
      sheet.style.transform = `translate3d(${x.toFixed(2)}px, 0, 0)`
      const here = whole.lastElementChild
      here.hidden = false
      here.style.transform = `translate3d(${(p / on.seconds * width).toFixed(1)}px, 0, 0)`
      text(numbers.lastElementChild, clock(on.seconds - p) + ' left')
      mark(whole, 'aria-valuenow', Math.floor(p))
      mark(whole, 'aria-valuetext', clock(p) + ' of ' + clock(on.seconds))
    }

    function drawSheet() {
      const span = sheetWidth / pps
      drawWave(sheet, wave, from0, span, on.grid, 'deck')
      const ctx = sheet.getContext('2d'), scale = devicePixelRatio, h = sheet.height
      const colors = getComputedStyle(sheet), color = name => colors.getPropertyValue(name)
      const x = seconds => Math.round((seconds - from0) * pps * scale)
      ctx.clearRect(x(on.seconds), 0, sheet.width, h)
      if (on.loop) {
        const [start, end] = [x(on.loop.start), x(on.loop.end)]
        ctx.fillStyle = color('--blue')
        ctx.globalAlpha = .16
        ctx.fillRect(start, 0, end - start, h)
        ctx.globalAlpha = 1
        for (const edge of [start, end]) ctx.fillRect(edge - scale, 0, 2 * scale, h)
      }
      // The cue point: a flag that points to the middle, where both decks meet.
      const cue = x(on.cue), size = 6 * scale, [edge, tip] = deck ? [h, h - size] : [0, size]
      ctx.fillStyle = color('--flag')
      ctx.fillRect(cue - scale / 2, 0, Math.max(1, scale), h)
      ctx.beginPath()
      ctx.moveTo(cue - size, edge)
      ctx.lineTo(cue + size, edge)
      ctx.lineTo(cue, tip + (deck ? -1 : 1) * scale)
      ctx.fill()
    }

    function measure() {
      width = tape.clientWidth
      sheetWidth = sheet.clientWidth
      drawn = ''
    }

    return {
      load, take, show, paint, measure,
      redraw() { drawn = '' },
      refresh() { if (on && wave?.error) fetch() },
      moving: () => !!motion.speed && !!on,
    }
  }

  const sides = names.map(makeDeck)
  const loud = value => value ? Math.round(value * 100) + '%' : 'Off'
  const middle = {
    main: knob($('main'), 'main', 0, { rest: 1, say: loud }),
    phones: knob($('phonesVolume'), 'phones', 0, { rest: .8, say: loud }),
    blend: knob($('blend'), 'blend', 0, {
      rest: 0, say: value => !value ? 'Only the cued decks' : value === 1 ? 'Only the room' : Math.round(value * 100) + '% room',
    }),
  }
  const limited = { main: 0, phones: 0 }

  // What goes out, in words. A mistake here is heard by everyone.
  function hearing() {
    const { output, listen, trouble, controls } = state
    const silent = !controls.blend && !state.decks.some((deck, n) => deck?.busy && controls.cue[n] > 0)
    if (!output) return [(trouble || 'No sound output is open.') + ' Connect or choose another one.', true]
    // The program isn't always told that a socket has switched to the speakers.
    const plug = ' Choose Room before you unplug anything.'
    if (listen === 'phones') return ['Everyone on this output hears the headphones mix.'
      + (silent ? ' It is silent: no cued deck plays.' : plug), true]
    if (listen === 'split') return ['Left ear: cued decks. Right ear: room. Speakers on this output play both.' + plug, true]
    if (listen === 'separate') return ['Room on 1–2, headphones on 3–4.', false]
    if (controls.cue.some(on => on >= .5)) return ['Cue is on, but it can’t be heard while you hear the room.', false]
    return ['The room is what everyone hears.' + (output.channels < 4
      ? ' Separate outputs need a sound card with 4 channels.' : ''), false]
  }

  function showWays() {
    const { output, listen, follows, trouble } = state
    for (const button of $('hear').children) {
      const { to } = button.dataset
      const never = output?.never[to]
      mark(button, 'aria-pressed', !!output && listen === to)
      button.disabled = !output || choosing || !!never
      button.title = !output ? 'Connect a sound output first' : never
        || { room: 'The sound for the audience', phones: 'The cued decks, for everyone on this output',
          split: 'Cued decks left, room right', separate: 'Room on 1–2, headphones on 3–4' }[to]
    }
    if (wanted && (wanted.on !== output?.opened || output.alone)) wanted = null
    $('sure').hidden = !wanted
    $('hearing').hidden = !!wanted
    // Without an output, the choice of one takes the place of what to hear.
    $('hear').hidden = !output
    $('places').hidden = !!output || !$('places').children.length
    $('hearLabel').hidden = !output && $('places').hidden
    text($('hearLabel'), output ? 'You hear' : 'Play the room on')
    const [words, warn] = hearing()
    text($('hearing'), words)
    $('hearing').title = words
    $('hearing').classList.toggle('warn', warn)
    $('hearing').classList.toggle('problem', warn)
    const key = [output?.id, follows, trouble].join()
    // While it waits for a choice, one that is plugged in appears by itself.
    if (key !== outputs || !output && now() - listed > 500) {
      outputs = key
      listOutputs()
    }
  }

  // Whether the headphones mix takes the place of the room.
  const shares = to => to === 'phones' || to === 'split'

  async function listOutputs() {
    listed = now()
    let all = []
    try { all = await call('mixOutputs') }
    catch (error) { tell(error.message) }
    if (!state) return
    const select = $('output')
    const usual = all.find(o => o.default)
    const options = [['', 'System output' + (usual ? ` (${usual.name})` : '')],
      ...all.map(o => [o.id, `${o.name} · ${o.channels} ${o.channels === 1 ? 'channel' : 'channels'}`])]
    if (JSON.stringify(options) !== JSON.stringify(Array.from(select.options, o => [o.value, o.text]))) {
      select.replaceChildren(...options.map(([id, name]) => new Option(name, id)))
    }
    // Nothing is chosen while nothing plays, so that every choice in the menu is a new one.
    if (state.output) select.value = state.follows ? '' : state.output.id
    else select.selectedIndex = -1
    select.title = select.selectedOptions[0]?.text ?? 'No output is open'
    // The menu has all of them. These are the first ones, with the one of the system in front.
    const near = state.output ? [] : [...all].sort((a, b) => b.default - a.default).slice(0, 3)
    if (near.map(o => o.id).join('\n') === Array.from($('places').children, b => b.dataset.id).join('\n')) return
    $('places').replaceChildren(...near.map(o => {
      const button = document.createElement('button')
      button.textContent = button.title = o.name
      button.dataset.id = o.id
      button.onclick = () => choose(o.id)
      return button
    }))
    showWays()
  }

  // Fresh before the menu opens.
  $('ways').onpointerenter = $('output').onfocus = () => { if (state) listOutputs() }
  $('output').onchange = () => choose($('output').value)

  async function choose(id) {
    const select = $('output')
    // What to hear waits too: a press now would be about an output that the owner doesn't see yet.
    select.disabled = choosing = true
    wanted = null
    tell('')
    showWays()
    try {
      const asked = now()
      take(await call('mixOutput', { id }), asked)
    } catch (error) {
      // The program went back to the output before.
      await ask()
      tell(error.message + (state?.output ? ` Sound still goes to ${state.output.name}.` : ''))
    }
    select.disabled = choosing = false
    showWays()
    listOutputs()
  }
  function listenTo(to, alone) {
    wanted = null
    tell('')
    // One question for each output, before the headphones mix takes the place of the room.
    if (shares(to) && !alone && !state.output?.alone) {
      wanted = { to, on: state.output?.opened }
      return showWays()
    }
    call('mixListen', { to, alone }).then(ask, error => tell(error.message))
  }
  for (const button of $('hear').children) button.onclick = () => listenTo(button.dataset.to)
  const [yes, no] = $('sure').querySelectorAll('button')
  // The answer names the output that the question was about.
  yes.onclick = () => { if (wanted) listenTo(wanted.to, wanted.on) }
  no.onclick = () => { wanted = null; showWays() }
  // A menu would swallow the moment in which a held button is let go.
  $('mix').oncontextmenu = e => e.preventDefault()

  function take(next, asked) {
    const at = answered = now()
    if (lost) tell('')
    lost = false
    state = next
    sides.forEach((side, deck) => side.take(state.decks[deck], asked, at))
    // Each note once. A page that starts again doesn't repeat an old one.
    const { number, text: words } = state.note
    if (noteSeen !== null && number !== noteSeen && words) tell(words)
    noteSeen = number
    playing()
    if (open) show(asked)
  }

  // Above the list in Prepare. Once there it stays, so the list doesn't move under the hand when a track ends.
  function playing(entering) {
    const busy = !!state?.decks.some(d => d?.busy), bar = $('playingDecks')
    bar.hidden = open || !busy && (entering || bar.hidden)
    text(bar.firstElementChild, busy ? 'Decks are playing' : 'Decks have stopped')
  }

  function show(asked) {
    const at = now(), c = state.controls, m = state.meters
    sides.forEach(side => side.show(asked))
    for (const name of ['main', 'phones', 'blend']) middle[name].take(c[name], asked)
    // The limiter works in short moments. Keep its light on long enough to see.
    if (m.roomHeld < .98) limited.main = at
    if (m.phonesHeld < .98) limited.phones = at
    for (const [name, id, label] of [['main', 'main', 'Main'], ['phones', 'phonesVolume', 'Phones']]) {
      const on = limited[name] > 0 && at - limited[name] < 600
      $(id).classList.toggle('limited', on)
      text($(id).lastElementChild, on ? 'Limiter' : label)
      $(id).title = on ? 'Too loud: the limiter holds it back. Turn a gain or this knob down.'
        : 'Drag up or down. Double-click to reset.'
    }
    showWays()
    $('playhead').hidden = !state.decks.some(Boolean)
    const ids = state.decks.map(d => d?.id).join()
    if (shown !== ids) {
      shown = ids
      loaded()
    }
    wake()
  }

  // One question at a time: often in Mix, seldom while loaded decks wait behind
  // the Prepare view, and none without a track there.
  async function ask() {
    if (asking || gone) return asking
    clearTimeout(timer)
    let done, rest = 0
    asking = new Promise(resolve => { done = resolve })
    const asked = now()
    try { take(await call('mixState'), asked) }
    catch (error) {
      rest = 1000
      if (open) tell(error.message)
    }
    asking = false
    done()
    if (gone) return
    const pace = open && !document.hidden ? 33 : state?.decks.some(Boolean) || open ? 500 : 0
    if (pace) timer = setTimeout(ask, Math.max(0, rest || pace - (now() - asked)))
  }

  function draw() {
    frame = 0
    flush()
    if (!open) return
    const at = now()
    for (const side of sides) side.paint(at)
    if (asking && state && at - answered > 2 * SILENT && !lost) {
      lost = true
      tell('The decks don’t answer. What you see here may be old. If it stays like this, quit Decks and open it again.')
    }
    if (sides.some(side => side.moving())) wake()
  }

  function wake() {
    if (!frame) frame = requestAnimationFrame(draw)
  }

  new ResizeObserver(() => {
    for (const side of sides) side.measure()
    wake()
  }).observe($('tapes'))
  addEventListener('blur', letGo)
  document.addEventListener('visibilitychange', e => {
    if (document.hidden) letGo(e)
    else if (open) ask()
  })

  return {
    isOpen: () => open,
    has: (deck, id) => open && state?.decks[deck]?.id === id,
    load(deck, track) { return sides[deck].load(track) },
    redraw() {
      for (const side of sides) side.redraw()
      wake()
    },
    refresh() { for (const side of sides) side.refresh() },

    async enter() {
      open = true
      $('mix').hidden = false
      $('playingDecks').hidden = true
      for (const side of sides) side.measure()
      if (state) show(now())
      try {
        const asked = now()
        take(await call('mixOpen'), asked)
      } catch (error) { tell(error.message) }
      ask()
    },

    leave() {
      letGo(new Event('leave'))
      open = false
      wanted = null
      tell('')
      $('mix').hidden = true
      playing(true)
      call('mixRest').catch(error => notice(error.message))
    },

    // Whether Mix was open before this page began.
    async waiting() {
      await ask()
      return !!state?.open
    },

    async close() {
      letGo(new Event('close'))
      // Quitting ends the sound anyway. Decks that have died have nothing left to stop, and ones that hang must not
      // keep the window open.
      const stopped = call('mixClose').catch(() => {})
      await Promise.race([stopped, new Promise(done => setTimeout(done, 3000))])
      gone = true
      clearTimeout(timer)
    },
  }
}
