'use strict'

// A program without sound or files, to try the window in any browser: 5,000 invented songs, playlists, and two decks
// that move. It answers the messages in BRIDGE.md. It is never part of the app. `pretend` is there for the tests.
;(() => {
  const FIRST = ['Late', 'Paper', 'Granite', 'Slow', 'Copper', 'Crooked', 'Hollow', 'Silver', 'Northern', 'Quiet', 'Burning', 'Second', 'Distant', 'Electric', 'Velvet', 'Étude', 'Broken', 'Golden', 'Heavy', 'Midnight']
  const LAST = ['Light', 'Motion', 'Hour', 'Memory', 'Station', 'Garden', 'Engine', 'River', 'Signal', 'Window', 'Season', 'Machine', 'Harbour', 'Letter', 'Weather', 'Circle', 'Runner', 'Mirror', 'Answer', 'Cinder']
  const MORE = ['', '', '', ' (Extended Mix)', ' (Dub)', ' feat. Runa Varga', ' (Tunnel Works Remix)']
  const WHO = ['Osmin Ferrin', 'Copper Assembly', 'Runa Varga', 'Tunnel Works', 'Levan Crow', 'Otis Morrow', 'Zelda Varga', 'Saskia Brandt', 'Ora Tarrow', 'Paloma Reyes', 'Čeněk & the Long Road Home Orchestra']
  const KEYS = ['Am', 'Em', 'Bm', 'F♯m', 'C♯m', 'G♯m', 'D♯m', 'A♯m', 'Fm', 'Cm', 'Gm', 'Dm', 'C', 'G', 'D', 'A', 'E', 'B', 'F♯', 'C♯', 'G♯', 'D♯', 'A♯', 'F']
  const count = +(new URLSearchParams(location.search).get('songs') ?? 5000)
  const pick = (list, n) => list[Math.abs(Math.imul(n + 1, 2654435761) >> 7) % list.length]

  const tracks = Array.from({ length: count }, (_, i) => {
    const key = i % 24, bpm = 88 + Math.abs(Math.imul(i, 40503)) % 90
    return {
      id: String(i), title: pick(FIRST, i) + ' ' + pick(LAST, i * 7 + 3) + pick(MORE, i * 13), artist: pick(WHO, i * 5),
      album: pick(LAST, i * 11) + 's', seconds: 150 + i * 37 % 300, grid: { first: .2 + i % 9 / 20, bpm, bar: true },
      key: KEYS[key], wheel: (key * 7 + 7) % 12 + 1 + (key < 12 ? 'A' : 'B'), review: null, issues: [],
      gridEdited: false, keyEdited: false, available: true, waiting: null,
    }
  })
  // The awkward ones: no beats, no key, a very long title, a missing file, and one that isn't prepared yet.
  const odd = (n, more) => tracks[n] && Object.assign(tracks[n], more)
  odd(3, { grid: null, review: 'No beat grid', issues: ['No steady beat found.'] })
  odd(4, { key: null, wheel: null })
  odd(5, { title: 'A song with a very long title that never ends '.repeat(6).trim() })
  odd(6, { available: false })
  odd(7, { grid: null, key: null, wheel: null, waiting: 'analysis' })
  odd(8, { waiting: 'model', review: 'Check first beat', issues: ['Check the first beat.'] })

  // The beats of a song before the first correction
  const found = {}

  function cover(n) {
    if (n % 10 === 9) return null
    const hue = n * 47 % 360, turn = n * 31 % 180
    return 'data:image/svg+xml,' + encodeURIComponent(`<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100"><rect width="100" height="100" fill="hsl(${hue} 60% 42%)"/><g transform="rotate(${turn} 50 50)"><rect x="${n % 5 * 10}" y="20" width="60" height="${20 + n % 40}" fill="hsl(${hue + 150} 70% 72%)"/><circle cx="62" cy="58" r="${10 + n % 23}" fill="hsl(${hue + 40} 80% 20%)"/></g></svg>`)
  }

  // Kicks on the beats, a bass between them, hats, and quiet parts of 8 bars.
  function wave(song) {
    const rate = 150, columns = Math.floor(song.seconds * rate), data = new Uint8Array(columns * 4)
    const { first, bpm } = song.grid ?? { first: 0, bpm: 120 }
    for (let i = 0; i < columns; i++) {
      const beat = (i / rate - first) * bpm / 60, at = beat - Math.floor(beat), part = Math.floor(beat / 32) % 5
      const kick = part === 3 || beat < 0 ? 0 : Math.exp(-at * 5), bass = part && beat > 0 ? .5 * Math.exp(-((at * 4) % 1) * 2) : 0
      const hat = .35 * Math.exp(-((at + .5) % 1) * 9)
      data.set([Math.max(kick, bass, hat, part === 3 ? .3 : 0) * 250, Math.max(kick, bass) * 250, Math.max(kick * .5, bass * .6, part === 3 ? .3 : 0) * 250, hat * 250], i * 4)
    }
    let raw = ''
    for (let i = 0; i < data.length; i += 8192) raw += String.fromCharCode(...data.subarray(i, i + 8192))
    return { rate, data: btoa(raw) }
  }

  /* ---------- playlists ---------- */
  let own = [['Friday at the Cellar', 24], ['Warm-up', 40], ['Closing', 12], ['Everything from the last three summers that still works', 900], ['Empty', 0]]
    .map(([name, n], k) => ({ key: 'own' + k, name, kind: 'own', ids: tracks.slice(k * 10, k * 10 + n).map(t => t.id), items: tracks.slice(k * 10, k * 10 + n).map((_, i) => i + 1) }))
  let gone = [], serial = 10000
  const undo = []
  const lists = () => structuredClone({
    playlists: [...own, { key: 'folder:Records', name: 'Records', kind: 'folder', ids: tracks.slice(100, 160).map(t => t.id), items: null }],
    deleted: gone.map(({ key, name, ids }) => ({ key, name, count: ids.length })), canUndo: !!undo.length,
  })
  const find = id => own.find(one => one.key === id) ?? fail('This playlist can’t be changed.')
  function fail(words) { throw Error(words) }

  function arrange(op, args) {
    if (op === 'playlists') return lists()
    const before = [own, gone].map(one => structuredClone(one))
    let made = null
    if (op === 'playlistMake') {
      let name = args.name, n = 2
      while (own.some(one => one.name === name)) name = args.name + ' ' + n++
      made = 'own' + ++serial
      own.push({ key: made, name, kind: 'own', ids: args.ids ?? [], items: (args.ids ?? []).map(() => ++serial) })
    } else if (op === 'playlistBack') {
      own.push(gone.find(one => one.key === args.id) ?? fail('This playlist is gone.'))
      gone = gone.filter(one => one.key !== args.id)
    } else {
      const list = find(args.id)
      if (op === 'playlistName') {
        if (own.some(one => one !== list && one.name === args.name)) fail('This name is taken.')
        list.name = args.name
      } else if (op === 'playlistDelete') {
        own = own.filter(one => one !== list)
        if (list.ids.length) gone.unshift(list)
      } else if (op === 'playlistPlace') {
        own = own.filter(one => one !== list)
        const at = own.findIndex(one => one.key === args.before)
        own.splice(at < 0 ? own.length : at, 0, list)
      } else {
        let places = list.items.map((item, n) => [item, list.ids[n]]), taken = []
        if (op === 'playlistAdd') taken = args.ids.filter(id => args.twice || !list.ids.includes(id)).map(id => [++serial, id])
        else {
          taken = places.filter(([item]) => args.items.includes(item))
          if (taken.length < args.items.length) fail('This playlist has changed. Look at it again.')
          places = places.filter(one => !taken.includes(one))
        }
        if (op !== 'playlistRemove') {
          const at = places.findIndex(([item]) => item === args.before)
          places.splice(at < 0 ? places.length : at, 0, ...taken)
        }
        list.items = places.map(one => one[0])
        list.ids = places.map(one => one[1])
      }
    }
    undo.push(() => { [own, gone] = before; return lists() })
    return { ...lists(), made }
  }

  const plain = text => text.toLowerCase().normalize('NFD').replace(/\p{M}/gu, '').match(/[\p{L}\p{N}]+/gu) ?? []
  function search({ words = '', playlist, bpm, sort }) {
    const terms = plain(words), list = playlist && lists().playlists.find(one => one.key === playlist)
    let found = (list ? list.ids : tracks.filter(t => !window.pretend?.out.has(t.id)).map(t => t.id)).map((id, n) => ({ song: tracks[id], item: list?.items?.[n] }))
      .filter(({ song }) => song && terms.every(term => plain(song.title + ' ' + song.artist + ' ' + song.album).some(word => word.startsWith(term)))
        && (!bpm || (song.grid && song.grid.bpm >= bpm[0] && song.grid.bpm <= bpm[1])))
    const by = { artist: s => s.artist, title: s => s.title, bpm: s => s.grid?.bpm ?? 1e9 }[sort]
    const alphabet = new Intl.Collator('en', { sensitivity: 'base', numeric: true }).compare
    if (by) found = found.sort((a, b) => sort === 'bpm' ? by(a.song) - by(b.song) : alphabet(by(a.song), by(b.song)))
    return { ids: found.map(one => one.song.id), items: list?.items ? found.map(one => one.item) : null }
  }

  /* ---------- decks ---------- */
  const outputs = [{ id: 'ears', name: 'Headphones', channels: 2, default: true }, { id: 'card', name: 'Sound card', channels: 4, default: false }]
  const desk = {
    open: false, decks: [null, null], trouble: null, listen: 'room', note: { number: 0, text: '' }, output: null,
    controls: { gain: [0, 0], low: [0, 0], mid: [0, 0], high: [0, 0], fader: [1, 0], cue: [0, 0], blend: 0, phones: .8, main: 1,
      filter: [0, 0], echo: [0, 0], reverb: [0, 0], echoAmount: 0, echoBeats: .5, reverbAmount: 0, reverbLength: .5 },
    meters: { channels: [0, 0], room: 0, phones: 0, roomHeld: 1, phonesHeld: 1 }, late: 0, slowest: 0, blocks: 0,
    hear: null, recent: 0, times: { slowest: null, last: null, whilePlaying: 0, tookTooLong: 0, readyTooLate: 0, leftOut: 0, silent: 0 },
  }
  let opened = 0
  const never = channels => ({ room: null, phones: channels > 2 ? 'Outputs 1 and 2 always play the room here.' : null,
    split: channels > 2 ? 'Outputs 1 and 2 always play the room here.' : null, separate: channels < 4 ? 'This output has only 2 channels.' : null })
  const plug = output => { desk.output = { ...output, rate: 48000, block: 256, opened: ++opened, alone: false, never: never(output.channels) }; desk.listen = 'room' }
  const now = () => performance.now()
  function settle(d) {
    let p = d.position + d.speed * (now() - d.at) / 1000
    if (d.loop && d.position < d.loop.end && p >= d.loop.end) p = d.loop.start + (p - d.loop.start) % (d.loop.end - d.loop.start)
    if (p >= d.seconds) Object.assign(d, { state: 'paused', busy: false, speed: 0 })
    Object.assign(d, { position: Math.min(p, d.seconds), at: now() })
  }
  function state() {
    for (const d of desk.decks) if (d) settle(d)
    listened()
    desk.meters.channels = desk.decks.map(d => d?.busy ? .5 + .4 * Math.random() : 0)
    return structuredClone(desk)
  }
  function press({ deck, press, value }) {
    const d = desk.decks[deck] ?? fail('Load a track first.')
    settle(d)
    const go = (on, name = on ? 'playing' : 'paused') => Object.assign(d, { state: name, busy: on, speed: on ? 1 + d.tempo : 0 })
    const beat = d.grid ? 60 / d.grid.bpm : null
    ;({
      play: () => go(d.state !== 'playing'),
      cueDown: () => { if (d.state === 'playing') { go(false); d.position = d.cue } else { d.cue = d.position; go(true, 'cueing') } },
      cueUp: () => { if (d.state === 'cueing') { go(false); d.position = d.cue } },
      bend: () => { if (d.busy) d.speed = 1 + d.tempo + value },
      tempo: () => { d.tempo = value; if (d.busy) d.speed = 1 + value },
      keyLock: () => { d.keyLock = value }, quantize: () => { d.quantize = value },
      loop: () => {
        const start = d.grid.first + Math.round((d.position - d.grid.first) / beat) * beat
        d.loop = { start, end: start + value * beat, beats: value }
      },
      loopHalve: () => d.loop && press2(.5), loopDouble: () => d.loop && press2(2), loopExit: () => { d.loop = null },
      jump: () => { d.position = Math.min(d.seconds, Math.max(0, d.position + value * beat)) },
      seek: () => { d.position = Math.min(d.seconds, Math.max(0, value)) },
    }[press] ?? (() => fail('Unknown press ' + press)))()
    function press2(by) { d.loop.beats *= by; d.loop.end = d.loop.start + d.loop.beats * beat }
    return null
  }
  // A song of the list in the headphones. It ends by itself, and with every other choice of what to hear.
  let listens = 0
  function listened() {
    const h = desk.hear
    if (!h) return
    h.position += h.speed * (now() - h.at) / 1000
    h.at = now()
    if (h.position >= tracks[h.id].seconds || desk.listen !== 'separate') desk.hear = null
  }
  const mix = {
    async mixHear({ id, start }) {
      const wish = ++listens, song = tracks[id]
      desk.hear = null
      if (desk.listen !== 'separate') {
        fail('A deck is playing. Pause it, or choose Separate outputs, with your headphones on 3 and 4.')
      }
      if (!song.available) fail('The file of this track is missing.')
      await new Promise(done => setTimeout(done, 60))
      if (wish !== listens) return false
      desk.hear = { id, position: start ?? song.grid?.first ?? 0, speed: 1, at: now() }
      return true
    },
    mixHush: () => { listens++; desk.hear = null; return null },
    mixState: state,
    mixOpen: () => { desk.open = true; if (!desk.output) plug(outputs[0]); return state() },
    mixRest: () => null, mixClose: () => null, mixOutputs: () => outputs, mixPress: press,
    mixOutput: ({ id }) => { plug(outputs.find(o => id ? o.id === id : o.default) ?? fail('This output is gone.')); return state() },
    mixListen({ to, alone }) {
      if (desk.output.never[to]) fail(desk.output.never[to])
      if (alone === desk.output.opened) desk.output.alone = true
      if (['phones', 'split'].includes(to) && !desk.output.alone) fail('Say first that only your headphones play this output.')
      desk.listen = to
      return null
    },
    mixTurn: ({ control, deck, value }) => { if (Array.isArray(desk.controls[control])) desk.controls[control][deck] = value; else desk.controls[control] = value; return null },
    async mixLoad({ deck, id }) {
      const song = tracks[id]
      if (desk.decks[deck]?.busy) fail(`Deck ${'AB'[deck]} is playing. Pause it to load a song.`)
      if (!song.available) fail('The file of this track is missing.')
      await new Promise(done => setTimeout(done, 60))
      const first = song.grid?.first ?? 0
      desk.decks[deck] = { id, title: song.title, artist: song.artist, seconds: song.seconds, grid: song.grid, state: 'paused', busy: false, position: first, cue: first, speed: 0, tempo: 0, keyLock: false, quantize: true, loop: null, decoded: song.seconds, missing: 0, damaged: false, at: now() }
      return true
    },
  }

  /* ---------- the rest ---------- */
  function tell(news) { decks.receive({ session, ...news }) }
  let session = 0, stopped = false
  async function scan() {
    stopped = false
    for (let done = 0; done <= 60 && !stopped; done++) {
      tell({ progress: { stage: 'Preparing', done, total: 60, name: pick(FIRST, done) + '.mp3' } })
      await new Promise(next => setTimeout(next, 80))
    }
    return { stopped, warnings: [] }
  }
  const answers = {
    ...mix,
    list: () => ({ tracks: structuredClone(tracks), folders: ['/Music'], model: true, ...lists() }),
    choose: scan, resume: scan, continue: () => ({ stopped: false, warnings: [] }), cancel: () => { stopped = true; return null },
    focus: () => null, stop: () => null, drain: () => null, drives: () => [], search,
    wave: ({ id }) => tracks[id].waiting === 'analysis' ? null : wave(tracks[id]),
    cover: ({ id }) => cover(+id),
    edit({ id, field, value }) {
      const song = tracks[id], before = structuredClone(song)
      if (!song.gridEdited) found[id] = before.grid
      undo.push(() => ({ track: Object.assign(song, before), canUndo: !!undo.length }))
      if (field === 'grid') Object.assign(song, { grid: value, gridEdited: true, issues: [], review: null })
      if (field === 'key') Object.assign(song, { key: value, keyEdited: true })
      if (field === 'resetGrid') Object.assign(song, { grid: found[id] ?? null, gridEdited: false })
      for (const d of desk.decks) if (d?.id === id) d.grid = song.grid
      return { track: structuredClone(song), canUndo: true }
    },
    undo: () => structuredClone((undo.pop() ?? (() => fail('Nothing to undo.')))()),
    audio: () => ({ rate: 44100 }),
    // Silence, so the picture moves.
    frames: ({ count }) => ({ data: btoa(String.fromCharCode(...new Uint8Array(8192)).repeat(Math.ceil(count / 1024))), last: false }),
    exportTracks: () => ({ number: 1, tracks: 24, bytes: 3e8, missing: [], tooLong: [], withoutBeats: 0 }),
    exportTo: () => ({ number: 2, folder: '/Volumes/STICK', name: 'Decks' }),
    exportStart: async () => ({ ...await scan(), folder: '/Volumes/STICK/Decks', tracks: 24, bytes: 3e8, playlists: 1, failed: [] }),
  }

  /* ---------- where the music is ---------- */
  // `there` says whether the disk of a folder is connected. `lost` has the folder of a song without a file, when it isn't
  // the first one. `chosen` is what the panel of the Mac gives: null when it is dismissed, or the look of the program.
  const music = {
    folders: count ? [{ place: '/Music/Records', songs: tracks.length, there: true, waits: false }] : [],
    files: [], lost: {}, chosen: { places: [], troubles: [], new: 0, changed: 1 },
  }
  const out = new Set(), everything = answers.list
  async function takes(args) {
    if (!music.chosen) return null
    const answer = await scan()
    if (args.find && !answer.stopped) tracks[args.find].available = true
    return { ...answer, look: structuredClone(music.chosen) }
  }
  Object.assign(answers, {
    list() {
      const answer = everything()
      return { ...answer, folders: music.folders.map(one => one.place), tracks: answer.tracks.filter(song => !out.has(song.id)) }
    },
    music: () => structuredClone({
      folders: music.folders, files: music.files,
      missing: tracks.filter(song => !song.available && !out.has(song.id)).map(({ id, title }) => {
        const folder = music.lost[id] ?? music.folders[0]?.place ?? null
        const away = music.folders.some(one => one.place === folder && !one.there)
        return { id, places: [`${folder ?? ''}/2019/${title}.mp3`], folder, away }
      }),
    }),
    choose: takes, dropped: takes,
    takeOut({ ids }) {
      for (const id of ids) out.add(id)
      undo.push(() => { for (const id of ids) out.delete(id); return { ...lists(), songs: ids.length } })
      return { ...lists(), songs: ids.length }
    },
    leave({ place }) {
      const before = music.folders.length + music.files.length
      music.folders = music.folders.filter(one => one.place !== place)
      music.files = music.files.filter(one => one.place !== place)
      if (before === music.folders.length + music.files.length) fail('This isn’t in the library.')
      return { songs: 0 }
    },
  })

  // What the page asks of the Mac window itself. On a real Mac, that window answers too.
  const shell = window.webkit?.messageHandlers?.window
  window.pretend = { tracks, desk, answers, tell, out, asks: [], slow: 0, shell: [], music }
  const transport = {
    async postMessage(raw) {
      const { session: from, number, op, args } = JSON.parse(raw)
      session = from
      if (op !== 'mixState') pretend.asks.push([op, args])
      if (pretend.slow) await new Promise(done => setTimeout(done, pretend.slow))
      const message = { session, number }
      try {
        message.result = await (answers[op] ?? (op.startsWith('playlist') ? args => arrange(op, args) : () => fail('Unexpected request ' + op)))(args)
      } catch (error) { message.error = error.message }
      setTimeout(() => decks.receive(message))
    },
  }
  Object.defineProperty(window, 'webkit', { value: { messageHandlers: { library: transport, choose: transport, exportTo: transport,
    window: { postMessage(words) { pretend.shell.push(words); shell?.postMessage(words) } } } } })
})()

