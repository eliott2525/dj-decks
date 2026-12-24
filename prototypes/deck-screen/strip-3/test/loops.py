"""Does a loop look right? Drives the real page with the real engine, and judges the pixels of each picture (judge.js).

  python loops.py OUT GROUP...     groups: size move leave more hand two long old, or all (each one takes less than a minute)

For each state it prints one line, and puts a sheet with four photos of the screen into OUT. Exit code 1 on a failure.
`old` is the proof that the judge can fail: it looks at drawings that repeat the laps, and there it must say FAIL.
"""
import asyncio, base64, math, statistics, sys, time
from pathlib import Path
# Python would put copies with the path of this computer in them next to the scripts, and the repo is public.
sys.dont_write_bytecode = True
from common import DECKS, HERE, all_there, browser, open_page, serve, to_beat

# What is allowed, in pixels of the display. One pixel is 13 ms of music when 12 seconds are on the screen.
EDGE, TICK, WHOLE = 2, 2, 2
SAME = 3        # mean difference in brightness, of 255, between a picture and the same stretch without a loop
SHAPE = .8      # inside the zone: how alike the shapes are, 1 is the same
STRIP = {'tape': '.strip .tape canvas', 'whole': '.strip .whole canvas', 'meter': None}
HOLD = {'tape': '.hold .tape canvas', 'whole': '.hold .whole canvas', 'meter': None, 'head': .32, 'seconds': 8}


