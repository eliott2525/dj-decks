"""Attacks on the Mix page with the pretend catalog of list.py. Prints what happens; nothing here is a pass or a fail by itself."""
import os
from pathlib import Path
import sys
import traceback
from playwright.sync_api import sync_playwright
from list import STUB, PAGE

OUT = Path(os.getenv('DECKS_PICTURES', '/tmp'))
HOLD = "return new Promise(done => window.loads.push(ok => { if (ok) put(args.deck, args.id); done(ok) }))"
THEN = "if (result instanceof Promise) result.then(result => answer({result}))"
STATE = "    window.states++\n"
STUB = STUB.replace("tracks[4].grid = null", "window.tracks = tracks; tracks[4].grid = null", 1)
assert HOLD in STUB and THEN in STUB and STATE in STUB
STUB = STUB.replace(HOLD, "return new Promise((done, fail) => window.loads.push(ok => ok instanceof Error ? fail(ok) : (ok && put(args.deck, args.id), done(ok))))")
STUB = STUB.replace(THEN, """if (result instanceof Promise) result.then(result => answer({result}), error => answer({error:error.message}))""")
STUB = STUB.replace(STATE, STATE + """
    if (window.dead) throw Error('The decks stopped. Reopen Decks to continue.')
    if (window.hung) return new Promise(() => {})
    if (window.slow && !window.inSlow) return new Promise(done => setTimeout(() => {
        window.inSlow = true; const s = mixes('mixState'); window.inSlow = false; window.states--; done(s) }, window.slow))
""")


class P:
    def __init__(self, browser, theme, size=(1200, 740), scale=1, init=''):
        self.context = browser.new_context(viewport={'width': size[0], 'height': size[1]}, color_scheme=theme,
                                           device_scale_factor=scale)
        self.page = self.context.new_page()
        self.page.set_default_timeout(4000)
        self.errors = []
        self.page.on('pageerror', lambda e: self.errors.append(str(e)))
        if init:
            self.page.add_init_script(init)
        self.page.add_init_script(STUB)
        self.page.goto(PAGE)
        self.page.wait_for_timeout(200)

    def mix(self):
        self.page.locator('#mixView').click()
        self.page.wait_for_timeout(100)

    def named(self, label):
        return self.page.locator(f'[aria-label="{label}"]')

    def asks(self, press=None):
        all = self.page.evaluate('window.asks')
        return [a for op, a in all if op == 'mixPress' and (press is None or a['press'] == press)]

    def close(self):
        if self.errors:
            print('   page errors:', self.errors)
        self.context.close()


ATTACKS = []


def attack(f):
    ATTACKS.append(f)
    return f


@attack
def tempo_beyond_ten(b, theme, name):
    p = P(b, theme); p.mix()
    p.page.evaluate("tracks[40].grid = {first:1.5, bpm:128, bar:true}; tracks[41].grid = {first:1.5, bpm:113, bar:true}; put(0,'40'); put(1,'41')")
    p.page.wait_for_timeout(100)
    p.named('Match tempo of deck B').click(); p.page.wait_for_timeout(200)
    out = p.page.locator('.keys output').last
    t = p.named('Tempo of deck B')
    print('   after Match:', out.text_content(), 'valuenow', t.get_attribute('aria-valuenow'), 'max', t.get_attribute('aria-valuemax'))
    p.page.screenshot(path=str(OUT / f'attack-{theme}-tempo13.png'))
    t.focus(); p.page.keyboard.press('Alt+ArrowUp'); p.page.wait_for_timeout(200)
    print('   after one small step FASTER (Alt+Up):', out.text_content(), p.asks('tempo')[-1])
    p.named('Match tempo of deck B').click(); p.page.wait_for_timeout(200)
    box = t.bounding_box(); x, y = box['x'] + box['width'] - 8, box['y'] + 14
    p.page.mouse.move(x, y); p.page.mouse.down(); p.page.mouse.move(x + 1, y); p.page.mouse.up(); p.page.wait_for_timeout(200)
    print('   after dragging 1 pixel to the right:', out.text_content())
    p.close()


