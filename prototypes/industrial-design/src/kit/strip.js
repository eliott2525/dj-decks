// The picture on the 9 inch screen of the second round, and what the controls do to it.
// The layout follows the third round of the screen prototype (prototypes/deck-screen/strip-3): one stretch of the track, a white line that
// stands still in the middle, and a loop as one amber zone where it lies. Two things differ: the jump keys are real keys beside the glass,
// so the glass only says how far they jump, and the loop has a bigger tile.
//
// All sizes are millimetres of the lit area. Places in a track are counted in beats: 0 is the first beat, and every fourth one starts a bar.
// A state is a plain object, made by `starting`. `press`, `turn`, `slide`, `touch`, `nudge` and `advance` change it, `draw` only reads it.

export const PANEL = { w: 197.21, h: 114.65 }
/** Seconds of music across the waveform, from close to far. */
export const ZOOMS = [2, 3, 4, 6, 8, 12, 16, 24, 32]
/** The sizes of a loop, in beats, and how far the tempo slider reaches to each side. */
export const SMALLEST = 1 / 32, LARGEST = 64, RANGE = 0.08
/** The two weights of the letters. They must be loaded before the first picture. */
export const LETTERS = ['400 20px B612', '700 20px "B612 Bold"']
/** What the design file must call its controls. */
export const PRESSES = ['play', 'cue', 'loop-in', 'loop-out', 'loop-size', 'jump-back', 'jump-forward', 'browse'], TURNS = ['loop-size', 'browse']

const C = {
  ground: '#060708', raised: '#15181a', raised2: '#22272a', line: '#333a3e', ink: '#f4f2ec', quiet: '#a3abae', faint: '#6b7478',
  low: '#56636a', mid: '#98a5aa', high: '#f4f2ec', first: '#ff4a3d', loop: '#ffb21a', loopInk: '#1c1200', cue: '#d9b8ff', head: '#ffffff',
}
const clamp = (v, a, b) => Math.max(a, Math.min(b, v)), mod = (a, n) => ((a % n) + n) % n

// ---- the tracks, all invented
// A plan is a list of parts: a letter for what plays, a number for its length in bars. k kick, h hats and claps, b bass, s stabs, p a held chord, l a melody.
const PARTS = { i: 'k', h: 'kh', g: 'khb', s: 'khbs', d: 'khbsl', b: 'pl', t: 'hb', o: 'kh' }
const T = (title, mix, artist, bpm, key, plan, cue = 0) => ({ title, mix, artist, bpm, key, plan, cue })
/** The list, in the order of the artists. */
export const TRACKS = [
  T('Blind Light', 'Club', 'Amber Institute', 125, '9A', 'i8h8g16b16d32t8s16o16'),
  T('Ferry Memory', '', 'Amber Institute', 132, '5A', 'h16g24b8s32t8d24b16o16'),
  T('Keep Me Home', '', 'Amber Institute', 127, '3A', 'i16g16s16b16d32g16o16'),
  T('River of Neon', '', 'Amber Institute', 131, '9A', 'h8g32t8s24b16d32o16'),
  T('Late Light', '', 'Ivo Pastorek', 123, '4B', 'i8h8s16b16d32g16o16'),
  T('Paper Boats', 'Extended', 'Ivo Pastorek', 126, '7A', 'i16h16g24b16d32t8o16'),
  T('Harbour Glass', '', 'Odd Lanterns', 134, '11B', 'i8h16g24b16d40g16o16'),
  T('Second Tunnel', 'Dub', 'Odd Lanterns', 130, '12A', 'h16s32t8b16d32o24'),
  T('Slow Machine', '', 'Odd Lanterns', 138, '2B', 'i8g24b8s24t8d32o16'),
  T('Night Platform', 'Edit', 'Rosa Quill', 128, '10A', 'h8g16s16b16d40o16'),
  T('Tide 1', '', 'Yann Kettering', 136, '12B', 'i8h16s24b16d40h16i8'),
  T('Tide 2', '', 'Yann Kettering', 137, '1B', 'i8h16g24b16d32s16o16'),
]
const read = (plan) => [...plan.matchAll(/([a-z])(\d+)/g)].map(([, part, bars]) => ({ has: PARTS[part], bars: +bars }))
for (const t of TRACKS) { t.parts = read(t.plan); t.beats = t.parts.reduce((n, p) => n + p.bars * 4, 0) + 2.5 }

