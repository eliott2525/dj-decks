"""Second round: the right button while Cue is held, arrow keys after a click, Prepare before and after, and where frames go."""
from attack_page import P, STUB, MEASURE, WORK, OUT, attack, ATTACKS
import json
import traceback
from pathlib import Path
from playwright.sync_api import sync_playwright, expect
ATTACKS.clear()
BEFORE = (Path(__file__).parents[1] / 'ui_before/index.html').resolve().as_uri()
AFTER = (Path(__file__).parents[1] / 'ui/index.html').resolve().as_uri()
LOG = """() => { window.log = []; for (const t of ['pointerdown','pointerup','pointercancel','lostpointercapture','contextmenu','mousedown','mouseup','blur'])
    addEventListener(t, e => log.push(t + (e.button ?? '')), true) }"""


@attack
def right_button(b, theme, name):
    for fix in [False, True]:
        for how in ['right while held', 'ctrl-click', 'control: plain hold after a right click elsewhere']:
            p = P(b, theme); p.mix(); p.page.evaluate("put(0,'40')"); p.page.wait_for_timeout(100); p.page.evaluate(LOG)
            if fix: p.page.evaluate("addEventListener('contextmenu', e => e.preventDefault())")
            m, k = p.page.mouse, p.page.keyboard; cue = p.named('Cue, deck A'); cue.hover()
            if how.startswith('right'):
                m.down(); p.page.wait_for_timeout(60); m.down(button='right'); m.up(button='right'); p.page.wait_for_timeout(60); m.up()
            elif how.startswith('ctrl'):
                k.down('Control'); m.down(); p.page.wait_for_timeout(60); m.up(); k.up('Control')
            else:
                p.named('Low, deck A').hover(); m.down(button='right'); m.up(button='right'); cue.hover(); m.down(); p.page.wait_for_timeout(60); m.up()
            p.page.wait_for_timeout(300)
            first = [a['press'] for a in p.asks()]
            p.page.evaluate("log.push('| next click on Cue')"); cue.hover(); m.down(); p.page.wait_for_timeout(60); m.up(); p.page.wait_for_timeout(200)
            print(f'   {how}, menu {"prevented" if fix else "allowed"}:', first, '-> after one more click', [a['press'] for a in p.asks()], 'held look', 'held' in (cue.get_attribute('class') or ''))
            print('      events', p.page.evaluate('log.join(" ")'))
            p.close()


@attack
def arrows_after_a_click(b, theme, name):
    p = P(b, theme); p.mix(); p.page.evaluate("put(0,'40',{position:60}); go(0,true)"); p.page.wait_for_timeout(100)
    whole = p.named('Deck A, place in the track'); box = whole.bounding_box()
    p.page.mouse.click(box['x'] + box['width'] / 2, box['y'] + 8); p.page.wait_for_timeout(100); p.page.evaluate('window.asks = []')
    ring = whole.evaluate("e => getComputedStyle(e).outlineStyle")
    for _ in range(3): p.page.keyboard.press('ArrowDown')
    p.page.wait_for_timeout(100)
    print('   overview of the playing deck clicked, then Down 3 times to walk the list:', [(a['press'], a.get('value')) for a in p.asks()],
          'row', p.page.locator('.row[aria-selected=true]').get_attribute('data-id'), 'focus ring', ring)
    f = p.named('Fader, deck A'); bx = f.bounding_box(); p.page.mouse.click(bx['x'] + 12, bx['y'] + 8); p.page.wait_for_timeout(50)
    for _ in range(3): p.page.keyboard.press('ArrowDown')
    p.page.wait_for_timeout(100)
    print('   fader of the playing deck touched, then Down 3 times:', f.get_attribute('aria-valuetext'), 'row',
          p.page.locator('.row[aria-selected=true]').get_attribute('data-id'), 'focus ring', f.evaluate("e => getComputedStyle(e).outlineStyle"))
    p.page.screenshot(path=str(OUT / f'attack2-{theme}-arrows.png')); p.close()


@attack
def swallowed_load(b, theme, name):
    p = P(b, theme); p.mix(); p.page.evaluate("put(0,'40'); window.holdLoads = true"); p.page.wait_for_timeout(100)
    p.named('Load Étude 0002 on deck A').click(); p.page.wait_for_timeout(100); p.page.locator('#prepareView').click()
    p.page.evaluate("window.loads[0](Error('This file cannot be opened. Reconnect its disk and rescan.'))"); p.page.wait_for_timeout(8000)
    print('   in Prepare, notice visible:', p.page.locator('#notice').is_visible(), end=' ')
    p.mix(); p.page.wait_for_timeout(200)
    print('back in Mix:', repr(p.page.locator('.say').first.text_content()), p.page.locator('.deckInfo strong').first.text_content()); p.close()


@attack
def row_under_the_hand(b, theme, name):
    p = P(b, theme); p.mix(); p.page.evaluate("put(0,'40',{position:10}); go(0,true)"); p.page.wait_for_timeout(100)
    p.page.locator('#prepareView').click(); p.page.wait_for_timeout(100)
    under = "() => document.elementFromPoint(700, 400).closest('.row')?.dataset.id"
    a = p.page.evaluate(under); p.page.evaluate('go(0,false)'); p.page.wait_for_timeout(900)
    print('   the same point is row', a, 'and after the deck reached its end row', p.page.evaluate(under)); p.close()


