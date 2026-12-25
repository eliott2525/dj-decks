'use strict'
// The pieces of the window as HTML, and what hands and keys do with them. A builder can copy both.
const $ = id => document.getElementById(id)
const PATHS = {
  play: 'M6 4l13 7-13 7z', pause: 'M5 4h4v14H5zM13 4h4v14h-4z',
  music: 'M8 16V5l10-2v11M8 16a2.6 2.6 0 1 1-5 0 2.6 2.6 0 0 1 5 0ZM18 14a2.6 2.6 0 1 1-5 0 2.6 2.6 0 0 1 5 0Z',
  plus: 'M11 5v12M5 11h12', close: 'M6 6l10 10M16 6L6 16', tick: 'M4 12l5 5 9-11', down: 'M6 9l5 5 5-5',
  phones: 'M3.5 16v-4a7.5 7.5 0 0 1 15 0v4M3.5 13.5h3v5h-1.5a1.5 1.5 0 0 1-1.5-1.5zM18.5 13.5h-3v5h1.5a1.5 1.5 0 0 0 1.5-1.5z',
  speaker: 'M4 8.5v5h3l5 4v-13l-5 4zM15 8a4.2 4.2 0 0 1 0 6M17.3 5.5a7.7 7.7 0 0 1 0 11',
  lock: 'M5.5 10.5h11v8h-11zM8 10.5v-3a3 3 0 0 1 6 0v3',
  stick: 'M7 9.5h8v8a1.5 1.5 0 0 1-1.5 1.5h-5a1.5 1.5 0 0 1-1.5-1.5zM8.5 9.5v-6h5v6M10.3 6h.1M11.8 6h.1',
  folder: 'M3 6.5a1.5 1.5 0 0 1 1.5-1.5h4l2 2.5h7a1.5 1.5 0 0 1 1.5 1.5v7a1.5 1.5 0 0 1-1.5 1.5h-13a1.5 1.5 0 0 1-1.5-1.5z',
  check: 'M11 3.5v9M11 17v.5',
}
const icon = (name, more = '') => `<svg class="icon ${more}" viewBox="0 0 22 22" aria-hidden="true"><path d="${PATHS[name] ?? ''}"/></svg>`
const yes = value => value ? 'true' : 'false'
const percent = x => (x > 0 ? '+' : x < 0 ? '−' : '') + Math.abs(x * 100).toFixed(2) + '%'
const plural = (n, one) => n.toLocaleString('en') + ' ' + one + (n === 1 ? '' : 's')

/* ---------- shared pieces ---------- */
// A slider that knows its ends: least, most, rest (double click goes there) and one step.
const range = (name, value, { least = 0, most = 1, rest = 0, step = .05, say = 'percent', off = false } = {}) =>
  `role="slider" tabindex="${off ? -1 : 0}" aria-label="${name}" aria-valuemin="${least}" aria-valuemax="${most}" aria-valuenow="${value}" data-rest="${rest}" data-step="${step}" data-say="${say}"${off ? ' aria-disabled="true"' : ''}`
const slide = (name, value, more = {}) => `<div class="slide ${more.kind ?? ''}" ${range(name, value, more)}><i></i></div>`
const knob = (name, deck, value) => `<div class="turn"><svg class="knob" viewBox="0 0 32 32" ${range(`${name}, deck ${deck}`, value, { least: -1, say: name === 'Filter' ? 'filter' : 'band' })}><circle cx="16" cy="16" r="14.5"/><path d="M16 8V3.5"/></svg><small>${name}</small></div>`
const choice = (title, words, on, { off = false, group = 'one' } = {}) => `<button class="choice" role="radio" data-group="${group}" aria-checked="${yes(on)}" tabindex="${on ? 0 : -1}"${off ? ' disabled' : ''}><b class="cut">${title}</b>${words ? `<small>${words}</small>` : ''}${icon('tick', 'small')}</button>`
const line = (name, is) => `<div class="line" role="progressbar" aria-label="${name}" aria-valuemin="0" aria-valuemax="100" aria-valuenow="${Math.round(is * 100)}" style="--is:${is}"></div>`
const job = (words, count, is) => `<div class="job"><span class="cut">${words}</span><small class="cut">${count}</small><button class="quiet" aria-label="Stop ${words.toLowerCase()}">Stop</button>${line(words, is)}</div>`

/* ---------- the top bar ---------- */
const SOUND = { main: .8, phones: .7, blend: 0, listen: 'separate', late: 0, open: '', echo: [false, false], reverb: [false, false], echoAmount: .35, reverbAmount: .3, reverbLength: .5,
  output: 'DJ Sound Card', outputs: [['MacBook Pro Speakers', 2], ['DJ Sound Card', 4], ['Headphones', 2]] }
