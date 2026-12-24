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
  issues: ['Check the first beat.'], gridEdited: false, keyEdited: false, available: true
}))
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


def exercise(browser, theme):
    page = browser.new_page(viewport={'width': 1200, 'height': 720}, color_scheme=theme)
    page.set_default_timeout(4000)
    errors = []
    page.on('pageerror', lambda e: errors.append(str(e)))
    page.add_init_script(STUB)
    page.goto(PAGE)
    loc = page.locator
    expect(loc('#count')).to_have_text('2,000')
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
    page.mouse.move(x, y)
    page.mouse.down()
    page.mouse.move(x - box['width']/16, y, steps=4)
    page.mouse.up()
    expect(loc('#count')).to_have_text('1,999')
    row.locator('strong').dblclick()
    expect(loc('#locate')).to_have_text('0:02.000')
    loc('#next').click()
    expect(loc('#title')).to_have_text('Étude 0026')
    loc('#back').click()
    expect(row).to_have_attribute('data-id', '24')
    page.set_viewport_size({'width':960, 'height':560})
    loc('#focus').click()
    assert page.evaluate('document.documentElement.scrollWidth <= innerWidth')
    assert loc('#key').bounding_box()['y'] + loc('#key').bounding_box()['height'] <= 560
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
    loc('#focus').click()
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
            print(engine.name, '2,000 tracks, keyboard, drag, focus, back, review and undo passed')
