"""What the tests of the new window share: the real page with the pretend program behind it, in Chromium and in WebKit.

Each part has a file of its own here. Every function in it that begins with `test_` gets a fresh page, in both browsers:

    python tests/page/songs.py            all tests of the songs
    python tests/page/songs.py search     only those with "search" in their name
    BROWSERS=chromium python tests/page/songs.py

A test fails too when the page threw an error or wrote one to the console. DECKS_PICTURES is a folder for pictures: those
of `picture`, and one of each page that failed.
"""
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import threading
import time
import traceback
from playwright.sync_api import sync_playwright, expect

MAC = Path(__file__).resolve().parents[2]
PICTURES = os.getenv('DECKS_PICTURES')

# How long the page works for each picture, and what a test changes in the pretend program before the page begins.
BEGIN = """
const real = window.requestAnimationFrame.bind(window)
window.frameTimes = []
window.requestAnimationFrame = draw => real(time => {
  const start = performance.now()
  draw(time)
  window.frameTimes.push([start, performance.now() - start])
})
let program
Object.defineProperty(window, 'pretend', { get: () => program, set(value) { program = value; (%s)(value) } })
"""


STANDARD = 5000, (1440, 900), '() => {}', 'app.ready && app.state'


def opens(songs=STANDARD[0], size=STANDARD[1], before=STANDARD[2], begins=STANDARD[3]):
    """How the page of a test opens. `before` is a function in JavaScript that gets `pretend` before the page begins, and
    the test begins when `begins` is true."""
    def mark(test):
        test.opens = songs, size, before, begins
        return test
    return mark


def until(page, expression, seconds=5):
    """Waits until this is true in the page. Playwright's own way to wait needs `eval`, which the page forbids."""
    end = time.monotonic() + seconds
    while not page.evaluate(expression):
        assert time.monotonic() < end, f'After {seconds} seconds this still isn\'t true: {expression}'
        page.wait_for_timeout(10)


def asked(page, op=None):
    """What the page has asked the program for: the arguments of each `op`, or [op, arguments] of everything."""
    asks = page.evaluate('pretend.asks')
    return asks if op is None else [args for name, args in asks if name == op]


def deck(page, n):
    """The deck as the pretend program has it, and not as the page shows it."""
    return page.evaluate('n => { pretend.answers.mixState(); return pretend.desk.decks[n] }', n)


def load(page, n, song):
    page.evaluate('([n, id]) => app.load(n, id)', [n, str(song)])


def work(page, seconds=2):
    """What the pictures cost while time passes: how many there were in a second, and the mean and the slowest hundredth
    of the milliseconds that the page worked for one. Machines without a graphics card draw fewer pictures."""
    page.evaluate('() => { frameTimes.length = 0 }')
    page.wait_for_timeout(seconds * 1000)
    times = sorted(cost for _, cost in page.evaluate('frameTimes'))
    return len(times) / seconds, sum(times) / len(times), times[int(len(times) * .99)]


def aside(page, name):
    """The playlist with this name in the sidebar."""
    return page.locator('#lists .item').filter(has=page.get_by_text(name, exact=True))


def drag(page, start, end, steps=8):
    """From the middle of one element to the middle of another, or to a point."""
    def middle(what):
        if isinstance(what, tuple):
            return what
        # A row can be made again at this moment, because its cover came.
        for _ in range(100):
            if box := what.bounding_box():
                return box['x'] + box['width'] / 2, box['y'] + box['height'] / 2
            page.wait_for_timeout(10)
        raise AssertionError(f'{what} isn\'t on the page')
    page.mouse.move(*middle(start))
    page.mouse.down()
    page.mouse.move(*middle(end), steps=steps)
    page.mouse.up()


def picture(page, name):
    if PICTURES:
        page.screenshot(path=str(Path(PICTURES) / f'{Path(sys.argv[0]).stem}-{name}-{page.context.browser.browser_type.name}.png'))


def listen(page):
    errors = []
    # WebKit says this when the first rows appear while the list is measured. It measures again for the next picture.
    page.on('pageerror', lambda error: 'ResizeObserver loop' in str(error) or errors.append(str(error)))
    page.on('console', lambda said: said.type == 'error' and errors.append(said.text))
    return errors


def settle(page):
    """The WebKit of Playwright 1.56 keeps the rules for the width that a page had first, as soon as a style sheet uses
    `vh`. A style sheet that goes off and on makes it look again. Then the test waits until a picture is drawn. What a real
    Mac does is in edge_on_a_mac.sh."""
    size = page.set_viewport_size

    def resize(viewport):
        size(viewport)
        page.evaluate("""new Promise(done => {
          const [sheet] = document.styleSheets
          sheet.disabled = true
          document.body.offsetWidth
          sheet.disabled = false
          requestAnimationFrame(() => requestAnimationFrame(done))
        })""")
    page.set_viewport_size = resize


def begin(kind):
    if Path(kind.executable_path).exists() or os.getenv('CI'):
        return kind.launch()
    chrome = Path('/usr/bin/google-chrome')
    return kind.launch(executable_path=chrome) if kind.name == 'chromium' and chrome.exists() else None


def hangs(kind, test):
    """A promise in the page that never ends would hold up everything, and nobody would know which one."""
    print(f'FAILED  {kind:9}{test.__name__[5:]}\nIt still waits after 30 seconds. The tests after it did not run.', flush=True)
    os._exit(1)


def run(tests, names=sys.argv[1:]):
    chosen = [test for name, test in tests.items()
              if name.startswith('test_') and (not names or any(word in name for word in names))]
    if not chosen:
        sys.exit(f'No test has {names} in its name.')
    failed = []
    with tempfile.TemporaryDirectory() as folder, sync_playwright() as playwright:
        subprocess.run(['bash', MAC / 'tests/try.sh', folder], check=True, stdout=subprocess.DEVNULL)
        for kind in os.getenv('BROWSERS', 'chromium,webkit').split(','):
            browser = begin(getattr(playwright, kind))
            if not browser:
                print(f'NOT TRIED in {kind}: it isn\'t installed here. GitHub has it.')
                continue
            for test in chosen:
                songs, (width, height), before, begins = getattr(test, 'opens', STANDARD)
                page = browser.new_page(viewport={'width': width, 'height': height})
                page.set_default_timeout(5000)
                settle(page)
                errors, start = listen(page), time.monotonic()
                watch = threading.Timer(30, hangs, (kind, test))
                watch.start()
                try:
                    page.add_init_script(BEGIN % before)
                    page.goto((Path(folder) / 'index.html').as_uri() + f'?songs={songs}')
                    until(page, begins)
                    test(page)
                    assert not errors, errors
                    print(f'ok      {kind:9}{test.__name__[5:]}, {time.monotonic() - start:.1f} s', flush=True)
                except Exception:
                    failed.append(f'{kind} {test.__name__}')
                    print(f'FAILED  {kind:9}{test.__name__[5:]}\n{traceback.format_exc()}', flush=True)
                    if errors:
                        print('The page said:', *errors[:5], sep='\n  ', flush=True)
                    if PICTURES:
                        page.screenshot(path=str(Path(PICTURES) / f'failed-{Path(sys.argv[0]).stem}-{test.__name__}-{kind}.png'))
                watch.cancel()
                page.close()
            browser.close()
    if failed:
        sys.exit('Failed: ' + ', '.join(failed))
    print(f'Nothing failed in {len(chosen)} tests')
