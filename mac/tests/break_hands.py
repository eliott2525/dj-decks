"""Breaks the new window as an impatient DJ in the dark would: fast hands, slow answers, awkward songs, and quitting.

    python tests/break_hands.py                          a normal run, under a minute
    python tests/break_hands.py --ref origin/t3/mac-decks    the window of another branch
    python tests/break_hands.py --only robot --seeds 7 --steps 200 --shrink

It finds every control by its role and its name, never by its place. break_hands.js looks at the page, and this file is the
hand. The pretend program answers in most attacks. With a built program, `real` attacks use that one over pipes.
Each attack with a fault runs once more on a calmer computer. `again` says whether it came back.
"""
import argparse
import asyncio
from collections import Counter
from contextlib import suppress
from contextvars import ContextVar
import json
import os
from pathlib import Path
import random
import re
import shutil
import struct
import subprocess
import sys
import tempfile
import time
from urllib.parse import urlencode
from playwright.async_api import async_playwright, Error

HERE = Path(__file__).resolve().parent
PIPE = """
const port = {postMessage: raw => window.postToLibrary(raw)}
Object.defineProperty(window, 'webkit', {value: {messageHandlers: {library: port, choose: port, exportTo: port}}})
"""
# What changes something in the program. The window may send it only when a hand asked for it.
CHANGES = re.compile(r'^(mixPress|mixTurn|mixLoad|mixOutput|mixListen|mixHear|playlist\w+|edit|undo|choose|resume|exportStart|exportTo|audio)$')
SIZES = [(1180, 680), (1180, 760), (1440, 900), (2560, 1440)]
SCREENS = ['One deck', 'Two decks', 'Library']
ADD = '^add music|^choose|^add a folder'
# A playlist can be a link or a button.
LIST = 'button|link'
# What opens a sheet or a menu, by its name.
SHEETS = ['^sound output', '^echo,', '^copy to a stick', '^tempo of deck a', '^grid, deck a$', '^order:', '^add .* to a playlist$', '^more for ']
# The attack that runs now, so that each fault knows which one to try again.
ATTACK = ContextVar('attack', default='')


class Report:
    def __init__(self):
        self.faults, self.numbers, self.missing, self.held, self.late = {}, [], {}, Counter(), []

    def fault(self, attack, kind, what, part, way):
        # Many controls under one message, and many words that press the same keys, are one fault.
        same = {'under a message': 'a message', 'typed words': 'a word'}.get(kind)
        key = (kind, part, same or re.sub(r'\d[\d.,]*', '#', re.sub('“[^”]*”|"[^"]*"' if kind != 'covered' else '“[^”]*”', '“…”', what)))
        one = self.faults.setdefault(key, {'kind': kind, 'part': part, 'what': what, 'way': way, 'attack': attack, 'plan': ATTACK.get(), 'times': 0, 'again': None, 'also': {}})
        one['times'] += 1
        if same and what != one['what']:
            one['also'][what] = True
        return key