const HEARS = { room: 'Room only', phones: 'Headphones mix', split: 'Split', separate: 'Room + headphones' }

function topBar(s, view) {
  const on = s.listen !== 'room' && s.output, active = ['echo', 'reverb'].flatMap(e => s[e].map((is, i) => is ? (e === 'echo' ? 'Echo ' : 'Reverb ') + 'AB'[i] : '').filter(Boolean))
  const four = s.outputs.find(o => o[0] === s.output)?.[1] >= 4
  const outputs = `<div role="radiogroup" aria-label="Output">${s.outputs.map(([name, n]) => choice(name, n > 2 ? n + ' channels: room and headphones apart' : '', name === s.output, { group: 'out' })).join('')}</div>`
  const pop = !s.output ? `<div class="pop" role="alertdialog" aria-label="Output lost" style="width:330px">
      <div class="alarm"><div><b>The sound card is gone</b><p>Both decks are paused at their place. Connect it again, or choose another output.</p></div></div>
      ${outputs}</div>`
    : s.asks ? `<div class="pop" role="alertdialog" aria-labelledby="ask" style="width:330px"><h2>Output</h2>${outputs}<hr>
      <div class="alarm"><div><b id="ask">Do only your headphones play this output?</b><p>On speakers, everyone would hear your next song.</p></div>
      <div class="entry"><button class="main">Only my headphones</button><button>Cancel</button></div></div></div>`
    : `<div class="pop" role="dialog" aria-label="Output" style="width:330px"><h2>Output</h2>${outputs}<hr>
      <h2>Your headphones hear</h2><div role="radiogroup" aria-label="Your headphones hear">
      ${choice('Room and headphones apart', four ? 'Room on outputs 1–2, headphones on 3–4' : 'Needs a sound card with 4 channels', s.listen === 'separate', { off: !four, group: 'hear' })}
      ${choice('Room only', 'You hear what everyone hears', s.listen === 'room', { group: 'hear' })}
      ${four ? '' : choice('Headphones mix', 'The decks with the headphones button on. The room is silent', s.listen === 'phones', { group: 'hear' }) + choice('Split', 'Left ear: headphones mix. Right ear: room', s.listen === 'split', { group: 'hear' })}</div><hr>
      <div class="entry"><b>Late blocks</b><span class="far">${s.late}</span></div><p style="margin-top:-10px">Sound that wasn’t ready in time. It should stay at 0.</p></div>`
  const steps = (name, words) => `<span class="set" role="group" aria-label="${name}"><button aria-label="Shorter">−</button><button tabindex="-1" style="pointer-events:none">${words}</button><button aria-label="Longer">+</button></span>`
  const pair = (name, on) => ['A', 'B'].map((d, i) => `<button aria-pressed="${yes(on[i])}" aria-label="${name}, deck ${d}">${d}</button>`).join('')
  const drawer = `<div class="drawer" id="effects" role="group" aria-label="Effects"><b>Echo</b>${pair('Echo', s.echo)}<span>Amount</span>${slide('Echo amount', s.echoAmount, { kind: 'middle' })}${steps('Time of the echo', '½ beat')}
    <span class="split"></span><b>Reverb</b>${pair('Reverb', s.reverb)}<span>Amount</span>${slide('Reverb amount', s.reverbAmount, { kind: 'middle' })}<span>Length</span>${slide('Reverb length', s.reverbLength, { rest: .5 })}
    <button class="bare quiet" data-close="fx" aria-label="Close effects" style="margin-left:auto;box-shadow:none;background:none">${icon('close', 'small')}</button></div>`
  const fx = s.open === 'fx'
  document.body.classList.toggle('more', fx)
  return `<div id="sound">
    <div class="way" title="Main volume">${icon('speaker')}${slide('Main volume', s.main, { rest: 1 })}</div>
    <div class="way" title="Headphones volume">${icon('phones')}${slide('Headphones volume', s.phones, { rest: .8, off: !on })}</div>
    <div class="way" title="In your headphones: the next song, or the room"><small>Next</small>${slide('Headphones: next song or room', s.blend, { kind: 'middle', off: !on })}<small>Room</small></div>
    <button class="opens" data-open="fx" aria-expanded="${yes(fx)}" aria-controls="effects"${active.length && !fx ? ' aria-pressed="true"' : ''}>${active.length && !fx ? active.join(', ') : 'Effects'}</button>
    <span class="spot"><button id="output" class="opens${s.output ? '' : ' lost'}" data-open="out" aria-haspopup="dialog" aria-expanded="${yes(s.open === 'out')}"><span class="cut">${s.output || 'Choose an output'}</span>${icon('down', 'small')}</button>${s.open === 'out' ? pop : ''}</span>
    ${s.late ? `<button id="late" class="quiet" data-open="out" title="Sound that wasn’t ready in time. It should stay at 0.">${s.late} late</button>` : ''}</div>
    <div id="screens" class="seg" role="group" aria-label="Screen">${[['one', 'One deck'], ['two', 'Two decks'], ['music', 'Library']].map(([v, name]) => `<button aria-pressed="${yes(v === view)}">${name}</button>`).join('')}</div>${fx ? drawer : ''}`
}

