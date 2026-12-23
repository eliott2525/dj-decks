// A simple stand-in for the picture on the screen. The real screens are designed by another team: this one only
// shows how large things are and which colours and type belong to the direction.
// It draws on any 2D canvas, in the browser or in a script. `look`: back, text, soft, wave, played, bar, loop, font.

const random = (n) => { const s = Math.sin(n * 127.1 + 311.7) * 43758.5453; return s - Math.floor(s) }

/** Height of the drawn sound at a beat position, 0 to 1. A kick on every beat, quieter in the break. */
function sound(beat) {
  const bar = Math.floor(beat / 4), into = beat - Math.floor(beat), calm = bar % 16 > 11 ? 0.35 : 1
  const kick = Math.exp(-into * 5.5) * calm, hat = Math.exp(-Math.abs(into - 0.5) * 14) * 0.4
  return Math.min(1, kick * 0.95 + hat * (0.6 + 0.4 * random(bar)) + 0.12 * random(Math.floor(beat * 24)))
}

export function drawStandIn(ctx, w, h, look, state = {}) {
  const { beat = 65.35, playing = true, loop = [64, 68], tempo = 126.4, title = 'Night Bus', artist = 'Test track', key = '8A' } = state
  const u = Math.min(w / 100, h / 58), wide = w / h > 2.2, pad = 3.2 * u
  const font = (size, weight = 500) => { ctx.font = `${weight} ${size * u}px "${look.font}", sans-serif` }
  const write = (s, x, y, color, align = 'left') => { ctx.fillStyle = color; ctx.textAlign = align; ctx.fillText(s, x, y) }
  ctx.fillStyle = look.back; ctx.fillRect(0, 0, w, h)
  ctx.textBaseline = 'alphabetic'

  const top = wide ? h * 0.24 : h * 0.2, bottom = h * (wide ? 0.8 : 0.76)
  font(4.4, 600); write(title, pad, top * 0.55, look.text)
  font(2.8); write(artist, pad, top * 0.55 + 4 * u, look.soft)
  font(6.2, 600); write(tempo.toFixed(1), w - pad, top * 0.68, look.text, 'right')
  font(2.8); write(key, w - pad - 21 * u, top * 0.68, look.soft, 'right')

  // The sound around the playhead: 8 beats back, 16 ahead.
  const mid = (top + bottom) / 2, half = (bottom - top) / 2 - 1.5 * u, across = 16, X = (b) => w * 0.36 + ((b - beat) / across) * w
  if (loop) { ctx.fillStyle = `${look.loop}38`; ctx.fillRect(X(loop[0]), top, X(loop[1]) - X(loop[0]), bottom - top) }
  const step = Math.max(2, 0.62 * u)
  for (let x = 0; x < w; x += step) {
    const b = beat + ((x - w * 0.36) / w) * across, v = sound(b) * half
    ctx.fillStyle = b < beat ? look.played : loop && b > loop[0] && b < loop[1] ? look.loop : look.wave
    ctx.fillRect(x, mid - v, step * 0.62, v * 2)
  }
  for (let b = Math.ceil(beat - 7); b < beat + 12; b++) {
    const first = ((b % 4) + 4) % 4 === 0
    ctx.fillStyle = first ? look.bar : `${look.text}55`
    ctx.fillRect(X(b) - (first ? 0.22 : 0.1) * u, top, (first ? 0.44 : 0.2) * u, first ? bottom - top : 2.2 * u)
    if (!first) ctx.fillRect(X(b) - 0.1 * u, bottom - 2.2 * u, 0.2 * u, 2.2 * u)
  }
  if (loop) for (const b of loop) { ctx.fillStyle = look.loop; ctx.fillRect(X(b) - 0.3 * u, top, 0.6 * u, bottom - top) }
  ctx.fillStyle = look.text; ctx.fillRect(w * 0.36 - 0.35 * u, top - 1.4 * u, 0.7 * u, bottom - top + 2.8 * u)

  // The whole track, small.
  const y = h - pad - 3.4 * u, total = 240
  for (let x = pad; x < w - pad; x += step) {
    const t = (x - pad) / (w - 2 * pad), calm = Math.floor((t * total) / 16) % 4 === 3 ? 0.35 : 1, v = (0.35 + 0.65 * random(Math.floor(t * 170))) * calm * 2.6 * u
    ctx.fillStyle = t * total < beat ? look.played : look.wave
    ctx.fillRect(x, y + 1 * u - v / 2, step * 0.6, v)
  }
  ctx.fillStyle = look.bar; ctx.fillRect(pad + (beat / total) * (w - 2 * pad), y - 1.6 * u, 0.5 * u, 5.2 * u)
  const s = (beat * 60) / tempo, time = `${Math.floor(s / 60)}:${String(Math.floor(s % 60)).padStart(2, '0')}`
  font(3); write(time, pad, y - 2.6 * u, look.text); if (loop) write(`Loop ${loop[1] - loop[0]}`, w / 2, y - 2.6 * u, look.loop, 'center'); write(playing ? 'Playing' : 'Waiting', w - pad, y - 2.6 * u, look.soft, 'right')
}

/** The same picture for a round screen. */
export function drawRound(ctx, d, look, state = {}) {
  const { beat = 65.35, tempo = 126.4 } = state, r = d / 2
  ctx.fillStyle = look.back; ctx.fillRect(0, 0, d, d)
  ctx.save(); ctx.translate(r, r)
  for (let i = 0; i < 180; i++) {
    const a = (i / 180) * Math.PI * 2 - Math.PI / 2, v = 0.06 + 0.1 * sound((i / 180) * 64), done = i / 180 < (beat % 64) / 64
    ctx.strokeStyle = done ? look.played : look.wave; ctx.lineWidth = d * 0.006
    ctx.beginPath(); ctx.moveTo(Math.cos(a) * r * 0.94, Math.sin(a) * r * 0.94); ctx.lineTo(Math.cos(a) * r * (0.94 - v), Math.sin(a) * r * (0.94 - v)); ctx.stroke()
  }
  ctx.fillStyle = look.text; ctx.textAlign = 'center'; ctx.textBaseline = 'middle'
  ctx.font = `600 ${d * 0.17}px "${look.font}", sans-serif`; ctx.fillText(tempo.toFixed(1), 0, 0)
  ctx.restore()
}

/** What each player shows when the model appears. */
export const starting = (box) => (box === 'B'
  ? { beat: 32.4, playing: false, loop: null, tempo: 127, title: 'Second Floor', artist: 'Test track', key: '9A' }
  : { beat: 65.35, playing: false, loop: [64, 68], tempo: 126.4, title: 'Night Bus', artist: 'Test track', key: '8A' })
