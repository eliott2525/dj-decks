// The page around a screen: its true size, one or two players, and the controls that stand in for the real ones.
// A direction calls `stage({...})` once. What it must give is written in README.md.
import { Player, percent, wake } from './player.js'

/** Two real panels, provisional. Sizes of the picture in mm. Both have 1280 x 720 pixels. Sources: ../research.md, part 6. */
export const PANELS = {
  9: { w: 197.2, h: 114.6, name: '9 inch', from: 'Waveshare 9-DSI-TOUCH-B, 197 x 115 mm, 1280 x 720. As big as the screen of a CDJ-3000' },
  7: { w: 154.6, h: 86.9, name: '7 inch', from: 'Raspberry Pi Touch Display 2, 155 x 87 mm, 1280 x 720' },
}

const toggle = (p, name, now) => p.press(name, !now)
/** Each control: what is written on it, its key, and what it does when the screen doesn't take it. */
const CONTROLS = {
  play: { label: 'Play', key: 'Space', code: 'Space', down: (p) => p.press('play'), lamp: (v) => v.playing && 'go' },
  cue: { label: 'Cue', key: 'C', down: (p) => p.press('cueDown'), up: (p) => p.press('cueUp'), lamp: (v) => !v.playing && Math.abs(v.place - v.cue) < .001 && 'cue' },
  in: { label: 'Loop in', key: 'I', down: (p) => p.press('loopIn'), lamp: (v) => (v.loop || v.would) && 'loop' },
  out: { label: 'Loop out', other: (v) => v.loop && 'Leave', key: 'O', down: (p, v) => p.press(v.loop ? 'loopExit' : 'loopOut'), lamp: (v) => v.loop && 'loop' },
  auto: { label: (p) => `${p.loopSize < 1 ? `1/${1 / p.loopSize}` : p.loopSize}-beat loop`, other: (v) => v.loop && 'Leave', key: 'L', down: (p, v) => v.loop ? p.press('loopExit') : p.press('loopBeats', p.loopSize), lamp: (v) => v.loop && 'loop' },
  halve: { label: '½', key: 'H', down: (p, v) => { if (v.loop) p.press('halve'); else p.loopSize = Math.max(1 / 32, p.loopSize / 2) } },
  double: { label: '2×', key: 'D', down: (p, v) => { if (v.loop) p.press('double'); else p.loopSize = Math.min(64, p.loopSize * 2) } },
  back: { label: (p) => `◀ ${p.jumpSize}`, key: '←', code: 'ArrowLeft', down: (p, v, e) => { if (e.shift) p.jumpSize = Math.max(1, p.jumpSize / 2); else p.press('jump', -p.jumpSize) } },
  ahead: { label: (p) => `${p.jumpSize} ▶`, key: '→', code: 'ArrowRight', down: (p, v, e) => { if (e.shift) p.jumpSize = Math.min(64, p.jumpSize * 2); else p.press('jump', p.jumpSize) } },
  // Loop out with an Exit button next to it. On a CDJ it moves the end of a loop that is on, which our engine can't do yet.
  end: { label: 'Loop out', key: 'O', down: (p, v) => { if (!v.loop) p.press('loopOut') }, lamp: (v) => v.loop && 'loop' },
  // Loop out that also leaves the loop, with both words on the button.
  leave: { label: 'Loop out / Exit', key: 'O', down: (p, v) => p.press(v.loop ? 'loopExit' : 'loopOut'), lamp: (v) => v.loop && 'loop' },
  // The loop buttons of a CDJ: 4 and 8 beats start a loop, and make it shorter or longer while it is on.
  exit: { label: 'Exit', key: 'E', down: (p) => p.press('loopExit'), lamp: (v) => v.loop && 'loop' },
  four: { label: '4 beat   ½×', key: '4', code: 'Digit4', down: (p, v) => v.loop ? p.press('halve') : p.press('loopBeats', 4), lamp: (v) => v.loop && 'loop' },
  eight: { label: '8 beat   2×', key: '8', code: 'Digit8', down: (p, v) => v.loop ? p.press('double') : p.press('loopBeats', 8), lamp: (v) => v.loop && 'loop' },
  // One knob for loops, as on Denon, Traktor and the CDJ-1500X: push to start or leave, turn for the size.
  loopknob: {
    turn: (p, v, e) => { const more = e.steps > 0; if (v.loop) p.press(more ? 'double' : 'halve'); else p.loopSize = Math.max(1 / 32, Math.min(64, p.loopSize * (more ? 2 : .5))) },
    up: (p, v, e) => { if (!e.turned) p.press(v.loop ? 'loopExit' : 'loopBeats', p.loopSize) },
  },
  browse: { label: 'Browse', key: 'B' },
  playlist: { label: 'Playlist', key: 'P' },
  search: { label: 'Search', key: 'F' },
  tags: { label: 'Tag list', key: 'T' },
  tag: { label: 'Tag track', key: 'Y' },
  up: { label: 'Back', key: '⌫', code: 'Backspace' },
  find: { label: 'Find', key: 'F' },
  wave: { label: 'Waveform', key: 'W', also: 'Escape' },
  bar: { label: 'First beat', key: 'G' },
  keylock: { label: 'Key lock', key: 'K', small: true, down: (p, v) => toggle(p, 'keyLock', v.keyLock), lamp: (v) => v.keyLock && 'ink' },
  quantize: { label: 'Quantize', key: 'Q', small: true, down: (p, v) => toggle(p, 'quantize', v.quantize), lamp: (v) => v.quantize && 'ink' },
  slip: { label: 'Slip', key: 'S', small: true, down: (p, v) => toggle(p, 'slip', v.slip), lamp: (v) => v.slip && 'ink' },
  slower: { label: 'Push back', key: 'N', small: true, down: (p) => p.press('bend', -.02), up: (p) => p.press('bend', 0) },
  faster: { label: 'Push on', key: 'M', small: true, down: (p) => p.press('bend', .02), up: (p) => p.press('bend', 0) },
}
const el = (tag, props = {}, ...children) => { const e = Object.assign(document.createElement(tag), props); e.append(...children.flat(Infinity).filter((c) => c != null)); return e }
const saved = (name, or) => { try { return localStorage.getItem(`deck-screen:${name}`) ?? or } catch { return or } }
const save = (name, value) => { try { localStorage.setItem(`deck-screen:${name}`, value) } catch { /* private window */ } }