/** Points of the waveform in one beat. */
const COLUMNS = 96, sounds = new Map()
const random = (n) => { const s = Math.sin(n * 127.1 + 311.7) * 43758.5453; return s - Math.floor(s) }
/** Calculates how loud the low, middle and high notes of a track are, 0 to 1, from the plan. Kept, because a track never changes. */
function sound(track) {
  if (sounds.has(track)) return sounds.get(track)
  const size = Math.ceil(track.beats * COLUMNS), low = new Float32Array(size), mid = new Float32Array(size), high = new Float32Array(size), seed = TRACKS.indexOf(track) * 37 + 5
  const hit = (out, beat, level, fall, length, rough = 0.1) => {
    const from = Math.round(beat * COLUMNS), n = Math.min(length * COLUMNS, size - from)
    for (let i = 0; i < n; i++) { const v = level * Math.exp((-fall * i) / COLUMNS) * Math.min(1, 0.4 + i / 2) * (1 - rough * (0.5 * random(from + i + level * 91) + random(((from + i) >> 2) + level * 57))); if (v > out[from + i]) out[from + i] = v }
  }
  const some = (from, chance, salt) => Array.from({ length: 14 - from }, (_, i) => i + from).filter((i) => i % 4 && random(seed + salt + i) < chance)
  const bass = some(1, 0.72, 100), stab = some(3, 0.3, 200), tune = some(0, 0.3, 300)
  let bar = 0
  for (const { has, bars } of track.parts) for (let k = 0; k < bars; k++, bar++) {
    const at = (i) => bar * 4 + i / 4, on = (what) => has.includes(what), vary = (i) => random(seed + (bar % 4) * 16 + i)
    if (on('k')) for (let i = 0; i < 16; i += 4) {
      hit(mid, at(i), 1.16, 9.5, 0.4); hit(mid, at(i), 0.7, 2.7, 1, 0.24); hit(low, at(i), 1.12, 8.2, 0.4); hit(low, at(i), 0.7, 2.5, 1, 0.18); hit(high, at(i), 0.33, 10, 0.5)
    }
    if (on('h')) for (let i = 1; i < 16; i++) { if (i % 4 === 2) hit(high, at(i), 0.2 + 0.05 * vary(i), 4.5, 0.6); else if (i % 2) hit(high, at(i), 0.1 + 0.07 * vary(i), 7, 0.4) }
    if (on('h')) for (const i of [4, 12]) hit(high, at(i), 0.36, 6.5, 0.7)
    if (on('b')) for (const i of bass) { const l = 0.5 + 0.32 * vary(i); hit(mid, at(i), l, 3.1, 0.6, 0.24); hit(low, at(i), l * 1.03, 2.9, 0.6, 0.14); hit(high, at(i), 0.09, 3, 0.5) }
    if (on('s')) for (const i of stab) { hit(mid, at(i), 0.62 + 0.14 * vary(i), 5.4, 0.7, 0.16); hit(high, at(i), 0.17, 5, 0.6) }
    if (on('l')) for (const i of tune) { hit(mid, at(i), on('k') ? 0.5 : 0.35, 1.5, 0.8, 0.12); hit(high, at(i), 0.2, 3.4, 0.6) }
    if (on('p')) for (let i = 0, from = at(0) * COLUMNS; i < 4 * COLUMNS; i++) { // A held chord, a little quieter towards the end of the bar.
      const t = i / COLUMNS, begin = Math.min(1, 0.15 + t / 0.3, 0.15 + (4 - t) / 0.15), wave = 0.86 + 0.14 * Math.sin(t * 9 + bar) * Math.sin(t * 23), dust = random(from + i), slow = random(Math.floor((from + i) / 7))
      mid[from + i] = Math.max(mid[from + i], (0.37 * Math.exp(-t * 0.08) * wave - 0.04 * dust - 0.03 * slow) * begin)
      high[from + i] = Math.max(high[from + i], (0.1 + (0.05 + 0.12 * vary(3)) * Math.exp(-t * 0.6) - 0.016 * dust - 0.012 * slow) * begin)
      low[from + i] = 0.1 * begin
    }
  }
  const out = [[low, C.low], [mid, C.mid], [high, C.high]]
  sounds.set(track, out)
  return out
}

// ---- the state
/** What each player shows when the model appears. */
export function starting(box) {
  const track = TRACKS.findIndex((t) => t.title === (box === 'B' ? 'Harbour Glass' : 'Tide 1')), a = box !== 'B'
  return {
    player: a ? 1 : 2, on: 'wave', fits: false, track, row: track, typed: '', beat: a ? 189.93 : 255.35, playing: false, cue: a ? 188 : 0,
    loop: a ? [188, 192] : null, from: null, size: 4, pitch: 0, zoom: 5, seconds: ZOOMS[5], slip: false, quantize: true, keyLock: true,
  }
}
export const trackOf = (s) => TRACKS[s.track]
export const bpmOf = (s) => trackOf(s).bpm * (1 + s.pitch)
/** The length of the loop that is on, or the size that the knob is set to. The jump keys use the same number. */
export const sizeOf = (s) => (s.loop ? s.loop[1] - s.loop[0] : s.size)
/** Seconds on the clock until the track ends. */
export const leftOf = (s) => (Math.max(0, trackOf(s).beats - s.beat) * 60) / bpmOf(s)
/** The zone on the waveform: the loop, or what Loop out would make now. */
export const zoneOf = (s) => s.loop ?? (s.from === null ? null : [s.from, outAt(s)])
/** Which lamps are on. */
export const lamps = (s) => ({ play: s.playing, cue: !s.playing, 'loop-in': !!s.loop || s.from !== null, 'loop-out': !!s.loop, 'loop-size': !!s.loop })

const near = (s, grid = 1) => (s.quantize ? Math.round(s.beat / grid) * grid : s.beat)
const outAt = (s) => Math.min(trackOf(s).beats, Math.max(s.from + 1, near(s)))
/** After a change of the loop: when the line is past its end, it goes on from the same place in the loop. */
const inside = (s) => { if (s.loop && s.beat >= s.loop[1]) s.beat = s.loop[0] + mod(s.beat - s.loop[0], s.loop[1] - s.loop[0]) }
const leave = (s) => { s.loop = null; s.from = null }