/* ---------- a deck ---------- */
const DECK = { song: null, at: 0, playing: false, tempo: 0, lock: true, quantize: true, loop: 0, held: '', open: '', ear: false, gain: 0, high: 0, mid: 0, low: 0, filter: 0, volume: .8, level: 0, hot: false }

function deckParts(d, i) {
  const L = 'AB'[i], ab = 'ab'[i], s = d.song, no = s ? '' : ' disabled'
  const bpm = s?.bpm && s.bpm * (1 + d.tempo), wide = Math.abs(d.tempo) > .1 ? .16 : .1
  const tempo = `<div class="pop" role="dialog" aria-label="Tempo, deck ${L}"><div class="entry"><h2>Tempo</h2><span class="far" data-shows="tempo">${percent(d.tempo) || '0.00%'}</span></div>
    ${slide(`Tempo, deck ${L}`, d.tempo, { kind: 'middle', least: -wide, most: wide, step: .001, say: 'tempo' })}
    <div class="entry" style="margin-top:-8px"><small>−${wide * 100}%</small><small class="far">+${wide * 100}%</small></div>
    <div class="entry"><button data-do="rest">Original, ${s?.bpm?.toFixed(1)}</button><small class="far">⌥ for small steps</small></div></div>`
  const mend = `<div class="pop mend" role="dialog" aria-label="Beat lines, deck ${L}">
    <div class="entry"><div class="grow">Quantize<p style="font-weight:400">Cue and loops land on the beat lines</p></div><button class="switch" role="switch" aria-label="Quantize, deck ${L}" aria-checked="${yes(d.quantize)}"></button></div><hr>
    <h2>Do the lines miss the kicks?</h2><p>Move the song until the first beat of a bar is under the blue line.</p>
    <div class="entry"><button class="main">First beat is here</button></div>
    <div class="entry"><span class="grow">Lines</span><span class="set" role="group" aria-label="Move the lines"><button aria-label="One beat earlier">◂ beat</button><button aria-label="One millisecond earlier">◂ ms</button><button aria-label="One millisecond later">ms ▸</button><button aria-label="One beat later">beat ▸</button></span></div>
    <div class="entry"><label class="grow" for="bpm${L}">BPM</label><input id="bpm${L}" inputmode="decimal" value="${s?.bpm?.toFixed(2) ?? ''}"><span class="set"><button aria-label="Half the BPM">½</button><button aria-label="Double the BPM">×2</button></span></div><hr>
    <div class="entry"><small class="grow" style="font-weight:400">${d.mended ? 'Corrected by you' : 'Found by Decks'}</small><button class="quiet"${d.mended ? '' : ' disabled'}>Back to what Decks found</button></div></div>`
  const grid = s && s.bpm
  return `<div class="back ${ab}${d.over ? ' over' : ''}"></div>
  <div class="hands ${ab}"><button class="round cue" aria-label="Cue, deck ${L}"${no}>CUE</button><button class="round play" aria-label="${d.playing ? 'Pause' : 'Play'}, deck ${L}" aria-pressed="${yes(d.playing)}"${no}>${icon(d.playing ? 'pause' : 'play')}</button></div>
  <div class="art cover ${ab}"${s && s.cover !== '' ? ` style='background-image:${covers[s.id]}'` : ''}></div>
  <div class="name ${ab}"><b class="cut"${s ? ` title="${s.title}"` : ''}>${s ? s.title : 'Drop a song here'}</b><span class="cut">${s ? s.artist : `or press ${L} next to a song`}</span></div>
  <div class="tools ${ab}">${s ? `<span class="set" role="group" aria-label="Jump, deck ${L}"><button aria-label="4 beats back"${grid ? '' : ' disabled'}>◂ 4</button><button aria-label="4 beats on"${grid ? '' : ' disabled'}>4 ▸</button></span>
    <span class="set" role="group" aria-label="Loop, deck ${L}"><button aria-label="Half the loop"${grid ? '' : ' disabled'}>½</button><button class="loop" aria-pressed="${yes(d.loop)}"${grid ? '' : ' disabled'}>Loop ${d.loop || 4}</button><button aria-label="Double the loop"${grid ? '' : ' disabled'}>×2</button></span>
    <span class="set" role="group" aria-label="Tempo, deck ${L}"><button class="hold${d.held === '-' ? ' held' : ''}" aria-label="Slower while held" title="Hold: a little slower">−</button><button${grid ? '' : ' disabled'}>Match<span class="wide"> tempo</span></button><button class="hold${d.held === '+' ? ' held' : ''}" aria-label="Faster while held" title="Hold: a little faster">+</button></span>
    <button class="opens" data-open="grid${i}" aria-haspopup="dialog" aria-expanded="${yes(d.open === 'grid')}">Grid</button>` : ''}</div>
  <div class="facts ${ab}">${s ? `<button class="fact bpm" data-open="tempo${i}" aria-haspopup="dialog" aria-expanded="${yes(d.open === 'tempo')}" aria-label="Tempo, deck ${L}: ${bpm ? bpm.toFixed(1) + ' BPM' : 'no beats'}"><b>${bpm ? bpm.toFixed(1) : '–'}</b><small>${d.tempo ? percent(d.tempo) : 'BPM'}</small></button>${d.open === 'tempo' ? tempo : ''}${d.open === 'grid' ? mend : ''}
    <button class="fact key" aria-pressed="${yes(d.lock)}" aria-label="Key lock, deck ${L}" title="Keep the key when the tempo changes"><b>${s.key ?? '–'}</b><small>${d.lock ? icon('lock', 'small') : ''}key</small></button>
    <div class="time"><b>−${clock((s.seconds - d.at) / (1 + d.tempo))}</b><small>${clock(d.at)}</small></div>` : ''}</div>
  <div class="whole ${ab}"><canvas></canvas>${s ? `<i style="width:${d.at / s.seconds * 100}%"></i><u style="left:${d.at / s.seconds * 100}%"></u>` : ''}</div>
  <div class="big ${ab}${s ? '' : ' none'}"><canvas></canvas>${s?.note || !s ? `<p>${s?.note ?? ''}</p>` : ''}</div>
  <div class="chan ${ab}"><svg class="knob letter" viewBox="0 0 32 32" ${range(`Gain, deck ${L}`, d.gain, { least: -1, say: 'band' })}><title>Gain: how loud the song comes in</title><circle cx="16" cy="16" r="14.5"/><path d="M16 5V2.5"/><text x="16" y="20.5">${L}</text></svg>${['High', 'Mid', 'Low', 'Filter'].map(name => knob(name, L, d[name.toLowerCase()])).join('')}
    <div class="ride"><div class="fader" ${range(`Volume, deck ${L}`, d.volume, { rest: d.volume })} aria-orientation="vertical"><i></i></div><span class="level${d.hot ? ' hot' : ''}" style="--is:${d.playing ? d.level : 0}"></span></div>
    <button class="bare ear" aria-pressed="${yes(d.ear)}" aria-label="Deck ${L} in the headphones" title="Hear deck ${L} in the headphones">${icon('phones')}</button></div>`
}