// Sticks, and a copy to one that takes about two seconds. `pretend.plug(name, more)` puts one in and `pretend.pull(name)`
// takes it out, also in the middle of a copy. `pretend.sticks` is what is in. `had` is what is on it: ids of songs, and
// names of playlists.
;(() => {
  const { tracks, answers, tell } = pretend, SONG = 9e6
  const sticks = pretend.sticks = [], wait = time => new Promise(done => setTimeout(done, time))
  let serial = 0, tracked = null, place = null, seen = null, running = null
  const fail = words => { throw Error(words) }
  const shown = () => sticks.map(({ id, name, format, size, free, why }) => ({ id, name, format, size, free, why }))
  // After an answer that is on its way, as in the real program.
  const news = () => setTimeout(() => tell({ sticks: shown() }))
  const lists = () => answers.playlistsNow().playlists
  // The lists are made again for each question, so the pretend program asks itself.
  answers.playlistsNow = answers.list

  pretend.plug = (name, more = {}) => {
    sticks.push({ id: String(++serial), name, format: 'FAT32', size: 32e9, free: 28e9, why: null, had: null, ...more })
    news()
  }
  pretend.pull = name => {
    sticks.splice(sticks.findIndex(one => one.name === name), 1)
    news()
  }
  const title = id => tracks[id].artist + ' · ' + tracks[id].title

  Object.assign(answers, {
    sticks: shown,
    stickEject({ id }) {
      const at = sticks.findIndex(one => one.id === id)
      if (sticks[at].busy) fail(`The program Preview still uses “${sticks[at].name}”, so it can’t be taken off. Close its files and windows, and try again.`)
      sticks.splice(at, 1)
      return null
    },
    exportTracks({ playlists }) {
      const chosen = playlists ? lists().filter(one => playlists.includes(one.name)) : null
      const ids = [...new Set(chosen ? chosen.flatMap(one => one.ids) : tracks.map(song => song.id))]
      const there = ids.filter(id => tracks[id].available)
      tracked = { number: ++serial, ids: there, lists: chosen ? chosen.map(one => one.name) : lists().map(one => one.name) }
      return { number: tracked.number, tracks: there.length, bytes: there.length * SONG, missing: ids.filter(id => !tracks[id].available).map(title),
        tooLong: [], withoutBeats: there.filter(id => !tracks[id].grid).length }
    },
    exportStick({ id }) {
      const stick = sticks.find(one => one.id === id) ?? fail('This stick isn’t there any more. Put it in again.')
      const { name, had, chosen = null, other = false, damaged = false, repair = false, corrections = 0, lost = null } = stick
      stick.corrections = 0
      place = { number: ++serial, stick }
      return { number: serial, name, other, damaged, repair, chosen, corrections, lost,
        update: had && { tracks: had.ids.length, playlists: had.lists, older: false, all: false } }
    },
    exportTo: () => (place = { number: ++serial, stick: null }, { number: serial, folder: '/Volumes/Work/Sets', name: 'Decks test' }),
    exportChanges() {
      const { ids = [], lists: named = [] } = place.stick?.had ?? {}
      const more = tracked.ids.filter(id => !ids.includes(id)), going = ids.filter(id => !tracked.ids.includes(id))
      const free = place.stick?.free ?? 200e9, needed = more.length * SONG, waiting = place.stick?.waiting ?? 0
      seen = { number: ++serial, copy: more.length - waiting, waiting, bytes: (more.length - waiting) * SONG, stay: ids.length - going.length,
        going: going.map(title), listsGoing: named.filter(name => !tracked.lists.includes(name)), lost: null, free,
        same: !more.length && !going.length && ids.length > 0, short: Math.max(0, needed - free),
        shortAfter: Math.max(0, needed - free - going.length * SONG) }
      return seen
    },
    async exportStart(args) {
      if (args.tracks !== tracked?.number || args.place !== place?.number || args.changes !== seen?.number) fail('Look at the songs and choose a folder again. Nothing was created.')
      if (pretend.preparing) fail('Decks is still preparing or exporting. Wait or cancel it first.')
      const { stick } = place, { ids, lists: named } = tracked, more = seen.copy, name = stick?.name ?? 'Decks test'
      const progress = (stage, done, total) => tell({ [args.quiet ? 'copying' : 'progress']: { stage, done, total, name: 'A song', bytes: done * SONG, of: total * SONG } })
      const gone = () => stick && !sticks.includes(stick)
      const run = running = { stop: false }
      progress('Getting ready', 0, 0)
      await wait(150)
      for (const stage of ['Copying', 'Comparing']) {
        for (let part = 0; part < 20; part++) {
          if (gone()) fail(`“${name}” was pulled out. ${stick.had ? 'A player still finds on it what was there before.' : 'There is nothing on it for a player yet.'} Put it in again, and the copy goes on from there.`)
          if (run.stop && stage === 'Copying') return { stopped: true, name }
          if (run.stop) break
          progress(stage, Math.floor(more * part / 20), more)
          await wait(pretend.pace ?? 50)
        }
      }
      if (stick) Object.assign(stick, { had: { ids, lists: named }, chosen: args.chosen, free: stick.free - more * SONG, waiting: 0, repair: false })
      return { stopped: false, name, tracks: ids.length, new: more, went: seen.going.length, bytes: ids.length * SONG, playlists: named.length,
        failed: [], missing: 0, corrections: 0, lost: null, unchecked: run.stop, ...(!stick && { folder: '/Volumes/Work/Sets/Decks test' }) }
    },
  })
  const { cancel } = answers
  answers.cancel = args => { if (running) running.stop = true; return cancel(args) }
})()
