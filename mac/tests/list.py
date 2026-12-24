"""Isolate list navigation, dragging and the Mix view with a large, in-memory catalog. No audio."""
from pathlib import Path
from playwright.sync_api import sync_playwright, expect
import os
import sys

PAGE = (Path(__file__).parents[1] / 'ui/index.html').resolve().as_uri()

STUB = r"""
const tracks = Array.from({length:2000}, (_, i) => ({
  id: String(i), title: 'Étude ' + String(i+1).padStart(4,'0'), artist: 'Window test',
  seconds: 180, grid: {first: 1.5, bpm: 120, bar: true}, key: 'Am', wheel: '8A',
  review: 'Check first beat', issues: ['Check the first beat.'], gridEdited: false, keyEdited: false, available: true
}))
window.tracks = tracks
tracks[4].grid = null
tracks[4].review = 'No beat grid'
tracks[4].issues = ['No steady beat found.']
tracks[6].title = 'Étude with a long title '.repeat(24)
tracks[6].artist = 'Artist with a long name '.repeat(24)
tracks[6].issues = ['Check the first beat.', 'The key may be wrong.']
const columns = (() => {
  let raw = ''
  for (let n = 0; n < 150 * 180; n++) {
    const quiet = n % 9000 < 2400 ? .4 : 1
    const peak = quiet * (24 + 180 * Math.exp(-(n%75)/22) + 40 * Math.exp(-((n+37)%75)/9))
    raw += String.fromCharCode(peak, peak/2, 0, 0)
  }
  return btoa(raw)
})()

// The decks as the program describes them, without any sound.
const pair = n => [n, n]
const desk = window.desk = {
  open: false, decks: [null, null], trouble: null, follows: true, listen: 'room', note: {number: 0, text: ''},
  output: {id:'ears', name:'Headphones', channels:2, default:true, rate:48000, block:256, opened:1, alone:false, never:{separate:'Needs an output with 4 channels. This one has 2.'}},
  controls: {gain:pair(0), low:pair(0), mid:pair(0), high:pair(0), fader:[1,0], cue:pair(0), blend:0, phones:.8, main:1},
  meters: {channels:pair(0), room:0, phones:0, roomHeld:1, phonesHeld:1}, late:0, slowest:0, blocks:0
}
window.plugged = [{id:'ears',name:'Headphones',channels:2,default:true},{id:'card',name:'Sound card',channels:4,default:false}]
window.asks = []
window.states = 0
window.loads = []
window.holdLoads = false
const place = d => d.position + d.speed * (performance.now() - d.at) / 1000
const put = window.put = (deck, id, extra = {}) => {
  const t = tracks[id]
  desk.decks[deck] = {id, title:t.title, artist:t.artist, seconds:180, grid:t.grid, state:'paused', busy:false,
    position:t.grid?.first ?? 0, cue:t.grid?.first ?? 0, speed:0, tempo:0, keyLock:false, quantize:true, loop:null,
    decoded:180, missing:0, damaged:false, at:performance.now(), ...extra}
}
const go = window.go = (deck, on) => {
  const d = desk.decks[deck]
  Object.assign(d, {position:place(d), at:performance.now(), speed:on ? 1 + d.tempo : 0,
    state:on ? 'playing' : 'paused', busy:on})
}
if (window.restarted) { put(1, '30'); go(1, true); desk.open = window.restarted !== 'prepare' }
const mixes = (op, args) => {
  if (op === 'mixState') {
    window.states++
    if (window.hang) return new Promise(done => { window.unhang = () => { window.hang = false; done(mixes(op)) } })
    return JSON.parse(JSON.stringify({...desk, decks:desk.decks.map(d => d && {...d, position:place(d)})}))
  }
  window.asks.push([op, args])
  if (op === 'mixOpen' || op === 'mixRest') desk.open = op === 'mixOpen'
  if (op === 'mixOpen') return mixes('mixState')
  if (op === 'mixClose' && window.closing === 'dead') throw Error('The decks stopped. Reopen Decks to continue.')
  if (op === 'mixClose' && window.closing) return new Promise(done => { window.endClose = done })
  if (op === 'mixRest' || op === 'mixClose') return null
  if (op === 'mixOutputs') return window.plugged
  if (op === 'mixOutput') {
    if (window.slowOutput) {
      window.slowOutput = false
      return new Promise(done => { window.outputOpens = () => done(mixes(op, args)) })
    }
    const found = window.plugged.find(o => args.id ? o.id === args.id : o.default)
    if (!found) throw Error('This sound output isn’t connected any more.')
    const never = {}, room = `On ${found.name}, outputs 1 and 2 are for the room.`
    if (found.channels > 3) Object.assign(never, {phones:room, split:room})
    else never.separate = `Needs an output with 4 channels. This one has ${found.channels}.`
    if (found.id === 'speakers') never.phones = never.split = never.separate = 'Speakers is a loudspeaker. Connect headphones to hear Cue.'
    desk.output = {...found, rate:48000, block:256, opened:(desk.output?.opened ?? 1) + 1, alone:false, never}
    desk.trouble = null
    desk.follows = !args.id
    desk.listen = 'room'
    return mixes('mixState')
  }
  if (op === 'mixListen') {
    if (['phones', 'split'].includes(args.to)) {
      if (desk.output.never[args.to]) throw Error(desk.output.never[args.to])
      if (!desk.output.alone && args.alone !== desk.output.opened) throw Error('First say that only your headphones play this output.')
      desk.output.alone = true
    }
    desk.listen = args.to
    return null
  }
  if (op === 'mixTurn') {
    const {control, deck, value} = args
    if (Array.isArray(desk.controls[control])) desk.controls[control][deck] = value
    else desk.controls[control] = value
    return null
  }
  if (op === 'mixLoad') {
    if (desk.decks[args.deck]?.busy) throw Error('Deck ' + 'AB'[args.deck] + ' is playing. Pause it before loading another track.')
    if (!window.holdLoads) { put(args.deck, args.id); return true }
    return new Promise((done, fail) => window.loads.push(ok => {
      if (ok instanceof Error) return fail(ok)
      if (ok) put(args.deck, args.id)
      done(ok)
    }))
  }
  const d = desk.decks[args.deck], {press, value} = args
  if (press === 'seek' && value > d.decoded) throw Error('This part of the track is still loading.')
  if (press === 'play') go(args.deck, d.state !== 'playing')
  else if (press === 'tempo') { d.tempo = value; if (d.speed) go(args.deck, true) }
  else if (press === 'keyLock') d.keyLock = value
  else if (press === 'loop') d.loop = {start:d.cue, end:d.cue + value * 60 / d.grid.bpm, beats:value}
  else if (press === 'loopExit') d.loop = null
  return null
}
// The owner's playlists. With `hold`, the program is slow: its answers wait for `release()`.
window.own = [{key:'mine', name:'Mine', kind:'own', ids:['5','6','5'], items:[1,2,3]}]
window.sent = []
window.held = []
window.hold = false
window.release = () => { window.hold = false; for (const go of window.held.splice(0)) go() }
const playlists = () => ({playlists:[...own, {key:'file:Repeats', name:'Repeats', kind:'file', ids:['0','1','0','2'], items:null}],
  deleted:[{key:'old', name:'Old', count:2}], canUndo:false})
const arrange = (op, {id, items, before, name, ids}) => {
  const list = own.find(one => one.key === id)
  if (op === 'playlistMake') own.push({key:name + own.length, name, kind:'own', ids, items:ids.map((_, n) => n + 1)})
  else if (op !== 'playlists' && !list) throw Error('Unknown playlist')
  if (op === 'playlistName') list.name = name
  if (op === 'playlistDelete') window.own = own.filter(one => one !== list)
  if (op === 'playlistRemove' || op === 'playlistMove') {
    const places = list.items.map((item, n) => [item, list.ids[n]])
    const taken = places.filter(([item]) => items.includes(item)), rest = places.filter(one => !taken.includes(one))
    if (taken.length < items.length) throw Error('This playlist has changed. Look at it again.')
    const at = rest.findIndex(([item]) => item === before)
    if (op === 'playlistMove') rest.splice(at < 0 ? rest.length : at, 0, ...taken)
    list.items = rest.map(one => one[0])
    list.ids = rest.map(one => one[1])
  }
  return {...playlists(), made:op === 'playlistMake' ? own.at(-1).key : null}
}
let edits = []
window.drained = false
const response = ({op, args}) => {
  if (op.startsWith('mix')) return mixes(op, args)
  if (['audio', 'edit', 'list', 'cancel', 'choose', 'resume', 'continue', 'focus'].includes(op)) window.asks.push([op, args])
  if (['cancel', 'stop', 'focus'].includes(op)) return null
  // It goes on until the test ends it.
  if (op === 'exportStart') return new Promise(done => { window.endExport = done })
  if (op === 'exportTracks') return {number:1, tracks:2, bytes:3000, missing:[], withoutBeats:0}
  if (op === 'exportTo') return {number:2, folder:'/Exports', name:'Decks test'}
  // The first pass goes on until the test ends it.
  if (['choose', 'resume', 'continue'].includes(op)) {
    if (op === 'continue' && !window.holdContinue) return {stopped:false, warnings:[]}
    return new Promise(done => { window.endScan = done })
  }
  if (op === 'drain') {
    if (window.unsaved) throw Error('The last correction was not saved.')
    window.drained = tracks[2].grid.first === 2
    return null
  }
  if (op.startsWith('playlist')) {
    window.sent.push([op, args])
    if (!window.hold) return arrange(op, args)
    return new Promise((done, fail) => window.held.push(() => {
      try { done(arrange(op, args)) } catch (error) { fail(error) }
    }))
  }
  if (op === 'list') {
    const list = {tracks, ...playlists(), folders: ['Music'], model:true}
    return window.holdList ? new Promise(done => { window.endList = () => done(list) }) : list
  }
  if (op === 'cover') return null
  if (op === 'wave') {
    // Drawing columns, never audio samples.
    return {rate:150, data:columns}
  }
  if (op === 'edit') {
    const t = tracks[args.id]
    edits.push([t.id, t.grid])
    t.grid = args.value
    t.gridEdited = true
    t.issues = []
    return {track:t,canUndo:true}
  }
  if (op === 'undo') {
    const [id,grid] = edits.pop()
    tracks[id].grid = grid
    tracks[id].issues = ['Check the first beat.']
    return {track:tracks[id],canUndo:!!edits.length}
  }
  throw Error('Unexpected request ' + op)
}
const transport = {postMessage(raw) {
  const request = JSON.parse(raw)
  // What the program says by itself.
  window.say = more => decks.receive(JSON.parse(JSON.stringify({session:request.session, ...more})))
  const message = {session:request.session, number:request.number}
  // A stale reply with the same sequence number must never settle our request.
  decks.receive({...message,session:0,error:'Previous page'})
  const answer = more => decks.receive(JSON.parse(JSON.stringify({...message, ...more})))
  let result
  try { result = response(request) } catch (error) { queueMicrotask(() => answer({error:error.message})); return }
  if (result instanceof Promise) result.then(result => answer({result}), error => answer({error:error.message}))
  else queueMicrotask(() => answer({result}))
}}
Object.defineProperty(window, 'webkit', {value:{messageHandlers:{library:transport, choose:transport, exportTo:transport}}})
"""