function drawBig(canvas, d, i, view) {
  const [g, w, h, scale] = fit(canvas), s = d.song
  if (!s?.low) return
  const span = 7.6 * (1 + d.tempo), start = d.at - span / 2, X = t => (t - start) / span * w, way = view === 'one' ? 0 : i ? -1 : 1
  if (d.loop) { const from = s.first + Math.floor((d.at - s.first) / s.beat / 4) * 4 * s.beat; g.fillStyle = '#3d7bff66'; g.fillRect(X(from), 0, X(from + d.loop * s.beat) - X(from), h) }
  const beats = s.bpm ? [Math.max(0, Math.ceil((start - s.first) / s.beat)), Math.min(s.parts.length * 4, (start + span - s.first) / s.beat)] : [1, 0]
  const bar = (n, color) => { g.fillStyle = color; g.fillRect(Math.round(X(s.first + n * s.beat)), 0, scale, h) }
  for (let n = beats[0]; n <= beats[1]; n++) if (n % 4) bar(n, '#ffffff38')
  wave(g, s, start, span, w, h, way)
  for (let n = Math.ceil(beats[0] / 4) * 4; n <= beats[1]; n += 4) {
    const x = Math.round(X(s.first + n * s.beat)), big = 5 * scale
    bar(n, '#ffffff80'); g.fillStyle = '#ffffffc0'
    for (const [y, to] of [[0, 1], [h, -1]]) { g.beginPath(); g.moveTo(x - big, y); g.lineTo(x + big, y); g.lineTo(x, y + to * big * 1.5); g.fill() }
  }
  g.fillStyle = ink(canvas, 'head'); g.fillRect(Math.round(w / 2 - scale), 0, 2 * scale, h)
}

