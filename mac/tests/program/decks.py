"""The buttons of the decks in the new window, pressed as a hand does it, and what the real program did with them."""
from session import expect, run


def on(s, deck, what):
    return s.page.locator(f'.{"ab"[deck]} [data-do="{what}"]')


async def is_(s, words, seconds=5):
    """`d` is deck A and `e` deck B, as the program says they are."""
    await s.until(f'(([d, e]) => {words})(app.state.decks)', seconds)


async def hold(s, deck, what):
    box = await on(s, deck, what).bounding_box()
    await s.page.mouse.move(box['x'] + box['width'] / 2, box['y'] + box['height'] / 2)
    await s.page.mouse.down()


async def seek(s, place):
    await s.page.evaluate('place => app.press(0, "seek", place)', place)
    await is_(s, f'Math.abs(d.position - {place}) < .01')


async def test_the_hands(s):
    await s.load(0, 'Alpha')
    await s.load(1, 'Beta')
    await seek(s, 10)
    await on(s, 0, 'on').click()
    await is_(s, 'Math.abs(d.position - 12) < .01')
    await on(s, 0, 'back').click()
    await is_(s, 'Math.abs(d.position - 10) < .01')
    # On a paused deck the cue point comes here. The next time it plays as long as the finger is down.
    await on(s, 0, 'cue').click()
    await is_(s, 'Math.abs(d.cue - 10) < .02 && d.state === "paused"')
    await hold(s, 0, 'cue')
    await is_(s, 'd.state === "cueing" && d.position > 10.2')
    await s.page.mouse.up()
    await is_(s, 'd.state === "paused" && Math.abs(d.position - d.cue) < .02')
    await hold(s, 0, 'play')
    await is_(s, 'd.state === "playing"')
    await s.page.mouse.up()
    for what, beats in [('loop', 4), ('halve', 2), ('double', 4), ('double', 8)]:
        await on(s, 0, what).click()
        await is_(s, f'd.loop?.beats === {beats}')
    await on(s, 0, 'loop').click()
    await is_(s, '!d.loop')
    await hold(s, 0, 'faster')
    await is_(s, 'd.speed > 1.01')
    await s.page.mouse.up()
    await is_(s, 'Math.abs(d.speed - 1) < .001')
    # 125 BPM goes to the 120 of the other deck, and comes back.
    await on(s, 1, 'match').click()
    await is_(s, 'Math.abs(125 * (1 + e.tempo) - 120) < .001')
    await expect(s.page.locator('.facts.b .bpm b')).to_have_text('120.0')
    await s.page.locator('.facts.b .bpm').click()
    panel = s.page.get_by_role('dialog', name='Tempo of deck B')
    await panel.locator('[data-do=zero]').click()
    await is_(s, 'e.tempo === 0')
    await panel.get_by_role('slider').press('ArrowRight')
    await is_(s, 'e.tempo > 0 && e.tempo < .01')
    was = await s.page.evaluate('[app.state.decks[1].keyLock, app.state.decks[1].quantize]')
    await panel.locator('[data-do=lock]').click()
    await panel.locator('[data-do=quantize]').click()
    await is_(s, f'e.keyLock === {str(not was[0]).lower()} && e.quantize === {str(not was[1]).lower()}')
    await s.picture('tempo')
    # The keys work on the deck that was used last.
    await s.page.keyboard.press('Escape')
    await s.page.keyboard.press(' ')
    await is_(s, 'd.state === "playing" && e.state === "playing"')
    await s.quit()


async def test_the_beat_lines_are_repaired_while_the_song_plays(s):
    await s.load(0, 'Alpha')
    await seek(s, 20)
    await on(s, 0, 'play').click()
    await s.until('app.moving(0)')
    await on(s, 0, 'grid').click()
    await is_(s, 'd.position > 20.7')
    place = await s.page.evaluate("""() => {
        const event = new PointerEvent('pointerdown', { button: 0, bubbles: true }), place = app.place(0, event.timeStamp)
        document.querySelector('.a [data-do=here]').dispatchEvent(event)
        return place
    }""")
    await is_(s, f'd.grid.first !== 0 && (bars => Math.abs(bars - Math.round(bars)) < .001)(({place} - d.grid.first) / 2)')
    first = await s.page.evaluate('app.state.decks[0].grid.first')
    await on(s, 0, 'ms10').click()
    await is_(s, f'Math.abs(d.grid.first - {first} - .01) < 1e-6')
    await on(s, 0, 'bpmHalf').click()
    await is_(s, 'd.grid.bpm === 60')
    await on(s, 0, 'undo').click()
    await is_(s, 'd.grid.bpm === 120')
    typed = s.page.locator('.tools.a input')
    await typed.fill('121,5')
    await typed.press('Enter')
    await is_(s, 'd.grid.bpm === 121.5')
    await s.picture('grid')
    # The music never stopped or jumped meanwhile, and the next start of the program still knows the repair.
    assert await s.page.evaluate('app.moving(0) && app.place(0)') > place
    grid = await s.page.evaluate('app.state.decks[0].grid')
    await s.quit()
    s = await s.again()
    await s.load(0, 'Alpha')
    assert await s.page.evaluate('app.decks[0].grid') == grid
    await s.quit()


if __name__ == '__main__':
    run(globals())