def check_layout(page):
    """Check actual bounds in both engines, including native form controls."""
    problems = page.evaluate("""() => {
        const issues = []
        const rect = selector => document.querySelector(selector).getBoundingClientRect()
        const line = (measure, ...selectors) => {
            const values = selectors.map(s => measure(rect(s)))
            if (Math.max(...values) - Math.min(...values) > 1)
                issues.push([selectors, values])
        }
        const middle = r => r.y + r.height / 2
        const left = r => r.x
        const right = r => r.right
        if (document.querySelector('#editor').hidden) {
            line(middle, '#listen', '#listen svg', '#undo', '#undo svg', '#search', '#find svg')
            line(left, '#heading', '#columns span:first-child', '.row .track')
            line(left, '.anchor', '.strip')
            line(right, '.anchor', '.strip')
            line(right, '#columns .number', '.row .number')
        } else {
            line(middle, '#back', '#back svg', '#next', '#undoFocus')
            line(middle, '#play', '#play svg', '#loop', '#position', '#in', '#in svg', '#out', '#zoom')
            line(middle, '#beatLabel', '#earlier', '#minus', '#locate', '#confirm', '#set')
            line(middle, '#tempo', '#half', '#apply', '#resetGrid')
            line(middle, '#key', '#wheel', '#confirmKey', '#resetKey')
            line(left, '#title', '#wave', '#play', '#beatLabel')
            line(left, '#locate', '#tempo', '#key')
            line(left, '#earlier', '#half', '#confirmKey')
            line(right, '#next', '#wave', '#transport .group', '#confirm', '#resetGrid', '#resetKey')
        }
        for (const el of document.querySelectorAll('header, footer, button, .field, #workspace, #transport')) {
            if (!el.clientWidth) continue
            const box = el.getBoundingClientRect()
            if (box.left < 0 || box.right > innerWidth + 1 || box.bottom > innerHeight + 1 ||
                el.scrollWidth > el.clientWidth + 1 || el.scrollHeight > el.clientHeight + 1)
                issues.push([el.id || el.className || el.tagName, box])
        }
        return issues
    }""")
    assert not problems, problems


def exercise(browser, theme):
    page = browser.new_page(viewport={'width': 1200, 'height': 720}, color_scheme=theme)
    page.set_default_timeout(4000)
    errors = []
    page.on('pageerror', lambda e: errors.append(str(e)))
    page.add_init_script(STUB)
    page.goto(PAGE)
    loc = page.locator
    expect(loc('#count')).to_have_text('2,000')
    expect(loc('#focus')).to_have_count(0)
    page.set_viewport_size({'width': 960, 'height': 560})
    loc('#row-6 canvas').click()
    expect(loc('#issues')).to_contain_text('The key may be wrong.')
    check_layout(page)
    page.keyboard.press('Escape')
    page.set_viewport_size({'width': 1200, 'height': 720})
    loc('#row-4 canvas').click()
    expect(loc('#title')).to_have_text('Étude 0005')
    expect(loc('#locate')).to_have_text('Unset')
    expect(loc('#apply')).to_have_text('Create grid at playhead')
    page.keyboard.press('Escape')
    expect(loc('#row-4')).to_have_attribute('aria-selected', 'true')
    loc('#review').click()
    loc('#search').fill('etude')
    loc('#search').press('ArrowDown')
    for _ in range(24):
        page.keyboard.press('ArrowDown')
    row = loc('.row[aria-selected=true]')
    expect(row).to_have_attribute('data-id', '24')
    top = loc('#list').evaluate('el => el.scrollTop')
    assert top > 0 and loc('.row').count() < 30

    def capture(name):
        if folder := os.getenv('DECKS_SHOTS'):
            page.screenshot(path=str(Path(folder) / f'{theme}-{name}.png'))

    capture('list')
    check_layout(page)
    # Select by title, then open a different, unselected track in one click.
    loc('#row-22 .track').click()
    expect(row).to_have_attribute('data-id', '22')
    expect(loc('#editor')).to_be_hidden()
    loc('#row-23 canvas').click()
    expect(loc('#title')).to_have_text('Étude 0024')
    expect(loc('#undoFocus')).to_be_disabled()
    check_layout(page)
    page.keyboard.press('Escape')
    expect(row).to_have_attribute('data-id', '23')
    expect(loc('#list')).to_be_focused()
    assert loc('#list').evaluate('el => el.scrollTop') == top
    page.keyboard.press('ArrowDown')
    page.keyboard.press('Enter')
    expect(loc('#title')).to_have_text('Étude 0025')
    page.keyboard.press('ArrowRight')
    expect(loc('#locate')).to_have_text('0:02.000')
    expect(loc('#count')).to_have_text('1,999')
    loc('#in').click()
    expect(loc('#zoom')).to_have_text('2×')
    capture('focus')
    page.keyboard.press('Escape')
    expect(loc('#search')).to_have_value('etude')
    expect(loc('#review')).to_have_attribute('aria-current', 'true')
    expect(row).to_have_attribute('data-id', '24')
    assert loc('#list').evaluate('el => el.scrollTop') == top
    page.keyboard.press('Control+z')
    expect(loc('#count')).to_have_text('2,000')
    canvas = row.locator('canvas')
    box = canvas.bounding_box()
    x, y = box['x'] + box['width']/2, box['y'] + box['height']/2
    # A drag remains a drag even if it ends right where it started.
    for cancel in [False, True]:
        page.mouse.move(x, y)
        page.mouse.down()
        page.mouse.move(x - 20, y, steps=3)
        if cancel:
            page.keyboard.press('Escape')
        else:
            page.mouse.move(x, y, steps=3)
        page.mouse.up()
        expect(loc('#editor')).to_be_hidden()
        expect(loc('#undo')).to_be_disabled()
    page.mouse.move(x, y)
    page.mouse.down()
    page.mouse.move(x - box['width']/16, y, steps=4)
    page.mouse.up()
    expect(loc('#count')).to_have_text('1,999')
    expect(loc('#editor')).to_be_hidden()
    row.locator('strong').dblclick()
    expect(loc('#locate')).to_have_text('0:02.000')
    loc('#next').click()
    expect(loc('#title')).to_have_text('Étude 0026')
    loc('#back').click()
    expect(row).to_have_attribute('data-id', '24')
    for width, height in [(1520, 920), (960, 560)]:
        page.set_viewport_size({'width': width, 'height': height})
        canvas.scroll_into_view_if_needed()
        check_layout(page)
        assert loc('#quantity').evaluate('el => el.scrollWidth <= el.clientWidth')
        canvas.click()
        expect(loc('#title')).to_have_text('Étude 0025')
        check_layout(page)
        if width != 960:
            page.keyboard.press('Escape')
    # Seek between beats and freeze playback there without opening an audio device.
    wave = loc('#wave')
    wave.click(position={'x': int(wave.bounding_box()['width'] * .46), 'y': 35})
    expect(loc('#position')).not_to_have_text('0:02.000')
    page.evaluate('''() => {
        const original = window.decks.player.play
        window.decks.player.play = async () => {}
        document.querySelector('#play').click()
        window.decks.player.play = original
    }''')
    page.keyboard.press('t')
    expect(loc('#locate')).to_have_text('0:02.500')
    loc('#back').click()
    loc('#playlists button').click()
    row.locator('canvas').click()
    loc('#next').click()
    expect(loc('#title')).to_have_text('Étude 0002')
    loc('#next').click()
    expect(loc('#title')).to_have_text('Étude 0003')
    assert page.evaluate('''async () => {
        document.querySelector('#later').click()
        return await window.decksBeforeQuit() && window.drained
    }''')
    assert not errors, errors
    page.close()


