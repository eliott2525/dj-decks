'use strict'
// The window in each of its states. #name in the address opens one. Everything here is invented.
const at = (id, bar) => songs[id].first + bar * 4 * songs[id].beat
const A = { ...DECK, song: songs[2], at: at(2, 33.25), playing: true, level: .74 }
const B = { ...DECK, song: songs[8], at: at(8, 17), volume: 0, ear: true, level: .66 }
const LISTS = [['Friday at the Cellar', [2, 9, 0, 10, 3, 7], 24], ['Warm-up', [6, 4, 1, 5], 40], ['Closing', [8, 5, 6, 1], 12]]
const rows = () => songs.map(song => ({ song }))
const LONG = 'Second Distant Garden of the Northern Harbour Weather Machine (Copper Assembly’s Twelve Minute Sunrise Remix)'
const odd = (id, more) => ({ ...songs[id], ...more })
// The awkward ones: being prepared, without beats, without key, to check, a missing file, a very long name.
const NEW = odd(9, { bpm: null, key: null, low: null, cover: '', note: 'Preparing. You can play it already.' })
const ODD = [
  { song: songs[2] },
  { song: NEW, waits: 'Preparing…' },
  { song: odd(7, { bpm: null, key: null, low: null }), waits: 'Waiting' },
  { song: odd(5, { bpm: null }), note: 'No beats' },
  { song: odd(4, { key: null }) },
  { song: odd(6, {}), note: 'Check first beat', issue: 'first' },
  { song: odd(1, {}), note: 'Check key', issue: 'key' },
  { song: odd(3, {}), gone: true, note: 'File is missing' },
  { song: odd(10, { title: LONG, artist: 'Čeněk & the Long Road Home Orchestra, Paloma Reyes, Runa Varga' }) },
]
const CHECK = [ODD[5], ODD[6], { song: odd(11, {}), note: 'Check first beat', issue: 'first' }, { song: odd(0, {}), note: 'Check grid', issue: 'first' }]
const empty = { ...DECK, volume: .8 }
const list = ids => ids.map(id => ({ song: songs[id] }))
const NOW = { feet: { out: ['12 of 48 songs', .25] } }