class Judge:
    """What came out of one state: the numbers for the line, and the first few faults."""

    def __init__(self, name, records, faults=(), laps=None, growing=False, note=''):
        self.name, self.rec, self.bad, self.note = name, records, {}, note
        for f in faults: self.fail('the judge itself broke', f.splitlines()[0])
        self.laps, self.land, self.edge, self.whole, self.right, self.next, self.inside, self.tick, self.real = 0, [], [], [], [], [], [], [], []
        if len(records) < 10: self.fail('too few pictures', len(records)); return
        self.pictures(); self.count(laps)
        if growing: self.grows()

    def fail(self, what, more): self.bad.setdefault(what, []).append(more)

    def pictures(self):
        for k, r in enumerate(self.rec):
            at, on = f'picture {k}, place {r["place"]:.3f}', bool(r['loop']) or r['would']
            ms = 1000 / r['scale']
            # a. one zone when there is a loop in view, and none without a loop
            most = 1 if on else 0
            if r['n'] > most: self.fail('too many amber zones', f'{at}: {r["n"]}, at {r.get("zones")} px, line {r["W"] / 2:.0f}')
            if on and r['shown'] > 2.2 * r['mm'] and r['n'] == 0: self.fail('no amber zone', at)
            if r.get('wn', 0) > most: self.fail('too many zones on the whole track', f'{at}: {r["wn"]}')
            if on and r.get('wn') == 0: self.fail('no zone on the whole track', at)
            # b. its edges are the start and the end of the loop
            for side, key in (('start', 'ef'), ('end', 'et')):
                e = r.get(key)
                if e is None: continue
                self.edge.append(e * ms)
                if e > EDGE: self.fail(f'the {side} of the zone is wrong', f'{at}: {e:.1f} px, {e * ms:.0f} ms')
            for key in ('wf', 'wt'):
                e = r.get(key)
                if e is None: continue
                self.whole.append(e * r['perWhole'])
                if e > WHOLE: self.fail('the zone on the whole track is wrong', f'{at}: {e:.1f} px')
            if not r['line']: self.fail('the white line is not in its place', at)
            # d. outside the zone, the picture is the track without a loop
            for key, words in (('right', 'what is right of the loop is not the track after it'), ('left', 'what is left of the loop is not the track before it')):
                e = r.get(key)
                if e is None: continue
                if key == 'right' and on:
                    self.right.append(e)
                    if r.get('next') is not None: self.next.append(r['next'])
                if e > SAME: self.fail(words, f'{at}: {e:.1f} of 255')
            if r.get('real') is not None: self.real.append(r['real'])
            # e. inside it too, and the ticks are those of one unbroken stretch
            if r.get('inside') is not None:
                self.inside.append(r['inside'])
                if r['inside'] < SHAPE: self.fail('inside the zone is not this stretch of the track', f'{at}: {r["inside"]:.2f}')
            for key, words in (('tick', 'the ticks'), ('meter', 'the ticks of the other player')):
                if not r.get(key): continue
                worst, lost, extra, wrong, count = r[key]
                if key == 'tick': self.tick.append(worst)
                if worst > TICK or lost or extra or wrong: self.fail(f'{words} are not one unbroken stretch', f'{at}: {worst:.1f} px, {lost} missing, {extra} too many, {wrong} in the wrong colour, of {count}')
        if self.real and max(self.real) > 3 * SAME: self.fail('the right side is not what was seen without a loop', f'{max(self.real):.1f} of 255')

    def count(self, laps):
        """c. Finds the laps in the pictures alone: the line was near the end of the zone, and is at its start again."""
        last, true, before, ends = None, 0, None, []
        for r in self.rec:
            if before and before['loop'] == r['loop'] and r['loop'] and not r['hand'] and not before['hand'] and before['place'] - r['place'] > r['loop'][1] * .5:
                true += 1
                # The edge is behind the line now, so its distance can't be measured. But it must be there.
                if r.get('pos') is None and not r['cut'] and not r.get('hides'): self.fail('after a lap the line is not at the start', f'place {r["place"]:.3f}: no start of the zone there')
            before = r
            if r.get('pos') is None or not r['loop'] or r['hand']:
                if not r['loop'] or r['hand']: last = None
                continue
            if last and last['loop'] == r['loop'] and last['pos'] - r['pos'] > r['loop'][1] * .5:
                self.laps += 1; ends.append((r['t'], r['loop'], r['tempo'], r['t'] - last['t']))
                gone = (r['t'] - last['t']) / 1000 * (1 + r['tempo'])
                # The line may be as far past the start as the track runs in one or two pictures.
                if not r['cut'] and gone < .06:
                    self.land.append(r['pos'] * 1000)
                    if r['pos'] > max(gone, .034) + EDGE / r['scale'] or r['pos'] < -EDGE / r['scale']: self.fail('after a lap the line is not at the start', f'place {r["place"]:.3f}: {r["pos"] * 1000:.0f} ms after it')
            last = r
        for (a, la, ta, ga), (b, lb, tb, gb) in zip(ends, ends[1:]):
            lap = la[1] / (1 + ta) * 1000
            # The lap ended somewhere between two pictures, `ga` and `gb` ms apart.
            if la == lb and ta == tb and abs(round((b - a) / lap) * lap - (b - a)) > max(ga, gb) + 20: self.fail('a lap has the wrong length', f'{b - a:.0f} ms, not {lap:.0f}')
        if self.laps != true: self.fail('laps seen and laps played differ', f'{self.laps} and {true}')
        if laps and self.laps < laps: self.fail('too few laps', f'{self.laps}, wanted {laps}')

    def grows(self):
        seen = [r for r in self.rec if r['would']]
        if len(seen) < 60: self.fail('too few pictures between Loop in and Loop out', len(seen)); return
        # The edges may step aside for the line, so 2 mm less is allowed. One beat is 5 mm.
        for a, b in zip(seen, seen[1:]):
            if a.get('wide') and b.get('wide') and a['shown'] and b['wide'] < a['wide'] - 2 * b['mm']: self.fail('the zone after Loop in gets smaller', f'{a["wide"]} to {b["wide"]} px at {b["place"]:.3f}')
        wide = [r['wide'] for r in seen if r.get('wide')]
        if len(wide) < 30: self.fail('too few pictures where the zone after Loop in can be measured', len(wide))
        elif wide[-1] < 2.5 * wide[0]: self.fail('the zone after Loop in does not grow', f'{wide[0]} to {wide[-1]} px')
        else: print(f'      after Loop in: {len(wide)} of {len(seen)} pictures measured, {wide[0]} to {wide[-1]} px wide')

    def line(self, was=''):
        top = lambda x, form='{:.0f}': form.format(max(x)) if x else '-'
        told = f'{statistics.median(self.next):.0f}' if self.next else '-'
        print(f'{self.name:<44}{len(self.rec):>5}{self.laps:>5}{top(self.edge):>7}{top(self.whole, "{:.2f}"):>7}{top(self.land):>6}{top(self.right, "{:.1f}"):>7}{told:>6}{f"{min(self.inside):.2f}" if self.inside else "-":>7}{top(self.tick, "{:.1f}"):>6}  {"FAIL" if self.bad else "PASS"}{was}  {self.note}', flush=True)
        for what, more in list(self.bad.items())[:6]: print(f'      {what}, {len(more)} times. First: {more[0]}')
        return not self.bad


