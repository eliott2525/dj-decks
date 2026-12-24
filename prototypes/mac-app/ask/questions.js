// The questions about one track. A question knows its picture and its answers. It never changes the store before you answer.
//   { id, kind, title, why, place, answers: [{ label, note, paint(c, w, h), line, beat, per, loop, act }] }
import { app } from '../core/store.js'
import { WHY, bpmOf, keyName, keyOf, likelyKeys, time } from '../core/library.js'
import { barLength, countAt, nearestOne, nudge, setOne, setOneFrom, setTempo } from '../core/grid.js'
import { places } from '../core/music.js'
import { piece, wheel } from './pictures.js'

const late = (t, g = t.grid) => g.ms * t.bpm / 60000
/** The first beat closest to a place. When two are equally far, the earlier one: so one of the four answers always lies exactly on the place. */
const nearest = (g, beat) => { const n = nearestOne(g, beat), bar = barLength(g); return n - beat >= bar / 2 ? n - bar : n }
/** The number that most changes of the sound fall on (1 to 4), or null when they don't agree. */
function agree(t, list) {
  const v = [0, 0, 0, 0, 0]; let sum = 0
  for (const c of list) { const n = c.big ? 2 : 1; v[countAt(t.grid, c.beat)] += n; sum += n }
  const top = v.indexOf(Math.max(...v))
  return sum && v[top] > sum * .6 ? top : null
}
/** Does the first beat move after the break? Then the changes before and after it fall on different beats of the bar. */
export function moves(t) {
  const middle = places(t)[1].beat, a = agree(t, t.changes.filter((c) => c.beat < middle)), b = agree(t, t.changes.filter((c) => c.beat >= middle))
  return a !== null && b !== null && a !== b
}
const said = (t, place) => `${t.changes.find((c) => c.beat === place)?.what ?? 'This place'}, at ${time(place * 60 / t.bpm)}`

/** Where does the bar start? Four loops of the same place. `fromHere`: only from this place on. */
export function bar(t, place = null, fromHere = false) {
  const [start, middle] = places(t), at = place ?? (moves(t) ? start.beat : middle.beat), g = t.grid, base = nearest(g, at), step = 1 / g.tempo, shift = late(t)
  return {
    id: t.id, kind: 'bar', place: at, where: said(t, at), fromHere,
    title: fromHere ? 'And after the break?' : 'Where does the bar start?',
    why: fromHere ? 'There, the new sounds fall on another beat. The right picture starts with the new sound.' : t.why && t.why !== 'lines' && t.why !== 'tempo' && !t.checked ? `${WHY[t.why]}. The right picture starts with the new sound.` : 'The right picture starts with the new sound.',
    // After an answer for the start, the same question for the part after the break. Only when the music asks for it.
    then: () => (!fromHere && at < middle.beat && moves(t) ? bar(t, middle.beat, true) : null),
    answers: [[0, 'As it is now'], [1, 'One beat later'], [2, 'Two beats later'], [-1, 'One beat earlier']].map(([d, label]) => {
      const one = base + d * step, grid = d === 0 && !fromHere ? g : fromHere ? setOneFrom(g, one) : setOne(g, one)
      return { label, beat: one + shift, per: 30, line: (w) => w - 240, loop: 8, paint: (c, w, h) => piece(c, t, grid, { beat: one + shift, w, h, per: 30, line: w - 240 }), act: () => (d ? app.setOne(t.id, one, { fromHere }) : app.confirm(t.id)) }
    }),
  }
}

/** Which line is on the kick? One kick, very close. */
export function kick(t) {
  const g = t.grid, known = !t.mine && Math.abs(g.ms) >= 5, ms = known ? [0, -g.ms / 2, -g.ms, -g.ms * 1.5].map(Math.round) : [0, -12, 12, 24], from = t.parts[0].from
  // In the first bars there is only the kick: nothing hides where it starts.
  const at = nearest(g, t.mine ? places(t)[1].beat : from + 8), ear = 60000 / t.bpm
  return {
    id: t.id, kind: 'kick', place: at, where: `One kick, at ${time(at * 60 / t.bpm)}`, title: 'Which line is on the kick?', why: t.why === 'lines' && !t.checked ? `${WHY.lines}. The right picture starts with the kick.` : 'The right picture starts with the kick.',
    // In your own track nothing has measured the kick. So it asks again from the new place, until you keep it as it is.
    then: (i) => (t.mine && i ? kick(t) : null),
    answers: ms.map((d) => {
      const grid = nudge(g, d), beat = at + late(t, grid), per = ear * 2 // 2 pixels for one thousandth of a second
      return { label: d ? `${Math.abs(d)} ms ${d < 0 ? 'earlier' : 'later'}` : 'As it is now', beat, per, line: () => 135, loop: 1, paint: (c, w, h) => piece(c, t, grid, { beat, w, h, per, line: 135, step: 1 }), act: () => (d ? app.nudge(t.id, d) : app.confirm(t.id)) }
    }),
  }
}

/** How fast is it? The same piece, with half or twice as many lines. */
export function speed(t) {
  const g = t.grid, other = g.tempo === 1 ? (t.bpm >= 150 ? .5 : 2) : 1, at = nearest(g, places(t)[1].beat)
  return {
    id: t.id, kind: 'speed', place: at, where: said(t, places(t)[1].beat), title: 'How fast is it?', why: t.why === 'tempo' && !t.checked ? `${WHY.tempo}. Each kick needs one line.` : 'Each kick needs one line.',
    then: () => null,
    answers: [g.tempo, other].map((tempo, i) => {
      const grid = setTempo(g, tempo), beat = at + late(t)
      return { label: `${Math.round(t.bpm * tempo * 10) / 10} BPM`, note: `${i ? '' : 'As it is now. '}${{ .5: 'A line on each second kick.', 1: 'A line on each kick.', 2: 'Two lines for each kick.' }[tempo]}`, beat, per: 60, line: () => 180, loop: 8, paint: (c, w, h) => piece(c, t, grid, { beat, w, h, per: 60, line: 180 }), act: () => (i ? app.setTempo(t.id, tempo) : app.confirm(t.id)) }
    }),
  }
}

/** Which key is it? The program's answer, then the three that it mixes up most often. */
export function tone(t) {
  return {
    id: t.id, kind: 'tone', title: 'Which key is it?', where: '', why: 'Grey: the keys that go with it.', then: () => null,
    answers: likelyKeys(t.key.heard).map((k, i) => ({ label: `${k}, ${keyName(k)}`, note: k === keyOf(t) ? 'As it is now' : i ? '' : 'The first result', paint: (c, w, h) => wheel(c, k, w, h, keyName(k)), act: () => app.setKey(t.id, k) })),
  }
}

/** The question that a track needs. */
export const about = (t) => (t.why === 'lines' && !t.checked ? kick(t) : t.why === 'tempo' && !t.checked ? speed(t) : bar(t))
/** The same kinds of questions follow each other: that is faster to answer. */
export const order = (t) => ({ lines: 1, tempo: 2 })[t.why] ?? 0
export const minutes = (n) => { const s = n * 4; return s < 40 ? 'Less than a minute.' : s < 90 ? 'About 1 minute.' : `About ${Math.round(s / 60)} minutes.` }
/** Nothing looks for the key of your own file. So it has none, until you choose one. */
export const shownKey = (t) => (t.mine && !t.key.yours ? '' : keyOf(t))
export const names = (t) => ({ bold: t.name, rest: `${t.artist}, ${bpmOf(t)} BPM` })
