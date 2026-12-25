"""The window and its sidebar: the three screens, the playlists, and songs that are put on one."""
from hand import asked, drag, expect, run


def test_the_three_screens(page):
    for name, view in [('One deck', 'one'), ('Library', 'music'), ('Two decks', 'two')]:
        page.get_by_role('button', name=name, exact=True).click()
        assert page.evaluate('app.view') == view
        expect(page.get_by_role('button', name=name, exact=True)).to_have_attribute('aria-pressed', 'true')


def test_a_playlist_opens(page):
    page.locator('#lists').get_by_text('Warm-up').click()
    expect(page.locator('#music h1')).to_have_text('Warm-up')
    assert page.evaluate('app.open') == 'own1'


def test_a_song_is_dropped_on_a_playlist(page):
    drag(page, page.locator('.row').nth(2), page.locator('#lists').get_by_text('Empty', exact=True))
    page.wait_for_function('app.playlist("own4").ids.length === 1')
    assert asked(page, 'playlistAdd') == [{'id': 'own4', 'ids': ['2']}]


if __name__ == '__main__':
    run(globals())