// view, sound (what differs from SOUND), decks, feet (work at the bottom of the sidebar), open (the playlist), music (what is under the decks)
const SCENES = {
  mixing: { name: '1 · The strips: B in the headphones, A plays', decks: [{ ...A, filter: 0 }, { ...B, playing: true, low: -1 }] },
  strips: { name: '1 · The strips: filter on, too loud', decks: [{ ...A, filter: .45, low: -.4, volume: .55, level: .5 }, { ...B, playing: true, gain: -.25, high: .2, ear: false, volume: .8, level: .97, hot: true }] },
  one: { name: '1 · One deck', view: 'one', decks: [{ ...A }, { ...B }] },
  library: { name: '1 · Library', view: 'music', decks: [{ ...A }, { ...B }] },
  output: { name: '2 · Output and headphones, open', sound: { open: 'out' } },
  outputSmall: { name: '2 · Output with 2 channels', sound: { open: 'out', output: 'MacBook Pro Speakers', listen: 'room', late: 12 } },
  effects: { name: '2 · Effects, open', sound: { open: 'fx', echo: [true, false] }, decks: [{ ...A, volume: .5 }, { ...B, playing: true, volume: .8 }] },
  effectsClosed: { name: '2 · Effects closed, echo still on', sound: { echo: [true, false], blend: .5 } },
  sure: { name: '3 · Do only your headphones play this output?', sound: { open: 'out', output: 'Headphones', listen: 'room', asks: true } },
  lost: { name: '3 · The output is gone', sound: { open: 'out', output: '', outputs: [['MacBook Pro Speakers', 2], ['Headphones', 2]] }, decks: [{ ...A, playing: false, level: 0 }, { ...B, level: 0 }] },
  tempo: { name: '4 · Tempo slider of A, key lock off on B', decks: [{ ...A, tempo: -.0156, open: 'tempo' }, { ...B, lock: false }] },
  tempoB: { name: '4 · Tempo slider of B, held faster', decks: [{ ...A }, { ...B, playing: true, tempo: .0159, open: 'tempo', held: '+' }] },
  grid: { name: '4 · Quantize and the beat lines', decks: [{ ...A, playing: false, open: 'grid' }, { ...B }] },
  loop: { name: '4 · A loop, and the beat lines of B', decks: [{ ...A, loop: 4 }, { ...B, open: 'grid', quantize: false, mended: true }] },
  feet: { name: '5 · Preparing and copying', feet: { in: ['214 of 1,280', 214 / 1280], out: ['12 of 48 songs', .25] } },
  first: { name: '6 · The first start', total: 0, all: 0, lists: [], rows: [], decks: [{ ...empty }, { ...empty }], sound: { output: 'MacBook Pro Speakers', listen: 'room' } },
  firstSongs: { name: '6 · The first songs are being prepared', total: 1280, lists: [], rows: [...list([0, 1, 2]), ...ODD.slice(1, 3), ...[3, 4, 6, 8].map(id => ({ song: odd(id, { bpm: null, key: null, low: null }), waits: 'Waiting' }))], decks: [{ ...empty }, { ...empty }], feet: { in: ['4 of 1,280', 4 / 1280] } },
  noSong: { name: '6 · A deck without a song', decks: [{ ...A }, { ...empty }] },
  odd: { name: '6 · Awkward songs, B is still being prepared', rows: [0, 1, 3, 7, 4, 6, 5, 2, 8].map(n => ODD[n]), chosen: 1, check: 4, decks: [{ ...A }, { ...B, song: NEW, at: 12, ear: false, lock: false }] },
  noBeats: { name: '6 · A song without beats on deck B', rows: ODD, chosen: 3, check: 4, decks: [{ ...A }, { ...B, song: ODD[3].song, at: 41 }] },
  check: { name: '6 · Songs to check: the first beat', rows: CHECK, chosen: 0, check: 4, checking: true, asks: 0 },
  checkKey: { name: '6 · Songs to check: the key', rows: CHECK, chosen: 1, check: 4, checking: true, asks: 1 },
  copy: { name: '7 · Copy: choose', sheet: 'choose' },
  copyChanges: { name: '7 · Copy: what will change', sheet: 'changes' },
  copying: { name: '7 · Copy: running', sheet: 'running', ...NOW },
  copied: { name: '7 · Copy: done', sheet: 'done' },
  copyLeft: { name: '7 · Copy: done, some songs stayed out', sheet: 'left' },
  copyLost: { name: '7 · Copy: the stick was pulled out', sheet: 'lost' },
  many: { name: '8 · Several songs chosen', picks: [1, 2, 3, 5] },
  add: { name: '8 · Add them to a playlist', picks: [1, 2, 3, 5], menu: true },
  hand: { name: '8 · Songs in the hand, over a playlist', picks: [1, 2, 3, 5], taken: true, over: 'Warm-up', carry: { ids: [1, 2, 3], words: '4 songs', at: [96, 178] } },
  handDeck: { name: '8 · A song in the hand, over deck B', picks: [4], taken: true, carry: { ids: [4], words: songs[4].title, at: [560, 400] }, decks: [{ ...A }, { ...B, over: true }] },
  playlist: { name: '8 · A playlist and its order', open: 'Friday at the Cellar', own: true, total: 24, long: '2 h 3 min', rows: list([2, 9, 0, 10, 3, 7, 5, 11]), picks: [4], taken: true, before: 1, carry: { ids: [3], words: songs[3].title, at: [420, 582] } },
  emptyList: { name: '8 · An empty playlist', open: 'Sunday', own: true, total: 0, rows: [], lists: [...LISTS, ['Sunday', [], 0]] },
  long: { name: '8 · Very long names', open: 'Everything from the last three summers that still works', own: true, total: 900, long: '71 h 12 min', lists: [LISTS[0], ['Everything from the last three summers that still works', [1, 4, 7, 9], 900], ...LISTS.slice(1)],
    rows: [ODD[8], ...list([1, 4, 7, 9, 0])], decks: [{ ...A, song: ODD[8].song, at: at(10, 33) }, { ...B, song: odd(8, { title: LONG, artist: ODD[8].song.artist }) }], sound: { output: 'Universal Audio Apollo Twin X DUO Gen 2 (USB-C)' } },
}

