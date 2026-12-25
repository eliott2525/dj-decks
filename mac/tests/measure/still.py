"""Where the time goes while the page stands still in `a_song_beside_the_mix`.
   python still.py CHECKOUT_MAC ROUNDS BESIDE   (BESIDE: how many busy processes run beside it)
For the longest pause between two pictures it says what the main thread of the page did: ran, waited for a processor, or slept.
"""
import json, multiprocessing, os, subprocess, sys, tempfile, threading, time
from pathlib import Path
from playwright.sync_api import sync_playwright

mac, rounds, beside = Path(sys.argv[1]).resolve(), int(sys.argv[2]), int(sys.argv[3])
kind = os.getenv('KIND', 'webkit')
RECORD = """
(() => {
const real = window.requestAnimationFrame.bind(window)
const rec = window.rec = { raf: [], beat: [], js: [], origin: performance.timeOrigin }
window.requestAnimationFrame = draw => real(time => {
  const start = performance.now(); draw(time); rec.raf.push([start, performance.now() - start])
})
const beat = new MessageChannel()
let last = 0
beat.port1.onmessage = () => { rec.beat.push(performance.now()); setTimeout(() => beat.port2.postMessage(0), 4) }
beat.port2.postMessage(0)
// What the page does with answers, and what the pretend program costs on the same thread.
let program
Object.defineProperty(window, 'pretend', { get: () => program, set(value) {
  program = value
  for (const [op, fn] of Object.entries(value.answers)) value.answers[op] = args => {
    const start = performance.now(), out = fn(args); rec.js.push(['program ' + op, start, performance.now() - start]); return out
  }
  setTimeout(() => {
    const receive = decks.receive
    try { decks.receive = message => { const start = performance.now(); receive(message); rec.js.push(['receive', start, performance.now() - start]) } } catch {}
  })
} })
})()
"""


def burn():
    while True:
        sum(range(100000))


def threads():
    """{(pid, tid): (name, ran, waited)} in ms, of all processes of WebKit."""
    out = {}
    if not Path('/proc').exists():
        return out
    for proc in Path('/proc').iterdir():
        if not proc.name.isdigit():
            continue
        try:
            name = (proc / 'comm').read_text().strip()
            if not any(word in name for word in ('WebKit', 'WPE', 'MiniBrowser', 'chrom', 'headless')):
                continue
            for task in (proc / 'task').iterdir():
                ran, waited, _ = (task / 'schedstat').read_text().split()
                out[int(proc.name), int(task.name)] = (name + '/' + (task / 'comm').read_text().strip(), int(ran) / 1e6, int(waited) / 1e6)
        except (OSError, ValueError):
            pass
    return out


def machine():
    if not Path('/proc').exists():
        return 1, 0, 0
    n = list(map(int, Path('/proc/stat').read_text().splitlines()[0].split()[1:9]))
    return sum(n), n[3] + n[4], n[7]


class Sampler(threading.Thread):
    def __init__(self):
        super().__init__(daemon=True)
        self.samples, self.on = [], True

    def run(self):
        while self.on:
            self.samples.append((time.time() * 1000, threads(), machine()))
            time.sleep(.015)


def until(page, expression, seconds=15):
    end = time.monotonic() + seconds
    while not page.evaluate(expression):
        assert time.monotonic() < end, expression
        page.wait_for_timeout(10)


def round_(page, url):
    page.add_init_script(RECORD)
    page.goto(url)
    until(page, 'app.ready && app.state')
    marks = {'ready': page.evaluate('performance.now()')}
    page.evaluate("app.load(0, '1')")
    page.evaluate("""async () => {
        await app.call('mixOutput', { id: 'card' })
        await app.call('mixListen', { to: 'separate' })
        await app.press(0, 'play')
        window.heard = []
        app.on('hearing', () => heard.push(app.hearing && app.hearing.time))
    }""")
    until(page, 'app.decks[0].busy')
    marks['playing'] = page.evaluate('performance.now()')
    page.evaluate('app.hear("5", 30)')
    marks['hear'] = page.evaluate('performance.now()')
    until(page, 'app.hearing?.time > 30.2')
    marks['heard'] = page.evaluate('performance.now()')
    heard = page.evaluate('heard')
    page.wait_for_timeout(500)
    return marks, heard, page.evaluate('rec')