HEAD = f'{"state":<44}{"pics":>5}{"laps":>5}{"edge":>7}{"whole":>7}{"land":>6}{"right":>7}{"next":>6}{"inside":>7}{"tick":>6}'


class Test:
    def __init__(self, page, out): self.page, self.out, self.sheets, self.good, self.notes = page, out, [], True, ''

    async def ready(self, setup=STRIP):
        await self.page.keyboard.press('Shift')
        await all_there(self.page)
        self.change = [(await self.page.evaluate('(i) => judge.where(deck.players[i])', i))['n'] for i in range(await self.page.evaluate('deck.players.length'))]
        await self.page.evaluate('(o) => judge.setup(o)', setup)

    async def key(self, *keys):
        for k in keys: await self.page.keyboard.press(k)

    async def wait(self, ms): await self.page.wait_for_timeout(ms)
    async def view(self, i=0): return await self.page.evaluate('(i) => { const v = deck.players[i].view(); return { n: v.n, place: v.place, loop: v.loop, ghost: v.ghost, playing: v.playing, tempo: v.tempo, beat: v.beatLength } }', i)
    async def until(self, beat, i=0): await self.page.wait_for_function('([i, n]) => deck.players[i].view().n >= n', arg=[i, beat], polling='raf', timeout=40000)

    async def fresh(self, before=5, i=0):
        """Every state begins the same way: paused, no loop, no slip, quantize on, some beats before the music changes."""
        await self.page.evaluate('''(i) => { const p = deck.players[i], v = p.view(); judge.on = false; judge.go()
            if (v.playing) p.press('play'); p.press('loopExit'); p.press('slip', false); p.press('quantize', true); p.press('tempo', 0); p.loopSize = 4 }''', i)
        await self.wait(250)
        await to_beat(self.page, self.change[i] - before, i)

    async def loop(self, i=0):
        """Plays, and pushes the loop knob on the beat that is four beats before the change."""
        await self.key('Space'); await self.until(self.change[i] - 4.2, i); await self.key('l')
        await self.page.wait_for_function('(i) => deck.players[i].view().loop', arg=i, polling='raf')

    async def start(self): await self.page.evaluate('judge.start()')
    async def laps(self, n, i=0): v = await self.view(i); await self.wait(n * v['loop']['length'] / (1 + v['tempo']) * 1000 + 120)

    async def end(self, name, photos=None, laps=None, i=None, **more):
        if photos is not None: await self.wait(200)
        got = await self.page.evaluate('judge.take()')
        rec = got['records'] if i is None else [r for r in got['records'] if r['i'] == i]
        note = '' if got['rows'][i or 0][0] else 'The ticks can’t be seen here'
        j = Judge(name, rec, got['faults'], laps, note=note + more.pop('note', ''), **more)
        if photos is not None: self.sheets.append((name, photos))
        self.last = j
        return j

    def say(self, j): self.good &= j.line()

    async def photo(self): return base64.b64encode(await self.page.locator('main').screenshot(type='jpeg', quality=85)).decode()
    async def still(self, words):
        await self.page.evaluate('judge.stop()'); p = await self.photo(); await self.page.evaluate('judge.go()'); return words, p

    async def photos(self, i=0):
        """Four moments of the loop. The picture is stopped at the moment itself, the sound goes on."""
        lap = (await self.view(i))['loop']['length']; w = max(.08, .04 / lap); out = []
        for words, low, high in (('start', 0, w), ('middle', .5 - w / 2, .5 + w / 2), ('just before the end', 1 - w, 1), ('just after the wrap', 0, w)):
            at = await asyncio.wait_for(self.page.evaluate('([i, a, b]) => judge.freeze(i, a, b)', [i, low, high]), 40)
            out.append((f'{words}: {at * 100:.0f}% of the loop', await self.photo())); await self.page.evaluate('judge.go()')
        return out

    async def simple(self, name, laps=3, **more):
        """Watches some laps, takes the photos, says what it saw."""
        await self.start(); await self.laps(laps); j = await self.end(name, laps=laps - 1, **more); self.say(j)
        self.sheets.append((name, await self.photos()))
        return j

    async def save(self):
        """One picture with the four photos of each state, put together by the browser."""
        for name, photos in self.sheets:
            cells = ''.join(f'<figure><img src="data:image/jpeg;base64,{p}"><figcaption>{w}</figcaption></figure>' for w, p in photos)
            await self.page.set_content(f'<style>body{{margin:0;background:#222;color:#fff;font:15px sans-serif;width:1500px}}h1{{font-size:18px;margin:8px}}main{{display:grid;grid-template-columns:1fr 1fr;gap:8px}}figure{{margin:0}}img{{width:100%;display:block}}figcaption{{padding:4px 8px}}</style><h1>{name}</h1><main>{cells}</main>')
            await self.page.screenshot(path=str(self.out / (''.join(c if c.isalnum() else '-' for c in name.lower()).strip('-') + '.png')), full_page=True)