/** A track fits when the tempo slider needs at most 6% to reach it. */
export const FITS = 0.06
const fits = (s) => TRACKS.filter((t) => Math.abs(bpmOf(s) / t.bpm - 1) <= FITS)
/** The tracks in the list that is open: all of them, those that fit now, or those that go with the letters. */
export const listOf = (s) => (s.on === 'search' ? found(s.typed) : s.fits ? fits(s) : TRACKS)
const words = (t) => `${t.title} ${t.mix} ${t.artist}`.toUpperCase().split(/[^A-Z0-9]+/)
const found = (typed) => { const want = typed.split(' ').filter(Boolean); return TRACKS.filter((t) => want.every((w) => words(t).some((x) => x.startsWith(w)))) }

function go(s, on) { s.on = on; if (on === 'browse') s.row = Math.max(0, listOf(s).indexOf(trackOf(s))); if (on === 'search') { s.row = 0; s.typed = '' } }
/** Puts a track on the player. It waits at its first beat. */
export function load(s, track) { leave(s); Object.assign(s, { track, on: 'wave', beat: TRACKS[track].cue, cue: TRACKS[track].cue, playing: false, row: track }) }

/** A key is pressed, or a knob is pushed. */
export function press(id, s) {
  const end = trackOf(s).beats
  if (id === 'play') { if (!s.playing && s.beat >= end) s.beat = s.cue; s.playing = !s.playing }
  if (id === 'cue') { // While it plays: back to the cue point. While it waits somewhere else: the cue point moves here. See engine/SPEC.md.
    if (!s.playing && Math.abs(s.beat - s.cue) > 0.01) s.cue = clamp(near(s), 0, end)
    if (s.loop && (s.cue < s.loop[0] || s.cue >= s.loop[1])) leave(s)
    s.beat = s.cue; s.playing = false
  }
  // Both do nothing during a loop, because a contact that bounces would switch the loop off again. The knob leaves it.
  if (id === 'loop-in' && !s.loop) s.cue = s.from = Math.min(near(s), Math.floor(end) - 1)
  if (id === 'loop-out') { if (!s.loop && s.from !== null) { s.loop = [s.from, outAt(s)]; s.from = null; inside(s) } }
  if (id === 'loop-size') { // Leaves the loop that is on, or forgets the one that Loop in began. Without one, it starts a loop.
    if (s.loop || s.from !== null) leave(s)
    else { const from = clamp(near(s, Math.min(1, s.size)), 0, end - s.size); s.loop = [from, from + s.size]; inside(s) }
  }
  if (id === 'jump-back' || id === 'jump-forward') {
    const by = sizeOf(s) * (id === 'jump-back' ? -1 : 1)
    if (!s.loop) s.beat = clamp(s.beat + by, 0, end)
    else if (s.loop[0] + by >= 0 && s.loop[1] + by <= end) { s.loop = s.loop.map((b) => b + by); s.beat += by }
  }
  if (id === 'browse' && s.on !== 'wave') { const t = listOf(s)[s.row]; if (t) load(s, TRACKS.indexOf(t)) }
}

/** A knob turns by whole clicks, to the right when `clicks` is above 0. */
export function turn(id, s, clicks) {
  if (id === 'loop-size') for (let i = 0; i < Math.abs(clicks); i++) {
    const now = sizeOf(s), next = clicks > 0 ? now * 2 : now / 2
    if (next < SMALLEST || next > LARGEST || (s.loop && s.loop[0] + next > trackOf(s).beats)) break
    if (s.loop) { s.loop = [s.loop[0], s.loop[0] + next]; inside(s) }
    s.size = next
  }
  if (id === 'browse') s.on === 'wave' ? (s.zoom = clamp(s.zoom - clicks, 0, ZOOMS.length - 1)) : (s.row = clamp(s.row + clicks, 0, Math.max(0, listOf(s).length - 1)))
}

/** The tempo slider, from 0 to 1. `along` is how it lies: 'z' is 0 towards you, 'x' is 0 on the left. Faster is towards you, or right. The middle clicks in at 0. */
export function slide(s, value, along = 'z') { const p = (along === 'x' ? 1 : -1) * (value - 0.5) * 2 * RANGE; s.pitch = Math.abs(p) < 0.0012 ? 0 : p; if (s.on === 'browse') s.row = Math.min(s.row, Math.max(0, listOf(s).length - 1)) }
/** Where the slider stands for the tempo of this state: the other way round. */
export const slideOf = (s, along = 'z') => 0.5 + ((along === 'x' ? 1 : -1) * s.pitch) / (2 * RANGE)

/** A hand moves the track by some beats. */
export function nudge(s, beats) { const was = s.beat; s.beat = clamp(s.beat + beats, 0, trackOf(s).beats); if (s.loop && was < s.loop[1]) inside(s) }

