"""The big waveform of each deck and the whole song: they move with the music and under the hand."""
from hand import deck, load, picture, run, work


def test_a_click_in_the_whole_song_goes_there(page):
    load(page, 0, 1)
    box = page.locator('.whole.a').bounding_box()
    page.mouse.click(box['x'] + box['width'] / 2, box['y'] + box['height'] / 2)
    page.wait_for_function('Math.abs(app.place(0) / app.decks[0].seconds - .5) < .02')


def test_both_decks_are_drawn_in_time(page):
    for n in [0, 1]:
        load(page, n, n + 1)
        page.evaluate('n => app.press(n, "play")', n)
    page.wait_for_function('app.moving(0) && app.moving(1) && app.waves.get("1") && app.waves.get("2")')
    pictures, mean, slowest = work(page)
    print(f'        {pictures:.0f} pictures in a second, {mean:.1f} ms each, 99% within {slowest:.1f} ms')
    picture(page, 'both')
    # At 60 pictures a second there are 16.7 ms for each, and the browser needs a part of them.
    assert mean < 8, (mean, slowest)
    assert deck(page, 0)['state'] == deck(page, 1)['state'] == 'playing'


if __name__ == '__main__':
    run(globals())