@attack
def half_time(b, theme, name):
    p = P(b, theme); p.mix()
    p.page.evaluate("tracks[40].grid = {first:1.5, bpm:87, bar:true}; tracks[41].grid = {first:1.5, bpm:174, bar:true}; put(0,'40'); put(1,'41')")
    p.page.wait_for_timeout(100)
    print('   87 and 174:', p.page.locator('.say').last.text_content(), p.named('Match tempo of deck B').is_disabled())
    p.close()


@attack
def dead_program(b, theme, name):
    for how in ['dead', 'hung']:
        p = P(b, theme); p.mix()
        p.page.evaluate("put(0,'40',{position:20}); go(0,true)"); p.page.wait_for_timeout(300)
        p.page.evaluate(f'window.{how} = true; window.states = 0')
        a = p.page.locator('.deckInfo span').first.text_content()
        p.page.wait_for_timeout(5000)
        z = p.page.locator('.deckInfo span').first.text_content()
        print('  ', how, 'for 5 s: time', a, '->', z, '| button', p.page.locator('[data-key=play]').first.get_attribute('aria-label'),
              '| note', p.page.locator('#note').is_visible() and p.page.locator('#note span').text_content(),
              '| hearing', p.page.locator('#hearing').text_content(), '| asked', p.page.evaluate('window.states'))
        p.page.screenshot(path=str(OUT / f'attack-{theme}-{how}.png'))
        p.close()


@attack
def slow_program(b, theme, name):
    p = P(b, theme); p.mix()
    p.page.evaluate("put(0,'40',{position:20}); go(0,true); window.slow = 400; window.states = 0")
    p.page.wait_for_timeout(300)
    low = p.named('Low, deck A'); box = low.bounding_box()
    p.page.mouse.move(box['x'] + 10, box['y'] + 10); p.page.mouse.down()
    seen = []
    for i in range(20):
        p.page.mouse.move(box['x'] + 10, box['y'] + 10 + 3 * i); p.page.wait_for_timeout(30)
    p.page.mouse.up()
    for i in range(20):
        seen.append(low.get_attribute('aria-valuenow')); p.page.wait_for_timeout(60)
    print('   answers take 400 ms: knob after release', sorted(set(seen)), 'asked', p.page.evaluate('window.states'))
    p.close()


@attack
def lost_pointerup(b, theme, name):
    p = P(b, theme); p.mix(); p.page.evaluate("put(0,'40'); go(0,true)"); p.page.wait_for_timeout(100)
    # What a Mac does on ctrl-click: button 0 with ctrlKey, then a menu that swallows the release.
    r = p.page.evaluate("""async () => {
        const wait = ms => new Promise(d => setTimeout(d, ms))
        const cue = document.querySelector('[aria-label="Cue, deck A"]'), low = document.querySelector('[aria-label="Fader, deck A"]')
        cue.setPointerCapture = low.setPointerCapture = () => {}
        const ev = (t, o) => new PointerEvent(t, {bubbles:true, cancelable:true, pointerId:1, ...o})
        cue.dispatchEvent(ev('pointerdown', {button:0, buttons:1, ctrlKey:true}))
        const shown = cue.dispatchEvent(new MouseEvent('contextmenu', {bubbles:true, cancelable:true, ctrlKey:true}))
        await wait(300)
        const cueState = window.asks.filter(a => a[1]?.press?.startsWith('cue')).map(a => a[1].press)
        low.dispatchEvent(ev('pointerdown', {button:0, buttons:1, ctrlKey:true, clientY:300}))
        await wait(300)
        // The hand moves with no button down.
        for (let i = 0; i < 20; i++) low.dispatchEvent(ev('pointermove', {button:-1, buttons:0, clientY:300 + i * 4}))
        await wait(300)
        return {menuShown: shown, cue: cueState, fader: low.getAttribute('aria-valuetext')}
    }""")
    print('   ctrl-click whose release goes to the menu:', r)
    p.close()


