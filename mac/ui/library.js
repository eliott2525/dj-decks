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
// `command(op, args, then)` works out the arguments when its turn comes, after the commands before it.
function playlistView({ rows, command, browse, notice, select }) {
  const $ = id => document.getElementById(id)
  const list = $('list'), name = $('listName'), add = $('addTo'), back = $('bringBack')
  const FRESH = 'new'
  let lists = [], held = null

  const get = key => lists.find(one => one.key === key)
  const mine = () => get(rows.open())?.kind === 'own'

  // The program always sends all playlists as they are now, so nothing is worked out here.
  function take(answer) {
    lists = answer.playlists
    $('ownLists').replaceChildren(...lists.filter(one => one.kind === 'own').map(button))
    $('playlists').replaceChildren(...lists.filter(one => one.kind !== 'own').map(button))
    $('collections').hidden = !$('playlists').children.length
    const own = lists.filter(one => one.kind === 'own').map(one => new Option(one.name, one.key))
    add.replaceChildren(new Option('Add to playlist…', ''), ...own, new Option('New playlist', FRESH))
    back.replaceChildren(new Option('Deleted playlists…', ''),
      ...answer.deleted.map(one => new Option(one.name + ' (' + one.count + ')', one.key)))
    back.hidden = !answer.deleted.length
  }

  function button(one) {
    const button = document.createElement('button')
    button.append($('all').firstElementChild.cloneNode(true), document.createElement('span'), document.createElement('span'))
    button.firstChild.firstChild.setAttribute('href', '#listIcon')
    button.children[1].className = 'cut'
    button.children[1].textContent = button.children[1].title = one.name
    button.lastChild.textContent = one.ids.length.toLocaleString()
    button.dataset.key = one.key
    button.onclick = () => browse(one.key)
    if (one.kind === 'own') button.onpointerdown = e => grab(e, { list: one.key, title: one.name })
    return button
  }

  function show() {
    const open = rows.open()
    for (const button of document.querySelectorAll('#ownLists button, #playlists button')) {
      button.setAttribute('aria-current', button.dataset.key === open)
    }
    name.hidden = $('deleteList').hidden = !mine()
    if (document.activeElement !== name) name.value = get(open)?.name ?? ''
    $('arrangeHint').textContent = mine() ? 'Drag to sort, or ⌥↑ ⌥↓ · ⌫ takes a track out' : 'Drag tracks onto a playlist'
    add.disabled = !rows.chosen()
  }

  function make(ids) {
    command('playlistMake', () => ({ name: 'New playlist', ids }), answer => {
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
    command('playlistDelete', () => ({ id }), () => browse('all'))
  }
  name.onchange = () => {
    const id = rows.open(), text = name.value
    if (mine()) command('playlistName', () => ({ id, name: text }))
  }
  name.onkeydown = e => {
    if (e.isComposing || !['Enter', 'Escape'].includes(e.key)) return
    if (e.key === 'Escape') name.value = get(rows.open()).name
    e.preventDefault()
    e.stopPropagation()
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
    if (id) command('playlistBack', () => ({ id }), () => browse(id))
  }

  // Returns whether this key was for a playlist.
  function key(e) {
    const step = e.altKey && { ArrowUp: -1, ArrowDown: 1 }[e.key]
    const out = !e.altKey && ['Backspace', 'Delete'].includes(e.key)
    if (!mine() || !step && !out || !rows.chosen() || out && e.target.matches?.('button')) return false
    if (out && e.repeat) return true
    const id = rows.open()
    if (out) command('playlistRemove', () => ({ id, items: [rows.chosen().place] }))
    else if (rows.ordered()) {
      command('playlistMove', () => {
        const { n, place } = rows.chosen()
        const to = n + step
        return to >= 0 && to < rows.count() && { id, items: [place], before: rows.place(step < 0 ? to : to + 1) }
      }, select)
    }
    return true
  }

  // A track that goes onto a playlist or to another place, or a playlist that goes before another one.
  function grab(e, what) {
    if (e.button === 0) held = { ...what, x: e.clientX, y: e.clientY, pointer: e.pointerId }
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
    } else if (!held.list && under?.closest('#list') && mine() && rows.ordered()) {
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
      const id = rows.open()
      command('playlistMove', () => ({ id, items: [what.place], before: to.before }), select)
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

  return { take, get, show, key, grab }
}
