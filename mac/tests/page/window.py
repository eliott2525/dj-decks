"""The window and its sidebar: the three screens, the playlists, and songs that are put on one."""
from hand import aside as row, asked, deck, drag, expect, load, opens, picture, run, until, work

OWN = ['Friday at the Cellar', 'Warm-up', 'Closing', 'Everything from the last three summers that still works', 'Empty']


def own(page):
    """The playlists of the owner as the sidebar shows them."""
    return page.locator('#own .cut').all_text_contents()


def saved(page):
    """The same, as the program has them."""
    return page.evaluate("pretend.answers.list().playlists.filter(one => one.kind === 'own').map(one => one.name)")


def count(page, name):
    return int(row(page, name).locator('em').text_content().replace(',', ''))


def slow(page, by):
    page.evaluate('by => { pretend.slow = by }', by)


def songs(page, box, ids, x, y, steps=6):
    """Takes these songs into the hand on the first row of the list, and goes to a place."""
    page.evaluate("""ids => addEventListener('pointerdown', event =>
        app.carry(event, { ids, items: null, from: app.open, label: 'One song' }), { once: true })""", ids)
    # An empty place at the head of the list, where no song is.
    page.mouse.move(600, 500)
    page.mouse.down()
    page.mouse.move(x, y, steps=steps)
    expect(page.locator('#carried')).to_be_visible()


def middle(what):
    box = what.bounding_box()
    return box['x'] + box['width'] / 2, box['y'] + box['height'] / 2


# ---------- screens ----------

def test_the_three_screens(page):
    for name, view in [('One deck', 'one'), ('Library', 'music'), ('Two decks', 'two')]:
        page.get_by_role('button', name=name, exact=True).click()
        assert page.evaluate('app.view') == view
        expect(page.get_by_role('button', name=name, exact=True)).to_have_attribute('aria-pressed', 'true')
        # The Mac keeps it for the next start.
        assert page.evaluate('pretend.shell.at(-1)') == view
    # The menu of the Mac
    page.evaluate("dispatchEvent(new Event('decks-music'))")
    assert page.evaluate('app.view') == 'music'


@opens(before="() => { window.decksView = 'music' }")
def test_the_screen_of_the_last_time(page):
    expect(page.get_by_role('button', name='Library', exact=True)).to_have_attribute('aria-pressed', 'true')
    assert page.evaluate('document.body.classList.contains("music")')


def test_one_deck_never_silences_the_other(page):
    load(page, 0, 20)
    load(page, 1, 21)
    until(page, 'app.decks[0] && app.decks[1]')
    page.get_by_role('button', name='One deck', exact=True).click()
    line = page.get_by_role('group', name='Deck B', exact=True)
    expect(line).to_be_hidden()
    page.evaluate("app.show('two')")
    page.evaluate("app.press(1, 'play')")
    until(page, 'app.decks[1].busy')
    page.evaluate("app.show('one')")
    expect(line).to_be_visible()
    expect(line).to_contain_text('still playing')
    expect(line).to_contain_text(page.evaluate("app.songs.get('21').title"))
    assert deck(page, 1)['state'] == 'playing'
    picture(page, 'one-deck-while-b-plays')
    # The keys work on the deck in the picture.
    page.keyboard.press('Space')
    until(page, 'app.decks[0].busy')
    assert deck(page, 1)['state'] == 'playing'
    # Its own Pause ends it, and the list stays where it is.
    before = page.locator('#music').bounding_box()
    line.get_by_role('button', name='Pause').click()
    until(page, '!app.decks[1].busy')
    expect(line).to_contain_text('paused')
    assert page.locator('#music').bounding_box() == before
    assert page.evaluate('app.active') == 0
    line.get_by_role('button', name='Show deck B').click()
    page.evaluate("app.show('one')")
    expect(line).to_be_hidden()


def test_the_top_edge_moves_the_window(page):
    said = lambda: page.evaluate("pretend.shell.filter(one => one === 'move' || one === 'zoom')")
    page.mouse.click(130, 20)
    page.mouse.click(500, 8)
    assert said() == ['move', 'move']
    page.mouse.dblclick(500, 8)
    assert said()[2:] == ['move', 'zoom']
    # A button there is a button, and what lies below isn't the edge.
    page.get_by_role('button', name='Library', exact=True).click()
    page.locator('#lists h2').first.click()
    page.locator('#music h1').click()
    assert len(said()) == 4


