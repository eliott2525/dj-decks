'use strict'

// Music in. The owner adds folders and songs, in the Mac's panel or dropped on the window. The line in the sidebar says
// how far Decks is with them. "Folders" shows where the music is, the songs without a file, the songs to check, and the
// files that Decks can't use. The page names a place only when the program has named it before, and never makes one up.
app.part('folders', () => {
  const box = document.getElementById('in')
  const icon = path => `<svg class="icon" viewBox="0 0 22 22" aria-hidden="true"><path d="${path}"/></svg>`
  const CLOSE = icon('M6 6l10 10M16 6L6 16'), BACK = icon('M13 5l-6 6 6 6')
  const FOLDER = icon('M3 6.5a1.5 1.5 0 0 1 1.5-1.5h4l2 2.5h7a1.5 1.5 0 0 1 1.5 1.5v7a1.5 1.5 0 0 1-1.5 1.5h-13a1.5 1.5 0 0 1-1.5-1.5z')
  // The major keys on the wheel, from 1B. The minor one with the same number is three half tones below.
  const NOTES = ['C', 'Db', 'D', 'Eb', 'E', 'F', 'Gb', 'G', 'Ab', 'A', 'Bb', 'B']
  // The name of the stage in the program.
  const STAGES = { Scanning: 'Finding music', Analysing: 'Preparing', Preparing: 'Preparing' }
  // So long a look may take that nobody asked for before the sidebar speaks of it.
  const QUIET = 700
  // Between two looks that nobody asked for, and between two lists while a long look goes on.
  const AGAIN = 60000, LISTS = 4000
  // What is wrong with these isn't for the owner to repair.
  const FAULTS = ['Cut short', 'Damaged audio', 'Analysis failed']

  const count = n => n.toLocaleString('en')
  const songs = n => count(n) + (n === 1 ? ' song' : ' songs')
  const files = n => count(n) + (n === 1 ? ' file' : ' files')
  const text = (element, words) => { if (element.textContent !== words) element.textContent = words }
  const last = path => path.slice(path.lastIndexOf('/') + 1) || path
  const around = path => path.slice(0, path.lastIndexOf('/')) || '/'
  const short = path => path.replace(/^\/Users\/[^/]+(?=\/|$)/, '~')
  const inside = (path, place) => path === place || path.startsWith(place + '/')
  const busy = () => app.decks.some(on => on?.busy)
  const title = id => app.songs.get(id)?.title ?? 'This song'
  // By this name, in the order in which the names come.
  function groups(all, name) {
    const found = new Map()
    for (const one of all) found.set(name(one), [...found.get(name(one)) ?? [], one])
    return [...found]
  }

  // A double-click is one click. Its second half would ask twice, or meet the button of the next song, which moved up.
  const SAME = 500
  let clicked = { at: -SAME, x: 0, y: 0 }
  function press(element, act) {
    element.onclick = ({ detail, timeStamp: at, clientX: x, clientY: y }) => {
      const second = detail && at - clicked.at < SAME && Math.hypot(x - clicked.x, y - clicked.y) < 6
      if (detail) clicked = { at, x, y }
      if (!second) act()
    }
  }
  // The songs, places and answers of changes that the program hasn't answered yet. Nothing is asked for twice.
  const sending = new Set()
  async function once(names, change) {
    const mine = names.filter(name => !sending.has(name))
    if (!mine.length) return null
    for (const name of mine) sending.add(name)
    try { return await change(mine) } catch { return null } finally { for (const name of mine) sending.delete(name) }
  }

  /* ---------- the sidebar ---------- */

  // It stands above the button, which stays: more music can be added while the first is prepared.
  const job = app.element(`<div id="progress" class="job" role="group" aria-label="New music" hidden><span class="cut"></span><small class="cut"></small>
    <button class="quiet" tabindex="0"></button><div class="line" role="progressbar" aria-label="Music that is prepared" aria-valuemin="0" aria-valuemax="100"></div></div>`, box)
  // Only where a new part begins. A screen reader would read each number.
  const spoken = app.element('<p class="unseen" role="status"></p>', box)
  const [add, open, note] = app.element(`<div class="pair"><button id="add" tabindex="0">${FOLDER}<span class="cut">Add music</span></button>
    <button id="folders" tabindex="0" aria-haspopup="dialog" aria-expanded="false">Folders</button>
    <button id="missing" tabindex="0" aria-haspopup="dialog" hidden></button></div>`, box).children
  const [words, how, toggle, far] = job.children

  // `calls` are the looks that haven't answered, and `asked` those of them that the owner waits for. `halted`: the owner
  // pressed Stop.
  const run = { calls: 0, asked: 0, stage: '', done: 0, total: 0, since: 0, listening: false, halted: false }
  // Songs that Decks hasn't finished, that the owner can check, and that only have a fault. Songs without a file.
  let waiting = 0, doubts = [], faults = [], gone = []
  // What the program said last about the places of the music.
  let music = { folders: [], files: [], missing: [] }, troubles = []
  let looked = 0, listed = 0, speaks = 0

  function drawLine() {
    clearTimeout(speaks)
    const quiet = run.stage && !run.asked && app.now() - run.since < QUIET
    if (quiet) speaks = setTimeout(drawLine, QUIET)
    const part = run.stage && run.total ? run.done / run.total : null
    const now = run.stage ? quiet ? '' : run.stage : run.listening ? 'Listening' : run.halted ? 'Stopped' : ''
    text(words, now)
    text(how, run.stage ? run.total ? `${count(run.done)} of ${count(run.total)}` : ''
      : !waiting ? '' : run.listening ? songs(waiting) + ' left' : `${songs(waiting)} ${waiting === 1 ? 'waits' : 'wait'}`)
    far.hidden = part === null
    far.style.setProperty('--is', part ?? 0)
    far.setAttribute('aria-valuenow', Math.round((part ?? 0) * 100))
    const goes = run.halted && !run.stage && !run.listening
    text(toggle, goes ? 'Go on' : 'Stop')
    toggle.setAttribute('aria-label', goes ? 'Go on preparing music' : 'Stop preparing music')
    toggle.title = goes ? '' : 'Decks goes on from here later'
    job.hidden = !now
    text(spoken, quiet ? '' : run.stage || (run.listening ? 'Listening to new songs' : run.halted ? 'Stopped' : ''))
    drawFirst()
  }

  press(toggle, () => {
    if (run.halted && !run.stage && !run.listening) return quietly()
    run.halted = true
    app.call('cancel').catch(error => app.say(error.message))
  })

  // Counts what there is to do, not more than four times in a second: while Decks prepares, songs change all the time.
  let tallies = 0, came = false
  const tally = () => { tallies ||= setTimeout(addUp, 250) }
  function addUp() {
    tallies = 0
    const before = gone.join(), asked = doubts.join()
    waiting = 0
    doubts = []
    faults = []
    gone = []
    for (const song of app.songs.values()) {
      if (!song.available) gone.push(song.id)
      else if (song.waiting) waiting++
      if (!song.available || !song.issues.length) continue
      if (questions(song).length) doubts.push(song.id)
      else if (FAULTS.includes(song.review)) faults.push(song.id)
    }
    drawLine()
    drawCount()
    // A song can leave and come back between two counts, and then only the last answer about the places is wrong.
    const unknown = () => {
      const known = new Set(music.missing.map(one => one.id))
      return asking || gone.some(id => !known.has(id))
    }
    if (gone.join() !== before ? gone.length || panel.isOpen() : came && gone.length && unknown()) ask()
    came = false
    panel.draw()
    question.draw()
    if (doubts.join() !== asked) app.tell('doubts')
  }

  function drawCount() {
    // Songs on a disk that isn't connected come back with it. The list itself counts the songs to check.
    const n = music.missing.filter(one => !one.away && app.songs.get(one.id)?.available === false).length
    text(note, files(n) + ' missing')
    note.title = n === 1 ? 'Find it, or take its song out' : 'Find them, or take their songs out'
    note.hidden = !n
  }

  let asking = null, afresh = false
  // Where the music is. Only one question at a time, because the program looks at every file for it. What changed
  // meanwhile may be missing in the answer, so then it asks once more.
  function ask() {
    if (asking) {
      afresh = true
      return asking
    }
    return asking = app.call('music').then(answer => {
      music = answer
      drawCount()
      drawFirst()
    }, error => { if (panel.isOpen()) app.say(error.message) }).then(() => {
      asking = null
      panel.draw()
      if (!afresh) return
      afresh = false
      return ask()
    })
  }

  const list = () => {
    listed = app.now()
    return app.refresh().catch(error => app.say(error.message))
  }

  /* ---------- looks ---------- */

  // One look of the program, from the question to its answer. Null when the panel was dismissed.
  async function look(op, args, asked = true) {
    run.calls++
    if (asked) run.asked++
    let answer = null, trouble = null
    try { answer = await app.call(op, args) } catch (error) { trouble = error }
    run.calls--
    if (asked) run.asked--
    if (answer || trouble) {
      run.stage = ''
      looked = app.now()
      if (answer?.look) take(answer)
      if (asked || trouble || answer.look?.changed) await list()
    }
    tally()
    drawLine()
    if (panel.isOpen()) ask()
    if (trouble && asked) app.say(trouble.message)
    return answer
  }

  // What went wrong with files stays until a later look has been in the same place.
  function take({ stopped, look: { places, troubles: found } }) {
    const old = troubles.filter(one => one.kind === 'line' ? stopped : one.kind === 'file' && !places.some(place => inside(one.place, place)))
    const known = new Set(old.map(one => one.kind + one.place + one.why))
    troubles = [...old, ...found.filter(one => one.kind !== 'away' && !known.has(one.kind + one.place + one.why))]
  }

  function quietly() {
    run.halted = false
    return look('continue', { look: true }, false)
  }

  // Two questions that became one look have the same answer. It is said once.
  let news = 0
  function tell(answer, nothing) {
    clearTimeout(news)
    news = setTimeout(() => {
      const found = answer.look, bad = found?.troubles.filter(one => one.kind === 'file') ?? []
      if (answer.stopped || !found) return
      const said = []
      if (found.new) said.push(`${songs(found.new)} added.`)
      else if (!bad.length) said.push(nothing)
      if (bad.length === 1) {
        const why = reason(bad[0])
        said.push(`“${last(bad[0].place)}” can’t be used: ${why[0].toLowerCase() + why.slice(1)}.`)
      }
      else if (bad.length) said.push(`${files(bad.length)} can’t be used. “Folders” says why.`)
      const away = found.troubles.find(one => one.kind === 'away')
      if (away) said.push(`“${last(away.place)}” isn’t there now. Is its disk connected?`)
      app.say(said.join(' '))
    }, 60)
  }

  async function bring(op, args) {
    run.halted = false
    const answer = await look(op, args)
    if (answer) tell(answer, 'Decks has all of this music already.')
    return answer
  }
  // The panel lay between two clicks when it was dismissed, so the next one is no double-click.
  const choose = async () => { if (!await bring('choose')) clicked.at = -SAME }
  press(add, choose)
  addEventListener('decks-open', choose)

  // Finder holds something over the window, or it was dropped. The native part keeps the paths for the program.
  const over = app.element('<div id="drop" aria-hidden="true" hidden><p>Drop it to add the music</p></div>', document.body)
  addEventListener('decks-over', event => { over.hidden = !event.detail })
  decks.on({ dropped: () => { over.hidden = true; bring('dropped') } })

  app.on('progress', ({ stage, done, total }) => {
    // A copy to a stick has stages of its own. The looks wait for it, and Stop would stop the copy.
    if (!STAGES[stage]) {
      run.stage = ''
      return drawLine()
    }
    const next = STAGES[stage], begins = next !== run.stage
    if (!run.stage) run.since = app.now()
    Object.assign(run, { stage: next, done, total })
    drawLine()
    // The new songs are in the library now, and each of them says when it is ready.
    if (begins && next === 'Preparing') list()
    // A first look can take minutes. A long list takes a moment of the page, and that must not stop two moving waveforms.
    else if (run.asked && done && app.now() - listed > LISTS && !busy()) list()
  })
  app.on('listening', ({ on, error }) => {
    run.listening = on
    if (error) app.say(error)
    drawLine()
  })
  app.on('song', tally)
  app.on('songs', () => { came = true; tally() })
  // After quitting in the middle, it goes on where it was. It also finds what is new in the folders.
  app.on('ready', quietly)
  // Whoever comes back from the browser or from Finder may have new songs in a folder that Decks knows.
  addEventListener('focus', () => {
    if (app.ready && !app.closing && !run.halted && !run.calls && !run.listening && !busy() && app.now() - looked > AGAIN) quietly()
  })

  /* ---------- the place of the list, as long as there are no songs ---------- */

  const first = app.element(`<section id="first" aria-label="Add music" hidden><div class="nothing">${FOLDER}<h2></h2><p></p><button class="main" tabindex="0"></button></div></section>`, document.body)
  // The part with the songs can put it somewhere else.
  app.first = first

  function drawFirst() {
    const [, head, more, button] = first.firstElementChild.children
    first.hidden = !(app.failed || app.ready && !app.songs.size)
    // It lies on the list, and neither a key nor a screen reader gets to what is under it.
    document.getElementById('music').inert = !first.hidden
    if (first.hidden) return
    const now = app.failed ? ['The library didn’t open', app.failed, 'Try again', list]
      : run.stage ? ['Looking through your music', 'Your songs appear here in a moment.']
        : app.folders.length || music.files.length || troubles.length
          ? ['No songs yet', troubles.some(one => one.kind === 'file') ? 'Decks can’t use the files that it found.' : 'There is no music in the folders that Decks knows.',
            ...troubles.some(one => one.kind === 'file') ? ['Show why', () => panel.open()] : ['Choose a folder…', choose]]
          : ['Add your music', 'Choose a folder with songs, or drop one here. Decks finds the beats and the key of each song. Your files stay where they are.', 'Choose a folder…', choose]
    text(head, now[0])
    text(more, now[1])
    button.hidden = !now[2]
    text(button, now[2] ?? '')
    press(button, now[3])
  }

  /* ---------- what is wrong with a file ---------- */

  const WHY = [
    [/iCloud/, 'In iCloud, and not on this Mac', 'Download them in Finder, and look for new music.'],
    [/kind of music file|isn't music, or/, 'A kind of file that Decks can’t play', 'It plays MP3, AAC, ALAC, FLAC, WAV and AIFF.'],
    [/playlist file needs/, 'A playlist without its songs', 'Add the folder that it is in.'],
    [/isn't music/, 'Not music'],
    [/begins with a dot/, 'Hidden, because the name begins with a dot', 'Give them another name.'],
    [/link/, 'A link to another place', 'Add that place itself.'],
    [/isn't there/, 'Not there any more'],
    [/folder can't be read/, 'A folder that Decks may not open', 'Allow it in System Settings, under Privacy & Security, Files and Folders.'],
    [/can't be read/, 'Can’t be read', 'Check the disk that they are on.'],
    [/no sound|is empty/, 'Without any sound'],
    [/damaged|sample/, 'Damaged', 'Download or copy them again.'],
  ]
  // Its name says that Decks plays it, and what is in it doesn't.
  const EMPTY = [null, 'Damaged, or without music in it', 'Download or copy them again.']
  const kind = ({ why, place }) => /isn't music, or/.test(why) && /\.(mp3|m4a|aac|flac|wav|aiff?)$/i.test(place) ? EMPTY
    : WHY.find(([sign]) => sign.test(why)) ?? [null, 'Can’t be used']
  const reason = trouble => kind(trouble)[1]

  /* ---------- the questions about a song ---------- */

  const BEATS = 'Decks isn’t sure. Listen on a deck: each line must be on a beat.'
  // What the program says, the short words for the list, the question, and what helps to answer it. `right`: Decks has
  // an answer that the owner can confirm. A first beat that it doesn't know stays a question of its own.
  const ASKS = [
    { sign: /key may be wrong/, note: 'Check key', about: 'key', right: true, ask: 'Is the key right?', help: 'Decks isn’t sure. A wrong key only changes which songs seem to fit.' },
    { sign: /beats may be wrong/, note: 'Check beats', about: 'beats', right: true, ask: 'Are the beat lines right?', help: BEATS },
    { sign: /bar may be wrong/, note: 'Check first beat', about: 'beats', right: true, ask: 'Is the first beat of the bar right?', help: 'Decks isn’t sure. Listen on a deck: the strong lines must be on the first beat.' },
    { sign: /bar is unknown/, note: 'Set first beat', about: 'beats', ask: 'Where does the bar begin?', help: 'Decks found the beats, and not the first one of the bar. Set it on a deck.' },
    { sign: /No steady beat/, note: 'No beats', about: 'beats', ask: 'Does this song have a steady beat?', help: 'Decks found none. Without beat lines it plays all the same. You can set them on a deck.' },
    { sign: /different decoder/, note: 'Check beats', about: 'beats', right: true, ask: 'Are your beat lines still right?', help: 'You corrected them with another version of Decks. Listen on a deck: each line must be on a beat.' },
    { sign: /disagree about the beats/, note: 'Check beats', ask: 'Two devices disagree', help: 'This song has other beat lines on another device of yours.' },
    { sign: /disagree about the key/, note: 'Check key', ask: 'Two devices disagree', help: 'This song has another key on another device of yours.' },
  ]
  // Damage isn't a question.
  const questions = song => song?.available && song.waiting !== 'analysis'
    ? song.issues.flatMap(issue => ASKS.find(one => one.sign.test(issue)) ?? []) : []

  // `key` finds the same button again after its place was drawn again.
  function button(name, key, act, label) {
    const element = app.element('<button tabindex="0"></button>')
    element.textContent = name
    element.dataset.key = key
    if (label) element.setAttribute('aria-label', label)
    press(element, act)
    return element
  }

  function keys(song) {
    const select = app.element('<select tabindex="0"><option value="" disabled>Unknown</option><optgroup label="Minor"></optgroup><optgroup label="Major"></optgroup></select>')
    for (const [n, group] of [...select.querySelectorAll('optgroup')].entries()) {
      for (let number = 1; number < 13; number++) {
        // 8B is C, and one step on the wheel is a fifth.
        const major = ((number - 8) * 7 % 12 + 12) % 12, note = NOTES[n ? major : (major + 9) % 12] + (n ? '' : 'm')
        group.append(new Option(`${note} · ${number}${n ? 'B' : 'A'}`, number + (n ? 'B' : 'A')))
      }
    }
    select.value = song.wheel ?? ''
    select.dataset.key = 'key ' + song.id
    select.setAttribute('aria-label', 'Key of ' + song.title)
    select.onchange = () => setKey(song.id, select.value)
    return select
  }
  const correct = (id, field, value) => app.change('edit', { id, field, value }).then(tally, () => {})
  const confirm = (id, field, value) => once([field + id], () => correct(id, field, value))
  const setKey = (id, value) => correct(id, value ? 'key' : 'resetKey', value)

  // An empty deck before one with a song, and one that plays only when both do. The core says no then.
  const free = () => app.decks[0]?.busy || app.decks[0] && !app.decks[1] && app.view !== 'one' ? 1 : 0
  function openOn(id, deck) {
    if (deck === undefined || app.decks[deck]?.busy) deck = free()
    // The library has no room for the tools of the decks, and one deck shows only the first.
    if (app.view === 'music' || deck && app.view === 'one') app.show('two')
    app.load(deck, id)
  }

  function answers(song, about, right, deck) {
    const { id, title, key, grid } = song
    if (about === 'key') {
      return [keys(song), ...right && key ? [button('It’s ' + key, 'right key ' + id, () => confirm(id, 'key', song.wheel), `The key of ${title} is ${key}`)] : []]
    }
    return [button(deck === undefined ? 'Look on a deck' : 'Look on deck ' + 'AB'[deck], 'deck ' + id, () => openOn(id, deck), `Look at the beat lines of ${title} on a deck`),
      ...right && grid ? [button('It’s right', 'right beats ' + id, () => confirm(id, 'grid', grid), `The beat lines of ${title} are right`)] : []]
  }

  // The keys belong to what is open, and not to the decks. Only while nothing in it was chosen, the space bar is Play.
  function holds(root, shut) {
    // A click leaves the keys where they were.
    root.onmousedown = event => { if (!event.target.closest('select')) event.preventDefault() }
    root.onkeydown = event => {
      if (event.key === 'Escape') shut()
      else if (event.target === root || event.metaKey || event.ctrlKey || event.key === 'Tab') return
      event.stopPropagation()
    }
  }

  // One question about a song, at the words in the list that say it.
  const question = (() => {
    const root = app.element('<div id="question" class="pop" role="dialog" tabindex="-1" hidden></div>', document.body)
    let id = null, at = null

    function shut() {
      if (id === null) return
      const had = root.contains(document.activeElement)
      root.hidden = true
      at.setAttribute('aria-expanded', false)
      id = null
      if (had && at.isConnected) at.focus({ preventScroll: true })
    }
    function draw() {
      if (id === null) return
      const song = app.songs.get(id), [one] = questions(song)
      if (!one) return shut()
      if (root.dataset.asks === id + one.ask + song.wheel) return
      root.dataset.asks = id + one.ask + song.wheel
      const [head, help, line] = ['h2', 'p', 'div'].map(name => document.createElement(name))
      head.textContent = one.ask
      help.textContent = one.help
      line.className = 'entry'
      if (one.about) line.append(...answers(song, one.about, one.right, free()))
      const main = line.querySelector(one.about === 'key' ? 'button' : '[data-key^="deck "]')
      main?.classList.add('main')
      if (one.about === 'beats') main.addEventListener('click', shut)
      root.setAttribute('aria-label', one.ask)
      root.replaceChildren(head, help, ...one.about ? [line] : [])
    }
    function show(song, element) {
      const again = id === song
      shut()
      if (again || !questions(app.songs.get(song)).length) return
      id = song
      at = element
      root.hidden = false
      delete root.dataset.asks
      draw()
      at.setAttribute('aria-expanded', true)
      const place = at.getBoundingClientRect(), mine = root.getBoundingClientRect()
      const below = place.bottom + 6 + mine.height < innerHeight - 8
      root.style.left = app.clamp(place.left, 8, innerWidth - mine.width - 8) + 'px'
      root.style.top = (below ? place.bottom + 6 : Math.max(8, place.top - 6 - mine.height)) + 'px'
      root.focus({ preventScroll: true })
    }
    holds(root, shut)
    addEventListener('pointerdown', event => { if (id !== null && !root.contains(event.target) && !at.contains(event.target)) shut() }, true)
    addEventListener('wheel', event => { if (!root.contains(event.target)) shut() }, { passive: true, capture: true })
    addEventListener('resize', shut)
    for (const what of ['open', 'view']) app.on(what, shut)
    return { show, draw }
  })()

  // For the list: which songs have a question, in short words, and the question itself at an element of a row.
  app.doubts = () => doubts
  app.doubt = id => questions(app.songs.get(id))[0]?.note ?? null
  app.question = question.show

  /* ---------- the panel ---------- */

  const panel = (() => {
    const root = app.element(`<div id="have" role="dialog" aria-label="Folders" tabindex="-1" hidden>
      <header><button tabindex="0" class="bare quiet back" aria-label="Back to all folders">${BACK}</button><h2></h2>
        <button tabindex="0" class="bare quiet" aria-label="Close">${CLOSE}</button></header><div class="body"></div></div>`, document.body)
    const [back, head, close] = root.firstElementChild.children, body = root.lastElementChild
    // The song that is shown alone, the place that is about to be forgotten, and how many rows each list has.
    let one = null, leaving = null, most = {}, from = null, late = false, pressed = false, drawn = ''

    const isOpen = () => !root.hidden

    function show(id = null, lost = false) {
      if (!isOpen()) from = document.activeElement
      one = id
      leaving = null
      most = {}
      root.hidden = false
      open.setAttribute('aria-expanded', true)
      draw(true)
      const to = lost && body.querySelector('.lost')
      body.scrollTop = to ? to.offsetTop - body.offsetTop : 0
      root.focus({ preventScroll: true })
      ask()
    }

    function shut() {
      if (!isOpen()) return
      const had = root.contains(document.activeElement)
      root.hidden = true
      open.setAttribute('aria-expanded', false)
      // The words about missing files are gone after the last one.
      if (had) (from !== document.body && from?.getClientRects().length ? from : open).focus({ preventScroll: true })
    }

    /* pieces */

    function row(name, more, actions = [], path = '') {
      const element = app.element('<div class="have"><div><b></b><small></small></div><p></p></div>')
      element.querySelector('b').textContent = name
      element.querySelector('small').textContent = more.trim() // a song may have no artist
      if (path) element.firstElementChild.title = path
      element.lastElementChild.append(...actions)
      return element
    }

    function part(name, about, rows) {
      const element = app.element('<section><h3></h3></section>')
      element.firstElementChild.textContent = name
      if (about) app.element('<p class="about"></p>', element).textContent = about
      element.append(...rows)
      return element
    }

    // A long list grows when somebody wants to see more of it.
    function some(key, all, draw) {
      const shown = most[key] ?? 30, rows = all.slice(0, shown).map(draw)
      if (all.length > shown) {
        const rest = button(`Show more of ${count(all.length)}`, 'more ' + key, () => { most[key] = shown + 100; redraw() })
        rest.className = 'rest'
        rows.push(rest)
      }
      return rows
    }

    /* places */

    const forget = place => once([place], async () => {
      leaving = null
      // A look that goes on would bring it back. The AI model gives way by itself.
      const went = run.stage
      if (went) {
        await app.call('cancel').catch(() => {})
        while (run.calls) await new Promise(next => setTimeout(next, 50))
      }
      const answer = await app.change('leave', { place }).catch(() => null)
      if (answer) {
        troubles = troubles.filter(one => !inside(one.place, place))
        const n = answer.songs
        app.say(`“${last(place)}” is forgotten${n ? `, with ${songs(n)}` : ''}. Add it again, and all is as it was.`)
      }
      await ask()
      if (went) quietly()
    })

    // The same music, in a place with another name. `id` is one of the songs from there.
    async function find(id, place) {
      run.halted = false
      // Without a title in it, a song has the name of its file, and that can be another one now.
      const name = title(id)
      const answer = await look('choose', { find: id })
      if (!answer) return
      await ask()
      const left = place && music.folders.find(one => one.place === place)
      // Nothing is missing there any more, so nobody needs the old place.
      if (left && !left.there && !music.missing.some(one => one.folder === place)) {
        await app.change('leave', { place }).catch(() => {})
        ask()
      }
      if (app.songs.get(id)?.available) app.say(place ? `Found again: “${last(place)}”.` : `“${name}” is back.`)
      else if (!answer.stopped) app.say(`“${name}” isn’t there. Choose another place.`)
    }

    async function takeOut(all) {
      const single = all.length === 1, name = title(all[0])
      const answer = await once(all, ids => app.change('takeOut', { ids }))
      if (!answer) return
      app.say(`${single ? `“${name}”` : songs(answer.songs)} taken out. ⌘Z brings ${single ? 'it' : 'them'} back.`)
      ask()
    }

    function folder({ place, songs: n, there, waits }) {
      const lost = music.missing.filter(one => one.folder === place)
      if (leaving === place) {
        const sure = app.element('<div class="alarm"><div><b></b><p></p></div><div class="do"></div></div>')
        sure.querySelector('b').textContent = `Forget “${last(place)}”?`
        sure.querySelector('p').textContent = `${n ? songs(n) + ' leave' + (n === 1 ? 's' : '') + ' Decks. ' : ''}The files stay on the disk, and Decks remembers your playlists and corrections.`
        const yes = button('Forget', 'sure ' + place, () => forget(place))
        yes.className = 'main'
        sure.lastElementChild.append(yes, button('Keep', 'leave ' + place, () => { leaving = null; redraw() }))
        return sure
      }
      const state = !there ? `Not there now. ${lost.length ? `${songs(lost.length)} ${lost.length === 1 ? 'waits' : 'wait'} for it. ` : ''}Connect its disk, or find the folder.`
        : waits && !n ? 'Waits for its first look' : songs(n)
      return row(last(place), `${short(place)}\n${state}`, [
        ...!there && lost.length ? [button('Find', 'find ' + place, () => find(lost[0].id, place), `Find the folder ${last(place)}`)] : [],
        button('Forget', 'leave ' + place, () => { leaving = place; redraw() }, `Forget the folder ${last(place)}`)], place)
    }

    const single = ({ place, id }) => row(title(id), short(place), [
      button('Forget', 'leave ' + place, () => forget(place), `Forget ${title(id)}`)], place)

    /* songs without a file */

    // Another song can have the name of its file now, and then the library knows no place for it.
    const NOWHERE = 'Decks doesn’t know where it was. Its file may hold another song now.'
    function lost({ id, places }) {
      const song = app.songs.get(id)
      return row(song.title, `${song.artist}\n${places.length ? 'It was ' + last(places[0]) : NOWHERE}`, [
        button('Find', 'find ' + id, () => find(id), `Find ${song.title}`),
        button('Take out', 'out ' + id, () => takeOut([id]), `Take ${song.title} out of the library`)], places[0])
    }

    function missing() {
      const all = music.missing.filter(one => !one.away && app.songs.get(one.id)?.available === false)
      if (!all.length) return []
      const rows = groups(all, one => one.places.length ? around(one.places[0]) : '').flatMap(([place, group]) => {
        if (!place) return some('lost', group, lost)
        const top = row(short(place), '', group.length < 2 ? [] : [
          button('Find all', 'findall ' + place, () => find(group[0].id), `Find the songs that were in ${last(place)}`),
          button('Take all out', 'outall ' + place, () => takeOut(group.map(one => one.id)), `Take all songs that were in ${last(place)} out of the library`)], place)
        top.classList.add('group')
        return [top, ...some('lost ' + place, group, lost)]
      })
      const section = part(`${songs(all.length)} without a file`, all.length === 1
        ? 'It stays in your playlists, with all corrections. When you put the file back or find it, the song plays again.'
        : 'They stay in your playlists, with all corrections. When you put a file back or find it, the song plays again.', rows)
      section.className = 'lost'
      return [section]
    }

    /* songs to check */

    function check(id) {
      const song = app.songs.get(id), asked = questions(song)
      return row(song.title, `${song.artist}\n${song.issues.join(' ')}`, [
        ...asked.some(one => one.about === 'key') ? answers(song, 'key', true) : [],
        ...asked.some(one => one.about === 'beats') ? answers(song, 'beats', asked.every(one => one.about !== 'beats' || one.right)) : []])
    }

    /* files that can't be used */

    function bad() {
      const parts = [], unusable = groups(troubles.filter(one => one.kind === 'file'), reason)
      const playlists = groups(troubles.filter(one => one.kind === 'line'), one => one.place)
      const fold = (key, words, more, lines) => {
        const element = app.element('<details><summary></summary><ul></ul></details>')
        element.dataset.key = 'fold ' + key
        element.open = !!most['fold ' + key]
        element.ontoggle = () => { most['fold ' + key] = element.open }
        element.firstElementChild.textContent = words
        element.firstElementChild.dataset.key = 'sum ' + key
        if (more) element.lastElementChild.before(app.element('<p class="about"></p>'))
        if (more) element.children[1].textContent = more
        element.lastElementChild.append(...lines.slice(0, 200).map(([line, hint]) => {
          const item = document.createElement('li')
          item.textContent = line
          item.title = hint
          return item
        }))
        if (lines.length > 200) app.element('<li></li>', element.lastElementChild).textContent = `and ${count(lines.length - 200)} more`
        return element
      }
      if (unusable.length) {
        parts.push(part('Files that Decks can’t use', '', unusable.map(([name, all]) =>
          fold(name, `${files(all.length)} · ${name}`, kind(all[0])[2], all.map(({ place, why }) => [short(place), why])))))
      }
      if (playlists.length) {
        parts.push(part('Playlist files with songs that aren’t there', '', playlists.map(([place, all]) =>
          fold(place, `${last(place)} · ${songs(all.length)}`, '', all.map(({ why }) => [why, place])))))
      }
      return parts
    }

    /* everything */

    function alone() {
      const song = app.songs.get(one), at = music.missing.find(each => each.id === one)
      const rows = []
      if (!song.available) {
        rows.push(row('The file is missing', at?.away ? `It is in ${short(at.folder)}, and that isn’t connected now.` : at?.places.length ? `It was in ${short(at.places[0])}` : NOWHERE, [
          button('Find', 'find ' + one, () => find(one)), ...at && !at.away ? [button('Take out', 'out ' + one, () => takeOut([one]))] : []], at?.places[0]))
      }
      rows.push(row('Key', song.keyEdited ? 'You have set it' : song.key ? 'Decks found it' : song.waiting === 'analysis' ? 'Decks still looks for it' : 'Decks found none',
        song.available ? [keys(song), ...song.keyEdited ? [button('Reset', 'reset ' + one, () => confirm(one, 'resetKey'), 'Back to the key that Decks found')] : []] : []))
      rows.push(row('Beats', song.gridEdited ? 'You have set them' : song.grid ? `${+song.grid.bpm.toFixed(2)} BPM, found by Decks` : 'Decks found none', song.available ? answers(song, 'beats', !song.gridEdited && questions(song).some(one => one.about === 'beats' && one.right)) : []))
      const issues = song.available ? song.issues : []
      return [part(song.artist, issues.join(' '), rows)]
    }

    function whole() {
      const folders = music.folders.map(folder)
      if (!folders.length && !music.files.length) folders.push(app.element('<p class="about">Decks knows no folder yet.</p>'))
      const buttons = app.element('<p class="do"></p>')
      buttons.append(button('Add music', 'add', choose), button('Look for new music', 'look', async () => {
        run.halted = false
        const answer = await look('resume')
        if (answer) tell(answer, 'There is no new music in your folders.')
      }))
      buttons.lastElementChild.disabled = !!run.asked || !music.folders.length && !music.files.length
      const parts = [part('Where your music is', '', [...folders, buttons])]
      const alone = music.files.filter(({ id }) => app.songs.has(id))
      if (alone.length) parts.push(part(`${songs(alone.length)} added one by one`, '', some('alone', alone, single)))
      parts.push(...missing())
      if (doubts.length) {
        parts.push(part(`${songs(doubts.length)} to check`, doubts.length === 1 ? 'Decks isn’t sure about this one. It plays all the same.' : 'Decks isn’t sure about these. They play all the same.', some('doubts', doubts.filter(id => app.songs.has(id)), check)))
      }
      if (faults.length) {
        parts.push(part(`${songs(faults.length)} with a fault in the file`, 'Another copy of the file may be whole.', some('faults', faults.filter(id => app.songs.has(id)),
          id => row(title(id), `${app.songs.get(id).artist}\n${app.songs.get(id).issues.join(' ')}`))))
      }
      parts.push(...bad())
      if (!app.model) parts.push(part('The listening model is missing', 'This copy of Decks came without it, so new songs don’t get their first beat of the bar by themselves.', []))
      return parts
    }

    function draw(now) {
      if (!isOpen()) return
      const active = document.activeElement
      // A list of keys that is open would close under the hand, and a button that is pressed would do nothing.
      late = !now && (pressed || active?.tagName === 'SELECT' && root.contains(active))
      if (late) return
      if (one && !app.songs.has(one)) one = null
      // While Decks prepares, this is asked four times in a second, and mostly nothing here is different.
      const about = id => { const song = app.songs.get(id); return [id, song.title, song.issues, song.wheel, song.keyEdited] }
      // The answer about the missing songs can come before the list that has them again.
      const lost = music.missing.map(one => app.songs.get(one.id)?.available)
      const next = JSON.stringify([music, lost, troubles, gone, !!run.asked, app.model, doubts.length, faults.length,
        ...one ? [app.songs.get(one)] : [...doubts.slice(0, most.doubts ?? 30), ...faults.slice(0, most.faults ?? 30)].filter(id => app.songs.has(id)).map(about)])
      if (!now && next === drawn) return
      drawn = next
      const key = root.contains(active) ? active.dataset.key : null, at = body.scrollTop
      back.hidden = !one
      text(head, one ? title(one) : 'Folders')
      root.setAttribute('aria-label', head.textContent)
      body.replaceChildren(...one ? alone() : whole())
      body.scrollTop = at
      if (key) (body.querySelector(`[data-key="${CSS.escape(key)}"]`) ?? root).focus({ preventScroll: true })
    }
    const redraw = () => draw(true)

    back.onclick = () => show()
    close.onclick = shut
    body.addEventListener('focusout', () => { if (late) setTimeout(redraw) })
    body.addEventListener('pointerdown', () => { pressed = true })
    // After the click that belongs to it.
    const released = () => { pressed = false; if (late) setTimeout(draw) }
    for (const what of ['pointerup', 'pointercancel', 'blur']) addEventListener(what, released, true)
    holds(root, shut)
    // The decks stay free: a song can be repaired there while this list is open.
    addEventListener('pointerdown', event => {
      if (event.target.closest('#music, #side') && !event.target.closest('#in')) shut()
    }, true)
    return { open: show, close: shut, draw, isOpen }
  })()

  press(open, () => panel.isOpen() ? panel.close() : panel.open())
  press(note, () => panel.open(null, true))
  // What the library knows of one song, and its key to correct. For the menu of a song.
  app.about = id => { if (app.songs.has(id)) panel.open(id) }
})
