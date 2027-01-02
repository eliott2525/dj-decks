'use strict'

// Music in. The owner adds folders and songs, in the Mac's panel or dropped on the window. The line in the sidebar says
// how far Decks is with them. Three dialogs belong to it: the folders of the music, the songs without a file, and what
// the library knows of one song. The page names a place only when the program has named it before.
app.part('folders', () => {
  const box = document.getElementById('in')
  const icon = path => `<svg class="icon" viewBox="0 0 22 22" aria-hidden="true"><path d="${path}"/></svg>`
  const FOLDER = icon('M3 6.5a1.5 1.5 0 0 1 1.5-1.5h4l2 2.5h7a1.5 1.5 0 0 1 1.5 1.5v7a1.5 1.5 0 0 1-1.5 1.5h-13a1.5 1.5 0 0 1-1.5-1.5z')
  const MORE = icon('M19 11V9a1.5 1.5 0 0 0-1.5-1.5h-7L8.5 5h-4A1.5 1.5 0 0 0 3 6.5v9A1.5 1.5 0 0 0 4.5 17H11M16.5 14v6M13.5 17h6')
  const ALERT = icon('M11 7v4.5M11 15h.01M19 11a8 8 0 1 1-16 0 8 8 0 0 1 16 0z')
  const NOTE = icon('M8 16V5l10-2v11M8 16a2.6 2.6 0 1 1-5 0 2.6 2.6 0 0 1 5 0ZM18 14a2.6 2.6 0 1 1-5 0 2.6 2.6 0 0 1 5 0Z')
  // The major keys on the wheel, from 1B. The minor one with the same number is three half tones below.
  const NOTES = ['C', 'Db', 'D', 'Eb', 'E', 'F', 'Gb', 'G', 'Ab', 'A', 'Bb', 'B']
  // The name of the stage in the program.
  const STAGES = { Scanning: 'Finding music', Analysing: 'Preparing', Preparing: 'Preparing' }
  // So long a look may take that nobody asked for before the sidebar speaks of it.
  const QUIET = 700
  // Between two looks that nobody asked for, and between two lists while a long look goes on.
  const AGAIN = 15000, LISTS = 4000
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
  // What only the owner can repair. Nothing stands there while all is well.
  const [missing, refused] = ['missing', 'refused'].map(id =>
    app.element(`<button id="${id}" tabindex="0" aria-haspopup="dialog" hidden>${ALERT}<span class="cut"></span></button>`, box))
  const add = app.element(`<button id="add" tabindex="0">${MORE}<span class="cut">Add music</span></button>`, box)
  const [words, how, toggle, far] = job.children
  // The keys stay where they were, so the space bar is still Play.
  box.onmousedown = event => event.preventDefault()

  // `calls` are the looks that haven't answered, and `asked` those of them that the owner waits for. `halted`: the owner
  // pressed Pause.
  const run = { calls: 0, asked: 0, stage: '', done: 0, total: 0, since: 0, listening: false, halted: false }
  // How many songs Decks hasn't finished, the songs without a file, and how many files the last music had that Decks
  // can't use, until somebody has looked at them.
  let waiting = 0, gone = [], fresh = 0
  // What the program said last about the places of the music.
  let music = { folders: [], files: [], missing: [] }, troubles = []
  let looked = 0, listed = 0, speaks = 0
  const sheets = []

  function drawLine() {
    clearTimeout(speaks)
    const quiet = run.stage && !run.asked && app.now() - run.since < QUIET
    if (quiet) speaks = setTimeout(drawLine, QUIET)
    const part = run.stage && run.total ? run.done / run.total : null
    const now = run.stage ? quiet ? '' : run.stage : run.listening ? 'Preparing' : run.halted ? 'Paused' : ''
    text(words, now)
    text(how, run.stage ? run.total ? `${count(run.done)} of ${count(run.total)}` : ''
      : !waiting ? '' : run.listening ? songs(waiting) + ' left' : `${songs(waiting)} ${waiting === 1 ? 'waits' : 'wait'}`)
    far.hidden = part === null
    far.style.setProperty('--is', part ?? 0)
    far.setAttribute('aria-valuenow', Math.round((part ?? 0) * 100))
    if (run.asked && run.stage) sheets.find(one => one.isOpen())?.note(run.stage + '…')
    const goes = run.halted && !run.stage && !run.listening
    text(toggle, goes ? 'Continue' : 'Pause')
    toggle.setAttribute('aria-label', goes ? 'Continue preparing music' : 'Pause preparing music')
    job.hidden = !now
    text(spoken, quiet ? '' : run.stage || (run.listening ? 'Preparing' : run.halted ? 'Paused' : ''))
    drawFirst()
  }

  press(toggle, () => {
    if (run.halted && !run.stage && !run.listening) return quietly()
    run.halted = true
    app.call('cancel').catch(error => app.say(error.message))
  })

  // Songs on a disk that isn't connected come back with it.
  app.away = id => music.missing.some(one => one.id === id && one.away)
  const lost = () => music.missing.filter(one => !one.away && app.songs.get(one.id)?.available === false)

  // Counts what there is to do, not more than four times in a second: while Decks prepares, songs change all the time.
  let tallies = 0, came = false
  const tally = () => { tallies ||= setTimeout(addUp, 250) }
  function addUp() {
    tallies = 0
    const before = gone.join()
    waiting = 0
    gone = []
    for (const song of app.songs.values()) {
      if (!song.available) gone.push(song.id)
      else if (song.waiting) waiting++
    }
    drawLine()
    drawTrouble()
    // A song can leave and come back between two counts, and then only the last answer about the places is wrong.
    const unknown = () => {
      const known = new Set(music.missing.map(one => one.id))
      return asking || gone.some(id => !known.has(id))
    }
    if (gone.join() !== before ? gone.length || sheets.some(one => one.isOpen()) : came && gone.length && unknown()) ask()
    came = false
    redraw()
  }

  function drawTrouble() {
    const n = lost().length
    text(missing.lastChild, files(n) + ' missing')
    missing.hidden = !n
    text(refused.lastChild, files(fresh) + ' can’t be used')
    refused.hidden = !fresh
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
      const before = JSON.stringify(music.missing)
      music = answer
      // The list says of each one whether its disk is there.
      if (JSON.stringify(music.missing) !== before) app.tell('missing')
      drawTrouble()
      drawFirst()
    }, error => { if (sheets.some(one => one.isOpen())) say(error.message) }).then(() => {
      asking = null
      redraw()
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
    if (asked) sheets.find(one => one.isOpen())?.note('')
    if (answer || trouble) {
      run.stage = ''
      looked = app.now()
      if (answer?.look) take(answer)
      if (asked || trouble || answer.look?.changed) await list()
    }
    tally()
    drawLine()
    if (sheets.some(one => one.isOpen())) ask()
    if (trouble && asked) say(trouble.message)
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
      fresh = places.isOpen() ? 0 : bad.length
      drawTrouble()
      const said = []
      if (found.new) said.push(`${songs(found.new)} added.`)
      else if (!bad.length) said.push(nothing)
      if (bad.length === 1) {
        const why = reason(bad[0])
        said.push(`“${last(bad[0].place)}” can’t be used: ${why[0].toLowerCase() + why.slice(1)}.`)
      }
      else if (bad.length) said.push(`${files(bad.length)} can’t be used.`)
      const away = found.troubles.find(one => one.kind === 'away')
      if (away) said.push(`“${last(away.place)}” isn’t there now. Is its disk connected?`)
      say(said.join(' '))
    }, 60)
  }

  async function bring(op, args) {
    run.halted = false
    const answer = await look(op, args)
    if (answer) tell(answer, 'All of this is in Decks already.')
    return answer
  }
  // The panel lay between two clicks when it was dismissed, so the next one is no double-click.
  const choose = async () => { if (!await bring('choose')) clicked.at = -SAME }
  press(add, choose)
  addEventListener('decks-open', choose)

  // Finder holds something over the window, or it was dropped. The native part keeps the paths for the program.
  const over = app.element('<div id="drop" aria-hidden="true" hidden><p>Drop to add to Decks</p></div>', document.body)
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
  // Whoever comes back from the browser or from Finder may have new songs in a folder that Decks knows. Nobody has to ask
  // for it.
  const idle = () => app.ready && !app.closing && !run.halted && !run.calls && !run.listening
  addEventListener('focus', () => { if (idle() && !busy() && app.now() - looked > AGAIN) quietly() })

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
          ? ['No songs yet', troubles.some(one => one.kind === 'file') ? 'Decks can’t use the files in your folders.' : 'There is no music in your folders.',
            ...troubles.some(one => one.kind === 'file') ? ['Show why', () => places.open()] : ['Choose a folder…', choose]]
          : ['Add your music', 'Choose a folder, or drop songs here. Your files stay where they are.', 'Choose a folder…', choose]
    text(head, now[0])
    text(more, now[1])
    button.hidden = !now[2]
    text(button, now[2] ?? '')
    press(button, now[3])
  }

  /* ---------- what is wrong with a file ---------- */

  const WHY = [
    [/iCloud/, 'In iCloud, and not on this Mac', 'Download them in Finder. Decks then finds them by itself.'],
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

  /* ---------- the dialogs ---------- */

  // `key` finds the same button again after its place was drawn again.
  function button(name, key, act, label) {
    const element = app.element('<button tabindex="0"></button>')
    element.textContent = name
    element.dataset.key = key
    if (label) element.setAttribute('aria-label', label)
    press(element, act)
    return element
  }

  const redraw = () => { for (const one of sheets) one.draw() }
  // Where the hand looks: at the foot of the dialog that is open, or at the top of the window. `back`: Undo brings it back.
  function say(words, back = '') {
    const one = sheets.find(one => one.isOpen())
    if (one) one.note(words, !!back)
    else app.say(back ? `${words} ⌘Z brings ${back} back.` : words)
  }

  // `state` is all that `compose` shows, and `compose` gives {title, about, parts, more}: the parts of the body, and the
  // buttons before Done.
  function sheet(id, state, compose) {
    const root = app.element(`<dialog id="${id}" class="dialog have" aria-labelledby="${id}title" tabindex="-1">
      <header><h1 id="${id}title"></h1><p></p></header><div class="body"></div>
      <footer><p><span role="status"></span></p></footer></dialog>`, document.body)
    const [header, body, foot] = root.children, [title, about] = header.children, line = foot.firstChild
    const undo = button('Undo', 'undo', () => { note(''); app.change('undo', {}).then(ask, () => {}) }), done = button('Done', 'done', shut)
    done.className = 'main'
    line.append(undo)
    let late = false, pressed = false, drawn = '', from = null, since = 0

    const isOpen = () => root.open
    function open() {
      for (const one of sheets) one.close()
      from = document.activeElement
      note('')
      root.showModal()
      since = app.now()
      draw(true)
      body.scrollTop = 0
      root.focus({ preventScroll: true })
      ask()
    }
    function shut() { root.close() }
    root.addEventListener('close', () => {
      // The browser queues close. Tab may already have moved on from the opener.
      if (root.open || !from || from === document.body) return
      const active = document.activeElement
      if (active && active !== document.body && active !== from && !root.contains(active)) return
      // The opener disappears when the last missing file comes back.
      const target = from.getClientRects().length ? from : from.closest('#side') ? add : document.getElementById('list')
      target.focus({ preventScroll: true })
    })

    function note(words, back = false) {
      text(line.firstChild, words)
      undo.hidden = !back
    }

    function draw(now) {
      if (!isOpen()) return
      const active = document.activeElement
      // A list of keys that is open would close under the hand, and a button that is pressed would do nothing.
      late = !now && (pressed || active?.tagName === 'SELECT' && root.contains(active))
      if (late) return
      // While Decks prepares, this is asked four times in a second, and mostly nothing here is different.
      const next = JSON.stringify(state())
      if (!now && next === drawn) return
      drawn = next
      const key = root.contains(active) ? active.dataset.key : null, at = body.scrollTop
      const { title: name, about: more = '', parts, more: buttons = [] } = compose()
      text(title, name)
      text(about, more)
      about.hidden = !more
      body.replaceChildren(...parts)
      body.hidden = !parts.length
      foot.replaceChildren(line, ...buttons, done)
      body.scrollTop = at
      if (key) (root.querySelector(`[data-key="${CSS.escape(key)}"]`) ?? root).focus({ preventScroll: true })
    }

    // A click leaves the keys where they were.
    root.onmousedown = event => { if (!event.target.closest('select')) event.preventDefault() }
    // The keys belong to the dialog, only Undo goes on.
    root.onkeydown = event => {
      if (event.target === root && event.key === 'Enter') shut()
      if (!(event.metaKey || event.ctrlKey) || event.key.toLowerCase() !== 'z') event.stopPropagation()
    }
    // Nothing gets lost here, so a press beside it closes it, and the decks are free again. The second
    // half of a double-click that opened it doesn't.
    root.addEventListener('pointerdown', ({ clientX: x, clientY: y }) => {
      if (app.now() - since < SAME) return
      const { left, right, top, bottom } = root.getBoundingClientRect()
      if (x < left || x > right || y < top || y > bottom) shut()
    })
    body.addEventListener('focusout', () => { if (late) setTimeout(() => draw(true)) })
    body.addEventListener('pointerdown', () => { pressed = true })
    // After the click that belongs to it.
    const released = () => { pressed = false; if (late) setTimeout(draw) }
    for (const what of ['pointerup', 'pointercancel', 'blur']) addEventListener(what, released, true)
    const one = { open, close: shut, isOpen, draw, note }
    sheets.push(one)
    return one
  }

  /* pieces */

  function row(picture, name, more, actions = [], path = '') {
    const element = app.element('<div class="entry"><div class="grow"><b class="cut"></b><small></small></div></div>')
    const [grow] = element.children
    element.prepend(picture)
    text(grow.firstChild, name)
    text(grow.lastChild, more.trim()) // a song may have no artist
    if (path) grow.title = path
    element.append(...actions)
    return element
  }
  const folderIcon = () => app.element(`<span class="cover">${FOLDER}</span>`)

  // The cover of a song. It comes when it is read.
  function cover(id) {
    const element = app.element(`<span class="cover" data-cover="${id}">${NOTE}</span>`)
    fillCover(element)
    return element
  }
  function fillCover(element) {
    const found = app.covers.get(element.dataset.cover)
    if (found?.data) element.replaceChildren(Object.assign(new Image(), { src: found.data, alt: '' }))
  }
  app.on('cover', id => { for (const element of document.querySelectorAll(`.have [data-cover="${CSS.escape(id)}"]`)) fillCover(element) })
  const covers = ids => app.covers.want('folders', ids)

  // How many rows each long list has, and which parts are unfolded, until the dialog opens again.
  let most = {}
  function some(key, all, draw) {
    const shown = most[key] ?? 30, rows = all.slice(0, shown).map(draw)
    if (all.length > shown) {
      const rest = button(`Show more of ${count(all.length)}`, 'more ' + key, () => { most[key] = shown + 100; for (const one of sheets) one.draw(true) })
      rest.className = 'rest'
      rows.push(rest)
    }
    return rows
  }
  // `rows` makes them when it is unfolded: there can be thousands.
  function fold(key, words, rows) {
    const element = app.element('<details><summary></summary></details>')
    element.firstChild.textContent = words
    element.firstChild.dataset.key = 'sum ' + key
    let filled = false
    const fill = () => { if (!filled) { filled = true; element.append(...rows()) } }
    element.open = !!most['fold ' + key]
    if (element.open) fill()
    element.ontoggle = () => { most['fold ' + key] = element.open; if (element.open) fill() }
    return element
  }
  function names(all) {
    const element = document.createElement('ul')
    for (const [line, hint] of all.slice(0, 200)) app.element('<li></li>', element).append(Object.assign(document.createElement('span'), { textContent: line, title: hint }))
    if (all.length > 200) app.element('<li></li>', element).textContent = `and ${count(all.length - 200)} more`
    return element
  }

  /* ---------- a place, or a song, that isn't where it was ---------- */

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
      // What was wrong there was found again in the new place.
      troubles = troubles.filter(one => !inside(one.place, place))
      ask()
    }
    if (app.songs.get(id)?.available) say(place ? `“${last(place)}” is back.` : `“${name}” is back.`)
    else if (!answer.stopped) say(`“${name}” isn’t there. Choose another place.`)
  }

  async function takeOut(all) {
    const single = all.length === 1, name = title(all[0])
    const answer = await once(all, ids => app.change('takeOut', { ids }))
    if (!answer) return
    say(`${single ? `“${name}”` : songs(answer.songs)} removed.`, single ? 'it' : 'them')
    ask()
  }

  // Another song can have the name of its file now, and then the library knows no place for it.
  const was = ({ places }) => places?.length ? `Was in ${short(around(places[0]))}` : 'Decks doesn’t know where it was.'
  const repair = (id, name = title(id)) => [button('Find…', 'find ' + id, () => find(id), `Find ${name}`),
    button('Remove', 'out ' + id, () => takeOut([id]), `Remove ${name}`)]

  const absent = sheet('absentSongs', () => [lost(), lost().map(one => app.songs.get(one.id).title)], () => {
    const all = lost(), n = all.length
    // One row for each folder that they were in. Whoever finds one of its songs finds them all.
    const parts = groups(all, one => one.places.length ? around(one.places[0]) : '').flatMap(([place, group]) => {
      const single = one => {
        const { title, artist } = app.songs.get(one.id)
        return row(cover(one.id), title, `${artist}\n${was(one)}`, repair(one.id, title), one.places[0])
      }
      if (!place || group.length === 1) return some('lost', group, single)
      const name = last(place), top = row(folderIcon(), name, `${songs(group.length)}\n${was(group[0])}`, [
        button('Find…', 'findall ' + place, () => find(group[0].id), `Find the songs from ${name}`),
        button('Remove', 'outall ' + place, () => takeOut(group.map(one => one.id)), `Remove the songs from ${name}`)], place)
      return [top, fold('lost ' + place, 'Show songs', () => some('lost ' + place, group, single))]
    })
    covers(all.slice(0, 100).map(one => one.id))
    return { title: n ? files(n) + ' missing' : 'No files missing', parts,
      about: !n ? '' : n === 1 ? 'It was moved, renamed or deleted. Find it, or remove the song from Decks.'
        : 'They were moved, renamed or deleted. Find them, or remove the songs from Decks.',
      more: parts.length > 1 && groups(all, one => one.places.length ? around(one.places[0]) : one.id).length > 1
        ? [button('Remove all', 'every', () => takeOut(lost().map(one => one.id)))] : [] }
  })

  /* ---------- the folders ---------- */

  // The place that is about to be removed.
  let leaving = null

  const forget = place => once([place], async () => {
    leaving = null
    // A look that goes on would bring it back. The AI model gives way by itself.
    const went = run.stage
    if (went) {
      await app.call('cancel').catch(() => {})
      while (run.calls) await new Promise(next => setTimeout(next, 50))
    }
    const name = music.files.find(one => one.place === place)?.id
    const words = `“${name ? title(name) : last(place)}” removed. Add it again, and all is as it was.`
    const answer = await app.change('leave', { place }).catch(() => null)
    if (answer) {
      troubles = troubles.filter(one => !inside(one.place, place))
      say(words)
    }
    await ask()
    if (went) quietly()
  })

  // What Decks can't use, in words, with what helps.
  function unusable(all, key) {
    const parts = [], bad = all.filter(one => one.kind === 'file')
    if (bad.length) {
      parts.push(fold('bad ' + key, files(bad.length) + ' can’t be used', () => groups(bad, reason).flatMap(([name, some]) => {
        const words = app.element('<p><b></b> <span></span></p>')
        words.firstChild.textContent = `${name}.`
        words.lastChild.textContent = kind(some[0])[2] ?? ''
        return [words, names(some.map(({ place, why }) => [last(place), `${short(place)}\n${why}`]))]
      })))
    }
    for (const [place, lines] of groups(all.filter(one => one.kind === 'line'), one => one.place)) {
      parts.push(fold(place, `${songs(lines.length)} of “${last(place)}” can’t be found`, () => [names(lines.map(({ why }) => [why, place]))]))
    }
    return parts
  }

  function folder({ place, songs: n, there, waits }) {
    const waiting = music.missing.filter(one => one.folder === place), name = last(place)
    if (leaving === place) {
      const sure = app.element('<div class="alarm"><div><b></b><p></p></div><div class="do"></div></div>')
      sure.querySelector('b').textContent = `Remove “${name}” from Decks?`
      sure.querySelector('p').textContent = `${n ? `${songs(n)} ${n === 1 ? 'leaves' : 'leave'} the library. ` : ''}Your files stay on the disk.`
      const yes = button('Remove', 'sure ' + place, () => forget(place))
      yes.className = 'main'
      sure.lastChild.append(yes, button('Cancel', 'leave ' + place, () => { leaving = null; places.draw(true) }))
      return [sure]
    }
    const state = !there ? `Not connected${waiting.length ? `. ${songs(waiting.length)} ${waiting.length === 1 ? 'waits' : 'wait'} for it` : ''}`
      : waits && !n ? 'Not looked through yet' : songs(n)
    return [row(folderIcon(), name, `${state}\n${short(place)}`, [
      ...!there && waiting.length ? [button('Find…', 'find ' + place, () => find(waiting[0].id, place), `Find the folder ${name}`)] : [],
      button('Remove', 'leave ' + place, () => { leaving = place; places.draw(true) }, `Remove the folder ${name}`)], place),
    ...unusable(troubles.filter(one => inside(one.place, place)), place)]
  }

  const places = sheet('musicFolders', () => [music, troubles, app.model, music.files.map(({ id }) => app.songs.get(id)?.title)], () => {
    const parts = music.folders.flatMap(folder)
    const alone = music.files.filter(({ id }) => app.songs.has(id))
    if (alone.length) {
      parts.push(row(app.element(`<span class="cover">${NOTE}</span>`), 'Single songs', `${songs(alone.length)}\nAdded without a folder`), fold('alone', 'Show songs', () => {
        covers(alone.slice(0, 100).map(one => one.id))
        return some('alone', alone, ({ place, id }) => row(cover(id), title(id), short(around(place)), [
          button('Remove', 'leave ' + place, () => forget(place), `Remove ${title(id)}`)], place))
      }))
    }
    parts.push(...unusable(troubles.filter(one => !music.folders.some(({ place }) => inside(one.place, place))), 'other'))
    if (app.ready && !app.model) parts.push(app.element('<p>This copy of Decks is incomplete, so new songs get no first beat. Install Decks again.</p>'))
    return { title: 'Music folders', parts,
      about: music.folders.length ? 'New songs in these folders appear in Decks by themselves.' : 'There are none yet. Add one, and its songs appear in Decks by themselves.',
      more: [button('Add music…', 'add', choose)] }
  })

  function showPlaces() {
    leaving = null
    most = {}
    fresh = 0
    drawTrouble()
    places.open()
    // Whoever looks here is perhaps waiting for a song that isn't in the list yet.
    if (idle()) quietly()
  }
  // For the button beside the folders in the sidebar.
  app.sources = showPlaces
  press(refused, showPlaces)
  press(missing, () => { most = {}; absent.open() })

  /* ---------- one song ---------- */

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
    select.onchange = () => correct(song.id, 'key', select.value)
    return select
  }
  const correct = (id, field, value) => once([field + id], () => app.change('edit', { id, field, value }).then(tally))

  // A line with its name on the left. `what` is words, or elements.
  function fact(name, ...what) {
    const element = app.element('<div class="fact-of"><span></span><div></div></div>')
    element.firstChild.textContent = name
    element.lastChild.append(...what)
    return element
  }

  let shown = null
  const song = () => app.songs.get(shown)
  const info = sheet('songInfo', () => [song(), music.missing.find(one => one.id === shown)], () => {
    const { id, title, artist, album, seconds, key, keyEdited, grid, gridEdited, available, waiting, review, issues } = song()
    const at = music.missing.find(one => one.id === id), unready = waiting === 'analysis'
    const small = words => Object.assign(document.createElement('small'), { textContent: words })
    covers([id])
    const parts = [row(cover(id), title, `${artist}\n${album ?? ''}`)]
    parts[0].classList.add('song')
    if (!available) {
      parts.push(fact('File', at?.away ? `On “${last(at.folder)}”, which isn’t connected` : 'Missing', small(at ? at.away ? '' : was(at) : ''), ...at?.away ? [] : repair(id, title)))
    }
    // What is wrong with the sound itself. What Decks isn't sure about is no question for the owner.
    else if (FAULTS.includes(review)) parts.push(fact('File', review === 'Analysis failed' ? 'Not prepared' : review, small(issues[0] ?? '')))
    parts.push(fact('Time', app.clock(seconds)),
      fact('BPM', grid ? String(+grid.bpm.toFixed(2)) : unready ? 'Not prepared yet' : 'No steady beat found', small(gridEdited ? 'Set by you' : grid || unready ? '' : 'Set it with Grid on a deck')),
      available && !unready ? fact('Key', keys(song()), ...keyEdited ? [button('Reset', 'reset ' + id, () => correct(id, 'resetKey'), 'Back to the key that Decks found')] : [], small(keyEdited ? 'Set by you' : ''))
        : fact('Key', key ?? 'Unknown'))
    return { title, parts }
  })
  app.on('songs', () => { if (info.isOpen() && !song()) info.close() })

  // What the library knows of one song, and its key to correct. For the menu of a song.
  app.about = id => {
    if (!app.songs.has(id)) return
    shown = id
    info.open()
  }
})
