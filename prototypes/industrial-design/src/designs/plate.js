// Direction 1, Plate. One plate of grey aluminium, bent once. The front lies under your hands, the back looks at your eyes.
// The bend, the screen edge and the front edge run on across the three boxes.
import { Group } from 'three'
import { Face, at, bend, button, circle, flat, merge, mesh, move, onBackWall, onFrontWall, poly, rect, ring, sideways, slab, turned } from '../kit/face.js'

/** Every size in one place, in millimetres. Provisional. */
export const P = {
  depth: 372, thick: 7, corner: 16, edge: 1.8, tilt: 3, lift: 26, between: 3,
  bend: { z: -34, angle: 18, length: 26 }, // the back of the plate looks at you at 18 + 3 degrees
  player: { w: 310, side: 125 }, // `side` = from the middle to the two side columns
  mixer: { w: 240, eqAt: 92, faderAt: 46 }, // `eqAt`, `faderAt` = from the middle to the knobs and to the sliders
  wheel: { r: 95, z: 72, high: 10, top: 81, dish: 12, dishAt: 58, gap: 1.3, seam: 1.5 },
  screen: { w: 190, d: 116, z: -121, aw: 172.2, ah: 107.6 }, // 8 inch, 1280 x 800
  transport: { r: 21, play: 148, cue: 97 },
  tempo: { travel: 100, z: 96 },
  fader: { travel: 60, z: 110 },
  key: { w: 40, d: 15, r: 4, pitch: 22 },
}

const LOOK = { font: 'hanken', size: 2.3, track: 0.05 }
const KNOB = { h: 15, edge: 0.7, dish: 0.5, taper: 0.4, grip: { count: 44, depth: 0.42, shape: 'flute' }, pointer: 'line', line: 1.1, roles: { cap: 'knob', pointer: 'pointer' } }
const METAL_TOP = { h: 17, top: { r: 0.8 }, grip: { count: 68, depth: 0.45 }, roles: { cap: 'knob', top: 'knobTop', pointer: 'pointer' } }

const BEND = bend(P.bend)
const plate = (id, w) => new Face({ id, outline: rect(w, P.depth, P.corner, { smooth: 2.5 }), h: P.thick, edge: P.edge, foot: 0.7, role: 'body', floor: 9, fold: BEND, look: LOOK })

/** The plate lies on a dark body that is set back from the edge, so you see how thin the metal is. */
function stand(face, w, rear, front_) {
  const g = new Group(), tilt = (P.tilt * Math.PI) / 180, metal = face.build(), half = P.depth / 2
  const height = P.lift + P.thick + Math.sin(tilt) * half // of the middle of the plate, above the table
  metal.position.y = height; metal.rotation.x = tilt
  const under = (z) => { const [, y, at] = BEND.place(0, -P.thick + 0.5, z); return [at * Math.cos(tilt) + y * Math.sin(tilt), height + y * Math.cos(tilt) - at * Math.sin(tilt)] }
  const front = half - 9, back = -half + 9, fold = Array.from({ length: 9 }, (_, i) => under(P.bend.z - (P.bend.length * i) / 8)), [bz, by] = under(back), inset = 18
  g.add(mesh('plinth', sideways(slab({ outline: [[under(front)[0] - 3, 3.4], under(front), ...fold, [bz, by], [bz + 2, 3.4]], h: w - inset, edge: 0.7, foot: 0.7 }), w - inset)))
  // Air holes in both side walls, under the high part.
  const holes = []
  for (const s of [-1, 1]) for (let i = 0; i < 13; i++) for (let j = 0; j < 3; j++) holes.push(flat(circle(1.6, 18)).rotateZ(s * -Math.PI / 2).translate(s * ((w - inset) / 2 + 0.05), 34 + j * 7, -158 + i * 7))
  g.add(mesh('dark', merge(holes)))
  g.add(mesh('foot', merge([-1, 1].flatMap((a) => [-1, 1].map((b) => at(button({ outline: circle(13, 40), h: 3.6, edge: 0.8 }), a * (w / 2 - 40), 0, b * (half - 42)))))))
  g.add(metal)
  if (front_) g.add(onFrontWall(front_.build(), under(front)[0] - 0.4, under(front)[1] / 2 + 2))
  if (rear) g.add(onBackWall(rear.build(), -bz + 0.9, by / 2 + 1))
  return g
}

