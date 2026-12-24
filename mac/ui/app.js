'use strict'

;(() => {
  const $ = id => document.getElementById(id)
  const list = $('list'), search = $('search'), sheet = $('sheet')
  const rowHeight = 52
  const rows = new Map(), tracks = new Map(), index = new Map()
  const waves = songCache(fetchWave, waveReady)
  const covers = songCache(fetchCover, coverReady, 400)
  const count = n => n.toLocaleString()
  const clamp = (x, max) => Math.min(max, Math.max(x, 0))

  // 'all', 'review' or the key of a playlist. `places` has the number of each row in a playlist of the owner.
  let filter = 'all', ids = [], places = [], selected = 0, reviewCount = 0
  let focused = null, returnTop = 0, canUndo = false, loading = true, failed = false
  let drag = null, position = 0, playing = false, looping = false
  // In the editor, the beat only moves while the owner has asked for it. Each song begins without.
  let correcting = false
  let scanning = false, scans = 0, halted = null, warnings = [], reportNumber = 0, saves = 0
  // Whether the AI model works. null while nobody knows yet.
  let listening = null
  let exporting = false
  let work = Promise.resolve(), closing = false, quitFailed = false, unsaved = ''
  // The songs of this scan are in the list. News about songs waits here while a hand is at work.
  let listed = false
  const arrived = new Map()
  const mix = mixView({
    notice, quiet: () => stop(), loaded: () => drawRows(true), unfinished: id => !!tracks.get(id)?.waiting,
  })

  const tape = scrollView({ seek: time => seek(time), busy: () => !!drag, released: settle })

  const lists = playlistView({
    browse, notice, command, select: () => select(selected),
    rows: {
      height: rowHeight, open: () => filter, ordered: () => !search.value,
      count: () => ids.length, place: n => places[n],
      chosen: () => current() && { id: current().id, title: current().title, n: selected, place: places[selected] },
    },
  })

  const openExport = exportView({
    group, notice, begin, end, saved: () => work.then(() => unsaved),
    // Says whether the list is a new one now.
    refresh: () => refresh().then(() => !failed),
    // Nothing starts any more once Decks is about to quit.
    cancelled: () => closing || $('cancel').disabled,
    lists: () => ({ all: lists.all().map(one => one.name), chosen: lists.get(filter)?.name }),
  })

  function current() { return tracks.get(focused ?? ids[selected]) }
  function dialogOpen() { return !!document.querySelector('dialog[open]') }

  function clock(time) {
    const ms = Math.round(time * 1000)
    return Math.floor(ms / 60000) + ':' + String(Math.floor(ms / 1000) % 60).padStart(2, '0')
      + '.' + String(ms % 1000).padStart(3, '0')
  }

  function label(element, text) {
    element.textContent = text
    element.title = text
  }

  function notice(message) {
    $('message').textContent = message
    $('notice').hidden = !message
  }
  $('dismiss').onclick = () => notice('')

  // Match prefixes across title, artist and album in any order (library F1–F2).
  function words(text) {
    const special = { 'ß': 'ss', æ: 'ae', œ: 'oe', ø: 'o', đ: 'd', ł: 'l', ı: 'i' }
    return text.toLowerCase().normalize('NFD')
      .replace(/['‘’ʼ＇]/gu, '')
      .replace(/\p{M}/gu, m => m === '\u3099' || m === '\u309a' ? m : '')
      .replace(/[ßæœøđłı]/gu, c => special[c]).normalize('NFC')
      .replace(/[\p{Script=Han}\p{Script=Hiragana}\p{Script=Katakana}ー]/gu, ' $& ')
      .match(/[\p{L}\p{N}]+/gu) || []
  }

  function updateCounts() {
    $('total').textContent = count(tracks.size)
    $('count').textContent = count(reviewCount)
    const n = ids.length
    $('quantity').textContent = count(n) + (n === 1 ? ' track' : ' tracks')
    const done = filter === 'review' && ids.some(id => !tracks.get(id)?.issues.length)
    if (done) $('quantity').textContent += ' · includes checked tracks'
    $('quantity').title = done ? 'Checked tracks stay in place until you change the list.' : ''
    $('undo').disabled = $('undoFocus').disabled = !canUndo && !saves
  }

  function browse(view, keepSearch = false, preserve = false) {
    const chosen = ids[selected], place = places[selected], oldIndex = selected, oldTop = list.scrollTop
    const reviewed = preserve && view === 'review' ? new Set(ids) : null
    cancelDrag()
    if (!preserve) stop()
    filter = view
    if (!keepSearch) search.value = ''
    const playlist = lists.get(view)
    label($('heading'), playlist?.name ?? (view === 'review' ? 'To check' : 'All music'))

    const terms = words(search.value)
    const fits = id => {
      if (!tracks.has(id) || (view === 'review' && !tracks.get(id).issues.length && !reviewed?.has(id))) return false
      return terms.every(term => index.get(id).some(word => word.startsWith(term)))
    }
    const all = playlist ? playlist.ids : Array.from(tracks.keys())
    ids = all.filter(fits)
    places = (playlist?.items ?? []).filter((_, n) => fits(all[n]))
    const same = place ? places[oldIndex] === place : ids[oldIndex] === chosen
    const match = !preserve ? -1 : same ? oldIndex : place ? places.indexOf(place) : ids.indexOf(chosen)
    // In a playlist, only the owner moves rows. When one is taken out, the next one is chosen.
    const mine = preserve && place && playlist?.items
    selected = match < 0 && mine ? Math.max(0, Math.min(oldIndex, ids.length - 1)) : Math.max(0, match)
    if (match < 0) {
      stop()
      position = current()?.grid?.first ?? 0
    }
    renderList()
    // The chosen row stays where it is, also when others come in above it.
    list.scrollTop = mine ? oldTop : match < 0 ? 0 : oldTop + (match - oldIndex) * rowHeight
    drawRows()
  }

  function renderList() {
    updateCounts()
    for (const id of ['all', 'review']) $(id).setAttribute('aria-current', filter === id)
    lists.show()
    $('listen').disabled = !current()?.available || !current().seconds
    list.hidden = $('columns').hidden = $('hints').hidden = !ids.length
    $('arrange').hidden = !tracks.size
    $('empty').hidden = !!ids.length
    $('rows').style.height = ids.length * rowHeight + 'px'
    if (ids.length) {
      drawRows(true)
      return
    }
    const empty = (title, text, action, fn) => {
      $('emptyTitle').textContent = title
      $('emptyText').textContent = text
      $('emptyAction').hidden = !action
      $('emptyAction').textContent = action || ''
      $('emptyAction').onclick = fn || null
    }
    if (failed) empty('Couldn’t open the library', 'Check the error above and try again.', 'Try again', refresh)
    else if (loading) empty('Opening library', '')
    else if (search.value) empty('No matches', 'Try another title, artist or album.', 'Clear search', () => browse(filter))
    else if (filter === 'review') empty('Nothing to check', 'Tracks with uncertain results appear here.', 'All music', () => browse('all'))
    else if (lists.get(filter)?.kind === 'own') empty('Empty playlist', 'Drag tracks here from All music.', 'All music', () => browse('all'))
    else if (filter !== 'all') empty('Empty playlist', 'No tracks from this playlist are in your library.', 'All music', () => browse('all'))
    else if (scanning) empty('Preparing music', 'Tracks appear as the folder is scanned and results arrive.')
    else empty('Add your music', 'Choose a folder to find the beats and key of each track. Your original files stay untouched.', 'Add folder…', () => scan('choose'))
  }

  // Row position, not track ID, distinguishes duplicate entries in playlists.
  function drawRows(force = false) {
    if (focused !== null || list.hidden) return
    const start = Math.max(0, Math.floor(list.scrollTop / rowHeight) - 2)
    const end = Math.min(ids.length, Math.ceil((list.scrollTop + list.clientHeight) / rowHeight) + 2)
    for (const [i, row] of rows) {
      if (i < start || i >= end) {
        row.remove()
        rows.delete(i)
      }
    }
    for (let i = start; i < end; i++) {
      let row = rows.get(i)
      if (!row) {
        row = $('row').content.firstElementChild.cloneNode(true)
        row.style.height = rowHeight + 'px'
        row.style.top = i * rowHeight + 'px'
        row.id = 'row-' + i
        row.onpointerdown = e => {
          if (e.button !== 0 || drag) return
          select(i, false)
          list.focus({ preventScroll: true })
          if (mix.isOpen()) return
          if (e.target.tagName === 'CANVAS') startDrag(e, e.target)
          else lists.grab(e, { id: ids[i], place: places[i], title: tracks.get(ids[i]).title })
        }
        row.lastElementChild.onclick = e => {
          const deck = Array.from(row.lastElementChild.children).indexOf(e.target)
          if (deck >= 0) mix.load(deck, tracks.get(ids[i]))
        }
        row.onclick = e => { if (!e.detail) select(i) }
        // A waveform owns its whole gesture, including the second click of
        // a double-click. Only the rest of the row uses double-click to open.
        row.ondblclick = e => { if (!mix.isOpen() && !e.target.closest('.strip')) openFocus(i) }
        rows.set(i, row)
        $('rows').append(row)
      }
      if (force || row.dataset.id !== ids[i]) fillRow(row, i)
      row.setAttribute('aria-selected', i === selected)
    }
    if (rows.has(selected)) list.setAttribute('aria-activedescendant', 'row-' + selected)
    else list.removeAttribute('aria-activedescendant')
    waves.show(ids.slice(start, end))
    covers.show(ids.slice(start, end))
  }

  function fillRow(row, i) {
    const t = tracks.get(ids[i])
    row.dataset.id = t.id
    row.setAttribute('aria-posinset', i + 1)
    row.setAttribute('aria-setsize', ids.length)
    const [info, strip, tempo, key, status, loads] = row.children
    drawCover(info.firstElementChild, t.id, covers.get(t.id))
    label(info.children[1], t.title)
    label(info.lastElementChild, t.artist || t.album)
    tempo.textContent = t.grid ? String(+t.grid.bpm.toFixed(2)) : '–'
    key.textContent = t.key || '–'
    if (t.wheel) {
      const wheel = document.createElement('small')
      wheel.textContent = t.wheel
      key.append(wheel)
    }
    const messages = problems(t)
    status.classList.toggle('problem', !!messages.length)
    status.title = messages.join(' · ')
    status.textContent = messages.length ? t.review || messages[0] : t.waiting === 'analysis' ? 'Waiting'
      : t.gridEdited || t.keyEdited ? 'Edited' : ''
    if (t.issues.length > 1) status.textContent += ' +' + (t.issues.length - 1)
    ;['A', 'B'].forEach((name, deck) => {
      const button = loads.children[deck]
      button.setAttribute('aria-label', 'Load ' + t.title + ' on deck ' + name)
      button.title = 'Load on deck ' + name + (deck ? ' (⇧→)' : ' (⇧←)')
      button.classList.toggle('there', mix.has(deck, t.id))
    })
    strip.title = mix.isOpen() ? '' : t.grid ? 'Click to open track · Drag to move the first beat' : 'Click to open track'
    strip.classList.toggle('grid', !!t.grid)
    strip.classList.toggle('unknown', !t.grid?.bar)
    drawStrip(strip, t)
  }

  function problems(t) {
    if (t.issues.length) return t.issues
    const messages = []
    if (!t.available) messages.push('Unavailable')
    // What the program hasn't finished is no question for the owner.
    if (t.waiting) return messages
    if (!t.grid) messages.push('No grid')
    else if (!t.grid.bar) messages.push('No bar')
    return messages
  }

  function drawStrip(strip, t) {
    const grid = previewGrid(t)
    const span = grid ? 16 * 60 / grid.bpm : Math.max(.001, t.seconds)
    const wave = waves.get(t.id)
    strip.querySelector('small').textContent = t.waiting === 'analysis' ? '' : wave ? (wave.error || '') : 'Loading…'
    drawWave(strip.firstElementChild, wave, grid ? grid.first - span * .375 : 0, span, grid)
  }

  function waveReady(id) {
    if (focused === id) drawEditor()
    if (focused !== null) return
    for (const row of rows.values()) {
      if (row.dataset.id === id) drawStrip(row.children[1], tracks.get(id))
    }
  }

  function coverReady(id) {
    for (const row of rows.values()) {
      if (row.dataset.id === id) drawCover(row.querySelector('img'), id, covers.get(id))
    }
  }

  function reveal() {
    const top = selected * rowHeight
    const before = list.scrollTop
    if (top < before) list.scrollTop = top
    else if (top + rowHeight > before + list.clientHeight) list.scrollTop = top + rowHeight - list.clientHeight
    return before !== list.scrollTop
  }

  function select(i, scroll = true) {
    if (i < 0 || i >= ids.length) return
    if (selected !== i) {
      cancelDrag()
      stop()
      selected = i
      position = current().grid?.first ?? 0
    }
    if (scroll) reveal()
    $('listen').disabled = !current().available || !current().seconds
    drawRows()
  }

  $('all').onclick = () => browse('all')
  $('review').onclick = () => browse('review')
  search.oninput = () => browse(filter, true)
  list.onscroll = () => {
    if (focused === null && drag) cancelDrag()
    drawRows()
  }

  // Keep the list and its exact selection behind Focus. The review count is
  // live, but finished rows only disappear on a new search or view change.
  function openFocus(i) {
    if (!ids[i]) return
    select(i, false)
    returnTop = list.scrollTop
    $('browser').hidden = true
    $('editor').hidden = false
    showTrack(ids[i])
  }

  function showTrack(id) {
    cancelDrag()
    stop()
    focused = id
    position = current().grid?.first ?? 0
    correct(false)
    tape.open(picture(), position)
    $('context').textContent = ids.includes(id) ? $('heading').textContent : 'All music'
    $('saved').textContent = ''
    $('workspace').scrollTop = 0
    $('editor').focus()
    renderEditor()
    waves.show([id])
    look(id)
  }

  // The open song goes first in what the program still has to find.
  function look(id) { decks.call('focus', { id }).catch(() => {}) }

  function back() {
    if (focused === null) return
    cancelDrag()
    tape.drop()
    stop()
    focused = null
    look('')
    position = current()?.grid?.first ?? 0
    $('browser').hidden = false
    $('editor').hidden = true
    list.scrollTop = returnTop
    if (behind) browse(filter, true, true)
    else renderList()
    behind = false
    list.focus({ preventScroll: true })
  }
  $('back').onclick = back

  // Two views of the same list. It stays the same element, at the same place.
  function view(mixing) {
    if (mixing === mix.isOpen() || closing) return
    back()
    cancelDrag()
    stop()
    $('prepareView').setAttribute('aria-pressed', !mixing)
    $('mixView').setAttribute('aria-pressed', mixing)
    list.setAttribute('aria-describedby', mixing ? 'mixHints' : 'hints')
    document.body.classList.toggle('mixing', mixing)
    if (mixing) mix.enter()
    else mix.leave()
    resize()
  }
  $('prepareView').onclick = () => view(false)
  $('mixView').onclick = $('backToMix').onclick = () => view(true)

  function nextReview() {
    if (reviewCount <= Number(!!current().issues.length)) return
    // Follow the playlist or search first. When it's exhausted, allow review
    // of the rest of the library without discarding the original list.
    // Review each sound once even when a playlist uses it more than once.
    const queue = lists.get(filter) ? [...new Set(ids)] : ids
    const start = queue.indexOf(focused)
    if (start >= 0) {
      for (let n = 1; n < queue.length; n++) {
        const id = queue[(start + n) % queue.length]
        if (id !== focused && tracks.get(id).issues.length) return id
      }
    }
    let first, seen = false
    for (const [id, t] of tracks) {
      if (id === focused) seen = true
      else if (t.issues.length) {
        if (seen) return id
        first ??= id
      }
    }
    return first
  }

  $('next').onclick = () => {
    const id = nextReview()
    if (id) showTrack(id)
  }

  function renderEditor() {
    const t = current(), g = t.grid
    label($('title'), t.title)
    label($('artist'), [t.artist, t.album].filter(Boolean).join(' · '))
    const messages = problems(t)
    $('issues').textContent = messages.join(' ') || (t.waiting === 'analysis' ? 'Waiting for its analysis' : '')
    $('issues').classList.toggle('problem', !!messages.length)
    $('duration').textContent = clock(t.seconds)
    $('play').disabled = !t.available || !t.seconds
    $('loop').disabled = !g || !t.available || g.first + 240 / g.bpm > t.seconds
    $('beatLabel').textContent = !g ? 'No grid' : g.bar ? 'First beat' : 'Beat · no bar'
    $('locate').firstElementChild.textContent = g ? clock(g.first) : 'Unset'
    $('edit').disabled = !g
    $('confirm').lastElementChild.textContent = g?.bar ? 'Confirm first beat' : 'Mark as first beat'
    for (const id of ['locate', 'confirm', 'minus', 'plus', 'earlier', 'later', 'double', 'half']) {
      $(id).disabled = !g
    }
    if (g) {
      $('minus').disabled = g.first < .001
      $('plus').disabled = g.first + .001 > t.seconds
      $('earlier').disabled = g.first < 60 / g.bpm
      $('later').disabled = g.first + 60 / g.bpm > t.seconds
      $('half').disabled = g.bpm < 2
      $('double').disabled = g.bpm > 500
    }
    if (document.activeElement !== $('tempo')) $('tempo').value = g ? +g.bpm.toFixed(5) : ''
    $('apply').textContent = g ? 'Apply' : 'Create grid at playhead'
    correct(correcting && !!g)
    $('set').hidden = !g
    $('key').value = t.key || ''
    $('confirmKey').disabled = !t.key
    $('resetGrid').disabled = !t.gridEdited
    $('resetKey').disabled = !t.keyEdited
    $('gridState').textContent = t.gridEdited ? 'Edited' : ''
    $('wheel').textContent = t.wheel || ''
    $('keyState').textContent = t.keyEdited ? 'Edited' : ''
    const next = nextReview()
    $('next').disabled = !next || !!saves
    $('next').title = next ? 'Next to check · ' + tracks.get(next).title : 'No other tracks to check'
    $('overview').setAttribute('aria-valuemax', t.seconds)
    $('wave').setAttribute('aria-valuemax', t.seconds)
    drawEditor()
  }

  // What the editor draws of the open song.
  function picture() {
    const t = current()
    return { seconds: t.seconds, grid: previewGrid(t), wave: waves.get(focused) }
  }

  function drawEditor() {
    if (focused === null) return
    const wave = waves.get(focused)
    tape.show(picture())
    $('waveInfo').textContent = wave ? (wave.error || '') : 'Loading waveform…'
    showPosition()
  }

  function showPosition() {
    if (focused === null) return
    const grid = previewGrid(current())
    $('position').textContent = clock(position)
    // While it plays, whoever listens to the screen hears whole seconds.
    const place = playing ? Math.floor(position) : position
    for (const [id, time] of [['overview', place], ['wave', correcting && grid ? grid.first : place]]) {
      if ($(id).getAttribute('aria-valuenow') === String(time)) continue
      $(id).setAttribute('aria-valuenow', time)
      $(id).setAttribute('aria-valuetext', clock(time))
    }
  }

  $('locate').onclick = () => seek(current().grid.first, true)

  function seekHint() {
    if (focused === null) return
    $('seekHint').textContent = !current()?.grid ? 'Seek to the first beat, then enter the tempo'
      : correcting ? 'Drag, or press ← →, to move the beat · ⌥ for 1 ms'
        : playing ? 'Press T on beat one to mark the nearest beat'
          : 'Click to seek · Drag to look around'
  }

  // Off, a drag on the waveform looks around, and Left and Right move the playhead. On, they move the beat.
  function correct(on) {
    correcting = on
    $('edit').setAttribute('aria-pressed', on)
    $('detail').classList.toggle('editing', on)
    $('wave').setAttribute('aria-label', on ? 'Waveform, move first beat' : 'Waveform, seek')
    seekHint()
    showPosition()
  }
  $('edit').onclick = () => {
    if (!drag && current()?.grid) correct(!correcting)
  }

  function transport() {
    seekHint()
    for (const id of ['listen', 'play']) {
      $(id).querySelector('use').setAttribute('href', playing ? '#pauseIcon' : '#playIcon')
      $(id).setAttribute('aria-label', playing ? 'Pause' : 'Play')
      $(id).lastElementChild.textContent = playing ? 'Pause' : 'Play'
    }
    $('loop').setAttribute('aria-pressed', looping)
  }

  let playback = 0

  function stop() {
    playback++
    if (playing) decks.player.stop()
    playing = looping = false
    transport()
    tape.rest(position)
  }

  function silent(token, error) {
    if (token !== playback) return
    stop()
    notice(error.message)
  }

  async function play(loop = false) {
    const t = current()
    if (!t?.available || !t.seconds) return
    stop()
    const token = playback
    looping = loop
    playing = true
    if (loop) position = t.grid.first
    if (position >= t.seconds) position = 0
    const end = loop ? position + 240 / t.grid.bpm : t.seconds
    transport()
    tape.play(position, loop ? [position, end] : null)
    showPosition()
    try { await decks.player.play(t.id, position, end, loop) }
    catch (error) { silent(token, error) }
  }

  decks.player.onTime(({ id, time, playing: active }) => {
    if (id !== current()?.id || !playing) return
    position = clamp(time, current().seconds)
    if (!active) {
      playing = looping = false
      transport()
      tape.rest(position)
    } else tape.time(position)
    showPosition()
  })

  // Another place in the sound, and nothing else: it never saves anything.
  function seek(time, home = false) {
    const { seconds } = current(), resume = playing
    const to = clamp(time, seconds)
    const same = playing && !looping && to < seconds
    if (!same) stop()
    position = to
    tape.place(to, home)
    showPosition()
    if (same) {
      const token = playback
      decks.player.seek(to).catch(error => silent(token, error))
    } else if (resume && to < seconds) play()
  }

  // Left and Right go from one beat line to the next. While it plays, Left just after a line means the one before.
  function step(direction, fine) {
    const { grid, seconds } = current()
    if (fine || !grid) return seek(position + direction * (fine ? .001 : 1))
    const beat = 60 / grid.bpm, n = (position - grid.first) / beat
    const line = direction > 0 ? Math.floor(n + .000001) + 1 : Math.ceil(n - (playing ? .4 : .000001)) - 1
    seek(Math.min(grid.first + line * beat, seconds))
  }

  $('listen').onclick = $('play').onclick = () => playing ? stop() : play()
  $('loop').onclick = () => looping ? stop() : play(true)
  $('overview').onclick = e => seek(e.offsetX / $('overview').clientWidth * current().seconds, true)

  // Serialize edits and list refreshes. Compute repeated nudges from the last
  // saved value, and capture the ID before any asynchronous work.
  function enqueue(task) {
    work = work.then(task).catch(error => notice(error.message))
    return work
  }

  // AppKit awaits this promise before terminating. Keep the edit queue alive
  // long enough to show a rejected correction and let the user act on it.
  // Asked again meanwhile, the answer is the same one.
  let leaving = null
  window.decksBeforeQuit = () => leaving ??= leave().finally(() => { leaving = null })

  async function leave() {
    // A name that is still open is saved too.
    $('listName').blur()
    closing = true
    quitFailed = false
    document.body.inert = true
    cancelDrag()
    stop()
    try {
      await decks.call('cancel')
      await work
      await decks.call('drain')
      if (!quitFailed) {
        await mix.close()
        return true
      }
    } catch (error) {
      notice(error.message)
    }
    closing = false
    document.body.inert = false
    settle()
    return false
  }

  // The list behind the editor isn't up to date.
  let behind = false

  function takeLists(answer) {
    canUndo = answer.canUndo
    lists.take(answer)
    if (filter !== 'all' && filter !== 'review' && !lists.get(filter)) {
      filter = 'all'
      search.value = ''
    }
    if (focused === null) browse(filter, true, true)
    else behind = true
  }

  function command(op, args, then) {
    if (closing || mix.isOpen() || focused !== null) return
    saves++
    updateCounts()
    enqueue(async () => {
      try {
        const now = args()
        if (!now) return
        const answer = await decks.call(op, now)
        takeLists(answer)
        then?.(answer)
      } catch (error) {
        if (closing) quitFailed = true
        unsaved = error.message
        // It can have changed somewhere else.
        await decks.call('playlists').then(takeLists, () => {})
        throw error
      } finally {
        saves--
        updateCounts()
        settle()
      }
    })
  }

  function save(field, change) {
    if (closing || mix.isOpen()) return
    const id = current()?.id
    const undo = field === 'undo'
    if (drag || (!undo && !id) || (undo && !canUndo && !saves)) return
    saves++
    $('saved').textContent = 'Saving…'
    $('next').disabled = true
    updateCounts()
    enqueue(async () => {
      let status = ''
      try {
        const value = change?.(tracks.get(id))
        if (value === null) return
        const result = undo ? await decks.call('undo') : await decks.call('edit', { id, field, value })
        if (!result.track) {
          takeLists(result)
          status = 'Undone in your playlists'
          if (focused !== null) notice(status)
          return
        }
        const t = result.track, old = tracks.get(t.id)
        arrived.delete(t.id)
        canUndo = result.canUndo
        reviewCount += Number(!!t.issues.length) - Number(!!old.issues.length)
        tracks.set(t.id, t)
        if (t.id === current()?.id && (field === 'grid' || field === 'resetGrid' || undo)) {
          stop()
          position = t.grid?.first ?? 0
          tape.place(position, true)
        }
        if (focused === null && filter === 'review' && !ids.length && reviewCount) {
          browse(filter, true)
        } else if (focused === null) {
          for (const [i, row] of rows) if (ids[i] === t.id) fillRow(row, i)
        }
        status = undo ? 'Undone · ' + t.title : 'Saved'
        if (undo && current()?.id !== t.id) notice(status)
        if (!undo && current()?.id !== t.id) status = ''
      } catch (error) {
        if (closing) quitFailed = true
        unsaved = error.message
        // A step that can't be taken back any more is gone.
        if (undo) await decks.call('playlists').then(takeLists, () => {})
        throw error
      } finally {
        saves--
        updateCounts()
        $('saved').textContent = saves ? 'Saving…' : status
        if (focused !== null) renderEditor()
        settle()
      }
    })
  }

  function move(t, steps, fine) {
    const g = t.grid
    if (!g || !steps) return null
    const unit = fine ? .001 : 60 / g.bpm
    const n = Math.min(Math.floor((t.seconds - g.first) / unit + 1e-9),
      Math.max(Math.ceil(-g.first / unit - 1e-9), steps))
    if (!n) return null
    return { ...g, first: clamp(g.first + n * unit, t.seconds), bar: fine ? g.bar : true }
  }

  function nudge(steps, fine) {
    if (current()?.grid) save('grid', t => move(t, steps, fine))
  }

  // A tap changes which beat starts a bar without moving the kicks off-grid.
  function tap() {
    if (!current()?.grid || !playing || saves) return
    const time = position
    save('grid', t => {
      const beat = 60 / t.grid.bpm
      const steps = Math.round((time - t.grid.first) / beat)
      const grid = move(t, steps, false) || t.grid
      return { ...grid, bar: true }
    })
  }

  $('earlier').onclick = () => nudge(-1, false)
  $('later').onclick = () => nudge(1, false)
  $('minus').onclick = () => nudge(-1, true)
  $('plus').onclick = () => nudge(1, true)
  $('set').onclick = () => {
    const first = position
    save('grid', t => ({ ...t.grid, first, bar: true }))
  }
  $('confirm').onclick = () => save('grid', t => ({ ...t.grid, bar: true }))
  $('half').onclick = () => save('grid', t => ({ ...t.grid, bpm: t.grid.bpm / 2 }))
  $('double').onclick = () => save('grid', t => ({ ...t.grid, bpm: t.grid.bpm * 2 }))
  $('apply').onclick = () => {
    const input = $('tempo')
    if (!input.reportValidity()) return
    const bpm = input.valueAsNumber, first = position
    input.blur()
    save('grid', t => t.grid ? { ...t.grid, bpm } : { first, bpm, bar: true })
  }
  for (const mode of ['', 'm']) {
    for (const note of 'C Db D Eb E F Gb G Ab A Bb B'.split(' ')) {
      $('key').add(new Option(note + mode, note + mode))
    }
  }
  $('key').onchange = e => {
    const value = e.target.value
    $('editor').focus()
    save('key', () => value)
  }
  $('confirmKey').onclick = () => save('key', t => t.key)
  $('resetGrid').onclick = () => save('resetGrid')
  $('resetKey').onclick = () => save('resetKey')
  $('undo').onclick = $('undoFocus').onclick = () => save('undo')

  function previewGrid(t) {
    return drag?.id === t.id && drag.grid ? drag.grid : t.grid
  }

  function startDrag(e, canvas) {
    // Control and a click is the other button on a Mac, and its end never comes.
    if (drag || e.button !== 0 || e.ctrlKey || !current()) return
    const t = current(), rect = canvas.getBoundingClientRect()
    // Even an unanalysed track can be opened. Wait until pointer-up to
    // distinguish a click from a pull, including one that snaps back to zero.
    const span = focused !== null ? tape.span() : t.grid ? 16 * 60 / t.grid.bpm : 0
    drag = {
      id: t.id, pointer: e.pointerId, canvas, x: e.clientX, y: e.clientY, from: t.grid,
      adjustable: !!t.grid && !saves,
      scale: span / rect.width, fine: e.altKey, center: tape.center(),
      time: focused !== null ? tape.timeAt(e) : 0,
    }
    canvas.setPointerCapture(e.pointerId)
  }

  $('wave').onpointerdown = e => correcting ? startDrag(e, $('wave')) : tape.grab(e)

  function pull(e) {
    if (drag?.pointer !== e.pointerId) return
    const dx = drag.x - e.clientX
    if (!drag.moved) {
      if (Math.hypot(dx, drag.y - e.clientY) < 4) return
      drag.moved = true
      if (!drag.adjustable) return
      drag.canvas.classList.add('pulling')
      stop()
    }
    if (!drag.adjustable) return
    const t = current()
    const steps = Math.round(dx * drag.scale / (drag.fine ? .001 : 60 / t.grid.bpm))
    drag.grid = move(t, steps, drag.fine)
    if (focused !== null) {
      const { first } = drag.grid ?? t.grid
      $('locate').firstElementChild.textContent = clock(first)
      tape.look(drag.center + first - t.grid.first, previewGrid(t))
      showPosition()
    } else drawStrip(drag.canvas.parentElement, t)
  }

  function cancelDrag() {
    if (!drag) return
    const old = drag
    drag = null
    if (old.canvas.hasPointerCapture(old.pointer)) old.canvas.releasePointerCapture(old.pointer)
    old.ended?.()
    if (!old.moved || !old.adjustable) return
    old.canvas.classList.remove('pulling')
    if (focused !== null) {
      tape.look(old.center, current().grid)
      renderEditor()
    } else drawStrip(old.canvas.parentElement, current())
  }

  window.addEventListener('pointermove', e => {
    // It was let go where nobody told us. A beat never follows a mouse without a press.
    if (drag?.pointer === e.pointerId && !(e.buttons & 1)) cancelDrag()
    else pull(e)
  })
  window.addEventListener('pointerup', e => {
    if (drag?.pointer !== e.pointerId) return
    pull(e)
    const { grid, from, time, moved } = drag
    cancelDrag()
    if (grid) save('grid', t => {
      // Beats that somebody else corrected meanwhile, such as on a player. The hand hasn't seen them.
      if (!t.gridEdited || JSON.stringify(t.grid) === JSON.stringify(from)) return grid
      notice('This beat was corrected somewhere else meanwhile, so yours was not saved. Look at it, and move it again if it is wrong.')
      return null
    })
    else if (!moved && focused === null) openFocus(selected)
    else if (!moved && focused !== null) seek(time)
    settle()
  })
  window.addEventListener('pointercancel', cancelDrag)
  window.addEventListener('lostpointercapture', cancelDrag)
  document.addEventListener('focusout', () => setTimeout(settle))
  window.addEventListener('blur', cancelDrag)

  function refresh() {
    return enqueue(async () => {
      let library
      try {
        // Not under a hand that moves a beat. The end of a preparation or of an update can wait for it.
        do {
          if (drag) await new Promise(done => { drag.ended = done })
          library = await decks.call('list')
        } while (drag)
      } catch (error) {
        failed = true
        if (!ids.length) renderList()
        throw error
      }
      if (failed) notice('')
      failed = false
      // All of it is older than this list.
      arrived.clear()
      const chosen = ids[selected]
      tracks.clear()
      index.clear()
      reviewCount = 0
      for (const t of library.tracks) {
        tracks.set(t.id, t)
        index.set(t.id, words([t.title, t.artist, t.album].join(' ')))
        if (t.issues.length) reviewCount++
      }
      canUndo = library.canUndo
      lists.take(library)
      $('sources').hidden = !library.folders.length
      $('folders').replaceChildren(...library.folders.map(path => {
        const li = document.createElement('li')
        const name = document.createElement('span')
        name.className = 'cut'
        name.dir = 'auto'
        li.title = path
        name.textContent = path.split('/').filter(Boolean).pop() || path
        li.append($('choose').firstElementChild.cloneNode(true), name)
        return li
      }))
      $('model').hidden = library.model
      showListening()
      waves.reset()
      covers.reset()
      loading = false
      if (filter !== 'all' && filter !== 'review' && !lists.get(filter)) filter = 'all'
      if (focused !== null && tracks.has(focused)) {
        // Preserve the review session even if preparation finished behind it.
        behind ||= !!places.length
        if (!places.length) ids = ids.filter(id => tracks.has(id))
        selected = ids[selected] === chosen ? selected : Math.max(0, ids.indexOf(chosen))
        updateCounts()
        renderEditor()
        waves.show([focused])
      } else {
        if (focused !== null) {
          ids = ids.filter(id => tracks.has(id))
          back()
        }
        browse(filter, true, true)
      }
      mix.refresh()
    })
  }

  // Not under a drag, a queued edit or a field in which the owner types.
  function handsFree() {
    return !drag && !tape.held() && !saves && !closing && !document.activeElement.matches('#tempo, #key')
  }

  // Take what was found about single songs, without reading the whole library again. Nothing that is on the screen
  // moves or stops because of it.
  function settle() {
    if (!arrived.size || !handsFree()) return
    let more = false
    for (const [id, t] of arrived) {
      const old = tracks.get(id)
      if (!old) {
        listed = false
        continue
      }
      tracks.set(id, t)
      reviewCount += Number(!!t.issues.length) - Number(!!old.issues.length)
      more ||= filter === 'review' && !!t.issues.length && !ids.includes(id)
      if (focused === null && !playing && id === ids[selected] && position === (old.grid?.first ?? 0)) {
        position = t.grid?.first ?? 0
      }
      waves.again(id)
    }
    if (focused !== null) {
      updateCounts()
      renderEditor()
      waves.show([focused])
    } else if (more) browse(filter, true, true)
    else {
      updateCounts()
      for (const [i, row] of rows) if (arrived.has(ids[i])) fillRow(row, i)
      drawRows()
    }
    arrived.clear()
    showListening()
    mix.refresh()
  }

  // One quiet line for the whole library. A single song never asks for anything because it waits for the AI.
  function showListening() {
    let left = 0
    for (const t of tracks.values()) if (t.waiting === 'model' && t.available) left++
    const [text, button] = $('listening').children
    $('listening').hidden = scanning || exporting || listening === null || !left
    text.textContent = (listening ? 'Finding first beats' : 'First beats') + '\n' + count(left)
      + (left === 1 ? ' song ' : ' songs ') + (listening ? 'left' : 'to go')
    button.textContent = listening ? 'Stop' : 'Go on'
    button.disabled = false
  }

  function showWarnings() {
    $('warnings').hidden = !warnings.length
    $('warnings').textContent = count(warnings.length) + (warnings.length === 1 ? ' warning…' : ' warnings…')
  }

  function working(words) {
    // What nobody asked for gives way, so these work beside it.
    $('choose').disabled = $('resume').disabled = $('copy').disabled = exporting || scanning === 'asked'
    $('cancel').disabled = false
    $('cancel').textContent = 'Cancel'
    $('stage').textContent = words
    $('file').textContent = ''
    document.querySelector('progress').removeAttribute('value')
    $('progress').hidden = false
  }

  function idle() {
    $('progress').hidden = true
    $('choose').disabled = $('resume').disabled = $('copy').disabled = false
  }

  // The export takes the bar at the bottom. A pass that nobody asked for waits meanwhile, and shows itself again after it.
  function begin(words) {
    if (exporting || scanning === 'asked' || dialogOpen() || closing) return false
    exporting = true
    notice('')
    working(words)
    showListening()
    return true
  }

  function end() {
    exporting = false
    idle()
    showListening()
  }

  decks.on({
    song(track) {
      arrived.set(track.id, track)
      settle()
    },
    listening(now) {
      // In a scan or an export, the model only gives way.
      listening = now.on || (scanning || exporting ? null : false)
      showListening()
      warnings = warnings.concat(now.warnings)
      showWarnings()
      if (now.error && !closing) notice(now.error)
    },
    progress({ stage, done, total, name }) {
      if (!scanning && !exporting || closing) return
      if ($('progress').hidden) working('')
      // The whole library once, when the new songs are in it. From then on each song comes by itself.
      if (stage === 'Analysing' && !listed && handsFree()) {
        listed = true
        refresh()
      }
      $('stage').textContent = stage + (total ? ' · ' + count(done) + ' / ' + count(total) : '')
      label($('file'), name || '')
      const bar = document.querySelector('progress')
      if (total) {
        bar.max = total
        bar.value = done
      } else bar.removeAttribute('value')
    },
  })

  // 'choose' and 'resume' look for music. 'continue' only finishes what was begun, says nothing when there is nothing,
  // and gives way to the other two. Beside a dialog or an export it only asks: the program does it when it can.
  async function scan(op) {
    const asked = op !== 'continue', before = scanning
    if (closing || before === 'asked' || (asked ? exporting || dialogOpen() : before)) return
    const number = ++scans
    listed = !asked
    scanning = asked ? 'asked' : 'continue'
    showListening()
    if (asked) {
      notice('')
      working(op === 'choose' ? 'Choose a folder' : 'Checking folders…')
      if (!ids.length) renderList()
    }
    let result = null, error = null
    try {
      result = await decks.call(op)
    } catch (e) {
      error = e
    }
    if (number !== scans) {
      // Another one took its place. What went wrong here still counts.
      warnings = warnings.concat(result?.warnings || [])
      showWarnings()
      return
    }
    if (error) notice(error.message)
    if (result) {
      warnings = asked ? result.warnings : warnings.concat(result.warnings)
      showWarnings()
      if (result.stopped) {
        listening = false
        notice('Preparation stopped. Use Rescan & resume to continue.')
      } else listening ||= null
    }
    scanning = false
    if (!exporting) $('choose').disabled = $('resume').disabled = $('copy').disabled = false
    if (!closing && !$('progress').hidden) await refresh()
    if (scanning || exporting) return
    idle()
    // No folder was chosen, so it goes on as before. What the owner had just stopped stays stopped.
    const back = before && !result && !error
    if (back && halted === number - 1) listening = false
    showListening()
    if (back && halted !== number - 1) scan('continue')
  }

  $('choose').onclick = () => scan('choose')
  $('resume').onclick = () => scan('resume')
  $('cancel').onclick = async () => {
    $('cancel').disabled = true
    $('cancel').textContent = 'Stopping…'
    if (!exporting) halted = scans
    // An export that is about to begin, or has just ended, doesn't take the passes with it.
    try { await decks.call('cancel', { export: exporting }) }
    catch (error) {
      notice(error.message)
      $('cancel').disabled = false
      $('cancel').textContent = 'Cancel'
    }
  }

  $('listening').lastElementChild.onclick = e => {
    e.target.disabled = true
    if (listening) decks.call('cancel').catch(error => notice(error.message))
    else scan('continue')
  }

  // Read-only reports. Long lists of file names are expanded in batches.
  function group(title, items, into = $('results')) {
    if (!items.length) return
    const heading = document.createElement('h2'), ul = document.createElement('ul')
    const more = document.createElement('button')
    heading.textContent = title + ' · ' + count(items.length)
    more.textContent = 'Show more'
    let i = 0
    more.onclick = () => {
      const end = Math.min(i + 100, items.length)
      while (i < end) {
        const item = document.createElement('li')
        item.textContent = items[i++]
        ul.append(item)
      }
      more.hidden = i === items.length
    }
    into.append(heading, ul, more)
    more.onclick()
  }

  function report(usb) {
    stop()
    $('sheetTitle').textContent = usb ? 'USB preview' : 'Preparation warnings'
    $('drivePanel').hidden = $('refresh').hidden = !usb
    $('results').replaceChildren()
    sheet.showModal()
    $('report').scrollTop = 0
    if (usb) drives()
    else group('Warnings', warnings)
  }

  async function drives() {
    const n = ++reportNumber
    const previous = $('drives').value
    $('drives').replaceChildren()
    $('drives').hidden = true
    $('results').textContent = 'Looking for drives…'
    try {
      const drives = await decks.call('drives')
      if (n !== reportNumber) return
      if (!drives.length) {
        $('results').textContent = 'Connect a USB drive and click Refresh.'
        return
      }
      for (const drive of drives) {
        $('drives').add(new Option([drive.name, drive.format, drive.path].join(' · '), drive.id))
      }
      if (drives.some(d => d.id === previous)) $('drives').value = previous
      $('drives').hidden = false
      preview()
    } catch (error) {
      if (n === reportNumber) $('results').textContent = error.message
    }
  }

  async function preview() {
    const n = ++reportNumber
    $('results').textContent = 'Comparing tracks…'
    try {
      const { add, remove, keep, warnings } = await decks.call('preview', { id: $('drives').value })
      if (n !== reportNumber) return
      $('results').textContent = count(add.length) + ' to add · ' + count(remove.length) + ' to remove · ' + count(keep) + ' to keep'
      group('Warnings', warnings)
      group('Would remove', remove)
      group('Would add', add)
    } catch (error) {
      if (n === reportNumber) $('results').textContent = error.message
    }
  }
  $('usb').onclick = () => report(true)
  $('copy').onclick = () => {
    stop()
    unsaved = ''
    openExport()
  }
  $('warnings').onclick = () => report(false)
  $('close').onclick = () => sheet.close()
  sheet.onclose = () => { reportNumber++ }
  $('refresh').onclick = drives
  $('drives').onchange = preview

  function find() {
    if (dialogOpen()) return
    back()
    search.focus()
    search.select()
  }

  window.addEventListener('decks-open', () => scan('choose'))
  window.addEventListener('decks-audio-error', e => notice(e.detail))
  window.addEventListener('decks-find', find)
  window.addEventListener('decks-undo', () => {
    if (!dialogOpen() && !document.activeElement.matches('input, select')) save('undo')
  })

  window.addEventListener('keydown', e => {
    if (dialogOpen() || e.isComposing || e.defaultPrevented) return
    const input = e.target.matches?.('input, select')
    const mod = e.metaKey || e.ctrlKey
    if (drag) {
      if (e.key === 'Escape') cancelDrag()
      e.preventDefault()
      return
    }
    if (mod) {
      if (e.altKey || e.shiftKey) return
      const key = e.key.toLowerCase()
      if (key === 'f') find()
      else if (key === 'o' && !e.repeat) scan('choose')
      else if (key === 'z' && !input) {
        if (!e.repeat) save('undo')
      } else return
      e.preventDefault()
      return
    }
    if (input) {
      if (e.target === search && ['Enter', 'ArrowDown'].includes(e.key)) {
        if (ids.length) list.focus()
      } else if (e.target === $('tempo') && e.key === 'Enter') {
        if (!e.repeat) $('apply').click()
      } else if (e.key === 'Escape' && e.target === $('tempo')) {
        $('editor').focus()
        renderEditor()
      } else return
      e.preventDefault()
      return
    }
    const editing = focused !== null
    if (!editing && !mix.isOpen() && lists.key(e)) {
      e.preventDefault()
      return
    }
    if (e.key === 'Escape' && editing) correcting ? correct(false) : back()
    else if (e.target.matches?.('button') && ['Enter', ' '].includes(e.key)) {
      if (e.repeat) e.preventDefault()
      return
    } else if (mix.isOpen() && [' ', 'Enter', 'ArrowLeft', 'ArrowRight'].includes(e.key)) {
      // Nothing here opens, plays or corrects a track by accident.
      const deck = e.key === 'ArrowLeft' ? 0 : 1
      if (e.shiftKey && !e.altKey && !e.repeat && e.key.startsWith('Arrow') && current() && !reveal()) {
        mix.load(deck, current())
      }
    } else if (editing && e.key.toLowerCase() === 't' && !e.altKey) {
      if (!e.repeat) tap()
    } else if (editing && e.key.toLowerCase() === 'e' && !e.altKey) {
      if (!e.repeat) $('edit').onclick()
    } else if (e.key === ' ' && !e.altKey) {
      if (!e.repeat) $('play').onclick()
    } else if (!editing && e.key === 'Enter') {
      if (!e.repeat && current()) openFocus(selected)
    } else if (!editing && ['ArrowDown', 'ArrowUp'].includes(e.key)) {
      list.focus()
      select(selected + (e.key === 'ArrowDown' ? 1 : -1))
    } else if (e.key === 'ArrowLeft' || e.key === 'ArrowRight') {
      const direction = e.key === 'ArrowLeft' ? -1 : 1
      if (e.target === $('overview')) seek(position + direction * (e.altKey ? .001 : 1), true)
      else if (editing && !correcting) step(direction, e.altKey)
      else if (editing || !reveal()) nudge(direction, e.altKey)
    } else if (!editing && !e.altKey && e.key.length === 1) {
      search.focus()
      search.value = e.key
      browse(filter, true)
    } else return
    e.preventDefault()
  })

  function resize() {
    if (focused === null) {
      // An empty list is hidden and has no width.
      if (!list.clientWidth) return
      $('columns').style.width = list.clientWidth + 'px'
      drawRows(true)
    } else drawEditor()
  }
  const observer = new ResizeObserver(resize)
  observer.observe(list)
  observer.observe($('detail'))
  matchMedia('(prefers-color-scheme: dark)').addEventListener('change', () => {
    resize()
    mix.redraw()
  })
  renderList()
  // After quitting in the middle, it goes on where it was.
  refresh().then(() => { if (!failed) scan('continue') })
  // WebKit can start this page again while the decks play on.
  mix.waiting().then(loaded => { if (loaded) view(true) })
})()
