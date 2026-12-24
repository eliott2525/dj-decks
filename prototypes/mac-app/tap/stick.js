// The right side of the box: the opening with the stick, its small display and its two keys. And the stick on the big display.
import { app } from '../core/store.js'
import { el } from '../core/stage.js'

const LAMPS = 84, END = 63 // the scale of the lamps ends at 63. What doesn't fit goes past it
const n = (x) => x.toLocaleString('en-US'), gb = (x) => `${x < 9.95 ? x.toFixed(1) : Math.round(x)} GB`, tracks = (x) => `${n(x)} ${x === 1 ? 'track' : 'tracks'}`
const WAIT = { none: 'There is no stick in the opening.', check: 'One moment. The stick is being read.', repair: 'One moment. The stick is being repaired.', pulled: 'Put the stick back in first.', done: 'Everything is written.' }
const wait = (s) => s.state === 'out' ? s.gone ? WAIT.none : 'Nothing is being written. Pull it out.' : WAIT[s.state]
export const inside = () => ['check', 'repair', 'ready', 'writing', 'done'].includes(app.stick.state)
const fits = (list) => app.gb(list.ids.filter((id) => app.track(id)?.state === 'ready'))

/** open(): shows the stick on the big display. listen(id): puts a track on the machine. changed(): the big Return key means something else now. */
export function port({ open, say, listen, changed }) {
  // ---- The small display, the keys, and the opening ----
  const name = el('b'), what = el('span'), mini = el('div', { className: 'mini' }, el('i'))
  const small = el('button', { type: 'button', className: 'glass small-glass', title: 'Show the stick on the big display', onclick: open }, name, what, mini)
  const write = el('button', { type: 'button', className: 'key write', onclick: () => me.write() }, el('b'), el('span'))
  const out = el('button', { type: 'button', className: 'key', onclick: () => me.out() }, el('b', { textContent: 'Take it out' }), el('span'))
  const body = el('div', { className: 'usb' }, el('i', { className: 'plug' }), el('div', { className: 'stickbody' }, el('b'), el('span'), el('i', { className: 'led' })))
  const bay = el('div', { className: 'bay', title: '' }, body, el('div', { className: 'mouth' }), el('span', { className: 'baywords', textContent: 'USB stick' }))
  const root = el('section', { className: 'port', aria: { label: 'USB stick' } }, small, write, out, bay)
  // You can take the stick with the mouse and pull it out.
  let letGo = null
  body.addEventListener('pointerdown', (e) => { if (e.button || !there()) return; const x = e.clientX; body.setPointerCapture(e.pointerId); let gone = 0
    body.onpointermove = (m) => { gone = Math.max(0, m.clientX - x); body.style.transition = 'none'; body.style.transform = `translateX(${gone}px)` }
    letGo = () => { body.onpointermove = body.onpointerup = body.onpointercancel = letGo = null; body.style.transition = body.style.transform = '' }
    body.onpointercancel = letGo; body.onpointerup = () => { letGo?.(); if (gone > 70) pullOut() } })
  // After “Take it out” the stick is still in the opening, until you pull it.
  const there = () => inside() || app.stick.state === 'out' && !app.stick.gone
  const pullOut = () => { if (app.stick.state === 'out') { app.stick.gone = true; app.tell('stick') } else app.pull() }

  // ---- The page on the big display ----
  const title = el('h2'), text = el('p'), soft = el('div', { className: 'softs' }), side = el('div', { className: 'choices' }), lamps = el('div', { className: 'lampbar', 'aria-hidden': 'true' }, Array.from({ length: LAMPS }, () => el('i'))), scale = el('div', { className: 'scale' }, el('span'), el('span'))
  const page = el('div', { className: 'page stickpage' }, el('div', { className: 'left' }, title, text, soft), side, lamps, scale)
  const press = (words, f, strong) => el('button', { type: 'button', className: `soft${strong ? ' strong' : ''}`, textContent: words, onclick: f })
  let shape = '', showBack = true

  const toWrite = () => { showBack = false; draw(); changed() }
  const onlyLists = () => app.choose({ all: false }), biggestOff = () => { const big = app.playlists.filter((p) => app.stick.chosen.has(p.id)).sort((a, b) => fits(b) - fits(a))[0]; if (big) app.choose({ list: big.id, on: false }) }
  function choices(s) {
    if (app.back.length && showBack && s.state === 'ready') return app.back.map((b, i) => { const t = app.track(b.id)
      return el('div', { className: `choice back${b.undone ? ' undone' : ''}` }, el('button', { type: 'button', className: 'plain', title: 'Play this track', onclick: () => listen(b.id) }, el('b', { textContent: t.name }), el('span', { textContent: b.undone ? 'Back to what the app had' : b.what === 'Key' ? 'You changed the key' : 'You moved the first beat' })), b.undone ? el('span', { className: 'was', textContent: 'Undone' }) : press('Undo', () => app.undoBack(i))) })
    if (!['ready', 'writing', 'done'].includes(s.state)) return []
    const busy = s.state !== 'ready', row = (words, count, size, on, f) => el('button', { type: 'button', className: 'choice', disabled: busy, aria: { pressed: String(on) }, onclick: f }, el('i', { className: 'lit' }), el('b', { textContent: words }), el('span', { textContent: tracks(count) }), el('span', { textContent: size }))
    const all = app.tracks.filter((t) => t.state === 'ready' && !t.mine)
    return [row('Everything', all.length, gb(app.gb(all.map((t) => t.id))), s.all, () => app.choose({ all: !s.all })), ...app.playlists.map((p) => row(p.name, p.ids.length, gb(fits(p)), !s.all && s.chosen.has(p.id), () => me.choose(p.id)))]
  }
  function draw() {
    const s = app.stick, state = s.state, is = inside(), gone = state === 'out' && s.gone, ids = is && state !== 'check' && state !== 'repair' ? app.toWrite : [], size = app.gb(ids), over = is ? app.tooMuch : 0, chosen = s.chosen ? app.playlists.filter((p) => s.chosen.has(p.id)).length : 0
    const step = { music: 'Music', library: 'Playlists and beat lines', read: 'Reading it again, to be sure' }[s.step], going = s.all ? 'Everything' : `${chosen} ${chosen === 1 ? 'playlist' : 'playlists'}`
    // What is missing when the writing was stopped halfway.
    const missing = s.written < s.total ? `Only ${n(s.written)} of ${n(s.total)} tracks are on it.` : 'The music is on it, but not all playlists and beat lines.'
    const say2 = {
      none: ['No stick', 'Put one in the opening'], out: gone ? [s.unfinished ? 'Not finished' : 'No stick', s.unfinished ? 'Put it in again to go on' : 'Put one in the opening'] : ['It’s safe', 'Take the stick out'], check: [s.name, 'Looking at the stick'], repair: [s.name, 'Repairing the stick'],
      ready: [`${s.name}, ${s.size} GB`, over ? `${gb(over)} too much` : ids.length ? `${going}, ${gb(size)}` : 'Nothing is chosen'], writing: [`Writing ${s.name}`, s.step === 'music' ? `${n(s.written)} of ${n(s.total)}` : step], done: ['Done', 'You can take it out'], pulled: ['Pulled out', 'Put it back in'],
    }[state]
    name.textContent = say2[0]; what.textContent = say2[1]
    const part = ['writing', 'pulled', 'repair'].includes(state) && s.total ? s.written / s.total : state === 'done' ? 1 : is && app.room > 0 ? Math.min(1, size / app.room) : 0
    mini.firstChild.style.width = `${part * 100}%`; mini.classList.toggle('over', over > 0); mini.hidden = !is
    write.firstChild.textContent = state === 'writing' ? 'Stop' : 'Write'; write.lastChild.textContent = state === 'ready' && over ? 'Too much' : ''; write.classList.toggle('off', !(state === 'writing' || state === 'ready' && !over && ids.length)); write.classList.toggle('go', state === 'ready' && !over && ids.length > 0)
    out.classList.toggle('off', !['ready', 'done'].includes(state)); out.lastChild.textContent = state === 'writing' ? 'Not now' : ''
    body.classList.toggle('in', there()); bay.classList.toggle('full', there()); body.querySelector('b').textContent = s.name ?? ''; body.querySelector('span').textContent = s.size ? `${s.size} GB` : ''; body.querySelector('.led').classList.toggle('on', ['check', 'repair', 'writing'].includes(state))

    const [head, words] = {
      none: ['No stick', 'Put a USB stick in the opening on the right. Then you choose what goes on it.'],
      out: gone ? s.unfinished ? ['This stick isn’t finished', `${missing} Put it in again to go on.`] : ['The stick is out', s.total ? `${tracks(s.total)} on it. It is ready for the player.` : 'Nothing new was written on it.']
        : ['You can take the stick out', s.unfinished ? `Nothing is being written now. But it isn’t finished: ${missing.replace('Only', 'only').replace('The', 'the')}` : s.total ? `${tracks(s.total)} on it. It is ready for the player.` : 'Nothing is being written.'],
      check: [`${s.name}, ${s.size} GB`, 'Looking at what is on it.'],
      repair: ['The stick is being repaired', 'Something was still writing when it was pulled out. This takes a few seconds. Your files on it stay.'],
      ready: app.back.length && showBack ? [`${app.back.length} repairs from the player`, `You made them on the player. They are already in the app. Undo what you don’t want.`]
        : over ? [`${gb(over)} too much`, `${s.name} has room for ${gb(app.room)}. ${s.all ? 'Take only playlists: press their keys below, or choose here.' : 'Switch playlists off until it fits.'} The ${gb(s.other)} of other files on it stay.`]
          : !ids.length ? ['Choose what goes on it', 'Press the playlist keys below, or choose here.'] : [s.unfinished ? 'Not finished yet' : s.repaired ? 'Repaired. Ready to write' : 'Ready to write', `${s.unfinished ? `${missing} Press Write to go on.` : `${going}: ${tracks(ids.length)}. The playlist keys below choose what goes on it.`}${s.other ? ` The ${gb(s.other)} of other files on it stay.` : ''}`],
      writing: [s.step === 'music' ? `${n(s.written)} of ${n(s.total)}` : step, s.step === 'music' ? 'Writing the music. Leave the stick in.' : 'Nearly finished. Leave the stick in.'],
      done: ['Done', `${tracks(s.total ?? 0)} on ${s.name}, read again and right. Press “Take it out” before you pull it.`],
      pulled: ['The stick was pulled out', `Nothing is lost on this Mac. Put the stick back in. It is repaired first, then the writing goes on at ${n(s.written ?? 0)} of ${n(s.total ?? 0)}.`],
    }[state]
    title.textContent = head; text.textContent = words
    const now = JSON.stringify([state, s.all, over > 0, showBack, app.back.map((b) => b.undone), s.chosen && [...s.chosen], app.playlists.map((p) => [p.name, p.ids.length]), ids.length > 0])
    const show = ['ready', 'writing', 'done', 'pulled', 'repair'].includes(state) && (state !== 'pulled' && state !== 'repair' || s.total) && !(app.back.length && showBack && state === 'ready')
    page.classList.toggle('calm', !show && state !== 'ready')
    if (now !== shape) {
      shape = now
      side.replaceChildren(...choices(s))
      soft.replaceChildren(...{
        ready: app.back.length && showBack ? [press('Write the stick', toWrite, true)] : [app.back.length ? press('Show my repairs', () => { showBack = true; draw(); changed() }) : null, over && s.all ? press('Only the playlists', onlyLists, true) : null, over && !s.all ? press('Switch the biggest off', biggestOff, true) : null],
        pulled: [press('Stop, and forget this stick', () => { app.forgetStick(); say('The stick is forgotten. Your music on this Mac is complete.') })],
      }[state]?.filter(Boolean) ?? [])
    }
    // The lamps: how full it gets, or how far the writing is.
    const use = state === 'ready' ? Math.round(size / app.room * END) : Math.ceil(part * LAMPS), lit = Math.min(LAMPS, size > 0 && state === 'ready' ? Math.max(1, use) : use)
    lamps.hidden = scale.hidden = !show
    if (show) { [...lamps.children].forEach((l, i) => { l.className = `${i < lit ? 'on' : ''}${i >= END && state === 'ready' ? ' past' : ''}` }); scale.children[0].textContent = state === 'ready' ? `${gb(size)}. There is room for ${gb(app.room)}` : step && state === 'writing' ? step : state === 'done' ? 'Written' : `${n(s.written)} of ${n(s.total)}`; scale.children[1].textContent = 'Full'; scale.children[1].hidden = state !== 'ready' }
  }
  let acted = 0 // a double click on Write never starts and stops it
  const me = {
    root, page, draw,
    reset() { showBack = true; shape = ''; acted = 0 },
    /** The stick goes back where it was: another moment is opened. */
    cancel() { letGo?.() },
    /** The one sensible thing for the Return key on this screen: { words, small, f }, or null. */
    does() {
      const s = app.stick
      if (s.state === 'done') return { words: 'Take it out', f: me.out }
      if (s.state !== 'ready') return null
      if (app.back.length && showBack) return { words: 'Write the stick', small: 'First choose what', f: toWrite }
      if (app.tooMuch) return s.all ? { words: 'Only the playlists', small: `${gb(app.tooMuch)} too much`, f: onlyLists } : { words: 'Switch the biggest off', small: `${gb(app.tooMuch)} too much`, f: biggestOff }
      return app.toWrite.length ? { words: 'Write', f: () => me.write() } : null
    },
    choose(id) { const s = app.stick; if (s.state !== 'ready') return; showBack = false; if (s.all) { app.stick.chosen = new Set(); app.choose({ list: id, on: true }) } else app.choose({ list: id, on: !s.chosen.has(id) }) },
    write() {
      const s = app.stick, now = performance.now(); open()
      if (now - acted < 700) return
      acted = now
      if (s.state === 'writing') return app.stopWriting()
      if (s.state === 'ready' && app.back.length && showBack) { acted = 0; return toWrite() }
      if (s.state === 'ready') { if (!app.write()) { draw(); say(app.tooMuch ? 'Too much for this stick. Switch something off first.' : 'Choose what goes on it first.') } }
      else say(wait(s))
    },
    out() { const s = app.stick; open(); if (['ready', 'done'].includes(s.state)) app.eject(); else say(s.state === 'writing' ? 'Leave it in. Press Stop first if you need it now.' : wait(s)) },
  }
  return me
}
