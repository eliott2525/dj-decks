// The page around the window of the app: its real size, the moments to look at, the USB stick, and your own track.
// A design calls stage({...}) once. See README.md.
import { app, addOwn, FASTER } from './store.js'
import { view } from './draw.js'
import { SAMPLE } from './library.js'

export const WIDE = 1512, HIGH = 860
export const el = (tag, props = {}, ...children) => {
  const e = document.createElement(tag)
  for (const [k, v] of Object.entries(props)) if (k === 'data') Object.assign(e.dataset, v); else if (k === 'aria') for (const [a, b] of Object.entries(v)) e.setAttribute(`aria-${a}`, b); else if (k === 'role' || k === 'for') e.setAttribute(k, v); else if (v !== undefined) e[k] = v
  e.append(...children.flat(Infinity).filter((c) => c !== null && c !== undefined && c !== false)); return e
}
export const MOMENTS = [
  ['empty', 'First start'], ['adding', 'Folder added'], ['analysing', 'Analysis'], ['list', '2,000 tracks'], ['doubt', 'Not sure'], ['key', 'Wrong key'],
  ['playlist', 'Playlist'], ['write', 'Write stick'], ['full', 'Stick full'], ['pulled', 'Pulled out'], ['back', 'From the player'],
]
const TIME = { adding: 1, analysing: 1 }
const typing = (e) => /^(input|textarea|select)$/i.test(e.target.tagName ?? '') || e.target.isContentEditable
/**
 * Keys for a design: keys({ ' ': f, ArrowLeft: f, 'shift+ArrowLeft': f, 'mod+z': f, x: f }). `mod` is the Command key.
 * They do nothing while you type in a field, except the ones that start with `!`.
 */
export function keys(map) {
  addEventListener('keydown', (e) => {
    if (stageOf.win?.hidden) return // the window is closed
    const name = `${e.metaKey || e.ctrlKey ? 'mod+' : ''}${e.altKey ? 'alt+' : ''}${e.shiftKey && e.key.length > 1 ? 'shift+' : ''}${e.key.length === 1 ? e.key.toLowerCase() : e.key}`
    const f = typing(e) ? map[`!${name}`] : map[name] ?? map[`!${name}`]
    if (!f) return
    // A key that stays down only repeats for moving and for undo. Otherwise one long press would answer many tracks.
    if (e.repeat && !/^(Arrow|Page)/.test(e.key) && name !== 'mod+z') { if (!typing(e)) e.preventDefault(); return }
    // A button that has the focus keeps Space and Enter for itself.
    if ((e.key === ' ' || e.key === 'Enter') && e.target.closest?.('button, a, [role=button]') && !e.target.closest('[data-keys=pass]')) return
    if (f(e) !== false) e.preventDefault()
  })
}
/** The three round buttons of a Mac window. */
export function lights() {
  const dot = (cls, label, f) => el('button', { type: 'button', className: `light ${cls}`, title: label, onclick: f, aria: { label } })
  return el('div', { className: 'lights' }, dot('close', 'Close the window', () => stageOf.shut('The window is closed. The app goes on with its work.')), dot('small', 'Put the window in the Dock', () => stageOf.shut('The window is in the Dock.')), dot('large', 'Full screen', () => stageOf.large()))
}
const stageOf = {}

/**
 * name, line   the name of the design, and what it is in one line
 * mount(win)   builds the design in `win`, an element of 1512 x 860. Gives { moment(name), frame(now) }: both may be missing
 * tries        { moment: 'one sentence that says what to try here' }
 */