# Songs 0 to 9 are new. The program has only seen their files.
FRESH = """
window.known = tracks.slice(0, 10).map(t => ({...t}))
for (const t of tracks.slice(0, 10)) {
  Object.assign(t, {grid:null, key:null, wheel:null, review:null, issues:[], waiting:'analysis'})
}
// The first pass knows the beats, but not which one is the first of a bar.
window.quick = id => {
  Object.assign(tracks[id], {grid:{first:1, bpm:120 + id, bar:false}, key:'Am', wheel:'8A', waiting:'model'})
  say({song:tracks[id]})
}
window.heard = (id, more = {}) => {
  Object.assign(tracks[id], {grid:{first:1.5, bpm:120 + id, bar:true}, waiting:null, ...more})
  say({song:tracks[id]})
}
window.progress = (stage, done, total) => say({progress:{stage, done, total, name:'A song'}})
"""


def arriving(browser, theme):
    """Two passes of a pretend program: songs come one by one, and nothing asks for a hand."""
    page = browser.new_page(viewport={'width': 960, 'height': 560}, color_scheme=theme)
    page.set_default_timeout(4000)
    errors = []
    page.on('pageerror', lambda e: errors.append(str(e)))
    page.add_init_script(STUB + FRESH)
    page.goto(PAGE)
    loc, run = page.locator, page.evaluate
    asked = lambda op: run('op => window.asks.filter(a => a[0] === op).map(a => a[1])', op)
    row = lambda n: loc(f'.row[data-id="{n}"]')
    status, quiet = lambda n: row(n).locator('.status'), loc('#listening')

    def capture(name):
        if folder := os.getenv('DECKS_SHOTS') or os.getenv('DECKS_PICTURES'):
            page.screenshot(path=str(Path(folder) / f'{theme}-passes-{name}.png'))

    # After the start it goes on by itself, and shows nothing when there is nothing to do.
    expect(loc('#count')).to_have_text('1,990')
    page.wait_for_timeout(100)
    assert len(asked('continue')) == 1 and len(asked('list')) == 1
    expect(loc('#progress')).to_be_hidden()
    expect(quiet).to_be_hidden()
    places = "['#ownLists button', '.row'].map(it => document.querySelector(it).getBoundingClientRect().y)"
    still = run(places)
    for n in [0, 9]:
        expect(status(n)).to_have_text('Waiting')
        expect(status(n)).not_to_have_class('problem')

    # The whole list is read once, when the new songs are in it. Then each song comes by itself.
    loc('#choose').click()
    run("progress('Scanning', 3, 10)")
    expect(loc('#stage')).to_have_text('Scanning · 3 / 10')
    expect(loc('#choose')).to_be_disabled()
    assert run(places) == still, 'a hand that drags would drop on something else'
    run("tracks.push({...tracks[9], id:'2000', title:'Étude 2001'}); progress('Analysing', 1990, 2001)")
    expect(loc('#total')).to_have_text('2,001')
    run('quick(0); progress("Analysing", 1991, 2001)')
    expect(row(0).locator('.number')).to_have_text('120')
    expect(row(0)).to_contain_text('8A')
    expect(status(0)).to_have_text('')
    capture('quick')

    # A hand at work comes first: the news waits until the drag ends.
    box = row(1).locator('canvas').bounding_box()
    run('quick(1)')
    x, y = box['x'] + box['width'] / 2, box['y'] + box['height'] / 2
    page.mouse.move(x, y)
    page.mouse.down()
    page.mouse.move(x - box['width'] / 16, y, steps=4)
    run('quick(2)')
    page.wait_for_timeout(100)
    expect(status(2)).to_have_text('Waiting')
    page.mouse.up()
    expect(row(2).locator('.number')).to_have_text('122')
    expect(status(1)).to_have_text('Edited')
    assert len(asked('edit')) == 1

    # In the editor: what is typed stays, and the tempo comes as soon as the field is left.
    row(5).locator('canvas').click()
    assert asked('focus')[-1] == {'id': '5'}
    expect(loc('#issues')).to_have_text('Waiting for its analysis')
    expect(loc('#issues')).not_to_have_class('problem')
    loc('#tempo').fill('99')
    run('quick(5)')
    page.wait_for_timeout(100)
    expect(loc('#tempo')).to_have_value('99')
    loc('#tempo').press('Escape')
    loc('#play').focus()
    expect(loc('#tempo')).to_have_value('125')
    expect(loc('#issues')).to_be_empty()
    expect(loc('#gridState')).not_to_have_text('Edited')
    loc('#back').click()
    assert asked('focus')[-1] == {'id': ''}
    assert len(asked('list')) == 2, 'no list for each song'
    run("for (const n of [3, 4, 6, 7, 8, 9, 2000]) quick(n); endScan({stopped:false, warnings:[]})")
    expect(loc('#progress')).to_be_hidden()
    expect(quiet).to_be_hidden()
    assert len(asked('list')) == 3

    # The AI model works on 11 songs. One quiet line, and no song asks for anything.
    run("say({listening:{on:true, warnings:[], error:null}})")
    expect(quiet.locator('p')).to_have_text('Finding first beats\n11 songs left')
    expect(quiet.locator('button')).to_have_text('Stop')
    expect(loc('#count')).to_have_text('1,990')
    for n in range(8):
        expect(status(n)).to_have_text('Edited' if n == 1 else '')
    capture('listening')
    check_layout(page)
    run('heard(0)')
    expect(quiet.locator('p')).to_have_text('Finding first beats\n10 songs left')
    # It gives way to a new folder. A folder window that is closed again changes nothing.
    expect(loc('#choose')).to_be_enabled()
    loc('#choose').click()
    expect(quiet).to_be_hidden()
    run('endScan(null)')
    expect(quiet.locator('p')).to_have_text('Finding first beats\n10 songs left')
    loc('#choose').click()
    run("say({listening:{on:false, warnings:[], error:null}}); progress('Scanning', 0, 0)")
    run("endScan({stopped:false, warnings:[]})")
    expect(loc('#progress')).to_be_hidden()
    expect(quiet).to_be_hidden()
    run("say({listening:{on:true, warnings:[], error:null}})")
    expect(quiet.locator('button')).to_have_text('Stop')

    # Still not sure at the end: now it is something to check. The chosen row doesn't move when it gets a neighbour.
    loc('#review').click()
    loc('.row[data-id="12"] .track').click()
    place = row(12).bounding_box()['y']
    run("heard(3, {review:'Check first beat', issues:['The first beat of the bar may be wrong.']})")
    expect(loc('#count')).to_have_text('1,991')
    expect(row(12)).to_have_attribute('aria-selected', 'true')
    assert abs(row(12).bounding_box()['y'] - place) < 1
    loc('#list').evaluate('el => { el.scrollTop = 0 }')
    expect(status(3)).to_have_text('Check first beat')
    loc('#all').click()

    # Stop and go on.
    quiet.locator('button').click()
    assert len(asked('cancel')) == 1
    run("say({listening:{on:false, warnings:['One song: no beats. It broke.'], error:null}})")
    expect(quiet.locator('p')).to_have_text('First beats\n9 songs to go')
    expect(loc('#warnings')).to_have_text('1 warning…')
    capture('stopped')
    quiet.locator('button').click()
    assert len(asked('continue')) == 2
    run("say({listening:{on:false, warnings:[], error:'The model is damaged.'}})")
    expect(loc('#message')).to_contain_text('The model is damaged.')
    for n in range(10):
        run('n => heard(n)', n)
    run('heard(2000)')
    expect(quiet).to_be_hidden()

    # A deck with a song that waits says so, and asks for nothing. The beats come by themselves.
    run("""() => {
        Object.assign(tracks[2], {grid:null, waiting:'analysis'})
        say({song:tracks[2]})
        put(0, '2', {grid:null})
    }""")
    loc('#mixView').click()
    say, loop = loc('.say').first, loc('.keys [aria-label="Loop 4 beats, deck A"]')
    expect(say).to_have_text('This track is still being analysed.')
    expect(loop).to_have_attribute('title', 'Its beats are on the way.')
    expect(loop).to_be_disabled()
    run('quick(2); desk.decks[0].grid = tracks[2].grid')
    expect(loop).to_be_enabled()
    expect(say).to_be_hidden()
    run("Object.assign(tracks[2], {grid:null, waiting:null}); say({song:tracks[2]}); desk.decks[0].grid = null")
    expect(say).to_contain_text('Set the first beat in Prepare.')
    run('heard(2); desk.decks[0] = null')
    loc('#prepareView').click()

    # A folder that is chosen while the program finishes what was begun goes first. The old end is no news.
    run("window.holdContinue = true; Object.assign(tracks[8], {waiting:'model'}); say({song:tracks[8]})")
    quiet.locator('button').click()
    run('window.old = window.endScan')
    loc('#choose').click()
    run("old({stopped:true, warnings:[]}); progress('Scanning', 1, 2)")
    expect(loc('#stage')).to_have_text('Scanning · 1 / 2')
    expect(loc('#choose')).to_be_disabled()
    loc('#cancel').click()
    run("endScan({stopped:true, warnings:[]})")
    expect(loc('#message')).to_contain_text('Preparation stopped.')
    expect(quiet.locator('button')).to_have_text('Go on')

    # What was just stopped stays stopped, also when a folder window opens before the program has said so.
    for early in [True, False]:
        quiet.locator('button').click()
        run("window.old = window.endScan; progress('Analysing', 1, 2)")
        loc('#cancel').click()
        loc('#choose').click()
        times = len(asked('continue'))
        end = "old({stopped:true, warnings:['It broke.']})"
        run(f'{end}; endScan(null)' if early else f'endScan(null); {end}')
        expect(loc('#warnings')).to_have_text('1 warning…' if early else '2 warnings…')
        expect(quiet.locator('button')).to_have_text('Go on')
        page.wait_for_timeout(50)
        assert len(asked('continue')) == times

    # An export goes before that too, and Cancel stops nothing but the export then.
    def export():
        loc('#copy').click()
        loc('#exportPlace').click()
        loc('#exportStart').click()
        expect(loc('#stage')).to_have_text('Exporting…')
        for button in ['#choose', '#resume', '#copy']:
            expect(loc(button)).to_be_disabled()

    quiet.locator('button').click()
    run("progress('Analysing', 1, 2)")
    expect(loc('#progress')).to_be_visible()
    for button in ['#choose', '#resume', '#copy']:
        expect(loc(button)).to_be_enabled()
    export()
    loc('#cancel').click()
    assert asked('cancel')[-1] == {'export': True}
    run('endExport({stopped:true})')
    expect(loc('#message')).to_have_text('Export cancelled. Nothing was created.')
    expect(loc('#progress')).to_be_hidden()
    run("progress('Analysing', 2, 2)")
    expect(loc('#progress')).to_be_visible()
    loc('#cancel').click()
    assert asked('cancel')[-1] == {'export': False}
    run("endScan({stopped:false, warnings:['Two broke.']}); say({listening:{on:true, warnings:[], error:null}})")
    expect(loc('#progress')).to_be_hidden()
    expect(loc('#warnings')).to_have_text('3 warnings…')
    expect(quiet.locator('button')).to_have_text('Stop')

    # The model gives way to an export, and the page doesn't take that for a stop.
    export()
    expect(quiet).to_be_hidden()
    run("say({listening:{on:false, warnings:[], error:null}})")
    run("endExport({stopped:false, tracks:2, folder:'/Exports/Decks test', failed:[]})")
    expect(loc('#message')).to_contain_text('2 tracks exported to /Exports/Decks test')
    expect(quiet).to_be_hidden()
    run("say({listening:{on:true, warnings:[], error:null}})")
    expect(quiet.locator('button')).to_have_text('Stop')
    assert not errors, errors
    page.close()

    # A dialog that is open before the list is there doesn't keep the program from going on.
    page = browser.new_page(viewport={'width': 960, 'height': 560}, color_scheme=theme)
    page.set_default_timeout(4000)
    page.add_init_script(STUB + FRESH + 'window.holdList = true')
    page.goto(PAGE)
    page.locator('#copy').click()
    expect(page.locator('#exportScope')).to_contain_text('2 tracks')
    page.evaluate('holdList = false; endList()')
    expect(page.locator('#total')).to_have_text('2,000')
    page.wait_for_timeout(100)
    assert page.evaluate("window.asks.filter(a => a[0] === 'continue').length") == 1
    page.close()
    print(browser.browser_type.name, 'songs that arrive one by one, a quiet AI pass, and a folder in between')


