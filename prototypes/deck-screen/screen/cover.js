// Covers and details of a track. The covers are drawn by chance, like the names: each label has its own kind of drawing.
import { dice, fitsKey } from '../core/library.js'
import { put } from '../core/list.js'
import { clock } from '../core/player.js'
import { el } from '../core/stage.js'
import { $, T } from './parts.js'

const PAIRS = [['#e8e1d3', '#1c1b19', '#e4572e'], ['#10243e', '#f3d34a', '#e9eef2'], ['#d8443a', '#f6efe2', '#161616'], ['#1f3b32', '#c9e4c5', '#f2a65a'], ['#f1b8c4', '#2a1a3e', '#f7f3ee'], ['#2b2b2e', '#a7b0b8', '#e8ff52'], ['#f0c33c', '#20180a', '#d9482b'], ['#c4d7e6', '#1b2f49', '#ef6f4c'], ['#3b1f4a', '#ef7fb0', '#f6e6c9'], ['#e9ecee', '#2f5fd0', '#101214']]

/** Draws the cover of a track on a square canvas. */
export function cover(canvas, t) {
  const dpr = window.devicePixelRatio || 1, n = Math.round(canvas.clientWidth * dpr)
  if (!n) return
  canvas.width = canvas.height = n
  const g = canvas.getContext('2d'), r = dice(t.id * 101 + 9), [ground, one, two] = PAIRS[Math.floor(r() * PAIRS.length)], kind = t.label.length * 7 + t.label.charCodeAt(0)
  g.scale(n, n); g.fillStyle = ground; g.fillRect(0, 0, 1, 1)
  const disc = (x, y, s, c) => { g.fillStyle = c; g.beginPath(); g.arc(x, y, s, 0, 7); g.fill() }
  switch (kind % 6) {
    case 0: { const x = .3 + r() * .4, y = .3 + r() * .4; for (let i = 6; i > 0; i--) disc(x, y, i * .1, i % 2 ? one : ground); disc(x, y, .05, two); break }
    case 1: { const lines = 5 + Math.floor(r() * 6); for (let i = 0; i < lines; i++) { g.fillStyle = i % 3 === 1 ? two : one; g.fillRect(.1 + r() * .3, .17 + i * .75 / lines, .2 + r() * .4, .42 / lines) } break }
    case 2: { disc(.5, .5, .36, one); g.fillStyle = ground; g.save(); g.translate(.5, .5); g.rotate(r() * 3); g.fillRect(-.5, -.04, 1, .08); g.fillRect(-.5, .1, 1, .03); g.restore(); disc(.5 + (r() - .5) * .3, .5, .08, two); break }
    case 3: { for (let y = 0; y < 5; y++) for (let x = 0; x < 5; x++) { const p = r(); if (p < .72) disc(.18 + x * .16, .18 + y * .16, .03 + p * .06, p < .1 ? two : one) } break }
    case 4: { g.fillStyle = one; g.beginPath(); g.moveTo(0, 1); for (let x = 0; x <= 1.001; x += .05) g.lineTo(x, .55 + Math.sin(x * 5 + r() * .5) * .16); g.lineTo(1, 1); g.fill(); disc(.25 + r() * .5, .28, .13, two); break }
    default: { const s = .5 + r() * .2; g.fillStyle = one; g.beginPath(); g.moveTo(.12, .88); g.lineTo(.12 + s, .88); g.lineTo(.12, .88 - s); g.fill(); g.fillStyle = two; g.fillRect(.6, .12, .28, .28) }
  }
  // As a real one: letters too small to read in a list.
  g.fillStyle = kind % 6 === 4 ? ground : one; g.font = '700 .07px sans-serif'; g.textBaseline = 'top'
  if (kind % 6 !== 3) g.fillText(t.label.toUpperCase(), .06, .05)
}

const TODAY = Date.UTC(2026, 11, 24)
const day = (t) => new Date(TODAY - t.days * 864e5).toLocaleDateString('en-GB', { day: 'numeric', month: 'short', year: 'numeric', timeZone: 'UTC' })

/** Everything about one track: the panel next to a list, and the one over the waveform. `under` comes last, for a key. */
export function card(under) {
  const picture = el('canvas', { className: 'picture' }), title = T('title'), artist = T('artist'), bpm = T('value'), key = T('value')
  const rows = Object.fromEntries(['Length', 'Genre', 'Label', 'Added'].map((name) => [name, T('fact')]))
  const root = $('card', picture, $('numbers', $('number', T('name', 'BPM'), bpm), $('number', T('name', 'Key'), key)), $('names', title, artist),
    $('facts', Object.entries(rows).map(([name, e]) => $('line', T('name', name), e))), under ?? null)
  let looks = ''
  return {
    root,
    /** `other`: the track of the master. A key that goes well with it is green. */
    show(t, other) {
      const wide = picture.clientWidth, next = [t.id, wide].join()
      if (looks !== next) { looks = next; cover(picture, t) }
      put(title, t.full); put(artist, t.artist); put(bpm, t.bpm.toFixed(1)); put(key, t.key)
      key.classList.toggle('fits', Boolean(other && other.id !== t.id && fitsKey(t, other)))
      put(rows.Length, clock(t.seconds)); put(rows.Genre, t.genre); put(rows.Label, t.label); put(rows.Added, day(t))
    },
  }
}