export function stage({ name, line, mount, tries = {} }) {
  const ask = new URLSearchParams(location.search), root = document.documentElement
  document.title = `${name} | The Mac app`
  const saved = (k, or) => { try { return localStorage.getItem(`mac-app:${k}`) ?? or } catch { return or } }, save = (k, v) => { try { localStorage.setItem(`mac-app:${k}`, v) } catch { /* private window */ } }
  root.dataset.theme = ask.get('theme') ?? saved('theme', matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light')
  app.still = ask.has('still')

  const win = el('div', { id: 'window', className: 'window' }), room = el('main', { className: 'room' }, win)
  const shutWords = el('p'), shut = el('div', { className: 'around-shut', hidden: true }, shutWords, el('button', { type: 'button', textContent: 'Open it again', onclick: () => { shut.hidden = true; win.hidden = false } }))
  room.append(shut)
  stageOf.win = win
  stageOf.shut = (words) => { shutWords.textContent = words; shut.hidden = false; win.hidden = true }
  stageOf.large = () => { root.classList.toggle('bare'); size() }

  const tabs = el('nav', { className: 'around-moments moments', aria: { label: 'Moments' } }, MOMENTS.map(([id, words]) => el('button', { type: 'button', textContent: words, data: { id }, onclick: () => go(id) })))
  const theme = el('button', { type: 'button', className: 'around-theme', onclick: () => { root.dataset.theme = root.dataset.theme === 'dark' ? 'light' : 'dark'; save('theme', root.dataset.theme); paint(); app.tell('theme') } })
  const kind = el('select', { aria: { label: 'Which stick' } }, [['good', 'Stick, 64 GB'], ['small', 'Stick, 32 GB'], ['player', 'Stick from the player'], ['hurt', 'Damaged stick']].map(([value, textContent]) => el('option', { value, textContent })))
  const stick = el('button', { type: 'button', onclick: () => { if (inPort()) app.pull(); else app.putIn(kind.value) } })
  const inPort = () => ['check', 'repair', 'ready', 'writing', 'done'].includes(app.stick.state)
  const file = el('input', { type: 'file', accept: 'audio/*', hidden: true, onchange: () => { if (file.files[0]) own(file.files[0]); file.value = '' } })
  const mine = el('button', { type: 'button', textContent: 'Your own track…', title: 'Take a track from this Mac. It stays in this browser. You hear it, and you can repair its first beat', onclick: () => file.click() })
  const hide = el('button', { type: 'button', textContent: 'Hide this bar', title: 'The window gets larger. The green round button brings the bar back', onclick: () => stageOf.large() })
  const say = el('span', { className: 'around-say' }), verdict = el('span', { className: 'around-verdict', role: 'status' }), count = el('span', { className: 'around-count count' })
  const bar = el('header', { className: 'around' }, el('div', { className: 'around-row' }, el('a', { href: '../index.html', textContent: '‹ All three' }), el('h1', {}, el('b', { textContent: name }), ` ${line}`), kind, stick, mine, file, theme, hide),
    el('div', { className: 'around-row' }, tabs), el('div', { className: 'around-row around-note' }, say, verdict, count))
  document.body.append(bar, room)
  // After a click the keys belong to the window again. Who uses Tab keeps the focus.
  bar.addEventListener('click', (e) => { if (e.detail) e.target.closest('button')?.blur() }); kind.addEventListener('change', () => kind.blur())

  function size() {
    const h = root.classList.contains('bare') ? 0 : bar.offsetHeight
    view.scale = ask.has('still') ? 1 : Math.min(root.classList.contains('bare') ? 3 : 1.25, innerWidth / WIDE, (innerHeight - h) / HIGH)
    win.style.transform = `scale(${view.scale})`; room.style.height = `${HIGH * view.scale}px`; room.style.setProperty('--left', `${Math.max(0, (innerWidth - WIDE * view.scale) / 2)}px`)
    app.tell('size')
  }
  function paint() {
    theme.textContent = root.dataset.theme === 'dark' ? 'Light' : 'Dark'
    stick.textContent = inPort() ? 'Pull the stick out' : app.stick.state === 'pulled' ? 'Put it back' : 'Put the stick in'; kind.disabled = inPort() || app.stick.state === 'pulled'
    for (const b of tabs.children) b.setAttribute('aria-pressed', String(b.dataset.id === app.now))
  }
  let acts = 0, opened = 0
  const act = () => { acts++; count.textContent = `${acts} ${acts === 1 ? 'action' : 'actions'}` }
  win.addEventListener('pointerdown', act, true); addEventListener('keydown', (e) => { if (!e.repeat && !/^(Shift|Meta|Alt|Control)$/.test(e.key) && !bar.contains(e.target)) act() }, true)

  const said = () => { say.textContent = [tries[app.now], TIME[app.now] ? `(Here the time runs ${FASTER} times faster.)` : ''].filter(Boolean).join(' ') }
  function go(id) {
    if (!MOMENTS.some(([m]) => m === id)) id = 'empty'
    document.activeElement?.blur?.(); opened++
    shut.hidden = true; win.hidden = false; verdict.textContent = ''; acts = 0; count.textContent = ''
    app.scene(id); design.moment?.(id); said(); paint()
    history.replaceState(null, '', `${location.pathname}${location.search}#${id}`)
  }
  app.on((what, more) => {
    if (what === 'stick' || what === 'scene') paint()
    if (what === 'grid' && more?.id !== undefined) {
      const t = app.track(more.id), right = app.isRight(t)
      verdict.textContent = !t.truth ? 'Your own track: only your ears can tell.' : !t.checked ? '' : right ? `Right. “${t.title}” now has its real first beat.` : `“${t.title}” isn’t right yet.`
      verdict.dataset.right = String(right)
    }
  })
  async function own(f) {
    const now = ++opened // when you open something else in the meantime, the file is forgotten
    try { say.textContent = 'Reading your track'; const t = await (await import('./ownfile.js')).readFile(f, (s) => { if (now === opened) say.textContent = s }); if (now !== opened) return; addOwn(t); design.own?.(t.id); say.textContent = `Your own track: ${t.bpm} BPM. This page uses a simple beat finder, so its first beat may be wrong. Repair it and listen.` }
    catch (e) { if (now === opened) say.textContent = /short/.test(e.message) ? e.message : 'This browser can’t read that file. Try an MP3, AIFF, WAV or M4A.' }
  }
  addEventListener('dragover', (e) => { if (e.dataTransfer?.types.includes('Files')) { e.preventDefault(); root.classList.add('over') } })
  addEventListener('dragleave', (e) => { if (!e.relatedTarget) root.classList.remove('over') })
  addEventListener('drop', (e) => { root.classList.remove('over'); const f = e.dataTransfer?.files[0]; if (!f) return; e.preventDefault(); if (f.type.startsWith('audio/')) own(f); else app.addFolder(f.name) })

  const design = mount(win) ?? {}
  addEventListener('resize', size); size()
  go(location.hash.slice(1) || ask.get('moment') || 'empty')
  if (ask.has('bare')) stageOf.large()
  let last = 0
  const frame = (now) => {
    if (!app.still && now - last > 250) { last = now; app.tick(performance.now()) }
    design.frame?.(performance.now()); requestAnimationFrame(frame)
  }
  requestAnimationFrame(frame)
  Object.assign(window, { app, SAMPLE }) // for the tests
}
