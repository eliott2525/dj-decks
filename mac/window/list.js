'use strict'

// The songs of the open playlist, as a list or as a wall of covers, and the search.
app.part('list', () => {
  const ROW = 58
  // A cover on the wall is at least so wide. Around it is room for the title and the buttons.
  const TILE = 168, BESIDE = 36, BELOW = 30, WORDS = 86, TOP = 6, LEFT = 8
  // So many rows above and below the screen are ready before the hand gets there.
  const MORE = { list: 8, covers: 1 }
  // How long the bars may be drawn in one picture, in milliseconds, and in how many rows, because they can be drawn a
  // moment after they are asked for. The rest comes with the next one.
  const DRAW = 4, DRAWS = 8
  const SORTS = { title: 'Title', artist: 'Artist', bpm: 'BPM', key: 'Key', added: 'Date added' }
  // Only a fault in the file, which the owner can't repair here.
  const FAULTS = ['Cut short', 'Damaged audio', 'Analysis failed']
  const solid = path => `<svg viewBox="0 0 22 22" aria-hidden="true"><path d="${path}"/></svg>`
  const PLAY = solid('M6 4l13 7-13 7z'), PAUSE = solid('M5 4h4v14H5zM13 4h4v14h-4z')
  const icon = path => `<svg class="icon" viewBox="0 0 22 22" aria-hidden="true"><path d="${path}"/></svg>`
  const NOTE = 'M8 16V5l10-2v11M8 16a2.6 2.6 0 1 1-5 0 2.6 2.6 0 0 1 5 0ZM18 14a2.6 2.6 0 1 1-5 0 2.6 2.6 0 0 1 5 0Z'
  const SIGNS = { true: 'M4 12l5 5 9-11', mixed: 'M5 11h12', plus: 'M11 5v12M5 11h12', false: '' }

  const music = document.getElementById('music')
  music.innerHTML = `<div id="bar"><h1 class="cut"></h1><span id="count"></span>
      <button id="listCheck" aria-pressed="false" title="Songs that Decks isn’t sure about" hidden></button>
      <button id="listAdd" class="opens" aria-haspopup="menu" aria-expanded="false" title="Add to a playlist (⇧⏎)" hidden>Add to a playlist</button>
      <button id="listStop" class="main cut" hidden></button>
      <button id="listSort" class="quiet opens" aria-haspopup="menu" aria-expanded="false"></button>
      <div id="listLook" class="seg" role="group" aria-label="Show as"><button data-look="list">List</button><button data-look="covers">Covers</button></div>
      <input id="search" type="search" placeholder="Search title or artist" aria-label="Search title or artist" autocomplete="off" spellcheck="false"></div>
    <div id="list" tabindex="0" role="listbox" aria-multiselectable="true" aria-label="Songs"><div id="listNone" class="nothing" role="status" hidden>${icon(NOTE)}<h2></h2><p></p><button id="listAll" tabindex="0" hidden>Go to All music</button></div><div id="sheet"><i id="listInsert" hidden></i></div></div>
    <div id="listMenu" class="menu" role="menu" tabindex="-1" hidden></div>`
  const $ = id => document.getElementById(id)
  const list = $('list'), sheet = $('sheet'), search = $('search'), menu = $('listMenu'), insert = $('listInsert')
  const title = music.querySelector('h1')
  const amount = n => n.toLocaleString() + (n === 1 ? ' song' : ' songs')
  const text = (element, value) => { if (element.textContent !== value) element.textContent = value }

  /* ---------- which songs, in which order ---------- */

  // The songs that are shown. `items` has the number of each place in a playlist of the owner, or it is null. `names`
  // tells the rows apart, also when a song is there twice.
  let ids = [], items = null, names = []
  // What these songs are the answer to: {open, words, by, down, check}.
  let shown = null
  let look = 'list'
  const sorts = new Map([['all', { by: 'added', down: false }]])
  const sorted = (open = app.open) => sorts.get(open) ?? { by: null, down: false }
  const own = () => app.playlist()?.kind === 'own'
  // Whether the rows are in the order of a playlist that the hand can change.
  const movable = () => own() && !!items && !!shown && shown.open === app.open && !shown.words && !shown.by && !shown.down && !shown.check

  let wanted = null, asking = null, turn = 0

  function find() {
    const want = { open: app.open, words: search.value.trim(), check: checking, ...sorted() }
    if (!want.words && !want.by) {
      turn++
      wanted = null
      const from = app.playlist()
      return take(want, { ids: from ? from.ids : [...app.songs.keys()], items: from?.items ?? null })
    }
    wanted = want
    asking ??= ask().finally(() => { asking = null })
  }

  // One question at a time. A hand types faster than a large library answers, and only its last word counts.
  async function ask() {
    while (wanted) {
      const want = wanted, mine = ++turn
      wanted = null
      // The program doesn't know the order of the keys. It comes from the page, and songs in one key stay by artist.
      const sort = want.by === 'key' ? 'artist' : want.by ?? undefined
      try {
        const found = await app.call('search', { words: want.words, playlist: want.open === 'all' ? undefined : want.open, sort })
        if (mine === turn && want.open === app.open) take(want, order(want, found))
      } catch (error) {
        if (mine === turn && want.open === app.open) app.say(error.message)
      }
    }
  }

  // Around the wheel: 8A stands beside 8B, and before 9A. So songs that go together stand together.
  const wheel = song => song?.wheel ? parseInt(song.wheel) * 2 + song.wheel.endsWith('B') : null
  const FIELD = { title: song => song?.title, artist: song => song?.artist, bpm: song => song?.grid, key: wheel, added: () => true }

  function order({ by, down }, found) {
    if (by !== 'key' && !down) return found
    const all = found.ids.map((id, n) => n), field = n => FIELD[by](app.songs.get(found.ids[n]))
    // Songs without a tempo or a key come last, in both directions.
    let some = all.filter(n => field(n))
    const none = all.filter(n => !field(n))
    if (by === 'key') some = some.map(n => [field(n), n]).sort((a, b) => a[0] - b[0] || a[1] - b[1]).map(one => one[1])
    if (down) some.reverse()
    const places = [...some, ...none]
    return { ids: places.map(n => found.ids[n]), items: found.items && places.map(n => found.items[n]) }
  }

  // Only the songs that Decks isn't sure about. `unsure` is how many of them there are among all that were found.
  let checking = false, unsure = 0, found = []
  const doubted = id => {
    const song = app.songs.get(id)
    return !!song?.available && !!song.issues.length && song.waiting !== 'analysis' && !FAULTS.includes(song.review)
  }
  const countDoubts = () => { unsure = found.reduce((n, id) => n + doubted(id), 0) }
  $('listCheck').onclick = () => {
    checking = !checking
    find()
    list.focus({ preventScroll: true })
  }

  // The number of a row in the playlist of the owner, in any order.
  let numbers = null, numbered = 0
  const rank = n => numbers ? numbers.get(items[n]) : n + 1

  function tellApart() {
    if (items) return items
    const seen = new Map()
    if (new Set(ids).size === ids.length) return ids
    return ids.map(id => {
      const n = seen.get(id) ?? 0
      seen.set(id, n + 1)
      return n ? id + ' ' + n : id
    })
  }

  // Where the hand was in each playlist, for when it comes back.
  const places = new Map()

  // The places that the owner has taken out, until the program has said so: {open, items}. Their rows go at once, so the
  // next press is about the next song, however fast the hand is. `newest` is the last answer, with these places in it.
  const leaving = new Set()
  let newest = null
  function withoutLeaving({ open }, answer) {
    const gone = new Set([...leaving].flatMap(one => one.open === open ? one.items : []))
    if (!answer.items || !gone.size) return answer
    const left = answer.items.map((_, n) => n).filter(n => !gone.has(answer.items[n]))
    return { ids: left.map(n => answer.ids[n]), items: left.map(n => answer.items[n]) }
  }

  function take(want, all) {
    newest = all
    const answer = withoutLeaving(want, all)
    const before = shown, was = names, name = names[lead], held = names[anchor], from = lead, top = list.scrollTop
    const same = before && ['open', 'words', 'by', 'down', 'check'].every(what => before[what] === want[what])
    if (before && !before.words && !before.check && !same) places.set(before.open, { name, top, touched })
    found = answer.ids
    countDoubts()
    const only = want.check && found.map((id, n) => n).filter(n => doubted(found[n]))
    ids = only ? only.map(n => found[n]) : found
    items = only && answer.items ? only.map(n => answer.items[n]) : answer.items
    numbers = own() && items && (want.words || want.by || want.check) ? new Map(withoutLeaving(want, app.playlist()).items.map((item, n) => [item, n + 1])) : null
    // The numbers of the places take their width from the bars.
    numbered = !own() || !items ? 0 : app.playlist().ids.length > 999 ? 2 : 1
    list.classList.toggle('own', numbered > 0)
    list.classList.toggle('thousands', numbered > 1)
    names = tellApart()
    long = length()
    shown = want
    measure()

    const last = Math.max(0, ids.length - 1)
    let at = -1, to = 0
    if (same) {
      at = names.indexOf(name)
      // In the order of a playlist, only the owner moves rows. When one is taken out, the next one is chosen.
      const still = movable() || (!touched && !top)
      if (at < 0) {
        const there = new Set(names)
        at = names.indexOf(was.slice(from).find(name => there.has(name)))
        if (at < 0) at = last
      }
      else if (!touched && !top) at = 0
      // Otherwise the chosen row stays where it is, also when others come in above it.
      to = still ? top : top + (Math.floor(at / grid.across) - Math.floor(from / grid.across)) * grid.stepY
      const left = names.filter(name => chosen.has(name))
      chosen = new Set(left.length && touched ? left : names.slice(at, at + 1))
    } else {
      // A song that the hand has chosen stays chosen in another order, after the search, and when more letters come.
      const goes = !want.words || (before?.words && want.words.startsWith(before.words))
      const kept = before?.open === want.open && goes && !want.check && touched
      const back = !kept && !want.words && !want.check && (before?.open !== want.open || before.words || before.check) ? places.get(want.open) : null
      at = kept ? names.indexOf(name) : back ? names.indexOf(back.name) : -1
      touched = at >= 0 && (kept || back.touched)
      if (back) to = back.top
      else if (touched) to = topOf(at) - (tall - grid.stepY) / 2
      at = Math.max(0, at)
      chosen = new Set(names.slice(at, at + 1))
    }
    lead = at
    anchor = Math.max(same ? names.indexOf(held) : at, 0)
    list.scrollTop = to
    label()
    draw(true)
  }

  function label() {
    const open = app.playlist(), many = chosen.size > 1
    text(title, open?.name ?? 'All music')
    title.title = open?.name ?? ''
    // Before the first answer, nobody knows how many songs there are.
    text($('count'), !shown ? '' : many ? `${chosen.size.toLocaleString()} of ${ids.length.toLocaleString()} chosen`
      : amount(ids.length) + (open && ids.length && !shown?.words && !shown?.check ? ' · ' + long : ''))
    list.classList.toggle('several', many)
    $('listAdd').hidden = !many
    $('listCheck').hidden = !unsure && !checking
    text($('listCheck'), unsure.toLocaleString() + ' to check')
    $('listCheck').setAttribute('aria-pressed', checking)
    const { by, down } = sorted(), name = SORTS[by] ?? 'Playlist order'
    // New songs come first by themselves, so that arrow points down.
    text($('listSort'), by ? `${name} ${down !== (by === 'added') ? '↓' : '↑'}` : name)
    $('listSort').setAttribute('aria-label', `Order: ${name}`)
    const none = $('listNone')
    none.hidden = !!ids.length || !shown && !app.failed
    const [head, more] = app.failed ? ['The library didn’t open', app.failed]
      : shown?.words ? ['No song with these words', 'Press Escape to see all songs again.']
        : shown?.check ? ['Nothing to check here', '']
          : !open ? ['No songs yet', 'Your songs appear here when you add music.']
            : !own() ? ['No songs here', '']
              : !app.songs.size ? ['No songs yet', 'Add music first. Then drag songs onto this playlist.']
                : ['No songs yet', `Drag songs from All music onto “${open.name}” on the left, or press + next to a song.`]
    text(none.querySelector('h2'), head)
    text(none.querySelector('p'), more)
    // Here is no song that a hand could drag. This button goes to where they are.
    $('listAll').hidden = !shown || !own() || !!shown.words || !!shown.check || !app.songs.size || !!app.failed
  }

  // How long all of them play.
  let long = ''
  function length() {
    const minutes = Math.round(ids.reduce((sum, id) => sum + (app.songs.get(id)?.seconds ?? 0), 0) / 60)
    return minutes < 60 ? `${minutes} min` : `${Math.floor(minutes / 60).toLocaleString()} h ${minutes % 60} min`
  }

  /* ---------- rows and covers: only those on the screen exist ---------- */

  let wide = 0, tall = 0
  // How many beside each other, and from one to the next.
  let grid = { across: 1, stepX: 0, stepY: ROW, wide: 0 }
  // The first song on the screen, and the one behind the last.
  let first = 0, end = 0
  const cells = new Map(), spare = [], strips = new Set()

  function measure() {
    if (look === 'covers') {
      const room = Math.max(TILE, wide - 22)
      const across = Math.floor((room + BESIDE) / (TILE + BESIDE)), side = Math.floor((room - BESIDE * (across - 1)) / across)
      grid = { across, wide: side, stepX: side + BESIDE, stepY: side + WORDS + BELOW }
    } else grid = { across: 1, wide: 0, stepX: 0, stepY: ROW }
    sheet.style.height = Math.ceil(ids.length / grid.across) * grid.stepY + (look === 'covers' ? TOP : 0) + 'px'
  }
  const topOf = n => Math.floor(n / grid.across) * grid.stepY

  function make() {
    const covers = look === 'covers'
    const element = app.element(`<div class="${covers ? 'tile' : 'row'}" role="option">
      ${covers ? '' : '<span class="place"></span>'}
      <div class="pic"><img class="cover" alt="" draggable="false" decoding="async"><button class="listen" tabindex="-1">${PLAY}</button>${covers ? '<em></em>' : ''}</div>
      <div class="who"><b class="cut"></b><div class="under"><span class="cut"></span><button class="note" tabindex="-1"></button></div></div>
      ${covers ? '' : '<div class="strip"><canvas></canvas><small hidden></small><u hidden></u></div><span class="speed"></span><span class="tone"></span><span class="long"></span>'}
      <div class="to"><button tabindex="-1" data-deck="0">A</button><button tabindex="-1" data-deck="1">B</button><button tabindex="-1" data-add aria-haspopup="menu" title="Add to a playlist (⇧⏎)">+</button></div></div>`)
    const part = name => element.querySelector(name)
    const cell = {
      element, look, image: part('img'), listen: part('.listen'), hint: part('em'), title: part('b'), who: part('.who span'),
      note: part('.note'), place: part('.place'),
      strip: part('.strip'), canvas: part('canvas'), waits: part('small'), line: part('u'), speed: part('.speed'), tone: part('.tone'), long: part('.long'),
      decks: element.querySelectorAll('[data-deck]'), add: part('[data-add]'), playing: null, picture: '', drawn: '',
    }
    element.cell = cell
    sheet.append(element)
    return cell
  }

  function draw(all = false) {
    const { across, stepY } = grid, top = list.scrollTop
    const row = Math.floor(top / stepY), under = Math.ceil((top + tall) / stepY)
    const from = Math.max(0, (row - MORE[look]) * across), to = Math.min(ids.length, (under + MORE[look]) * across)
    const seen = [Math.max(0, row * across), Math.min(ids.length, under * across)]
    const moved = all || seen[0] !== first || seen[1] !== end
    ;[first, end] = seen
    for (const [n, cell] of cells) {
      if (n >= from && n < to) continue
      cells.delete(n)
      spare.push(cell)
    }
    for (let n = from; n < to; n++) {
      let cell = cells.get(n)
      if (cell && !all) continue
      cell ??= spare.pop() ?? make()
      cells.set(n, cell)
      fill(cell, n)
    }
    for (const cell of spare) cell.element.hidden = true
    if (moved) bring(from, to)
    if (ids.length) list.setAttribute('aria-activedescendant', 'song-' + lead)
    else list.removeAttribute('aria-activedescendant')
    stopper()
  }

  // What is on the screen comes first.
  function bring(from, to) {
    const near = [...ids.slice(first, end), ...ids.slice(end, to), ...ids.slice(from, first)]
    app.covers.want('list', near)
    app.pictures.want('list', look === 'covers' ? near : [])
    app.waves.want('list', look === 'list' ? near.filter(id => app.songs.get(id)?.waiting !== 'analysis') : [])
  }

  // What a song still needs is a small label behind the artist.
  function trouble(song) {
    if (!song) return 'Not in the library any more'
    if (!song.available) return 'File is missing'
    if (song.waiting === 'analysis' || !song.issues.length) return ''
    return { 'No beat grid': 'No beats', 'Analysis failed': 'Not prepared' }[song.review] ?? song.review ?? ''
  }
  // The name of the song that the program works on now.
  let working = ''
  const waits = song => song?.waiting !== 'analysis' ? ''
    : song.title === working || app.decks.some(on => on?.id === song.id) ? 'Preparing…' : 'Waiting'

  function fill(cell, n) {
    const id = ids[n], song = app.songs.get(id), { element } = cell
    element.hidden = false
    if (look === 'covers') {
      element.style.transform = `translate(${LEFT + n % grid.across * grid.stepX}px, ${TOP + topOf(n)}px)`
      element.style.width = grid.wide + 'px'
    } else element.style.transform = `translateY(${topOf(n)}px)`
    if (cell.id !== id) {
      cell.id = id
      cell.drawn = ''
      if (cell.canvas) cell.canvas.style.visibility = 'hidden'
    }
    cell.n = n
    element.id = 'song-' + n
    element.setAttribute('aria-posinset', n + 1)
    element.setAttribute('aria-setsize', ids.length)
    const wrong = trouble(song), wait = waits(song)
    cell.words = [song?.title ?? 'Unknown song', song?.artist || song?.album || '', wrong || wait]
    text(cell.title, cell.words[0])
    text(cell.who, cell.words[1])
    text(cell.note, wrong || (cell.strip ? '' : wait))
    cell.note.hidden = !cell.note.textContent
    cell.note.classList.toggle('quiet', !wrong)
    // The part for new music knows more about each song.
    cell.note.disabled = !wrong || !song || !app.about
    cell.note.title = [song?.available && song.issues.join(' '), !cell.note.disabled && '(⌘I)'].filter(Boolean).join(' ')
    cell.title.title = cell.words[0]
    cell.who.title = [song?.artist, song?.album].filter(Boolean).join(' · ')
    element.classList.toggle('gone', !song?.available)
    const bpm = song?.grid ? String(Math.round(song.grid.bpm)) : '–', key = song?.key ?? '–'
    if (cell.strip) {
      if (numbered) text(cell.place, (rank(n) ?? '').toLocaleString())
      text(cell.waits, wait)
      cell.waits.hidden = !wait
      text(cell.speed, bpm)
      text(cell.tone, key)
      text(cell.long, song ? app.clock(song.seconds) : '')
      cell.speed.classList.toggle('open', song?.waiting === 'model')
      cell.speed.title = !song?.grid ? (song && !wait ? 'No beats found' : '') : song.waiting === 'model' ? 'Still listening for the first beat of the bar'
        : [+song.grid.bpm.toFixed(2) + ' BPM', ...song.issues].join(' · ')
      cell.tone.title = song?.wheel ?? (song && !wait ? 'No key found' : '')
      strips.add(cell)
    } else {
      text(cell.hint, song?.grid || song?.key ? [song.grid && bpm, song.key].filter(Boolean).join(' · ') : '')
      cell.hint.hidden = !cell.hint.textContent
    }
    cell.facts = [song?.grid && bpm + ' BPM', song?.key, song && app.clock(song.seconds)]
    cell.listen.disabled = cell.decks[0].disabled = cell.decks[1].disabled = !song?.available
    cell.decks.forEach((button, deck) => {
      button.title = song?.available ? `Load on deck ${'AB'[deck]} (⇧${'←→'[deck]})` : 'The file of this song is missing'
      button.setAttribute('aria-label', `Load ${cell.words[0]} on deck ${'AB'[deck]}`)
    })
    cell.add.setAttribute('aria-label', `Add ${cell.words[0]} to a playlist`)
    paint(cell)
    mark(cell)
  }

  // The small cover first. On the wall, the sharp one takes its place.
  function paint(cell) {
    const picture = (look === 'covers' && app.pictures.get(cell.id)?.data) || app.covers.get(cell.id)?.data || ''
    if (cell.picture === picture && cell.pictureOf === cell.id) return
    // Without this, the cover of the song that was here stays until the new one is unpacked.
    if (cell.pictureOf !== cell.id || !picture) cell.image.removeAttribute('src')
    cell.pictureOf = cell.id
    cell.picture = picture
    if (picture) cell.image.src = picture
  }

  // What changes without another song in the row.
  function mark(cell) {
    const { element, n, id } = cell, name = names[n], playing = heard() === id
    element.setAttribute('aria-selected', chosen.has(name))
    element.classList.toggle('lead', n === lead)
    // Chosen songs that touch are one block.
    element.classList.toggle('after', n > 0 && chosen.has(name) && chosen.has(names[n - 1]))
    element.classList.toggle('before', chosen.has(name) && chosen.has(names[n + 1]))
    const there = ['A', 'B'].filter((_, deck) => app.decks[deck]?.id === id)
    cell.decks.forEach((button, deck) => {
      button.classList.toggle('in', app.decks[deck]?.id === id)
      button.classList.toggle('coming', app.loading[deck] === id && app.decks[deck]?.id !== id)
    })
    element.setAttribute('aria-label', [...cell.words, ...cell.facts, there.length && 'on deck ' + there.join(' and ')].filter(Boolean).join(', '))
    if (cell.playing !== playing) {
      cell.playing = playing
      element.classList.toggle('on', playing)
      cell.listen.innerHTML = playing ? PAUSE : PLAY
      if (cell.line) cell.line.hidden = !playing
      if (cell.strip) strips.add(cell)
    }
    cell.listen.setAttribute('aria-label', (playing ? 'Stop ' : 'Listen to ') + cell.words[0])
  }
  const marks = () => { for (const cell of cells.values()) mark(cell) }
  const each = (id, fn) => { for (const cell of cells.values()) if (cell.id === id) fn(cell) }

  // Returns how many rows it has drawn, one or none.
  function bars(cell) {
    const wave = app.waves.get(cell.id)
    const there = !!wave?.data && cell.waits.hidden, now = [cell.id, there, cell.playing, wide, numbered].join()
    if (cell.drawn === now) return 0
    cell.drawn = now
    cell.canvas.style.visibility = there ? '' : 'hidden'
    if (there) waves.bars(cell.canvas, wave)
    return +there
  }

  app.on('frame', at => {
    scrollAlong(at)
    if (!strips.size) return
    // The rows on the screen before those that wait above and below it.
    const seen = cell => cell.n >= first && cell.n < end
    const all = [...strips].sort((a, b) => seen(b) - seen(a))
    let drawn = 0
    for (const cell of all) {
      strips.delete(cell)
      if (!cell.element.hidden) drawn += bars(cell)
      if (drawn >= DRAWS || app.now() - at > DRAW) break
    }
  })

  /* ---------- the hand chooses ---------- */

  // The row that the keys work on, where a range began, and the names of all chosen rows.
  let lead = 0, anchor = 0, chosen = new Set()
  // Until the hand has chosen something, the first row is only an offer.
  let touched = false

  function choose(n, how = 'only') {
    if (n < 0 || n >= ids.length) return
    touched = true
    if (how === 'range') chosen = new Set(names.slice(Math.min(anchor, n), Math.max(anchor, n) + 1))
    else {
      if (how === 'only') chosen = new Set([names[n]])
      else if (!chosen.has(names[n])) chosen.add(names[n])
      else if (chosen.size > 1) chosen.delete(names[n])
      anchor = n
    }
    lead = n
    list.setAttribute('aria-activedescendant', 'song-' + lead)
    marks()
    label()
  }

  // The chosen rows in the order of the list, or only this one when it isn't among them.
  function hand(n = lead) {
    const name = names[n]
    const all = name === undefined ? [] : !chosen.has(name) || chosen.size === 1 ? [n] : names.flatMap((name, n) => chosen.has(name) ? [n] : [])
    const songs = all.map(n => ids[n])
    return {
      // While another list is still on its way, the hand is on the one that is shown.
      ids: songs, items: items ? all.map(n => items[n]) : null, from: shown?.open,
      label: songs.length === 1 ? app.songs.get(songs[0])?.title ?? 'Unknown song' : amount(songs.length),
    }
  }

  // Returns whether the row had to come onto the screen first.
  function reveal(n = lead) {
    const top = topOf(n), before = list.scrollTop, bottom = top + grid.stepY - (look === 'covers' ? BELOW - TOP : 0)
    if (top < before) list.scrollTop = top
    else if (bottom > before + tall) list.scrollTop = Math.min(top, bottom - tall)
    if (list.scrollTop === before) return false
    draw()
    return true
  }

  // Rows go away and come back while the answers arrive, so the press belongs to the place and not to the element.
  let press = null
  const cellAt = event => event.target.closest?.('#sheet > [role=option]')?.cell

  list.onpointerdown = event => {
    const cell = cellAt(event)
    press = null
    if (event.target !== list) list.focus({ preventScroll: true })
    // Control and a click is the other button on a Mac, and its end never comes.
    if (!cell || event.button || event.ctrlKey) return
    press = { name: names[cell.n], x: event.clientX, y: event.clientY, alone: false }
    if (event.target.closest('.to, .note')) {
      if (!chosen.has(press.name)) choose(cell.n)
      return
    }
    if (event.shiftKey) choose(cell.n, 'range')
    else if (event.metaKey) choose(cell.n, 'also')
    // Several rows go into the hand together. Without a carry, the click chooses this one.
    else if (chosen.has(press.name) && chosen.size > 1) press.alone = true
    else choose(cell.n)
    // Until the next press, the chosen rows are the songs in the hand.
    list.classList.add('gives')
    app.carry(event, hand(cell.n))
  }
  addEventListener('pointerdown', () => list.classList.remove('gives'), true)
  const still = event => press && Math.hypot(event.clientX - press.x, event.clientY - press.y) < 5

  // The keys stay with the list after a click on one of its buttons.
  list.onmousedown = event => { if (event.target.closest('button')) event.preventDefault() }

  list.onclick = event => {
    const cell = cellAt(event), button = event.target.closest('button'), strip = event.target.closest('.strip')
    if (!cell) return
    // Voice Over and other helpers click without a place.
    if (event.detail && (!still(event) || press.name !== names[cell.n])) return
    if (press?.alone || !event.detail) choose(cell.n)
    if (event.shiftKey || event.metaKey) return
    if (button?.dataset.deck) load(+button.dataset.deck, cell.id)
    else if (button && 'add' in button.dataset) choice(button, hand(cell.n))
    else if (button === cell.note) app.about(cell.id)
    else if (button) listen(cell.id)
    else if (strip && event.detail < 2) {
      const box = strip.getBoundingClientRect(), song = app.songs.get(cell.id)
      if (song?.available) listen(cell.id, app.clamp((event.clientX - box.left) / box.width, 0, .999) * song.seconds)
    }
  }
  list.ondblclick = event => {
    const cell = cellAt(event)
    if (!cell || !still(event) || event.target.closest('button')) return
    // The first of two clicks in the bars has begun to listen.
    if (event.target.closest('.strip')) {
      quiet()
      app.say('')
    }
    load(free(), cell.id)
  }
  list.oncontextmenu = event => {
    event.preventDefault()
    const cell = cellAt(event)
    if (!cell) return
    if (!chosen.has(names[cell.n])) choose(cell.n)
    choice({ x: event.clientX, y: event.clientY }, hand(cell.n), true)
  }

  // The deck that a double-click fills: an empty one, or else one that is silent.
  const full = deck => app.decks[deck]?.busy ? 3 : app.loading[deck] ? 2 : app.decks[deck] ? 1 : 0
  const free = () => {
    if (app.view === 'one') return 0
    const best = [0, 1].sort((a, b) => full(a) - full(b))
    return best[0]
  }

  function load(deck, id) {
    if (!app.songs.get(id)?.available) return app.say('The file of this song is missing.')
    app.load(deck, id)
  }

  /* ---------- a short listen ---------- */

  // The song that was asked for, until it sounds. Its file can take a moment to open.
  let asked = null
  const heard = () => asked?.id ?? app.hearing?.id ?? null

  async function listen(id, start) {
    if (start === undefined && heard() === id) return quiet()
    const mine = asked = { id }
    marks()
    try { await app.hear(id, start) } finally {
      if (asked === mine) {
        asked = null
        marks()
        stopper()
      }
    }
  }
  function quiet() {
    asked = null
    app.hush()
    marks()
    stopper()
  }

  let sounded = null
  app.on('hearing', () => {
    const now = app.hearing
    if (now?.id !== sounded) {
      sounded = now?.id ?? null
      marks()
      stopper()
    }
    if (now) each(now.id, cell => {
      if (cell.line) cell.line.style.left = now.time / app.songs.get(now.id).seconds * 100 + '%'
    })
  })

  // A song that sounds while its row is somewhere else can still be stopped.
  function stopper() {
    const id = app.hearing?.id, there = id && [...cells.values()].some(cell => cell.id === id && cell.n >= first && cell.n < end)
    $('listStop').hidden = !id || there
    if (id && !there) {
      const name = app.songs.get(id)?.title ?? ''
      text($('listStop'), '◼\u2002' + name)
      $('listStop').setAttribute('aria-label', 'Stop ' + name)
    }
  }
  $('listAdd').onclick = event => choice(event.currentTarget, hand())
  $('listAll').onclick = () => { app.browse('all'); list.focus({ preventScroll: true }) }
  $('listStop').onclick = () => { quiet(); list.focus({ preventScroll: true }) }

  /* ---------- a small menu ---------- */

  // The button whose menu this same press has just closed. Its click must not open it again. `came` had the keys before.
  let shut = null, opener = null, came = null
  // Makes the new playlist whose name is being typed in the menu.
  let typing = null

  // `near` is a button, or a place {x, y}. Each row is {name, tick, run}, or null for a line. `tick` is true, false or
  // 'mixed'. `run` returning true keeps the menu open.
  function popup(near, label, rows) {
    menu.setAttribute('aria-label', label)
    menu.replaceChildren(...rows.map(row => {
      if (!row) return app.element('<hr>')
      const button = app.element(`<button tabindex="-1">${icon(SIGNS[row.tick ?? row.sign ?? false])}<span class="cut"></span></button>`)
      button.setAttribute('role', 'tick' in row ? 'menuitemcheckbox' : 'menuitem')
      if ('tick' in row) button.setAttribute('aria-checked', row.tick)
      button.lastChild.textContent = row.name
      button.onclick = () => { if (row.run(button) !== true) close() }
      return button
    }))
    opener = near instanceof Element ? near : null
    opener?.setAttribute('aria-expanded', true)
    came = document.activeElement
    menu.hidden = false
    const box = opener?.getBoundingClientRect() ?? { left: near.x, right: near.x, top: near.y, bottom: near.y - 6 }
    const { offsetWidth, offsetHeight } = menu
    const below = box.bottom + 6 + offsetHeight <= innerHeight - 8
    menu.style.left = Math.max(8, Math.min(box.left, innerWidth - offsetWidth - 10)) + 'px'
    menu.style.top = Math.max(8, below ? box.bottom + 6 : Math.min(box.top - 6 - offsetHeight, innerHeight - offsetHeight - 8)) + 'px'
    const at = menu.querySelector('[aria-checked=true]') ?? menu.querySelector('button')
    at?.focus({ preventScroll: true })
    at?.scrollIntoView({ block: 'nearest' })
  }
  function close(back = true) {
    if (menu.hidden) return
    menu.hidden = true
    opener?.setAttribute('aria-expanded', false)
    opener = null
    if (back) (came?.closest('#bar button') ?? list).focus({ preventScroll: true })
    // Whatever closes the menu keeps the name, as in the sidebar. Only Escape doesn't.
    const make = typing
    typing = null
    make?.()
  }
  const reopened = near => {
    const same = !!near && shut === near
    shut = null
    return same
  }
  addEventListener('pointerdown', event => {
    shut = null
    if (menu.hidden || menu.contains(event.target)) return
    shut = opener?.contains(event.target) ? opener : null
    close(false)
  }, true)
  addEventListener('blur', () => close())
  addEventListener('resize', () => close())
  list.addEventListener('scroll', () => close())
  menu.oncontextmenu = event => event.preventDefault()
  menu.onkeydown = event => {
    const all = [...menu.querySelectorAll('button')], at = all.indexOf(document.activeElement)
    const to = { ArrowDown: at + 1, ArrowUp: at < 0 ? all.length - 1 : at - 1, Home: 0, End: all.length - 1 }[event.key]
    event.stopPropagation()
    if (event.isComposing) return
    // The key that opened the menu can still be down. It must not choose a line as well.
    if (event.key === 'Enter' && event.repeat) return event.preventDefault()
    if (event.key === 'Escape') typing = null
    // On a Mac, Tab goes past buttons by itself.
    if (event.key === 'Tab' && !event.shiftKey && event.target.matches('.naming input')) event.target.nextElementSibling.focus()
    else if (event.key === 'Escape' || event.key === 'Tab') close()
    else if (typing) return
    else if (to !== undefined) all[(to + all.length) % all.length]?.focus()
    else if (event.key.length === 1 && event.key !== ' ' && !event.metaKey) {
      // A letter goes to the next line that begins with it.
      const begins = button => button.lastChild.textContent.toLowerCase().startsWith(event.key.toLowerCase())
      ;[...all.slice(at + 1), ...all.slice(0, at + 1)].find(begins)?.focus()
    } else return
    event.preventDefault()
  }

  /* ---------- the order ---------- */

  $('listSort').onclick = event => {
    if (reopened(event.currentTarget)) return
    const now = sorted(), choices = Object.entries(SORTS)
    if (app.open !== 'all') choices.unshift([null, 'Playlist order'])
    const change = next => { sorts.set(app.open, next); find(); label() }
    const rows = choices.map(([by, name]) => ({ name, tick: by === now.by, run: () => change({ by, down: false }) }))
    if (now.by) rows.push(null, { name: 'Other way round', tick: now.down, run: () => change({ ...now, down: !now.down }) })
    popup(event.currentTarget, 'Order', rows)
  }

  /* ---------- songs into playlists, and out of them ---------- */

  // `held` is what `hand` gives: {ids, items, from, label}.
  function choice(near, held, all = false) {
    if (reopened(near)) return
    const wanted = new Set(held.ids), lists = app.playlists.filter(one => one.kind === 'own')
    const rows = lists.map(({ key, name, ids }) => {
      const there = new Set(ids), n = [...wanted].filter(id => there.has(id)).length
      const tick = n === wanted.size || (n ? 'mixed' : false)
      return { name, tick, run() { tick === true ? takeOut(key, held) : put(key, held) } }
    })
    if (rows.length) rows.push(null)
    rows.push({ name: 'New playlist', sign: 'plus', run: button => naming(button, held) })
    if (all) {
      const only = held.ids.length === 1 && app.songs.get(held.ids[0])?.available ? held.ids[0] : null, first = []
      for (const deck of only === null ? [] : app.view === 'one' ? [0] : [0, 1]) {
        first.push({ name: 'Load on deck ' + 'AB'[deck], run() { load(deck, only) } })
      }
      if (held.items) first.push({ name: `Take out of “${app.playlist(held.from)?.name}”`, run() { remove(held) } })
      if (held.ids.length === 1 && app.about && app.songs.has(held.ids[0])) first.push({ name: 'About this song', run() { app.about(held.ids[0]) } })
      if (first.length) rows.unshift(...first, null)
    }
    popup(near, `Add ${held.label} to a playlist`, rows)
  }

  async function put(key, held) {
    let before = 0
    const answer = await app.change('playlistAdd', () => {
      const list = app.playlist(key)
      before = list?.ids.length
      return list && { id: key, ids: held.ids }
    }).catch(() => null)
    const list = app.playlist(key)
    if (!answer || !list) return
    const more = list.ids.length - before
    app.say(!more ? `${held.label}: already in “${list.name}”`
      : `${held.ids.length === 1 ? held.label : amount(more)} added to “${list.name}”`)
  }

  // A tick goes away: all places of these songs leave the playlist.
  function takeOut(key, held) {
    const gone = new Set(held.ids)
    let name = ''
    app.change('playlistRemove', () => {
      const list = app.playlist(key), places = list?.items?.filter((_, n) => gone.has(list.ids[n])) ?? []
      name = list?.name
      return places.length && { id: key, items: places }
    }).then(answer => { if (answer) app.say(`${held.label} taken out of “${name}”`) }, () => {})
  }

  function naming(button, held) {
    const row = app.element(`<div class="naming"><input aria-label="Name of the new playlist" value="New playlist" maxlength="200" spellcheck="false" autocomplete="off">
      <button class="main">Create</button></div>`), [input, create] = row.children
    button.replaceWith(row)
    typing = () => {
      const name = input.value.trim()
      if (name) app.change('playlistMake', { name, ids: held.ids }).then(({ made }) => {
        app.say(`${held.label} added to “${app.playlist(made)?.name ?? name}”`)
      }, () => {})
    }
    create.onclick = () => close()
    input.focus()
    input.select()
    input.scrollIntoView({ block: 'nearest' })
    input.onkeydown = event => {
      if (event.key !== 'Enter' || event.isComposing) return
      event.preventDefault()
      close()
    }
    return true
  }

  function remove(held) {
    const id = held.from, going = { open: id, items: held.items }
    leaving.add(going)
    take(shown, newest)
    // What another command took out meanwhile is no longer in the way.
    app.change('playlistRemove', () => {
      const there = new Set(app.playlist(id)?.items), left = held.items.filter(item => there.has(item))
      return left.length && { id, items: left }
    }).then(() => leaving.delete(going), () => {
      // They are still in the playlist, so they come back.
      leaving.delete(going)
      if (shown.open === id) take(shown, newest)
    })
  }

  // `before` is worked out from the newest answer, because the hand can be faster than the program.
  function move(id, moving, where) {
    const going = new Set(moving)
    return app.change('playlistMove', () => {
      const all = app.playlist(id)?.items ?? [], there = moving.filter(item => all.includes(item))
      const at = there.length ? where(all, going) : null
      if (at === null) return null
      const before = all.slice(at).find(item => !going.has(item)) ?? null
      const rest = all.filter(item => !going.has(item)), to = before === null ? rest.length : rest.indexOf(before)
      const next = [...rest.slice(0, to), ...all.filter(item => going.has(item)), ...rest.slice(to)]
      return next.some((item, n) => item !== all[n]) && { id, items: all.filter(item => going.has(item)), before }
    }).then(() => { if (app.open === id && movable()) reveal() }, () => {})
  }

  // Why the hand can't move songs here now.
  const fixed = () => shown?.words ? 'Clear the search to move songs.' : shown?.check ? 'Show all songs to move them.'
    : 'Choose “Playlist order” to move songs by hand.'

  // One step with the keyboard. Rows that stand apart come together first.
  function step(by) {
    move(app.open, hand().items, (all, going) => {
      const at = all.findIndex(item => going.has(item)), last = all.findLastIndex(item => going.has(item))
      return by < 0 ? Math.max(0, at - 1) : last + 2
    })
  }

  /* ---------- songs that are carried over the list ---------- */

  // Where the hand is, and where the songs would go in. A hand on its way to a deck passes the edge in less than PASSING.
  const PASSING = 160
  let aim = null, moment = 0, since = 0

  function place() {
    const box = list.getBoundingClientRect(), { across, stepX, stepY } = grid, y = aim.y - box.top + list.scrollTop
    if (look === 'list') {
      const n = app.clamp(Math.round(y / stepY), 0, ids.length)
      aim.n = n
      insert.style.cssText = `left:6px;right:6px;height:2px;top:${Math.max(0, n * stepY - 1)}px`
    } else {
      const row = app.clamp(Math.floor(y / stepY), 0, Math.floor(Math.max(0, ids.length - 1) / across))
      const here = Math.min(across, ids.length - row * across)
      const column = app.clamp(Math.round((aim.x - box.left - LEFT) / stepX), 0, here)
      aim.n = row * across + column
      insert.style.cssText = `width:2px;height:${grid.wide}px;top:${TOP + row * stepY}px;left:${Math.max(0, LEFT + column * stepX - BESIDE / 2)}px`
    }
    insert.hidden = false
  }

  // At the edge, the list goes along: the nearer, the faster.
  function scrollAlong(at) {
    const passed = Math.min(50, at - moment)
    moment = at
    if (!aim?.sorts) return void (since = at)
    const box = list.getBoundingClientRect(), zone = Math.min(48, box.height / 4)
    const over = aim.y < box.top + zone ? aim.y - box.top - zone : aim.y > box.bottom - zone ? aim.y - box.bottom + zone : 0
    if (!over) since = at
    if (at - since < PASSING) return
    list.scrollTop += over / zone * passed * 1.2
    place()
  }

  app.receive(list, {
    over(load, event) {
      if (!own() || !event) return false
      aim = { x: event.clientX, y: event.clientY, n: ids.length, sorts: movable() }
      if (aim.sorts) place()
      return true
    },
    leave() {
      insert.hidden = true
      aim &&= { ...aim, sorts: false }
    },
    drop(load, event) {
      const { n } = aim ?? {}, id = app.open, to = items?.[n] ?? null, ordered = movable()
      aim = null
      if (load.from === id && load.items) {
        if (ordered) {
          const last = names[Math.min(n, names.length) - 1]
          move(id, load.items, all => to === null ? all.length : all.includes(to) ? all.indexOf(to) : all.indexOf(last) + 1)
        } else if (names[cellAt(event)?.n] !== press?.name) {
          app.say(fixed())
        }
        if (!ordered) return false
      } else app.change('playlistAdd', { id, ids: load.ids, before: ordered ? to : null }).catch(() => {})
    },
  })

  /* ---------- list or covers ---------- */

  function show(next) {
    const at = first, chosenSeen = lead >= first && lead < end
    look = next
    for (const button of $('listLook').children) button.setAttribute('aria-pressed', button.dataset.look === look)
    list.classList.toggle('wall', look === 'covers')
    for (const cell of [...cells.values(), ...spare]) cell.element.remove()
    cells.clear()
    strips.clear()
    spare.length = 0
    measure()
    // The same songs stay on the screen.
    list.scrollTop = topOf(at)
    if (chosenSeen) reveal()
    draw(true)
  }
  $('listLook').onclick = event => {
    const next = event.target.dataset.look
    if (next && next !== look) show(next)
    if (next) list.focus({ preventScroll: true })
  }

  /* ---------- keys ---------- */

  function seek() {
    search.focus()
    search.select()
  }
  addEventListener('decks-find', seek)

  search.oninput = find
  search.onkeydown = event => {
    // What is typed here is never a key of the decks. Only the commands with ⌘ go on.
    if (!event.metaKey && !event.ctrlKey) event.stopPropagation()
    if (event.isComposing) return
    if (event.key === 'Escape') {
      if (search.value) {
        search.value = ''
        find()
      }
      list.focus({ preventScroll: true })
    } else if (event.key === 'Enter' || event.key === 'ArrowDown') list.focus({ preventScroll: true })
    else return
    event.preventDefault()
  }

  // Return right after the last letter waits for its answer, so it never takes a song of the question before.
  async function afterAnswer(fn) {
    const until = app.now() + 3000
    while (asking && app.now() < until) await asking
    // A chosen song that nobody sees comes onto the screen first.
    if (!reveal() && ids[lead] !== undefined) fn(ids[lead])
  }

  // Returns whether this key was for the list.
  function key(event) {
    const { key, shiftKey: shift, altKey: alt } = event, here = [list, document.body].includes(event.target)
    const covers = look === 'covers', row = { ArrowUp: -grid.across, ArrowDown: grid.across }[key]
    const side = { ArrowLeft: -1, ArrowRight: 1 }[key]
    if (alt) {
      const by = Math.sign(row ?? (covers ? side : 0) ?? 0)
      if (!by || shift || !own()) return false
      if (movable()) step(by)
      else if (!event.repeat) app.say(fixed())
      return true
    }
    if (shift && side) {
      if (here && !event.repeat && !(side > 0 && app.view === 'one')) afterAnswer(id => load(side < 0 ? 0 : 1, id))
      return here
    }
    const page = grid.across * Math.max(1, Math.floor(tall / grid.stepY))
    const by = row ?? (covers ? side : undefined) ?? { PageUp: -page, PageDown: page }[key]
    const to = by !== undefined ? app.clamp(lead + by, 0, ids.length - 1) : { Home: 0, End: ids.length - 1 }[key]
    if (to !== undefined) {
      if (!ids.length) return true
      // Down in the last row of covers stays there.
      const stays = row && topOf(to) === topOf(lead)
      choose(stays ? lead : to, shift ? 'range' : 'only')
      reveal()
      return true
    }
    if (!here) return false
    if (key === 'Enter' && shift) {
      if (!event.repeat) afterAnswer(() => choice(cells.get(lead)?.add ?? list, hand()))
    } else if (key === 'Enter') { if (!event.repeat) afterAnswer(id => load(free(), id)) }
    else if (key === ' ' && shift) { if (!event.repeat) afterAnswer(id => listen(id)) }
    else if (['Backspace', 'Delete'].includes(key) && items && ids.length) {
      if (!event.repeat && !reveal()) remove(hand())
    } else if (key === 'Escape') {
      if (heard()) quiet()
      else if (chosen.size > 1) choose(lead)
      else return false
    } else return false
    return true
  }

  function typed(event) {
    if (event.defaultPrevented || event.isComposing || document.body.classList.contains('carrying')) return
    if (document.querySelector('dialog[open]') || app.closing) return
    const target = event.target.closest?.('input, select, textarea, [contenteditable], [role=slider], [role=dialog], [role=menu]')
    if (event.metaKey || event.ctrlKey) {
      if (event.altKey || event.shiftKey) return
      if (event.key.toLowerCase() === 'f') seek()
      else if (event.key.toLowerCase() === 'a' && !target && ids.length) {
        touched = true
        chosen = new Set(names)
        marks()
        label()
      } else if (event.key.toLowerCase() === 'i' && !target && app.about && app.songs.has(ids[lead])) app.about(ids[lead])
      else return
      return event.preventDefault()
    }
    // A letter does nothing here. It belongs to the decks, where c is Cue, so only ⌘F opens the search.
    if (!target && key(event)) event.preventDefault()
  }
  // After all other parts, so that a key of the decks stays theirs. Only what nobody may mistake for Play comes before.
  addEventListener('keydown', event => {
    if (event.key === ' ' && event.shiftKey && [list, document.body].includes(event.target)) {
      event.stopImmediatePropagation()
      typed(event)
    }
  }, true)
  app.on('ready', () => addEventListener('keydown', typed))

  /* ---------- what changes from outside ---------- */

  list.onscroll = () => draw()
  new ResizeObserver(() => {
    const at = Math.floor(first / grid.across) === Math.floor(list.scrollTop / grid.stepY) ? first : 0
    const across = grid.across, before = wide, offset = list.scrollTop - topOf(at)
    ;[wide, tall] = [list.clientWidth, list.clientHeight]
    measure()
    // Another number of covers beside each other: the same songs stay on the screen.
    if (across !== grid.across) list.scrollTop = topOf(at) + offset
    draw(before !== wide)
  }).observe(list)

  app.on('songs', () => {
    if (app.failed) return label()
    app.pictures.again()
    find()
  })
  // What is typed in the menu is saved too.
  app.on('closing', () => close(false))
  app.on('playlists', () => {
    // Nothing in All music depends on a playlist.
    if (app.open !== 'all' || !shown || shown.open !== 'all') find()
  })
  app.on('open', () => {
    search.value = ''
    checking = false
    find()
  })
  app.on('ready', label)
  app.on('view', () => { stopper() })
  // A song on a deck is prepared before the others.
  const waiting = () => { for (const cell of cells.values()) if (app.songs.get(cell.id)?.waiting) fill(cell, cell.n) }
  app.on('decks', () => { waiting(); marks() })
  app.on('loading', marks)
  app.on('progress', news => {
    if (news.name === working) return
    working = news.name ?? ''
    waiting()
  })
  // While Decks prepares, songs change all the time.
  let counts = 0
  app.on('song', id => {
    counts ||= setTimeout(() => {
      counts = 0
      const before = unsure
      countDoubts()
      if (checking && !unsure) checking = false
      if (shown?.check && before !== unsure) find()
      else label()
    }, 250)
    each(id, cell => { cell.drawn = ''; fill(cell, cell.n) })
    if ([...cells.values()].some(cell => cell.id === id)) bring(Math.min(...cells.keys()), Math.max(...cells.keys()) + 1)
  })
  app.on('wave', id => each(id, cell => { if (cell.strip) strips.add(cell) }))
  for (const what of ['cover', 'picture']) app.on(what, id => each(id, paint))
  show(look)
})