/** The wheel turns under a hand, in radians. One turn is 1.8 seconds of music, as on a record. `top`: the hand lies on top. The edge only pushes a track that plays. */
export function spin(s, radians, top) { nudge(s, (radians / (2 * Math.PI)) * 0.03 * bpmOf(s) * (top || !s.playing ? 1 : 0.12)) }

/** Time goes by. `held`: a hand on the wheel keeps the track in its place. Says whether the picture changed. */
export function advance(s, seconds, held = false) {
  let changed = false
  if (s.playing && !held) { nudge(s, (seconds * bpmOf(s)) / 60); if (s.beat >= trackOf(s).beats) s.playing = false; changed = true }
  const want = ZOOMS[s.zoom]
  if (s.seconds !== want) { const next = s.seconds + (want - s.seconds) * Math.min(1, seconds * 14); s.seconds = Math.abs(next / want - 1) < 0.01 ? want : next; changed = true }
  return changed
}

// ---- the glass
const L = 23, R = 31, BAR = 12, NAME = 10, FACTS = 15, WHOLE = 13, GLANCE = 17, PAD = 2.4, W = PANEL.w, H = PANEL.h
const TABS = [['wave', 'Waveform'], ['browse', 'Browse'], ['search', 'Search']], TAB = (W - L - 1) / 3
const SWITCHES = [['slip', 'Slip'], ['quantize', 'Quantize'], ['keyLock', 'Key lock']], switchAt = (i) => BAR + 1.2 + i * 17.2
const HEADS = 10, FOOT = 7, KEY = 10.5, TYPED = 9
/** The two lists at the left of Browse, as high as the switches. */
const LISTS = [['all', 'All tracks'], ['fits', 'Fits now']], listAt = (i) => BAR + GLANCE + i * 17.2
/** How many things you can press beside the waveform. */
export const PRESSABLE = TABS.length + SWITCHES.length
const LINES = ['ABCDEFGHIJKLM', 'NOPQRSTUVWXYZ', '0123456789'].map((l) => [...l])
/** Where the keys of the search are: [what it types, x, y, w, h]. */
const BOARD = LINES.flatMap((line, j) => { const w = j < 2 ? W / 13 : W / 15; return line.map((c, i) => [c, i * w, H - (3 - j) * KEY, w, KEY]) }).concat([['next', (W / 15) * 10, H - KEY, (W / 15) * 2.6, KEY], ['delete', (W / 15) * 12.6, H - KEY, (W / 15) * 2.4, KEY]])
/** A letter that no track goes with is dead. */
const alive = (s, c) => (c === 'next' ? /\S$/.test(s.typed) : c === 'delete' ? s.typed !== '' : found(s.typed + c).length > 0)
/** The rows of the open list: where they start, how high one is, how many fit, and the first one you see. */
function rows(s) {
  const top = BAR + GLANCE + (s.on === 'browse' ? HEADS : 0), bottom = s.on === 'browse' ? H - FOOT : H - 3 * KEY - TYPED, fit = s.on === 'browse' ? 7 : 5, n = listOf(s).length
  return { top, bottom, fit, n, high: (bottom - top) / fit, first: clamp(s.row - Math.floor(fit / 2), 0, Math.max(0, n - fit)) }
}

/** What lies under a finger, in mm from the upper left corner: ['tab', id], ['switch', id], ['list', id], ['row', number], ['letter', key], or null. */
export function under(s, x, y) {
  if (x < 0 || y < 0 || x > W || y > H) return null
  if (y < BAR) return x < L ? null : ['tab', TABS[Math.min(2, Math.floor((x - L) / (TAB + 0.5)))][0]]
  if (s.on === 'wave') { const i = Math.floor((y - switchAt(0)) / 17.2); return x < L && i >= 0 && i < 3 ? ['switch', SWITCHES[i][0]] : null }
  if (s.on === 'browse' && x < L) { const j = Math.floor((y - listAt(0)) / 17.2); return j >= 0 && j < LISTS.length ? ['list', LISTS[j][0]] : null }
  const r = rows(s), i = r.first + Math.floor((y - r.top) / r.high)
  if (y >= r.top && y < r.bottom) return i < r.n ? ['row', i] : null
  const key = s.on === 'search' && BOARD.find(([, a, b, w, h]) => x >= a && x < a + w && y >= b && y < b + h)
  return key && alive(s, key[0]) ? ['letter', key[0]] : null
}
/** A finger on the glass. Says whether it did something. */
export function touch(s, x, y) {
  const [kind, id] = under(s, x, y) ?? []
  if (kind === 'tab') go(s, id === s.on ? 'wave' : id)
  if (kind === 'switch') s[id] = !s[id]
  if (kind === 'list') { s.fits = id === 'fits'; s.row = Math.max(0, listOf(s).indexOf(trackOf(s))) }
  if (kind === 'row') s.row = id
  if (kind === 'letter') { s.typed = id === 'next' ? `${s.typed} ` : id === 'delete' ? s.typed.slice(0, -1) : s.typed + id; s.row = 0 }
  return !!kind
}