# The states

async def size(t):
    # First the same stretch without a loop, picture by picture. Later the right side is compared with these too.
    await t.fresh(5); await t.key('Space'); await t.until(t.change[0] - 4.6)
    await t.page.evaluate('judge.realOn = true; judge.start()'); await t.until(t.change[0] + .3); await t.page.evaluate('judge.realOn = false; judge.on = false; judge.records = []')
    await t.fresh(); await t.loop(); j = await t.simple('4 beats')
    print(f'      Against {len(j.real)} real pictures of the same place without a loop: at most {max(j.real or [99]):.1f} of 255')
    if len(j.real) < 5: t.good = False; print('      FAIL: too few of them')
    await t.page.evaluate('judge.real = null')
    await t.fresh(); await t.loop(); await t.key('z', 'z'); await t.wait(200); await t.simple('halved twice while on: 1 beat', 6)
    await t.key('z', 'z'); await t.wait(200); await t.simple('halved again: 1/4 beat', 14)
    # Close up, so that such a small loop is wider than the line. Two seconds of track across.
    await zoom(t, 2); await t.simple('1/4 beat, close up', 14); await zoom(t, 12)
    await t.fresh(); await t.loop(); await t.start(); await t.laps(1); await t.key('x'); await t.wait(200); await t.laps(1.6); t.say(await t.end('doubled while on: 8 beats', laps=2)); t.sheets.append(('doubled while on: 8 beats', await t.photos()))


async def zoom(t, seconds):
    """Turns the knob until this much music is on the screen."""
    for _ in range(12):
        now = await t.page.evaluate('deck.faces[0].seen.seconds')
        if abs(now - seconds) < .01: break
        await t.page.evaluate('(s) => deck.turn(s)', -1 if now < seconds else 1)
        await t.wait(450)
    await t.page.evaluate('(s) => { judge.o.seconds = s }', seconds)


async def move(t):
    await t.fresh(9); await t.key('Space'); await t.until(t.change[0] - 8.2); await t.key('l'); await t.wait(300)
    await t.start(); await t.laps(1.3); first = (await t.view())['loop']['start']; await t.key('ArrowRight'); await t.wait(200); far = (await t.view())['loop']['start']
    await t.laps(1.2); shots = await t.photos(); await t.key('ArrowLeft'); await t.wait(200); back = (await t.view())['loop']['start']; await t.laps(1.2)
    j = await t.end('moved by a jump, forward and back', shots, laps=5); beat = (await t.view())['beat']
    if abs(far - first - 4 * beat) > .001 or abs(back - first) > .001: j.fail('the loop did not move by 4 beats and back', f'{first:.3f} {far:.3f} {back:.3f}')
    t.say(j)
    await t.fresh(); await t.key('Shift+Equal', 'Shift+Equal', 'Shift+Equal', 'Shift+Equal', 'Shift+Equal', 'Shift+Equal'); await t.wait(200); await t.loop()
    j = await t.simple('tempo +6%', 3); print(f'      The tempo was {(await t.view())["tempo"] * 100:.1f}%')