def hasty(browser):
    """A hand that is faster than the program. Each command is about what was on the screen when the hand did it."""
    context = browser.new_context(viewport={'width': 1200, 'height': 720})
    errors = []

    def fresh():
        page = context.new_page()
        page.set_default_timeout(4000)
        page.on('pageerror', lambda e: errors.append(str(e)))
        page.add_init_script(STUB)
        page.add_init_script("""window.own = [
            {key:'a', name:'Alpha', kind:'own', ids:['10','11','12','13'], items:[1,2,3,4]},
            {key:'b', name:'Beta', kind:'own', ids:['20','21','22'], items:[1,2,3]}]""")
        page.goto(PAGE)
        page.locator('#ownLists button').nth(0).click()
        expect(page.locator('.row')).to_have_count(4)
        return page

    def sent(page):
        return page.evaluate('window.sent')

    def songs(page, key):
        return page.evaluate('key => own.find(one => one.key === key).ids', key)

    def settled(page):
        page.evaluate('release()')
        expect(page.locator('#undo')).to_be_disabled()
        page.wait_for_timeout(50)

    row = lambda page, n: page.locator(f'.row[data-id="{n}"] strong')
    alpha, beta = (lambda page, n=n: page.locator('#ownLists button').nth(n) for n in (0, 1))

    # An empty list comes back with its header in the right size.
    page = fresh()
    size = "document.querySelector('#columns').offsetHeight"
    high = page.evaluate(size)
    page.locator('#makeList').click()
    expect(page.locator('#empty')).to_be_visible()
    page.wait_for_timeout(50)
    assert page.evaluate("(document.querySelector('#all').click(), " + size + ')') == high

    # A track goes out. Before the program has answered, the key is pressed again, and then another track is chosen.
    page = fresh()
    row(page, 11).click()
    page.evaluate('hold = true')
    page.keyboard.press('Backspace')
    page.keyboard.press('Backspace')
    row(page, 13).click()
    settled(page)
    assert songs(page, 'a') == ['10', '12', '13'] and len(sent(page)) == 1
    expect(page.locator('.row[aria-selected=true]')).to_have_attribute('data-id', '13')
    expect(page.locator('#notice')).to_be_hidden()

    # Keys for one playlist never change the one that is opened meanwhile. Four quick moves are four moves.
    page = fresh()
    row(page, 13).click()
    page.evaluate('hold = true')
    for _ in range(4):
        page.keyboard.press('Alt+ArrowUp')
    page.wait_for_timeout(20)
    beta(page).click()
    settled(page)
    assert songs(page, 'a') == ['13', '10', '11', '12'] and songs(page, 'b') == ['20', '21', '22']
    assert len(sent(page)) == 3, 'the fourth one is at the top already'
    row(page, 21).click()
    page.evaluate('hold = true')
    page.keyboard.press('Alt+ArrowDown')
    page.keyboard.press('Backspace')
    alpha(page).click()
    settled(page)
    assert songs(page, 'a') == ['13', '10', '11', '12'] and songs(page, 'b') == ['20', '22']

    # Another one is opened while this one is being deleted.
    page.evaluate('hold = true')
    page.locator('#deleteList').click()
    beta(page).click()
    settled(page)
    expect(page.locator('#heading')).to_have_text('Beta')

    # A new, empty playlist: Enter saves its name.
    page = fresh()
    page.locator('#makeList').click()
    expect(page.locator('#listName')).to_be_focused()
    page.keyboard.type('Techno')
    page.keyboard.press('Enter')
    expect(page.locator('#ownLists button').nth(2)).to_contain_text('Techno')
    expect(page.locator('#listName')).not_to_be_focused()
    # Escape and an empty name keep the old one.
    for text, key in [('House', 'Escape'), ('  ', 'Enter')]:
        page.locator('#listName').fill(text)
        page.locator('#listName').press(key)
        expect(page.locator('#listName')).to_have_value('Techno')
    assert [args['name'] for op, args in sent(page) if op == 'playlistName'][:1] == ['Techno']
    assert page.evaluate('own[2].name') == 'Techno'

    # Without Enter, a name is saved when another playlist comes, and when the program quits.
    page.locator('#listName').fill('Trance')
    alpha(page).click()
    expect(page.locator('#ownLists button').nth(2)).to_contain_text('Trance')
    expect(page.locator('#heading')).to_have_text('Alpha')
    # A new playlist that comes late doesn't take over the field in which the hand writes now.
    page.evaluate('hold = true')
    page.locator('#makeList').click()
    page.locator('#listName').fill('First')
    page.evaluate('release()')
    expect(page.locator('#ownLists button')).to_have_count(4)
    expect(page.locator('#heading')).to_have_text('Alpha')
    # The window goes to the back and comes again. The name still belongs to the same playlist.
    away = "document.querySelector('#listName').dispatchEvent(new FocusEvent('blur'))"
    page.evaluate(away)
    page.evaluate("document.querySelector('#ownLists').children[1].click()")
    expect(alpha(page)).to_contain_text('First')
    expect(page.locator('#heading')).to_have_text('Beta')
    assert page.evaluate('own.map(one => one.name)') == ['First', 'Beta', 'Trance', 'New playlist']
    # After a click in the sidebar, no key takes a track out. WebKit on a Mac doesn't focus a button.
    page.evaluate('document.activeElement.blur()')
    page.keyboard.press('Backspace')
    page.wait_for_timeout(50)
    assert songs(page, 'b') == ['20', '21', '22']
    # A playlist that couldn't be brought back can be chosen again.
    for tries in [1, 2]:
        page.locator('#bringBack').select_option(label='Old (2)')
        expect(page.locator('#message')).to_contain_text('Unknown playlist')
        page.locator('#dismiss').click()
        assert len([op for op, _ in sent(page) if op == 'playlistBack']) == tries
    page.locator('#ownLists button').nth(3).click()
    page.locator('#listName').fill('Last')
    assert page.evaluate('decksBeforeQuit()')
    assert page.evaluate('own.map(one => one.name)') == ['First', 'Beta', 'Trance', 'Last']
    assert not errors, errors
    context.close()
    print(browser.browser_type.name, 'hands that are faster than the program: each command is about what was on the screen')


