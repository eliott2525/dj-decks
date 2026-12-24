"""What the three scripts of this folder share: a small server for the pages, and one browser with one page."""
import contextlib, functools, http.server, threading
from pathlib import Path
from playwright.async_api import async_playwright

HERE = Path(__file__).resolve().parent
DECKS = HERE.parent.parent


class Quiet(http.server.SimpleHTTPRequestHandler):
    def log_message(self, *a): pass
    # The files change while people work on them.
    def end_headers(self): self.send_header('Cache-Control', 'no-store'); super().end_headers()


@contextlib.contextmanager
def serve(folder):
    s = http.server.ThreadingHTTPServer(('127.0.0.1', 0), functools.partial(Quiet, directory=str(folder)))
    s.daemon_threads = True
    threading.Thread(target=s.serve_forever, daemon=True).start()
    try: yield f'http://127.0.0.1:{s.server_address[1]}'
    finally: s.shutdown(); s.server_close()


def chrome():
    """The newest small Chrome that Playwright has put on this computer. Without one, Playwright looks for its own."""
    found = sorted((Path.home() / '.cache/ms-playwright').glob('chromium_headless_shell-*/chrome-headless-shell-linux64/chrome-headless-shell'))
    return str(found[-1]) if found else None


@contextlib.asynccontextmanager
async def browser():
    async with async_playwright() as p:
        b = await p.chromium.launch(executable_path=chrome(), args=['--autoplay-policy=no-user-gesture-required', '--mute-audio'])
        try: yield b
        finally: await b.close()


async def open_page(b, url, script=None, view=(1512, 860), scale=1):
    page = await b.new_page(viewport={'width': view[0], 'height': view[1]}, device_scale_factor=scale)
    page.errors = []
    page.on('pageerror', lambda e: page.errors.append(str(e)))
    page.on('console', lambda m: m.type == 'error' and 'favicon' not in (m.location or {}).get('url', '') and page.errors.append(m.text))
    if script: await page.add_init_script(path=str(script))
    await page.goto(url)
    await page.wait_for_function('window.deck?.players.length')
    return page


async def all_there(page):
    """Waits until the sound of each player is calculated. Only then does the picture stay the same."""
    await page.wait_for_function('deck.players.every((p) => p.check)', timeout=60000)


async def to_beat(page, beat, i=0):
    """Puts a paused player on a beat. A jump is 64 beats at most."""
    for _ in range(12):
        gone = await page.evaluate('([i, b]) => { const p = deck.players[i], d = b - p.view().n; if (Math.abs(d) > .01) p.press("jump", Math.sign(d) * Math.min(64, Math.max(1 / 32, Math.abs(Math.round(d * 32) / 32)))); return Math.abs(d) }', [i, beat])
        if gone <= .02: return
        await page.wait_for_timeout(120)
    raise RuntimeError(f'beat {beat} was not reached: {await page.evaluate("(i) => deck.players[i].view().n", i)}')
