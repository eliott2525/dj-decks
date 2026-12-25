'use strict'

// What the parts of the window share: the songs, the playlists, and the decks as the program last described them.
// A part registers with `app.part(name, begin)`. It reads `app`, sends commands with it, and hears what changed with
// `app.on(what, fn)`. It never touches the elements of another part. README.md lists all of it.
const app = (() => {
  // An older answer never moves a control back.
  const SETTLE = 150
  // After so long without an answer, the picture stops. It must not show music that may have ended.
  const SILENT = 1000
  const now = () => performance.now()
  const clamp = (x, least, most) => Math.min(most, Math.max(x, least))

  const parts = new Map(), ears = new Map()
  const app = {
    songs: new Map(), playlists: [], deleted: [], folders: [], model: false, canUndo: false,
    // 'all', or the key of a playlist.
    open: 'all',
    // 'one', 'two' or 'music'.
    view: 'two',
    // The deck that the keys work on.
    active: 0,
    state: null, decks: [null, null],
    ready: false, closing: false,
    now, clamp,
  }

  app.on = (what, fn) => { ears.set(what, [...ears.get(what) ?? [], fn]) }
  // One part that fails must not take the others with it.
  app.tell = (what, detail) => {
    for (const fn of ears.get(what) ?? []) {
      try { fn(detail) } catch (error) { console.error(what, error) }
    }
  }
  app.part = (name, begin) => parts.set(name, begin)
  app.call = (op, args) => decks.call(op, args)

  let quiet = 0
  app.say = words => {
    const box = document.getElementById('say')
    box.textContent = words
    box.hidden = !words
    clearTimeout(quiet)
    quiet = setTimeout(() => { box.hidden = true }, 4000)
  }

  app.element = (html, parent) => {
    const box = document.createElement('template')
    box.innerHTML = html.trim()
    const element = box.content.firstElementChild
    parent?.append(element)
    return element
  }
  // A piece of deck 0 or 1. The places of all pieces are in window.css.
  app.piece = (name, deck, html = '') => app.element(
    `<div class="${name} ${'ab'[deck] ?? ''}">${html}</div>`, document.getElementById('decks'))
  app.clock = seconds => {
    const whole = Math.max(0, Math.floor(seconds))
    return Math.floor(whole / 60) + ':' + String(whole % 60).padStart(2, '0')
  }

  /* ---------- the library ---------- */

  function takeLists(answer) {
    if (!answer.playlists) return
    app.playlists = answer.playlists
    app.deleted = answer.deleted
    app.canUndo = answer.canUndo
    if (app.open !== 'all' && !app.playlist()) app.open = 'all'
    app.tell('playlists')
  }

  app.playlist = (key = app.open) => app.playlists.find(one => one.key === key)

  app.refresh = async () => {
    const answer = await app.call('list')
    app.songs = new Map(answer.tracks.map(song => [song.id, song]))
    app.folders = answer.folders
    app.model = answer.model
    app.waves.again()
    app.covers.again()
    app.tell('songs')
    takeLists(answer)
  }

  app.browse = key => {
    app.open = key
    app.tell('open')
  }

  app.show = view => {
    app.view = view
    document.body.className = view
    app.tell('view')
  }

  // Changes of playlists and songs, one after the other. `args` can be a function: it works out the arguments when its
  // turn comes, after the changes before it, and gives nothing when there is nothing left to do.
  let work = Promise.resolve(), unsaved = null
  app.change = (op, args) => {
    if (app.closing) return Promise.reject(Error('Decks is closing.'))
    const done = work.then(async () => {
      const wanted = typeof args === 'function' ? args() : args
      if (!wanted) return null
      try {
        const answer = await app.call(op, wanted)
        takeLists(answer)
        if ('canUndo' in answer) app.canUndo = answer.canUndo
        if (answer.track) takeSong(answer.track)
        return answer
      } catch (error) {
        unsaved = error
        app.say(error.message)
        // It can have changed somewhere else.
        if (op.startsWith('playlist') || op === 'undo') await app.call('playlists').then(takeLists, () => {})
        throw error
      }
    })
    work = done.catch(() => {})
    return done
  }

  function takeSong(song) {
    if (!app.songs.has(song.id)) return
    app.songs.set(song.id, song)
    app.waves.again(song.id)
    app.tell('song', song.id)
  }

  /* ---------- waveforms and covers ---------- */

  // One request for each song, three at a time. Each part says what it shows now with `want(who, ids)`, and what nobody
  // shows any more is not asked. `first` says whose songs go before the others.
  function cache(what, fetchOne, first, most) {
    const kept = new Map(), pending = new Set(), wants = new Map()
    const capacity = 32 * 1024 * 1024
    let bytes = 0

    function forget(key) {
      bytes -= kept.get(key)?.data?.length || 0
      kept.delete(key)
    }

    async function load(key) {
      pending.add(key)
      const found = await fetchOne(key).catch(error => ({ error: error.message }))
      pending.delete(key)
      forget(key)
      kept.set(key, found)
      bytes += found.data?.length || 0
      while (kept.size > most || (bytes > capacity && kept.size > 1)) forget(kept.keys().next().value)
      app.tell(what, key)
      pump()
    }

    function pump() {
      const order = [...first.map(who => wants.get(who)), ...wants.values()]
      for (const key of order.flatMap(set => [...set ?? []])) {
        if (pending.size >= 3) return
        if (!kept.has(key) && !pending.has(key)) load(key)
      }
    }

    return {
      get: key => kept.get(key),
      want(who, keys) {
        wants.set(who, new Set(keys))
        for (const key of wants.get(who)) {
          const found = kept.get(key)
          if (!found) continue
          // What is shown is the last to go.
          kept.delete(key)
          kept.set(key, found)
        }
        pump()
      },
      // There was none, and now there may be one.
      again(key) {
        for (const one of key ? [key] : [...kept.keys()]) if (!kept.get(one)?.data) forget(one)
        pump()
      },
    }
  }

  // {data, rate}, four bytes for each column: peak, low, mid, high. Or {error}.
  app.waves = cache('wave', async id => {
    const wave = await app.call('wave', { id })
    if (!wave) return { error: 'No waveform' }
    const raw = atob(wave.data), data = new Uint8Array(raw.length)
    for (let i = 0; i < raw.length; i++) data[i] = raw.charCodeAt(i)
    return { data, rate: wave.rate }
  }, ['deck0', 'deck1'], 64)

  // {data}, an address for an image, empty when the song has none.
  app.covers = cache('cover', async id => ({ data: await app.call('cover', { id, side: 192 }) || '' }),
    ['deck0', 'deck1'], 400)

  /* ---------- the decks ---------- */

  const motion = [0, 1].map(() => ({ at: 0, place: 0, speed: 0 }))
  let asking = null, timer = 0, noteSeen = null, answered = 0

  // Where a deck is heard at this moment. The program's place belongs to a moment that has passed, so go on from there
  // with its speed.
  app.place = (deck, at = now()) => {
    const on = app.decks[deck], m = motion[deck], loop = on?.loop
    if (!on) return 0
    let p = m.place + m.speed * Math.min(at - m.at, SILENT) / 1000
    if (loop && m.place < loop.end && p >= loop.end) p = loop.start + (p - loop.start) % (loop.end - loop.start)
    return clamp(p, 0, on.seconds)
  }
  app.moving = deck => !!motion[deck].speed && !!app.decks[deck]

  // The question left at `asked` and the answer came at `at`. The program read its clock in between, most likely halfway.
  function takeState(state, asked) {
    const at = answered = now()
    let changed = !app.state
    state.decks.forEach((on, deck) => {
      const before = app.decks[deck], same = !!before && before.id === on?.id, m = motion[deck]
      changed ||= before?.id !== on?.id
      const guess = same ? app.place(deck, at) : 0
      app.decks[deck] = on
      if (!on) return
      const middle = on.position + on.speed * (at - asked) / 2000
      let off = middle - guess
      if (on.loop) {
        const length = on.loop.end - on.loop.start
        if (Math.abs(off) > length / 2 && Math.abs(off) < length * 1.5) off -= Math.sign(off) * length
      }
      // A small difference is the way of the message, a big one is a jump.
      const small = same && on.speed && m.speed && Math.abs(off) < Math.max(.06, (at - asked) / 1000)
      motion[deck] = { at, place: small ? guess + off * .15 : middle, speed: on.speed }
    })
    app.state = state
    // Each note once. A page that starts again doesn't repeat an old one.
    const { number, text } = state.note
    if (noteSeen !== null && number !== noteSeen && text) app.say(text)
    noteSeen = number
    if (changed) app.tell('decks')
    app.tell('state', asked)
  }

  // One question at a time, 30 in a second.
  app.ask = () => asking ??= (async () => {
    clearTimeout(timer)
    const asked = now()
    let rest = 0
    try { takeState(await app.call('mixState'), asked) } catch { rest = 1000 }
    asking = null
    if (!app.closing) timer = setTimeout(app.ask, Math.max(0, rest || (document.hidden ? 500 : 33) - (now() - asked)))
  })()

  app.press = (deck, press, value, event) => {
    app.active = deck
    // The list and the decks never sound together.
    if (press === 'play' || press === 'cueDown') app.hush()
    const age = event ? clamp(now() - event.timeStamp, 0, 100) : 0
    return app.call('mixPress', { deck, press, value, age }).then(app.ask, error => app.say(error.message))
  }

  // Only the newest place of a control counts, so at most one message leaves for each frame.
  const turns = new Map()
  app.turn = (control, deck, value) => turns.set(control + deck, { control, deck, value })
  app.flush = () => {
    for (const turn of turns.values()) app.call('mixTurn', turn).catch(error => app.say(error.message))
    turns.clear()
  }

  app.load = async (deck, id) => {
    app.active = deck
    // The same object comes twice: when the song is wanted, and when it is there or didn't come, with the error.
    const news = { deck, id, error: null }
    app.tell('load', news)
    try {
      if (!app.state?.open) await app.call('mixOpen')
      await app.call('mixLoad', { deck, id })
    } catch (error) {
      news.error = error.message
      app.say((app.songs.get(id)?.title ?? 'This song') + ': ' + error.message)
    }
    app.tell('loaded', news)
    return app.ask()
  }

  // A short listen to a song of the list, from `start` or from its first beat. `app.hearing` is {id, time} meanwhile.
  app.hearing = null
  app.hear = async (id, start) => {
    const song = app.songs.get(id)
    if (!song) return
    if (app.decks.some(on => on?.busy)) return app.say('A deck is playing. Pause it to listen to a song of the list.')
    try { await decks.player.play(id, start ?? song.grid?.first ?? 0, song.seconds, false) }
    catch (error) { app.say(error.message) }
  }
  app.hush = () => decks.player.stop()

  // A control shows the hand at once. The answers count again when they are newer than the hand.
  app.control = (show, send) => {
    let sent = -Infinity, held = false
    return {
      move(value) { sent = now(); show(value); send(value) },
      hold(on) { held = on; if (!on) sent = now() },
      take(value, asked) { if (!held && asked > sent + SETTLE) show(value) },
    }
  }

  function frame() {
    app.flush()
    app.stale = !!app.state && now() - answered > 2 * SILENT
    app.tell('frame', now())
    requestAnimationFrame(frame)
  }

  /* ---------- begin and end ---------- */

  app.start = async () => {
    for (const [name, begin] of parts) {
      try { begin() } catch (error) {
        console.error(name, error)
        app.say(`A part of the window didn’t start: ${name}.`)
      }
    }
    app.show(app.view)
    decks.on({
      progress: news => app.tell('progress', news),
      song: takeSong,
      listening: news => app.tell('listening', news),
    })
    decks.player.onTime(({ id, time, playing }) => {
      app.hearing = playing ? { id, time } : null
      app.tell('hearing')
    })
    requestAnimationFrame(frame)
    try { await app.refresh() } catch (error) { app.say(error.message) }
    app.ready = true
    app.tell('ready')
    try { await app.call('mixOpen') } catch (error) { app.say(error.message) }
    app.ask()
  }

  // The window waits for this before it closes. A part that still has something to save listens to 'closing'.
  let leaving = null
  window.decksBeforeQuit = () => leaving ??= (async () => {
    app.tell('closing')
    unsaved = null
    app.closing = true
    document.body.inert = true
    try {
      decks.player.stop()
      await app.call('cancel')
      await work
      await app.call('drain')
      if (unsaved) throw unsaved
      const stopped = app.call('mixClose').catch(() => {})
      await Promise.race([stopped, new Promise(done => setTimeout(done, 3000))])
      return true
    } catch (error) {
      app.say(error.message)
      app.closing = false
      document.body.inert = false
      app.ask()
      return false
    } finally { leaving = null }
  })()

  return app
})()