MIX_LAYOUT = """rows => {
    const issues = []
    const shown = Array.from(document.querySelectorAll(
        '#mix button, #mix [role=slider], #mix select, #views button, #find, #hearing, #hearLabel, .deckInfo'))
        .filter(el => el.getClientRects().length)
    const name = el => el.getAttribute('aria-label') || el.id || el.textContent
    const boxes = shown.map(el => el.getBoundingClientRect())
    shown.forEach((el, i) => {
        const a = boxes[i]
        if (a.left < 0 || a.top < 0 || a.right > innerWidth + 1 || a.bottom > innerHeight + 1) issues.push(['outside', name(el)])
        if (el.tagName === 'BUTTON' && (a.width < 24 || a.height < 24)) issues.push(['small', name(el), a.width, a.height])
        // A long name of an output is cut, and its title has all of it.
        const free = el.matches('.deckInfo, [role=slider], #places button')
        if (!free && (el.scrollWidth > el.clientWidth + 1 || el.scrollHeight > el.clientHeight + 1)) issues.push(['clipped', name(el)])
        for (let j = 0; j < i; j++) {
            const b = boxes[j]
            const x = Math.min(a.right, b.right) - Math.max(a.left, b.left)
            const y = Math.min(a.bottom, b.bottom) - Math.max(a.top, b.top)
            if (x > 1 && y > 1) issues.push(['overlap', name(el), name(shown[j])])
        }
    })
    for (const el of document.querySelectorAll('.deckInfo p, .keys > div, #ways, #desk, #mix, .group > span')) {
        if (el.getClientRects().length && el.scrollWidth > el.clientWidth + 1) issues.push(['too wide', el.className || el.id || el.textContent])
    }
    const panel = document.querySelector('#mix'), list = document.querySelector('#list')
    if (panel.scrollHeight > panel.clientHeight + 1) issues.push(['panel scrolls'])
    if (list.clientHeight < rows * 52) issues.push(['rows', list.clientHeight / 52])
    if (document.documentElement.scrollHeight > innerHeight) issues.push(['page scrolls'])
    return issues
}"""


def picture(page, name):
    if folder := os.getenv('DECKS_PICTURES'):
        page.screenshot(path=str(Path(folder) / f'{name}.png'))