def test_no_menu_of_a_browser(page):
    kept = page.evaluate("""() => [document.body, document.querySelector('#list')].map(one =>
        !one.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true })))""")
    assert kept == [True, True]


# ---------- playlists ----------

def test_a_playlist_opens(page):
    page.locator('#lists').get_by_text('Warm-up').click()
    expect(page.locator('#music h1')).to_have_text('Warm-up')
    assert page.evaluate('app.open') == 'own1'
    expect(row(page, 'Warm-up')).to_have_attribute('aria-current', 'true')


def test_pictures_of_playlists(page):
    expect(page.locator('#own .pl').nth(0).locator('img')).to_have_count(4)
    expect(page.locator('#own .pl').nth(4).locator('img')).to_have_count(0)
    # One without songs has a note.
    expect(page.locator('#own .pl').nth(4).locator('.quilt svg')).to_have_count(1)
    expect(page.locator('#found img')).to_have_count(4)


def test_a_new_playlist_is_typed_at_once(page):
    # The program answers late, and nobody waits for it.
    slow(page, 400)
    page.get_by_role('button', name='New playlist').click()
    page.keyboard.type('Late set in the rain')
    page.keyboard.press('Enter')
    assert own(page) == [*OWN, 'Late set in the rain']
    assert page.evaluate('app.playlists.length') == 6
    until(page, "app.playlist()?.name === 'Late set in the rain'")
    assert asked(page, 'playlistMake') == [{'name': 'Late set in the rain', 'ids': []}]
    assert not asked(page, 'mixPress')
    slow(page, 0)
    # One Undo takes it back.
    page.keyboard.press('Control+z')
    until(page, 'app.playlists.length === 6')
    assert own(page) == OWN
    assert page.evaluate('app.open') == 'all'


def test_the_sidebar_with_the_effects_open(page):
    # The line of the effects gives the page a class of its own. Once the sidebar took that for the button with the choices
    # of a playlist, so each click opened Rename and Delete in the corner of the window, and nothing else.
    page.get_by_role('button', name='Effects', exact=True).click()
    expect(page.locator('#effects')).to_be_visible()
    menu, field = page.get_by_role('menu', name='Playlist', exact=True), page.get_by_role('textbox', name='Name of the playlist')
    page.get_by_role('button', name='New playlist').click()
    expect(menu).to_be_hidden()
    expect(field).to_be_focused()
    page.keyboard.type('Garage')
    page.keyboard.press('Enter')
    until(page, "app.playlist()?.name === 'Garage'")
    assert asked(page, 'playlistMake') == [{'name': 'Garage', 'ids': []}]
    page.locator('#lists [data-key=all]').click()
    assert page.evaluate('app.open') == 'all'
    row(page, 'Closing').click()
    assert page.evaluate("app.playlist().name") == 'Closing'
    page.locator('#found .item').first.click()
    assert page.evaluate("app.playlist().kind") != 'own'
    expect(menu).to_be_hidden()
    # The button with the choices opens them under itself.
    row(page, 'Warm-up').hover()
    more = page.get_by_role('button', name='More for Warm-up')
    more.click()
    expect(menu).to_be_visible()
    box, under = menu.bounding_box(), more.bounding_box()
    assert abs(box['x'] - under['x']) < 2 and abs(box['y'] - under['y'] - under['height'] - 4) < 2
    page.get_by_role('menuitem', name='Delete').click()
    until(page, 'app.deleted.length === 1')
    page.get_by_role('button', name='Deleted playlists').click()
    page.get_by_role('button', name='Restore Warm-up, 40 songs').click()
    until(page, "app.open === 'own1'")
    expect(menu).to_be_hidden()
    assert sorted(own(page)) == sorted([*OWN, 'Garage'])


def test_escape_makes_no_playlist(page):
    page.get_by_role('button', name='New playlist').click()
    page.keyboard.type('Oops')
    page.keyboard.press('Escape')
    assert own(page) == OWN
    page.wait_for_timeout(50)
    assert not asked(page, 'playlistMake')