/**
 * name, line     the name of the direction and what it is, in one line
 * mount          (screen, { player, touch }) => { frame(v, t), input(e) }. `screen` is an empty element of the panel's size
 * controls       the ids that this direction needs, in groups: [['cue', 'play'], ['in', 'out'], ['find', 'wave', 'knob']]
 * top            ids of the buttons above the screen, in one row
 * hidden         ids that only have a key
 * rest           ids of the small buttons. A screen that shows these itself gives []: their keys go on working
 * knob           what is written under the knob
 * below          pixels that “Enlarged” keeps free under the screen, so that the controls stay in the window
 * touch          true when a finger can touch the screen
 * tries          things to try, one sentence each
 */
export function stage({ name, line, mount, controls, top = [], hidden = [], rest = ['keylock', 'quantize', 'slip', 'slower', 'faster'], knob = 'Knob', below = 0, touch = false, tries = [] }) {
  const ask = new URLSearchParams(location.search), state = {
    panel: ask.get('panel') ?? saved('panel', '9'), scale: ask.get('scale') ?? saved('scale', 'true'), two: ask.has('two'), active: 0,
    // Css pixels in one real millimetre. A guess until it is measured with a bank card.
    ppm: Number(saved('ppm', 0)) || (window.devicePixelRatio >= 2 ? 5 : 3.78),
  }
  document.title = `${name} | Deck screen`
  const decks = [], room = el('main', { className: 'room' }), bench = el('section', { className: 'bench' }), bar = el('div', { className: 'above' }), tryLine = el('p', { className: 'try' })

  const choice = (label, options, get, set) => {
    const box = el('div', { className: 'choice', role: 'group', ariaLabel: label }, options.map(([value, words, title]) => {
      const b = el('button', { type: 'button', textContent: words, title: title ?? '' })
      b.onclick = () => { set(value); b.blur(); paint() }
      return b
    }))
    const paint = () => [...box.children].forEach((b, i) => b.setAttribute('aria-pressed', String(options[i][0] === get())))
    paint(); box.paint = paint
    return box
  }
  const measure = el('button', { type: 'button', className: 'quiet', textContent: 'Check true size', onclick: () => { card.showModal() } })
  const head = el('header', { className: 'top' },
    el('a', { href: '../index.html', textContent: '‹ All directions' }), el('h1', {}, el('b', { textContent: name }), ` ${line}`),
    choice('Panel', [['9', '9 inch', PANELS[9].from], ['7', '7 inch', PANELS[7].from]], () => state.panel, (x) => { state.panel = x; save('panel', x); size() }),
    choice('Scale', [['true', 'True size'], ['large', 'Enlarged']], () => state.scale, (x) => { state.scale = x; save('scale', x); size() }),
    choice('Players', [[false, '1 player'], [true, '2 players', 'Two players side by side, to mix by eye. Tab goes from one to the other']], () => state.two, (x) => { state.two = x; build() }), measure)

  // A bank card is the same size everywhere: 85.6 x 54 mm.
  const cardShape = el('div', { className: 'card' }), slide = el('input', { type: 'range', min: 3, max: 8, step: .01, value: state.ppm, ariaLabel: 'Size' })
  const card = el('dialog', { className: 'measure' }, el('p', { textContent: 'Hold a bank card against the screen. Move the slider until the shape is as big as the card. From then on, “True size” is true on this display.' }), cardShape, slide,
    el('form', { method: 'dialog' }, el('button', { textContent: 'Done' })))
  const shapeCard = () => { cardShape.style.width = `${85.6 * state.ppm}px`; cardShape.style.height = `${54 * state.ppm}px` }
  slide.oninput = () => { state.ppm = Number(slide.value); save('ppm', state.ppm); shapeCard(); size() }
  shapeCard()

  let now = 0
  const showTry = () => {
    if (!tries.length) return
    tryLine.replaceChildren(el('b', { textContent: `Try ${now + 1} of ${tries.length}` }), el('span', { textContent: tries[now] }), el('button', { type: 'button', textContent: now + 1 < tries.length ? 'Next' : 'Again', onclick: (e) => { now = (now + 1) % tries.length; showTry(); e.currentTarget.blur() } }))
  }
  showTry()
  document.body.append(head, tryLine, bar, room, bench, card)

  function size() {
    const p = PANELS[state.panel], many = decks.length || 1, wide = window.innerWidth - 40 - (many - 1) * 24
    const large = Math.min(wide / many / p.w, Math.max(state.ppm * 1.02, (window.innerHeight - 110 - below) / p.h))
    // Two screens of true size often don't fit next to each other. Then both are smaller, and the page says so.
    const mm = state.scale === 'true' ? Math.min(state.ppm, wide / many / p.w) : large, part = Math.round(mm / state.ppm * 100)
    room.dataset.size = state.scale === 'true' && part < 100 ? `Shown at ${part}% of true size: this window is too narrow for more.` : ''
    for (const d of decks) { d.screen.style.setProperty('--mm', `${mm}px`); d.screen.style.width = `${Math.round(p.w * mm)}px`; d.screen.style.height = `${Math.round(p.h * mm)}px`; d.screen.dataset.panel = state.panel }
    document.documentElement.style.setProperty('--finger', `${9 * mm}px`)
  }

  function build() {
    const want = state.two ? 2 : 1
    while (decks.length > want) { const d = decks.pop(); d.player.node?.port.postMessage({ stop: true }); d.player.node?.disconnect(); d.player.maker?.terminate(); d.frame.remove() }
    while (decks.length < want) {
      const i = decks.length, player = new Player(i ? 42 : 17), screen = el('div', { className: `screen${touch ? ' touch' : ''}` }), frame = el('div', { className: 'frame' }, screen)
      Object.assign(player, { loopSize: 4, jumpSize: 4 })
      player.addEventListener('fault', () => { tryLine.replaceChildren(el('b', { textContent: 'No sound' }), el('span', { textContent: 'This browser couldn’t start the engine. Open the page in a recent Chrome, Safari or Firefox.' })) })
      const d = { player, screen, frame, name: `Player ${i + 1}` }
      frame.addEventListener('pointerdown', () => activate(decks.indexOf(d)), true)
      if (touch) finger(screen)
      room.append(frame); decks.push(d)
    }
    decks.forEach((d, i) => { d.player.partner = decks[1 - i]?.player ?? null })
    size()
    for (const d of decks) d.face ??= mount(d.screen, { player: d.player, touch })
    activate(Math.min(state.active, want - 1))
    room.classList.toggle('two', state.two)
  }
  function activate(i) { state.active = i; decks.forEach((d, k) => { d.frame.classList.toggle('active', k === i); d.frame.dataset.name = decks.length > 1 ? d.name : '' }) }

  // What the hands do goes to the screen first. When it doesn't take it, the control does its usual job.
  const active = () => decks[state.active]
  function send(e, d = active()) {
    const v = d.player.view()
    if (d.face.input?.(e, v)) return true
    CONTROLS[e.id]?.[e.kind]?.(d.player, v, e)
    return false
  }

  // The controls on the page
  const paints = [], held = new Map()
  const press = (id, down, extra = {}) => {
    if (down === held.has(id)) return
    if (down) held.set(id, { from: performance.now(), deck: active() })
    // The release goes to the player that got the press, also when Tab came in between.
    const { from, deck } = held.get(id), ms = performance.now() - from
    if (!down) held.delete(id)
    buttons[id]?.classList.toggle('down', down)
    if (decks.includes(deck)) send({ id, kind: down ? 'down' : 'up', held: ms, ...extra }, deck)
  }
  const buttons = {}
  const button = (id) => {
    const c = CONTROLS[id], words = el('span', { className: 'words' }), b = el('button', { type: 'button', className: `control ${c.small ? 'small' : ''} is-${id}` }, words, el('kbd', { textContent: c.key }))
    b.onpointerdown = (e) => { wake(); b.setPointerCapture(e.pointerId); press(id, true, { shift: e.shiftKey }) }
    b.onpointerup = b.onpointercancel = () => press(id, false)
    b.tabIndex = -1
    paints.push((v, p) => {
      const face = active().face.lamp?.(id)
      const text = c.other?.(v) || (typeof c.label === 'function' ? c.label(p) : c.label)
      if (words.textContent !== text) words.textContent = text
      b.dataset.lamp = face || c.lamp?.(v) || ''
    })
    return buttons[id] = b
  }

  /** A knob that turns and pushes. `rate` is how many steps a second the hand makes: a screen can go further on a fast turn. */
  function knobOf(id) {
    const dial = el('div', { className: 'dial', title: 'Scroll or drag here to turn it. Click to press it' }, el('i'))
    let turned = 0, speed = 0, lastTurn = 0, rest = 0
    const turn = (steps) => {
      const t = performance.now(), gap = Math.max(8, t - lastTurn)
      speed = gap > 260 ? 0 : speed * .7 + Math.abs(steps) * 1000 / gap * .3; lastTurn = t
      turned += steps; dial.style.setProperty('--turn', `${turned * 15}deg`)
      send({ id, kind: 'turn', steps, rate: speed })
    }
    dial.onwheel = (e) => { e.preventDefault(); rest += e.deltaY / 26; const steps = Math.trunc(rest); if (steps) { rest -= steps; turn(steps) } }
    dial.onpointerdown = (e) => {
      wake(); dial.setPointerCapture(e.pointerId)
      let y = e.clientY, moved = 0
      press(id, true, { drag: true })
      dial.onpointermove = (m) => { const steps = Math.trunc((y - m.clientY) / 9); if (steps) { y -= steps * 9; moved += Math.abs(steps); turn(steps) } }
      dial.onpointerup = dial.onpointercancel = () => { dial.onpointermove = null; press(id, false, { turned: moved }) }
    }
    return { dial, turn }
  }
  const { dial, turn } = knobOf('knob'), loops = knobOf('loopknob')

  const jog = el('div', { className: 'jog', title: 'Drag the middle to scratch, the edge to push. Scroll to push' }, el('i'), el('span', { textContent: 'Wheel' }), rest.includes('slower') ? null : el('div', { className: 'push', title: 'Push back, push on: the same as the edge of the wheel' }, el('kbd', { textContent: 'N' }), el('kbd', { textContent: 'M' })))
  let angle = 0
  const spin = (turns) => { angle += turns * 360; jog.style.setProperty('--turn', `${angle}deg`) }
  // One turn of the wheel is 1.8 seconds of music on top, and a twentieth of that on the edge.
  jog.onpointerdown = (e) => {
    wake(); jog.setPointerCapture(e.pointerId)
    const box = jog.getBoundingClientRect(), x = box.left + box.width / 2, y = box.top + box.height / 2, at = (m) => Math.atan2(m.clientY - y, m.clientX - x) / 2 / Math.PI
    const edge = Math.hypot(e.clientX - x, e.clientY - y) > box.width * .36, p = active().player
    let last = at(e), total = 0
    const taken = send({ id: 'wheel', kind: 'down', edge })
    if (!taken && !edge) p.touchDown()
    jog.onpointermove = (m) => {
      const step = ((at(m) - last + 1.5) % 1) - .5; last = at(m); total += step; spin(step)
      if (taken) send({ id: 'wheel', kind: 'move', turns: step, edge })
      else if (edge) p.nudge(step * 1.8 * .05); else p.hand(total * 1.8, true, m.timeStamp)
    }
    jog.onpointerup = jog.onpointercancel = () => { jog.onpointermove = jog.onpointerup = null; if (taken) send({ id: 'wheel', kind: 'up', edge }); else if (!edge) p.hand(total * 1.8, false) }
  }
  const scrollWheel = (e) => { e.preventDefault(); const step = (Math.abs(e.deltaX) > Math.abs(e.deltaY) ? e.deltaX : e.deltaY) / 700; spin(step); if (!send({ id: 'wheel', kind: 'move', turns: step, edge: true, scrolled: true })) active().player.nudge(step * 1.8 * .05) }
  jog.onwheel = scrollWheel
  // While a screen uses the wheel for something else, scrolling anywhere turns it.
  addEventListener('wheel', (e) => { if (!card.open && !e.target.closest?.('.jog, .dial') && active()?.face.wantsWheel?.()) scrollWheel(e) }, { passive: false })

  const tempo = el('input', { type: 'range', min: -10, max: 10, step: .1, value: 0, ariaLabel: 'Tempo', tabIndex: -1 }), tempoWords = el('span', { className: 'words' })
  const setTempo = (x) => { const d = active(); d.tempo = Math.max(-.16, Math.min(.16, Math.round(x * 1000) / 1000)); d.tempoAt = performance.now(); d.player.press('tempo', d.tempo) }
  // What you hear follows a press a moment later. Fast presses count from the last one.
  const tempoNow = () => { const d = active(); return performance.now() - d.tempoAt < 400 ? d.tempo : d.player.view().tempo }
  tempo.oninput = () => { wake(); setTempo(Number(tempo.value) / 100) }
  tempo.onchange = () => tempo.blur()
  paints.push((v) => { if (document.activeElement !== tempo) tempo.value = v.tempo * 100; const text = `Tempo ${percent(v.tempo)}`; if (tempoWords.textContent !== text) tempoWords.textContent = text })
  const parts = { knob: () => el('div', { className: 'turning' }, dial, el('span', { className: 'words', textContent: knob }), el('div', {}, el('kbd', { textContent: '↑' }), el('kbd', { textContent: '↓' }), ' ', el('kbd', { textContent: 'Enter' }))),
    loopknob: () => el('div', { className: 'turning' }, loops.dial, el('span', { className: 'words', textContent: 'Loop' }), el('div', {}, el('kbd', { textContent: 'Z' }), el('kbd', { textContent: 'X' }), ' ', el('kbd', { textContent: 'L' }))) }
  bar.append(...top.map((id) => button(id)))
  bench.append(jog, ...controls.map((group) => el('div', { className: 'group' }, group.map((id) => (parts[id] ?? (() => button(id)))()))),
    ...(rest.length ? [el('div', { className: 'group rest' }, rest.map(button))] : []),
    el('label', { className: 'tempo' }, tempoWords, tempo, el('div', {}, el('kbd', { textContent: '−' }), el('kbd', { textContent: '+' }), ' ', el('kbd', { textContent: 'R' }))))
  document.body.append(el('p', { className: 'about' }, 'The sound comes from the real engine of this project (steps 1 to 5), running in your browser. The music, the 5,000 tracks and their waveforms are calculated. The controls above only stand in for real ones: this page says nothing about their place or look. In 2-player mode, there is no mixer: you hear both.'))

  // The keyboard. Each control has one key, whatever the screen shows.
  const byKey = new Map()
  for (const id of [...top, ...hidden, ...controls.flat().filter((id) => !parts[id]), 'keylock', 'quantize', 'slip', 'slower', 'faster']) { const c = CONTROLS[id]; if (c) { byKey.set(c.code ?? `Key${c.key}`, id); if (c.also) byKey.set(c.also, id) } }
  addEventListener('keydown', (e) => {
    if (e.metaKey || e.ctrlKey || e.altKey || card.open) return
    wake()
    if (e.code === 'Tab' && state.two) { e.preventDefault(); if (!e.repeat) activate(1 - state.active); return }
    if (e.code === 'ArrowUp' || e.code === 'ArrowDown') { e.preventDefault(); turn(e.code === 'ArrowUp' ? -1 : 1); return }
    if (e.code === 'Enter') { e.preventDefault(); if (!e.repeat) press('knob', true); return }
    if (controls.flat().includes('loopknob') && ['KeyZ', 'KeyX', 'KeyL'].includes(e.code)) { e.preventDefault(); if (e.code !== 'KeyL') loops.turn(e.code === 'KeyZ' ? -1 : 1); else if (!e.repeat) press('loopknob', true); return }
    const step = { Minus: -1, NumpadSubtract: -1, Equal: 1, NumpadAdd: 1 }[e.code]
    if (step) { e.preventDefault(); setTempo(tempoNow() + step * (e.shiftKey ? .01 : .001)); return }
    if (e.code === 'KeyR') { setTempo(0); return }
    const id = byKey.get(e.code)
    if (!id) return
    e.preventDefault()
    if (!e.repeat) press(id, true, { shift: e.shiftKey })
  })
  addEventListener('keyup', (e) => { const id = e.code === 'Enter' ? 'knob' : byKey.get(e.code) ?? (e.code === 'KeyL' ? 'loopknob' : undefined); if (id && held.has(id)) press(id, false, id.endsWith('knob') ? { turned: 0 } : {}) })
  // A window that loses the keyboard never hears the release.
  addEventListener('blur', () => { for (const id of [...held.keys()]) press(id, false) })
  addEventListener('resize', size)

  build()
  const draw = (t) => {
    requestAnimationFrame(draw)
    for (const d of decks) { const v = d.player.view(t); d.face.frame(v, t); if (d === active()) for (const paint of paints) paint(v, d.player) }
  }
  requestAnimationFrame(draw)
  // For tests: `deck.players[0].view()`.
  window.deck = { get players() { return decks.map((d) => d.player) }, get faces() { return decks.map((d) => d.face) }, state, press, turn }
}

/** Shows the size of a fingertip, 9 mm, where the mouse is. */
function finger(screen) {
  const tip = el('div', { className: 'finger' })
  screen.after(tip)
  const move = (e) => { const box = screen.parentElement.getBoundingClientRect(); tip.style.transform = `translate(${e.clientX - box.left}px, ${e.clientY - box.top}px) translate(-50%, -50%)` }
  screen.addEventListener('pointermove', move)
  screen.addEventListener('pointerenter', (e) => { tip.classList.toggle('on', e.pointerType === 'mouse'); move(e) })
  screen.addEventListener('pointerleave', () => tip.classList.remove('on'))
  screen.addEventListener('pointerdown', () => { wake(); tip.classList.add('down') })
  addEventListener('pointerup', () => tip.classList.remove('down'))
}

/** How many rows a fast turn of the knob should go: 1 for a slow turn or a short list, more in a long one. */
export function reach(rate, rows) {
  if (rows <= 20 || rate < 14) return 1
  return Math.max(1, Math.min(Math.round((rate - 10) / 6 * Math.max(1, Math.log10(rows) - 1)), Math.ceil(rows / 40)))
}
export { el }
