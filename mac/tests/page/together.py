"""What goes through several parts, as a DJ does it: a transition from the list to both decks."""
from hand import deck, expect, picture, run


def test_two_songs_one_after_the_other(page):
    rows = page.locator('.row')
    rows.nth(0).dblclick()
    page.wait_for_function('app.decks[0]')
    page.get_by_role('button', name='Play, deck A').click()
    page.wait_for_function('app.moving(0)')
    # Deck A plays, so the next song goes onto the other one.
    rows.nth(2).dblclick()
    page.wait_for_function('app.decks[1]')
    page.get_by_role('button', name='Play, deck B').click()
    page.wait_for_function('app.moving(0) && app.moving(1)')
    assert [deck(page, n)['id'] for n in (0, 1)] == ['0', '2']
    # A song that is put on a playing deck stays out, and the window says why.
    page.evaluate('app.load(0, "4")')
    expect(page.locator('#say')).to_contain_text('Deck A is playing')
    assert deck(page, 0)['id'] == '0'
    for name in ['Library', 'One deck', 'Two decks']:
        page.get_by_role('button', name=name, exact=True).click()
        page.wait_for_timeout(200)
        picture(page, name.replace(' ', '-'))
    assert page.evaluate('decksBeforeQuit()')


if __name__ == '__main__':
    run(globals())
