"""Makes the pictures of the drawing and checks it: contrast of all text, nothing outside the window or covered, and the keys.
python look.py <folder> [width x height] [names of pictures ...]"""
import os
import sys
from pathlib import Path

from playwright.sync_api import sync_playwright

FOLDER, SIZE, NAMES = Path(sys.argv[1]), (sys.argv[2:] or ['1440x900'])[0], sys.argv[3:]
PAGE = Path(__file__).with_name('index.html').as_uri() + '?clean#'

# Each text that can be seen, against the colour behind it. What is switched off doesn't count.
CONTRAST = '''() => {
  const read = c => { const n = c.match(/[\\d.]+/g).map(Number); return [n[0], n[1], n[2], n[3] ?? 1] }
  const over = (a, b) => [0, 1, 2].map(i => a[i] * a[3] + b[i] * (1 - a[3])).concat(1)
  const light = c => { const [r, g, b] = c.map(x => (x /= 255) <= .04045 ? x / 12.92 : ((x + .055) / 1.055) ** 2.4); return .2126 * r + .7152 * g + .0722 * b }
  const bad = new Set(), walk = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT)
  while (walk.nextNode()) {
    const text = walk.currentNode.data.trim(), el = walk.currentNode.parentElement
    if (!text || el.closest('script, style, select, #scenes, :disabled, [aria-disabled=true]') || !el.checkVisibility({ opacityProperty: true })) continue
    const chain = []
    for (let up = el; up; up = up.parentElement) chain.unshift(up)
    let back = [255, 255, 255, 1], see = 1
    for (const up of chain) { const style = getComputedStyle(up); back = over(read(style.backgroundColor), back); see *= +style.opacity }
    const ink = read(getComputedStyle(el).color), front = over([ink[0], ink[1], ink[2], ink[3] * see], back)
    const [a, b] = [light(front.slice(0, 3)), light(back.slice(0, 3))].sort((x, y) => y - x), ratio = (a + .05) / (b + .05)
    if (ratio < 4.5 && !el.closest('.taken')) bad.add(`${ratio.toFixed(2)} "${text.slice(0, 30)}"`)
  }
  return [...bad]
}'''
OUTSIDE = '''() => [...document.querySelectorAll('button, .pop, .drawer, .dialog, .job, .slide, .name b, #count')].filter(el => {
  const box = el.getBoundingClientRect()
  return box.width && (box.right > innerWidth + 1 || box.left < -1 || (el.matches('.pop') && (box.bottom > innerHeight || box.top < 0)) || (el.matches('.name b') && box.width < 60))
}).map(el => el.className + ' ' + el.textContent.trim().slice(0, 30))'''

# Something else lies on a button. What is open lies on the rest on purpose, so then only its own buttons count.
COVERED = '''() => {
  const open = document.querySelector('dialog[open], .pop, .menu') ?? document
  return [...open.querySelectorAll('button, .slide, .fader, .knob')].filter(el => {
    const box = el.getBoundingClientRect(), x = box.left + box.width / 2, y = box.top + box.height / 2
    if (!box.width || getComputedStyle(el).pointerEvents === 'none') return false
    return [[box.left + 3, y], [box.right - 3, y], [x, box.top + 3], [x, box.bottom - 3]].some(at => {
      const top = document.elementFromPoint(...at)
      return top && !el.contains(top) && !top.contains(el)
    })
  }).map(el => el.getAttribute('aria-label') || el.textContent.trim().slice(0, 30))
}'''

def keys(page):
    """What a hand on the keyboard does, in the drawing itself."""
    def show(name):
        page.evaluate("n => { location.hash = ''; location.hash = n }", name)
        page.wait_for_timeout(60)
    focused = lambda: page.evaluate("document.activeElement.getAttribute('aria-label') || document.activeElement.textContent.trim()")
    value = lambda name: float(page.get_by_role('slider', name=name, exact=True).get_attribute('aria-valuenow'))

    show('mixing')
    page.get_by_role('slider', name='Low, deck A').focus()
    page.keyboard.press('End')
    assert value('Low, deck A') == 1
    page.keyboard.press('Home')
    assert value('Low, deck A') == -1 and page.locator('.chan.a .knob.on').count() == 1
    page.keyboard.press('Backspace')
    assert value('Low, deck A') == 0
    page.get_by_role('slider', name='Volume, deck B').focus()
    page.keyboard.press('ArrowUp')
    assert value('Volume, deck B') == .05

    # Each thing that opens: Enter opens it and goes in, Escape closes it and comes back.
    for name in ['Effects', 'DJ Sound Card', 'Grid']:
        button = page.get_by_role('button', name=name).first
        button.focus()
        page.keyboard.press('Enter')
        assert page.locator('.pop, .drawer').count() == 1, name
        assert page.evaluate("!!document.activeElement.closest('.pop, .drawer')"), name
        page.keyboard.press('Escape')
        assert page.locator('.pop, .drawer').count() == 0 and focused() == name, name
    page.locator('.fact.bpm').first.focus()
    page.keyboard.press('Enter')
    page.keyboard.press('ArrowRight')
    page.keyboard.press('Alt+ArrowRight')
    assert abs(value('Tempo, deck A') - .0011) < 1e-9
    page.keyboard.press('Escape')
    lock = page.locator('.fact.key').first
    lock.focus()
    page.keyboard.press('Space')
    assert lock.get_attribute('aria-pressed') == 'false'

    faster = page.get_by_role('button', name='Faster while held').first
    faster.focus()
    page.keyboard.down('Space')
    assert 'held' in faster.get_attribute('class')
    page.keyboard.up('Space')
    assert 'held' not in faster.get_attribute('class')

    show('outputSmall')
    page.locator('[data-group=hear][aria-checked=true]').focus()
    page.keyboard.press('ArrowDown')
    assert focused().startswith('Headphones mix')

    if page.evaluate("'copyChanges' in SCENES"):
        show('copyChanges')
        inside = set()
        for _ in range(14):
            page.keyboard.press('Tab')
            inside.add(page.evaluate("document.activeElement === document.body || !!document.activeElement.closest('dialog')"))
        assert inside == {True}
        page.keyboard.press('Escape')
        assert not page.evaluate("document.getElementById('sheet').open")
    print('keys: good')


with sync_playwright() as play:
    browser = play.chromium.launch(executable_path=os.environ.get('CHROME', '/usr/bin/google-chrome'))
    wide, high = map(int, SIZE.split('x'))
    page = browser.new_page(viewport={'width': wide, 'height': high}, device_scale_factor=float(os.environ.get('SCALE', 1)))
    faults = []
    page.on('pageerror', lambda error: faults.append(str(error)))
    page.goto(PAGE)
    FOLDER.mkdir(parents=True, exist_ok=True)
    for name in NAMES or page.evaluate('Object.keys(SCENES)'):
        page.evaluate('n => { location.hash = n }', name)
        page.wait_for_timeout(50)
        page.screenshot(path=FOLDER / f'{name}.png')
        for fault in page.evaluate(CONTRAST) + ['outside: ' + one for one in page.evaluate(OUTSIDE)] + ['covered: ' + one for one in page.evaluate(COVERED)]:
            print(name, fault)
    if not NAMES:
        keys(page)
    browser.close()
    for fault in faults:
        print('ERROR', fault)
    sys.exit(bool(faults))