class Window:
    """One page with the harness inside, and the hand that uses it."""

    def __init__(self, run, name, folder='plain'):
        self.run, self.name, self.folder, self.log, self.slow, self.child = run, name, folder, [], 0, None

    async def open(self, size=(1180, 760), scale=1, slow=0, root=None, **query):
        self.slow, self.root = slow, root
        self.context = await self.run.browser.new_context(viewport={'width': size[0], 'height': size[1]}, device_scale_factor=scale)
        self.page = await self.context.new_page()
        self.page.set_default_timeout(8000)
        self.console, self.confirmed, self.stages = [], None, []
        self.page.on('pageerror', lambda error: self.console.append(str(error)))
        if root:
            self.child = await asyncio.create_subprocess_exec(str(self.run.program), '--test-fixture', str(root), stdin=asyncio.subprocess.PIPE,
                                                              stdout=asyncio.subprocess.PIPE, limit=32 << 20)
            await self.page.expose_function('postToLibrary', self.send)
            self.receiver = asyncio.create_task(self.receive())
        self.mouse, self.keys = self.page.mouse, self.page.keyboard
        address = (self.run.folder(self.folder, bool(root)) / 'index.html').as_uri()
        await self.page.goto(address + '?' + urlencode(query))
        if slow:
            await self.js(f'pretend.slow = {slow}')
        # The page forbids `eval`, which Playwright's own way to wait needs.
        if not await self.until('app.ready && app.state && document.querySelector("[role=listbox]")', 25000):
            self.fault('stopped', 'the window isn’t ready after 25 s', 'Shared', self.name)
        return self

    async def send(self, message):
        if self.child.returncode is None:
            with suppress(ConnectionError):
                self.child.stdin.write((message + '\n').encode())
                await self.child.stdin.drain()

    async def receive(self):
        while line := await self.child.stdout.readline():
            reply = json.loads(line)
            if isinstance(reply.get('result'), dict) and 'playlists' in reply['result']:
                self.confirmed = reply['result']
            if 'progress' in reply:
                self.stages.append(reply['progress'])
            with suppress(Error):
                await self.page.evaluate('message => window.decks?.receive(message)', reply)

    async def close(self):
        if self.child and self.child.returncode is None:
            self.child.kill()
            await self.child.wait()
        with suppress(Error):
            await self.context.close()

    def js(self, code, arg=None):
        return self.page.evaluate(code, arg)

    def fault(self, kind, what, part='Shared', way=None):
        key = self.run.report.fault(self.name, kind, what, part, way or '; '.join(self.log[-6:]))
        self.run.seen.add((self.name.split(' again')[0], key))
        return key

    def held(self, what):
        self.run.report.held[what] += 1

    def lacks(self, what, part):
        self.run.report.missing.setdefault(what, part)

    async def find(self, role, name, regex=False):
        return await self.js('([role, name, regex]) => hands.find(role, name, regex)', [role, name, regex])

    async def press(self, role, name, regex=False, count=1):
        """Presses with the mouse. None when it isn't there, or something lies over it."""
        at = await self.find(role, name, regex)
        if not at or at['off'] or at['covered'] or at['share'] < .3:
            return None
        await self.mouse.click(at['x'], at['y'], click_count=count)
        return at

    async def settle(self, most=300, way=None):
        """Everything that must always be true, at once or after the time that the program needs."""
        limit = most + (2 * self.slow + 100 if self.slow else 0)
        found = await self.js('most => hands.settle(most)', limit)
        same = lambda one: (one['kind'], re.split(' stands at | says | has no value|, and the program', one['what'])[0])
        if any(one['kind'] in ['wrong knob', 'wrong list'] for one in found['faults']):
            # What comes late on a slow computer is another thing than what never comes.
            await asyncio.sleep(2)
            still = {same(one) for one in (await self.js('most => hands.settle(most)', limit))['faults']}
            for one in found['faults']:
                if one['kind'] in ['wrong knob', 'wrong list'] and same(one) not in still:
                    one['late'] = True
                    self.run.report.numbers.append(f'late, and right 2 s later: {one["what"]}, {self.name}')
        for one in found['faults']:
            if not one.get('late'):
                self.fault(one['kind'], one['what'], one['part'], way)
        await self.errors(way)
        self.held('looks at the whole window')
        return found

    async def errors(self, way=None):
        for words in await self.js('hands.errors.splice(0)'):
            self.fault('error', words[:300], 'Shared', way)
        for words in self.console:
            if 'ResizeObserver loop' not in words:
                self.fault('error', words[:300], 'Shared', way)
        self.console.clear()

    async def mark(self):
        return await self.js('hands.sent.length')

    async def sent(self, since=0, op=None, **args):
        all = await self.js('since => hands.sent.slice(since)', since)
        return [one for one in all if (not op or one['op'] == op) and all_in(args, one['args'])]

    async def until(self, code, most=3000, arg=None):
        start = time.monotonic()
        while time.monotonic() - start < most / 1000:
            if value := await self.js(code, arg):
                return value
            await asyncio.sleep(.02)
        return None

    async def counted(self, since, op, want, most=400, **args):
        """How many of these messages left, when that many have come or time is up, and a moment later for doubles."""
        for _ in range(max(1, most // 25)):
            if len(await self.sent(since, op, **args)) >= want:
                break
            await asyncio.sleep(.025)
        await asyncio.sleep(.06)
        return len(await self.sent(since, op, **args))

    async def rows(self, least=0):
        """The rows that a hand can take. With `least`, it waits until there are that many, as an eye does."""
        await self.until('least => hands.rows().filter(row => row.free).length >= least', 2500 + 2 * self.slow, least)
        return await self.js('hands.rows().filter(row => row.free)')

    async def own(self):
        """The playlists of the owner, as the program has them."""
        return (await self.js('hands.truth()'))['playlists']

    async def open_list(self, name):
        return await self.press(LIST, called(name), True)

    async def carry(self, row, to, steps=5):
        await self.mouse.move(row['x'], row['y'])
        await self.mouse.down()
        await self.mouse.move(row['x'] + 9, row['y'] + 4, steps=2)
        await self.mouse.move(to['x'], to['y'], steps=steps)
        await self.mouse.up()

    async def loaded(self, deck, row, most=4000):
        """Whether this deck has the song of this row now, for the program."""
        return await self.until('([deck, text]) => { const on = hands.truth().decks[deck]; return on && text.includes(on.title) }', most, [deck, row['text']])

    async def put(self, deck, n=0):
        """A song on a deck, the shortest way: with the hand when that works, and else with the message."""
        rows = await self.rows(n + 1)
        row, place = rows[n], await self.js('deck => hands.deckPlace(deck)', deck)
        if place:
            await self.carry(row, place)
            if await self.loaded(deck, row, 1500 + 3 * self.slow):
                return row
        await self.js('([deck, id]) => app.load(deck, id)', [deck, (await self.js('text => hands.idsOf(text)', row['text']))[0]])
        await self.loaded(deck, row)
        return row


def called(name):
    """A playlist in the sidebar, by its whole name. The number of its songs can stand behind it."""
    return '^' + re.escape(re.sub(r'\s+', ' ', name).strip()) + r'\s*([\d.,\s]+( songs?)?)?$'


def all_in(want, args):
    return all((args or {}).get(key) == value for key, value in want.items())


# ---------- 1. the robot ----------

class Robot:
    """Presses, drags, types, scrolls and resizes. The same seed does the same again."""

    WORDS = ['late', 'éTU', ' ', 'zzzz', 'a b', '<b>', 'var', '’', 'W' * 80, 'light  late', '0', '🎧']
    KEYS = [' ', 'ArrowDown', 'ArrowUp', 'Shift+ArrowDown', 'Shift+ArrowLeft', 'Shift+ArrowRight', 'Enter', 'Escape', 'Tab', 'Home', 'End', 'PageDown', 'ArrowLeft', 'ArrowRight', 'Shift+Tab', 'Control+z', 'Backspace', 'a', '2']

    def __init__(self, window, seed, steps):
        self.w, self.r, self.steps, self.done, self.asked = window, random.Random(seed), steps, [], []
        self.where = f'seed {seed}'

    def allow(self, *ops, deck=None, ids=None, key=None):
        self.asked.append([None, set(ops), deck, ids, key])

    async def pick(self):
        """One action with everything that it needs, so that a list of them can be repeated."""
        r, w = self.r, self.w
        what = r.choices(['press', 'play', 'cue', 'slide', 'load', 'carry', 'type', 'key', 'wheel', 'size', 'rest', 'drop'],
                         [22, 14, 8, 14, 12, 12, 8, 14, 8, 4, 2, 3])[0]
        controls = await w.js('hands.controls()')
        named = lambda role, test: [one['name'] for one in controls if one['role'] == role and re.search(test, one['name'], re.I) and not one['off']]
        if what == 'press':
            all = [one for one in controls if one['role'] not in ['slider', 'listbox', 'option', 'searchbox', 'textbox', 'row'] and one['name'] and not one['off']]
            # The buttons of all songs together count as one.
            inside = [one for one in all if one['row']]
            all = [one for one in all if not one['row']] + (r.sample(inside, 1) if inside else [])
            if all:
                one = r.choice(all)
                return ['press', one['role'], one['name'], r.choice([1, 1, 1, 2, 3])]
        if what in ['play', 'cue']:
            if all := named('button', r'^(play|pause), deck' if what == 'play' else r'^cue, deck'):
                return [what, r.choice(all), r.choice([1, 1, 2, 5]), r.choice([0, 30, 120])]
        if what == 'slide':
            if all := named('slider', '.'):
                return ['slide', r.choice(all), [round(r.random(), 3) for _ in range(r.randint(1, 5))]]
        if what in ['load', 'carry', 'drop']:
            rows = await w.rows()
            if rows:
                own = [one['name'] for one in await w.own()]
                to = r.choice(['deck A', 'deck B'] * 3 + own[:6]) if what == 'carry' else r.choice(['Escape', 'outside'])
                return [what, r.randrange(len(rows)), to]
        if what == 'type':
            return ['type', r.choice(self.WORDS), r.random() < .5]
        if what == 'key':
            return ['key', r.choice(self.KEYS), r.choice([1, 1, 2, 6])]
        if what == 'wheel':
            return ['wheel', r.choice([-90000, -700, -60, 60, 700, 4000, 400000])]
        if what == 'size':
            return ['size', *r.choice([(1180, 680), (1180, 760), (1440, 900), (r.randint(1180, 1900), r.randint(680, 1200))])]
        return ['rest', 400]

    async def do(self, step):
        """Does it, and says which messages must leave: {(op, deck, press): how many}."""
        w, (what, *more) = self.w, step
        must = Counter()
        # A name that is being typed is saved when the hand goes elsewhere.
        if await w.js('hands.naming()'):
            self.allow('playlistMake', 'playlistName')
        deck_of = lambda name: {'a': 0, 'b': 1}.get((re.search(r'deck ([ab])\b', name, re.I) or ' ' * 2)[1].lower())
        if what == 'press':
            role, name, count = more
            for _ in range(count):
                if not await w.press(role, name):
                    break
            # A button with a deck in its name works on that deck alone. A button of a screen or a playlist changes nothing.
            if name not in SCREENS and not (role in LIST and any(re.search(called(one['name']), name) for one in [*await w.own(), {'name': 'All music'}])):
                self.allow('any', deck=deck_of(name))
        elif what in ['play', 'cue']:
            name, count, wait = more
            deck = deck_of(name)
            for _ in range(count):
                at = await w.find('button', name)
                if not at or at['off'] or at['covered'] or at['share'] < .3:
                    # Its name can say Pause now.
                    at = await w.find('button', rf'^(play|pause), deck {"AB"[deck]}$' if what == 'play' else name, what == 'play')
                    if not at or at['off'] or at['covered'] or at['share'] < .3:
                        break
                await w.mouse.move(at['x'], at['y'])
                await w.mouse.down()
                if wait:
                    await asyncio.sleep(wait / 1000)
                await w.mouse.up()
                must.update([('mixPress', deck, 'play')] if what == 'play' else [('mixPress', deck, 'cueDown'), ('mixPress', deck, 'cueUp')])
            self.allow('mixPress', deck=deck)
        elif what == 'slide':
            name, places = more
            at = await w.find('slider', name)
            if at and not at['off'] and not at['covered'] and at['share'] > .9:
                self.allow('mixTurn', 'mixPress', deck=deck_of(name))
                await w.mouse.move(at['x'], at['y'])
                await w.mouse.down()
                for place in places:
                    # Up and down or left and right: one of both moves it. Further out than the window is allowed.
                    await w.mouse.move(at['left'] + at['w'] * (1.6 * place - .3), at['top'] + at['h'] * (1.6 * place - .3), steps=2)
                await w.mouse.up()
        elif what in ['load', 'carry', 'drop']:
            rows = await w.rows()
            if not rows:
                return must
            row = rows[more[0] % len(rows)]
            ids = await w.js('text => hands.idsOf(text)', row['text'])
            # A name without a title fits every song, and several songs can be in the hand together.
            if len(ids) > 3 or await w.js("hands.rows().filter(row => row.picked).length > 1"):
                ids = None
            if what == 'load':
                self.allow('mixLoad', ids=ids)
                await w.mouse.dblclick(row['x'], row['y'])
                if ids and await w.find('button', '^play, deck', True):
                    must['load'] = 1
                else:
                    must['unsure'] = 1
            elif what == 'drop':
                await w.mouse.move(row['x'], row['y'])
                await w.mouse.down()
                await w.mouse.move(row['x'] + 30, row['y'] + 12, steps=3)
                if more[1] == 'Escape':
                    await w.keys.press('Escape')
                else:
                    await w.mouse.move(-20, 300)
                await w.mouse.up()
            else:
                to, deck = more[1], deck_of(more[1])
                if deck is not None and not to.startswith('deck'):
                    deck = None
                place = await w.js('deck => hands.deckPlace(deck)', deck) if deck is not None else await w.find(LIST, called(to), True)
                if place and place.get('share', 1) > .3:
                    key = None if deck is not None else next((one['key'] for one in await w.own() if one['name'] == to), None)
                    self.allow('mixLoad' if deck is not None else 'playlistAdd', deck=deck, ids=ids, key=key)
                    await w.carry(row, place)
                    must['load' if deck is not None else 'playlistAdd'] = 1 if ids else 0
                    must['unsure'] = 0 if ids else 1
        elif what == 'type':
            words, clear = more
            if at := await w.find('searchbox', '^search', True):
                if not at['covered'] and at['share'] > .5:
                    await w.mouse.click(at['x'], at['y'])
                    if clear:
                        await w.keys.press('Control+a')
                        await w.keys.press('Backspace')
                    await w.keys.type(words)
        elif what == 'key':
            key, count = more
            writes = await w.js("document.activeElement?.matches('input, textarea') ?? false")
            if not writes or key in ['Enter', 'Control+z']:
                self.allow('any')
            for _ in range(count):
                await w.keys.press(key)
        elif what == 'wheel':
            if at := await w.find('listbox', 'Songs'):
                await w.mouse.move(at['x'], at['y'])
                await w.mouse.wheel(0, more[0])
        elif what == 'size':
            await w.page.set_viewport_size({'width': more[0], 'height': more[1]})
        elif what == 'rest':
            await asyncio.sleep(more[0] / 1000)
        return must

    def explained(self, one):
        for until, ops, deck, ids, key in self.asked:
            args = one['args'] or {}
            if one['at'] > until or not ('any' in ops or one['op'] in ops):
                continue
            if deck is not None and args.get('deck') not in [deck, None]:
                continue
            if ids is not None and one['op'] in ['mixLoad'] and args.get('id') not in ids:
                continue
            if one['op'] == 'playlistAdd' and ids is not None and (args.get('id') != key or not set(args.get('ids', [])) <= set(ids)):
                continue
            return True
        return False

    async def play(self, plan=None):
        w = self.w
        steps = iter(plan) if plan is not None else None
        for n in range(len(plan) if plan is not None else self.steps):
            since, words = await w.mark(), await w.js('hands.message()')
            must, burst = Counter(), []
            for _ in range(1 if plan is not None else self.r.choice([1, 1, 1, 2, 4])):
                step = next(steps, None) if steps else await self.pick()
                if step is None:
                    break
                await w.js('n => { hands.step = n }', len(self.done))
                self.done.append(step)
                burst.append(step)
                w.log.append(' '.join(str(part) for part in step))
                must += await self.do(step)
                # What this step may cause can still leave for some time after its end.
                ended = await w.js('performance.now()')
                for one in self.asked:
                    one[0] = one[0] or ended + 2500 + 5 * w.slow
            way = f'{self.where}, step {len(self.done)}: ' + '; '.join(w.log[-5:])
            loads, adds, unsure = must.pop('load', 0), must.pop('playlistAdd', 0), must.pop('unsure', 0)
            loose = any(step[0] in ['press', 'key'] for step in burst)
            for (op, deck, press), count in must.items():
                got = await w.counted(since, op, count, deck=deck, press=press)
                if got < count:
                    w.fault('lost press', f'{press} on deck {"AB"[deck]}: {count} presses, {got} messages', 'Decks', way)
                elif got > count and not loose:
                    w.fault('doubled press', f'{press} on deck {"AB"[deck]}: {count} presses, {got} messages', 'Decks', way)
                w.held(f'presses that reached the program') if got == count else None
            for wants, op, part in [(loads, 'mixLoad', 'Songs'), (adds, 'playlistAdd', 'Window')]:
                if wants:
                    got = await w.counted(since, op, wants, 500 + 4 * w.slow)
                    if got < wants and (got := await w.counted(since, op, wants, 2000)) == wants:
                        w.run.report.numbers.append(f'late, and right 2 s later: {op} for a song that was carried or double-clicked, {self.where}')
                    if got < wants and await w.js('hands.message()') == words and not loose:
                        w.fault('lost press', f'{op}: {wants} songs carried or double-clicked, {got} messages and no word about it', part, way)
                    # A song with a name that several have was loaded too, and nobody counted it.
                    elif got > wants + unsure and not loose:
                        w.fault('doubled press', f'{op}: {wants} songs carried or double-clicked, {got} messages', part, way)
            for one in await w.sent(since):
                if CHANGES.match(one['op']) and not self.explained(one):
                    w.fault('nobody asked', f"{one['op']} {json.dumps(one['args'])[:120]} after {burst[-1][0]}", 'Shared', way)
            await w.settle(way=way)
        w.run.report.held['robot actions'] += len(self.done)


async def robot(run, seed, steps, plan=None, slow=0, name=None, **query):
    w = Window(run, name or f'robot {seed}' + (f' slow {slow}' if slow else ''))
    bot = Robot(w, seed, steps)
    try:
        await w.open(size=random.Random(seed).choice(SIZES[:3]), slow=slow, songs=random.Random(seed).choice([40, 700, 5000]),
                     **({'awkward': 1} if seed % 3 == 0 else {}), **query)
        await bot.play(plan)
        if run.options.say:
            print(f'{w.name}:', '; '.join(w.log))
    except Error as error:
        w.fault('stopped', f'the robot couldn’t go on: {str(error)[:160]}', 'Shared', f'{bot.where}, step {len(bot.done)}: ' + '; '.join(w.log[-4:]))
    finally:
        await w.close()
    return bot


# ---------- 2. slow answers, and answers that fail ----------

async def slow(run, wait):
    w = await Window(run, f'answers after {wait} ms').open(size=(1440, 900), slow=wait, songs=600)
    patient = 6 * wait + 1500
    try:
        rows = await w.rows(5)
        if not rows:
            return w.fault('wrong list', f'no song that a hand can take {(2500 + 2 * wait) / 1000:.1f} s after the start', 'Songs')
        # A double click while pictures of the covers arrive, on one song after the other.
        for n in range(1, 5 if wait < 1000 else 2):
            # The first song makes the empty decks grow, so the hand aims again.
            rows = await w.rows(5) or rows
            n %= len(rows)
            row, since = rows[n], await w.mark()
            w.log.append(f'double-click the song in row {n + 1}')
            await w.mouse.dblclick(row['x'], row['y'])
            got = await w.counted(since, 'mixLoad', 1, patient if wait > 1000 else 600)
            ids = await w.js('text => hands.idsOf(text)', row['text'])
            if got != 1:
                w.fault('lost press' if not got else 'doubled press', f'a double-click on a song sent {got} messages to load it, with answers after {wait} ms', 'Songs')
            elif (await w.sent(since, 'mixLoad'))[0]['args']['id'] not in ids:
                w.fault('wrong song', 'a double-click loaded another song than the one under the hand', 'Songs')
            else:
                w.held('double-clicks that loaded the song under the hand')
        last = await w.sent(0, 'mixLoad')
        if last and not await w.loaded(last[-1]['args']['deck'], rows[n], patient):
            w.fault('wrong song', f'the last song that was double-clicked isn’t on the deck {patient} ms later', 'Songs')
        if not await w.js('hands.truth().decks[0]'):
            await w.put(0, n)
        await w.until('!app.loading[0] && !app.loading[1]', patient)
        await w.settle()
        # Play five times, faster than any answer. Then it must play.
        for role, count, presses in [('play', 5, ['play']), ('cue', 3, ['cueDown', 'cueUp'])]:
            at, since = await w.find('button', rf'^(play|pause), deck a$' if role == 'play' else '^cue, deck a$', True), await w.mark()
            w.log.append(f'{role} {count} times')
            for _ in range(count):
                await w.mouse.click(at['x'], at['y'])
            for press in presses:
                got = await w.counted(since, 'mixPress', count, deck=0, press=press)
                if got != count:
                    w.fault('lost press' if got < count else 'doubled press', f'{press}: {count} fast presses sent {got} messages, with answers after {wait} ms', 'Decks')
                else:
                    w.held('fast presses that all arrived')
            if role == 'play':
                await asyncio.sleep(wait / 1000 + .3)
                await w.settle()
        order = [one['args']['press'] for one in await w.sent(since, 'mixPress')]
        if order != ['cueDown', 'cueUp'] * 3:
            w.fault('wrong order', f'Cue three times was sent as {order}', 'Decks')
        # The hand leaves a fader, and it stays there while older answers arrive.
        for control in ['Volume, deck A', 'Volume, deck B']:
            at = await w.find('slider', control)
            if not at:
                w.lacks(control, 'Mixer')
                continue
            since = await w.mark()
            await w.mouse.move(at['x'], at['y'])
            await w.mouse.down()
            for place in [.2, .8, .35, .6]:
                await w.mouse.move(at['x'], at['top'] + at['h'] * place, steps=4)
            await w.mouse.up()
            w.log.append(f'move {control} and let go')
            drift = await w.js('([name, time]) => hands.drift(name, time)', [control, min(wait, 1200) + 500])
            if drift['most'] > .012:
                w.fault('jumps back', f'{control} moves {drift["most"]:.2f} away {drift["at"]} ms after the hand let go, with answers after {wait} ms', 'Mixer')
            else:
                w.held('faders that stayed where the hand left them')
            last = (await w.sent(since, 'mixTurn', control='fader'))[-1]['args']['value']
            if abs(last - await w.js('name => hands.stands(name)', control)) > .012:
                w.fault('wrong knob', f'the last message of {control} says {last:.3f}, and the hand left it elsewhere', 'Mixer')
        await w.settle()
        # Words in the search, and gone again before the first answer.
        await w.press('searchbox', '^search', True)
        await w.keys.type('late li', delay=15)
        await w.keys.press('Control+a')
        await w.keys.press('Backspace')
        w.log.append('type in the search and empty it at once')
        await asyncio.sleep(wait / 1000 + .2)
        await w.settle()
        # Words, and another playlist before the answer.
        own = await w.own()
        await w.press('searchbox', '^search', True)
        await w.keys.type('la', delay=5)
        await w.open_list(own[1]['name'])
        w.log.append(f'type in the search, then open {own[1]["name"]}')
        await asyncio.sleep(wait / 1000 + .2)
        await w.settle()
        # Songs into one playlist, one after the other, without waiting.
        await w.open_list('All music')
        await asyncio.sleep(wait / 1000 + .1)
        rows, place = await w.rows(4), await w.find(LIST, called(own[2]['name']), True)
        since, wants = await w.mark(), []
        for n in range(-1, -(4 if wait < 1000 else 3), -1):
            await w.carry(rows[n], place, 3)
            wants.append(rows[n]['text'])
        w.log.append(f'carry {len(wants)} songs to {own[2]["name"]}, one after the other')
        got = await w.counted(since, 'playlistAdd', len(wants), len(wants) * wait + 1000, id=own[2]['key'])
        if got != len(wants):
            w.fault('lost press', f'{len(wants)} songs carried to a playlist, {got} messages, with answers after {wait} ms', 'Window')
        await asyncio.sleep(wait / 1000 + .1)
        ids = next(one['ids'] for one in await w.own() if one['key'] == own[2]['key'])
        for text, id in zip(wants, ids[-len(wants):]):
            if id not in await w.js('text => hands.idsOf(text)', text):
                w.fault('wrong song', 'the songs in the playlist aren’t the ones that were carried, in their order', 'Window')
                break
        else:
            w.held('playlists that got the right songs in the right order')
        await w.settle()
    finally:
        await w.close()


async def refused(run):
    """The program says no, or nothing. The window must say so, show what is so, and work afterwards."""
    w = await Window(run, 'answers that fail').open(size=(1440, 900), songs=300)
    try:
        await w.put(0, 1)
        own = await w.own()

        async def song_to(place):
            rows = await w.rows()
            await w.carry(rows[-1], place)

        async def slide():
            at = await w.find('slider', 'Volume, deck A')
            await w.mouse.move(at['x'], at['y'])
            await w.mouse.down()
            await w.mouse.move(at['x'], at['top'] + at['h'] * .8, steps=4)
            await w.mouse.up()

        async def search():
            await w.press('searchbox', '^search', True)
            await w.keys.type('late')

        async def empty():
            await w.press('searchbox', '^search', True)
            await w.keys.press('Control+a')
            await w.keys.press('Backspace')

        hands = [('mixLoad', 'Decks', lambda: w.js('deck => hands.deckPlace(deck)', 1), song_to), ('mixPress', 'Decks', None, lambda: w.press('button', '^(play|pause), deck a$', True)),
                 ('mixTurn', 'Mixer', None, slide), ('playlistAdd', 'Window', lambda: w.find(LIST, called(own[1]['name']), True), song_to), ('search', 'Songs', None, search)]
        for op, part, where, hand in hands:
            words = f'No answer for {op} today.'
            await w.js('([op, words]) => { app.say(""); hands.refuse = {[op]: words} }', [op, words])
            w.log.append(f'{op} is refused')
            since = await w.mark()
            await (hand(await where()) if where else hand())
            said = await w.until('words => hands.message().includes(words)', 1500, words)
            if not await w.sent(since, op):
                w.lacks(f'a hand that sends {op}', part)
            elif not said:
                w.fault('says nothing', f'the program refused {op}, and the window doesn’t say so', part)
            else:
                w.held('refusals that the window says')
            await w.js('hands.refuse = {}')
            if op == 'search':
                await empty()
            await w.settle(500)
            since = await w.mark()
            if op != 'search':
                await (hand(await where()) if where else hand())
                if not await w.counted(since, op, 1, 600):
                    w.fault('stays broken', f'after a refused {op}, the same hand sends nothing any more', part)
                await w.settle(500)
        # The decks don't answer for a while, and then they do.
        await w.js('() => { hands.never = {mixState: true} }')
        await asyncio.sleep(2.4)
        since, stale = await w.mark(), await w.js('app.stale && /answer/.test(hands.message())')
        await w.press('button', '^(play|pause), deck a$', True)
        if not await w.counted(since, 'mixPress', 1):
            w.fault('lost press', 'Play sends nothing while the state of the decks doesn’t come', 'Decks')
        if stale:
            w.held('decks that stopped answering, and the window says so')
        else:
            w.fault('says nothing', 'the decks don’t answer for 2.4 s, and the window doesn’t say so', 'Shared', 'one mixState without an answer')
        await w.errors()
        await w.js('hands.never = {}')
        # The answer never comes, and the program is well again. Only a window that asks once more finds out.
        states = await w.js('async () => { const old = app.state; await new Promise(done => setTimeout(done, 2500)); return app.state !== old }')
        if not states:
            w.fault('stays broken', 'one state of the decks got lost, and the window never asks again', 'Shared', 'one mixState without an answer, then normal answers for 2.5 s')
    finally:
        await w.close()


async def first_list(run):
    """The library can't be read at the start."""
    w = Window(run, 'the first list fails')
    try:
        w.context = await run.browser.new_context(viewport={'width': 1180, 'height': 760})
        w.page = await w.context.new_page()
        w.console, w.mouse, w.keys = [], w.page.mouse, w.page.keyboard
        await w.page.goto((run.folder('plain', False) / 'index.html').as_uri() + '?songs=20&fail=list')
        await w.until('app.failed || app.ready', 5000)
        if not await w.until("/can’t be read/.test(document.getElementById('music').innerText + hands.message())", 1000):
            w.fault('says nothing', 'the library couldn’t be read at the start, and the window doesn’t say so', 'Songs', 'the first `list` is refused')
        w.lacks('trying again when the library can’t be read, other than to open Decks again', 'Songs') if not await w.find('button', 'again|retry', True) else None
        await w.errors()
    finally:
        await w.close()


# ---------- 3 and 4. many songs, awkward names, and every window ----------

async def amount(run, count):
    w = Window(run, f'{count:,} songs')
    try:
        start = time.monotonic()
        await w.open(songs=count)
        opened = time.monotonic() - start
        await w.settle(500)
        rows = await w.rows()
        if not count:
            if not await w.js("/\\w{4}/.test([...document.querySelectorAll('#music p, [role=listbox]')].filter(e => e.checkVisibility()).map(e => e.innerText).join(' '))"):
                w.fault('says nothing', 'without a song, the empty list doesn’t say what to do next', 'Songs', '?songs=0')
            for key in ['ArrowDown', 'Enter', ' ', 'End']:
                await w.press('listbox', 'Songs')
                await w.keys.press(key)
        else:
            if not rows:
                return w.fault('wrong list', f'no row with {count} songs', 'Songs')
            last = await w.js('hands.idsOf && [...app.songs.values()].at(-1).title')
            at = await w.find('listbox', 'Songs')
            await w.mouse.move(at['x'], at['y'])
            start = time.monotonic()
            await w.mouse.wheel(0, 100_000_000)
            if not await w.until('last => hands.rows().at(-1)?.text.includes(last)', 3000, last):
                w.fault('wrong list', f'the last of {count} songs can’t be reached with the wheel', 'Songs', f'?songs={count}, scroll to the end')
            jump = time.monotonic() - start
            await w.settle(500)
            pace = asyncio.create_task(w.js('hands.pace(900)'))
            for _ in range(30):
                await w.mouse.wheel(0, -900)
                await asyncio.sleep(.02)
            pace = await pace
            w.run.report.numbers.append(f'{count:,} songs: open in {opened:.1f} s, at the end in {jump * 1000:.0f} ms, pictures while scrolling every {pace["middle"]:.0f} ms, '
                                        f'one of 20 over {pace["slow"]:.0f} ms, worst {pace["worst"]:.0f} ms')
            await w.press('searchbox', '^search', True)
            start = time.monotonic()
            await w.keys.type('la')
            await w.until("document.querySelector('[type=search]').value === 'la' && !hands.look().some(one => one.kind === 'wrong list')", 3000)
            w.run.report.numbers.append(f'{count:,} songs: “la” found in {(time.monotonic() - start) * 1000:.0f} ms')
            if await w.press('button', 'Covers'):
                await w.settle(500)
                pace = asyncio.create_task(w.js('hands.pace(900)'))
                await w.mouse.move(at['x'], at['y'])
                for _ in range(30):
                    await w.mouse.wheel(0, 700)
                    await asyncio.sleep(.02)
                pace = await pace
                w.run.report.numbers.append(f'{count:,} songs as covers: pictures while scrolling every {pace["middle"]:.0f} ms, one of 20 over {pace["slow"]:.0f} ms, worst {pace["worst"]:.0f} ms')
                await w.settle(500)
                await w.press('button', 'List')
        await w.settle(500)
        bot = Robot(w, 11, 8)
        bot.where = f'?songs={count}, seed 11'
        await bot.play()
    except Error as error:
        w.fault('stopped', f'{count} songs: {str(error)[:160]}', 'Shared')
    finally:
        await w.close()


async def sizes(run, size, scale, folder, words):
    """Every screen in one size, with ordinary and with awkward songs on both decks."""
    for awkward in [0, 1]:
        w = Window(run, f'window {words}' + (', awkward names' if awkward else ''), folder)
        try:
            await w.open(size=size, scale=scale, songs=60, **({'awkward': 1} if awkward else {}))
            if awkward:
                await w.js("app.change('playlistMake', {name: '<b id=\"injected\">' + 'Ünbreakable'.repeat(30) + '</b> ליל 🎧', ids: ['0', '1']})")
            for deck, id in enumerate(['0', '1'] if awkward else ['20', '21']):
                await w.js('([deck, id]) => app.load(deck, id)', [deck, id])
            for screen in SCREENS:
                w.log = [f'{size[0]} × {size[1]}' + (f' at {scale * 100}%' if scale > 1 else '') + (', larger text' if folder == 'large' else ''), screen]
                if not await w.press('button', screen):
                    w.fault('covered', f'the button “{screen}” can’t be pressed', 'Window')
                    await w.js('view => app.show(view)', ['one', 'two', 'music'][SCREENS.index(screen)])
                await w.settle(500)
                room = await w.js("(() => { const box = document.querySelector('[role=listbox]').getBoundingClientRect(); return Math.round(box.height) })()")
                if room < 116:
                    w.fault('no room', f'the list of songs is {room} pixels high: less than two songs', 'Window')
                if run.shots:
                    await w.page.screenshot(path=str(run.shots / f'{run.engine}-{words}-{screen}{"-awkward" if awkward else ""}.png'.replace(' ', '_')))
                w.held('screens in a size')
                if awkward or screen == 'One deck':
                    continue
                for name in SHEETS:
                    before = await w.js('hands.sheets().length')
                    if screen == 'Library' and name != '^order:' or not await w.press('button', name, True):
                        continue
                    w.log = [*w.log[:2], f'open “{name.strip("^$, ")}”']
                    await w.settle(400)
                    if run.shots:
                        await w.page.screenshot(path=str(run.shots / f'{run.engine}-{words}-{screen}-{re.sub("[^a-z]+", "-", name)}.png'.replace(' ', '_')))
                    await w.keys.press('Escape')
                    if not await w.until('before => hands.sheets().length <= before', 600, before):
                        w.fault('stays open', f'Escape doesn’t close what “{name.strip("^$, ")}” opened: {(await w.js("hands.sheets()"))[:2]}', 'Shared')
                        await w.press('button', name, True)
                    w.held('sheets and menus in a size')
                    await w.settle(300)
                await w.press('button', 'Two decks')
        except Error as error:
            w.fault('stopped', str(error)[:160], 'Shared')
        finally:
            await w.close()


async def names(run):
    """Awkward songs, each on a deck, in the hand and in the words of a message."""
    w = await Window(run, 'awkward names').open(size=(1180, 760), songs=30, awkward=1)
    try:
        for n in range(8):
            w.log = [f'awkward song {n + 1} on deck {"AB"[n % 2]}']
            await w.js('([deck, id]) => app.load(deck, id)', [n % 2, str(n)])
            await w.until('([deck, id]) => hands.truth().decks[deck]?.id === id', 1500, [n % 2, str(n)])
            await w.settle(500)
            await w.press('button', f'^(play|pause), deck {"AB"[n % 2]}$', True)
            await asyncio.sleep(.1)
            await w.press('button', f'^(play|pause), deck {"AB"[n % 2]}$', True)
            await w.settle(500)
        rows = await w.rows()
        for row in rows[:6]:
            await w.mouse.move(row['x'], row['y'])
            await w.mouse.down()
            await w.mouse.move(row['x'] + 60, row['y'] + 30, steps=4)
            box = await w.js("(() => { const box = document.getElementById('carried')?.getBoundingClientRect(); return box && [box.width, box.height] })()")
            if box and (box[0] > 500 or box[1] > 120):
                w.fault('covered', f'the song in the hand is {box[0]:.0f} × {box[1]:.0f} pixels large', 'Window', 'carry a song with a title of 500 letters')
            await w.settle(400)
            await w.keys.press('Escape')
            await w.mouse.up()
        await w.js("app.tell('progress', {stage: 'Preparing', done: 3, total: 60, name: '<b id=\"injected\">x</b>' + 'W'.repeat(300)})")
        await w.settle(400)
        await w.js("app.say('<b id=\"injected\">x</b>' + 'W'.repeat(300))")
        await w.settle(200, 'a message with a word of 300 letters')
    except Error as error:
        w.fault('stopped', str(error)[:160], 'Shared')
    finally:
        await w.close()


# ---------- 5. playlists, and the program is killed ----------

def tags_song(n, seconds=2):
    """Silence with a title and an artist, as a file that the real program reads."""
    from playlists import tags
    sound = bytes(2 * (44100 * seconds + 441 * n))
    pieces = b'WAVEfmt ' + struct.pack('<IHHIIHH', 16, 1, 1, 44100, 88200, 2, 16) + b'data' + struct.pack('<I', len(sound)) + sound
    title = {5: '<b id="injected">bold</b>', 6: 'ليلة في الصحراء', 7: 'W' * 200, 8: '👩🏽‍🎤 夜の Drive'}.get(n, f'Song {n:03}')
    pieces += tags(title, ['Nørd', 'The Quiet Ones', 'Łódź 88'][n % 3], (20 * (n % 12), 200, 90) if n % 4 else None)
    return b'RIFF' + struct.pack('<I', len(pieces)) + pieces


def songs_into(root, numbers):
    folder = Path(root) / 'source' / 'Set'
    folder.mkdir(parents=True, exist_ok=True)
    for n in numbers:
        (folder / f'{n:03}.wav').write_bytes(tags_song(n))


def shape_of(answer):
    return [(one['name'], one['ids']) for one in answer['playlists'] if one['kind'] == 'own']


async def sorting(run, seed):
    """The real program prepares songs. Meanwhile a hand sorts playlists, and the program is killed. Then it opens again."""
    r, root = random.Random(seed), tempfile.mkdtemp(prefix='break-hands-')
    w = Window(run, f'real program, killed while sorting, seed {seed}')
    changes = kills = 0
    try:
        songs_into(root, range(12))
        await w.open(root=root)
        if not await w.press('button', ADD, True):
            w.fault('lost press', 'there is no button to add music', 'Music in')
            await w.js("app.call('choose')")
        if not await w.until('app.songs.size === 12', 60000):
            return w.fault('wrong list', f'12 songs were added, and the window has {await w.js("app.songs.size")}', 'Music in', 'add a folder with 12 songs')
        await w.settle(800)
        await new_list(w)
        for round in range(3):
            # More songs come, so the program is busy while the hand sorts.
            songs_into(root, range(12 + 25 * round, 37 + 25 * round))
            await w.press('button', ADD, True)
            sent, loose = 0, []
            until = time.monotonic() + r.uniform(1.2, 2.6)
            while time.monotonic() < until:
                op, args = change(r, w.confirmed)
                # What was sent without waiting can have changed or deleted this playlist by now. Then the program is right to refuse.
                loose = [task for task in loose if not task.done()]
                raced = bool(loose)
                waiting = w.js('''([op, args]) => app.change(op, args).then(answer => answer.playlists.filter(one => one.kind === 'own').map(one => [one.name, one.ids]), error => error.message)''', [op, args])
                task, sent = asyncio.create_task(waiting), sent + 1
                w.log.append(f'{op} {json.dumps(args)[:80]}')
                if r.random() < .75:
                    answer = await task
                    if isinstance(answer, str) and not raced and 'taken' not in answer and 'undo' not in answer.lower() and 'already a playlist' not in answer:
                        w.fault('refused', f'{op}: {answer}', 'Window')
                else:
                    loose.append(task)
                    task.add_done_callback(lambda done: done.cancelled() or done.exception())
            changes += sent
            # What is confirmed at this moment must be there afterwards. Anything that was on its way may be there or not.
            confirmed, way = json.loads(json.dumps(w.confirmed)), '; '.join(w.log[-3:])
            w.child.kill()
            await w.child.wait()
            with suppress(asyncio.TimeoutError):
                await asyncio.wait_for(w.receiver, 5)
            confirmed, kills = w.confirmed or confirmed, kills + 1
            with suppress(Error):
                await w.errors(way)
            await w.context.close()
            await w.open(root=root)
            after, want = shape_of(w.confirmed), shape_of(confirmed)
            if after != want and not one_change(want, after):
                w.fault('lost change', f'after a kill the playlists are {str(after)[:150]} and not {str(want)[:150]}', 'Music in', way)
            else:
                w.held('restarts after a kill with every confirmed change')
            await w.settle(1500)
            missing = await w.js('() => app.playlists.flatMap(one => one.ids).filter(id => !app.songs.has(id)).length')
            if missing:
                w.fault('lost change', f'{missing} places in playlists have a song that the library doesn’t know', 'Music in', way)
            # The begun preparation goes on by itself. In between, the list is there.
        if not await w.until(f'app.songs.size === {12 + 25 * 3}', 60000):
            await w.press('button', ADD, True)
            await w.until(f'app.songs.size === {12 + 25 * 3}', 60000)
        total = await w.js('app.songs.size')
        if total != 87:
            w.fault('wrong list', f'87 songs were added over three kills, and the window has {total}', 'Music in', f'seed {seed}')
        await w.settle(1000)
        run.report.numbers.append(f'real program, seed {seed}: {changes} changes of playlists, {kills} kills, {total} songs')
        await quit_real(w, 'after sorting')
    except (Error, asyncio.TimeoutError) as error:
        w.fault('stopped', f'{type(error).__name__} {str(error)[:200]}', 'Shared')
    finally:
        await w.close()
        shutil.rmtree(root, ignore_errors=True)


def change(r, answer):
    own = [one for one in answer['playlists'] if one['kind'] == 'own']
    ids = sorted({id for one in answer['playlists'] for id in one['ids']})
    full = [one for one in own if one['items']]
    ways = ['playlistMake'] * (3 if len(own) < 5 else 1) + ['undo'] + (['playlistBack'] if answer['deleted'] else [])
    ways += ['playlistAdd', 'playlistAdd', 'playlistName', 'playlistPlace'] * bool(own) + ['playlistMove', 'playlistMove', 'playlistRemove'] * bool(full) + ['playlistDelete'] * (len(own) > 2)
    op = r.choice(ways)
    if op == 'undo':
        return op, {}
    if op == 'playlistMake':
        return op, {'name': f'Set {r.randrange(10 ** 6)}', 'ids': r.sample(ids, min(len(ids), r.randint(0, 9)))}
    if op == 'playlistBack':
        return op, {'id': r.choice(answer['deleted'])['key']}
    one = r.choice(full if op in ['playlistMove', 'playlistRemove'] else own)
    places = one['items'] or []
    if op == 'playlistAdd':
        return op, {'id': one['key'], 'ids': r.sample(ids, min(len(ids), r.randint(1, 4))), 'before': r.choice([None, *places]), 'twice': r.random() < .4}
    if op == 'playlistName':
        return op, {'id': one['key'], 'name': r.choice([f'Night {r.randrange(10 ** 6)}', '<b id="injected">' + str(r.random()), 'ليل ' + str(r.random())])}
    if op == 'playlistPlace':
        return op, {'id': one['key'], 'before': r.choice([None, *[other['key'] for other in own if other is not one]])}
    if op == 'playlistDelete':
        return op, {'id': one['key']}
    taken = r.sample(places, r.randint(1, min(3, len(places))))
    return op, {'id': one['key'], 'items': taken} | ({'before': r.choice([None, *[p for p in places if p not in taken]])} if op == 'playlistMove' else {})


def one_change(before, after):
    """Whether one change that was on its way can explain the difference: at most two playlists differ or changed places."""
    a, b = [json.dumps(one) for one in before], [json.dumps(one) for one in after]
    return len(set(a) ^ set(b)) <= 2 or sorted(a) == sorted(b)


async def new_list(w):
    """A new playlist with the hand, when the window can do that already."""
    if not await w.press('button', r'^(\+ ?)?new playlist', True):
        w.lacks('a new playlist', 'Window')
        return False
    box = await w.until("(() => { const e = document.activeElement; return e?.matches('input, [contenteditable]') && hands.message() !== null })()", 1500)
    if not box:
        w.fault('lost press', 'after New playlist, the hand can’t type the name at once', 'Window', 'press New playlist')
        return False
    await w.keys.press('Control+a')
    await w.keys.type('Made by hand')
    await w.keys.press('Enter')
    if not await w.until("hands.truth().playlists.some(one => one.name === 'Made by hand')", 2500):
        w.fault('lost change', 'a new playlist with a typed name isn’t in the program', 'Window', 'New playlist, type a name, Enter')
    else:
        w.held('playlists made by hand')
    return True


async def by_hand(w, slow=0):
    """Everything that a hand can do with playlists, one after the other, and what the program has afterwards."""
    patient = 2000 + 8 * slow

    async def expect(words, test, part='Window'):
        """`test` looks at the playlists of the program as {name: ids}, and at their names in order."""
        start = time.monotonic()
        while time.monotonic() - start < patient / 1000:
            own = await w.own()
            if test({one['name']: one['ids'] for one in own}, [one['name'] for one in own]):
                await w.settle(500)
                w.held('changes of playlists by hand')
                return True
            await asyncio.sleep(.03)
        w.fault('lost change', f'{words}. The program has {str([(one["name"], len(one["ids"])) for one in own])[:200]}', part)
        await w.settle(500)
        return False

    async def place(name):
        return await w.find(LIST, called(name), True)

    async def ids(rows):
        return [(await w.js('text => hands.idsOf(text)', row['text']))[0] for row in rows]

    async def type_name(words, end='Enter'):
        if not await w.until('hands.naming()', 1500):
            w.fault('lost press', 'the hand can’t type a name', 'Window')
            return False
        await w.keys.press('Control+a')
        await w.keys.type(words)
        if end:
            await w.keys.press(end)
        return True

    if not await new_list(w):
        return
    w.log.append('three songs into it')
    await w.open_list('All music')
    await w.until('hands.rows().length > 5', patient)
    rows = (await w.rows())[:4]
    songs = await ids(rows)
    for row in rows[:3]:
        await w.carry(row, await place('Made by hand'), 3)
    a, b, c, d = songs
    await expect('three songs were carried to a new playlist', lambda own, _: own.get('Made by hand') == [a, b, c])

    # In the list, with the hand and with the keys.
    await w.open_list('Made by hand')
    await w.until('hands.rows().length === 3', patient)
    rows = await w.rows()
    if len(rows) == 3:
        w.log.append('the third song before the first')
        await w.carry(rows[2], {'x': rows[0]['x'], 'y': rows[0]['top'] + rows[0]['h'] * .15})
        if await expect('the third song was carried before the first', lambda own, _: own.get('Made by hand') == [c, a, b], 'Songs'):
            rows = await w.rows()
            w.log.append('click the first song, ⌥↓')
            await w.mouse.click(rows[0]['x'], rows[0]['y'])
            await w.keys.press('Alt+ArrowDown')
            await expect('⌥↓ on the first song', lambda own, _: own.get('Made by hand') == [a, c, b], 'Songs')
            w.log.append('Backspace, then ⌘Z')
            await w.keys.press('Backspace')
            await expect('Backspace on the second song', lambda own, _: own.get('Made by hand') == [a, b], 'Songs')
            await w.keys.press('Control+z')
            await expect('Undo after a song was taken out', lambda own, _: own.get('Made by hand') == [a, c, b])
            # Three times at once. Each press counts, whatever the program is doing.
            w.log.append('Backspace three times at once, then ⌘Z three times')
            await w.mouse.click(rows[0]['x'], rows[0]['y'])
            for _ in range(3):
                await w.keys.press('Backspace')
            await asyncio.sleep(.2 + 4 * slow / 1000)
            await expect('Backspace three times, faster than the answers', lambda own, _: own.get('Made by hand') == [], 'Songs')
            left = len(next(one['ids'] for one in await w.own() if one['name'] == 'Made by hand'))
            for _ in range(3 - left):
                await w.keys.press('Control+z')
            await expect(f'Undo {3 - left} times', lambda own, _: own.get('Made by hand') == [a, c, b])

    async def more(name, what):
        """The menu of a playlist. Its button shows when the hand is on the row."""
        if at := await place(name):
            await w.mouse.move(at['x'], at['y'])
            await asyncio.sleep(.05)
        if not await w.press('button', '^more for ' + re.escape(name) + '$', True) or not await w.press('menuitem', '^' + what, True):
            w.fault('lost press', f'no menu with “{what}” for the playlist under the hand', 'Window')

    # Names.
    async def rename(old, how):
        at = await place(old)
        if not at:
            return w.fault('lost change', f'“{old}” isn’t in the sidebar', 'Window')
        if how == 'double-click':
            await w.mouse.dblclick(at['x'], at['y'])
        else:
            await more(old, 'rename')
    for how, new, end in [('double-click', 'Ünïcode <b>ليل</b> 🎧', 'Enter'), ('menu', 'Clicked away', None), ('double-click', 'Never', 'Escape')]:
        old = 'Made by hand' if how == 'double-click' and end == 'Enter' else 'Ünïcode <b>ليل</b> 🎧' if how == 'menu' else 'Clicked away'
        w.log.append(f'rename {old} with a {how}, end with {end or "a click on a song"}')
        await rename(old, how)
        if await type_name(new, end):
            if not end and (rows := await w.rows()):
                await w.mouse.click(rows[0]['x'], rows[0]['y'])
            if end == 'Escape':
                await asyncio.sleep(.2 + slow / 1000)
            await expect(f'{old} was renamed with a {how}, {end or "then a click elsewhere"}', lambda own, _: (new in own) == (end != 'Escape') and (old in own) == (end == 'Escape'))

    # Deleted, brought back in two ways, and the order of the playlists.
    name = 'Clicked away'
    before = [one['name'] for one in await w.own()]
    for back in ['⌘Z', 'the list of deleted playlists']:
        w.log.append(f'delete {name}, back with {back}')
        await more(name, 'delete')
        if not await expect('a playlist was deleted', lambda own, _: name not in own):
            break
        if back == '⌘Z':
            await w.keys.press('Control+z')
            await expect('Undo after a playlist was deleted', lambda own, order: len(own.get(name) or []) == 3 and order == before)
        else:
            if not await w.press('button', '^restore ' + name, True):
                await w.press('button', '^deleted playlists', True)
                await asyncio.sleep(.1)
                await w.press('button', '^restore ' + name, True)
            await expect('a deleted playlist was brought back', lambda own, _: len(own.get(name) or []) == 3)
    before = [one['name'] for one in await w.own()]
    first, last = await place(before[0]), await place(before[-1])
    if len(before) > 1 and first and last:
        w.log.append('carry the last playlist before the first')
        await w.carry(last, {'x': first['x'], 'y': first['top'] + 3})
        await expect('the last playlist was carried before the first', lambda _, order: order == [before[-1], *before[:-1]])

    # Without waiting for anything: a name, and songs into the new row at once.
    w.log.append('New playlist, a name, Enter, and a song on it at once')
    await w.open_list('All music')
    await w.until('hands.rows().length > 5', patient)
    rows = await w.rows()
    await w.press('button', '^new playlist', True)
    if await type_name('In a hurry'):
        at = await w.until("name => hands.find('button|link', name, true)", 500, called('In a hurry'))
        if at:
            # The window can open the new playlist by itself. The songs are in All music.
            await asyncio.sleep(.1 + 2 * slow / 1000)
            await w.open_list('All music')
            await w.until("app.open === 'all'", 1000)
            fresh = await w.rows(4)
            fourth = (await w.js('text => hands.idsOf(text)', fresh[3]['text']))[0]
            await w.carry(fresh[3], await w.until("name => hands.find('button|link', name, true)", 500, called('In a hurry')), 3)
            await expect('a song was dropped on a playlist right after its name', lambda own, _: own.get('In a hurry') == [fourth])
    # Escape makes none.
    w.log.append('New playlist, Escape')
    since = await w.mark()
    await w.press('button', '^new playlist', True)
    if await type_name('Nothing', 'Escape'):
        await asyncio.sleep(.3)
        if await w.sent(since, 'playlistMake'):
            w.fault('nobody asked', 'Escape while the name of a new playlist is typed makes the playlist', 'Window')

    # The order of the list is only another look at it. The songs of the playlist stay as they are.
    await w.open_list(name)
    if await w.press('button', '^order:', True):
        w.log.append('another order, and then a song carried in it')
        kept = next(one['ids'] for one in await w.own() if one['name'] == name)
        await w.press('menuitemcheckbox|menuitem|menuitemradio', '^title', True)
        await asyncio.sleep(.3 + 2 * slow / 1000)
        await w.settle(500)
        rows = await w.rows()
        if len(rows) == 3:
            words = await w.js('hands.message()')
            await w.carry(rows[2], {'x': rows[0]['x'], 'y': rows[0]['top'] + 3})
            await asyncio.sleep(.2 + slow / 1000)
            if next(one['ids'] for one in await w.own() if one['name'] == name) != kept:
                w.fault('lost change', 'a song that was carried in a list sorted by title changed the playlist', 'Songs')
            elif await w.js('hands.message()') == words:
                w.fault('says nothing', 'in a list sorted by title a song can’t be carried, and the window doesn’t say why', 'Songs')
        await w.settle(500)


async def lists(run, slow):
    w = await Window(run, 'playlists by hand' + (f', answers after {slow} ms' if slow else '')).open(size=(1440, 900), slow=slow, songs=60)
    try:
        await by_hand(w, slow)
    except Error as error:
        w.fault('stopped', str(error)[:160], 'Shared')
    finally:
        await w.close()


async def real_lists(run):
    """The same with the real program. Then it is killed, and everything is there."""
    root = tempfile.mkdtemp(prefix='break-hands-')
    w = Window(run, 'real program, playlists by hand')
    try:
        songs_into(root, range(12))
        await w.open(size=(1440, 900), root=root)
        await w.press('button', ADD, True)
        await w.until('app.songs.size === 12', 60000)
        await w.js("app.change('playlistMake', {name: 'There before', ids: [...app.songs.keys()].slice(0, 9)})")
        await by_hand(w)
        want = shape_of(w.confirmed)
        w.child.kill()
        await w.child.wait()
        with suppress(asyncio.TimeoutError):
            await asyncio.wait_for(w.receiver, 5)
        want = shape_of(w.confirmed)
        await w.context.close()
        await w.open(size=(1440, 900), root=root)
        if shape_of(w.confirmed) != want:
            w.fault('lost change', f'after a kill the playlists are {str(shape_of(w.confirmed))[:150]} and not {str(want)[:150]}', 'Music in')
        else:
            w.held('restarts after a kill with every confirmed change')
        await w.settle(1500)
    except (Error, asyncio.TimeoutError) as error:
        w.fault('stopped', f'{type(error).__name__} {str(error)[:200]}', 'Shared')
    finally:
        await w.close()
        shutil.rmtree(root, ignore_errors=True)


# ---------- 6. quitting at the worst moment ----------

async def quit_now(w, words, most=6000, part='Shared'):
    """Quits as the Mac does: it waits for the page as long as the page wants. Returns the answer of the page, or None."""
    start, before = time.monotonic(), await w.js('hands.message()')
    answer = await w.js('most => Promise.race([decksBeforeQuit(), new Promise(done => setTimeout(done, most, "hangs"))])', most)
    took = time.monotonic() - start
    if answer == 'hangs':
        w.fault('hangs', f'{words}: Decks still doesn’t quit after {most / 1000:.0f} s, and the window can’t be used', part, words)
        return None
    if answer is False:
        words_now = await w.js('hands.message()')
        if not words_now or words_now == before:
            w.fault('says nothing', f'{words}: Decks stays open without a word', part, words)
        if await w.js('document.body.inert'):
            w.fault('hangs', f'{words}: Decks stays open, and the window can’t be used', part, words)
    w.held('quits that ended')
    w.run.report.numbers.append(f'quit, {words}: {answer} after {took:.1f} s')
    return answer


async def quit_real(w, words):
    answer = await quit_now(w, words, 20000)
    if answer:
        w.child.stdin.close()
        try:
            await asyncio.wait_for(w.child.wait(), 10)
        except asyncio.TimeoutError:
            w.fault('hangs', f'{words}: the program doesn’t end after the window said yes', 'Sound', words)


async def quitting(run, case):
    w = await Window(run, f'quit: {case}').open(songs=200)
    try:
        await w.put(0, 1)
        own = (await w.own())[1]
        add = lambda n: w.js("([key, id]) => { app.change('playlistAdd', {id: key, ids: [id]}).catch(() => {}) }", [own['key'], str(150 + n)])
        if case == 'a held Cue':
            at = await w.find('button', '^cue, deck a$', True)
            await w.mouse.move(at['x'], at['y'])
            await w.mouse.down()
            await asyncio.sleep(.2)
            await quit_now(w, case, part='Decks')
            if (await w.js('hands.truth()'))['decks'][0]['state'] == 'cueing' and not await w.sent(0, 'mixClose'):
                w.fault('hangs', 'the held Cue still sounds after quitting', 'Decks', case)
        elif case == 'a song in the hand':
            row = (await w.rows(3))[2]
            await w.mouse.move(row['x'], row['y'])
            await w.mouse.down()
            await w.mouse.move(row['x'] + 50, row['y'] + 20, steps=3)
            since = await w.mark()
            await quit_now(w, case, part='Window')
            await w.mouse.up()
            if [one for one in await w.sent(since) if re.match('playlist|mixLoad', one['op'])]:
                w.fault('nobody asked', 'a song in the hand was dropped somewhere while quitting', 'Window', case)
        elif case == 'a name that is being typed':
            if not await w.press('button', r'^(\+ ?)?new playlist', True):
                return w.lacks('a new playlist', 'Window')
            await asyncio.sleep(.3)
            await w.keys.press('Control+a')
            await w.keys.type('Half a na')
            if await quit_now(w, case, part='Window') and not await w.until("hands.truth().playlists.some(one => one.name === 'Half a na')", 300):
                w.fault('lost change', 'the name that was being typed is gone after quitting', 'Window', case)
        elif case == 'a running preparation':
            await w.press('button', '^add music', True)
            await asyncio.sleep(.3)
            await quit_now(w, case, part='Music in')
            if not await w.sent(0, 'cancel'):
                w.fault('hangs', 'quitting doesn’t stop the preparation', 'Music in', case)
        elif case == 'a running copy':
            await w.js("pretend.plug?.('GIG 32')")
            await asyncio.sleep(.1)
            if await w.press('button', '^copy to (gig 32|a stick)', True):
                for _ in range(40):
                    at = await w.find(*COPY)
                    if at and not at['off']:
                        await w.mouse.click(at['x'], at['y'])
                        break
                    await asyncio.sleep(.05)
                await asyncio.sleep(.2)
            if not await w.sent(0, 'exportStart'):
                # The window for the copy isn't driven here: only the message counts for quitting.
                await w.js("() => { app.call('exportStart', {tracks: 1, place: 2}).catch(() => {}) }")
            await asyncio.sleep(.2)
            await quit_now(w, case, part='Music out')
        elif case == 'three songs on their way, slow answers':
            await w.js('pretend.slow = 700')
            for n in range(3):
                await add(n)
            if await quit_now(w, case, 9000):
                now = (await w.js("decks.call('playlists')"))['playlists']
                has = next(one['ids'] for one in now if one['key'] == own['key'])[-3:]
                if has != ['150', '151', '152']:
                    w.fault('lost change', f'three songs were carried before quitting, and the program has {has}', 'Shared', case)
        elif case == 'a change that is refused while quitting':
            await w.js("() => { hands.hold = {playlistAdd: 300}; hands.refuse = {playlistAdd: 'The library can’t be written.'} }")
            await add(0)
            if await quit_now(w, case):
                w.fault('lost change', 'the last change was refused, and Decks quits without a word', 'Shared', case)
            await w.js('() => { hands.hold = {}; hands.refuse = {} }')
            await w.settle(600)
            if not await quit_now(w, case + ', second try'):
                w.fault('hangs', 'a second try doesn’t quit either', 'Shared', case)
        elif case.startswith('never an answer to '):
            op = case.split()[-1]
            await w.js('op => { hands.never = {[op]: true} }', op)
            if op == 'playlistAdd':
                await add(0)
            elif op == 'mixPress':
                await w.press('button', '^play, deck a$', True)
            elif op == 'mixTurn':
                await w.js("app.turn('fader', 0, .4)")
                await asyncio.sleep(.1)
            if await quit_now(w, case) is False:
                # The owner was asked to wait. The window must work until then, and who quits again gets out in any case.
                if not await w.press('button', '^library$', True) or not await w.until("[...document.querySelectorAll('button[aria-pressed=true]')].some(one => one.textContent.trim() === 'Library')", 1000):
                    w.fault('hangs', f'{case}: after “still saving”, the window doesn’t take a press', 'Shared', case)
                if not await quit_now(w, case + ', second try', 10000):
                    w.fault('hangs', f'{case}: a second try doesn’t quit either', 'Shared', case)
        elif case == 'an answer after 8 s':
            await w.js("() => { hands.hold = {playlistAdd: 8000} }")
            await add(0)
            if await quit_now(w, case) is False:
                await asyncio.sleep(3.5)
                if not await quit_now(w, case + ', second try', 10000):
                    w.fault('hangs', f'{case}: a second try doesn’t quit either', 'Shared', case)
            now = (await w.js("decks.call('playlists')"))['playlists']
            if next(one['ids'] for one in now if one['key'] == own['key'])[-1:] != ['150']:
                w.fault('lost change', 'a song that was carried before quitting isn’t in the playlist', 'Shared', case)
        await w.errors(case)
    except Error as error:
        w.fault('stopped', f'{case}: {str(error)[:160]}', 'Shared', case)
    finally:
        await w.close()


QUITS = ['a held Cue', 'a song in the hand', 'a name that is being typed', 'a running preparation', 'a running copy', 'three songs on their way, slow answers',
         'a change that is refused while quitting', 'an answer after 8 s', *('never an answer to ' + op for op in ['playlistAdd', 'drain', 'cancel', 'mixClose', 'mixPress', 'mixTurn', 'mixState'])]


async def real_quit(run):
    """The real program: a held Cue while 40 songs are being prepared, and then Quit."""
    root = tempfile.mkdtemp(prefix='break-hands-')
    w = Window(run, 'real program, quit')
    try:
        songs_into(root, range(6))
        await w.open(root=root)
        await w.press('button', ADD, True)
        await w.until('app.songs.size === 6', 60000)
        row = await w.put(0, 1)
        if not await w.loaded(0, row, 5000):
            return w.fault('wrong song', 'the real program didn’t load a song that was carried to a deck', 'Sound')
        await w.settle(600)
        songs_into(root, range(6, 46))
        await w.press('button', ADD, True)
        await asyncio.sleep(.6)
        at = await w.find('button', '^cue, deck a$', True)
        await w.mouse.move(at['x'], at['y'])
        await w.mouse.down()
        await w.js("() => { app.change('playlistMake', {name: 'Last word', ids: [[...app.songs.keys()][0]]}).catch(() => {}) }")
        await quit_real(w, 'a held Cue, 40 songs being prepared and a new playlist')
        await w.context.close()
        await w.open(root=root)
        if not await w.js("app.playlists.some(one => one.name === 'Last word')"):
            w.fault('lost change', 'a playlist that was made just before quitting is gone', 'Shared')
        # The begun songs come by themselves after the start.
        if not await w.until('app.songs.size === 46', 60000):
            w.fault('wrong list', f'40 songs were being prepared when Decks quit. After the next start the window has {await w.js("app.songs.size")} of 46', 'Music in', 'quit during a preparation, open again, wait 60 s')
        await w.settle(1000)
    except (Error, asyncio.TimeoutError) as error:
        w.fault('stopped', f'{type(error).__name__} {str(error)[:200]}', 'Shared')
    finally:
        await w.close()
        shutil.rmtree(root, ignore_errors=True)


async def real_robot(run, seed, steps):
    root = tempfile.mkdtemp(prefix='break-hands-')
    w = Window(run, f'real program, robot {seed}')
    bot = Robot(w, seed, steps)
    try:
        songs_into(root, range(30))
        await w.open(root=root)
        await w.press('button', ADD, True)
        await w.until('app.songs.size === 30', 60000)
        await w.js("app.change('playlistMake', {name: 'Mine', ids: [...app.songs.keys()].slice(0, 9)})")
        await bot.play()
        run.report.numbers.append(f'real program, robot {seed}: {len(bot.done)} actions')
        await w.js('hands.never = {}')
        await quit_real(w, 'after the robot')
    except (Error, asyncio.TimeoutError) as error:
        w.fault('stopped', f'{type(error).__name__} {str(error)[:200]}', 'Shared', f'{bot.where}, step {len(bot.done)}: ' + '; '.join(w.log[-4:]))
    finally:
        await w.close()
        shutil.rmtree(root, ignore_errors=True)


# ---------- 6b. the stick and the folders ----------

NEW_LIST = r'^(\+ ?)?new playlist'
COPY = 'button', '^(copy [\\d.,]+ songs?|copy|update)$', True


STICKS = ['a double-click on Copy', 'pulled out in the middle', 'stopped', 'two sticks']


async def copying(run, case):
    """A copy to a stick by hand, while a deck plays."""
    w = await Window(run, f'copy to a stick: {case}').open(size=(1440, 900), songs=200)
    fault = lambda kind, what: w.fault(kind, what, 'Music out', case)

    async def ready():
        """Opens the sheet, chooses the stick by its name, and gives the place of Copy when it can be pressed."""
        if not await w.press('button', '^copy to (gig 32|a stick)', True):
            fault('lost press', 'nothing opens the copy to a stick that is in')
            return None
        for _ in range(60):
            if (at := await w.find('radio', '^gig 32', True)) and not await w.js("[...document.querySelectorAll('[role=radio][aria-checked=true], [type=radio]:checked')].some(e => /GIG 32/.test((e.closest('label') ?? e).textContent))"):
                await w.mouse.click(at['x'], at['y'])
            # For a moment after its words change it takes no click, so that a double-click can't press it.
            if (at := await w.find(*COPY)) and not at['off'] and not at['rests']:
                return at
            await asyncio.sleep(.05)
        fault('lost press', 'Copy can’t be pressed 3 s after the stick was chosen')
        return None

    async def shut():
        for _ in range(3):
            if not await w.js("[...document.querySelectorAll('[role=dialog], dialog')].some(one => one.getClientRects().length)"):
                return
            await w.keys.press('Escape')
            await asyncio.sleep(.1)
        fault('hangs', 'Escape doesn’t close the sheet of the copy')

    try:
        if not await w.js('!!pretend.plug'):
            return w.lacks('a copy to a stick', 'Music out')
        await w.js("pretend.pace = 40; pretend.plug('GIG 32')")
        await w.put(0, 1)
        for _ in range(3):
            await w.press('button', '^play, deck a$', True)
            if await w.until("hands.truth().decks[0]?.state === 'playing'", 800):
                break
        else:
            return w.fault('stopped', 'deck A doesn’t play, so nothing was tried', 'Breaker of hands', case)
        await w.open_list((await w.own())[0]['name'])
        if case == 'two sticks':
            await w.js("pretend.plug('OLD 16', {had: {ids: ['7', '8', '9'], lists: ['Last summer']}})")
            await asyncio.sleep(.1)
        if not (at := await ready()):
            return
        since = await w.mark()
        if case == 'a double-click on Copy':
            # At its left end. The page looks at all of its place: what comes there within half a second gets the second click.
            await w.js("([x, y, w]) => { const until = performance.now() + 500, own = document.elementFromPoint(x, y)?.closest('button'); window.under = [];"
                       " const look = () => { for (const part of [-.45, -.2, 0, .2, .45]) { const at = document.elementFromPoint(x + w * part, y)?.closest('button');"
                       " if (at && at !== own && !at.disabled) window.under.push(at.textContent.trim()) }"
                       " if (performance.now() < until) requestAnimationFrame(look) }; look() }", [at['x'], at['y'], at['w']])
            await w.mouse.dblclick(at['x'] - at['w'] * .4, at['y'])
            n = await w.counted(since, 'exportStart', 1)
            await asyncio.sleep(.5)
            if under := sorted(set(await w.js('window.under'))):
                fault('lost press', f'{", ".join(under)} comes to where Copy was within half a second, so a second click presses that')
            if n != 1:
                fault('lost press' if not n else 'doubled', f'a double-click on Copy starts {n} copies')
            if stopped := await w.sent(since, 'cancel'):
                fault('lost press', 'the second click of a double-click on Copy stops the copy that the first one began')
            other = [one['op'] for one in await w.sent(since) if CHANGES.match(one['op']) and one['op'] != 'exportStart']
            if other:
                fault('nobody asked', f'the second click of a double-click on Copy falls through the sheet and sends {", ".join(other)}')
            await shut()
            # Play on: the decks and the playlists work while it copies.
            since = await w.mark()
            await w.press('button', '^cue, deck b$|^volume, deck a$', True)
            await w.put(1, 2)
            if not await w.js('hands.truth().decks[1]'):
                fault('lost press', 'no song can be loaded while a copy runs')
            await w.settle(way=case)
            if not stopped and not await w.until("/is ready|“GIG 32” is ready/.test(document.body.innerText) || null", 4000):
                fault('says nothing', 'the copy ended, and the window doesn’t say it')
        elif case == 'pulled out in the middle':
            await w.mouse.click(at['x'], at['y'])
            await asyncio.sleep(.5)
            await w.js("pretend.pull('GIG 32')")
            if not await w.until("/pulled out/i.test(document.body.innerText) || null", 2500):
                fault('says nothing', 'the stick is pulled out in the middle of a copy, and the window doesn’t say it')
            await w.settle(way=case)
            await shut()
            await w.js("pretend.plug('GIG 32')")
            await asyncio.sleep(.2)
            since = await w.mark()
            # The way back: straight from the sidebar, or through the words about the copy that broke.
            if await w.press('button', '^show$', True):
                await asyncio.sleep(.1)
                await w.press('button', '^(continue|try again)$', True)
                for _ in range(40):
                    if await w.sent(since, 'exportStart'):
                        break
                    if (at := await w.find(*COPY)) and not at['off'] and not at['rests']:
                        await w.mouse.click(at['x'], at['y'])
                    await asyncio.sleep(.05)
            elif at := await ready():
                await w.mouse.click(at['x'], at['y'])
            if await w.counted(since, 'exportStart', 1, 800) != 1:
                fault('lost press', f'the stick is in again, and going on sends {len(await w.sent(since, "exportStart"))} copies')
            await shut()
        elif case == 'stopped':
            await w.mouse.click(at['x'], at['y'])
            await asyncio.sleep(.5)
            if not await w.press('button', '^(cancel|stop)$', True):
                fault('lost press', 'no Stop while a copy runs')
            elif not await w.until("/cancelled|stopped/i.test(hands.message() ?? '') || null", 3000):
                fault('says nothing', 'the copy was stopped, and the window doesn’t say it')
            elif await w.js('!!pretend.sticks[0].had'):
                fault('wrong stick', 'the copy went on after Stop')
        else:
            await w.js("pretend.pull('GIG 32')")
            await asyncio.sleep(1)
            at = await w.find(*COPY)
            if at and not at['off']:
                await w.mouse.click(at['x'], at['y'])
                await asyncio.sleep(.1)
                if await w.sent(since, 'exportStart'):
                    fault('wrong stick', 'the chosen stick is pulled out while the sheet is open, the sheet chooses the other one by itself, and Copy then takes the songs off that one')
            await shut()
        if (await w.js('hands.truth()'))['decks'][0]['state'] != 'playing':
            fault('nobody asked', 'deck A stopped because of a copy')
        await w.settle(way=case)
        w.held('copies to a stick by hand')
    except Error as error:
        w.fault('stopped', str(error)[:160], 'Shared', case)
    finally:
        await w.close()


async def twice(run):
    """A double-click on “New playlist”, as an impatient hand does it, and Escape."""
    w = await Window(run, 'New playlist, a double-click').open(songs=60)
    try:
        before = len(await w.own())
        at = await w.find('button', NEW_LIST, True)
        if not at:
            return w.lacks('a new playlist', 'Window')
        await w.mouse.dblclick(at['x'], at['y'])
        await asyncio.sleep(.2)
        await w.keys.press('Escape')
        await asyncio.sleep(.3)
        if (n := len(await w.own()) - before):
            w.fault('nobody asked', f'a double-click on “New playlist” and then Escape leaves {n} empty playlist behind', 'Window', 'double-click on New playlist, Escape')
        else:
            w.held('double-clicks on New playlist that left nothing')
        await w.settle()
    except Error as error:
        w.fault('stopped', str(error)[:160], 'Shared')
    finally:
        await w.close()


async def places(run):
    """The folders by hand, while a deck plays: a double-click on Remove, a song without a file, and ⌘Z."""
    w = await Window(run, 'folders by hand').open(size=(1440, 900), songs=200)
    try:
        if not await w.js("!!pretend.answers.leave"):
            return w.lacks('the folders of the music', 'Music in')
        await w.put(0, 1)
        await w.press('button', '^play, deck a$', True)
        if not await w.press('button', '^edit folders', True):
            return w.fault('lost press', 'nothing opens the folders', 'Music in')
        await asyncio.sleep(.3)
        await w.settle(way='the folders are open')
        since = await w.mark()
        if at := await w.find('button', '^remove the folder', True):
            await w.mouse.dblclick(at['x'], at['y'])
            await asyncio.sleep(.2)
            if await w.sent(since, 'leave'):
                w.fault('nobody asked', 'a double-click on Remove takes the folder away without a question', 'Music in')
            else:
                w.held('folders that a double-click didn’t remove')
        await w.keys.press('Escape')
        await w.press('button', 'files? missing$', True)
        await asyncio.sleep(.3)
        # A song without a file is taken out twice as fast as the program answers, and comes back.
        gone = await w.js("[...app.songs.values()].filter(song => !song.available).map(song => song.id)")
        await w.js('hands.hold = {takeOut: 400}')
        since = await w.mark()
        if gone and (at := await w.find('button', '^remove (?!all|the )', True)) and not at['covered']:
            await w.mouse.dblclick(at['x'], at['y'])
            await asyncio.sleep(1.1)
            sent = await w.sent(since, 'takeOut')
            ids = [id for one in sent for id in one['args']['ids']]
            if len(ids) != len(set(ids)):
                w.fault('doubled', f'a double-click on “Remove” sends it {len(sent)} times for the same song. The real program refuses the second one, and its words take the place of “⌘Z brings it back”', 'Music in')
            await w.js("document.activeElement?.blur()")
            for _ in sent:
                await w.keys.press('Control+z')
                await asyncio.sleep(.2)
            if not await w.until('ids => ids.every(id => app.songs.has(id))', 2000, gone):
                w.fault('lost change', 'a song that was taken out doesn’t come back with ⌘Z', 'Music in')
            w.held('songs taken out and brought back')
        await w.js('hands.hold = {}')
        if (await w.js('hands.truth()'))['decks'][0]['state'] != 'playing':
            w.fault('nobody asked', 'deck A stopped while the folders were open', 'Music in')
        await w.keys.press('Escape')
        await asyncio.sleep(.1)
        await w.settle(way='after the folders')
    except Error as error:
        w.fault('stopped', str(error)[:160], 'Shared')
    finally:
        await w.close()


# ---------- 7. only the keyboard ----------

FOCUS = "(() => { const e = document.activeElement; return e && e !== document.body ? {name: e.getAttribute('aria-label') || e.textContent.trim() || e.placeholder || '', role: e.getAttribute('role') || e.tagName.toLowerCase(), ring: [e, document.getElementById(e.getAttribute('aria-activedescendant'))].some(e => e && (getComputedStyle(e).outlineStyle !== 'none' || getComputedStyle(e).boxShadow !== 'none'))} : null })()"


async def tab_to(w, test, most=140):
    """Tab until the name of the place that has the keyboard fits."""
    for _ in range(most):
        now = await w.js(FOCUS)
        if now and re.search(test, now['name'], re.I):
            return now
        await w.keys.press('Tab')
    return None


async def around(run):
    """Tab goes through the whole window. What it reaches, and whether each place can be seen."""
    w = await Window(run, 'Tab').open(songs=60)
    try:
        # The line about a missing file comes a moment after the songs, and Tab would have passed its place already.
        await w.until("() => !document.getElementById('missing')?.hidden", 3000)
        # Tab goes around once: what it reaches, and whether each place can be seen.
        reached, dark = [], set()
        for _ in range(170):
            await w.keys.press('Tab')
            now = await w.js(FOCUS)
            # Between the last and the first place, some browsers stop at the page itself.
            if not now:
                continue
            if reached[:2] == [*reached[-1:], now['name']] and len(reached) > 4:
                break
            reached.append(now['name'])
            if not now['ring']:
                dark.add(now['name'][:40])
        for name in sorted(dark):
            w.fault('no ring', f'nobody sees that “{name}” has the keyboard', 'Shared', 'press Tab until it is there')
        # The sidebar is one stop, and the arrows go on from there.
        if await tab_to(w, '^all music'):
            for _ in range(20):
                await w.keys.press('ArrowDown')
                if now := await w.js(FOCUS):
                    reached.append(now['name'])
            await w.open_list('All music')
        for one in await w.js('hands.controls()'):
            if one['role'] in ['button', 'slider', 'searchbox', 'listbox', 'combobox'] and not one['off'] and one['name'] not in reached and not one['row'] and not re.search('deck|^more for', one['name'], re.I):
                # Rows of a group can share one stop: then the arrows go on from there.
                if not any(part in one['name'] for part in reached):
                    w.fault('not by keyboard', f'Tab never reaches {one["role"]} “{one["name"][:40]}”', one['part'], 'press Tab')
        # A Mac passes these by, unless Keyboard navigation is on in its settings. No browser here can show that.
        if loose := await w.js('hands.loose()'):
            w.run.report.numbers.append('buttons without `tabindex="0"`, which Tab passes by on a Mac with ordinary settings (not tried on a Mac): ' + ', '.join(f'{part} {n}' for part, n in loose.items()))
        await w.settle()
    except Error as error:
        w.fault('stopped', str(error)[:160], 'Shared')
    finally:
        await w.close()


async def keyboard(run):
    """Two songs onto two decks and a mix of both, without the mouse. Every way is found by its name."""
    w = await Window(run, 'only the keyboard').open(songs=300)
    try:
        if not await tab_to(w, '^songs$'):
            return w.fault('not by keyboard', 'Tab never reaches the songs', 'Songs')
        for key, most in [('ArrowDown', 14), ('ArrowUp', 3)]:
            for n in range(1, most + 1):
                await w.keys.press(key)
            # The picked song is on the screen, and it is the right one.
            want = await w.js('n => [...app.songs.keys()][n]', 14 if key == 'ArrowDown' else 11)
            picked = await w.until("id => { const row = hands.rows().find(row => row.picked); return row && hands.idsOf(row.text).includes(id) }", 600, want)
            if not picked:
                w.fault('not by keyboard', f'{key} {most} times doesn’t show the right chosen song', 'Songs', f'Tab to the songs, press {key} {most} times')
            else:
                w.held('songs chosen with the arrows')
        for deck in [0, 1]:
            letter = 'AB'[deck]
            loads = lambda: w.until('deck => !!hands.truth().decks[deck]', 500, deck)
            for way in ['Shift+ArrowRight' if deck else 'Shift+ArrowLeft', 'Enter', 'Shift+Enter', letter.lower(), str(deck + 1), 'button']:
                if way == 'button':
                    if await tab_to(w, rf'(load|put).*(deck )?{letter}$|^{letter}$|load on deck {letter}', 40):
                        await w.keys.press('Enter')
                else:
                    await tab_to(w, '^songs$')
                    await w.keys.press(way)
                if await loads():
                    w.run.report.numbers.append(f'keyboard: {way} loads deck {letter}')
                    w.held('songs loaded with the keyboard')
                    break
            else:
                w.fault('not by keyboard', f'no key and no button that Tab reaches loads the chosen song on deck {letter}', 'Songs', 'Tab to the songs, then Enter, Shift+Enter, Shift+arrow, A, B, 1, 2, and buttons by name')
                await w.js('deck => app.load(deck, String(deck + 20))', deck)
                await loads()
        await w.settle()
        for deck in [1, 0]:
            letter = 'AB'[deck]
            if not await tab_to(w, rf'^(play|pause), deck {letter}'):
                w.fault('not by keyboard', f'Tab never reaches Play of deck {letter}', 'Decks')
                continue
            for key in ['Enter', ' ']:
                since = await w.mark()
                await w.keys.press(key)
                await asyncio.sleep(.15)
                got = [(one['args']['deck'], one['args']['press']) for one in await w.sent(since, 'mixPress')]
                if got != [(deck, 'play')]:
                    w.fault('not by keyboard', f'{"Space" if key == " " else key} on “Play, deck {letter}” sends {got or "nothing"}', 'Decks', f'the other deck was used last, Tab to Play of deck {letter}, press the key')
                else:
                    w.held('Play with a key')
        for name in ['Volume, deck A', 'Volume, deck B', 'High, deck A', 'Low, deck B']:
            if not await w.find('slider', name):
                w.lacks(f'“{name.split(",")[0]}” as a slider', 'Mixer')
                continue
            await tab_to(w, f'^{name}')
            for key in ['ArrowDown', 'ArrowUp', 'Home', 'End']:
                since, was = await w.mark(), await w.js('name => hands.stands(name)', name)
                await w.keys.press(key)
                await asyncio.sleep(.12)
                if not await w.sent(since, 'mixTurn') and not (was in [0, 1] and key != 'ArrowDown'):
                    w.fault('not by keyboard', f'{key} doesn’t move “{name}”', 'Mixer', f'Tab to {name}, press {key}')
                    break
            else:
                w.held('knobs moved with keys')
        # A button that isn't Play must do its own work with Space.
        if await tab_to(w, '^library$'):
            since = await w.mark()
            await w.keys.press(' ')
            await asyncio.sleep(.15)
            if await w.js('app.view') != 'music' or await w.sent(since, 'mixPress'):
                w.fault('not by keyboard', 'Space on the button “Library” doesn’t press it' + (', and plays a deck' if await w.sent(since, 'mixPress') else ''), 'Decks', 'Tab to Library, press Space')
        since = await w.mark()
        await w.press('searchbox', '^search', True)
        await w.keys.type('a b c')
        if [one for one in await w.sent(since) if CHANGES.match(one['op'])]:
            w.fault('nobody asked', 'a space in the search plays a deck', 'Songs', 'type “a b c” in the search')
        await w.settle()
    except Error as error:
        w.fault('stopped', str(error)[:160], 'Shared')
    finally:
        await w.close()


async def letters(run):
    """Words that are typed while a deck plays. A word goes to the decks or to the search, never half to each."""
    w = await Window(run, 'typed letters').open(songs=300)

    async def typing(words, where, way):
        """What the decks heard of a word, and what stands in the search."""
        await w.until('hands.truth().decks[0]?.state === "playing"', 200) or await w.press('button', '^(play|pause), deck a$', True)
        if not await w.until('hands.truth().decks[0]?.state === "playing"', 1500):
            w.fault('stopped', 'deck A doesn’t play, so nothing was tried', 'Breaker of hands', words)
            return
        await w.js('app.active = 0')
        await w.open_list('All music')
        row = (await w.rows(3))[2]
        await w.mouse.click(row['x'], row['y'])
        if way:
            await w.keys.press(way)
        since = await w.mark()
        await w.keys.type(words, delay=20)
        await asyncio.sleep(.1)
        touched = [f"{one['args']['press']} on deck {'AB'[one['args']['deck']]}" for one in await w.sent(since, 'mixPress')]
        typed = await w.js("document.querySelector('[type=search]')?.value ?? ''")
        if touched and (typed or way) or way and typed != words:
            w.fault('typed words', f'typing “{words}” in {where} sends {", ".join(touched) or "nothing"} while that deck plays, and the search has “{typed}”', 'Songs' if way else 'Decks', f'a deck plays, a song is chosen in the list, {way + ", " if way else ""}type {words}')
        else:
            w.held('words typed in the search that no deck heard' if way else 'words typed in the list that went whole to the decks or whole to the search')
        await w.press('searchbox', '^search', True)
        await w.keys.press('Control+a')
        await w.keys.press('Backspace')

    try:
        await w.put(0, 1)
        await w.put(1, 2)
        for words in ['late', 'nights', 'black', 'quiet', 'home', 'glow', 'dance', 'midnight', 'cold', 'take']:
            await typing(words, 'the list of songs', None)
            await typing(words, 'the search', 'Control+f')
        await w.settle()
    except Error as error:
        w.fault('stopped', str(error)[:160], 'Shared')
    finally:
        await w.close()


# ---------- would it see a fault? ----------

async def sabotaged(run, kind):
    """A window that is broken on purpose. The same robot must say so."""
    quiet, run.report, first = run.report, Report(), None
    for seed in [1, 2, 4]:
        w = Window(run, f'broken on purpose: {kind}')
        try:
            await w.open(songs=40, sabotage=kind)
            if kind == 'hangs':
                await quit_now(w, 'broken on purpose', 1200)
            elif kind == 'jumps back':
                at = await w.find('slider', 'Volume, deck A')
                await w.mouse.move(at['x'], at['y'])
                await w.mouse.down()
                await w.mouse.move(at['x'], at['top'] + at['h'] * .3)
                await w.mouse.up()
                if (await w.js("hands.drift('Volume, deck A', 400)"))['most'] > .012:
                    w.fault('jumps back', 'seen', 'Mixer')
            else:
                await Robot(w, seed, 14).play()
        except Error as error:
            w.fault('stopped', str(error)[:100], 'Shared')
        finally:
            await w.close()
        kinds = {key[0] for key in run.report.faults}
        # Another song on the deck than the hand chose was not asked for by anybody.
        if kind in kinds or (kind == 'wrong song' and kinds & {'nobody asked', 'lost press'}):
            first = seed
            break
    quiet.held[f'kinds of faults on purpose that were seen'] += bool(first)
    if not first:
        quiet.fault('self-test', 'blind', f'a window that is broken on purpose ({kind}) looked fine', 'Breaker of hands', f'--only self, {kind}')
    run.report = quiet


# ---------- all of it ----------

class Run:
    def __init__(self, options, engine, browser, folders, report):
        self.options, self.engine, self.browser, self.folders, self.report = options, engine, browser, folders, report
        self.program, self.shots, self.seen = options.program, options.shots, set()

    def folder(self, kind, real):
        return self.folders[kind + ('-real' if real else '')]


def folders(mac, to):
    """The window in four versions: with the pretend program or the pipes, and with ordinary or larger text."""
    found = {}
    for kind in ['plain', 'large', 'plain-real', 'large-real']:
        folder = to / kind
        folder.mkdir()
        for file in [*(mac / 'window').glob('*.css'), *(mac / 'window').glob('*.js')]:
            # A link to the old page is a file here.
            text = file.read_text()
            if kind.startswith('large') and file.suffix == '.css':
                text = re.sub(r'(font(?:-size)?:[^;}]*?)(\d+(?:\.\d+)?)px', lambda m: f'{m[1]}{float(m[2]) * 1.3:.2f}px', text)
            (folder / file.name).write_text(text)
        shutil.copy(HERE / 'break_hands.js', folder)
        page = (mac / 'window/index.html').read_text()
        if kind.endswith('real'):
            (folder / 'pretend.js').write_text(PIPE)
        else:
            shutil.copy(mac / 'tests/pretend.js', folder)
        assert '<script src="bridge.js"></script>' in page
        page = page.replace('<script src="bridge.js"></script>', '<script src="pretend.js"></script>\n<script src="bridge.js"></script>\n<script src="break_hands.js"></script>')
        (folder / 'index.html').write_text(page)
        found[kind] = folder
    return found


def attacks(run, o):
    """Every attack as (name, a function that begins it). `short` leaves the longest ones to GitHub."""
    found = []
    add = lambda group, name, start: found.append((group, name, start)) if not o.only or group in o.only else None
    for seed in o.seeds:
        add('robot', f'robot {seed}', lambda seed=seed: robot(run, seed, o.steps))
    add('robot', 'robot, slow', lambda: robot(run, o.seeds[0] + 1000, o.steps // 3, slow=80))
    for wait in [80, 500, 3000]:
        add('slow', f'slow {wait}', lambda wait=wait: slow(run, wait))
    add('refused', 'refused', lambda: refused(run))
    add('refused', 'first list', lambda: first_list(run))
    for count in [0, 1, 5000, 50000]:
        add('amount', f'{count} songs', lambda count=count: amount(run, count))
    add('names', 'names', lambda: names(run))
    for wait in [0, 400]:
        add('lists', f'playlists by hand {wait}', lambda wait=wait: lists(run, wait))
    for size, scale, folder, words in [((1180, 680), 1, 'plain', '1180x680'), ((1180, 760), 1, 'plain', '1180x760'), ((2560, 1440), 1, 'plain', '2560x1440'),
                                       ((1180, 760), 1, 'large', '1180x760 larger text'), ((1180, 680), 1, 'large', '1180x680 larger text'),
                                       ((1280, 720), 2, 'plain', '2560x1440 at 200 percent')]:
        add('sizes', words, lambda size=size, scale=scale, folder=folder, words=words: sizes(run, size, scale, folder, words))
    for case in STICKS:
        add('panels', f'copy to a stick: {case}', lambda case=case: copying(run, case))
    add('panels', 'New playlist, a double-click', lambda: twice(run))
    add('panels', 'folders by hand', lambda: places(run))
    add('keys', 'around with Tab', lambda: around(run))
    add('keys', 'keyboard', lambda: keyboard(run))
    add('keys', 'letters', lambda: letters(run))
    for case in QUITS:
        add('quit', case, lambda case=case: quitting(run, case))
    if o.only and 'self' in o.only:
        kinds = re.findall(r"^    '?([\w ]+)'?: \(\) => ", (HERE / 'break_hands.js').read_text(), re.M)
        for kind in kinds:
            # Its own run, because each one has a report of its own.
            add('self', kind, lambda kind=kind: sabotaged(Run(o, run.engine, run.browser, run.folders, run.report), kind))
    if Path(run.program).is_file() and not o.ref:
        for seed in o.seeds[:max(1, len(o.seeds) // 4)]:
            add('real', f'sorting {seed}', lambda seed=seed: sorting(run, seed))
            add('real', f'real robot {seed}', lambda seed=seed: real_robot(run, seed, o.steps))
        add('real', 'real quit', lambda: real_quit(run))
        add('real', 'real lists', lambda: real_lists(run))
    elif o.only and 'real' in o.only:
        run.report.missing.setdefault('the real program (it isn’t built here)', 'not tried')
    return found


async def shrink(run, bot, seed, slow, key, most=14):
    """The shortest list of actions that still shows the fault."""
    plan, tries, size = bot.done, 0, max(1, len(bot.done) // 2)
    while tries < most and size >= 1:
        for start in range(0, len(plan), size):
            if tries >= most:
                break
            less = plan[:start] + plan[start + size:]
            run.seen.clear()
            tries += 1
            await robot(run, seed, 0, less, slow, name='robot again')
            if less and any(found == key for _, found in run.seen):
                plan = less
                break
        else:
            size //= 2
    return plan


async def whole(o, engine, browser, made):
    """All attacks in one browser, and each one that found something once more. Returns the report."""
    start, report = time.monotonic(), Report()
    run, gate, bots = Run(o, engine, browser, made, report), asyncio.Semaphore(o.pages), {}

    async def one(group, name, begin):
        async with gate:
            begun = time.monotonic()
            ATTACK.set(name)
            try:
                bots[name] = await asyncio.wait_for(begin(), 100)
            except asyncio.TimeoutError:
                run.report.fault(name, 'stopped', f'{name} took more than 100 s', 'Breaker of hands', name)
            except Exception as error:
                # A part that isn't there yet must not end the whole run.
                run.report.fault(name, 'stopped', f'{type(error).__name__}: {str(error)[:200]}', 'Breaker of hands', name)
            if time.monotonic() - begun > 25:
                run.report.numbers.append(f'{name} took {time.monotonic() - begun:.0f} s')

    piece, pieces = map(int, o.part.split('/'))
    # With several branches, each machine takes some of the branches, and not some of the attacks.
    plan = attacks(run, o)[piece - 1::pieces] if len(o.ref) < 2 else attacks(run, o)
    tasks = {asyncio.create_task(one(*what)): what[1] for what in plan}
    # A run that is stopped from outside says nothing. This one says what it found, and what it had no time for.
    _, late = await asyncio.wait(tasks, timeout=o.most)
    for task in late:
        task.cancel()
        report.late.append(tasks[task])
    await asyncio.gather(*tasks, return_exceptions=True)
    if report.faults and not o.shrink and not o.once and not late:
        run.report, gate = Report(), asyncio.Semaphore(max(1, o.pages // 2))
        names = {fault['plan'] for fault in report.faults.values()}
        await asyncio.gather(*[one(*what) for what in plan if what[1] in names])
        for key, what in report.faults.items():
            what['again'] = key in run.report.faults
    for key, what in report.faults.items():
        bot = bots.get(what['plan'])
        if o.shrink and isinstance(bot, Robot):
            shorter = await shrink(run, bot, int(re.search(r'\d+', what['plan'])[0]), 0, key)
            what['way'] = f'{bot.where}, only: ' + '; '.join(' '.join(map(str, step)) for step in shorter)
    report.took, report.count = time.monotonic() - start, len(plan)
    return report


def together(refs):
    """All branches in one commit that no branch has, and what stands in the way of that."""
    git = lambda *args: subprocess.run(['git', *args], cwd=HERE, capture_output=True, text=True)
    at, words = refs[0], []
    for ref in refs[1:]:
        merged = git('merge-tree', '--write-tree', '--name-only', '--no-messages', at, ref)
        tree, *files = merged.stdout.split('\n\n')[0].split()
        if merged.returncode:
            words.append(f'{ref} doesn’t fit with the ones before it in {", ".join(files) or merged.stderr.strip()[:200]}')
            merged = git('merge-tree', '--write-tree', '--name-only', '--no-messages', '-X', 'theirs', at, ref)
            if merged.returncode:
                words[-1] += '. It is left out'
                continue
            tree = merged.stdout.split()[0]
        at = git('-c', 'user.name=break_hands', '-c', 'user.email=break_hands@localhost', 'commit-tree', tree, '-p', at, '-p', ref, '-m', 'All parts together').stdout.strip()
    return at, words


def show(engine, report, faults):
    print(f'\n== {engine}: {report.count} attacks in {report.took:.0f} s, {len(faults)} faults')
    for what in sorted(faults.values(), key=lambda what: (what['part'], what['kind'])):
        again = {True: 'again: yes', False: 'again: no', None: 'again: not tried'}[what['again']]
        print(f"[{what['part']}] {what['kind']}: {what['what']}\n    {what['times']}×, {again}. {what['attack']}. {what['way'][:420]}")
        for more in list(what['also'])[:5]:
            print('    also:', more)
        if len(what['also']) > 5:
            print(f"    and {len(what['also']) - 5} more like it")
    if report.late:
        print('NOT TRIED, no time left:', ', '.join(report.late))
    for what, part in report.missing.items():
        print(f'[{part}] not there yet: {what}')
    for words in report.numbers:
        print('  ', words)
    print('   held:', ', '.join(f'{n:,} {what}' for what, n in report.held.most_common()), flush=True)


def options():
    ask = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ask.add_argument('--mac', type=Path, default=HERE.parent, help='the folder `mac` to break')
    ask.add_argument('--ref', default='', help='take the window of these branches from git: names with commas, `together` for all pushed t3/mac-* merged in one, `now` for the same without a look at the common state, or `all` for each of them and together')
    ask.add_argument('--browser', default='chromium,webkit')
    ask.add_argument('--only', type=lambda text: text.split(','), help='robot, slow, refused, amount, names, lists, sizes, panels, keys, quit, real, and self: does it see a window that is broken on purpose?')
    ask.add_argument('--seeds', default='1-2', type=lambda text: [n for piece in text.split(',') for n in range(int(piece.split('-')[0]), int(piece.split('-')[-1]) + 1)])
    ask.add_argument('--steps', type=int, default=40)
    ask.add_argument('--part', default='1/1', help='2/3 is the second third of the work, for three machines')
    ask.add_argument('--pages', type=int, default=3, help='how many windows at the same time in each browser')
    ask.add_argument('--program', default=os.getenv('DECKS_PROGRAM') or HERE.parent / 'target/debug/decks-prep')
    ask.add_argument('--shots', type=Path, help='a folder for pictures')
    ask.add_argument('--shrink', action='store_true', help='look for the shortest way to each fault of the robot')
    ask.add_argument('--most', type=float, help='stop after so many seconds in each branch, and say what was not tried')
    ask.add_argument('--once', action='store_true', help='don’t try each fault again')
    ask.add_argument('--say', action='store_true', help='print what the robot did')
    o = ask.parse_args()
    if o.ref in ['all', 'together', 'now']:
        every, o.ref_only = o.ref == 'all', o.ref == 'now'
        names = subprocess.run(['git', 'for-each-ref', '--format=%(refname:short)', 'refs/remotes/origin/t3/mac-*'], cwd=HERE, capture_output=True, text=True, check=True).stdout.split()
        has = lambda ref: not subprocess.run(['git', 'cat-file', '-e', ref + ':mac/window/core.js'], cwd=HERE, capture_output=True).returncode
        o.ref = [ref for ref in names if '/mac-break' not in ref and has(ref)]
        o.ref.sort(key=lambda ref: ref != 'origin/t3/mac-app')
        # What the joiner put together already is the best beginning, because every conflict in it is solved.
        joined = 'origin/export-check/window/team'
        o.together = [joined, *o.ref] if has(joined) else o.ref
        # A branch without anything new in the window looks like the common state.
        new = lambda ref: subprocess.run(['git', 'diff', '--quiet', f'{o.ref[0]}...{ref}', '--', ':/mac/window', ':/mac/tests/pretend.js'], cwd=HERE, capture_output=True).returncode
        o.ref = ['together'] if o.ref_only else [o.ref[0], *(filter(new, o.ref[1:]) if every else []), 'together']
        piece, pieces = map(int, o.part.split('/'))
        # Every machine needs the common state, to say what a branch changes.
        o.ref = o.ref[:1] + o.ref[1:][piece - 1::pieces] if every else o.ref
    else:
        o.ref = [ref for ref in o.ref.split(',') if ref]
    if o.shots:
        o.shots.mkdir(parents=True, exist_ok=True)
    return o


async def main():
    o, began, failed, common = options(), time.monotonic(), 0, {}
    with tempfile.TemporaryDirectory(prefix='break-hands-') as tmp:
        async with async_playwright() as pw:
            browsers = {}
            for engine in o.browser.split(','):
                kind, more = getattr(pw, engine), {}
                if engine == 'chromium':
                    chrome = os.getenv('DECKS_CHROMIUM') or ('/usr/bin/google-chrome' if not Path(kind.executable_path).exists() and Path('/usr/bin/google-chrome').exists() else None)
                    more = {'executable_path': chrome} if chrome else {}
                try:
                    browsers[engine] = await kind.launch(**more)
                except Error as error:
                    print(f'NOT TRIED in {engine}, it doesn’t start here: {str(error).strip().splitlines()[0]}')
            for n, ref in enumerate(o.ref or [None]):
                place = Path(tmp) / str(n)
                place.mkdir()
                mac = o.mac
                if ref:
                    named, words = ref, []
                    if ref == 'together':
                        ref, words = together(o.together)
                    files = subprocess.run(['git', 'archive', ref, 'mac/window', 'mac/ui', 'mac/tests/pretend.js'], cwd=HERE.parents[1], capture_output=True, check=True).stdout
                    subprocess.run(['tar', '-x', '-C', place], input=files, check=True)
                    mac = place / 'mac'
                    commit = subprocess.run(['git', 'log', '-1', '--format=%h %s', ref], cwd=HERE, capture_output=True, text=True).stdout.strip()
                    print(f'\n######## {named}, {commit}', *words, sep='\n   ')
                (place / 'pages').mkdir()
                made = folders(mac, place / 'pages')
                reports = await asyncio.gather(*[whole(o, engine, browser, made) for engine, browser in browsers.items()])
                for engine, report in zip(browsers, reports):
                    faults, old = report.faults, common.get(engine)
                    if old is None:
                        common[engine] = report
                    else:
                        faults = {key: what for key, what in faults.items() if key not in old.faults}
                        print(f'\n{engine}: {len(report.faults) - len(faults)} faults of {o.ref[0]} are here too. Gone here: '
                              + ('; '.join(f'[{what["part"]}] {what["kind"]}, {what["what"][:90]}' for key, what in old.faults.items() if key not in report.faults) or 'none'))
                    # What was not tried is no success.
                    failed += len(faults) + len(report.late)
                    show(engine, report, faults)
            for browser in browsers.values():
                await browser.close()
    print(f'\n{time.monotonic() - began:.0f} s in all, {failed} faults')
    return 1 if failed or not browsers else 0


if __name__ == '__main__':
    sys.exit(asyncio.run(main()))