// ---- drawing
/** Draws the whole glass on a canvas of w x h pixels. `look` is not used: the screen brings its own colours. */
export function draw(ctx, w, h, look, s) {
  const p = pen(ctx, w / W)
  ctx.globalAlpha = 1; ctx.globalCompositeOperation = 'source-over'; ctx.fillStyle = C.ground; ctx.fillRect(0, 0, w, h)
  p.row([['Player', 4, 400, C.quiet], [String(s.player), 7, 700, C.ink]], L / 2, 8.5, 1.2)
  TABS.forEach(([id, name], i) => {
    const x = L + i * (TAB + 0.5), on = s.on === id
    p.box(x, 0, TAB, BAR, on ? C.raised2 : C.raised); if (on) p.box(x, BAR - 0.9, TAB, 0.9, C.ink)
    p.text(name, x + TAB / 2, 7.72, 5, on ? 700 : 400, on ? C.ink : C.quiet, 'center')
  })
  s.on === 'wave' ? waveScreen(p, s) : listScreen(p, s)
}

/** Drawing in millimetres. The edges of a box fall on whole pixels, so they stay sharp. */
function pen(ctx, k) {
  const font = (size, weight) => { ctx.font = `${weight} ${size * k}px ${weight > 400 ? '"B612 Bold", ' : ''}B612, Verdana, sans-serif` }
  const p = {
    ctx, k,
    box(x, y, w, h, colour) { const a = Math.round(x * k), b = Math.round(y * k); ctx.fillStyle = colour; ctx.fillRect(a, b, Math.max(1, Math.round((x + w) * k) - a), Math.max(1, Math.round((y + h) * k) - b)) },
    frame(x, y, w, h, d, colour) { p.box(x, y, w, d, colour); p.box(x, y + h - d, w, d, colour); p.box(x, y, d, h, colour); p.box(x + w - d, y, d, h, colour) },
    wide(words, size, weight = 400) { font(size, weight); return ctx.measureText(words).width / k },
    /** `y` is the line the letters stand on. Words that are wider than `most` end in dots. */
    text(words, x, y, size, weight, colour, align = 'left', most = 0) {
      font(size, weight)
      if (most && ctx.measureText(words).width > most * k) { while (words && ctx.measureText(`${words}…`).width > most * k) words = words.slice(0, -1).trimEnd(); words += '…' }
      ctx.fillStyle = colour; ctx.textAlign = align; ctx.textBaseline = 'alphabetic'; ctx.fillText(words, x * k, y * k)
    },
    /** Words of different sizes on one line, together in the middle of x. */
    row(list, x, y, gap) {
      const w = list.map(([t, size, weight]) => p.wide(t, size, weight)); let at = x - (w.reduce((a, b) => a + b, 0) + gap * (list.length - 1)) / 2
      list.forEach(([t, size, weight, colour], i) => { p.text(t, at, y, size, weight, colour); at += w[i] + gap })
    },
  }
  return p
}

const clock = (t) => `${Math.floor(t / 60)}:${String(Math.floor(t % 60)).padStart(2, '0')}`
const percent = (x, places = 1) => { const n = Math.abs(x * 100).toFixed(places); return `${+n === 0 ? '' : x > 0 ? '+' : '−'}${n}%` }
export const beatsText = (n) => { if (n < 1) for (let part = 2; part <= 256; part *= 2) if (Number.isInteger(n * part)) return `${n * part}/${part}`; return String(Math.round(n * 100) / 100) }

function waveScreen(p, s) {
  const t = trackOf(s), right = W - R, x = right + PAD, w = R - 2 * PAD, tape = BAR + NAME, low = H - FACTS - WHOLE
  SWITCHES.forEach(([id, name], i) => {
    const y = switchAt(i), on = s[id]
    p.box(0, y, L, 16, on ? C.raised2 : C.raised); p.box(0, y, 0.9, 16, on ? C.ink : C.line)
    p.text(name, L / 2, y + 9.45, 4.2, on ? 700 : 400, on ? C.ink : C.quiet, 'center')
  })
  // The track. Without key lock, the tempo moves the key too.
  const bend = s.keyLock ? 0 : 12 * Math.log2(1 + s.pitch), key = Math.abs(bend) < 0.05 ? t.key : `${t.key} ${bend > 0 ? '+' : '−'}${Math.abs(bend).toFixed(1)}`
  const name = t.mix ? `${t.title} ${t.mix}` : t.title
  p.text(name, L + PAD, 18.72, 5, 700, C.ink); p.text(t.artist, L + PAD + p.wide(name, 5, 700) + 2, 18.72, 5, 400, C.quiet); p.text(key, W - PAD, 18.72, 5, 700, C.ink, 'right')
  waveform(p, s, L, tape, right - L, low - tape)

  // The loop. Its tile is as tall as the room above the two lines of words.
  const words = beatsText(s.from === null ? sizeOf(s) : outAt(s) - s.from), tall = 49.6, ink = s.loop ? C.loopInk : C.ink, big = Math.min(20, (20 * 21.5) / p.wide(words, 20, 700))
  p.ctx.fillStyle = C.loop; p.ctx.beginPath()
  if (s.loop) { p.ctx.roundRect(x * p.k, tape * p.k, w * p.k, tall * p.k, p.k); p.ctx.fill() } else if (s.from !== null) p.frame(x, tape, w, tall, 0.6, C.loop)
  p.text('Loop', x + w / 2, tape + 17, 4, 400, s.loop ? C.loopInk : C.quiet, 'center')
  p.text(words, x + w / 2, tape + 28 + big * 0.36, big, 700, ink, 'center')
  p.row([['Knob', 4, 400, C.quiet], ['zoom', 4, 700, C.ink]], x + w / 2, tape + tall + 6.1, 1.2)
  p.row([['Jump', 4, 400, C.quiet], [beatsText(sizeOf(s)), 4, 700, C.ink]], x + w / 2, tape + tall + 12.5, 1.2)

  // The time, the tempo, and the whole track
  const base = 98.05, left = leftOf(s), time = clock(left), at = PAD + p.wide('Remain', 4) + PAD, soon = s.playing && left < 30
  if (soon) p.box(at, base - 11.3, p.wide(time, 13, 700) + 2.8, 13, C.ink)
  p.text('Remain', PAD, base, 4, 400, C.quiet); p.text(time, at + (soon ? 1.4 : 0), base, 13, 700, soon ? C.ground : C.ink)
  const tempo = percent(s.pitch); p.text(tempo, right - PAD, base, 7.4, 700, C.ink, 'right'); p.text('Tempo', right - PAD - p.wide(tempo, 7.4, 700) - PAD, base, 4, 400, C.quiet, 'right')
  p.frame(x, low + 2, w, H - low - 4, 0.4, C.line)
  p.text('BPM', x + w / 2, 97.1, 4, 400, C.quiet, 'center'); p.text(bpmOf(s).toFixed(1), x + w / 2, 105.85, 7.8, 700, C.ink, 'center')
  whole(p, s, PAD, low + FACTS, right - 2 * PAD, WHOLE - 2)
}