def test_a_click_elsewhere_keeps_the_new_name(page):
    slow(page, 200)
    page.get_by_role('button', name='New playlist').click()
    page.keyboard.type('Second room')
    row(page, 'Closing').click()
    until(page, "app.playlists.some(one => one.name === 'Second room')")
    page.wait_for_timeout(100)
    # The hand has gone on, so it doesn't open.
    assert page.evaluate('app.playlist().name') == 'Closing'


def test_a_new_name(page):
    page.locator('#own .item').nth(1).dblclick()
    field = page.get_by_role('textbox', name='Name of the playlist')
    expect(field).to_have_value('Warm-up')
    # News from the program doesn't take the field away.
    page.keyboard.type('Early ')
    page.evaluate("app.tell('playlists'); app.tell('songs')")
    page.keyboard.type('hours')
    expect(field).to_have_value('Early hours')
    page.keyboard.press('Enter')
    until(page, "app.playlists[1].name === 'Early hours'")
    assert asked(page, 'playlistName') == [{'id': 'own1', 'name': 'Early hours'}]
    assert not asked(page, 'mixPress')
    # The keys are on its row again.
    assert page.evaluate("document.activeElement.dataset.key") == 'own1'
    page.keyboard.press('F2')
    page.keyboard.type('Closing')
    page.keyboard.press('Enter')
    expect(page.locator('#say')).to_contain_text('taken')
    assert own(page)[1] == 'Early hours'
    page.keyboard.press('F2')
    page.keyboard.type('Nothing')
    page.keyboard.press('Escape')
    assert own(page)[1] == 'Early hours'


def test_a_name_that_is_typed_is_saved_when_decks_quits(page):
    page.get_by_role('button', name='New playlist').click()
    page.keyboard.type('Half a na')
    assert page.evaluate('decksBeforeQuit()')
    assert saved(page)[-1] == 'Half a na'


def test_delete_and_back(page):
    more = page.get_by_role('button', name='More for Warm-up')
    expect(more).to_have_css('opacity', '0')
    row(page, 'Warm-up').hover()
    # The dots take the place of the number.
    expect(more).to_have_css('opacity', '1')
    expect(row(page, 'Warm-up').locator('em')).to_have_css('visibility', 'hidden')
    more.click()
    picture(page, 'menu')
    page.get_by_role('menuitem', name='Delete').click()
    until(page, 'app.deleted.length === 1')
    assert 'Warm-up' not in own(page)
    expect(page.locator('#say')).to_contain_text('⌘Z')
    # An impatient hand deletes one, and not the next one too.
    row(page, 'Closing').click()
    # The first song looks chosen too, so the key takes neither of them.
    page.keyboard.press('Backspace')
    expect(page.locator('#say')).to_contain_text('To delete “Closing”')
    assert page.evaluate('app.deleted.length') == 1
    row(page, 'Closing').hover()
    page.get_by_role('button', name='More for Closing').click()
    page.get_by_role('menuitem', name='Delete').click()
    until(page, 'app.deleted.length === 2')
    page.wait_for_timeout(50)
    assert own(page) == [OWN[0], OWN[3], OWN[4]]
    assert page.evaluate('app.open') == 'all'
    page.keyboard.press('Control+z')
    until(page, 'app.deleted.length === 1')
    expect(page.locator('#say')).to_have_text('“Closing” is back.')
    page.get_by_role('button', name='Deleted playlists').click()
    expect(page.locator('#thrown em')).to_have_text('Restore')
    picture(page, 'deleted')
    page.get_by_role('button', name='Restore Warm-up, 40 songs').dblclick()
    until(page, "app.open === 'own1'")
    assert sorted(own(page)) == sorted(OWN)
    expect(page.get_by_role('button', name='Deleted playlists')).to_be_hidden()
    assert len(asked(page, 'playlistBack')) == 1


