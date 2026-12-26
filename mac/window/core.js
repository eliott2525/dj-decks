'use strict'

// What the parts of the window share: the songs, the playlists, and the decks as the program last described them.
// A part registers with `app.part(name, begin)`. It reads `app`, sends commands with it, and hears what changed with
// `app.on(what, fn)`. It never touches the elements of another part. README.md lists all of it.
const app = (() => {
  // An older answer never moves a control back.
  const SETTLE = 150
  // After so long without an answer, the picture stops. It must not show music that may have ended.
  const SILENT = 1000
  // An answer about the decks can get lost. After so long the window asks again.
  const LOST = 3000
  // So long the last changes have when the owner quits.
  const SAVING = 5000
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
    // The song that is on its way to each deck, by id.
    loading: [null, null],
    // Why the last song that was wanted didn't come, for each deck.
    refused: [null, null],
    // The decks don't answer, so what the window shows of them can be old.
    stale: false,
    // Why the library couldn't be read, or null.
    failed: null,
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
  // Gives the answer, or `late` when it takes longer than `most` milliseconds.
  const within = (answer, most, late) => {
    let timer
    const end = new Promise(done => { timer = setTimeout(done, most, late) })
    return Promise.race([answer, end]).finally(() => clearTimeout(timer))
  }

  let quiet = 0, held = false, later = ''
  // What the owner must read first is held. What comes meanwhile is said after it.
  // A long title would hide what is said about it.
  app.short = (title, most = 48) => title.length > most ? title.slice(0, most - 1).trimEnd() + '…' : title
  app.say = (words, hold = false) => {
    words &&= words.replace(/“([^”]+)”/g, (_, title) => `“${app.short(title)}”`)
    if (held && !hold) { later = words; return }
    const box = document.getElementById('say')
    box.textContent = words
    box.hidden = !words
    held = hold
    later = ''
    clearTimeout(quiet)
    // Long enough to read it.
    quiet = setTimeout(() => {
      box.hidden = true
      held = false
      if (later) app.say(later)
    }, app.clamp(70 * (words?.length ?? 0), 4000, hold ? Infinity : 7000))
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
    const gone = app.open !== 'all' && !app.playlist()
    if (gone) app.open = 'all'
    app.tell('playlists')
    if (gone) app.tell('open')
  }

  app.playlist = (key = app.open) => app.playlists.find(one => one.key === key)

  // The program answers a list, a change and its news about single songs in one line. So whatever comes after this answer
  // is newer than it, and a song that the page doesn't know yet is in the next list.
  async function read() {
    let answer
    try { answer = await app.call('list') } catch (error) {
      app.failed = error.message
      app.tell('songs')
      throw error
    }
    app.failed = null
    app.songs = new Map(answer.tracks.map(song => [song.id, song]))
    app.folders = answer.folders
    app.model = answer.model
    app.playlists = answer.playlists
    app.waves.again()
    app.covers.again()
    app.tell('songs')
    takeLists(answer)
    if (app.ready) return
    app.ready = true
    app.tell('ready')
  }

  // Changes and lists go one after the other. A player can have corrected a song, and a change that is made from what the
  // page still shows would take that back. So a change waits for the list that is on its way.
  let work = Promise.resolve()
  app.refresh = () => {
    const done = read(), there = done.catch(() => {})
    work = work.then(() => there)
    return done
  }

  app.browse = key => {
    app.open = key
    app.tell('open')
  }

  app.show = view => {
    app.view = view
    // Other parts have classes there too.
    document.body.classList.remove('one', 'two', 'music')
    document.body.classList.add(view)
    app.tell('view')
  }

  // Changes of playlists and songs, one after the other. `args` can be a function: it works out the arguments when its
  // turn comes, after the changes before it, and gives nothing when there is nothing left to do.
  let unsaved = null
  app.change = (op, args) => {
    if (app.closing) {
      const late = Promise.reject(Error('Decks is closing.'))
      // Whoever doesn't listen to it has done nothing wrong.
      late.catch(() => {})
      return late
    }
    const done = work.then(async () => {
      const wanted = typeof args === 'function' ? args() : args
      if (!wanted) return null
      try {
        const answer = await app.call(op, wanted)
        takeLists(answer)
        if ('canUndo' in answer) app.canUndo = answer.canUndo
        if (answer.track) takeSong(answer.track)
        // So many songs came or went.
        if ('songs' in answer) await app.refresh()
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
    for (const one of [app.waves, app.covers, app.pictures]) one.again(song.id)
    app.tell('song', song.id)
  }

  /* ---------- waveforms and covers ---------- */

  // One request for each song, three at a time. Each part says what it shows now with `want(who, ids)`, and what nobody
  // shows any more is not asked. `first` says whose songs go before the others. A waveform belongs to its sound and stays
  // the same. What is in the file, such as a cover, `changes`: the old one is shown until the new one is there.
  function cache(what, fetchOne, first, most, changes = false) {
    const kept = new Map(), pending = new Set(), wants = new Map(), old = new Set()
    const capacity = 32 * 1024 * 1024
    let bytes = 0

    function forget(key) {
      bytes -= kept.get(key)?.data?.length || 0
      kept.delete(key)
    }

    async function load(key) {
      pending.add(key)
      old.delete(key)
      const found = await fetchOne(key).catch(error => kept.get(key) ?? { error: error.message })
      pending.delete(key)
      const same = kept.has(key) && kept.get(key).data === found.data
      forget(key)
      kept.set(key, found)
      bytes += found.data?.length || 0
      for (const one of [...kept.keys()]) {
        if (kept.size <= most && bytes <= capacity) break
        // What somebody shows stays. It would be asked again at once, and push out the next one, without an end.
        if (![...wants.values()].some(set => set.has(one))) forget(one)
      }
      if (!same) app.tell(what, key)
      pump()
    }

    function pump() {
      const order = [...first.map(who => wants.get(who)), ...wants.values()].flatMap(set => [...set ?? []])
      // What is missing comes before what may only be old.
      for (const due of [key => !kept.has(key), key => old.has(key)]) for (const key of order) {
        if (pending.size >= 3) return
        if (due(key) && !pending.has(key)) load(key)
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
      // There was none, and now there may be one. Or there is another one now.
      again(key) {
        for (const one of key ? [key] : [...kept.keys()]) {
          if (!kept.get(one)?.data) forget(one)
          else if (changes) old.add(one)
        }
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
    ['deck0', 'deck1'], 400, true)

  // The same, sharp enough for the wall of covers.
  app.pictures = cache('picture', async id => ({ data: await app.call('cover', { id, side: 400 }) || '' }), [], 120, true)

  /* ---------- the decks ---------- */

  const motion = [0, 1].map(() => ({ at: 0, place: 0, speed: 0 }))
  let asking = null, following = null, timer = 0, noteSeen = null, answered = 0, trouble = ''
  // When the question left that had the newest answer so far.
  let newest = -Infinity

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

  async function look() {
    clearTimeout(timer)
    const asked = now()
    let rest = 0
    // An answer that nobody waits for any more can still come. It counts when no newer one was there first.
    const answer = app.call('mixState').then(state => {
      if (asked < newest) return
      newest = asked
      trouble = ''
      takeState(state, asked)
    })
    try { await within(answer, LOST) } catch (error) {
      trouble = error.message
      rest = 1000
    }
    asking = null
    if (!app.closing) timer = setTimeout(app.ask, Math.max(0, rest || (document.hidden ? 500 : 33) - (now() - asked)))
  }

  // One question at a time, 30 in a second. The answer to one that has left already can be older than the hand. So who
  // asks meanwhile gets the next one.
  app.ask = () => {
    if (!asking) return asking = look()
    return following ??= asking.then(() => {
      following = null
      return app.ask()
    })
  }

  app.press = (deck, press, value, event) => {
    app.active = deck
    // The list and the decks never sound together in the room. In the headphones they do.
    if (press === 'play' || press === 'cueDown') decks.player.stop()
    // What the hand turned before comes first.
    app.flush()
    const age = event ? clamp(now() - event.timeStamp, 0, 100) : 0
    // A tempo slider presses often, and its control knows where the hand is.
    return app.call('mixPress', { deck, press, value, age })
      .then(() => press === 'tempo' ? undefined : app.ask(), error => app.say(error.message))
  }

  // Only the newest place of a control counts, so at most one message leaves for each frame.
  const turns = new Map()
  app.turn = (control, deck, value) => turns.set(control + deck, { control, deck, value })
  app.flush = () => {
    for (const turn of turns.values()) app.call('mixTurn', turn).catch(error => app.say(error.message))
    turns.clear()
  }

  const wishes = [0, 0]
  app.load = async (deck, id) => {
    const wish = ++wishes[deck], newest = () => wish === wishes[deck]
    app.active = deck
    app.loading[deck] = id
    app.refused[deck] = null
    app.tell('loading', deck)
    try {
      if (!app.state?.open) await app.call('mixOpen')
      if (newest()) await app.call('mixLoad', { deck, id })
    } catch (error) {
      // The hand has chosen another song meanwhile. A deck that plays says so by itself, about any song.
      const title = app.short(app.songs.get(id)?.title ?? 'This song')
      if (newest()) app.refused[deck] = error.message
      // The deck says it itself, when it can be seen.
      if (newest() && deck === 1 && app.view === 'one') app.say(app.decks[deck]?.busy ? error.message : title + ': ' + error.message)
    }
    // Whoever hears that it is there finds it in `app.decks`.
    await app.ask()
    if (!newest()) return
    app.loading[deck] = null
    app.tell('loading', deck)
  }

  // A short listen to a song of the list, from `start` or from its first beat. `app.hearing` is {id, time} meanwhile.
  // While a deck plays, the song is in the headphones and never in the room: the program refuses when they have no way of
  // their own. `beside` is that listen, and `since` is when the program began with it.
  app.hearing = null
  let beside = null, hears = 0

  app.hear = async (id, start) => {
    const song = app.songs.get(id)
    if (!song) return
    const wish = ++hears, from = start ?? song.grid?.first ?? 0
    try {
      if (!app.decks.some(on => on?.busy)) {
        // The program lets nobody else play until this one has ended.
        if (beside) await leave()
        if (wish === hears) await decks.player.play(id, from, song.seconds, false)
        return
      }
      decks.player.stop()
      beside = { id, since: Infinity }
      const began = await app.call('mixHear', { id, start: from })
      if (wish !== hears) return
      if (began) beside.since = now()
      else ended()
    } catch (error) {
      if (wish !== hears) return
      ended()
      app.say(error.message)
    }
  }

  app.hush = () => {
    hears++
    decks.player.stop()
    if (beside) leave()
  }

  function leave() {
    ended()
    return app.call('mixHush').catch(() => {})
  }

  function ended() {
    beside = null
    if (!app.hearing) return
    app.hearing = null
    app.tell('hearing')
  }

  // Only an answer to a question that is newer than the listen knows it.
  app.on('state', asked => {
    if (!beside || asked < beside.since) return
    const { hear } = app.state
    if (hear?.id !== beside.id) return ended()
    beside.at = now()
    beside.place = hear.position + hear.speed * (beside.at - asked) / 2000
    beside.speed = hear.speed
  })
  app.on('frame', at => {
    if (!beside?.at) return
    app.hearing = { id: beside.id, time: beside.place + beside.speed * Math.min(at - beside.at, SILENT) / 1000 }
    app.tell('hearing')
  })
  addEventListener('decks-audio-error', event => app.say(event.detail))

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
    const stale = !!app.state && !app.closing && now() - answered > 2 * SILENT
    if (stale !== app.stale) {
      app.stale = stale
      app.say(stale ? trouble || 'The decks don’t answer. What you see of them may be old. If it stays like this, quit Decks and open it again.' : '')
      app.tell('stale')
    }
    app.tell('frame', now())
    requestAnimationFrame(frame)
  }

  // Nothing is drawn while nobody looks, and the clocks of the page go slowly.
  document.addEventListener('visibilitychange', () => {
    if (document.hidden) return app.flush()
    answered = now()
    app.ask()
  })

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
    // WebKit can start this page again while the decks play on. So they come first, and a long list can't hold them up.
    // The first look also comes before the output opens, which can have something to say.
    app.ask().then(() => app.call('mixOpen')).then(app.ask, error => app.say(error.message))
    await app.refresh().catch(error => app.say(error.message))
  }

  // Escape closes a dialog at once, but it lets go of the keys a few milliseconds later. A key that comes in between is meant
  // for the window: Space plays.
  addEventListener('keydown', event => {
    if (!event.target.closest?.('dialog:not([open])')) return
    event.stopImmediatePropagation()
    event.target.blur()
    if (!document.body.dispatchEvent(new KeyboardEvent('keydown', event))) event.preventDefault()
  }, true)

  // The window waits for this before it closes. A part that still has something to save, such as a name that is being
  // typed, listens to 'closing' and calls `app.change` at once.
  let leaving = null, gaveUp = -Infinity
  window.decksBeforeQuit = () => leaving ??= (async () => {
    app.tell('closing')
    unsaved = null
    app.closing = true
    document.body.inert = true
    try {
      decks.player.stop()
      const saved = (async () => {
        await app.call('cancel')
        await work
        await app.call('drain')
        return true
      })()
      // Something hangs. The owner hears it once and can use the window again. Who quits again soon after wants to leave.
      if (!await within(saved, SAVING, false) && now() - gaveUp > 60000) {
        gaveUp = now()
        throw Error('Decks is still saving. Wait a moment and quit again. The second time it closes in any case.')
      }
      if (unsaved) throw unsaved
      await within(app.call('mixClose').catch(() => {}), 3000)
      return true
    } catch (error) {
      // Whoever wants to quit needs these words more than any others.
      app.say(error.message, true)
      app.closing = false
      document.body.inert = false
      // Nobody has asked the decks meanwhile, so they weren't silent.
      answered = now()
      app.ask()
      return false
    } finally { leaving = null }
  })()

  return app
})()