/* ---------- the sidebar ---------- */
const quilt = ids => ids.length > 3 ? `background:${[0, 1, 2, 3].map(k => `${covers[ids[k]]} ${k % 2 * 81 + 9.5}% ${(k >> 1) * 81 + 9.5}%/42% 42% no-repeat`).join(',')};background-color:#e4e4e7` : ids.length ? `background-image:${covers[ids[0]]}` : ''
function sidebar(s) {
  const feet = s.feet ?? {}
  return `<nav id="lists"><button class="item" aria-pressed="${yes(!s.open)}">${icon('music')}<span class="cut">All music</span><em>${(s.all ?? 1280).toLocaleString('en')}</em></button>
    <h2>Playlists</h2>${(s.lists ?? LISTS).map(([name, ids, n]) => `<button class="item${s.over === name ? ' over' : ''}" aria-pressed="${yes(s.open === name)}"><span class="cover${ids.length ? '' : ' none'}" style='${quilt(ids)}'>${ids.length ? '' : icon('music', 'small')}</span><span class="cut" title="${name}">${name}</span><em>${n}</em></button>`).join('')}
    <button class="item">${icon('plus')}<span class="cut">New playlist</span></button></nav>
    <div id="feet">${feet.in ? job('Preparing', ...feet.in) : `<button class="item">${icon('folder')}<span class="cut">Add music</span></button>`}
    ${feet.out ? job('Copying', ...feet.out) : `<button class="item"${s.all === 0 ? ' disabled' : ''}>${icon('stick')}<span class="cut">Copy to a stick</span></button>`}</div>`
}

