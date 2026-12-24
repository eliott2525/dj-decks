// The crate on the left: the tracks that need you, all tracks, and the playlists.
import { app } from '../core/store.js'
import { bpmOf, keyOf, keySure, search } from '../core/library.js'
import { list } from '../core/draw.js'
import { el, lights } from '../core/stage.js'

const SORTS = { new: (a, b) => a.days - b.days || a.id - b.id, name: (a, b) => a.title.localeCompare(b.title), bpm: (a, b) => bpmOf(a) - bpmOf(b) || a.title.localeCompare(b.title), key: (a, b) => parseInt(keyOf(a)) - parseInt(keyOf(b)) || keyOf(a).localeCompare(keyOf(b)) || a.title.localeCompare(b.title) }
const n = (x) => x.toLocaleString('en-US')

/** put(id): on the machine. changed(): the list is another one. keep(): the id of the track that is being repaired, it stays in the list. say(text): a sentence on the display. */
export function crate({ put, keep, say, focus, drag, music, changed }) {
  const me = { tab: 'all', open: null, sort: 'new', text: '', items: [], at: 0, picked: new Set(), get chosen() { return me.items[me.at] } }
  const button = (name, words, f, more = {}) => el('button', { type: 'button', className: name, textContent: words, onclick: f, ...more })
  const tabs = ['need', 'all', 'lists'].map((id) => el('button', { type: 'button', className: 'tab', data: { id }, onclick: () => me.go(id) }, el('span'), el('b')))
  const find = el('input', { type: 'text', className: 'find', placeholder: 'Search', spellcheck: false, aria: { label: 'Search' }, oninput: () => { me.text = find.value; me.at = 0; box.scrollTop = 0; if (me.tab === 'lists' && !me.open || me.tab === 'need') me.go('all', true); else me.fill() } })
  const sorts = el('div', { className: 'sorts', role: 'group', aria: { label: 'Sort' } }, [['new', 'New'], ['name', 'Name'], ['bpm', 'BPM'], ['key', 'Key']].map(([id, words]) => button('sort', words, () => { me.sort = id; me.at = 0; box.scrollTop = 0; me.fill() }, { data: { id } })))
  const name = el('input', { type: 'text', className: 'name', maxLength: 60, spellcheck: false, title: 'Click to change the name', aria: { label: 'Name of the playlist' }, onchange: () => { if (me.open) app.rename(me.open, name.value) }, onkeydown: (e) => { if (e.key === 'Enter' || e.key === 'Escape') { if (e.key === 'Escape') name.value = app.playlist(me.open).name; name.blur(); e.stopPropagation() } } })
  const head = el('div', { className: 'listhead' }, button('mini', '‹', () => me.go('lists'), { title: 'All playlists', aria: { label: 'All playlists' } }), name, button('mini wide', 'Delete', () => { const p = app.playlist(me.open); app.removeList(p.id); me.go('lists'); say(`“${p.name}” is deleted. The tracks stay. Undo brings it back.`) }))
  const line = el('p', { className: 'line' })
  const box = el('div', { className: 'rows', tabIndex: -1 }), lists = el('div', { className: 'lists' }), nothing = el('p', { className: 'nothing' }), mark = el('div', { className: 'between', hidden: true })
  const foot = el('div', { className: 'foot' })
  const root = el('aside', { className: 'crate', aria: { label: 'Tracks' } }, lights(), el('div', { className: 'tabs' }, tabs), find, sorts, head, line, box, lists, nothing, foot)
  box.append(mark)

  const rows = list({ box, height: 44,
    make() {
      const e = el('div', { className: 'track' }, el('i', { className: 'dot' }), el('div', { className: 'words' }, el('b'), el('span')), el('div', { className: 'facts' }, el('b'), el('span')), button('out', '×', (ev) => { ev.stopPropagation(); const id = me.items[e.index].id; app.takeFrom(me.open, me.picked.has(id) ? [...me.picked] : [id]); say('Taken out of the playlist. Undo puts it back.') }, { title: 'Take out of the playlist', aria: { label: 'Take out of the playlist' } }), button('firstone', 'First', (ev) => { ev.stopPropagation(); const t = me.items[e.index]; app.first([t.id]); say(`“${t.title}” is next in the analysis.`) }, { title: 'Analyse this track before all others' }))
      e.addEventListener('pointerdown', (ev) => { if (!ev.button && !ev.target.closest('button')) press(ev, e) })
      e.addEventListener('dblclick', (ev) => { if (!ev.target.closest('button')) put(me.items[e.index].id) })
      return e
    },
    paint(e, t, i) {
      const [dot, words, facts] = e.children, waits = t.state !== 'ready'
      e.className = `track${me.picked.has(t.id) ? ' picked' : ''}${app.playing.id === t.id ? ' playing' : ''}${waits ? ' waits' : ''}${me.open ? ' inlist' : ''}`
      dot.hidden = !app.needs(t); words.children[0].textContent = t.name; words.children[1].textContent = t.artist; e.title = `${t.name}, ${t.artist}`
      facts.children[0].textContent = waits ? '' : `${keyOf(t)}${keySure(t) ? '' : '?'}`; facts.children[1].textContent = waits ? (t.state === 'work' ? 'Now' : '') : bpmOf(t)
      e.children[4].hidden = t.state !== 'wait'; e.children[3].hidden = !me.open
    },
  })
  function press(ev, e) {
    const i = e.index, t = me.items[i]; focus()
    if (ev.shiftKey) { const [a, b] = [Math.min(i, me.at), Math.max(i, me.at)]; me.picked = new Set(me.items.slice(a, b + 1).map((x) => x.id)) }
    else if (ev.metaKey || ev.ctrlKey) { me.picked.has(t.id) ? me.picked.delete(t.id) : me.picked.add(t.id); me.at = i }
    else { if (!me.picked.has(t.id)) me.picked = new Set([t.id]); me.at = i }
    rows.redraw()
    const ids = me.items.filter((x) => me.picked.has(x.id)).map((x) => x.id)
    drag(ev, ids, ids.length > 1 ? `${ids.length} tracks` : t.title, {
      // Between two rows of the open playlist: the new place.
      over(x, y, hit) { const inside = me.open && !me.text && hit?.closest('.rows'); if (!inside) { mark.hidden = true; return false } const r = box.getBoundingClientRect(), k = r.height / box.clientHeight; me.place = Math.max(0, Math.min(me.items.length, Math.round(((y - r.top) / k + box.scrollTop) / 44))); mark.hidden = false; mark.style.top = `${me.place * 44 - 1}px`; return true },
      drop() { mark.hidden = true; const at = me.place; app.changeList(me.open, 'Order changed', (p) => { const mine = (x) => !ids.includes(x); p.ids = [...p.ids.slice(0, at).filter(mine), ...ids, ...p.ids.slice(at).filter(mine)] }); say('New order. Undo puts it back.') },
      none() { mark.hidden = true; if (!ev.shiftKey && !ev.metaKey && !ev.ctrlKey && me.picked.size > 1) { me.picked = new Set([t.id]); rows.redraw() } },
    })
  }
  function drawLists() {
    lists.replaceChildren(...app.playlists.map((p) => el('button', { type: 'button', className: 'plist', data: { drop: 'list', list: p.id }, onclick: () => me.open_(p.id) }, el('b', { textContent: p.name }), el('span', { textContent: n(p.ids.length) }))),
      el('button', { type: 'button', className: 'plist add', data: { drop: 'new' }, onclick: () => { const p = app.newList('New playlist'); me.open_(p.id); name.focus(); name.select() } }, el('b', { textContent: '+ New playlist' })))
  }
  function drawFoot() {
    const w = app.work, key = (words, f) => el('button', { type: 'button', className: 'key', onclick: f }, el('b', { textContent: words }))
    const state = w.running ? 'run' : app.scan && !app.scan.done ? 'scan' : 'idle'
    if (foot.dataset.state !== state) {
      foot.dataset.state = state
      if (state === 'run') foot.replaceChildren(key('Pause', () => app.pause()), el('button', { type: 'button', className: 'status', title: 'Show it on the display', onclick: () => music() }, el('b'), el('span')))
      else foot.replaceChildren(key('Add a folder', () => { music(); if (!app.addFolder()) say(app.added ? 'This folder is already in the app. New files in it are added by themselves.' : 'The files are being counted.') }), key('Bring rekordbox playlists', () => music()))
    }
    if (state === 'run') { foot.children[0].firstChild.textContent = w.paused ? 'Go on' : 'Pause'; foot.children[1].children[0].textContent = `${n(w.done)} of ${n(w.total)}`; foot.children[1].children[1].textContent = w.paused ? 'Paused' : `${left()} left` }
  }
  const left = me.left = () => { const m = Math.ceil(app.secondsLeft / 60); return m > 59 ? `${Math.floor(m / 60)} h ${m % 60} min` : `${m} min` }

  Object.assign(me, {
    root, rows, foot: drawFoot,
    go(tab, keepText) { me.tab = tab; me.open = null; if (!keepText) { me.text = find.value = '' } me.at = 0; me.picked.clear(); box.scrollTop = 0; me.fill() },
    open_(id) { me.go('lists'); me.open = id; me.fill() },
    /** Builds the list again. The chosen track stays chosen. */
    fill() {
      if (me.open && !app.playlist(me.open)) me.open = null
      const was = me.items[me.at]?.id, p = me.open && app.playlist(me.open), all = app.tracks
      let items = []
      if (p) items = search(p.ids.map(app.track).filter(Boolean), me.text)
      else if (me.tab === 'need') items = all.filter((t) => app.needs(t) || t.id === keep())
      else if (me.tab === 'all') { items = search(all, me.text).slice().sort(SORTS[me.sort]); if (app.work.running && me.sort === 'new') items = [...items.filter((t) => t.state === 'ready'), ...items.filter((t) => t.state !== 'ready')] }
      me.items = items
      const at = items.findIndex((t) => t.id === was); me.at = at >= 0 ? at : Math.min(me.at, Math.max(0, items.length - 1))
      if (!me.picked.size && items[me.at]) me.picked = new Set([items[me.at].id])
      const need = app.todo.length, numbers = { need, all: all.length, lists: app.playlists.length }, words = { need: 'Need you', all: 'All', lists: 'Playlists' }
      for (const b of tabs) { const id = b.dataset.id; b.children[0].textContent = words[id]; b.children[1].textContent = n(numbers[id]); b.setAttribute('aria-pressed', String(id === me.tab)) }
      sorts.hidden = me.tab !== 'all'; for (const b of sorts.children) b.setAttribute('aria-pressed', String(b.dataset.id === me.sort))
      head.hidden = !p; if (p && document.activeElement !== name) name.value = p.name
      line.hidden = me.tab === 'all' || !!p || me.tab === 'need' && !items.length; line.textContent = me.tab === 'need' ? 'The app isn’t sure of the first beat.' : 'Drag tracks on a playlist.'
      box.hidden = me.tab === 'lists' && !p; lists.hidden = !box.hidden
      nothing.hidden = box.hidden || items.length > 0
      nothing.textContent = !all.length ? 'No tracks yet.' : p && !p.ids.length ? 'This playlist is empty. Drag tracks here from “All”, or press its key while a track plays.' : me.tab === 'need' ? 'Nothing needs you.' : 'No track has these words.'
      if (!lists.hidden) drawLists()
      rows.set(items); drawFoot(); changed()
    },
    pick(i) { if (!me.items.length) return; me.at = Math.max(0, Math.min(me.items.length - 1, i)); me.picked = new Set([me.items[me.at].id]); rows.show(me.at) },
    pickId(id) { const i = me.items.findIndex((t) => t.id === id); if (i >= 0) me.pick(i) },
    find() { find.focus(); find.select() }, field: find,
  })
  return me
}