function listScreen(p, s) {
  const right = W - R, list = listOf(s), { top, high, fit, n, first, bottom } = rows(s), search = s.on === 'search', x = search ? PAD : L + PAD, now = bpmOf(s)
  waveform(p, s, 0, BAR, right, GLANCE)
  p.text(clock(leftOf(s)), right + R / 2, 20.4, 8, 700, C.ink, 'center')
  p.text(s.loop ? `Loop ${beatsText(sizeOf(s))}` : `${now.toFixed(1)} BPM`, right + R / 2, 26.5, 4, s.loop ? 700 : 400, s.loop ? C.loop : C.quiet, 'center')
  // The columns: the track, the artist, its BPM, how far the tempo must go to match, and the key.
  const free = W - x - 3.4 - 39 - 8, artist = x + (free * 1.75) / 2.75 + 2, bpm = W - 3.4 - 12 - 2 - 14 - 2, bend = bpm + 16, key = W - 3.4 - 6
  if (!search) {
    LISTS.forEach(([id, name], i) => {
      const y = listAt(i), tall = 16, on = s.fits === (id === 'fits')
      p.box(0, y, L, tall, on ? C.raised2 : C.raised); p.box(0, y, 0.9, tall, on ? C.ink : C.line); p.text(name, L / 2, y + tall / 2 + 1.5, 4.2, on ? 700 : 400, on ? C.ink : C.quiet, 'center')
    })
    const y = top - HEADS / 2 + 1.42
    p.text('Track', x, y, 4, 400, C.quiet); p.text('Artist', artist, y, 4, 700, C.ink); p.box(artist, top - 0.9, bpm - 11 - artist - 2, 0.9, C.ink)
    p.text('BPM', bpm - 9.6, y, 4, 400, C.quiet); p.text('Key', key, y, 4, 400, C.quiet, 'center')
  }
  list.slice(first, first + fit).forEach((t, i) => {
    const y = top + i * high, on = first + i === s.row, c = (colour) => (on ? C.ground : colour), base = y + high / 2 + 1.75, change = now / t.bpm - 1, most = artist - x - 2, wide = Math.min(most, p.wide(t.title, 5, 700))
    on ? p.box(search ? 0 : L, y, W, high, C.ink) : p.box(search ? 0 : L, y, W, 0.16, C.raised2)
    p.text(t.title, x, base, 5, 700, c(C.ink), 'left', most)
    if (t.mix && wide + 4 < most) p.text(t.mix, x + wide + 2, base, 4, 400, c(C.quiet), 'left', most - wide - 2)
    p.text(t.artist, artist, base, 4.4, 400, c(C.quiet), 'left', bpm - 11 - artist)
    p.text(String(t.bpm), bpm, base, 5, 400, c(C.ink), 'right')
    p.text(percent(change, Math.abs(change) >= 0.0995 ? 0 : 1), bend, base, 4, 400, c(Math.abs(change) > FITS ? C.faint : C.quiet), 'right')
    p.text(t.key, key, base, 5, 400, c(C.quiet), 'center')
  })
  if (n > fit) p.box(W - 1.2, top + ((bottom - top) * first) / n, 1.2, ((bottom - top) * fit) / n, C.faint) // The place in the list.
  p.box(0, bottom, W, 0.16, C.raised2)
  const tell = `Push the knob to load`
  if (!search) { p.text(tell, PAD, H - 2.1, 4, 400, C.quiet); p.text(s.fits ? `${n} of ${TRACKS.length} fit this tempo` : `All ${n} tracks`, W - 3.4, H - 2.1, 4, 400, C.quiet, 'right'); return }
  const y = bottom + TYPED / 2, typed = s.typed ? p.wide(s.typed, 7, 700) + 0.8 : 0
  p.text(s.typed, PAD, y + 2.5, 7, 700, C.ink); p.box(PAD + typed, bottom + 1, 0.7, 7, C.ink)
  p.text(n === 1 ? '1 track' : `${n || 'No'} tracks`, PAD + typed + 4.7, y + 1.4, 4, 400, C.quiet); p.text(tell, W - 3.4, y + 1.4, 4, 400, C.quiet, 'right')
  for (const [c, a, b, w, h] of BOARD) {
    const on = alive(s, c), word = c.length > 1
    if (on || word) p.box(a + 0.4, b + 0.4, w - 0.8, h - 0.8, on ? C.raised2 : C.raised)
    p.text(c === 'next' ? 'Next word' : c === 'delete' ? 'Delete' : c, a + w / 2, b + h / 2 + (word ? 1.6 : 2), word ? 4.4 : 5.6, on ? 700 : 400, on ? C.ink : word ? C.faint : C.line, 'center')
  }
}