@attack
def chords(b, theme, name):
    p = P(b, theme); p.mix(); p.page.evaluate("put(0,'40')"); p.page.wait_for_timeout(100)
    cue = p.named('Cue, deck A'); cue.hover()
    m = p.page.mouse
    m.down(); m.down(button='right'); m.up(); p.page.wait_for_timeout(150)
    print('   left+right down, left up:', [a['press'] for a in p.asks()], end=' ')
    m.up(button='right'); p.page.wait_for_timeout(150)
    print('then right up:', [a['press'] for a in p.asks()])
    p.page.evaluate('window.asks = []')
    m.down(button='right'); p.page.wait_for_timeout(100); m.up(button='right')
    print('   right click only:', p.asks())
    # Out of the window
    p.page.evaluate('window.asks = []')
    m.down(); m.move(-50, -50); m.move(3000, 3000); m.up(); p.page.wait_for_timeout(150)
    print('   dragged out of the window:', [a['press'] for a in p.asks()])
    p.page.evaluate('window.asks = []')
    cue.hover(); m.down(); p.page.keyboard.press('Shift+ArrowRight'); p.page.wait_for_timeout(100)
    print('   while Cue is held, another load; asks', p.page.evaluate('window.asks.map(a => a[0] + (a[1]?.press ?? ""))'))
    m.up()
    # Keyboard: hold with Space, second key Enter, release one
    p.page.evaluate('window.asks = []')
    cue.focus(); k = p.page.keyboard
    k.down('Enter'); k.down(' '); k.up(' '); p.page.wait_for_timeout(80)
    print('   Enter and Space, one let go:', [a['press'] for a in p.asks()]); k.up('Enter')
    p.page.evaluate('window.asks = []')
    k.down(' '); k.press('Tab'); p.page.wait_for_timeout(80); k.up(' '); p.page.wait_for_timeout(80)
    print('   Space held, Tab, let go:', [a['press'] for a in p.asks()], 'focus', p.page.evaluate('document.activeElement.ariaLabel'))
    for key in [' ', 'Enter']:
        p.page.evaluate('window.asks = []')
        p.page.locator('[data-key=play]').first.focus(); k.down(key); k.down(key); k.down(key); k.up(key); p.page.wait_for_timeout(100)
        print('   Play by', repr(key), 'with repeats:', len(p.asks('play')))
        p.page.evaluate('window.asks = []')
        p.page.locator('[data-key=loop]').first.focus(); k.press(key); p.page.wait_for_timeout(100)
        p.page.locator('[data-key=lock]').first.focus(); k.press(key); p.page.wait_for_timeout(100)
        print('   Loop and Key lock by', repr(key), [a['press'] for a in p.asks()])
    p.close()


@attack
def held_over_changes(b, theme, name):
    p = P(b, theme); p.mix(); p.page.evaluate("put(0,'40')"); p.page.wait_for_timeout(100)
    m = p.page.mouse
    p.named('Cue, deck A').hover(); m.down(); p.page.wait_for_timeout(50)
    p.page.locator('#prepareView').focus(); p.page.keyboard.press('Enter'); p.page.wait_for_timeout(150)
    print('   Prepare while Cue is held:', [a['press'] for a in p.asks()], p.page.locator('#mix').is_visible()); m.up()
    p.mix(); p.page.evaluate('window.asks = []; window.unsaved = true')
    p.named('Cue, deck A').hover(); m.down(); p.page.wait_for_timeout(50)
    print('   quit refused while Cue is held:', p.page.evaluate('window.decksBeforeQuit()'), [a['press'] for a in p.asks()], end=' ')
    m.up(); p.page.wait_for_timeout(150); print('after the hand lets go:', [a['press'] for a in p.asks()])
    low = p.named('Fader, deck A'); low.hover(); m.down()
    p.page.locator('#prepareView').focus(); p.page.keyboard.press('Enter'); p.page.wait_for_timeout(100); m.up()
    p.page.wait_for_timeout(100); p.page.locator('#mixView').focus(); p.page.keyboard.press('Enter'); p.page.wait_for_timeout(150)
    v = low.get_attribute('aria-valuenow'); box = low.bounding_box()
    m.move(box['x'] + 5, box['y'] + 5); m.move(box['x'] + 5, box['y'] + 60, steps=5); p.page.wait_for_timeout(100)
    print('   fader held over a view switch: before', v, 'after moving without a button', low.get_attribute('aria-valuenow'))
    p.close()