def test_sort_playlists_by_hand(page):
    slow(page, 300)
    first, third = page.locator('#own .item').nth(0), page.locator('#own .item').nth(2)
    x, y = middle(first)
    page.mouse.move(x, y)
    page.mouse.down()
    page.mouse.move(x, middle(third)[1] + 12, steps=6)
    expect(page.locator('#own .before')).to_have_count(1)
    picture(page, 'sorting')
    page.mouse.up()
    # It is there at once, and stays there when the answer comes.
    order = [OWN[1], OWN[2], OWN[0], OWN[3], OWN[4]]
    assert own(page) == order
    # Faster than the answers, with the keys.
    row(page, OWN[4]).click()
    for _ in range(6):
        page.keyboard.press('Alt+ArrowUp')
    order = [OWN[4], *order[:4]]
    assert own(page) == order
    page.keyboard.press('Alt+ArrowDown')
    order[:2] = order[1::-1]
    assert own(page) == order
    until(page, "pretend.asks.filter(one => one[0] === 'playlistPlace').length === 6", 6)
    page.wait_for_timeout(400)
    assert own(page) == order == saved(page)
    # The same place isn't a change.
    slow(page, 0)
    drag(page, page.locator('#own .item').nth(1), (x, middle(page.locator('#own .item').nth(1))[1] + 9))
    page.wait_for_timeout(50)
    assert len(asked(page, 'playlistPlace')) == 6
    # The end of a carry isn't a click.
    assert page.evaluate('app.playlist().name') == OWN[4]


def test_the_keys_go_through_the_sidebar(page):
    page.locator('#lists .item').first.click()
    page.keyboard.press('ArrowDown')
    expect(page.locator('#fresh')).to_be_focused()
    page.keyboard.press('ArrowDown')
    assert page.evaluate('app.open') == 'own0'
    page.keyboard.press('End')
    assert page.evaluate('app.open') == 'folder:Records'
    # What comes from a folder can't be changed.
    page.keyboard.press('Backspace')
    page.keyboard.press('F2')
    page.keyboard.press('Home')
    assert page.evaluate('app.open') == 'all'
    assert not [op for op, _ in asked(page) if op.startswith('playlist')]
    # Tab stops there once, and at Edit.
    assert page.locator('#lists .item[tabindex="0"]').count() == 1


def test_the_space_bar_stays_play(page):
    load(page, 0, 20)
    until(page, 'app.decks[0]')
    row(page, 'Closing').click()
    page.keyboard.press('Space')
    until(page, 'app.decks[0].busy')
    assert deck(page, 0)['state'] == 'playing'
    # Enter opens the one that has the keys.
    page.keyboard.press('ArrowUp')
    page.evaluate("app.browse('all')")
    page.keyboard.press('Enter')
    assert page.evaluate('app.playlist().name') == 'Warm-up'


# ---------- songs in the hand ----------

def test_a_song_is_dropped_on_a_playlist(page):
    drag(page, page.locator('.row').nth(2), row(page, 'Empty'))
    until(page, 'app.playlist("own4").ids.length === 1')
    assert asked(page, 'playlistAdd') == [{'id': 'own4', 'ids': ['2']}]


def test_several_songs(page):
    until(page, 'app.covers.get("10")?.data || app.covers.get("11")?.data')
    songs(page, None, ['10', '11', '300'], *middle(row(page, 'Warm-up')))
    expect(page.locator('#carried')).to_have_text('3 songs')
    # Those whose covers are there already, one on the other.
    assert 1 <= page.locator('#carried img').count() <= 3
    expect(page.locator('#own .over')).to_have_count(1)
    picture(page, 'carry')
    page.mouse.up()
    until(page, 'app.playlist("own1").ids.length === 41')
    expect(page.locator('#say')).to_have_text('1 song added to “Warm-up”. 2 were already there.')
    songs(page, None, ['300'], *middle(row(page, 'Warm-up')))
    page.mouse.up()
    expect(page.locator('#say')).to_contain_text('is already in “Warm-up”')


def test_songs_make_a_playlist(page):
    slow(page, 300)
    songs(page, None, ['7', '8'], *middle(page.get_by_role('button', name='New playlist')))
    page.mouse.up()
    page.keyboard.type('From the hand')
    page.keyboard.press('Enter')
    assert count(page, 'From the hand') == 2
    # More songs go onto it before the program knows it.
    songs(page, None, ['9'], *middle(row(page, 'From the hand')))
    page.mouse.up()
    assert count(page, 'From the hand') == 3
    until(page, "app.playlists.find(one => one.name === 'From the hand')?.ids.length === 3")
    page.wait_for_timeout(350)
    assert own(page)[-1] == 'From the hand' and count(page, 'From the hand') == 3
    # Whoever collects songs stays where they are.
    assert page.evaluate('app.open') == 'all'