/* ---------- the songs ---------- */
const KEYS = ['Am', 'Em', 'Bm', 'F♯m', 'C♯m', 'G♯m', 'D♯m', 'A♯m', 'Fm', 'Cm', 'Gm', 'Dm', 'C', 'G', 'D', 'A', 'E', 'B', 'F♯', 'C♯', 'G♯', 'D♯', 'A♯', 'F']
const QUESTIONS = {
  first: () => `<h2>Is the first beat of the bar right?</h2><p>Decks isn’t sure. Listen on a deck: the strong lines must be on the first beat.</p><div class="entry"><button class="main">Look on deck B</button><button>It’s right</button></div>`,
  key: song => `<h2>Is the key right?</h2><p>Decks isn’t sure. A wrong key only changes which songs seem to fit.</p><div class="entry"><select class="far" style="margin:0" aria-label="Key">${KEYS.map(key => `<option${key === song.key ? ' selected' : ''}>${key}</option>`).join('')}</select><button class="main">It’s ${song.key}</button></div>`,
}
function row(one, n, s) {
  const { song, waits, gone, issue } = one, on = s.decks.findIndex(d => d.song === song), picked = s.picks ? s.picks.includes(n) : n === (s.chosen ?? 0), art = song.cover ?? covers[song.id]
  const to = ['A', 'B'].map((d, i) => `<button tabindex="-1" class="${on === i ? 'in' : ''}" aria-label="Load on deck ${d}"${gone ? ' disabled' : ''}>${d}</button>`).join('') + '<button tabindex="-1" aria-label="Add to a playlist">+</button>'
  const asks = s.asks === n
  const note = one.note ? issue ? `<button class="note" tabindex="-1" aria-expanded="${yes(asks)}">${one.note}</button>${asks ? `<div class="pop" role="dialog" aria-label="${one.note}">${QUESTIONS[issue](song)}</div>` : ''}` : `<span class="note">${one.note}</span>` : ''
  return `<div class="row${gone ? ' gone' : ''}${s.taken && picked ? ' taken' : ''}${s.before === n ? ' before' : ''}" role="option" aria-selected="${yes(picked)}">${s.own ? `<span class="place">${n + 1}</span>` : ''}<span class="cover${art ? '' : ' none'}" ${art ? `style='background-image:${art}'` : ''}>${art ? '' : icon('music')}</span>
    <div class="who"><b class="cut" title="${song.title}">${song.title}</b><div class="under"><span class="cut">${song.artist}</span>${note}</div></div>
    ${song.low ? `<div class="strip"><canvas data-song="${song.id}"></canvas></div>` : `<span class="note quiet" style="text-align:left">${waits}</span>`}<span>${song.bpm ? Math.round(song.bpm) : '–'}</span><span class="tone">${song.key ?? '–'}</span><span class="long">${clock(song.seconds)}</span><div class="to">${to}</div></div>`
}
const NOTHING = {
  first: `<div class="nothing">${icon('folder')}<h2>Add your music</h2><p>Choose a folder with songs, or drop one here. Decks finds the beats and the key of each song. Your files stay where they are.</p><button class="main">Choose a folder…</button></div>`,
  list: `<div class="nothing">${icon('music')}<h2>No songs yet</h2><p>Drag songs here, or press + next to a song.</p></div>`,
}
function music(s) {
  const n = s.total ?? 1280, picks = s.picks?.length > 1
  if (n === 0 && !s.own) return `<div id="list">${NOTHING.first}</div>`
  return `<div id="bar"><h1 class="cut" title="${s.open ?? 'All music'}">${s.open ?? 'All music'}</h1><span id="count">${picks ? `${s.picks.length} of ${n.toLocaleString('en')} chosen` : plural(n, 'song') + (s.long ? ' · ' + s.long : '')}</span>
    ${s.check ? `<button aria-pressed="${yes(s.checking)}">${s.check} to check</button>` : ''}${picks ? `<button id="addTo" class="opens" aria-haspopup="menu" aria-expanded="${yes(s.menu)}">Add to a playlist</button>` : ''}
    <div class="seg" role="group" aria-label="Show as"><button aria-pressed="true">List</button><button aria-pressed="false">Covers</button></div>
    <input id="search" type="search" placeholder="Search title or artist" aria-label="Search title or artist"></div>
    <div id="list" class="${s.own ? 'own' : ''}${picks ? ' several' : ''}" tabindex="0" role="listbox" aria-multiselectable="true" aria-label="Songs">${n ? (s.rows ?? rows()).map((one, k) => row(one, k, s)).join('') : NOTHING.list}</div>`
}