@attack
def stale_words(b, theme, name):
    p = P(b, theme); p.mix(); p.page.evaluate("put(0,'40'); go(0,true)")
    p.page.evaluate("desk.note = {number:1, text:'Sound moved from Sound card to Headphones. You hear the room again, without Cue.'}")
    p.page.wait_for_timeout(150)
    p.page.get_by_role('button', name='Headphones mix', exact=True).click(); p.page.wait_for_timeout(2000)
    print('   note:', p.page.locator('#note span').text_content(), '| visible', p.page.locator('#note').is_visible(),
          '| hearing:', p.page.locator('#hearing').text_content())
    p.page.set_viewport_size({'width': 960, 'height': 560}); p.page.wait_for_timeout(150)
    p.page.screenshot(path=str(OUT / f'attack-{theme}-stale-note.png'))
    # Reconnected output: does "The sound output is gone, so both decks are paused" stay while it plays again?
    p.page.evaluate("desk.note = {number:2, text:'The sound output is gone, so both decks are paused. No sound output is connected.'}")
    p.page.wait_for_timeout(1500)
    print('   deck A plays, output there, note:', p.page.locator('#note span').text_content(), p.page.locator('#note').is_visible())
    p.close()


@attack
def load_error_behind_prepare(b, theme, name):
    p = P(b, theme); p.mix(); p.page.evaluate("put(1,'30'); window.holdLoads = true")
    p.named('Load Étude 0002 on deck A').click(); p.page.wait_for_timeout(100)
    p.page.locator('#prepareView').click()
    p.page.evaluate("window.loads[0](Error('This file cannot be opened. Reconnect its disk and rescan.'))")
    p.page.wait_for_timeout(300)
    print('   in Prepare, notice visible:', p.page.locator('#notice').is_visible())
    p.page.evaluate("put(0,'31')"); p.page.wait_for_timeout(7600)
    p.mix(); p.page.wait_for_timeout(300)
    print('   back in Mix 8 s later:', repr(p.page.locator('.say').first.text_content()), p.page.locator('.deckInfo strong').first.text_content())
    p.close()


@attack
def restart_in_prepare(b, theme, name):
    p = P(b, theme, init="window.pausedDeck = true")
    p.page.add_init_script("put(0,'40')")
    p.page.goto(PAGE); p.page.wait_for_timeout(400)
    print('   a page that restarts with a paused deck, from Prepare, shows Mix:', p.page.locator('#mix').is_visible())
    p.close()


@attack
def keyboard_only(b, theme, name):
    p = P(b, theme); p.mix(); p.page.evaluate("put(0,'40'); put(1,'41')"); p.page.wait_for_timeout(100)
    p.page.locator('#search').focus()
    order = []
    for _ in range(60):
        p.page.keyboard.press('Tab')
        order.append(p.page.evaluate("""() => { const e = document.activeElement, s = getComputedStyle(e)
            return [(e.ariaLabel || e.textContent.trim().slice(0, 30) || e.id), s.outlineStyle !== 'none' && s.outlineWidth] }"""))
        if order[-1][0] == 'Tracks': break
    print('   tab order from the search:', order)
    print('   without a name:', p.page.evaluate("""() => Array.from(document.querySelectorAll('#mix button, #mix [role], #mix select')).filter(e =>
        e.checkVisibility?.() !== false && !e.ariaLabel && !e.getAttribute('aria-labelledby') && !e.textContent.trim() && !e.labels?.length).map(e => e.outerHTML.slice(0,120))"""))
    # Typing and arrows with the focus on a control
    p.named('Fader, deck B').focus(); p.page.keyboard.press('Shift+ArrowUp'); p.page.keyboard.press('ArrowUp'); p.page.wait_for_timeout(100)
    print('   fader B after Shift+Up and Up:', p.named('Fader, deck B').get_attribute('aria-valuetext'))
    before = p.page.locator('.row[aria-selected=true]').get_attribute('data-id')
    p.page.evaluate('window.asks = []'); p.page.keyboard.press('Shift+ArrowRight'); p.page.wait_for_timeout(100)
    print('   Shift+Right on fader B:', p.page.evaluate("window.asks.filter(a => a[0] === 'mixLoad')"), 'row', before)
    p.named('Cue, deck A').focus(); p.page.keyboard.press('ArrowDown'); p.page.wait_for_timeout(50)
    print('   Down on the Cue button: focus', p.page.evaluate('document.activeElement.id'), 'row', p.page.locator('.row[aria-selected=true]').get_attribute('data-id'))
    p.close()