/** The sockets sit in a dark plate on the back wall. */
const rearPlate = (id, w) => new Face({ id, outline: rect(w, 46, 4), h: 0.9, edge: 0.3, foot: 0, role: 'trim', floor: 0, look: { ...LOOK, mark: 'markLight', size: 1.7 } })

function player() {
  const f = plate('player', P.player.w), S = P.player.side, W = P.wheel, K = P.key
  const wide = rect(K.w, K.d, K.r)

  // The wheel: a turned disc in a fluted ring, with a hollow for one finger. The ring stands clear of the plate, so you can push it from the side.
  const inner = W.top + W.seam
  f.wheel({
    x: 0, z: W.z, r: W.r, gap: W.gap, high: W.high, help: 'Lay a hand on top to scratch. Push the ring to nudge the track.',
    meshes: [
      mesh('wheelRim', turned({ profile: [[inner, W.high - 2.5], [inner, W.high, 0.5], [W.r - 2.2, W.high - 0.3, 1.6], [W.r, W.high - 2.6, 0.7], [W.r, 1.4, 0.5], [W.r - 1.6, 0.4, 0.5], [W.r - 1.6, -5]], soft: 5, grip: { count: 120, depth: 1.25, from: 1.5, to: W.high - 2.6, shape: 'flute' } })),
      mesh('gap', ring(W.top + W.seam / 2, W.seam + 0.8, W.high - 1.4, 160)),
      mesh('wheelTop', at(slab({ outline: circle(W.top, 200), holes: [{ outline: move(circle(W.dish, 72), 0, -W.dishAt), edge: 0.45 }], h: 3, edge: 0.45, foot: 0, bottom: false }), 0, W.high, 0)),
      mesh('wheelDish', button({ outline: circle(W.dish - 0.05, 72), h: 4, edge: 0.05, dish: 3.2, rings: 16 }), [0, W.high - 4.3, -W.dishAt]),
      mesh('markAccent', at(slab({ outline: rect(1.3, 7, 0.3), h: 0.5, edge: 0.08, foot: 0, bottom: false }), 0, W.high - 0.06, -W.r + 7)),
    ],
  })

  f.screen({ x: 0, z: P.screen.z, w: P.screen.w, d: P.screen.d, r: 5, aw: P.screen.aw, ah: P.screen.ah, help: 'The waveform, the beats and the search. Its size is still open.' })

  // Left column: what you take from the track.
  const L = -S
  f.usbA({ id: 'usb-a', x: L, z: -164 }).usbC({ id: 'usb-c', x: L, z: -148 })
  f.text('Music', L, -138)
  const small = (id, name, help, x, z, { word = name, ...o } = {}) => {
    f.key({ id, name, help, x, z, outline: rect(18, 11, 3), latch: true, lamp: { role: 'lampWhite', kind: 'bar', w: 4, d: 0.9 }, h: 1.6, ...o })
    f.text(word, x, z + 9.8, 2.1)
  }
  const once = { lamp: undefined, latch: false }
  small('slip', 'Slip', 'The track goes on silently while you loop or scratch.', L - 12, -112)
  small('quantize', 'Quantize', 'Loops start and end on the beat.', L + 12, -112, { on: true })
  small('jump-back', 'Jump back', 'Skip a few beats back, in time.', L - 12, -82, { ...once, icon: { name: 'left', size: 3.4 }, word: 'Jump' })
  small('jump-forward', 'Jump forward', 'Skip a few beats forward, in time.', L + 12, -82, { ...once, icon: { name: 'right', size: 3.4 }, word: 'Jump' })

  const loop = [
    ['loop-auto', 'Auto loop', '4', 'One press loops four beats.'],
    ['loop-in', 'Loop in', 'In', 'Start of the loop. While a loop plays: half as long.'],
    ['loop-out', 'Loop out', 'Out', 'End of the loop. While a loop plays: twice as long.'],
    ['loop-exit', 'Exit', 'Exit', 'Leave the loop.'],
  ]
  loop.forEach(([id, name, label, help], i) => f.key({ id, name, help, x: L, z: -10 + i * K.pitch, outline: wide, label, size: 2.9, labelAt: [-K.w / 2 + 9, 0], lamp: { role: 'lampLoop', kind: 'bar', w: 5, d: 1, x: K.w / 2 - 7 }, on: i < 3 }))
  f.text('Loop', L - K.w / 2, -21.9, 2.3, { align: 'left' })
  f.text('½', L + K.w / 2 + 3.2, 12, 2.2, { role: 'markSoft' }).text('2×', L + K.w / 2 + 3.6, 34, 2.2, { role: 'markSoft' })

  const T = P.transport, big = { x: L, outline: circle(T.r, 96), h: 3, travel: 2, edge: 0.9, dish: 0.9, on: true }
  f.key({ ...big, id: 'cue', name: 'Cue', help: 'Jump back to the start point and wait. Hold it to listen from there.', z: T.cue, label: 'Cue', size: 4, lamp: { role: 'lampCue', kind: 'halo', width: 1.5 } })
  f.key({ ...big, id: 'play', name: 'Play', help: 'Start and pause.', z: T.play, icon: { name: 'playPause', size: 5.4 }, lamp: { role: 'lampPlay', kind: 'halo', width: 1.5 }, latch: true })

  // Right column: finding a track, and its speed.
  f.knob({ id: 'browse', name: 'Browse', help: 'Turn to move through your tracks. Push to load one.', x: S, z: -150, r: 18, endless: true, push: true, style: { ...KNOB, ...METAL_TOP, edge: 1, dish: 1.2, pointer: 'none' }, body: { w: 13, d: 14, h: 12 } })
  f.text('Browse', S, -126)
  f.key({ id: 'wave', name: 'Back to the waveform', help: 'Leave the search in one move.', x: S, z: -110, outline: wide, icon: { name: 'wave', size: 5.2 } })
  f.text('Waveform', S, -98)
  small('beat-one', 'Beat 1', 'Say where the first beat of the bar is, when the player got it wrong.', S - 12, -76, { ...once, label: '1', size: 3 })
  small('key-lock', 'Key lock', 'The notes stay in tune when the speed changes.', S + 12, -76, { on: true })

  const t = P.tempo
  f.slider({ id: 'tempo', name: 'Tempo', help: 'The speed of the track. 0 is its own speed.', x: S, z: t.z, travel: t.travel, value: 0.56, detent: true, cap: { w: 26, l: 15, h: 12, dip: 2.2 } })
  f.scale({ x: S, z: t.z, travel: t.travel, count: 21, length: 2, gap: 14.6, sides: [1, -1], long: [0, 10, 20] })
  f.text('Tempo', S, t.z - t.travel / 2 - 16).text('−', S + 21, t.z - t.travel / 2, 2.6).text('0', S + 21.4, t.z, 2.3).text('+', S + 21, t.z + t.travel / 2, 2.6)

  const rear = rearPlate('player-rear', 250)
  rear.power({ x: -106, z: -2, r: 8.5 })
  rear.jack({ x: -80, z: -2, r: 3, nut: 6, high: 2 }).text('Power', -80, 12, 2)
  rear.ethernet({ x: 34, z: -2 }).text('Link', 34, 12, 2)
  rear.rca({ x: 78, z: -2 }).rca({ x: 96, z: -2, ringRole: 'rcaRed' }).text('Sound out', 87, 12, 2)
  return { group: stand(f, P.player.w, rear), face: f }
}

