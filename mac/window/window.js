'use strict'

// The choice of the screen: one deck, two decks, or the library. The top edge that moves the window, and Undo.
app.part('window', () => {
  const VIEWS = [['one', 'One deck', 'One song with a large waveform'], ['two', 'Two decks', 'Mix two songs'], ['music', 'Library', 'Small decks, more songs']]
  const screens = document.getElementById('screens')
  const tell = words => window.webkit?.messageHandlers?.window?.postMessage(words)

  // The one of the last time. The Mac keeps it.
  if (VIEWS.some(([view]) => view === window.decksView)) app.view = window.decksView
  for (const [view, name, words] of VIEWS) {
    app.element(`<button tabindex="0" data-view="${view}" title="${words}">${name}</button>`, screens).onclick = () => app.show(view)
    addEventListener('decks-' + view, () => app.show(view))
  }

  // One deck takes the other one out of the picture, and it goes on playing: only Pause may end a sound. While this
  // screen is open, that deck has a line of its own, also after Pause, so that nothing moves under the hand.
  const other = app.piece('other', -1, `<b>B</b><button tabindex="0" class="hold"></button>
    <p class="cut"><strong></strong> <span></span></p><small></small><time></time><button tabindex="0" class="both">Show deck B</button>`)
  other.setAttribute('role', 'group')
  other.setAttribute('aria-label', 'Deck B')
  const [, hold, song, how, left, both] = other.children
  const text = (element, value) => { if (element.textContent !== value) element.textContent = value }
  let beside = false

  function watch() {
    const on = app.decks[1]
    beside = app.view === 'one' && !!on && (beside || on.busy)
    other.hidden = !beside
    if (!beside) return
    text(song.firstElementChild, on.title)
    text(song.lastElementChild, on.artist)
    text(how, on.busy ? 'still playing' : 'paused')
    text(hold, on.state === 'playing' ? 'Pause' : 'Play')
    text(left, '−' + app.clock((on.seconds - app.place(1)) / (1 + on.tempo)))
  }
  hold.onpointerdown = event => {
    if (event.button) return
    app.press(1, 'play', undefined, event)
    // The keys stay with the deck in the picture.
    app.active = 0
  }
  // A key or a screen reader clicks without a pointer.
  hold.onclick = event => { if (!event.detail) { app.press(1, 'play', undefined, event); app.active = 0 } }
  both.onclick = () => app.show('two')

  app.on('state', watch)
  app.on('view', () => {
    if (app.view === 'one') app.active = 0
    for (const button of screens.children) button.setAttribute('aria-pressed', button.dataset.view === app.view)
    beside = false
    watch()
    tell(app.view)
  })

  // The page lies under the title bar. What is empty there moves the window, as a title bar does.
  for (const edge of [document.getElementById('top'), document.getElementById('side')]) {
    edge.addEventListener('mousedown', event => {
      const hit = event.target.closest('button, input, select, label, canvas, a, [role], [tabindex]')
      if (event.button || event.defaultPrevented || event.clientY >= 46 || (hit && edge.contains(hit))) return
      event.preventDefault()
      tell(event.detail === 2 ? 'zoom' : 'move')
    })
  }
  // A click on a screen leaves the keys where they were, such as in the list.
  screens.onmousedown = other.onmousedown = event => event.preventDefault()
  // Neither does a click on any other button, so the space bar stays Play and never presses the last button again. A Mac
  // does it like this by itself, and Tab still goes to them. A field that is open closes first.
  addEventListener('mousedown', event => {
    if (event.target.closest('button') && !event.target.closest('dialog, .menu') && !document.activeElement?.matches('input, textarea')) event.preventDefault()
  })
  // The menu of a browser has Reload in it.
  addEventListener('contextmenu', event => { if (!event.target.matches('input, textarea')) event.preventDefault() })

  function undo() {
    const before = new Set(app.playlists.map(one => one.key))
    app.change('undo', () => {
      if (app.canUndo) return {}
      app.say('Nothing to undo.')
    }).then(answer => {
      if (!answer) return
      // What was said before isn't true any more.
      const back = app.playlists.find(one => !before.has(one.key))
      app.say(answer.track ? `“${answer.track.title}” is as it was before.` : back ? `“${back.name}” is back.` : 'Undone.')
    }, () => {})
  }
  addEventListener('decks-undo', undo)
  addEventListener('keydown', event => {
    if (!(event.metaKey || event.ctrlKey) || event.shiftKey || event.altKey || event.key.toLowerCase() !== 'z') return
    if (event.target.matches('input, textarea')) return
    event.preventDefault()
    if (!event.repeat) undo()
  })
})