/* ---------- copy to a stick ---------- */
const foot = (words, ...buttons) => `<footer><p>${words}</p>${buttons.join('')}</footer>`
const button = (name, more = '') => `<button ${more}>${name}</button>`
const chosen = names => `<h2>What</h2><div class="ticks">${[['All music', 0, 1280], ...LISTS].map(([name, , n]) => `<label class="tick"><input type="checkbox"${names.includes(name) ? ' checked' : ''}><span class="cut">${name}</span><em>${n.toLocaleString('en')}</em></label>`).join('')}</div>`
const sticks = on => `<h2>Where</h2><div role="radiogroup" aria-label="Where">${choice('BLACK STICK', 'Has a copy from 12 December', on, { group: 'stick' })}${choice('KINGSTON', 'No copy yet', false, { group: 'stick' })}</div><button style="margin-top:8px">Another folder…</button>`
const sum = (n, words, small = '') => `<div><b>${n}</b><span>${words}${small ? `<small class="cut">${small}</small>` : ''}</span></div>`
const SHEETS = {
  choose: () => `<header><h1>Copy to a stick</h1><p>The player reads this stick. Your own files stay as they are.</p></header><div><div class="halves"><div>${chosen([])}</div><div>${sticks(false)}</div></div></div>${foot('Choose playlists and a stick.', button('Cancel', 'data-shut'), button('Copy', 'class="main" disabled'))}`,
  changes: () => `<header><h1>Copy to a stick</h1><p>The player reads this stick. Your own files stay as they are.</p></header><div><div class="halves"><div>${chosen(['Friday at the Cellar', 'Warm-up'])}</div><div>${sticks(true)}</div></div>
    <div class="sums" role="status">${sum(12, 'songs are new', '310 MB to copy')}${sum(50, 'songs stay')}${sum(3, 'songs go away from the stick', 'Gravel Machine, Late Fever, Chase Me Under')}${sum(1, 'playlist goes away from the stick', 'Old warm-up')}${sum(2, 'songs can’t come along: their files are missing', 'Granite Hour, Number of Cinder')}</div></div>${foot('62 songs, 1.6 GB on the stick', button('Cancel', 'data-shut'), button('Copy 12 songs', 'class="main"'))}`,
  running: () => `<header><h1>Copying to BLACK STICK</h1><p>You can close this and play on. Leave the stick in.</p></header><div><div class="job"><span class="cut">12 of 48 songs</span><small class="cut">Late Light</small>${line('Copying', .25)}</div></div>${foot('', button('Stop'), button('Close', 'class="main" data-shut autofocus'))}`,
  done: () => `<header><h1>BLACK STICK is ready</h1><p>Eject it in the Finder before you pull it out.</p></header><div><div class="sums">${sum(62, 'songs in 2 playlists')}${sum(12, 'of them are new')}${sum(3, 'went away')}${sum(4, 'corrections from a player came back to this Mac')}</div></div>${foot('', button('Done', 'class="main" data-shut autofocus'))}`,
  left: () => `<header><h1>BLACK STICK is ready, without 2 songs</h1><p>Everything else is on it. Eject it in the Finder before you pull it out.</p></header><div><div class="sums">${sum(60, 'songs in 2 playlists')}</div><div class="alarm"><div><b>These stayed out</b><p>Granite Hour: the file is missing.<br>Number of Cinder: the file changed while it was copied.</p></div></div></div>${foot('', button('Try these again'), button('Done', 'class="main" data-shut autofocus'))}`,
  lost: () => `<header><h1>The copy isn’t finished</h1></header><div><div class="alarm"><div><b>BLACK STICK was pulled out</b><p>12 of 48 songs were copied. A player still finds what was on it before. Put it in again, and the copy goes on from there.</p></div></div></div>${foot('', button('Close', 'data-shut'), button('Go on', 'class="main" autofocus'))}`,
}

