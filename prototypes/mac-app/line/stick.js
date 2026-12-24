// The stick: a precise drawing that fills up, small in the sidebar and large on its page. And what you can do with it.
import { app } from '../core/store.js'
import { el } from '../core/stage.js'

const gb = (n) => `${n < 10 ? n.toFixed(1) : Math.round(n)} GB`, count = (n) => n.toLocaleString('en-US')
const tracks = (n) => `${count(n)} ${n === 1 ? 'track' : 'tracks'}`
const IN = ['check', 'repair', 'ready', 'writing', 'done']
/** The chosen tracks that are on the stick already, after a stop. */
const onIt = () => app.toWrite.filter((id) => app.stick.have?.has(id))
/** How much of the stick is used: [other files, already written, still to write]. */
function parts() {
  const s = app.stick, all = s.ids && s.state !== 'ready' ? app.gb(s.ids) : s.size ? app.gb(app.toWrite) : 0
  const done = s.state === 'done' ? all : s.state === 'ready' ? app.gb(onIt()) : s.total ? all * s.written / s.total : 0
  return { other: s.other ?? 0, done, plan: all - done, size: (s.size ?? 64) * .93 }
}
/** A stick, seen from above. What doesn't fit stands outside its end. */
export function drawing(w, h, big = false) {
  const s = app.stick, here = !!s.size, p = parts(), need = p.other + p.done + p.plan, plug = h * .62, space = w - plug - 3
  const scale = (space - (big ? 4 : 2)) / Math.max(p.size, need), body = p.size * scale + (big ? 4 : 2), x0 = plug + 1 + (big ? 2 : 1), pad = big ? 5 : 3, r = (n) => Math.round(n * 10) / 10
  const bar = (at, n, cls) => (n > 0 ? `<rect class="${cls}" x="${r(x0 + at * scale)}" y="${pad + 1}" width="${r(Math.max(.5, n * scale))}" height="${h - 2 * pad - 2}"/>` : '')
  const over = Math.max(0, need - p.size), inside = p.plan - over, id = big ? 'hb' : 'hs', step = big ? 7 : 4
  let ticks = ''
  if (big && here) for (let g = 8; g < s.size; g += 8) { const x = r(x0 + g * .93 * scale); ticks += `<path class="tick" d="M${x} ${h - 1}v-7"/>` }
  return `<svg class="stick ${here && IN.includes(s.state) ? '' : 'away'}" width="${w}" height="${h}" viewBox="0 0 ${w} ${h}" aria-hidden="true">
    <defs><pattern id="${id}" width="${step}" height="${step}" patternUnits="userSpaceOnUse" patternTransform="rotate(45)"><rect class="hatch" width="${big ? 1.2 : 1.1}" height="${step}"/></pattern></defs>
    <path class="plug" d="M${plug} ${r(h * .2)}H1.5V${r(h * .8)}H${plug}"/><rect class="hole" x="${r(plug * .34)}" y="${r(h * .33)}" width="${r(plug * .24)}" height="${r(h * .1)}"/><rect class="hole" x="${r(plug * .34)}" y="${r(h * .57)}" width="${r(plug * .24)}" height="${r(h * .1)}"/>
    <rect class="body" x="${r(plug)}" y=".5" width="${r(body + 1)}" height="${h - 1}" rx="${big ? 6 : 3.5}"/>
    ${here ? bar(0, p.other, 'other') + bar(p.other, p.done, 'done') + `<g fill="url(#${id})">${bar(p.other + p.done, inside, 'plan')}</g>` : ''}
    ${over ? `<g fill="url(#${id})">${bar(p.size + (big ? 3 : 2) / scale, over - (big ? 3 : 2) / scale, 'over')}</g>` : ''}${ticks}</svg>`
}
/** One line for the sidebar. */
export function stickLine() {
  const s = app.stick
  return { none: ['No stick', 'Put one in'], out: s.gone ? ['No stick', s.unfinished ? 'Not finished' : 'Put one in'] : [s.name, 'Take it out now'], check: [s.name, 'Looking at it'], repair: [s.name, 'Being repaired'], ready: [s.name, app.tooMuch > 0 ? `${gb(app.tooMuch)} too much` : 'Ready to write'],
    writing: [s.name, s.step === 'music' ? `${count(s.written)} of ${count(s.total ?? 0)}` : 'Nearly done'], done: [s.name, 'Safe to take out'], pulled: [s.name, 'Taken out too early'] }[s.state]
}