async def leave(t):
    for slip in (False, True):
        await t.fresh(); await t.key(*(['s'] if slip else [])); await t.loop(); await t.wait(100); await t.start(); await t.laps(2.45)
        shots = [await t.still('in the loop')]; await t.wait(250)
        pressed = await t.page.evaluate('performance.now()'); await t.key('l')
        await t.page.wait_for_function('!deck.players[0].view().loop', polling='raf'); shots.append(await t.still('just after leaving')); await t.wait(500); shots.append(await t.still('half a second later')); await t.wait(1200); shots.append(await t.still('later'))
        j = await t.end('slip on, then left' if slip else 'just after leaving', shots, laps=2)
        cut = next(k for k, r in enumerate(j.rec) if not r['loop'] and r['t'] > pressed); a, b = j.rec[cut - 1], j.rec[cut]
        dt = (b['t'] - a['t']) / 1000
        late = sum(r['n'] > 0 or r.get('wn', 0) > 0 for r in j.rec[cut:]); j.note += f'The zone was gone {b["t"] - pressed:.0f} ms after the press. Pictures with a zone after that: {late}'
        # Without slip the track runs on from where it was. With slip it is where it would have been.
        want = (a['ghost'] if slip else a['place']) + dt; off = abs(b['place'] - want)
        if off > .03: j.fail('after leaving, the line is not where the track would be', f'{b["place"]:.3f}, not {want:.3f}')
        if a.get('white') and b.get('white'):
            seen, moved = b['white'] - a['white'], want - a['place']
            if abs(seen - moved) > 2.5 * b['perWhole']: j.fail('the line on the whole track went to another place', f'{seen:.2f} s, not {moved:.2f} s')
            if slip: j.note += f'. The line went {moved:.2f} s on, {off * 1000:.0f} ms from where the track would be. On the whole track it went {seen:.2f} s'
        t.say(j)
    for quant in (True, False):
        await t.fresh(6); await t.key(*([] if quant else ['q'])); await t.key('Space'); await t.until(t.change[0] - 4.1); await t.start(); await t.key('i')
        shots = []
        for k, at in enumerate((-3.3, -1.7, .4)): await t.until(t.change[0] + at); shots.append(await t.still(f'{at + 4.1:.1f} beats after Loop in'))
        await t.until(t.change[0] + 1.3); await t.key('o'); await t.wait(300); shots.append(await t.still('after Loop out')); v = await t.view(); await t.laps(1.6)
        name = 'Loop in, then Loop out by hand' + ('' if quant else ', no quantize'); j = await t.end(name, shots, laps=1, growing=True)
        beats = v['loop']['length'] / v['beat']; j.note += f'The loop has {beats:.3f} beats'
        if quant and abs(beats - round(beats)) > .001: j.fail('the loop is not whole beats', beats)
        t.say(j)


async def more(t):
    await t.fresh(); await t.loop()
    for key, name in (('b', 'while Browse is open'), ('f', 'while Search is open')): await t.key(key); await t.wait(500); await t.simple(name, 3)
    await t.key('w'); await t.wait(400)
    await t.start(); await t.wait(700); await t.key('Space'); await t.page.wait_for_function('!deck.players[0].view().playing', polling='raf'); await t.wait(150)
    a = (await t.view())['place']; shots = [await t.still('paused')]; await t.wait(600); shots.append(await t.still('0.6 seconds later')); b = (await t.view())['place']
    await t.key('Space'); await t.wait(400); shots.append(await t.still('playing again')); await t.laps(1.3); shots.append(await t.still('one lap later'))
    j = await t.end('paused in the loop, then on', shots, laps=1)
    if abs(a - b) > .001: j.fail('the picture moved while paused', f'{a:.4f} to {b:.4f}')
    t.say(j)