def mixing(browser, theme):
    """The Mix view with a pretend program: what the page keeps, sends and says."""
    page = browser.new_page(viewport={'width': 960, 'height': 560}, color_scheme=theme)
    page.set_default_timeout(4000)
    errors = []
    page.on('pageerror', lambda e: errors.append(str(e)))
    page.add_init_script(STUB)
    page.goto(PAGE)
    loc = page.locator

    def named(label):
        return loc(f'[aria-label="{label}"]')

    def asks(op, press=None):
        return page.evaluate("""([op, press]) => window.asks
            .filter(a => a[0] === op && (!press || a[1].press === press)).map(a => a[1])""", [op, press])

    def layout(rows=3):
        problems = page.evaluate(MIX_LAYOUT, rows)
        assert not problems, problems

    def shots(name, least=3):
        """Both sizes of the window. The smallest one stays."""
        for width, height, rows in [(1200, 740, 4), (960, 560, least)]:
            page.set_viewport_size({'width': width, 'height': height})
            page.wait_for_timeout(150)
            picture(page, f'{theme}-{name}-{width}')
            layout(rows)

    # The preview plays, and the list has a filter, a search, a selection and a place.
    loc('#review').click()
    loc('#search').fill('etude')
    loc('#search').press('ArrowDown')
    for _ in range(24):
        page.keyboard.press('ArrowDown')
    page.evaluate("""() => {
        window.before = document.querySelector('#list')
        window.stops = 0
        decks.player.play = async () => {}
        decks.player.stop = () => { window.stops++ }
    }""")
    top = loc('#list').evaluate('el => el.scrollTop')
    loc('#listen').click()
    expect(loc('#listen')).to_have_attribute('aria-label', 'Pause')
    assert page.evaluate('window.states') == 1, 'nothing is asked while no deck is loaded'

    def same(chosen=True):
        expect(loc('#search')).to_have_value('etude')
        expect(loc('#review')).to_have_attribute('aria-current', 'true')
        # The list is shorter in Mix, and the chosen row can be further down.
        if chosen:
            expect(loc('.row[aria-selected=true]')).to_have_attribute('data-id', '24')
        assert loc('#list').evaluate('el => el === window.before && el.scrollTop') == top

    page.get_by_role('button', name='Mix', exact=True).click()
    expect(loc('#mix')).to_be_visible()
    expect(loc('#mixView')).to_have_attribute('aria-pressed', 'true')
    assert page.evaluate('window.stops') == 1
    same(False)
    for key in [' ', 'Enter', 'ArrowLeft', 'ArrowRight']:
        page.keyboard.press(key)
    expect(loc('#editor')).to_be_hidden()
    shots('empty')
    same(False)
    page.get_by_role('button', name='Prepare', exact=True).click()
    expect(loc('#mix')).to_be_hidden()
    same()
    page.wait_for_timeout(100)
    page.evaluate('window.states = 0')
    page.wait_for_timeout(700)
    assert page.evaluate('window.states') == 0, 'nothing is asked after Mix is closed without a track'
    assert page.evaluate('window.stops') == 1 and not asks('audio')
    print(browser.browser_type.name, 'Prepare, Mix and back: same list, filter, search, selection and place, no preview')

    # In Mix, a waveform only selects.
    loc('#mixView').click()
    page.keyboard.press('Shift+ArrowLeft')
    expect(loc('.row[aria-selected=true]')).to_have_attribute('data-id', '24')
    assert not asks('mixLoad'), 'a track that is out of sight is shown before it is loaded'
    canvas = loc('#list .row[data-id="23"] canvas')
    box = canvas.bounding_box()
    page.mouse.move(box['x'] + 200, box['y'] + 25)
    page.mouse.down()
    page.mouse.move(box['x'] + 80, box['y'] + 25, steps=4)
    page.mouse.up()
    expect(loc('.row[aria-selected=true]')).to_have_attribute('data-id', '23')
    canvas.dblclick()
    page.keyboard.press('Control+z')
    expect(loc('#editor')).to_be_hidden()
    assert not asks('edit')

    # Loading with the buttons and the keys. The newest wish counts.
    named('Load Étude 0024 on deck A').click()
    expect(loc('.deckInfo strong').first).to_have_text('Étude 0024')
    expect(named('Load Étude 0024 on deck A')).to_have_class('there')
    shots('one-deck')
    page.keyboard.press('ArrowDown')
    page.keyboard.press('Shift+ArrowRight')
    expect(loc('.deckInfo strong').last).to_have_text('Étude 0025')
    page.evaluate('window.holdLoads = true')
    page.keyboard.press('Shift+ArrowLeft')
    page.keyboard.press('ArrowDown')
    page.keyboard.press('Shift+ArrowLeft')
    say = loc('.say').first
    expect(say).to_have_text('Loading Étude 0026…')
    page.evaluate('window.loads[0](false)')
    page.wait_for_timeout(100)
    expect(say).to_have_text('Loading Étude 0026…')
    page.evaluate('window.loads[1](true)')
    expect(say).to_be_hidden()
    expect(loc('.deckInfo strong').first).to_have_text('Étude 0026')
    page.evaluate('window.holdLoads = false')
    assert [(a['deck'], a['id']) for a in asks('mixLoad')] == [(0, '23'), (1, '24'), (0, '24'), (0, '25')]
    print(browser.browser_type.name, 'loads by button and by key, and the newest one wins')

    # Play and Cue count when the hand goes down. What is held is let go with the window.
    named('Play deck A').dispatch_event('pointerdown', {'button': 0, 'pointerId': 1})
    page.wait_for_function("window.asks.some(a => a[1]?.press === 'play')")
    expect(named('Pause deck A')).to_be_visible()
    assert 0 <= asks('mixPress', 'play')[0]['age'] <= 100
    for label, down, up in [('Cue, deck B', 'cueDown', 'cueUp'), ('Nudge deck B faster', 'bend', 'bend')]:
        named(label).hover()
        page.mouse.down()
        page.wait_for_function('press => window.asks.some(a => a[1]?.press === press)', arg=down)
        if down != up:
            assert not asks('mixPress', up)
        page.evaluate("window.dispatchEvent(new Event('blur'))")
        page.mouse.up()
        page.wait_for_timeout(50)
        assert len(asks('mixPress', up)) == (1 if down != up else 2), (label, asks('mixPress'))
    assert [a['value'] for a in asks('mixPress', 'bend')] == [.04, 0]
    named('Cue, deck B').focus()
    page.keyboard.down(' ')
    page.keyboard.down(' ')
    page.keyboard.up(' ')
    page.wait_for_timeout(50)
    assert [len(asks('mixPress', p)) for p in ['cueDown', 'cueUp']] == [2, 2]
    print(browser.browser_type.name, 'Play, Cue and nudge by hand and by key, released when the window loses focus')

    # The tempo: fine steps, Match, and what is played.
    slider = named('Tempo of deck B')
    slider.focus()
    for _ in range(3):
        page.keyboard.press('ArrowUp')
    expect(loc('.keys output').last).to_have_text('+0.30%')
    page.keyboard.press('Alt+ArrowUp')
    expect(loc('.keys output').last).to_have_text('+0.31%')
    expect(loc('.deckInfo p b').last).to_have_text('120.37 BPM')
    named('Match tempo of deck A').click()
    expect(loc('.deckInfo p b').first).to_have_text('120.37 BPM')
    slider.dblclick()
    expect(loc('.keys output').last).to_have_text('0.00%')
    named('Loop 4 beats, deck A').click()
    expect(named('Loop 4 beats, deck A')).to_have_attribute('aria-pressed', 'true')
    named('Jump back 4 beats, deck B').click()
    named('Double the loop, deck A').click()
    named('Key lock, deck A').click()
    expect(named('Key lock, deck A')).to_have_attribute('aria-pressed', 'true')
    whole = named('Deck B, place in the track')
    whole.click(position={'x': whole.bounding_box()['width'] / 2, 'y': 8})
    page.wait_for_timeout(50)
    assert [a['value'] for a in asks('mixPress', 'jump')] == [-4] and asks('mixPress', 'loopDouble')
    assert abs(asks('mixPress', 'seek')[0]['value'] - 90) < 1

    # A knob in the hand follows the hand and not an older answer, and sends once per frame at most.
    low = named('Low, deck A')
    box = low.bounding_box()
    x, y = box['x'] + box['width'] / 2, box['y'] + 14
    page.mouse.move(x, y)
    page.mouse.down()
    page.evaluate("""() => {
        window.frames = 0
        const count = () => { window.frames++; window.counting = requestAnimationFrame(count) }
        count()
    }""")
    for step in range(60):
        page.mouse.move(x, y + step)
    shown = float(low.get_attribute('aria-valuenow'))
    page.evaluate('desk.controls.low[0] = 1')
    page.wait_for_timeout(120)
    assert float(low.get_attribute('aria-valuenow')) == shown < -.85, shown
    page.mouse.move(x, y + 61)
    page.mouse.up()
    page.wait_for_timeout(100)
    shown = float(low.get_attribute('aria-valuenow'))
    turned = [a['value'] for a in asks('mixTurn') if a['control'] == 'low']
    assert abs(turned[-1] - shown) < .001 and len(turned) <= page.evaluate('window.frames') + 1, turned
    low.dblclick()
    expect(low).to_have_attribute('aria-valuetext', 'Middle')
    print(browser.browser_type.name, 'tempo, Match, loops, jumps, seek and a knob that stays in the hand')

    # A track without a grid, and words that say why.
    page.evaluate("put(1, '4')")
    expect(loc('.say').last).to_contain_text('No beat grid')
    for label in ['Loop 4 beats, deck B', 'Jump on 4 beats, deck B', 'Match tempo of deck B', 'Match tempo of deck A']:
        expect(named(label)).to_be_disabled()
    expect(named('Play deck B')).to_be_enabled()
    page.evaluate("put(1, '6')")
    page.wait_for_timeout(100)
    shots('long-title')
    named('Load Étude 0026 on deck A').click()
    expect(say).to_have_text('Deck A is playing. Pause it before loading another track.')
    shots('refused')

    page.evaluate("put(1, '26', {decoded: 40, damaged: true})")
    expect(loc('.say').last).to_have_text('Damaged parts of this file are silent.')
    whole.click(position={'x': whole.bounding_box()['width'] / 2, 'y': 8})
    expect(loc('.say').last).to_have_text('This part of the track is still loading.')
    shots('still-loading')
    # A headset in a call as the output of the system: nothing opens, and the words say what to do.
    why = 'Headset runs at 16 kHz, and the mixer needs 44.1 to 192. Headphones with a microphone do this during a call.'
    page.evaluate('why => { window.output = desk.output; Object.assign(desk, {output: null, trouble: why}) }', why)
    expect(loc('#hearing')).to_have_text(why + ' Connect or choose another one.')
    shots('headset', 2)
    page.evaluate('Object.assign(desk, {output: window.output, trouble: null})')

    # Every choice of what to hear, and how the page warns.
    page.evaluate("""() => {
        put(1, '26', {position: 41.5, cue: 41.5}); go(1, true)
        Object.assign(desk.meters, {channels: [.8, .55], room: .4, phones: .3})
        desk.controls.cue[1] = 1
    }""")
    hearing = loc('#hearing')
    expect(hearing).to_contain_text('can’t be heard')
    shots('both-playing')
    page.evaluate('Object.assign(desk.meters, {channels: [1.6, 1.2], roomHeld: .7})')
    expect(named('Main volume')).to_contain_text('Limiter')
    shots('limiter')
    page.evaluate('Object.assign(desk.meters, {channels: [.8, .55], roomHeld: 1})')
    expect(named('Main volume')).to_contain_text('Main')
    # One question before the headphones mix takes the place of the room, and none after that.
    phones, sure = page.get_by_role('button', name='Headphones mix', exact=True), loc('#sure')
    phones.click()
    expect(sure).to_contain_text('everyone hears your next track')
    expect(hearing).to_be_hidden()
    assert page.evaluate('desk.listen') == 'room'
    shots('only-headphones')
    page.get_by_role('button', name='Cancel', exact=True).click()
    expect(sure).to_be_hidden()
    expect(phones).to_have_attribute('aria-pressed', 'false')
    phones.click()
    page.get_by_role('button', name='Only my headphones', exact=True).click()
    expect(sure).to_be_hidden()
    expect(hearing).to_have_text('Everyone on this output hears the headphones mix. Choose Room before you unplug anything.')
    shots('headphones-warning')
    page.get_by_role('button', name='Split', exact=True).click()
    expect(hearing).to_have_text('Left ear: cued decks. Right ear: room. Speakers on this output play both.'
                                  ' Choose Room before you unplug anything.')
    shots('split')
    apart = page.get_by_role('button', name='Separate outputs', exact=True)
    expect(apart).to_be_disabled()
    expect(apart).to_have_attribute('title', 'Needs an output with 4 channels. This one has 2.')
    loc('#output').select_option('card')
    expect(apart).to_be_enabled()
    expect(phones).to_be_disabled()
    expect(phones).to_have_attribute('title', 'On Sound card, outputs 1 and 2 are for the room.')
    expect(hearing).to_contain_text('while you hear the room')
    apart.click()
    expect(hearing).to_have_text('Room on 1–2, headphones on 3–4.')
    shots('separate')
    page.evaluate("""() => {
        Object.assign(desk, {output: {...desk.output, id: 'ears', name: 'Headphones', channels: 2, opened: 9, alone: false, never: {}}, listen: 'room',
            note: {number: 1, text: 'This computer slept. You hear the room, without Cue.'}})
    }""")
    expect(loc('#note')).to_contain_text('This computer slept.')
    loc('#note button').click()
    page.wait_for_timeout(100)
    expect(loc('#note')).to_be_hidden()
    page.evaluate("""() => {
        window.plugged = []
        Object.assign(desk, {output: null, listen: 'room', trouble: 'Headphones was disconnected or changed.', note: {number: 2,
            text: 'Headphones was disconnected or changed. Both decks are paused. Choose where the sound goes.'}})
        go(0, false); go(1, false)
    }""")
    expect(hearing).to_contain_text('Connect or choose another one.')
    expect(loc('#hear')).to_be_hidden()
    expect(loc('#hearLabel')).to_be_hidden()
    expect(loc('#places')).to_be_hidden()
    # What is plugged in appears by itself, and doesn't play by itself. The one of the system comes first.
    page.evaluate("""() => { window.plugged = [
        {id:'card', name:'Sound card', channels:4, default:false},
        {id:'long', name:'An output with a very long name that somebody gave it', channels:2, default:false},
        {id:'speakers', name:'Speakers', channels:2, default:true}, {id:'ears', name:'Headphones', channels:2, default:false}]
    }""")
    choices = loc('#places button')
    expect(choices).to_have_count(3)
    expect(choices.first).to_have_text('Speakers')
    expect(loc('#output')).to_have_value('')
    assert loc('#output').evaluate('select => select.selectedIndex') == -1 and page.evaluate('desk.output') is None
    for width, height in [(1200, 740), (960, 560)]:
        page.set_viewport_size({'width': width, 'height': height})
        page.wait_for_timeout(150)
        picture(page, f'{theme}-no-output-{width}')
        layout(2)
    choices.first.click()
    expect(loc('#places')).to_be_hidden()
    expect(hearing).to_contain_text('while you hear the room')
    expect(loc('#output')).to_have_value('speakers')
    for button in [phones, apart]:
        expect(button).to_be_disabled()
        expect(button).to_have_attribute('title', 'Speakers is a loudspeaker. Connect headphones to hear Cue.')
    # A question that is open when the output changes goes away, and its answer never counts for the other one.
    loc('#output').select_option('ears')
    phones.click()
    expect(sure).to_be_visible()
    loc('#output').select_option('long')
    expect(sure).to_be_hidden()
    expect(phones).to_be_enabled()
    assert page.evaluate("[desk.listen, desk.output.alone]") == ['room', False]
    # Also when the program opens the same output again by itself.
    phones.click()
    expect(sure).to_be_visible()
    page.evaluate('desk.output.opened++')
    expect(sure).to_be_hidden()
    # While another output opens, nothing can be said about the one before.
    page.evaluate('window.slowOutput = true')
    loc('#output').select_option('ears')
    for button in [phones, page.get_by_role('button', name='Room', exact=True)]:
        expect(button).to_be_disabled()
    page.wait_for_timeout(300)
    expect(phones).to_be_disabled()
    page.evaluate('window.outputOpens()')
    expect(phones).to_be_enabled()
    print(browser.browser_type.name, 'every listening choice, its warning, a lost output and the layout in both sizes')

    # The decks go on in Prepare, with a way back.
    page.evaluate("Object.assign(desk, {output: {id:'ears', name:'Headphones', channels:2, opened:20, alone:false, never:{}}, trouble: null}); go(0, true)")
    loc('#prepareView').click()
    assert asks('mixRest')
    expect(loc('#playingDecks')).to_be_visible()
    for width, height in [(1200, 740), (960, 560)]:
        page.set_viewport_size({'width': width, 'height': height})
        page.wait_for_timeout(100)
        check_layout(page)
        picture(page, f'{theme}-prepare-while-playing-{width}')
    page.evaluate('window.states = 0')
    page.wait_for_timeout(1500)
    assert 1 <= page.evaluate('window.states') <= 4
    loc('#backToMix').click()
    expect(loc('.deckInfo strong').first).to_have_text('Étude 0026')
    expect(loc('#playingDecks')).to_be_hidden()
    assert page.evaluate('window.decksBeforeQuit()') and asks('mixClose')
    assert not errors, errors
    page.close()

    # Quitting waits for the decks to stop, but not for ones that have died or hang. Unsaved work still comes first.
    for closing in ['slow', 'dead', 'hanging']:
        page = browser.new_page()
        page.set_default_timeout(6000)
        page.add_init_script(f'window.restarted = true; window.closing = "{closing}"')
        page.add_init_script(STUB)
        page.goto(PAGE)
        expect(page.locator('#mix')).to_be_visible()
        assert not page.evaluate('window.unsaved = true, window.decksBeforeQuit()')
        assert not page.evaluate("window.asks.some(([op]) => op === 'mixClose')")
        page.evaluate("""() => {
            window.unsaved = false
            const start = performance.now()
            window.quit = window.decksBeforeQuit().then(yes => [yes, performance.now() - start])
        }""")
        if closing == 'slow':
            page.wait_for_timeout(1000)
            assert page.evaluate("Promise.race([window.quit, 'waits'])") == 'waits'
            # A second wish to quit waits for the same answer, and starts nothing again.
            page.evaluate('void (window.again = window.decksBeforeQuit())')
            page.wait_for_timeout(200)
            assert page.evaluate("window.asks.filter(([op]) => op === 'mixClose').length") == 1
            page.evaluate('window.endClose(null)')
            assert page.evaluate('window.again')
        yes, took = page.evaluate('window.quit')
        assert yes and took < {'slow': 2500, 'dead': 500, 'hanging': 4000}[closing], (closing, yes, took)
        page.close()

    hands(browser)

    # WebKit starts its page again while a deck plays. In Prepare it stays there.
    page = browser.new_page()
    page.set_default_timeout(4000)
    page.add_init_script("window.restarted = 'prepare'")
    page.add_init_script(STUB)
    page.goto(PAGE)
    expect(page.locator('#playingDecks')).to_be_visible()
    expect(page.locator('#mix')).to_be_hidden()
    page.close()
    page = browser.new_page(viewport={'width': 1200, 'height': 740}, color_scheme=theme)
    page.set_default_timeout(4000)
    page.add_init_script('window.restarted = true')
    page.add_init_script(STUB)
    page.goto(PAGE)
    expect(page.locator('#mix')).to_be_visible()
    expect(page.locator('.deckInfo strong').last).to_have_text('Étude 0031')
    expect(page.locator('[aria-label="Pause deck B"]')).to_be_visible()
    page.close()
    print(browser.browser_type.name, 'seldom asked in Prepare, a way back, a quiet end and a page that starts again')


