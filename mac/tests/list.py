"""Isolate list navigation and dragging with a large, in-memory catalog. No audio."""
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
tracks[4].grid = null
tracks[4].review = 'No beat grid'
tracks[4].issues = ['No steady beat found.']
tracks[6].title = 'Étude with a long title '.repeat(24)
tracks[6].artist = 'Artist with a long name '.repeat(24)
tracks[6].issues = ['Check the first beat.', 'The key may be wrong.']
let edits = []
window.drained = false
const response = ({op, args}) => {
  if (op === 'cancel') return null
  if (op === 'drain') {
    window.drained = tracks[2].grid.first === 2
    return null
  }
  if (op === 'list') return {tracks, playlists: [{name:'Repeats', ids:['0','1','0','2']}], folders: ['Music'], model:true, canUndo: false}
  if (op === 'wave') {
    // Drawing columns, never audio samples.
    const columns = new Uint8Array(150 * 12 * 4)
    for (let n = 0; n < columns.length; n+=4) {
      columns[n] = 24 + 180 * Math.exp(-((n/4)%75)/22)
      columns[n+1] = columns[n]/2
    }
    return {rate:150, data:btoa(String.fromCharCode(...columns))}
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
  const message = {session:request.session, number:request.number, result:response(request)}
  // A stale reply with the same sequence number must never settle our request.
  decks.receive({...message,session:0,error:'Previous page'})
  queueMicrotask(() => decks.receive(JSON.parse(JSON.stringify(message))))
}}
Object.defineProperty(window, 'webkit', {value:{messageHandlers:{library:transport}}})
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


if __name__ == '__main__':
    with sync_playwright() as pw:
        for engine, theme in [(pw.webkit, 'light'), (pw.chromium, 'dark')]:
            if len(sys.argv) > 1 and engine.name != sys.argv[1]:
                continue
            browser = engine.launch(executable_path=os.getenv("DECKS_CHROMIUM") if engine == pw.chromium else None)
            exercise(browser, theme)
            browser.close()
            print(engine.name, '2,000 tracks, layout, click, drag, keyboard, back, review and undo passed')