// ---- the waveform
/** Drawings that are kept until something about them changes. One set for each canvas. A script has no spare canvas, and draws again each time. */
const kept = new WeakMap()
function spare(ctx, name, key, w, h, paint) {
  if (typeof OffscreenCanvas === 'undefined') return null
  if (!kept.has(ctx)) kept.set(ctx, {})
  const all = kept.get(ctx), old = all[name]
  if (old?.key === key) return old.canvas
  const canvas = old?.canvas.width === w && old.canvas.height === h ? old.canvas : new OffscreenCanvas(w, h), c = canvas.getContext('2d')
  c.clearRect(0, 0, w, h); paint(c); all[name] = { key, canvas }
  return canvas
}

/** The sound of a track from one beat to another: low, middle and high notes over each other. `x(beat)` gives pixels. */
function waves(ctx, track, from, to, x, beat, middle, half) {
  // Steps belong to the track and not to the screen, so a peak keeps its height while it moves.
  const step = Math.max(1, Math.ceil((COLUMNS / beat) * 0.8)), a = Math.max(0, Math.floor((from * COLUMNS) / step)), b = Math.min(Math.ceil((to * COLUMNS) / step), Math.floor((track.beats * COLUMNS) / step))
  for (const [data, colour] of sound(track)) {
    const up = []
    for (let i = a; i <= b; i++) { let v = 0; for (let k = i * step; k < (i + 1) * step; k++) if (data[k] > v) v = data[k]; up.push(v * half + 0.5) }
    ctx.beginPath()
    for (let i = a; i <= b; i++) ctx.lineTo(x(((i + 0.5) * step) / COLUMNS), middle - up[i - a])
    for (let i = b; i >= a; i--) ctx.lineTo(x(((i + 0.5) * step) / COLUMNS), middle + up[i - a])
    ctx.fillStyle = colour; ctx.fill()
  }
}