/* ---------- the window ---------- */
let scene
const canvases = () => {
  scene.decks.forEach((d, i) => {
    const whole = document.querySelector('.whole.' + 'ab'[i] + ' canvas'), big = document.querySelector('.big.' + 'ab'[i] + ' canvas')
    if (whole.clientWidth) { const [g, w, h, scale] = fit(whole); if (d.song?.low) bars(g, d.song, w, h, scale) }
    if (big.clientWidth) drawBig(big, d, i, scene.view)
  })
  for (const canvas of document.querySelectorAll('[data-song]')) { const [g, w, h, scale] = fit(canvas); if (w) bars(g, songs[canvas.dataset.song], w, h, scale) }
}
function draw() {
  document.body.className = scene.view + (new URLSearchParams(location.search).has('clean') ? ' clean' : '')
  $('top').innerHTML = topBar({ ...SOUND, ...scene.sound }, scene.view)
  $('side').innerHTML = sidebar(scene)
  $('decks').innerHTML = scene.decks.map(deckParts).join('') + `<div class="zoom"${scene.decks.some(d => d.song) ? '' : ' hidden'}><button aria-label="Zoom out">−</button><button aria-label="Zoom in">+</button><button>Whole song</button></div>`
  $('music').innerHTML = music(scene)
  $('carried').hidden = !scene.carry
  if (scene.carry) {
    $('carried').innerHTML = scene.carry.ids.map(id => `<span class="cover" style='background-image:${covers[id]}'></span>`).join('') + `<span>${scene.carry.words}</span>`
    $('carried').style.transform = `translate(${scene.carry.at.map(x => x + 'px').join()})`
  }
  document.querySelector('.menu')?.remove()
  if (scene.menu) {
    const { left, bottom } = $('addTo').getBoundingClientRect(), box = Object.assign(document.createElement('div'), { className: 'menu' })
    box.setAttribute('role', 'menu')
    box.innerHTML = LISTS.map(([name], k) => `<button role="menuitem">${icon(k === 1 ? 'tick' : '')}<span class="cut">${name}</span></button>`).join('') + `<hr><button role="menuitem">${icon('plus')}<span>New playlist</span></button>`
    box.style.cssText = `left:${left}px;top:${bottom + 6}px`
    document.body.append(box)
  }
  hands(document.body)
  const sheet = $('sheet')
  sheet.close()
  if (scene.sheet) { sheet.className = 'dialog'; sheet.innerHTML = SHEETS[scene.sheet](); hands(sheet); sheet.showModal() }
  inks.clear()
  canvases()
}
function open(name) {
  const next = SCENES[name] ?? SCENES.mixing
  scene = { view: 'two', decks: [{ ...A }, { ...B }], ...next, sound: { ...next.sound } }
  draw()
}

// One thing is open at a time, apart from the effects: they stay while the hands work on the decks.
const now = () => scene.sound.open || scene.decks.map((d, i) => d.open && d.open + i).find(Boolean) || ''
function toggle(what, focus) {
  const deck = /[01]$/.test(what) ? +what.at(-1) : -1, name = what.replace(/[01]$/, ''), was = now()
  for (const d of scene.decks) d.open = ''
  scene.sound.open = ''
  if (what && was !== what) { if (deck < 0) scene.sound.open = name; else scene.decks[deck].open = name }
  draw()
  if (focus) (now() ? document.querySelector('.pop :is([role=slider], [tabindex="0"], button), .drawer button') : document.querySelector(`[data-open="${was}"]`))?.focus()
}
addEventListener('click', event => {
  const key = !event.detail, button = event.target.closest('[data-open]')
  if (button) return toggle(button.dataset.open, key)
  if (event.target.closest('[data-shut]')) return $('sheet').close()
  if (event.target.closest('[data-close]')) return toggle('', true)
  const press = event.target.closest('button[aria-pressed]')
  if (press?.matches('.ear, .fact, .loop, .drawer button')) press.setAttribute('aria-pressed', yes(press.getAttribute('aria-pressed') !== 'true'))
})
addEventListener('pointerdown', event => { if (now() && now() !== 'fx' && !event.target.closest('.pop, [data-open], #scenes, dialog') && scene.sound.output !== '') toggle('') })
addEventListener('keydown', event => { if (event.key === 'Escape' && now()) { event.preventDefault(); toggle('', true) } })
addEventListener('resize', canvases)

$('scenes').innerHTML = `<select aria-label="Picture">${Object.entries(SCENES).map(([key, { name }]) => `<option value="${key}">${name}</option>`).join('')}</select>`
$('scenes').firstChild.onchange = event => { location.hash = event.target.value }
const follow = () => { const name = location.hash.slice(1) || 'mixing'; $('scenes').firstChild.value = name; open(name) }
addEventListener('hashchange', follow)
follow()