function mixer() {
  const f = plate('mixer', P.mixer.w), { eqAt: E, faderAt: F } = P.mixer
  const eq = { ...KNOB, h: 13.5 }, mini = { ...eq, grip: { count: 38, depth: 0.4 } }, big = { ...KNOB, ...METAL_TOP, h: 16 }
  const pill = (id, name, help, x, z, w, label, lamp, on = false) => f.key({ id, name, help, x, z, outline: rect(w, 14, 3.5), label, size: 2.3, labelAt: [0, 1.9], latch: true, on, lamp: { role: lamp, kind: 'bar', w: 5, d: 0.9, z: -3.4 } })

  // In front of the bend: everything your hands do during a transition. The sliders are inside, the equaliser outside.
  for (const [name, s, volume] of [['A', -1, 0.86], ['B', 1, 0.12]]) {
    const id = name.toLowerCase()
    const row = [['high', 'High', 'Treble.', -8, 0], ['mid', 'Mid', 'Voices and melodies.', 35, s * 0.15], ['low', 'Low', 'Bass. Swap it between two tracks.', 78, s < 0 ? 0 : -0.95]]
    for (const [k, word, help, z, value] of row) {
      f.knob({ id: `${k}-${id}`, name: `${word} ${name}`, help, x: s * E, z, r: 9.5, value, style: eq })
      f.ticksAround(s * E, z, 12.2, { count: 11, length: 1.3, long: [0, 5, 10] }).text(word, s * E, z + 15.6)
    }
    f.knob({ id: `filter-${id}`, name: `Filter ${name}`, help: 'Left takes away the treble, right takes away the bass. In the middle it does nothing.', x: s * E, z: 126, r: 15, value: s < 0 ? 0 : -0.35, style: big })
    f.ticksAround(s * E, 126, 18, { count: 3, length: 1.8 }).text('Filter', s * E, 150.6)
    pill(`effect-${id}`, `Effect ${name}`, `Sends player ${name} into the effect.`, s * F, 2, 28, 'Effect', 'lampWhite', s > 0)
    pill(`cue-${id}`, `Headphones ${name}`, `Hear player ${name} in your headphones before the room does.`, s * F, 28, 28, 'Cue', 'lampCue', s > 0)
    f.slider({ id: `volume-${id}`, name: `Volume ${name}`, help: `How loud player ${name} is in the room.`, x: s * F, z: P.fader.z, travel: P.fader.travel, value: volume, cap: { w: 22, l: 14, h: 12, dip: 2.2 } })
    f.scale({ x: s * F, z: P.fader.z, travel: P.fader.travel, count: 11, length: 2, gap: 13, sides: [-s], long: [0, 10] })
    f.text(name, s * F, 163, 4.4, { font: 'hankenBold' })
  }
  f.icon('phones', 0, -5, 5.4)
  f.knob({ id: 'phones-mix', name: 'Cue and Master', help: 'Blend the next track with what the room hears.', x: 0, z: 22, r: 9.5, value: -0.5, style: mini }).ticksAround(0, 22, 12, { count: 3, length: 1.6 }).text('Cue', -9.5, 38.6, 2).text('Master', 9.5, 38.6, 2)
  f.knob({ id: 'phones-level', name: 'Headphones level', help: 'How loud your headphones are.', x: 0, z: 64, r: 9.5, value: 0, style: mini }).ticksAround(0, 64, 12, { count: 11, length: 1.3 }).text('Level', 0, 80.6)
  pill('cue-master', 'Headphones: master', 'Hear what the room hears.', 0, 106, 28, 'Master', 'lampCue')
  f.icon('phones', 0, 163, 4.6) // The socket is right below, in the front wall: there is more depth for it.

  // Behind the bend: what you look at, and what you set now and then.
  f.meter({ id: 'meters', x: 0, z: -121, n: 24, step: 4.4, w: 7, h: 1.7, r: 0.4, columns: 4, pitch: 13, warn: 3, level: [0.72, 0.8, 0.76, 0.5], pad: 5 })
  for (const [i, t] of ['A', 'Room', '', 'B'].entries()) if (t) f.text(t, i === 1 ? 0 : (i - 1.5) * 13, -56, 2.1)
  pill('echo', 'Echo', 'The effect repeats the sound.', -E - 0.5, -164, 30, 'Echo', 'lampWhite', true)
  pill('reverb', 'Reverb', 'The effect puts the sound in a big room.', -E + 36, -164, 30, 'Reverb', 'lampWhite')
  f.knob({ id: 'time', name: 'Beats', help: 'How far apart the echoes are, in beats.', x: -E, z: -128, r: 9.5, value: -0.3, style: mini }).ticksAround(-E, -128, 12, { count: 7, length: 1.3 }).text('Beats', -E, -111.4)
  f.knob({ id: 'amount', name: 'Amount', help: 'How much of the effect you hear.', x: -E, z: -88, r: 9.5, value: 0.15, style: mini }).ticksAround(-E, -88, 12, { count: 11, length: 1.3 }).text('Amount', -E, -71.4)
  f.knob({ id: 'master', name: 'Master', help: 'The volume in the room.', x: E - 14, z: -146, r: 18, value: 0.2, style: { ...big, h: 18 } })
  f.ticksAround(E - 14, -146, 21, { count: 11, length: 1.6, long: [0, 5, 10] }).text('Master', E - 14, -118)
  for (const [name, x] of [['A', E - 30], ['B', E + 3]]) {
    const id = name.toLowerCase()
    f.knob({ id: `trim-${id}`, name: `Trim ${name}`, help: 'Evens out quiet and loud tracks.', x, z: -88, r: 7.5, value: name === 'A' ? 0.1 : -0.1, style: { ...eq, h: 11.5, roles: { cap: 'knobSoft', pointer: 'pointerDark' } } })
    f.ticksAround(x, -88, 10, { count: 11, length: 1.2, long: [0, 5, 10] }).text(`Trim ${name}`, x, -73.4)
  }

  const front = new Face({ id: 'mixer-front', outline: rect(40, 19, 4), h: 0.9, edge: 0.3, foot: 0, role: 'trim', floor: 0, look: { ...LOOK, mark: 'markLight' } })
  front.jack({ id: 'phones', x: 0, z: 0, r: 3.4, nut: 6.4, name: 'Headphones', help: 'The headphones plug in here.' })
  const rear = rearPlate('mixer-rear', 200)
  rear.power({ x: -84, z: -2, r: 8.5 }).jack({ x: -60, z: -2, r: 3, nut: 6, high: 2 }).text('Power', -60, 12, 2)
  for (const [i, t] of ['B', 'A'].entries()) { const x = -26 + i * 40; rear.rca({ x: x - 8, z: -2 }).rca({ x: x + 8, z: -2, ringRole: 'rcaRed' }).text(`Player ${t}`, x, 12, 2) }
  rear.xlr({ x: 50, z: -1 }).xlr({ x: 80, z: -1 }).text('Room', 65, 18.6, 2)
  return { group: stand(f, P.mixer.w, rear, front), face: f }
}