def look(n, marks, heard, rec, samples):
    raf = [start for start, _ in rec['raf']]
    pauses = sorted(((b - a, a, b) for a, b in zip(raf, raf[1:]) if b < marks['heard'] + 500), reverse=True)
    after = [p for p, a, b in pauses if b > marks['playing']]
    print(f"SUMMARY {n}: from Hear to the first time shown {marks['heard'] - marks['hear']:.0f} ms, {len(heard)} times shown until 30.2, longest pause since Play {max(after):.0f} ms, load {os.getloadavg()[0]:.1f}")
    print(f"round {n}: marks {({k: round(v) for k, v in marks.items()})}, first heard {heard[0]:.2f}, {len(heard)} samples by 30.2"
          f" | pauses over 50 ms: {[(round(a), round(p)) for p, a, b in sorted(pauses, key=lambda x: x[1]) if p > 50][:14]}")
    for pause, a, b in pauses[:2]:
        beats = [t for t in rec['beat'] if a <= t <= b]
        gap = max((y - x for x, y in zip([a] + beats, beats + [b])), default=0)
        js = {}
        for name, start, took in rec['js']:
            if a <= start < b:
                js[name] = js.get(name, 0) + took
        own = sum(took for start, took in rec['raf'] if a <= start < b)
        line = f"  pause {pause:.0f} ms from {a:.0f}: {len(beats)} beats, longest without one {gap:.0f} ms; drawing {own:.0f} ms; {({k: round(v) for k, v in js.items() if v >= 1})}"
        first = max((s for s in samples if s[0] <= rec['origin'] + a), key=lambda s: s[0], default=None)
        last = min((s for s in samples if s[0] >= rec['origin'] + b), key=lambda s: s[0], default=None)
        if first and last:
            span = last[0] - first[0]
            rows = []
            for key, (name, ran, waited) in last[1].items():
                r0, w0 = first[1].get(key, (name, 0, 0))[1:]
                main = '*' if key[0] == key[1] else ''
                if ran - r0 + waited - w0 > 3:
                    rows.append((ran - r0 + waited - w0, f'{main}{name} ran {ran - r0:.0f} waited {waited - w0:.0f}'))
            total, idle, steal = (y - x for x, y in zip(first[2], last[2]))
            line += f"\n    {span:.0f} ms of the machine: idle {idle * 100 // max(1, total)}%, stolen {steal * 100 // max(1, total)}%. Threads: " + '; '.join(r for _, r in sorted(rows, reverse=True)[:9])
        print(line, flush=True)


for _ in range(beside):
    multiprocessing.Process(target=burn, daemon=True).start()
with tempfile.TemporaryDirectory() as folder, sync_playwright() as playwright:
    subprocess.run(['bash', mac / 'tests/try.sh', folder], check=True, stdout=subprocess.DEVNULL)
    url = (Path(folder) / 'index.html').as_uri() + '?songs=5000'
    print(f'{kind}, {os.cpu_count()} processors, {beside} busy processes beside it')
    for n in range(rounds):
        # The first two pages of a browser: the first one begins cold.
        browser = getattr(playwright, kind).launch()
        for page_number in range(2):
            sampler = Sampler()
            page = browser.new_page(viewport={'width': 1440, 'height': 900})
            if hasattr(time, 'thread_time'): sampler.start()
            marks, heard, rec = round_(page, url)
            sampler.on = False
            sampler.join()
            look(f'{n}.{"cold" if page_number == 0 else "warm"}', marks, heard, rec, sampler.samples)
            page.close()
        browser.close()
os._exit(0)