def trace(b, theme, url):
    """The same walk through Prepare. What was asked, and what the page shows after each step."""
    c = b.new_context(viewport={'width': 1200, 'height': 740}, color_scheme=theme); page = c.new_page(); page.set_default_timeout(4000)
    page.add_init_script(STUB); page.add_init_script("""window.seen = []; const w = webkit.messageHandlers.library, old = w.postMessage
        w.postMessage = raw => { const {op, args} = JSON.parse(raw); if (!op.startsWith('mix') && op !== 'wave') seen.push(op + JSON.stringify(args)); old.call(w, raw) }""")
    page.goto(url); page.wait_for_timeout(300)
    page.evaluate("decks.player.play = async (...a) => { seen.push('PLAY' + JSON.stringify(a)) }")
    out = []; loc, k, m = page.locator, page.keyboard, page.mouse
    def note(step):
        page.wait_for_timeout(120)
        out.append([step] + page.evaluate("""() => { const v = s => document.querySelector(s); const r = [seen.splice(0), v('#heading').textContent, v('#search').value, v('#list').scrollTop,
            v('.row[aria-selected=true]')?.dataset.id ?? null, v('#editor').hidden, v('#title').textContent.slice(0,20), v('#locate').textContent, v('#tempo').value, v('#count').textContent, v('#undo').disabled,
            document.activeElement.id || document.activeElement.tagName, v('#notice').hidden]; return r }"""))
    def do(step, f): f(); note(step)
    note('start'); do('type without focus', lambda: k.type('etu')); do('down', lambda: k.press('ArrowDown'))
    do('20 down', lambda: [k.press('ArrowDown') for _ in range(20)]); do('right', lambda: k.press('ArrowRight')); do('alt right', lambda: k.press('Alt+ArrowRight'))
    do('shift right', lambda: k.press('Shift+ArrowRight')); do('undo', lambda: k.press('Control+z')); do('space', lambda: k.press(' ')); do('space', lambda: k.press(' '))
    do('open', lambda: k.press('Enter')); do('tempo', lambda: (loc('#tempo').fill('99'), k.press('Enter'))); do('t', lambda: k.press('t')); do('undo in editor', lambda: loc('#undoFocus').click())
    do('next', lambda: loc('#next').click()); do('escape', lambda: k.press('Escape')); do('review', lambda: loc('#review').click()); do('find', lambda: k.press('Control+f'))
    do('search', lambda: loc('#search').fill('00')); do('wheel', lambda: (loc('#list').hover(), m.wheel(0, 900))); do('playlist', lambda: page.get_by_text('Repeats').click())
    box = loc('.row canvas').nth(1).bounding_box()
    def drag(): m.move(box['x'] + 200, box['y'] + 20); m.down(); m.move(box['x'] + 150, box['y'] + 20, steps=5); m.up()
    do('drag', drag); do('dbl', lambda: loc('.row .track').nth(2).dblclick()); do('back', lambda: loc('#back').click()); do('listen', lambda: loc('#listen').click()); do('home end', lambda: (k.press('End'), k.press('Home')))
    c.close(); return out


@attack
def prepare_before_and_after(b, theme, name):
    x, y = trace(b, theme, BEFORE), trace(b, theme, AFTER)
    diff = [(p, q) for p, q in zip(x, y) if p != q]
    print('  ', len(x), 'steps,', len(diff), 'differ')
    for p, q in diff: print('     before', p, '\n     after ', q)


@attack
def where_frames_go(b, theme, name):
    idle = MEASURE.replace("const a = performance.now(); input.value = words[i++ % words.length]; input.dispatchEvent(new Event('input')); typed.push(performance.now() - a)", "i++; typed.push(0)")
    for size, scale in [((1200, 740), 1), ((1200, 740), 2)]:
        for what in ['before: typing in Prepare', 'typing in Prepare', 'Mix, two paused, typing', 'Mix, playing, nothing typed', 'Mix, playing, typing']:
            p = P(b, theme, size, scale, WORK)
            if what.startswith('before'): p.page.goto(BEFORE); p.page.wait_for_timeout(300)
            if 'Mix' in what:
                p.mix(); p.page.evaluate("put(0,'40',{position:20}); put(1,'41',{position:25})")
                if 'playing' in what: p.page.evaluate('go(0,true); go(1,true)')
            p.page.wait_for_timeout(300)
            r = p.page.evaluate(idle if 'nothing' in what else MEASURE, {'drag': False}); r.pop('cpu')
            print('  ', size[0], 'x', scale, what, r); p.close()


if __name__ == '__main__':
    with sync_playwright() as pw:
        for engine, theme in [(pw.webkit, 'light'), (pw.chromium, 'dark')]:
            browser = engine.launch()
            for f in ATTACKS:
                print(f'## {engine.name} {f.__name__}')
                try: f(browser, theme, engine.name)
                except Exception: print('   CRASH', traceback.format_exc()[-900:])
            browser.close()
