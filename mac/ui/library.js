'use strict'

// Covers and playlists. This is a plain first version, and it decides nothing about how the library will look: another
// page only needs the messages in BRIDGE.md.

async function fetchCover(id) {
  try {
    return { data: await decks.call('cover', { id, side: 80 }) || '' }
  } catch (error) {
    return { error: error.message }
  }
}

// One clear pixel. Without any address, a browser draws a frame for a broken picture.
const NO_COVER = 'data:image/gif;base64,R0lGODlhAQABAAAAACH5BAEKAAEALAAAAAABAAEAAAICTAEAOw=='

// What was there stays until the answer comes, so a list that is read again doesn't flicker.
function drawCover(image, id, cover) {
  if (!cover && image.dataset.id === id) return
  image.dataset.id = id
  image.src = cover?.data || NO_COVER
}

// `rows` is the list on the screen: `chosen()`, `place(n)` with the number of a place or nothing, `count()`, `height`,
// `open()` with the key of the open playlist, and `ordered()`, false while a search hides some of its places.
// `command(op, args, then)` works out the arguments when its turn comes, after the commands before it. The hand can have
// chosen something else by then. So what a command is about is read before, and only its new place is worked out late.
function playlistView({ rows, command, browse, notice, select }) {
  const $ = id => document.getElementById(id)
  const list = $('list'), name = $('listName'), add = $('addTo'), back = $('bringBack')
  const FRESH = 'new'
  let lists = [], held = null, naming = null

  const get = key => lists.find(one => one.key === key)
  const mine = () => get(rows.open())?.kind === 'own'

  // The program always sends all playlists as they are now, so nothing is worked out here.
  function take(answer) {
    lists = answer.playlists
    const own = lists.filter(one => one.kind === 'own')
    buttons($('ownLists'), own)
    buttons($('playlists'), lists.filter(one => one.kind !== 'own'))
    $('collections').hidden = !$('playlists').children.length
    options(add, [['Add to playlist…', ''], ...own.map(one => [one.name, one.key]), ['New playlist', FRESH]])
    options(back, [['Deleted playlists…', ''], ...answer.deleted.map(one => [one.name + ' (' + one.count + ')', one.key])])
    back.hidden = !answer.deleted.length
  }

  // An answer can come while a button is held down or a menu is open. What stays the same isn't touched: a button that
  // is put in again loses its click.
  function buttons(box, wanted) {
    const old = new Map(Array.from(box.children, one => [one.dataset.key, one]))
    const now = wanted.map(one => {
      const each = old.get(one.key) ?? button(one)
      each.children[1].textContent = each.children[1].title = one.name
      each.lastChild.textContent = one.ids.length.toLocaleString()
      return each
    })
    if (now.length !== old.size || now.some((one, n) => box.children[n] !== one)) box.replaceChildren(...now)
  }

  function options(menu, wanted) {
    const same = menu.length === wanted.length
      && wanted.every(([text, value], n) => menu.options[n].text === text && menu.options[n].value === value)
    if (!same) menu.replaceChildren(...wanted.map(one => new Option(...one)))
  }

  function button({ key, kind }) {
    const button = document.createElement('button')
    button.append($('all').firstElementChild.cloneNode(true), document.createElement('span'), document.createElement('span'))
    button.firstChild.firstChild.setAttribute('href', '#listIcon')
    button.children[1].className = 'cut'
    button.dataset.key = key
    button.onclick = () => browse(key)
    if (kind === 'own') button.onpointerdown = e => grab(e, { list: key, title: get(key).name })
    return button
  }

  function show() {
    const open = rows.open()
    // What was typed belongs to the playlist that was open.
    if (naming !== null && naming !== open) name.blur()
    for (const button of document.querySelectorAll('#ownLists button, #playlists button')) {
      button.setAttribute('aria-current', button.dataset.key === open)
    }
    name.hidden = $('deleteList').hidden = !mine()
    if (document.activeElement !== name) name.value = get(open)?.name ?? ''
    $('arrangeHint').textContent = mine() ? 'Drag to sort, or ⌥↑ ⌥↓ · ⌫ takes a track out' : 'Drag tracks onto a playlist'
    add.disabled = !rows.chosen()
  }

  function make(ids) {
    const open = rows.open(), active = document.activeElement
    command('playlistMake', () => ({ name: 'New playlist', ids }), answer => {
      // Meanwhile the hand can have gone on with something else.
      if (rows.open() !== open || document.activeElement !== active) return
      name.blur()
      browse(answer.made)
      name.focus()
      name.select()
    })
  }

  function put(track, key) {
    let before
    command('playlistAdd', () => {
      before = get(key)?.ids.length
      return { id: key, ids: [track.id] }
    }, () => {
      const now = get(key)
      if (now.ids.length === before) notice('“' + track.title + '” is already in “' + now.name + '”.')
    })
  }

  $('makeList').onclick = () => make([])
  $('deleteList').onclick = () => {
    const id = rows.open()
    command('playlistDelete', () => ({ id }))
  }
  name.onfocus = () => { naming = rows.open() }
  // When the window goes to the back, this is still the active element, and what was typed still waits here.
  name.onblur = () => { if (document.activeElement !== name) naming = null }
  name.onchange = () => {
    const list = get(naming ?? rows.open()), text = name.value
    if (list && text.trim()) {
      // The answer brings the name as it is saved, or the old one.
      list.name = text
      command('playlistName', () => ({ id: list.key, name: text }))
    } else name.value = list?.name ?? ''
  }
  name.onkeydown = e => {
    if (e.isComposing || !['Enter', 'Escape'].includes(e.key)) return
    if (e.key === 'Escape') name.value = get(rows.open()).name
    e.preventDefault()
    e.stopPropagation()
    // An empty list is hidden, and can't take the focus away from here.
    name.blur()
    list.focus()
    show()
  }
  add.onchange = () => {
    const key = add.value, track = rows.chosen()
    add.value = ''
    if (track && key) key === FRESH ? make([track.id]) : put(track, key)
  }
  back.onchange = () => {
    const id = back.value
    back.value = ''
    if (id) command('playlistBack', () => ({ id }), () => browse(id))
  }

  // Returns whether this key was for a playlist.
  function key(e) {
    const step = e.altKey && { ArrowUp: -1, ArrowDown: 1 }[e.key]
    // Only in the list. After a click in the sidebar, the hand means something else.
    const out = !e.altKey && ['Backspace', 'Delete'].includes(e.key) && document.activeElement === list
    if (!mine() || !step && !out || !rows.chosen()) return false
    if (out && e.repeat) return true
    const id = rows.open(), { place } = rows.chosen()
    if (out) command('playlistRemove', () => get(id)?.items.includes(place) && { id, items: [place] })
    else if (rows.ordered()) {
      list.focus({ preventScroll: true })
      command('playlistMove', () => {
        const items = get(id)?.items ?? [], n = items.indexOf(place), to = n + step
        return n >= 0 && to >= 0 && to < items.length && { id, items: [place], before: items[step < 0 ? to : to + 1] }
      }, () => { if (rows.open() === id) select() })
    }
    return true
  }

  // A track that goes onto a playlist or to another place, or a playlist that goes before another one.
  function grab(e, what) {
    if (e.button === 0) held = { ...what, from: rows.open(), x: e.clientX, y: e.clientY, pointer: e.pointerId }
  }

  function pull(e) {
    if (held?.pointer !== e.pointerId) return
    if (!e.buttons) return drop(false)
    if (!held.ghost) {
      if (Math.hypot(e.clientX - held.x, e.clientY - held.y) < 6) return
      held.ghost = document.createElement('div')
      held.ghost.id = 'ghost'
      held.ghost.textContent = held.title
      document.body.append(held.ghost)
      held.timer = setInterval(aim, 30)
    }
    held.x = e.clientX
    held.y = e.clientY
    held.ghost.style.transform = 'translate(' + (held.x + 12) + 'px,' + (held.y + 8) + 'px)'
    aim()
  }

  // Where it would go now. At the edge of the list, the list goes along.
  function aim() {
    unmark()
    held.to = null
    const under = document.elementFromPoint(held.x, held.y)
    const button = under?.closest('#ownLists button')
    if (button) {
      const box = button.getBoundingClientRect()
      const below = held.y > box.y + box.height / 2
      held.to = held.list ? { before: (below ? button.nextElementSibling : button)?.dataset.key } : { list: button.dataset.key }
      button.classList.add(!held.list ? 'into' : below ? 'after' : 'before')
    } else if (!held.list && under?.closest('#list') && rows.open() === held.from && mine() && rows.ordered()) {
      const box = list.getBoundingClientRect()
      if (held.y < box.y + 26) list.scrollTop -= 8
      else if (held.y > box.bottom - 26) list.scrollTop += 8
      const n = Math.min(rows.count(), Math.max(0, Math.round((held.y - box.y + list.scrollTop) / rows.height)))
      held.to = { before: rows.place(n) }
      $('insert').hidden = false
      $('insert').style.top = Math.max(0, n * rows.height - 1) + 'px'
    }
  }

  function unmark() {
    $('insert').hidden = true
    for (const one of $('ownLists').children) one.classList.remove('into', 'before', 'after')
  }

  function drop(done) {
    if (!held) return
    const { ghost, timer, to, ...what } = held
    held = null
    clearInterval(timer)
    ghost?.remove()
    unmark()
    if (!done || !ghost || !to) return
    if (what.list) command('playlistPlace', () => ({ id: what.list, before: to.before }))
    else if (to.list) put(what, to.list)
    else {
      const id = what.from
      command('playlistMove', () => ({ id, items: [what.place], before: to.before }),
        () => { if (rows.open() === id) select() })
    }
  }

  window.addEventListener('pointermove', pull)
  window.addEventListener('pointerup', e => { if (held?.pointer === e.pointerId) drop(true) })
  window.addEventListener('pointercancel', () => drop(false))
  window.addEventListener('blur', () => drop(false))
  // While a hand drags, keys only end it.
  window.addEventListener('keydown', e => {
    if (!held?.ghost) return
    if (e.key === 'Escape') drop(false)
    e.preventDefault()
    e.stopImmediatePropagation()
  }, true)

  return { take, get, show, key, grab, all: () => lists }
}