def hands(browser):
    """What a hand does by accident, and what the page must not hide. Found by somebody who tried to break it."""
    page = browser.new_page(viewport={'width': 1200, 'height': 740})
    page.set_default_timeout(4000)
    page.add_init_script(STUB)
    page.goto(PAGE)
    loc = page.locator
    named = lambda label: loc(f'[aria-label="{label}"]')
    asks = lambda op, press=None: page.evaluate("""([op, press]) => window.asks
        .filter(a => a[0] === op && (!press || a[1].press === press)).map(a => a[1])""", [op, press])
    loc('#mixView').click()
    page.evaluate("""() => {
        const grid = bpm => ({first: 0, bpm, bar: true})
        put(0, '10', {grid: grid(120)}); put(1, '11', {grid: grid(136)}); go(0, true); go(1, true)
    }""")
    expect(named('Pause deck B')).to_be_visible()

    # The arrows stay with the list after a click on the overview or a drag of the fader.
    loc('.row[data-id="3"] strong').click()
    named('Deck A, place in the track').click()
    page.keyboard.press('ArrowDown')
    expect(loc('.row[aria-selected=true]')).to_have_attribute('data-id', '4')
    box = named('Fader, deck A').bounding_box()
    page.mouse.move(box['x'] + box['width'] / 2, box['y'] + 8)
    page.mouse.down()
    page.mouse.move(box['x'] + box['width'] / 2, box['y'] + 40)
    page.mouse.up()
    level = named('Fader, deck A').get_attribute('aria-valuenow')
    page.keyboard.press('ArrowDown')
    expect(loc('.row[aria-selected=true]')).to_have_attribute('data-id', '5')
    assert named('Fader, deck A').get_attribute('aria-valuenow') == level and float(level) < 1
    assert len(asks('mixPress', 'seek')) == 1 and not asks('mixPress', 'jump')

    # The other button of the mouse, while Cue is held. And a release that nobody told the page.
    cue = named('Cue, deck B')
    cue.hover()
    page.mouse.down()
    page.mouse.down(button='right')
    page.mouse.up(button='right')
    page.mouse.up()
    page.wait_for_timeout(50)
    assert [len(asks('mixPress', p)) for p in ['cueDown', 'cueUp']] == [1, 1]
    assert not cue.evaluate("""el => el.dispatchEvent(new MouseEvent('contextmenu', {bubbles: true, cancelable: true}))""")
    page.mouse.down()
    cue.dispatch_event('pointermove', {'buttons': 0, 'pointerId': 1})
    page.wait_for_timeout(50)
    assert len(asks('mixPress', 'cueUp')) == 2
    page.mouse.up()
    page.evaluate('go(1, true)')

    # Beyond 10 percent, the slider goes as far as Match went. Half and double tempo fit as they are.
    tempo = named('Tempo of deck A')
    named('Match tempo of deck A').click()
    expect(loc('.keys output').first).to_have_text('+13.33%')
    expect(tempo).to_have_attribute('aria-valuemax', '0.16')
    tempo.focus()
    page.keyboard.press('ArrowRight')
    expect(loc('.keys output').first).to_have_text('+13.43%')
    page.keyboard.press('Home')
    expect(loc('.keys output').first).to_have_text('−16.00%')
    tempo.dblclick()
    expect(tempo).to_have_attribute('aria-valuemax', '0.1')
    page.evaluate("desk.decks[1].grid.bpm = 238")
    page.wait_for_timeout(100)
    named('Match tempo of deck A').click()
    expect(loc('.keys output').first).to_have_text('−0.83%')
    page.evaluate("desk.decks[1].grid.bpm = 170")
    expect(named('Match tempo of deck A')).to_be_disabled()

    # Old words go when they are no longer true, and a silent headphones mix says why.
    note = lambda n, words: page.evaluate('note => { desk.note = note }', {'number': n, 'text': words})
    note(1, 'You hear the room again, without Cue.')
    expect(loc('#note')).to_be_visible()
    page.get_by_role('button', name='Headphones mix', exact=True).click()
    expect(loc('#note')).to_be_hidden()
    page.get_by_role('button', name='Only my headphones', exact=True).click()
    expect(loc('#hearing')).to_contain_text('It is silent: no cued deck plays.')
    named('Cue deck B in the headphones').click()
    expect(loc('#hearing')).to_have_text('Everyone on this output hears the headphones mix. Choose Room before you unplug anything.')
    note(2, 'Both decks are paused.')
    expect(loc('#note')).to_be_visible()
    named('Pause deck B').click()
    expect(loc('#note')).to_be_hidden()
    page.evaluate("put(1, '11', {position: 180})")
    expect(loc('.say').last).to_have_text('End of the track. Press Cue to go back.')

    # A program that hangs: the picture stops and says so, until there is an answer.
    page.evaluate('window.hang = true')
    expect(loc('#note')).to_contain_text('The decks don’t answer.')
    left = loc('.deckInfo p').first.text_content()
    page.wait_for_timeout(1200)
    assert loc('.deckInfo p').first.text_content() == left
    page.evaluate('window.unhang()')
    expect(loc('#note')).to_be_hidden()

    # In Prepare: a load that fails there, and a bar that doesn't move the list when the deck ends.
    page.evaluate('window.holdLoads = true')
    named('Load Étude 0006 on deck B').click()
    loc('#prepareView').click()
    page.evaluate("window.loads[0](Error('The file is gone.'))")
    expect(loc('#message')).to_contain_text('The file is gone.')
    expect(loc('#playingDecks')).to_contain_text('Decks are playing')
    page.evaluate('go(0, false)')
    expect(loc('#playingDecks')).to_contain_text('Decks have stopped')
    loc('#backToMix').click()
    loc('#prepareView').click()
    expect(loc('#playingDecks')).to_be_hidden()
    page.close()
    print(browser.browser_type.name, 'accidents of the hand, a wide Match, old words, a silent mix and a program that hangs')


if __name__ == '__main__':
    with sync_playwright() as pw:
        for engine, theme in [(pw.webkit, 'light'), (pw.chromium, 'dark')]:
            if len(sys.argv) > 1 and engine.name != sys.argv[1]:
                continue
            browser = engine.launch(executable_path=os.getenv("DECKS_CHROMIUM") if engine == pw.chromium else None)
            exercise(browser, theme)
            arriving(browser, theme)
            hasty(browser)
            mixing(browser, theme)
            browser.close()
            print(engine.name, '2,000 tracks, layout, click, drag, keyboard, back, review and undo passed')