def test_a_folder_takes_no_songs(page):
    songs(page, None, ['1'], *middle(row(page, 'Records')))
    expect(page.locator('.over')).to_have_count(0)
    page.mouse.up()
    expect(page.locator('#say')).to_contain_text('comes from a folder')
    page.wait_for_timeout(50)
    assert not asked(page, 'playlistAdd')


def test_escape_puts_them_back(page):
    songs(page, None, ['1'], *middle(row(page, 'Closing')))
    page.keyboard.press('Escape')
    page.mouse.up()
    expect(page.locator('#carried')).to_be_hidden()
    expect(page.locator('.over')).to_have_count(0)
    page.wait_for_timeout(50)
    assert not asked(page, 'playlistAdd')
    # The next click is a click again.
    row(page, 'Closing').click()
    assert page.evaluate('app.playlist().name') == 'Closing'


def test_a_song_goes_onto_a_deck(page):
    x, y = 600, 90
    songs(page, None, ['30', '31'], x, y)
    page.mouse.up()
    until(page, "app.decks[0]?.id === '30'")
    # A playlist doesn't.
    drag(page, row(page, 'Closing'), (x, y))
    page.wait_for_timeout(100)
    assert deck(page, 0)['id'] == '30' and page.evaluate('app.open') == 'all'


MANY = """({ answers }) => { const list = answers.list; answers.list = () => { const all = list()
    all.playlists.unshift(...Array.from({ length: 300 }, (_, n) => ({ key: 'many' + n, name: 'Playlist ' + n, kind: 'own',
      ids: Array.from({ length: 30 }, (_, k) => String(n * 13 + k)), items: Array.from({ length: 30 }, (_, k) => k + 1) })))
    return all } }"""


@opens(before=MANY)
def test_the_edge_scrolls(page):
    # The sidebar is complete now: this line takes its place from the playlists.
    expect(page.locator('#missing')).to_be_visible()
    lists = page.locator('#lists').bounding_box()
    top = lambda box: page.evaluate('id => document.getElementById(id).scrollTop', box)
    songs(page, None, ['1'], 100, lists['y'] + lists['height'] - 4)
    page.wait_for_timeout(600)
    down = top('lists')
    assert down > 150, down
    # The mark goes along with the list.
    y = lists['y'] + lists['height'] - 4
    under = page.evaluate("y => document.elementFromPoint(100, y).closest('.pl')?.classList.contains('over')", y)
    assert under
    page.mouse.move(100, lists['y'] + lists['height'] / 2)
    page.wait_for_timeout(100)
    still = top('lists')
    page.wait_for_timeout(200)
    assert top('lists') == still
    page.mouse.move(100, lists['y'] + 2)
    page.wait_for_timeout(500)
    assert top('lists') < still
    # The songs scroll where a hand can put some, also when it is below the window. A quick pass doesn't move them.
    assert top('list') == 0
    page.evaluate("const list = document.getElementById('list'); app.receive(list, { scroll: () => list, drop() {} })")
    page.mouse.move(700, 700)
    page.mouse.move(700, 880)
    page.mouse.move(700, 930)
    page.wait_for_timeout(500)
    assert top('list') > 100
    page.mouse.up()


@opens(before=MANY)
def test_many_playlists_cost_little(page):
    load(page, 0, 20)
    load(page, 1, 21)
    until(page, 'app.decks[0] && app.decks[1]')
    page.evaluate("app.press(0, 'play'); app.press(1, 'play')")
    # What this part does for each picture while a hand carries songs along the edge, in milliseconds.
    cost = page.evaluate("""() => {
        const draw = [], start = performance.now()
        for (let n = 0; n < 20; n++) { const at = performance.now(); app.tell('playlists'); draw.push(performance.now() - at) }
        return draw.sort((a, b) => a - b)[10]
    }""")
    print(f'        300 playlists are drawn again in {cost:.1f} ms')
    assert cost < 30
    # Only the pictures that can be seen are read.
    assert len(asked(page, 'cover')) < 260, len(asked(page, 'cover'))