CONTRAST = """() => {
    const parse = c => { const m = c.match(/[\\d.]+/g).map(Number); return c.startsWith('color(srgb') ? [m[0]*255,m[1]*255,m[2]*255,m[3]??1] : [m[0],m[1],m[2],m[3]??1] }
    const over = (a, b) => [0,1,2].map(i => a[i]*a[3] + b[i]*(1-a[3])).concat(1)
    const lum = c => { const f = c.slice(0,3).map(v => { v/=255; return v<=.03928? v/12.92 : ((v+.055)/1.055)**2.4 }); return .2126*f[0]+.7152*f[1]+.0722*f[2] }
    const found = new Map()
    for (const root of document.querySelectorAll('#mix, .loads, #playingDecks')) for (const e of [root, ...root.querySelectorAll('*')]) {
        const own = Array.from(e.childNodes).filter(n => n.nodeType === 3 && n.data.trim()).map(n => n.data.trim()).join(' ')
        if (!own || !e.getClientRects().length || e.tagName === 'OPTION') continue
        const chain = []; let opacity = 1
        for (let x = e; x; x = x.parentElement) { const s = getComputedStyle(x); chain.push(parse(s.backgroundColor)); opacity *= +s.opacity }
        let bg = [255,255,255,1]; for (const c of chain.reverse()) bg = over(c, bg)
        const fg = parse(getComputedStyle(e).color); fg[3] *= opacity
        const [x, y] = [lum(over(fg, bg)), lum(bg)].sort((a,b) => b-a)
        const ratio = (x+.05)/(y+.05), off = e.closest('button:disabled, [aria-disabled=true]')
        if (ratio < 4.5) found.set(own.slice(0,40) + (off ? ' (disabled)' : ''), [+ratio.toFixed(2), getComputedStyle(e).fontSize])
    }
    return Object.fromEntries(found)
}"""


@attack
def contrast(b, theme, name):
    p = P(b, theme); p.mix()
    print('   under 4.5, no tracks:', p.page.evaluate(CONTRAST))
    p.page.evaluate("put(0,'40'); put(1,'41'); go(0,true); desk.controls.cue[1] = 1; desk.listen = 'phones'; desk.note = {number:1,text:'A note that must be read.'}; desk.meters.roomHeld = .5")
    p.page.locator('.loads button').nth(5).click(); p.page.wait_for_timeout(200)
    print('   under 4.5, playing:', p.page.evaluate(CONTRAST))
    p.close()