/** One stretch of the track with the line of now in the middle. */
function waveform({ ctx, k }, s, left, topAt, wide, high) {
  const track = trackOf(s), X = Math.round(left * k), Y = Math.round(topAt * k), w = Math.round((left + wide) * k) - X, h = Math.round((topAt + high) * k) - Y
  const beat = (w / s.seconds / bpmOf(s)) * 60, now = Math.round(w / 2), x = (b) => now + (b - s.beat) * beat, mm = high
  const red = Math.max(2.2, Math.min(5, mm * 0.085)) * k, white = red * 0.55, top = red + Math.min(1.2, mm * 0.03) * k, bottom = h - top, seen = w / beat
  ctx.save(); ctx.translate(X, Y); ctx.beginPath(); ctx.rect(0, 0, w, h); ctx.clip()

  // From front to back: the sound, then what lies behind it. So the past can get darker without a dark loop.
  ctx.clearRect(0, 0, w, h)
  const still = s.seconds === ZOOMS[s.zoom], start = Math.floor(s.beat / seen - 0.5) * seen // A drawing three times as wide as the glass is enough for a while.
  const sheet = still && spare(ctx, 'waves', [s.track, start, beat, w, h].join(), w * 3, h, (c) => waves(c, track, start, start + 3 * seen, (b) => (b - start) * beat, beat, h / 2, (bottom - top) / 2))
  sheet ? ctx.drawImage(sheet, Math.round(x(start)), 0) : waves(ctx, track, s.beat - seen / 2 - 1, s.beat + seen / 2 + 1, x, beat, h / 2, (bottom - top) / 2)
  const zone = zoneOf(s), on = !!s.loop, a = zone && x(zone[0]), b = zone && x(zone[1]), fill = (colour, alpha, from, to) => { ctx.fillStyle = colour; ctx.globalAlpha = alpha; ctx.fillRect(from, 0, to - from, h) }
  ctx.globalCompositeOperation = 'source-atop'
  if (zone) fill(C.loop, on ? 0.55 : 0.25, a, b) // In a loop the sound itself turns amber.
  fill(C.ground, 0.32, 0, now)
  ctx.globalCompositeOperation = 'destination-over'
  if (zone) fill(C.loop, on ? 0.2 : 0.1, a, b)
  fill(C.ground, 1, 0, w)
  ctx.globalCompositeOperation = 'source-over'

  const half = Math.max(1, Math.round(0.3 * k)), dark = Math.max(1, Math.round(0.4 * k)), corner = (x1, y1, x2, y2, x3, y3) => { ctx.beginPath(); ctx.moveTo(x1, y1); ctx.lineTo(x2, y2); ctx.lineTo(x3, y3); ctx.fill() }
  if (zone) { // The edges stand outside the loop, so that they take nothing away from it.
    let from = a, to = b
    if (to - from < 3 * k && from < now + half + dark && to > now - half - dark) { from = Math.min(from, now - half - dark); to = Math.max(to, now + half + dark) } // A very short loop would hide behind the line of now.
    const edge = Math.max(2, 0.8 * k), r = Math.min(3 * k, (bottom - top) * 0.16, (to - from) / 2)
    ctx.fillStyle = C.loop; ctx.fillRect(from - edge, 0, edge, h); corner(from, top, from + r, top, from, top + r); corner(from, bottom, from + r, bottom, from, bottom - r)
    if (on) ctx.fillRect(to, 0, edge, h); else for (let y = 0; y < h; y += 3 * k) ctx.fillRect(to, y, edge, 1.6 * k) // The end that Loop out would make: a broken line.
  }
  const cue = x(s.cue), r = Math.min(1.9, mm * 0.08) * k // The cue point hides in a loop, which often starts on it.
  if (!(zone && cue > a - k && cue < b + k)) { ctx.fillStyle = C.cue; corner(cue - r, bottom, cue + r, bottom, cue, bottom - r * 1.5) }

  // White beats, red first beats. From far away the white ones fade out, before they become a grey band.
  const fade = clamp((beat / k - 0.9) / 0.7, 0, 1), thin = Math.max(2, Math.round(0.3 * k)), thick = Math.max(3, Math.round(0.7 * k)), hair = Math.max(1, 0.22 * k)
  for (let n = Math.max(0, Math.ceil(s.beat - seen / 2 - 1)); n <= Math.min(track.beats, s.beat + seen / 2 + 1); n++) {
    const first = n % 4 === 0, at = x(n), tall = first ? red : white, d = first ? thick : thin
    ctx.fillStyle = first ? C.first : C.ink
    if (first && beat * 4 > 9 * k) { ctx.globalAlpha = 0.5; ctx.fillRect(at - hair / 2, red, hair, h - 2 * red) }
    ctx.globalAlpha = first ? 1 : fade; ctx.fillRect(at - d / 2, 0, d, tall); ctx.fillRect(at - d / 2, h - tall, d, tall)
  }
  ctx.globalAlpha = 1
  ctx.fillStyle = C.ground; ctx.fillRect(now - half - dark, 0, 2 * (half + dark), h); ctx.fillStyle = C.head; ctx.fillRect(now - half, 0, 2 * half, h)
  ctx.restore()
}

/** The whole track, small, with the part you have heard darker. */
function whole({ ctx, k }, s, left, topAt, wide, high) {
  const track = trackOf(s), X = Math.round(left * k), Y = Math.round(topAt * k), w = Math.round(wide * k), h = Math.round(high * k), x = (b) => (b / track.beats) * w
  const paint = (c) => {
    for (const [data, colour] of sound(track)) {
      c.fillStyle = colour; c.beginPath(); c.moveTo(0, h)
      for (let i = 0; i < w; i++) { let sum = 0, n = 0; for (let j = Math.floor((i / w) * data.length); j < ((i + 1) / w) * data.length; j += 2) { sum += data[j] ** 2; n++ } c.lineTo(i + 0.5, h - Math.sqrt(sum / Math.max(1, n)) * h * 1.15) }
      c.lineTo(w, h); c.fill()
    }
  }
  ctx.save(); ctx.translate(X, Y)
  const sheet = spare(ctx, 'whole', [s.track, w, h].join(), w, h, paint); sheet ? ctx.drawImage(sheet, 0, 0) : paint(ctx)
  const now = x(s.beat), zone = zoneOf(s)
  ctx.fillStyle = C.ground; ctx.globalAlpha = 0.66; ctx.fillRect(0, 0, now, h); ctx.globalAlpha = 1
  if (zone) { const at = x(zone[0]), d = Math.max(1.4 * k, x(zone[1] - zone[0])); ctx.fillStyle = C.loop; ctx.globalAlpha = s.loop ? 0.55 : 0.3; ctx.fillRect(at, 0, d, h); ctx.globalAlpha = 1; ctx.fillRect(at, 0, d, k); ctx.fillRect(at, h - k, d, k) }
  const cue = x(s.cue)
  if (!(zone && s.cue >= zone[0] - 1 && s.cue <= zone[1])) { ctx.fillStyle = C.cue; ctx.beginPath(); ctx.moveTo(Math.max(0, cue - k), h); ctx.lineTo(cue + k, h); ctx.lineTo(cue, h - 2 * k); ctx.fill() }
  ctx.fillStyle = C.head; ctx.fillRect(now - 0.35 * k, 0, 0.7 * k, h)
  ctx.restore()
}