@opens(before=MANY)
def test_the_pictures_keep_up(page):
    load(page, 0, 20)
    load(page, 1, 21)
    until(page, 'app.decks[0] && app.decks[1]')
    page.evaluate("app.press(0, 'play'); app.press(1, 'play')")
    until(page, 'app.moving(0) && app.moving(1)')
    slowest = {}
    for view in ['one', 'music', 'two']:
        page.evaluate('view => app.show(view)', view)
        slowest[view] = work(page, 1)
    # Songs in the hand at the lower edge of the sidebar, which goes along.
    lists = page.locator('#lists').bounding_box()
    songs(page, None, ['7', '8'], 100, lists['y'] + lists['height'] - 4)
    slowest['carry'] = work(page, 1)
    page.keyboard.press('Escape')
    page.mouse.up()
    for what, (pictures, mean, worst) in slowest.items():
        print(f'        {what}: {pictures:.0f} pictures a second, {mean:.1f} ms of work for each, {worst:.1f} ms at worst')
        assert mean < 8, what


@opens(songs=60)
def test_the_space_bar_never_presses_what_is_out_of_sight(page):
    """A click on a button, a menu or a dialog that has closed leaves the space bar to the music."""
    page.evaluate('app.load(0, "0"); app.load(1, "1")')
    until(page, 'app.decks[0] && app.decks[1]')
    page.locator('#song-2 b').click()

    def plays(after):
        before = page.evaluate("pretend.asks.filter(([op, args]) => op === 'mixPress' && args.press === 'play').length")
        page.keyboard.press('Space')
        until(page, f"pretend.asks.filter(([op, args]) => op === 'mixPress' && args.press === 'play').length === {before + 1}")
        assert page.locator('dialog[open]').count() == 0 and page.locator('.names').count() == 0, after

    page.locator('#song-2 b').click(button='right')
    page.get_by_role('menuitem', name='Song info').click()
    page.keyboard.press('Escape')
    plays('Song info')
    # A fast hand: the dialog is closed, and has not let go of the keys yet.
    page.locator('#song-2 b').click(button='right')
    page.get_by_role('menuitem', name='Song info').click()
    count = "pretend.asks.filter(([op, args]) => op === 'mixPress' && args.press === 'play').length"
    before = page.evaluate(count)
    page.evaluate('''() => {
      const info = document.querySelector('dialog[open]')
      info.close()
      for (const type of ['keydown', 'keyup']) info.dispatchEvent(new KeyboardEvent(type, { key: ' ', code: 'Space', bubbles: true, cancelable: true }))
    }''')
    until(page, f'{count} === {before + 1}')
    page.locator('#copy').click()
    page.keyboard.press('Escape')
    plays('Copy to a stick')
    page.locator('#fresh').click()
    page.keyboard.press('Escape')
    plays('New playlist')
    page.get_by_role('button', name='Zoom in').click()
    plays('Zoom')
    page.locator('#screens button').first.click()
    page.locator('#screens button').nth(1).click()
    plays('the screens')
    page.locator('#folders').click()
    page.keyboard.press('Escape')
    plays('Folders')


@opens(songs=60)
def test_a_double_click_on_new_playlist_makes_one(page):
    before = own(page)
    page.locator('#fresh').dblclick()
    page.keyboard.press('Escape')
    page.wait_for_timeout(100)
    assert own(page) == before
    page.locator('#fresh').dblclick()
    page.keyboard.type('Only one')
    page.keyboard.press('Enter')
    until(page, "app.playlists.some(one => one.name === 'Only one')")
    assert len(own(page)) == len(before) + 1 and len(asked(page, 'playlistMake')) == 1


@opens(size=(1180, 760))
def test_a_small_window_and_long_names(page):
    long = 'Everything that I ever played in the small room behind the kitchen, and nothing else ' * 2
    page.locator('#own .item').nth(1).dblclick()
    page.keyboard.type(long.strip())
    page.keyboard.press('Enter')
    until(page, "app.playlists[1].name.length > 100")
    page.evaluate("app.browse('own1')")
    sizes = page.evaluate("""() => [...document.querySelectorAll('#lists, #lists .item')].map(one => [one.scrollWidth, one.clientWidth])""")
    assert all(inside <= own for inside, own in sizes), sizes
    assert row(page, long.strip()).get_attribute('title') == long.strip()
    for view in ['one', 'two', 'music']:
        page.evaluate('view => app.show(view)', view)
        picture(page, 'small-' + view)
        # Nothing of the page lies outside the window.
        assert page.evaluate('[document.body.scrollWidth, document.body.scrollHeight]') == [1180, 760]
        assert page.locator('#list').bounding_box()['height'] >= 170


if __name__ == '__main__':
    run(globals())
