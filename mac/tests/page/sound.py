"""A short listen to a song of the list: in the room while both decks are silent, and in the headphones while one plays."""
from hand import asked, expect, load, run, until


# So many seconds the page goes on without an answer: SILENT in core.js.
SILENT = 1


def mix(page, listen='separate'):
    """Deck A plays on a sound card with four outputs."""
    load(page, 0, 1)
    page.evaluate("""async to => {
        await app.call('mixOutput', { id: 'card' })
        await app.call('mixListen', { to })
        await app.press(0, 'play')
        window.heard = []
        app.on('hearing', () => heard.push(app.hearing && { ...app.hearing }))
        pretend.asks.length = 0
    }""", listen)
    until(page, 'app.decks[0].busy')


def names(page):
    return [name for name, _ in asked(page) if name in ('mixHear', 'mixHush', 'audio', 'stop')]


def test_a_song_beside_the_mix(page):
    mix(page)
    # The first WebKit on a fresh machine draws nothing for a second while it compiles its shaders. The listen begins after it.
    page.evaluate('() => { window.last = 0; window.even = 0; app.on("frame", at => { even = at - last < 200 ? even + 1 : 0; last = at }) }')
    until(page, 'even > 5', 20)
    page.evaluate("""() => {
        window.pictures = []
        window.trip = 0
        app.on('state', asked => { trip = Math.max(trip, app.now() - asked) })
        app.on('frame', at => { if (app.hearing) pictures.push([at / 1000, app.hearing.time, heard.length]) })
        app.hear('5', 30)
    }""")
    # Counted in pictures and not in seconds. The first WebKit on a fresh Linux machine compiles its shaders and shows
    # nothing new for up to a second meanwhile. A second browser finds them in Mesa's cache and has no such pause.
    until(page, 'pictures.length > 20', 20)
    assert asked(page, 'mixHear') == [{'id': '5', 'start': 30}] and 'audio' not in names(page)
    pictures, slack = page.evaluate('[pictures, trip / 2000 + .02]')
    assert 30 <= pictures[0][1] < 30 + SILENT + slack, pictures
    # Each picture shows a new time. It never goes back and never faster than the clock, but for half the way of the
    # slowest answer: nobody knows when on its way the program read the place.
    for (at, time, told), (next_at, next_time, next_told) in zip(pictures, pictures[1:]):
        assert next_told == told + 1, pictures
        assert -slack < next_time - time < next_at - at + slack, (slack, pictures)
    assert pictures[-1][1] > pictures[0][1], pictures
    # The deck goes its own way, and its buttons don't end it.
    page.evaluate('app.press(0, "play")')
    until(page, '!app.decks[0].busy')
    page.evaluate('app.press(0, "play")')
    until(page, 'app.decks[0].busy')
    assert page.evaluate('app.hearing.id') == '5' and 'mixHush' not in names(page)
    page.evaluate('app.hush()')
    assert page.evaluate('app.hearing') is None
    page.wait_for_timeout(150)
    assert page.evaluate('[app.hearing, pretend.desk.hear]') == [None, None]
    assert page.evaluate('heard.at(-1)') is None


def test_it_begins_on_the_first_beat(page):
    mix(page)
    page.evaluate('app.hear("5")')
    assert asked(page, 'mixHear') == [{'id': '5', 'start': page.evaluate('app.songs.get("5").grid.first')}]


def test_without_a_way_of_their_own_the_headphones_get_nothing(page):
    mix(page, 'room')
    page.evaluate('app.hear("5")')
    expect(page.locator('#say')).to_contain_text('Pause it, or choose Separate outputs')
    assert page.evaluate('app.hearing') is None and names(page) == ['mixHear']


def test_a_hand_that_goes_through_the_list(page):
    mix(page)
    page.evaluate('() => { pretend.slow = 40; for (const id of ["10", "11", "12"]) app.hear(id, 10) }')
    until(page, 'app.hearing')
    page.wait_for_timeout(300)
    assert page.evaluate('[...new Set(heard.map(one => one?.id))]') == ['12']
    # Another place in the same song, and then another song. No answer about the one before counts.
    page.evaluate('() => { heard.length = 0; app.hear("12", 90) }')
    until(page, 'app.hearing?.time > 90')
    late = page.evaluate('heard.filter(Boolean).map(one => one.time)')
    assert all(time > 90 for time in late[late.index(next(t for t in late if t > 90)):]), late
    page.evaluate('() => { app.hear("13", 10); app.hush() }')
    page.wait_for_timeout(400)
    assert page.evaluate('[app.hearing, pretend.desk.hear]') == [None, None]
    expect(page.locator('#say')).to_be_hidden()


def test_it_ends_by_itself(page):
    mix(page)
    # Longer than such a page stands still. Otherwise the end comes before the first picture.
    page.evaluate('app.hear("5", app.songs.get("5").seconds - 2)')
    until(page, 'app.hearing')
    until(page, '!app.hearing')
    page.evaluate('app.hear("5")')
    until(page, 'app.hearing')
    # Somebody chooses the room for the headphones.
    page.evaluate('app.call("mixListen", { to: "room" })')
    until(page, '!app.hearing')


def test_a_song_that_does_not_open(page):
    mix(page)
    page.evaluate('app.hear("5")')
    until(page, 'app.hearing')
    page.evaluate('app.hear("6")')
    expect(page.locator('#say')).to_have_text('The file of this track is missing.')
    assert page.evaluate('app.hearing') is None


def test_with_silent_decks_it_is_heard_as_before(page):
    mix(page)
    page.evaluate('app.hear("5", 30)')
    until(page, 'app.hearing')
    page.evaluate('app.press(0, "play")')
    until(page, '!app.decks[0].busy')
    # The headphones let it go before the page plays the next one itself.
    page.evaluate('() => { pretend.asks.length = 0; app.hear("7", 30) }')
    until(page, 'app.hearing?.id === "7" && app.hearing.time > 30.1')
    assert [name for name in names(page) if name != 'stop'] == ['mixHush', 'audio']
    # A deck that starts ends this one, because both would be in the room.
    page.evaluate('app.press(0, "play")')
    until(page, 'app.decks[0].busy && !app.hearing')


if __name__ == '__main__':
    run(globals())