export default {
  id: 'plate', name: 'Plate', number: 1, params: P,
  build() {
    const a = player(), m = mixer(), step = P.player.w / 2 + P.mixer.w / 2 + P.between
    return {
      boxes: [{ id: 'A', group: a.group, x: -step }, { id: 'M', group: m.group, x: 0 }, { id: 'B', copyOf: 'A', x: step }],
      // For the fit check: the faces, the free height under the metal, and the big parts inside.
      faces: [a.face, m.face],
      room: (face, x, z) => (z < BEND.back ? 30 + (P.bend.z - z) * Math.tan((P.bend.angle * Math.PI) / 180) : 27) + (P.depth / 2 - z) * Math.sin((P.tilt * Math.PI) / 180) - P.thick,
      inside: { player: [{ id: 'Raspberry Pi 5', x: -20, z: -128, w: 85, d: 56, top: 18, h: 20 }], mixer: [{ id: 'Raspberry Pi 5', x: 0, z: -121, w: 85, d: 56, top: 18, h: 20 }] },
      size: { w: P.player.w * 2 + P.mixer.w + P.between * 2, d: P.depth, h: 100 },
    }
  },
  roles: {
    key: { color: '#d8dadc', metal: 0.88, rough: 0.46, grain: 'blast' },
    knobSoft: { color: '#d9dadb', metal: 1, rough: 0.4, grain: 'blast' },
    pointerDark: { color: '#1f2022', metal: 0, rough: 0.6 },
  },
  finishes: [
    { id: 'grey', name: 'Matte grey', swatch: '#b4b6b8', roles: {} },
    { id: 'graphite', name: 'Graphite', swatch: '#3a3c40', roles: {
      body: { color: '#4c4d50', rough: 0.54 }, key: { color: '#5a5b5f', rough: 0.5 },
      wheelRim: { color: '#57585c' }, wheelTop: { color: '#6a6c70' }, wheelDish: { color: '#5d5e62' },
      knob: { color: '#0f1011' }, cap: { color: '#0f1011' }, knobTop: { color: '#6d7075' }, knobSoft: { color: '#5d6065' }, pointerDark: { color: '#f4f4f0' },
      mark: { color: '#dcdcd8' }, markSoft: { color: '#9a9da1' }, markKey: { color: '#eeeeea' }, plinth: { color: '#0d0d0e' },
    } },
  ],
  views: {
    setup: { at: [0, 20, 10], turn: -24, tilt: 34, width: 1010 },
    top: { at: [0, 20, 0], turn: 0, tilt: 89, width: 960 },
    player: { at: [-276, 30, 6], turn: -26, tilt: 40, width: 430 },
    wheel: { at: [-296, 40, 74], turn: -38, tilt: 28, width: 240 },
    controls: { at: [-398, 34, 70], turn: 24, tilt: 42, width: 190 },
    mixer: { at: [0, 30, 0], turn: -20, tilt: 46, width: 340 },
    back: { at: [0, 30, -100], turn: 158, tilt: 20, width: 960 },
  },
  screen: { back: '#0a0b0c', text: '#f2f2ee', soft: '#8b8f94', wave: '#c9ccd0', played: '#5d6166', bar: '#ff5a36', loop: '#ff9c1a', font: 'Hanken Grotesk' },
}