/* ---------- hands and keys ---------- */
const SAY = {
  percent: x => Math.round(x * 100) + '%', tempo: x => percent(x) || '0.00%',
  band: x => x <= -1 ? 'Off' : x ? percent(x).replace('.00', '') : 'Middle',
  filter: x => x ? Math.round(Math.abs(x) * 100) + '% ' + (x < 0 ? 'less treble' : 'less bass') : 'Off',
}
const num = (el, name) => +el.getAttribute('aria-value' + name)
function put(el, value) {
  const least = num(el, 'min'), most = num(el, 'max'), x = clamp(value, least, most)
  el.setAttribute('aria-valuenow', +x.toFixed(4))
  el.setAttribute('aria-valuetext', SAY[el.dataset.say](+x.toFixed(4)))
  if (!el.matches('.knob')) return void el.style.setProperty('--is', (x - least) / (most - least))
  el.style.setProperty('--turn', x)
  el.classList.toggle('on', el.dataset.say === 'filter' ? !!x : x <= -1 && !el.matches('.letter'))
}
function handSlider(el) {
  put(el, num(el, 'now'))
  if (el.getAttribute('aria-disabled')) return
  const flat = el.matches('.slide'), least = num(el, 'min'), wide = num(el, 'max') - least, thumb = flat ? 13 : 16
  let last = null
  el.onpointerdown = event => { if (event.button) return; el.setPointerCapture(event.pointerId); last = event; if (!el.matches('.knob')) el.onpointermove(event) }
  el.onpointermove = event => {
    if (!last) return
    const box = el.getBoundingClientRect()
    if (el.matches('.knob')) put(el, num(el, 'now') + (last.clientY - event.clientY) / 130 * wide)
    else put(el, least + wide * (flat ? (event.clientX - box.left - thumb / 2) / (box.width - thumb) : 1 - (event.clientY - box.top - thumb / 2) / (box.height - thumb)))
    last = event
  }
  el.onpointerup = el.onpointercancel = () => { last = null }
  el.ondblclick = () => put(el, +el.dataset.rest)
  el.onkeydown = event => {
    const way = { ArrowUp: 1, ArrowRight: 1, ArrowDown: -1, ArrowLeft: -1 }[event.key], end = { Home: num(el, 'min'), End: num(el, 'max'), Backspace: +el.dataset.rest }[event.key]
    if (!way && end === undefined) return
    event.preventDefault(); event.stopPropagation()
    put(el, way ? num(el, 'now') + way * el.dataset.step * (event.altKey ? .1 : 1) : end)
  }
}
function hands(root) {
  for (const el of root.querySelectorAll('[role=slider]')) handSlider(el)
  for (const el of root.querySelectorAll('.hold')) {
    const hold = on => el.classList.toggle('held', on), key = event => event.key === ' ' || event.key === 'Enter'
    el.onpointerdown = () => hold(true); el.onpointerup = el.onpointerleave = el.onblur = () => hold(false)
    el.onkeydown = event => { if (key(event)) { event.preventDefault(); hold(true) } }; el.onkeyup = event => { if (key(event)) hold(false) }
  }
  for (const el of root.querySelectorAll('[role=switch]')) el.onclick = () => el.setAttribute('aria-checked', yes(el.getAttribute('aria-checked') !== 'true'))
  // In a group of choices, Tab goes to the chosen one, and the arrows go on from there.
  for (const group of root.querySelectorAll('[role=radiogroup]')) {
    const all = () => [...group.querySelectorAll('[role=radio]:not(:disabled)')]
    const choose = el => { for (const other of all()) { other.setAttribute('aria-checked', yes(other === el)); other.tabIndex = other === el ? 0 : -1 } el.focus() }
    if (!group.querySelector('[tabindex="0"]') && all()[0]) all()[0].tabIndex = 0
    group.onclick = event => { const el = event.target.closest('[role=radio]:not(:disabled)'); if (el) choose(el) }
    group.onkeydown = event => { const way = { ArrowDown: 1, ArrowUp: -1 }[event.key]; if (!way) return; event.preventDefault(); const list = all(); choose(list[(list.indexOf(document.activeElement) + way + list.length) % list.length]) }
  }
}