/** The page of the stick. */
export function stickPage(open) {
  const s = app.stick, here = IN.includes(s.state), p = parts(), button = (textContent, onclick, cls = '', more = {}) => el('button', { type: 'button', className: `key ${cls}`, textContent, onclick, ...more })
  const say = (head, ...text) => el('div', { className: 'say' }, el('h2', { textContent: head }), text.map((x) => (typeof x === 'string' ? el('p', { textContent: x }) : x)))
  const page = el('div', { className: 'stickpage' }), pic = el('div', { className: 'pic' }); pic.innerHTML = drawing(1216, 132, true)
  const legend = !s.size ? null : el('div', { className: 'legend' }, [['other', 'Your other files. They stay', p.other], ['done', 'Music on it', p.done], ['plan', 'Music to write', p.plan], ['free', 'Free', Math.max(0, p.size - p.other - p.done - p.plan)]].filter(([k, , n]) => n > .04 || k === 'free').map(([k, words, n]) => el('span', { className: k }, el('i'), words, el('b', { textContent: gb(n) }))))
  page.append(pic, legend ?? '')

  let right
  if (s.state === 'none') right = say('There is no stick in the port', 'Put a stick in. The app looks at it first and writes nothing by itself.')
  else if (s.state === 'out') right = say(s.gone ? 'The stick is out' : 'Take the stick out now', s.unfinished ? `Only ${count(s.written)} of ${tracks(s.total)} are on it. Put it in again to go on.` : s.total ? `${tracks(s.total)} are on it. It is ready for the player.` : 'Nothing was written on it this time.')
  else if (s.state === 'check') right = say('Looking at the stick', 'This takes a few seconds.')
  else if (s.state === 'repair') right = say('The stick is being repaired', 'It was taken out while something wrote on it. The music on this Mac is safe.', s.total ? 'Then the writing goes on where it stopped.' : 'Leave it in.')
  else if (s.state === 'ready') {
    const n = app.toWrite.length, on = onIt().length, much = app.tooMuch, waiting = app.tracks.filter((t) => t.state !== 'ready').length, lists = app.gb([...new Set(app.playlists.flatMap((l) => l.ids))])
    right = much > 0
      ? say(`${gb(much)} too much`, `This stick has room for ${gb(app.room)}. Your choice needs ${gb(app.gb(app.toWrite))}.`, s.all ? 'Choose the playlists you need. All other tracks stay on this Mac.' : 'Leave out one more playlist.', el('div', { className: 'do' }, s.all && app.playlists.length ? button(`Only my ${app.playlists.length} playlists, ${gb(lists)}`, () => app.choose({ all: false }), 'chief') : null, button('Take it out', () => app.eject())))
      : say(n ? `${tracks(n)}, ${gb(app.gb(app.toWrite))}` : 'Nothing is chosen', s.repaired ? 'The stick was damaged. It is repaired.' : '', s.unfinished && n ? `The writing was stopped. ${count(on)} of ${tracks(n)} are on the stick.` : '', !s.all && n ? `${tracks(app.tracks.length - n)} stay on this Mac only.` : '', waiting ? `${tracks(waiting)} still wait for the analysis. They are left out now. Write again later.` : '', app.todo.length && n ? el('p', {}, `${tracks(app.todo.length)} ${app.todo.length === 1 ? 'is' : 'are'} still to check. `, el('button', { type: 'button', className: 'link', textContent: 'Look at them first', onclick: open })) : '', el('div', { className: 'do' }, button(s.unfinished && on ? 'Go on writing' : 'Write the stick', () => app.write(), 'chief', { disabled: !n }), button('Take it out', () => app.eject())))
  } else if (s.state === 'writing') right = say('Leave the stick in', steps(s), el('div', { className: 'do' }, button('Stop', () => app.stopWriting())))
  else if (s.state === 'done') right = say('The stick is ready', `${tracks(s.total)} are on it. All were read back and are right.`, el('div', { className: 'do' }, button('Take it out safely', () => app.eject(), 'chief')))
  else right = say('The stick was taken out too early', `Nothing is lost on this Mac. ${count(s.written)} of ${tracks(s.total)} are on the stick. Put it back: it is repaired first, then the writing goes on where it stopped.`, el('div', { className: 'do' }, button('Forget this stick', () => app.forgetStick())))

  const free = s.state === 'ready', fixed = s.state === 'writing' || s.state === 'pulled' || s.state === 'done'
  const line = (kind, on, name, ids, f) => el('button', { type: 'button', className: `pick ${kind}`, role: kind === 'list' ? 'checkbox' : 'radio', aria: { checked: String(on) }, disabled: !free, onclick: f }, el('i'), el('span', { textContent: name }), el('em', { textContent: ids ? tracks(ids.length) : '' }), el('b', { textContent: ids ? gb(app.gb(ids)) : '' }))
  const choice = !here || !(free || fixed) ? null : el('div', { className: 'choice' }, line('all', s.all, 'Everything', app.tracks.filter((t) => t.state === 'ready' && !t.mine).map((t) => t.id), () => app.choose({ all: true })),
    app.playlists.length ? line('all', !s.all, 'Only playlists', null, () => app.choose({ all: false })) : null,
    app.playlists.map((l) => line('list', !s.all && s.chosen.has(l.id), l.name, l.ids, () => { const was = s.all; if (was) s.chosen.clear(); app.choose({ list: l.id, on: was || !s.chosen.has(l.id) }) })))
  page.append(el('div', { className: `two ${choice ? '' : 'alone'}` }, choice ?? '', right))
  return page
}
function steps(s) {
  const at = ['music', 'library', 'read'].indexOf(s.step), row = (i, name, more) => el('li', { className: i < at ? 'past' : i === at ? 'now' : '' }, el('i'), el('span', { textContent: name }), el('b', { textContent: more }))
  return el('ol', { className: 'steps' }, row(0, 'Copy the music', `${count(s.written)} of ${count(s.total)}`), row(1, 'Write the playlists and beat lines', at > 1 ? 'Done' : ''), row(2, 'Read everything back', ''))
}
export { gb, tracks, count }