@attack
def layouts(b, theme, name):
    p = P(b, theme); p.mix()
    p.page.evaluate("""tracks[40].seconds = 12000; tracks[40].title = tracks[41].title = 'WWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWW'; tracks[40].grid = {first:0, bpm:299.99, bar:true}
        put(0,'40',{seconds:12000, decoded:12000, loop:{start:0,end:.01,beats:1/32}}); put(1,'41',{loop:{start:0,end:100,beats:512}, tempo:.16}); go(0,true)
        desk.decks[0].grid = {first:0, bpm:299.99, bar:true}
        desk.output = {...desk.output, name:'An output with a very long name that nobody would choose for a sound card, but it happens'}""")
    p.page.wait_for_timeout(200)
    look = """() => { const bad = []
        for (const e of document.querySelectorAll('#mix *')) {
            if (!e.clientWidth || ['CANVAS','path'].includes(e.tagName) || e.closest('.tape')) continue
            const b = e.getBoundingClientRect(), s = getComputedStyle(e)
            if (b.right > innerWidth + 1 || b.bottom > innerHeight + 1) bad.push(['outside', e.ariaLabel || e.className || e.id])
            if (e.scrollWidth > e.clientWidth + 1 || (e.scrollHeight > e.clientHeight + 2 && s.overflow !== 'visible')) bad.push(['cut' + (s.textOverflow === 'ellipsis' ? ' …' : ''), (e.ariaLabel || e.id || e.className || e.tagName) + ': ' + e.textContent.trim().slice(0,24), e.scrollWidth, e.clientWidth])
        }
        const l = document.querySelector('#list'); return {bad, list: l.clientHeight, rows: (l.clientHeight / 52).toFixed(1), mix: document.querySelector('#mix').clientHeight} }"""
    for size in [(960, 560), (1080, 600), (1081, 600), (1200, 740), (2560, 1300), (3440, 1300)]:
        p.page.set_viewport_size({'width': size[0], 'height': size[1]}); p.page.wait_for_timeout(200)
        print('  ', size, p.page.evaluate(look))
        p.page.screenshot(path=str(OUT / f'attack-{theme}-extreme-{size[0]}.png'))
    # Everything at once in the smallest window
    p.page.set_viewport_size({'width': 960, 'height': 560})
    p.page.evaluate("""() => { desk.listen='split'; desk.note = {number:5, text:'Sound moved from Test interface with a long name to Test headphones with a long name. You hear the room again, without Cue.'}
        decks.receive // progress as the program sends it
        window.dispatchEvent(new CustomEvent('decks-audio-error', {detail:'This is a long message of the page about something that went wrong while a file was read. '.repeat(3)})) }""")
    p.page.evaluate("document.querySelector('#progress').hidden = false")
    p.page.wait_for_timeout(200)
    print('   notice, progress, note and warning at 960:', p.page.evaluate(look))
    p.page.screenshot(path=str(OUT / f'attack-{theme}-crowded-960.png'))
    p.close()


MEASURE = """async ({drag}) => {
    const gaps = [], work = []; let last = performance.now(), on = true
    const tick = t => { const n = performance.now(); gaps.push(n - last); last = n; if (on) requestAnimationFrame(tick) }
    requestAnimationFrame(tick)
    const input = document.querySelector('#search'), words = ['e','et','etu','etude','etude 1','etude 10','etude 100','','x','']
    const start = performance.now(); let i = 0, typed = []
    while (performance.now() - start < 4000) {
        await new Promise(d => setTimeout(d, 100))
        const a = performance.now(); input.value = words[i++ % words.length]; input.dispatchEvent(new Event('input')); typed.push(performance.now() - a)
        if (drag) { const s = document.querySelector('[aria-label="Tempo of deck B"]'); s.dispatchEvent(new KeyboardEvent('keydown', {key: i % 20 < 10 ? 'ArrowUp' : 'ArrowDown', bubbles:true, cancelable:true})) }
    }
    on = false; const s = a => a.sort((x,y) => x-y), q = (a, p) => +a[Math.min(a.length-1, Math.floor(a.length*p))].toFixed(1)
    s(gaps); s(typed); return {frames: Math.round(gaps.length/4) + '/s', gap50: q(gaps,.5), gap95: q(gaps,.95), gap99: q(gaps,.99), worst: q(gaps,1), typing: [q(typed,.5), q(typed,1)], cpu: 0}
}"""
WORK = """const real = window.requestAnimationFrame.bind(window); window.frameTimes = []
window.requestAnimationFrame = draw => real(time => { const s = performance.now(); draw(time); window.frameTimes.push(performance.now() - s) })"""


