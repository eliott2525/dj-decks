"""The songs of the open playlist: the list, the wall of covers, the search, and thousands of them."""
from hand import asked, expect, opens, run


def test_only_the_rows_on_the_screen_exist(page):
    expect(page.locator('#music')).to_contain_text('5,000 songs')
    assert 3 < page.locator('.row').count() < 60


def test_the_search_finds_and_forgets(page):
    page.locator('#search').fill('etude river')
    page.wait_for_function("document.querySelector('.row')?.textContent.includes('Étude')")
    assert asked(page, 'search')[-1]['words'] == 'etude river'
    page.locator('#search').fill('')
    expect(page.locator('#music')).to_contain_text('5,000 songs')


def test_two_clicks_load_a_song(page):
    page.locator('.row').first.dblclick()
    page.wait_for_function('app.decks[0]?.id === "0"')


@opens(songs=0)
def test_a_library_without_songs(page):
    assert page.locator('.row').count() == 0


if __name__ == '__main__':
    run(globals())