async def hand(t):
    await t.fresh(); await t.loop(); await t.wait(700)
    await t.page.locator('.jog').scroll_into_view_if_needed()
    box = await t.page.locator('.jog').bounding_box(); x, y, r = box['x'] + box['width'] / 2, box['y'] + box['height'] / 2, box['width'] * .2
    async def turn(a, b, ms):
        for k in range(1, ms // 16 + 1):
            at = (a + (b - a) * k * 16 / ms) * 2 * math.pi; await t.page.mouse.move(x + r * math.cos(at), y + r * math.sin(at)); await t.wait(12)
    await t.start(); await t.page.mouse.move(x + r, y); await t.page.mouse.down(); await t.wait(100)
    n = (await t.view())['n']; to = lambda beat: (t.change[0] + beat - n) * .441 / 1.8
    # Past the end of the loop, back to before its start, and into it again.
    await turn(0, to(1), 900); shots = [await t.still('held after the end')]; await turn(to(1), to(-5), 1400); shots.append(await t.still('held before the start')); await turn(to(-5), to(-2), 700); shots.append(await t.still('held inside'))
    await t.page.mouse.up(); await t.wait(100); await t.laps(1.8); shots.append(await t.still('after the hand')); j = await t.end('a hand on the wheel', shots, laps=1)
    held = [r['place'] for r in j.rec if r['hand']]; lo, ln = next(r['loop'] for r in j.rec if r['loop'])
    j.note += f'The hand went from {min(held) - lo:.2f} to {max(held) - lo:.2f} s, the loop is {ln:.2f} s' if held else ''
    if not held or min(held) > lo or max(held) < lo + ln: j.fail('the hand did not leave the loop on both sides', len(held))
    t.say(j)


async def two(t):
    await t.fresh(5, 0); await t.fresh(5, 1); await t.loop(0); await t.key('Tab'); await t.loop(1)
    # One beat: if its laps were drawn on the other player, all ticks would be red, or none.
    await t.key('z', 'z'); await t.wait(250); await t.start(); await t.laps(3.2, 0); got = await t.page.evaluate('judge.take()'); shots = await t.photos(0)
    for i, name in enumerate(('two players, player 1: 4 beats', 'two players, player 2: 1 beat')):
        rec = [r for r in got['records'] if r['i'] == i]; j = Judge(name, rec, got['faults'], 2)
        meter = [r['meter'] for r in rec if r.get('meter')]; j.note = f'Beats of the other player: {len(meter)} pictures, at most {max((m[0] for m in meter), default=99):.1f} px off'
        if len(meter) < 60 or not got['rows'][i][1]: j.fail('the beats of the other player can’t be seen', got['rows'][i])
        t.say(j)
    t.sheets.append(('two players in loops', shots))


async def long(t):
    await t.fresh(33); await t.key('x', 'x', 'x'); await t.key('Space'); await t.until(t.change[0] - 32.2); await t.key('l'); await t.wait(300)
    await t.start(); await t.laps(1.1); shots = await t.photos(); t.say(await t.end('32 beats', shots, laps=2))


GROUPS = {f.__name__: f for f in (size, move, leave, more, hand, two, long)}


async def old(b, url, out):
    """The judge on the drawing of the first round, which repeats the laps: it must say FAIL. And on one that doesn't: PASS."""
    good = True
    async def look(page, name, setup, beats, want):
        t = Test(page, out); await t.ready(setup); await t.fresh(); await t.key('Space'); await t.until(t.change[0] - 4.2)
        await page.evaluate('(n) => deck.players[0].press("loopBeats", n)', beats); await t.wait(300); await t.start(); await t.laps(2.2 if beats > 1 else 6); j = await t.end(name, laps=1); shots = await t.photos()
        right = j.line(f', and it must {"PASS" if want else "FAIL"}') == want; t.sheets.append((name, shots)); await t.save(); return right
    for beats in (4, 1):
        page = await open_page(b, f'{url}/hold/?panel=9&scale=large', HERE / 'judge.js'); good &= await look(page, f'first round, hold, {beats} beats', HOLD, beats, False); await page.close()
    # The same drawing in the place of the new one: only the order of the laps is different between these two.
    for real in (False, True):
        page = await open_page(b, f'{url}/strip-3/?panel=9&scale=large', HERE / 'judge.js')
        await page.evaluate('''async (real) => { const { Tape } = await import('/core/wave.js'), face = deck.faces[0], draw = face.frame.bind(face), tape = new Tape(document.querySelector('.strip .tape canvas'), { head: .5, seconds: 12, flag: 0, real })
            face.frame = (v, t) => { draw(v, t); tape.draw(deck.players[0], v) } }''', real)
        good &= await look(page, f'Tape of core, {"one stretch of track" if real else "laps one after the other"}', STRIP, 4, real); await page.close()
    return good


async def main():
    if len(sys.argv) < 3: sys.exit(__doc__)
    out = Path(sys.argv[1]); out.mkdir(parents=True, exist_ok=True); names = [*GROUPS, 'old'] if sys.argv[2] == 'all' else sys.argv[2:]; good = True
    print('edge, land: ms of music. whole: seconds on the whole track. right: difference to the track without a loop, next: the same if the next lap stood there. inside: 1 is the same shape. tick: pixels\n' + HEAD)
    with serve(DECKS) as url:
        async with browser() as b:
            for name in names:
                began = time.time()
                if name == 'old': good &= await old(b, url, out)
                else:
                    page = await open_page(b, f'{url}/strip-3/?panel=9&scale=large{"&two" if name == "two" else ""}', HERE / 'judge.js'); t = Test(page, out)
                    await t.ready({**STRIP, 'meter': '.strip .meter canvas'} if name == 'two' else STRIP); await GROUPS[name](t); good &= t.good
                    if page.errors: good = False; print('      Errors of the page:', page.errors[:3])
                    await t.save(); await page.close()
                print(f'      {name}: {time.time() - began:.0f} seconds')
    print('ALL AS IT MUST BE' if good else 'NOT RIGHT'); sys.exit(0 if good else 1)

if __name__ == '__main__': asyncio.run(main())
