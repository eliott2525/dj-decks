// The crate on the left: the tracks that need you, all tracks, and the playlists.
import { app } from '../core/store.js'
import { bpmOf, keyOf, keySure, search } from '../core/library.js'
import { list } from '../core/draw.js'
import { el, lights } from '../core/stage.js'

const SORTS = { new: (a, b) => a.days - b.days || a.id - b.id, name: (a, b) => a.title.localeCompare(b.title), bpm: (a, b) => bpmOf(a) - bpmOf(b) || a.title.localeCompare(b.title), key: (a, b) => parseInt(keyOf(a)) - parseInt(keyOf(b)) || keyOf(a).localeCompare(keyOf(b)) || a.title.localeCompare(b.title) }
const n = (x) => x.toLocaleString('en-US')

/** Your own file has no key until you choose one: this page can't find it. */
export const keyKnown = (t) => !t.mine || t.key.yours !== null

/**
 * The lit row IS the track on the machine: `at` only looks where that track stands in the list. So the playlist keys can never mean another track.
 *   choose(id)  shows this track on the machine      play(id)  plays it      say(text)  a sentence on the display
 *   keep()      the id of the track that is being repaired: it stays in the list      changed()  the list is another one
 */
export function crate({ choose, play, keep, say, focus, drag, music, changed }) {
  const me = { tab: 'all', open: null, sort: 'new', text: '', items: [], picked: new Set(), get at() { return me.items.findIndex((t) => t.id === app.playing.id) }, get chosen() { return me.items[me.at] } }
  const button = (name, words, f, more = {}) => el('button', { type: 'button', className: name, textContent: words, onclick: f, ...more })
  const tabs = ['need', 'all', 'lists'].map((id) => el('button', { type: 'button', className: 'tab', data: { id }, onclick: () => me.go(id) }, el('span'), el('b')))
  // While you type, the first track that is found goes on the machine: it is lit, and Return plays it.
  const find = el('input', { type: 'text', className: 'find', placeholder: 'Search', spellcheck: false, aria: { label: 'Search' }, onfocus: () => focus(), oninput: () => { me.text = find.value; me.picked.clear(); if (me.tab === 'lists' && !me.open || me.tab === 'need') { me.tab = 'all'; me.open = null } box.scrollTop = 0; me.fill(); if (me.text.trim() && me.items.length) me.pick(0, true); else me.show() } })
  const sorts = el('div', { className: 'sorts', role: 'group', aria: { label: 'Sort' } }, [['new', 'New'], ['name', 'Name'], ['bpm', 'BPM'], ['key', 'Key']].map(([id, words]) => button('sort', words, () => { me.sort = id; me.fill(); me.show() }, { data: { id } })))
  const name = el('input', { type: 'text', className: 'name', maxLength: 60, spellcheck: false, title: 'Click to change the name', aria: { label: 'Name of the playlist' }, onchange: () => { if (me.open) app.rename(me.open, name.value) }, onkeydown: (e) => { if (e.key === 'Enter' || e.key === 'Escape') { if (e.key === 'Escape') name.value = app.playlist(me.open).name; name.blur(); e.stopPropagation() } } })
  const head = el('div', { className: 'listhead' }, button('mini', '‹', () => me.go('lists'), { title: 'All playlists', aria: { label: 'All playlists' } }), name, button('mini wide', 'Delete', () => { const p = app.playlist(me.open); app.removeList(p.id); me.go('lists'); say(`“${p.name}” is deleted. The tracks stay. Undo brings it back.`) }))
  const line = el('p', { className: 'line' })
  const box = el('div', { className: 'rows', tabIndex: -1 }), lists = el('div', { className: 'lists' }), nothing = el('p', { className: 'nothing' }), mark = el('div', { className: 'between', hidden: true })
  const wholeList = button('listfirst', '', () => { const p = app.playlist(me.open), ids = waiting(p); app.first(ids); say(`“${p.name}” is next in the analysis: ${ids.length === 1 ? '1 track' : `${ids.length} tracks`}.`) })
  const foot = el('div', { className: 'foot' })
  const root = el('aside', { className: 'crate', aria: { label: 'Tracks' } }, lights(), el('div', { className: 'tabs' }, tabs), find, sorts, head, line, wholeList, box, lists, nothing, foot)
  box.append(mark)

  const rows = list({ box, height: 44,
    make() {
      // The list can move while the analysis runs. A button works for the track that was there when you pressed.
      const mine = () => { const id = e.pressed ?? me.items[e.index].id; e.pressed = null; return id }
      const e = el('div', { className: 'track' }, el('i', { className: 'dot' }), el('div', { className: 'words' }, el('b'), el('span')), el('div', { className: 'facts' }, el('b'), el('span')), button('out', '×', () => { const id = mine(); if (!me.open) return; app.takeFrom(me.open, me.picked.has(id) ? me.selected() : [id]); say('Taken out of the playlist. Undo puts it back.') }, { title: 'Take out of the playlist', aria: { label: 'Take out of the playlist' } }), button('firstone', 'First', () => { const t = app.track(mine()); app.first([t.id]); say(`“${t.title}” is next in the analysis.`) }, { title: 'Analyse this track before all others' }))
      e.addEventListener('pointerdown', (ev) => { if (ev.button) return; if (ev.target.closest('button')) e.pressed = me.items[e.index]?.id; else press(ev, e) })
      return e
    },
    paint(e, t, i) {
      const [dot, words, facts] = e.children, waits = t.state !== 'ready', here = app.playing.id === t.id
      e.className = `track${here || me.picked.has(t.id) ? ' picked' : ''}${here && app.playing.on ? ' playing' : ''}${waits ? ' waits' : ''}${me.open ? ' inlist' : ''}`
      dot.hidden = !app.needs(t); words.children[0].textContent = t.name; words.children[1].textContent = t.artist; e.title = `${t.name}, ${t.artist}`
      facts.children[0].textContent = waits || !keyKnown(t) ? '' : `${keyOf(t)}${keySure(t) ? '' : '?'}`; facts.children[1].textContent = waits ? (t.state === 'work' ? 'Now' : '') : bpmOf(t)
      e.children[4].hidden = t.state !== 'wait'; e.children[3].hidden = !me.open
    },
  })
  let last = { at: 0 }
  function press(ev, e) {
    const t = me.items[e.index]; if (!t) return
    // The second click of a double click means the same track, also when the list moved after the first one.
    const twice = performance.now() - last.at < 400 && Math.hypot(ev.clientX - last.x, ev.clientY - last.y) < 6
    const ids = me.picked.has(t.id) ? me.selected() : [t.id]
    drag(ev, ids, ids.length > 1 ? `${ids.length} tracks` : t.title, {
      // Between two rows of the open playlist: the new place.
      over(x, y, hit) { const inside = me.open && !me.text && hit?.closest('.rows'); if (!inside) { mark.hidden = true; return false } const r = box.getBoundingClientRect(), k = r.height / box.clientHeight; me.place = Math.max(0, Math.min(me.items.length, Math.round(((y - r.top) / k + box.scrollTop) / 44))); mark.hidden = false; mark.style.top = `${me.place * 44 - 1}px`; return true },
      drop() { mark.hidden = true; if (!app.playlist(me.open)) return; const at = me.place; app.changeList(me.open, 'Order changed', (p) => { const mine = (x) => !ids.includes(x); p.ids = [...p.ids.slice(0, at).filter(mine), ...ids, ...p.ids.slice(at).filter(mine)] }); say('New order. Undo puts it back.') },
      none() { mark.hidden = true },
      click() {
        if (twice) return play(last.id)
        last = { at: performance.now(), x: ev.clientX, y: ev.clientY, id: t.id }; focus()
        const i = me.items.indexOf(t), at = me.at
        // Several rows: the track on the machine is always one of them.
        if (at >= 0 && i >= 0 && ev.shiftKey) { me.picked = new Set(me.items.slice(Math.min(i, at), Math.max(i, at) + 1).map((x) => x.id)); rows.redraw(); changed() }
        else if (at >= 0 && i !== at && (ev.metaKey || ev.ctrlKey)) { me.picked.add(me.items[at].id); me.picked.has(t.id) ? me.picked.delete(t.id) : me.picked.add(t.id); rows.redraw(); changed() }
        else if (t.state !== 'ready') say(`“${t.title}” isn’t ready yet. Press First and it is next.`)
        else choose(t.id)
      },
    })
  }
  const waiting = (p) => p.ids.filter((id) => app.track(id)?.state !== 'ready')
  let drawn = ''
  function drawLists() {
    // Only when something changed: a row that is built again under your finger loses the click.
    const now = JSON.stringify(app.playlists.map((p) => [p.id, p.name, p.ids.length])); if (now === drawn) return; drawn = now
    lists.replaceChildren(...app.playlists.map((p) => el('button', { type: 'button', className: 'plist', data: { drop: 'list', list: p.id }, onclick: () => me.open_(p.id) }, el('b', { textContent: p.name }), el('span', { textContent: n(p.ids.length) }))),
      el('button', { type: 'button', className: 'plist add', data: { drop: 'new' }, onclick: () => { const p = app.newList('New playlist'); me.open_(p.id); name.focus(); name.select() } }, el('b', { textContent: '+ New playlist' })))
  }
  function drawFoot() {
    drawListFirst()
    const w = app.work, key = (words, f) => el('button', { type: 'button', className: 'key', onclick: f }, el('b', { textContent: words }))
    const state = w.running ? 'run' : app.scan && !app.scan.done ? 'scan' : 'idle'
    if (foot.dataset.state !== state) {
      foot.dataset.state = state
      if (state === 'run') foot.replaceChildren(key('Pause', () => app.pause()), el('button', { type: 'button', className: 'status', title: 'Show it on the display', onclick: () => music() }, el('b'), el('span')))
      else foot.replaceChildren(key('Add a folder', () => { music(); if (!app.addFolder()) say(app.added ? 'This folder is already in the app. New files in it are added by themselves.' : 'The files are being counted.') }), key('Bring rekordbox playlists', () => music()))
    }
    if (state === 'run') { foot.children[0].firstChild.textContent = w.paused ? 'Go on' : 'Pause'; foot.children[1].children[0].textContent = `${n(w.done)} of ${n(w.total)}`; foot.children[1].children[1].textContent = w.paused ? 'Paused' : `${left()} left` }
  }
  /** While the analysis runs: this playlist before all others. */
  function drawListFirst() {
    const p = app.work.running && me.open && !line.near && app.playlist(me.open), ids = p ? waiting(p) : [], set = new Set(ids), next = ids.length > 0 && app.work.queue.slice(0, ids.length).every((id) => set.has(id)), words = next ? 'This playlist is next' : 'Analyse this playlist first'
    if (wholeList.textContent !== words) wholeList.textContent = words
    wholeList.disabled = next; wholeList.hidden = !ids.length; root.classList.toggle('lower', ids.length > 0)
  }
  const left = me.left = () => { const m = Math.ceil(app.secondsLeft / 60); return m > 59 ? `${Math.floor(m / 60)} h ${m % 60} min` : `${m} min` }

  Object.assign(me, {
    root, rows, foot: drawFoot,
    go(tab) { me.tab = tab; me.open = null; me.text = find.value = ''; me.picked.clear(); me.fill(); me.show() },
    open_(id) { me.go('lists'); me.open = id; me.fill(); me.show() },
    /** Builds the list again. */
    fill() {
      if (me.open && !app.playlist(me.open)) me.open = null
      const p = me.open && app.playlist(me.open), all = app.tracks
      let items = [], near = false
      if (p) { items = search(p.ids.map(app.track).filter(Boolean), me.text); near = !!items.near }
      else if (me.tab === 'need') items = all.filter((t) => app.needs(t) || t.id === keep())
      else if (me.tab === 'all') { const hits = search(all, me.text); near = !!hits.near && hits.length > 0; items = hits.slice().sort(SORTS[me.sort]); if (app.work.running && me.sort === 'new') items = [...items.filter((t) => t.state === 'ready'), ...items.filter((t) => t.state !== 'ready')] }
      near &&= items.length > 0; line.near = near
      me.items = items
      if (me.picked.size) { me.picked = new Set(items.filter((t) => me.picked.has(t.id)).map((t) => t.id)); if (me.picked.size < 2) me.picked.clear() }
      const need = app.todo.length, numbers = { need, all: all.length, lists: app.playlists.length }, words = { need: 'Need you', all: 'All', lists: 'Playlists' }
      for (const b of tabs) { const id = b.dataset.id; b.children[0].textContent = words[id]; b.children[1].textContent = n(numbers[id]); b.setAttribute('aria-pressed', String(id === me.tab)) }
      sorts.hidden = me.tab !== 'all' || near; for (const b of sorts.children) b.setAttribute('aria-pressed', String(b.dataset.id === me.sort))
      head.hidden = !p || near; if (p && document.activeElement !== name) name.value = p.name
      line.hidden = !near && (me.tab === 'all' || !!p || me.tab === 'need' && !items.length); line.textContent = near ? 'Nothing is called that. Close to it:' : me.tab === 'need' ? 'The app isn’t sure of the first beat.' : 'Drag tracks on a playlist.'
      box.hidden = me.tab === 'lists' && !p; lists.hidden = !box.hidden
      nothing.hidden = box.hidden || items.length > 0
      nothing.textContent = !all.length ? 'No tracks yet.' : me.text.trim() ? `Nothing is called “${me.text.trim()}”.` : p ? 'This playlist is empty. Drag tracks here from “All”, or choose a track and press the key of this playlist.' : 'Nothing needs you.'
      if (!lists.hidden) drawLists()
      drawFoot(); rows.set(items); changed()
    },
    /** The next row that is ready, from row i on. A track that isn't analysed yet can't go on the machine. `turned`: he turns the wheel. */
    pick(i, first = false, turned = false) {
      const all = me.items, at = me.at, dir = !first && i < at ? -1 : 1, ready = (k, d) => { while (all[k] && all[k].state !== 'ready') k += d; return all[k] }
      i = Math.max(0, Math.min(all.length - 1, i))
      const t = ready(i, dir) ?? (first ? null : ready(i, -dir))
      if (t) choose(t.id, turned)
    },
    /** Another track is on the machine: its row is lit. */
    chose() { me.picked.clear(); if (me.tab === 'need') me.fill(); if (me.at >= 0) rows.show(me.at); else rows.redraw() },
    show() { if (me.at >= 0) rows.show(me.at); else { box.scrollTop = 0; rows.redraw() } },
    /** What the playlist keys mean: the rows you chose, or the one track on the machine. */
    selected: () => me.picked.size > 1 ? me.items.filter((t) => me.picked.has(t.id)).map((t) => t.id) : app.track(app.playing.id) ? [app.playing.id] : [],
    /** Begins a search with these letters. */
    typeIn(text) { find.focus(); find.value = text; find.oninput() },
    find() { find.focus(); find.select() }, field: find,
    cancel() { last = { at: 0 }; mark.hidden = true },
  })
  return me
}
