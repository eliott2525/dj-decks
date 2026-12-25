"""The hands of the decks: Play, Cue, jump, loop, match, tempo, key lock, and what is on each deck."""
from hand import asked, deck, drag, expect, load, run


def test_play_and_pause(page):
    load(page, 0, 1)
    play = page.get_by_role('button', name='Play, deck A')
    play.click()
    page.wait_for_function('app.moving(0)')
    assert deck(page, 0)['state'] == 'playing'
    page.keyboard.press(' ')
    page.wait_for_function('!app.moving(0)')


def test_cue_sounds_while_it_is_held(page):
    load(page, 1, 1)
    page.get_by_role('button', name='Cue, deck B').hover()
    page.mouse.down()
    page.wait_for_function('app.decks[1].state === "cueing"')
    page.mouse.up()
    page.wait_for_function('app.decks[1].state === "paused"')
    assert [one['press'] for one in asked(page, 'mixPress')] == ['cueDown', 'cueUp']


def test_a_song_is_dropped_on_a_deck(page):
    drag(page, page.locator('.row').nth(3), page.locator('.name.b'))
    page.wait_for_function('app.decks[1]?.id === "3"')
    expect(page.locator('.name.b')).to_contain_text(deck(page, 1)['title'])


if __name__ == '__main__':
    run(globals())