// The sidebar: all music, the playlists of the owner, and those that come from folders and files.
app.part('side', () => {
  // So many songs of a playlist are looked at for its picture.
  const LOOK = 12
  const lists = document.getElementById('lists')
  const icon = path => `<svg viewBox="0 0 22 22" aria-hidden="true"><path d="${path}"/></svg>`
  const note = icon('M8 16V5l10-2v11M8 16a2.6 2.6 0 1 1-5 0 2.6 2.6 0 0 1 5 0ZM18 14a2.6 2.6 0 1 1-5 0 2.6 2.6 0 0 1 5 0Z')
  lists.innerHTML = `
    <div class="item" role="link" data-key="all">${note}<span class="cut">All music</span><em></em></div>
    <h2 id="ownTitle">Playlists</h2>
    <button class="item" id="fresh">${icon('M11 5v12M5 11h12')}<span class="cut">New playlist</span></button>
    <div id="own" role="group" aria-labelledby="ownTitle"></div>
    <div class="head"><h2 id="foundTitle">Folders</h2><button id="folders" tabindex="0" aria-haspopup="dialog" aria-label="Edit folders">Edit</button></div>
    <div id="found" role="group" aria-labelledby="foundTitle"></div>
    <button class="item" id="gone" aria-expanded="false">${icon('M4 6h14M9 6V4h4v2M6 6l1 12h8l1-12')}<span class="cut">Deleted playlists</span><em></em></button>
    <div id="thrown" role="group" aria-label="Deleted playlists"></div>`
  const [everything] = lists.children
  const [own, fresh, folders, found, gone, thrown] = ['own', 'fresh', 'folders', 'found', 'gone', 'thrown']
    .map(id => document.getElementById(id))
  const menu = app.element(`<div class="menu" role="menu" aria-label="Playlist" tabindex="-1" hidden>
    <button role="menuitem" tabindex="-1">Rename</button><button role="menuitem" tabindex="-1">Delete</button></div>`, document.body)

  const mine = one => one?.kind === 'own'
  const count = n => n.toLocaleString() + (n === 1 ? ' song' : ' songs')

  /* ---------- what the hand has done already ---------- */

  // A change shows at once: until its answer is there, it is made again on top of what the program says. So each of
  // these can run twice and gives the same.
  const pending = new Set()
  const shown = () => [...pending].reduce((all, change) => change(all), app.playlists)
  // A new playlist has a key of its own until the program gives it one. What is meant for it waits for that.
  const born = new Map(), coming = new Set()
  let serial = 0
  const real = key => born.get(key) ?? key
  const get = key => shown().find(one => one.key === real(key))

  // Gives the answer, or null when it was refused. app.change has said why by then.
  function change(op, args, show) {
    pending.add(show)
    draw()
    const settle = answer => {
      pending.delete(show)
      if (answer?.made) {
        // The row stays the same one, because a finger can be on it.
        const row = rowOf(show.key)
        if (row) {
          rowOf(answer.made)?.remove()
          name(row, answer.made)
        }
        born.set(show.key, answer.made)
      }
      draw()
      return answer
    }
    // At once and not a step later: the change that comes next asks for the new key straight away.
    return app.change(op, args).then(settle, () => settle(null))
  }

  function put(key, ids) {
    let before = 0
    change('playlistAdd', () => {
      before = app.playlist(real(key))?.ids.length ?? 0
      // Its playlist was refused, and the window has said so.
      return key in drafts && !born.has(key) ? null : { id: real(key), ids }
    }, all => all.map(one => {
      if (one.key !== real(key)) return one
      const there = new Set(one.ids)
      return { ...one, ids: [...one.ids, ...ids.filter(id => !there.has(id))] }
    })).then(answer => {
      const list = answer && app.playlist(real(key))
      if (!list) return
      const added = list.ids.length - before, there = ids.length - added
      const what = ids.length === 1 ? `“${app.songs.get(ids[0])?.title ?? 'This song'}”` : count(added)
      if (!added) app.say(ids.length === 1 ? `${what} is already in “${list.name}”.` : `All of them are already in “${list.name}”.`)
      else app.say(`${what} added to “${list.name}”.` + (there ? ` ${there.toLocaleString()} ${there === 1 ? 'was' : 'were'} already there.` : ''))
    })
  }

  // `before` is the key of a playlist of the owner, or null for the end.
  function place(key, before) {
    change('playlistPlace', () => ({ id: real(key), before: before && real(before) }), all => {
      const one = all.find(each => each.key === real(key))
      if (!one) return all
      const rest = all.filter(each => each !== one), at = before ? rest.findIndex(each => each.key === real(before)) : -1
      rest.splice(at < 0 ? rest.filter(mine).length : at, 0, one)
      return rest
    })
  }

  function step(key, by) {
    const all = shown().filter(mine), n = all.findIndex(one => one.key === real(key)), to = n + by
    if (n >= 0 && all[to]) place(key, (by < 0 ? all[to] : all[to + 1])?.key ?? null)
  }

  function remove(key) {
    const list = get(key)
    if (!mine(list)) return
    // Only "All music" is safe under a second press of the same key.
    everything.focus({ preventScroll: true })
    if (app.open === list.key) app.browse('all')
    change('playlistDelete', () => ({ id: real(key) }), all => all.filter(one => one.key !== real(key)))
      .then(answer => { if (answer) app.say(`“${list.name}” is deleted. ⌘Z brings it back.`) })
  }

  async function bring(key) {
    if (coming.has(key)) return
    const open = app.open
    coming.add(key)
    const answer = await change('playlistBack', () => ({ id: key }), all => all)
    coming.delete(key)
    draw()
    // Meanwhile the hand can have gone on.
    if (answer) app.say(`“${get(key)?.name}” is back.`)
    if (answer && app.open === open) { app.browse(key); look(key) }
  }

  /* ---------- names ---------- */

  const drafts = {}
  let naming = null
  const NEW = 'New playlist'

  // Puts a field over the name of a playlist. `done` gets the new name, or nothing when it stays.
  function write(key, words, done) {
    finish(true)
    const row = rowOf(key)
    if (!row) return
    const field = app.element(`<input aria-label="Name of the playlist" maxlength="200" spellcheck="false" autocomplete="off">`)
    field.value = words
    naming = { row, field, done }
    row.append(field)
    row.classList.add('names')
    field.onkeydown = event => {
      event.stopPropagation()
      // The Enter that ends a word in Japanese has the number 229 on a Mac.
      if (event.isComposing || event.keyCode === 229) return
      if (event.key === 'Enter') finish(true)
      if (event.key === 'Escape') finish(false)
    }
    // When the window goes to the back, the field is still the active element, and what was typed waits here.
    field.onblur = () => { if (document.activeElement !== field) finish(true) }
    row.scrollIntoView({ block: 'nearest' })
    field.focus()
    field.select()
  }

  function finish(keep) {
    if (!naming) return
    const { row, field, done } = naming, had = document.activeElement === field
    naming = null
    row.classList.remove('names')
    field.remove()
    done(keep ? field.value.trim() : '', keep)
    if (had) (row.isConnected ? row.firstElementChild : document.getElementById('list')).focus({ preventScroll: true })
  }

  function rename(key) {
    const list = get(key)
    if (!mine(list)) return
    write(real(key), list.name, words => {
      if (!words || words === list.name) return
      change('playlistName', () => ({ id: real(key), name: words }),
        all => all.map(one => one.key === real(key) ? { ...one, name: words } : one))
    })
  }

  // The program hears of a new playlist when it has its name. So one Undo takes it back.
  function make(ids = []) {
    // The second click of a double-click.
    if (naming?.empty && !ids.length && naming.field.value === NEW) return naming.field.focus()
    finish(true)
    const open = app.open, key = 'new ' + ++serial, draft = drafts[key] = { key, name: NEW, kind: 'own', ids, items: [] }
    const show = all => [...all, draft]
    show.key = key
    pending.add(show)
    draw()
    write(key, draft.name, async (words, keep) => {
      // Escape takes back an empty one. One with songs is there already, and stays.
      if (!keep && !ids.length) {
        pending.delete(show)
        return draw()
      }
      if (words) draft.name = words
      const answer = await change('playlistMake', () => ({ name: draft.name, ids }), show)
      if (answer && !ids.length && app.open === open) app.browse(answer.made)
    })
    if (naming) naming.empty = !ids.length
  }

  /* ---------- rows ---------- */

  const rowOf = key => Array.from(own.children).find(row => row.dataset.key === real(key))
  const listOf = element => element.closest?.('.pl')?.dataset.key
  const stops = () => Array.from(lists.querySelectorAll('.item')).filter(item => item.offsetParent)

  function name(row, key) {
    row.dataset.key = key
    if (row.parentElement !== thrown) row.firstElementChild.dataset.key = key
  }

  const watched = new Set()
  const watch = new IntersectionObserver(news => {
    for (const { target, isIntersecting } of news) watched[isIntersecting ? 'add' : 'delete'](target)
    pictures()
  }, { root: lists })

  // A playlist is a link and no button. A button that was clicked takes the space bar, and that has to stay Play.
  function build(box) {
    const row = app.element(`<div class="pl"><div class="item" role="${box === thrown ? 'button' : 'link'}" tabindex="-1">
      <span class="quilt"></span><span class="cut"></span><em>${box === thrown ? 'Restore' : ''}</em></div></div>`)
    if (box === own) app.element(`<button class="more" tabindex="-1" aria-haspopup="menu">${icon('M5 11h.01M11 11h.01M17 11h.01')}</button>`, row)
    if (box !== thrown) watch.observe(row)
    return row
  }

  // A row that stays is the same element: one that is put in again loses its click and the keys.
  function fill(box, wanted) {
    const old = new Map(Array.from(box.children, row => [row.dataset.key, row]))
    wanted.forEach((one, n) => {
      const row = old.get(one.key) ?? build(box)
      old.delete(one.key)
      if (box.children[n] !== row) {
        const active = row.contains(document.activeElement) && document.activeElement
        const typing = naming?.row === row && naming
        if (typing) naming = null
        box.insertBefore(row, box.children[n] ?? null)
        if (active) active.focus({ preventScroll: true })
        naming = typing || naming
      }
      name(row, one.key)
      const [picture, words, number] = row.firstElementChild.children, songs = one.ids?.length ?? one.count
      if (words.textContent !== one.name) words.textContent = one.name
      if (box !== thrown) number.textContent = songs.toLocaleString()
      row.firstElementChild.title = box === own ? one.name : box === found
        ? `${one.name}\nFrom a ${one.kind}. It can’t be changed here.` : `${one.name}\n${count(songs)}`
      if (box === thrown) row.firstElementChild.setAttribute('aria-label', `Restore ${one.name}, ${count(songs)}`)
      if (box === own) row.children[1].setAttribute('aria-label', 'More for ' + one.name)
      const first = one.ids?.slice(0, LOOK).join()
      if (row.first !== first) Object.assign(row, { first, ids: one.ids?.slice(0, LOOK), drawn: false })
    })
    for (const row of old.values()) {
      watch.unobserve(row)
      watched.delete(row)
      if (naming?.row === row) naming = null
      row.remove()
    }
  }

  function draw() {
    const all = shown(), deleted = app.deleted.filter(one => !coming.has(one.key))
    everything.lastElementChild.textContent = app.songs.size.toLocaleString()
    fill(own, all.filter(mine))
    fill(found, all.filter(one => !mine(one)))
    fill(thrown, deleted)
    folders.parentElement.hidden = !app.songs.size && !app.folders.length && !found.children.length
    gone.hidden = !deleted.length
    gone.lastElementChild.textContent = deleted.length.toLocaleString()
    thrown.hidden = !deleted.length || gone.getAttribute('aria-expanded') !== 'true'
    for (const item of stops()) item.setAttribute('aria-current', item.dataset.key === app.open)
    stop()
    pictures()
  }

  // Tab comes to one row, and the arrows go on from there.
  function stop(item = document.activeElement) {
    const all = stops()
    const at = all.includes(item) ? item : all.find(one => one.dataset.key === app.open) ?? everything
    for (const one of lists.querySelectorAll('.item')) one.tabIndex = one === at ? 0 : -1
  }

  function look(key) {
    const row = rowOf(key)
    row?.scrollIntoView({ block: 'nearest' })
    row?.firstElementChild.focus({ preventScroll: true })
  }

  /* ---------- the small pictures ---------- */

  // The first four covers that differ, or the first one. A song without a cover gives way to the next.
  function pictures() {
    const wanted = []
    for (const row of watched) {
      if (row.drawn) continue
      const covers = new Set()
      let waits = 0
      for (const id of row.ids) {
        if (covers.size + waits > 3) break
        if (!app.songs.has(id)) continue
        const cover = app.covers.get(id)
        wanted.push(id)
        if (!cover) waits++
        else if (cover.data) covers.add(cover.data)
      }
      if (waits) continue
      row.drawn = true
      const shown = covers.size > 3 ? [...covers] : [...covers].slice(0, 1)
      const quilt = row.querySelector('.quilt')
      quilt.replaceChildren(...shown.map(data => Object.assign(new Image(), { src: data, alt: '' })))
      if (!shown.length) quilt.innerHTML = note
    }
    app.covers.want('side', wanted)
  }

  /* ---------- hands ---------- */

  function options(key, x, y) {
    menu.dataset.key = key
    menu.hidden = false
    menu.style.left = Math.min(x, innerWidth - menu.offsetWidth - 8) + 'px'
    menu.style.top = Math.min(y, innerHeight - menu.offsetHeight - 8) + 'px'
    menu.focus()
  }
  function shut() {
    if (menu.hidden) return
    const had = menu.contains(document.activeElement)
    menu.hidden = true
    if (had) look(menu.dataset.key)
  }
  menu.onclick = event => {
    const key = menu.dataset.key, first = event.target === menu.firstElementChild
    shut()
    if (first) rename(key)
    else if (event.target === menu.lastElementChild) remove(key)
  }
  menu.onkeydown = event => {
    if (event.key === 'Escape' || event.key === 'Tab') shut()
    else if (['ArrowDown', 'ArrowUp'].includes(event.key)) {
      const last = event.target === menu.firstElementChild || event.target === menu && event.key === 'ArrowUp'
      ;(last ? menu.lastElementChild : menu.firstElementChild).focus()
    } else return
    event.preventDefault()
    event.stopPropagation()
  }
  addEventListener('pointerdown', event => { if (!menu.contains(event.target)) shut() }, true)
  for (const what of ['blur', 'resize']) addEventListener(what, shut)
  lists.addEventListener('scroll', shut)

  lists.onclick = event => {
    // The whole page has the class `more` too while the line of the effects is open.
    const key = listOf(event.target), item = event.target.closest('.item'), more = event.target.closest('#own .more')
    if (event.target === folders) app.sources()
    else if (more) {
      const { left, bottom } = more.getBoundingClientRect()
      options(key, left, bottom + 4)
    } else if (!item) return
    else if (item === fresh) make()
    else if (item === gone) {
      gone.setAttribute('aria-expanded', gone.getAttribute('aria-expanded') !== 'true')
      draw()
      if (!thrown.hidden) thrown.lastElementChild.scrollIntoView({ block: 'nearest' })
    } else if (thrown.contains(item)) bring(key)
    // One without its key yet opens by itself.
    else if (!(key in drafts) || born.has(key)) app.browse(item.dataset.key)
  }
  // These leave the keys where they are.
  lists.onmousedown = event => { if (event.target.closest('button') || thrown.contains(event.target)) event.preventDefault() }
  lists.ondblclick = event => { if (own.contains(event.target) && event.target.closest('.item')) rename(listOf(event.target)) }
  lists.addEventListener('contextmenu', event => {
    if (!own.contains(event.target) || event.target.matches('input')) return
    finish(true)
    options(listOf(event.target), event.clientX, event.clientY)
  })
  lists.onpointerdown = event => {
    const item = event.target.closest('.item')
    if (item && own.contains(item)) app.carry(event, { list: listOf(item), label: get(listOf(item))?.name ?? '' })
  }
  lists.addEventListener('focusin', event => { if (event.target.matches('.item')) stop(event.target) })

  lists.onkeydown = event => {
    const item = event.target.closest('.item')
    if (!item || event.metaKey || event.ctrlKey) return
    const key = own.contains(item) && listOf(item), way = { ArrowUp: -1, ArrowDown: 1 }[event.key]
    const all = stops(), to = { Home: all[0], End: all.at(-1) }[event.key] ?? (way && all[all.indexOf(item) + way])
    if (way && event.altKey) { if (key) step(key, way) }
    else if (way || to) {
      to?.focus()
      if (to?.dataset.key) app.browse(to.dataset.key)
    } else if (event.key === 'F2') { if (key) rename(key) }
    else if (['Backspace', 'Delete'].includes(event.key)) {
      // A song of the open playlist looks chosen too, so nobody can know which of the two goes.
      if (key && !event.repeat) app.say(`Click a song to remove it. To delete “${get(key).name}”, use its ··· button.`)
    }
    else if (event.key === 'Enter' && !item.matches('button')) item.click()
    else return
    event.preventDefault()
    event.stopPropagation()
  }

  /* ---------- what a hand brings ---------- */

  const hit = (row, y) => { const box = row.getBoundingClientRect(); return y >= box.top && y < box.bottom }

  function aim(load, { clientY: y }) {
    const rows = Array.from(own.children)
    if (!load.list) {
      const row = [...rows, fresh, ...found.children].find(one => hit(one, y))
      return row && { row, mark: found.contains(row) ? '' : 'over' }
    }
    const { top, bottom, height } = own.getBoundingClientRect(), tall = height / rows.length
    // Beyond them it goes nowhere.
    if (!rows.length || y < top - tall || y >= bottom + tall) return null
    const n = app.clamp(Math.round((y - top) / tall), 0, rows.length)
    const from = rows.findIndex(row => row.dataset.key === real(load.list)), still = n === from || n === from + 1
    return { row: rows[n] ?? rows.at(-1), mark: still ? '' : rows[n] ? 'before' : 'after', before: rows[n]?.dataset.key ?? null }
  }
  function mark(at) {
    for (const row of [...own.children, fresh]) {
      for (const how of ['over', 'before', 'after']) row.classList.toggle(how, row === at?.row && how === at.mark)
    }
  }
  app.receive(lists, {
    lists: true, scroll: () => lists,
    over(load, event) {
      const at = aim(load, event)
      mark(at)
      return !!at
    },
    leave: () => mark(null),
    drop(load, event) {
      const at = aim(load, event)
      if (!at) return false
      if (load.list) return at.mark ? place(load.list, at.before) : false
      if (at.row === fresh) return make([...new Set(load.ids)])
      const list = get(at.row.dataset.key)
      if (mine(list)) return put(at.row.dataset.key, load.ids)
      app.say(`“${list.name}” comes from a ${list.kind}, so it can’t be changed. Drop the songs on a playlist of your own.`)
      return false
    },
  })

  for (const what of ['playlists', 'open']) app.on(what, draw)
  app.on('songs', () => {
    // A cover that was missing can be there now.
    for (const row of [...own.children, ...found.children]) row.drawn = false
    draw()
  })
  app.on('cover', pictures)
  app.on('closing', () => finish(true))
  addEventListener('decks-new', () => make())
})