@attack
def cost(b, theme, name):
    for size, scale in [((1200, 740), 2), ((2560, 1300), 1), ((2560, 1300), 2)]:
        p = P(b, theme, size, scale, WORK); p.mix()
        p.page.evaluate("put(0,'40',{position:20}); put(1,'41',{position:25}); go(0,true); go(1,true)"); p.page.wait_for_timeout(300)
        for drag in [False, True]:
            p.page.evaluate('window.frameTimes = []')
            r = p.page.evaluate(MEASURE, {'drag': drag})
            w = p.page.evaluate("() => { const f = frameTimes.sort((a,b) => a-b); return [f.length, f.reduce((a,b)=>a+b,0)/f.length, f[Math.floor(f.length*.99)], f.at(-1)].map(n => +n.toFixed(1)) }")
            print('  ', size, 'x', scale, 'tempo moving' if drag else 'typing', r, '| work per frame [n, mean, 99%, worst]', w)
        p.close()


@attack
def meters_and_knobs(b, theme, name):
    p = P(b, theme); p.mix(); p.page.evaluate("put(0,'40'); go(0,true); desk.controls.low[0] = -1; desk.controls.mid[0] = .004")
    p.page.wait_for_timeout(200)
    print('   low at -1:', p.named('Low, deck A').get_attribute('aria-valuetext'), '| mid +.004:', p.named('Mid, deck A').get_attribute('aria-valuetext'))
    f = p.named('Fader, deck A'); f.dblclick(); p.page.wait_for_timeout(100); print('   double-click on the fader:', f.get_attribute('aria-valuetext'))
    box = f.bounding_box(); p.page.mouse.click(box['x'] + 10, box['y'] + box['height'] - 10); p.page.wait_for_timeout(100)
    print('   click at the bottom of the fader:', f.get_attribute('aria-valuetext'))
    # Hold it still: another hand (the program) moves the knob while gripped, then let go
    p.close()


@attack
def prepare_same(b, theme, name):
    """What Prepare looks and costs like with decks loaded behind it."""
    p = P(b, theme, (960, 560)); 
    p.page.screenshot(path=str(OUT / f'attack-{theme}-prepare-960.png'))
    print('   header at 960:', p.page.evaluate("['heading','quantity','views','undo','listen','find'].map(i => { const r = document.getElementById(i).getBoundingClientRect(); return [i, Math.round(r.x), Math.round(r.right)] })"))
    p.mix(); p.page.evaluate("put(0,'40',{position:10}); go(0,true)"); p.page.wait_for_timeout(100)
    p.page.locator('#prepareView').click(); p.page.wait_for_timeout(100)
    l = p.page.locator('#list'); l.evaluate('e => e.scrollTop = 5200'); p.page.wait_for_timeout(100)
    # The bar comes and goes under the hand
    y0 = p.page.locator('.row').nth(8).bounding_box()['y']; p.page.evaluate('go(0,false)'); p.page.wait_for_timeout(1200)
    print('   rows move by', p.page.locator('.row').nth(8).bounding_box()['y'] - y0, 'px when the deck stops by itself')
    p.page.locator('.row').nth(8).locator('canvas').click(); p.page.wait_for_timeout(100)
    p.page.locator('#tempo').fill('133'); p.page.evaluate('go(0,true)'); p.page.wait_for_timeout(1200)
    print('   typing a tempo survives:', p.page.locator('#tempo').input_value(), 'focus', p.page.evaluate('document.activeElement.id'))
    p.page.screenshot(path=str(OUT / f'attack-{theme}-editor-960.png'))
    p.page.locator('#backToMix').click(); p.page.wait_for_timeout(100)
    print('   Back to Mix with 133 typed and not applied: edits', p.page.evaluate("window.asks.filter(a => a[0] === 'edit').length"))
    p.close()


if __name__ == '__main__':
    with sync_playwright() as pw:
        for engine, theme in [(pw.webkit, 'light'), (pw.chromium, 'dark')]:
            browser = engine.launch()
            for f in ATTACKS:
                print(f'## {engine.name} {f.__name__}')
                try:
                    f(browser, theme, engine.name)
                except Exception:
                    print('   CRASH', traceback.format_exc()[-900:])
            browser.close()
