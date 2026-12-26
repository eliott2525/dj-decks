"""The songs of the open playlist: the list, the wall of covers, the search, and thousands of them."""
import os
from hand import STANDARD, asked, deck, drag, expect, load, opens, picture, run, until

# How high a row is.
ROW = 48
SLOW = 'pretend => { pretend.slow = 150 }'


def row(page, n):
    """The row or the tile with this place in the list, counted from 0."""
    return page.locator(f'#song-{n}')


def titles(page, most=8):
    """What stands on the screen, from the top."""
    return page.evaluate('''most => [...document.querySelectorAll('#sheet > [role=option]:not([hidden])')]
        .sort((a, b) => a.getAttribute('aria-posinset') - b.getAttribute('aria-posinset')).slice(0, most)
        .map(one => one.querySelector('b').textContent)''', most)


def ids_of(page, most):
    """The songs of the first rows, as the page shows them."""
    return page.evaluate("""most => [...document.querySelectorAll('#sheet > [role=option]:not([hidden])')]
        .sort((a, b) => a.getAttribute('aria-posinset') - b.getAttribute('aria-posinset')).slice(0, most)
        .map(one => one.cell.id)""", most)


def chosen(page):
    """The places of the chosen rows, as far as they are on the screen."""
    return page.evaluate('''() => [...document.querySelectorAll('#sheet > [aria-selected=true]:not([hidden])')]
        .map(one => one.getAttribute('aria-posinset') - 1).sort((a, b) => a - b)''')


def in_sidebar(page, name):
    return page.locator('#lists').get_by_text(name, exact=True)


def open_list(page, name, count):
    in_sidebar(page, name).click()
    expect(page.locator('#bar h1')).to_have_text(name)
    expect(page.locator('#count')).to_contain_text(f'{count} song')


def playlist(page, name):
    """The songs of a playlist as the program has it."""
    return page.evaluate('name => pretend.answers.list().playlists.find(one => one.name === name).ids', name)


def head(page, name):
    """The head of a column. A click sorts by it, and another one turns the order round."""
    return page.locator('#listHeads').get_by_text(name, exact=True)


def order(page, name):
    head(page, name).click()
    quiet(page)


def sorted_by(page):
    """The head that is black, with its arrow."""
    return page.evaluate("() => [...document.querySelectorAll('#listHeads [aria-current]')].map(one => one.textContent + one.dataset.way).join()")


def quiet(page):
    """Nothing is on its way any more: the program has answered all, also when it is slow."""
    page.evaluate('() => app.change("playlists", () => null)')
    page.wait_for_timeout(60)


# ---------- the list ----------

def test_only_the_rows_on_the_screen_exist(page):
    expect(page.locator('#count')).to_have_text('5,000 songs')
    assert 3 < page.locator('.row').count() < 60
    page.locator('#list').press('End')
    expect(row(page, 4999)).to_be_visible()
    assert page.locator('.row').count() < 60
    last = page.evaluate('() => { const box = document.querySelector("#list").getBoundingClientRect(), last = document.querySelector("#song-4999").getBoundingClientRect(); return [last.top >= box.top, last.bottom <= box.bottom] }')
    assert last == [True, True]
    page.locator('#list').press('Home')
    expect(row(page, 0)).to_be_visible()


def test_the_buttons_come_with_the_hand(page):
    clear = 'n => getComputedStyle(document.querySelector(`#song-${n} [data-deck="0"]`)).opacity'
    assert page.evaluate(clear, 2) == '0'
    row(page, 2).hover()
    assert page.evaluate(clear, 2) == '1'
    row(page, 2).get_by_text('B', exact=True).click()
    until(page, 'app.decks[1]?.id === "2"')
    page.mouse.move(5, 5)
    # A song on a deck shows it, without the hand.
    until(page, 'getComputedStyle(document.querySelector("#song-2 [data-deck=\'1\']")).opacity === "1"')
    expect(row(page, 2).locator('.in')).to_have_text('B')
    assert 'on deck B' in row(page, 2).get_attribute('aria-label')


def test_two_clicks_load_on_the_free_deck(page):
    row(page, 0).dblclick(position={'x': 200, 'y': 20})
    until(page, 'app.decks[0]?.id === "0"')
    # A has a song that waits, and B is empty.
    row(page, 1).dblclick(position={'x': 200, 'y': 20})
    until(page, 'app.decks[1]?.id === "1"')
    page.evaluate('() => app.press(0, "play")')
    until(page, 'app.moving(0)')
    row(page, 2).dblclick(position={'x': 200, 'y': 20})
    until(page, 'app.decks[1]?.id === "2"')
    assert deck(page, 0)['id'] == '0'


def test_two_clicks_in_the_bars_load_too(page):
    row(page, 0).dblclick()
    until(page, 'app.decks[0]?.id === "0"')
    until(page, '!app.hearing')
    page.wait_for_timeout(300)
    assert page.evaluate('app.hearing') is None and page.locator('.row.on').count() == 0
    # Also when a deck plays, and a listen is refused.
    page.evaluate('() => app.press(0, "play")')
    until(page, 'app.moving(0)')
    row(page, 3).dblclick()
    until(page, 'app.decks[1]?.id === "3"')
    expect(page.locator('#say')).to_be_hidden()


def test_awkward_songs_say_it_calmly(page):
    page.locator('#screens button', has_text='Library').click()
    said = page.evaluate('''() => [...Array(9).keys()].map(n => [...document.querySelectorAll(`#song-${n} :is(.note, .strip small)`)]
        .filter(one => !one.hidden).map(one => one.textContent).join())''')
    assert said == ['', '', '', '', '', '', 'File is missing', 'Waiting', ''], said
    assert row(page, 4).locator('.tone').get_attribute('title') == 'No key found'
    assert row(page, 3).locator('.speed').text_content() == '–' and row(page, 4).locator('.tone').text_content() == '–'
    # A very long title stays in one line and in its column.
    assert row(page, 5).bounding_box()['height'] == ROW
    assert page.evaluate('() => document.querySelector("#song-5 b").scrollWidth > document.querySelector("#song-5 b").clientWidth')
    row(page, 6).hover()
    assert row(page, 6).get_by_text('A', exact=True).is_disabled()
    # The song that the program works on now, and one that a deck waits for.
    page.evaluate('() => pretend.tell({ progress: { stage: "Preparing", done: 1, total: 9, name: pretend.tracks[7].title } })')
    expect(row(page, 7).locator('.strip small')).to_have_text('Preparing…')
    row(page, 6).dblclick(position={'x': 200, 'y': 20})
    expect(page.locator('#say')).to_contain_text('missing')
    # Its beats come while the list is open.
    page.evaluate('''() => { const song = { ...pretend.tracks[7], waiting: null, key: 'Am', wheel: '8A', grid: { first: 1, bpm: 121, bar: true } }
        Object.assign(pretend.tracks[7], song); pretend.tell({ song }) }''')
    expect(row(page, 7).locator('.speed')).to_have_text('121')
    until(page, 'document.querySelector("#song-7 canvas").style.visibility === ""')
    picture(page, 'library')


def test_no_song_is_a_task(page):
    # What Decks isn't sure about says nothing in the list, and what is wrong with a file does.
    page.evaluate("""() => {
        Object.assign(pretend.tracks[1], { issues: ['The beats may be wrong.'], review: 'Check grid' })
        Object.assign(pretend.tracks[2], { issues: ['The file stops too early.', 'The key may be wrong.'], review: 'Cut short' })
        return app.refresh()
    }""")
    expect(row(page, 2).locator('.note')).to_have_text('Cut short')
    expect(row(page, 1).locator('.note')).to_be_hidden()
    assert 'to check' not in page.locator('#music').inner_text()
    # The label opens what the library knows, and so does Command-I.
    page.evaluate('() => { window.abouts = []; app.about = id => abouts.push(id); app.tell("songs") }')
    quiet(page)
    row(page, 2).locator('.note').click()
    page.keyboard.press('Meta+i')
    assert page.evaluate('abouts') == ['2', '2']


def test_each_row_has_the_bars_of_its_own_song(page):
    page.locator('#screens button', has_text='Library').click()
    drawn = '''async () => { for (const cell of document.querySelectorAll('.row:not([hidden])')) {
          const song = app.songs.get(cell.cell.id), wave = app.waves.get(cell.cell.id)
          if (song.waiting === 'analysis') continue
          if (!wave?.data || cell.cell.canvas.style.visibility) return false
          const own = document.createElement('canvas'); own.style.cssText = `width:${cell.cell.canvas.clientWidth}px;height:28px;position:fixed;--bar:#bcbcc2`
          document.body.append(own); waves.bars(own, wave)
          await new Promise(done => setTimeout(done))
          const same = own.toDataURL() === cell.cell.canvas.toDataURL(); own.remove()
          if (!same) return false
        } return true }'''
    until(page, f'({drawn})()', 10)
    for _ in range(12):
        page.evaluate('() => { document.querySelector("#list").scrollTop += 777 }')
        page.wait_for_timeout(20)
    until(page, f'({drawn})()', 10)


# ---------- choosing ----------

def test_several_songs_are_chosen_and_go_into_a_playlist_together(page):
    page.locator('#screens button', has_text='Library').click()
    row(page, 1).click(position={'x': 200, 'y': 20})
    row(page, 4).click(position={'x': 200, 'y': 20}, modifiers=['Shift'])
    assert chosen(page) == [1, 2, 3, 4]
    row(page, 2).click(position={'x': 200, 'y': 20}, modifiers=['Meta'])
    row(page, 8).click(position={'x': 200, 'y': 20}, modifiers=['Meta'])
    assert chosen(page) == [1, 3, 4, 8]
    expect(page.locator('#count')).to_have_text('4 of 5,000 chosen')
    before = playlist(page, 'Closing')
    box = row(page, 4).bounding_box()
    target = in_sidebar(page, 'Closing').bounding_box()
    page.mouse.move(box['x'] + 200, box['y'] + 20)
    page.mouse.down()
    page.mouse.move(box['x'] + 150, box['y'] + 40, steps=4)
    expect(page.locator('#carried')).to_contain_text('4 songs')
    # The hand still has all of them, and their rows are paler while it does.
    assert chosen(page) == [1, 3, 4, 8]
    pale = '() => [3, 5].map(n => getComputedStyle(document.querySelector(`#song-${n} .who`)).opacity)'
    assert page.evaluate(pale) == ['0.45', '1']
    page.mouse.move(target['x'] + 60, target['y'] + 15, steps=5)
    page.mouse.up()
    quiet(page)
    assert asked(page, 'playlistAdd')[-1]['ids'] == ['1', '3', '4', '8']
    assert playlist(page, 'Closing') == before + [one for one in ['1', '3', '4', '8'] if one not in before]
    # The button above the list does the same, also with the keys. A line says that only some are there.
    page.locator('#listAdd').focus()
    page.keyboard.press('Enter')
    ticks = '() => Object.fromEntries([...document.querySelectorAll("#listMenu button")].map(one => [one.textContent, one.getAttribute("aria-checked")]))'
    assert page.evaluate(ticks)['Friday at the Cellar'] == 'true' and page.evaluate(ticks)['Warm-up'] == 'false'
    picture(page, 'several')
    page.keyboard.press('Escape')
    expect(page.locator('#listMenu')).to_be_hidden()
    assert page.evaluate('document.activeElement.id') == 'listAdd'
    # A click without a carry chooses this one alone.
    row(page, 3).click(position={'x': 200, 'y': 20})
    assert chosen(page) == [3]
    page.keyboard.press('Meta+a')
    expect(page.locator('#count')).to_have_text('5,000 of 5,000 chosen')
    page.keyboard.press('Escape')
    assert chosen(page) == [3]
    # So does a click beside the songs, where there are only a few.
    in_sidebar(page, 'Closing').click()
    expect(page.locator('#bar h1')).to_have_text('Closing')
    page.keyboard.press('Meta+a')
    box = page.locator('#list').bounding_box()
    page.mouse.click(box['x'] + 300, box['y'] + box['height'] - 5)
    assert len(chosen(page)) == 1


def test_the_keyboard_goes_through_the_list(page):
    page.locator('#list').focus()
    page.keyboard.press('ArrowDown')
    page.keyboard.press('ArrowDown')
    assert chosen(page) == [2]
    page.keyboard.press('Shift+ArrowDown')
    page.keyboard.press('Shift+ArrowDown')
    assert chosen(page) == [2, 3, 4]
    assert page.locator('#list').get_attribute('aria-activedescendant') == 'song-4'
    page.keyboard.press('Shift+ArrowUp')
    assert chosen(page) == [2, 3]
    for _ in range(30):
        page.keyboard.press('ArrowDown')
    assert chosen(page) == [33]
    page.keyboard.press('Enter')
    until(page, 'app.decks[0]?.id === "33"')
    page.keyboard.press('ArrowUp')
    page.keyboard.press('Shift+ArrowRight')
    until(page, 'app.decks[1]?.id === "32"')
    page.keyboard.press('PageDown')
    assert chosen(page)[0] > 33
    # A chosen song that nobody sees comes onto the screen first, and isn't loaded blindly.
    page.evaluate('() => { document.querySelector("#list").scrollTop = 100000 }')
    page.wait_for_timeout(50)
    page.keyboard.press('Shift+ArrowLeft')
    page.wait_for_timeout(150)
    assert deck(page, 0)['id'] == '33' and len(chosen(page)) == 1


# ---------- the search ----------

def test_the_search_finds_and_forgets(page):
    page.locator('#search').fill('etude river')
    until(page, "document.querySelector('#song-0')?.textContent.includes('Étude')")
    assert asked(page, 'search')[-1]['words'] == 'etude river'
    page.locator('#search').fill('')
    expect(page.locator('#count')).to_have_text('5,000 songs')
    page.locator('#search').fill('zzzz')
    expect(page.locator('#listNone')).to_contain_text('No song with these words')


def test_a_search_and_return_takes_the_song(page):
    row(page, 3).click(position={'x': 200, 'y': 20})
    page.keyboard.press('Meta+f')
    page.keyboard.type('paper')
    expect(page.locator('#search')).to_have_value('paper')
    # The answer to the first letter has other songs too.
    until(page, "[...document.querySelectorAll('.row:not([hidden])')].every(one => one.textContent.includes('Paper'))")
    first = page.evaluate('document.querySelector("#song-0").cell.id')
    page.keyboard.press('Enter')
    assert page.evaluate('document.activeElement.id') == 'list'
    page.keyboard.press('ArrowDown')
    second = page.evaluate('document.querySelector("#song-1").cell.id')
    page.keyboard.press('Enter')
    until(page, f'app.decks[0]?.id === "{second}"')
    assert first != second
    # Command-F again begins a new word, and Escape shows all songs with the chosen one among them.
    page.keyboard.press('Meta+f')
    page.keyboard.type('v')
    expect(page.locator('#search')).to_have_value('v')
    page.keyboard.press('Meta+f')
    page.keyboard.type('paper')
    until(page, f"document.querySelector('#song-1')?.cell.id === '{second}'")
    row(page, 1).click(position={'x': 200, 'y': 20})
    page.keyboard.press('Meta+f')
    page.keyboard.press('Escape')
    expect(page.locator('#count')).to_have_text('5,000 songs')
    until(page, f"document.querySelector('#sheet > [aria-selected=true]:not([hidden])')?.cell.id === '{second}'")
    assert page.evaluate('document.activeElement.id') == 'list'


def test_letters_belong_to_the_decks_but_never_from_the_search(page):
    """True with the thin decks of this branch, and with the finished ones, where c is Cue and n jumps."""
    load(page, 0, 2)
    until(page, 'app.decks[0]')
    page.evaluate('() => app.press(0, "play")')
    until(page, 'app.moving(0)')
    # The last one that hears a key, after all parts.
    page.evaluate("() => { window.keys = []; addEventListener('keydown', event => keys.push(event.key)) }")
    row(page, 3).click(position={'x': 200, 'y': 20})
    page.keyboard.press('Meta+f')
    pressed = len(asked(page, 'mixPress'))
    page.keyboard.type('copper no')
    expect(page.locator('#search')).to_have_value('copper no')
    page.wait_for_timeout(200)
    assert [one for one in page.evaluate('keys') if one not in ('Meta', 'f')] == []
    assert len(asked(page, 'mixPress')) == pressed and deck(page, 0)['state'] == 'playing'
    assert asked(page, 'search')[-1]['words'] == 'copper no'
    page.keyboard.press('Escape')
    expect(page.locator('#count')).to_have_text('5,000 songs')
    # In the list, the same letters reach the decks, and the search hears nothing.
    asks = len(asked(page, 'search'))
    page.evaluate('() => { keys.length = 0 }')
    row(page, 3).click(position={'x': 200, 'y': 20})
    page.keyboard.type('copper')
    page.wait_for_timeout(200)
    assert page.evaluate('keys') == list('copper')
    assert page.locator('#search').input_value() == '' and page.evaluate('document.activeElement.id') == 'list'
    assert len(asked(page, 'search')) == asks and chosen(page) == [3]
    expect(page.locator('#count')).to_have_text('5,000 songs')


@opens(before=SLOW, begins='app.ready')
def test_nothing_is_said_before_the_first_answer(page):
    seen = page.evaluate('''async () => { const seen = new Set()
        while (!document.querySelector('.row:not([hidden])')) {
          seen.add(document.querySelector('#count').textContent + (document.querySelector('#listNone').hidden ? '' : ' none'))
          await new Promise(requestAnimationFrame)
        }
        return [...seen] }''')
    assert set(seen) <= {''}, seen


@opens(before=SLOW)
def test_a_chosen_song_stays_when_more_letters_come(page):
    page.keyboard.press('Meta+f')
    page.keyboard.type('p')
    until(page, "document.querySelector('#count').textContent !== '5,000 songs'")
    page.keyboard.press('Enter')
    rows = "[...document.querySelectorAll('.row:not([hidden])')].sort((a, b) => a.cell.n - b.cell.n)"
    n = page.evaluate(f"{rows}.findIndex((one, n) => n && one.querySelector('b').textContent.startsWith('Paper'))")
    for _ in range(n):
        page.keyboard.press('ArrowDown')
    id = page.evaluate('n => document.querySelector(`#song-${n}`).cell.id', n)
    page.locator('#search').press('End')
    page.keyboard.type('aper')
    page.keyboard.press('Enter')
    page.keyboard.press('Enter')
    until(page, f'app.decks[0]?.id === "{id}"')
    # Other words begin at the top, also when the chosen song is among them.
    page.locator('#search').fill(page.evaluate('id => app.songs.get(id).artist.split(" ")[0]', id))
    page.wait_for_timeout(400)
    assert chosen(page) == [0]


@opens(before=SLOW)
def test_a_hand_that_is_faster_than_the_search(page):
    until(page, 'document.querySelector("#song-0")')
    page.locator('#list').focus()
    # Return comes long before the answer. It must take a song of the new words, and not the one that was here.
    page.keyboard.press('Meta+f')
    page.keyboard.type('velvet', delay=8)
    page.keyboard.press('Enter')
    page.keyboard.press('Enter')
    until(page, 'app.decks[0]')
    assert deck(page, 0)['title'].startswith('Velvet')
    # Not one question for each letter: one was on its way, and then the last one.
    words = [one['words'] for one in asked(page, 'search') if one['words']]
    assert words[-1] == 'velvet' and len(words) <= 3, words
    # An old answer never replaces the playlist that was opened meanwhile.
    page.keyboard.press('Meta+f')
    page.keyboard.type('paper', delay=8)
    in_sidebar(page, 'Closing').click()
    page.wait_for_timeout(500)
    expect(page.locator('#bar h1')).to_have_text('Closing')
    expect(page.locator('#count')).to_contain_text('12 songs')
    assert page.locator('#search').input_value() == ''


# ---------- the order ----------

def test_the_order_by_tempo_key_and_name(page):
    page.locator('#screens button', has_text='Library').click()
    field = '''what => { const all = [...document.querySelectorAll('.row:not([hidden])')].sort((a, b) => a.cell.n - b.cell.n)
        return all.slice(0, 20).map(one => { const song = app.songs.get(one.cell.id); return what === 'bpm' ? song.grid?.bpm : song[what] }) }'''
    assert sorted_by(page) == 'Added↓'
    order(page, 'BPM')
    assert sorted_by(page) == 'BPM↑'
    tempos = page.evaluate('() => pretend.tracks.map(one => one.grid?.bpm).filter(Boolean).sort((a, b) => a - b)')
    first = page.evaluate(field, 'bpm')
    assert first == tempos[:len(first)] and len(first) > 8
    order(page, 'BPM')
    assert sorted_by(page) == 'BPM↓'
    assert page.evaluate(field, 'bpm') == tempos[::-1][:len(first)]
    # Songs without a tempo come last, in this direction too.
    page.locator('#list').press('End')
    assert page.evaluate('app.songs.get(document.querySelector("#song-4999").cell.id).grid') is None
    order(page, 'Key')
    page.locator('#list').press('Home')
    assert page.evaluate('app.songs.get(document.querySelector("#song-0").cell.id).wheel') == '1A'
    wheels = page.evaluate('() => pretend.tracks.map(one => one.wheel).filter(Boolean).length')
    page.locator('#list').press('End')
    assert page.evaluate('app.songs.get(document.querySelector("#song-4999").cell.id).key') is None
    seen = page.evaluate('''last => { const list = document.querySelector('#list'), all = []; for (let n = 0; n < last; n += 6) { list.scrollTop = n * 48; list.onscroll(); all.push(app.songs.get(document.querySelector('#song-' + n).cell.id).wheel) } return all }''', wheels)
    place = [int(one[:-1]) * 2 + (one[-1] == 'B') for one in seen]
    assert place == sorted(place) and place[-1] == 25
    order(page, 'Title')
    page.locator('#list').press('Home')
    assert titles(page, 1)[0].startswith('A song')
    names = page.evaluate(field, 'title')
    assert names == sorted(names)
    order(page, 'Time')
    page.locator('#list').press('Home')
    times = page.evaluate(field, 'seconds')
    assert times == sorted(times) and times[0] == page.evaluate('Math.min(...pretend.tracks.map(one => one.seconds))')
    # Back to the newest songs first.
    order(page, 'Added')
    page.locator('#list').press('Home')
    assert sorted_by(page) == 'Added↓' and ids_of(page, 3) == ['0', '1', '2']


def test_the_wall_has_a_menu_for_its_order(page):
    """It has no columns, so no heads either."""
    expect(page.locator('#listSort')).to_be_hidden()
    order(page, 'Key')
    page.get_by_role('button', name='Covers', exact=True).click()
    sort, menu = page.locator('#listSort'), page.locator('#listMenu')
    expect(sort).to_have_text('Key ↑')
    expect(page.locator('#listHeads')).to_be_hidden()
    sort.click()
    menu.get_by_text('Reverse order').click()
    expect(sort).to_have_text('Key ↓')
    sort.click()
    menu.get_by_text('Date added').click()
    expect(sort).to_have_text('Date added ↓')


def test_the_heads_stand_over_their_columns(page):
    right = '() => ["bpm", "key", "time"].map((by, n) => Math.abs(document.querySelector(`#listHeads [data-by=${by}]`).getBoundingClientRect().right - document.querySelector("#song-0 " + [".speed", ".tone", ".long"][n]).getBoundingClientRect().right))'
    left = '() => Math.abs(document.querySelector("#listHeads [data-by=title]").getBoundingClientRect().left - document.querySelector("#song-0 b").getBoundingClientRect().left)'
    for name in ('All music', 'Warm-up', 'Everything from the last three summers that still works', 'Records'):
        in_sidebar(page, name).click()
        expect(page.locator('#bar h1')).to_have_text(name)
        assert max(page.evaluate(right)) < 1 and page.evaluate(left) < 1, name


def test_a_playlist_in_another_order_keeps_its_places(page):
    open_list(page, 'Closing', 12)
    before = playlist(page, 'Closing')
    order(page, 'BPM')
    assert sorted_by(page) == 'BPM↑'
    id = page.evaluate('document.querySelector("#song-1").cell.id')
    # Taking one out here takes out this song, and not the one that has this place in the playlist.
    row(page, 1).click(position={'x': 200, 'y': 20})
    page.keyboard.press('Backspace')
    quiet(page)
    assert playlist(page, 'Closing') == [one for one in before if one != id]
    # By hand it can only be moved in its own order, and the window says so.
    left = playlist(page, 'Closing')
    page.keyboard.press('Alt+ArrowDown')
    expect(page.locator('#say')).to_contain_text('Click # above the list')
    order(page, '#')
    assert page.evaluate('document.querySelector("#song-0").cell.id') == left[0]
    assert playlist(page, 'Closing') == left


# ---------- playlists ----------

def test_a_playlist_is_sorted_with_the_mouse(page):
    page.locator('#screens button', has_text='Library').click()
    open_list(page, 'Warm-up', 40)
    ids = playlist(page, 'Warm-up')
    end = row(page, 5).bounding_box()
    # Between the fifth and the sixth.
    start = row(page, 1).bounding_box()
    drag(page, (start['x'] + 200, start['y'] + 30), (end['x'] + 220, end['y'] + 3))
    quiet(page)
    assert playlist(page, 'Warm-up') == [ids[0], *ids[2:5], ids[1], *ids[5:]]
    # The moved one stays chosen at its new place.
    assert chosen(page) == [4]
    # Three together, that stood apart, to the top.
    now = playlist(page, 'Warm-up')
    for n in (3, 6, 8):
        row(page, n).click(position={'x': 200, 'y': 20}, modifiers=['Meta'] if n > 3 else [])
    grip, top = row(page, 6).bounding_box(), row(page, 0).bounding_box()
    drag(page, (grip['x'] + 200, grip['y'] + 30), (top['x'] + 200, top['y'] + 2))
    quiet(page)
    three = [now[3], now[6], now[8]]
    assert playlist(page, 'Warm-up') == three + [one for one in now if one not in three]
    assert chosen(page) == [0, 1, 2]
    # Let go where it was: nothing is sent.
    sent = len(asked(page, 'playlistMove'))
    grip = row(page, 5).bounding_box()
    drag(page, (grip['x'] + 200, grip['y'] + 30), (grip['x'] + 200, grip['y'] + 22))
    drag(page, (grip['x'] + 200, grip['y'] + 30), (grip['x'] + 200, grip['y'] + 50))
    quiet(page)
    assert len(asked(page, 'playlistMove')) == sent


def test_each_song_of_a_playlist_shows_its_place(page):
    open_list(page, 'Warm-up', 40)
    places = "() => [...document.querySelectorAll('.row:not([hidden])')].sort((a, b) => a.cell.n - b.cell.n).slice(0, 4).map(one => one.querySelector('.place').textContent)"
    assert page.evaluate(places) == ['1', '2', '3', '4']
    # In another order, each song keeps the number of its place.
    ids = playlist(page, 'Warm-up')
    order(page, 'BPM')
    shown = page.evaluate("() => [...document.querySelectorAll('.row:not([hidden])')].sort((a, b) => a.cell.n - b.cell.n).slice(0, 4).map(one => one.cell.id)")
    assert page.evaluate(places) == [str(ids.index(one) + 1) for one in shown]
    # So does the playlist of a folder. All music has no places.
    in_sidebar(page, 'Records').click()
    expect(row(page, 0).locator('.place')).to_have_text('1')
    in_sidebar(page, 'All music').click()
    expect(row(page, 0).locator('.place')).to_be_hidden()


def test_a_playlist_without_songs_says_what_to_do(page):
    open_list(page, 'Empty', 0)
    expect(page.locator('#listNone')).to_contain_text('Drag songs from All music onto “Empty”')
    # The words stand together, in the middle.
    head, more, box = [page.locator(one).bounding_box() for one in ('#listNone h2', '#listNone p', '#list')]
    assert 0 <= more['y'] - head['y'] - head['height'] < 16, (head, more)
    assert abs(head['y'] + head['height'] / 2 - box['y'] - box['height'] / 2) < 50, (head, box)
    picture(page, 'empty')


def test_a_carry_to_the_edge_takes_the_list_along(page):
    open_list(page, 'Warm-up', 40)
    ids = playlist(page, 'Warm-up')
    start, box = row(page, 0).bounding_box(), page.locator('#list').bounding_box()
    page.mouse.move(start['x'] + 200, start['y'] + 30)
    page.mouse.down()
    page.mouse.move(start['x'] + 200, box['y'] + box['height'] - 8, steps=6)
    until(page, 'document.querySelector("#list").scrollTop + document.querySelector("#list").clientHeight >= 40 * 48 - 1', 10)
    page.mouse.up()
    quiet(page)
    assert playlist(page, 'Warm-up') == [*ids[1:-1], ids[0], ids[-1]] or playlist(page, 'Warm-up') == [*ids[1:], ids[0]]


@opens(before=SLOW)
def test_a_playlist_is_sorted_with_fast_keys(page):
    open_list(page, 'Warm-up', 40)
    ids = playlist(page, 'Warm-up')
    row(page, 0).click(position={'x': 200, 'y': 20})
    for _ in range(6):
        page.keyboard.press('Alt+ArrowDown')
    page.keyboard.press('Alt+ArrowUp')
    quiet(page)
    assert playlist(page, 'Warm-up') == [*ids[1:6], ids[0], *ids[6:]]
    assert chosen(page) == [5]
    # Two take the same step, and stop at the top.
    page.keyboard.press('Shift+ArrowUp')
    for _ in range(9):
        page.keyboard.press('Alt+ArrowUp')
    quiet(page)
    pair = [ids[5], ids[0]]
    assert playlist(page, 'Warm-up') == pair + [one for one in ids if one not in pair]


def test_songs_leave_a_playlist_and_the_next_one_is_chosen(page):
    open_list(page, 'Closing', 12)
    ids = playlist(page, 'Closing')
    row(page, 2).click(position={'x': 200, 'y': 20})
    page.keyboard.press('Shift+ArrowDown')
    page.keyboard.press('Backspace')
    quiet(page)
    assert playlist(page, 'Closing') == ids[:2] + ids[4:]
    assert chosen(page) == [2]
    page.keyboard.press('Delete')
    quiet(page)
    assert playlist(page, 'Closing') == ids[:2] + ids[5:]
    # In All music and in the playlist of a folder, this key does nothing.
    sent = len(asked(page, 'playlistRemove'))
    for name, count in (('Records', '60'), ('All music', '5,000')):
        open_list(page, name, count)
        row(page, 2).click(position={'x': 200, 'y': 20})
        page.keyboard.press('Backspace')
    quiet(page)
    assert len(asked(page, 'playlistRemove')) == sent


def test_songs_leave_faster_than_the_answers(page):
    open_list(page, 'Closing', 12)
    before = playlist(page, 'Closing')
    page.evaluate('pretend.slow = 400')
    row(page, 2).click(position={'x': 200, 'y': 20})
    sent = len(asked(page, 'playlistRemove'))
    for _ in range(3):
        page.keyboard.press('Backspace')
    # Each press is about the next song, and the rows are gone before the first answer.
    assert ids_of(page, 9) == before[:2] + before[5:] and chosen(page) == [2]
    assert playlist(page, 'Closing') == before
    page.wait_for_timeout(1500)
    assert playlist(page, 'Closing') == before[:2] + before[5:] and ids_of(page, 9) == before[:2] + before[5:]
    assert len(asked(page, 'playlistRemove')) == sent + 3
    # In another order too, and a move right behind it.
    left = playlist(page, 'Closing')
    order(page, 'BPM')
    assert sorted_by(page) == 'BPM↑'
    page.wait_for_timeout(600)
    sorted_ids = ids_of(page, 9)
    assert sorted_ids != left and sorted(sorted_ids) == sorted(left)
    row(page, 0).click(position={'x': 200, 'y': 20})
    page.keyboard.press('Backspace')
    page.keyboard.press('Backspace')
    assert ids_of(page, 7) == sorted_ids[2:]
    # The numbers of the places close up as well.
    assert sorted(page.evaluate('[...document.querySelectorAll(".row:not([hidden]) .place")].map(one => +one.textContent)')) == [1, 2, 3, 4, 5, 6, 7]
    page.wait_for_timeout(1500)
    left = [one for one in left if one not in sorted_ids[:2]]
    assert playlist(page, 'Closing') == left and ids_of(page, 7) == sorted_ids[2:]
    order(page, '#')
    row(page, 0).click(position={'x': 200, 'y': 20})
    page.keyboard.press('Backspace')
    page.keyboard.press('Alt+ArrowDown')
    page.wait_for_timeout(1300)
    assert playlist(page, 'Closing') == [left[2], left[1], *left[3:]] == ids_of(page, 6)


def test_songs_that_could_not_leave_come_back(page):
    open_list(page, 'Closing', 12)
    before = playlist(page, 'Closing')
    page.evaluate("""() => {
      pretend.slow = 200
      pretend.answers.playlistRemove = () => { throw Error('The disk is full.') }
    }""")
    row(page, 0).click(position={'x': 200, 'y': 20})
    page.keyboard.press('Backspace')
    page.keyboard.press('Backspace')
    assert ids_of(page, 10) == before[2:]
    expect(page.locator('#say')).to_contain_text('The disk is full.')
    until(page, 'document.querySelectorAll(".row:not([hidden])").length === 12')
    assert ids_of(page, 12) == before == playlist(page, 'Closing')


@opens(before="""program => {
  const search = program.answers.search
  program.answers.search = async args => {
    if (args.playlist) await new Promise(done => setTimeout(done, program.late ?? 0))
    return search(args)
  }
}""")
def test_the_key_takes_out_what_the_hand_sees(page):
    # Another playlist is open, and its songs are still on their way. The numbers of the places are the same in both.
    open_list(page, 'Closing', 12)
    order(page, 'BPM')
    open_list(page, 'Warm-up', 40)
    before, other = playlist(page, 'Warm-up'), playlist(page, 'Closing')
    seen = ids_of(page, 1)[0]
    page.evaluate('pretend.late = 500')
    page.evaluate("""() => app.browse(app.playlists.find(one => one.name === 'Closing').key)""")
    page.locator('#list').press('Backspace')
    assert ids_of(page, 1)[0] != seen
    quiet(page)
    assert playlist(page, 'Closing') == other and playlist(page, 'Warm-up') == [one for one in before if one != seen]


def test_a_song_that_is_there_twice(page):
    page.evaluate('() => app.change("playlistAdd", { id: "own2", ids: ["22", "21"], twice: true })')
    open_list(page, 'Closing', 14)
    ids = playlist(page, 'Closing')
    twice = [n for n, id in enumerate(ids) if id == '21']
    assert len(twice) == 2
    page.locator('#screens button', has_text='Library').click()
    row(page, twice[1]).click(position={'x': 200, 'y': 20})
    assert chosen(page) == [twice[1]]
    page.keyboard.press('Backspace')
    quiet(page)
    assert playlist(page, 'Closing') == ids[:twice[1]] + ids[twice[1] + 1:]


def test_the_plus_shows_where_a_song_already_is(page):
    page.locator('#screens button', has_text='Library').click()
    row(page, 12).scroll_into_view_if_needed()
    row(page, 12).hover()
    row(page, 12).get_by_text('+', exact=True).click()
    menu = page.locator('#listMenu')
    lines = lambda: page.evaluate('() => [...document.querySelectorAll("#listMenu button")].map(one => [one.textContent, one.getAttribute("aria-checked")])')
    assert dict(lines()) == {'Friday at the Cellar': 'true', 'Warm-up': 'true', 'Closing': 'false',
                             'Everything from the last three summers that still works': 'false', 'Empty': 'false', 'New playlist…': None, 'Song info': None}
    picture(page, 'menu')
    menu.get_by_text('Closing').click()
    quiet(page)
    expect(page.locator('#say')).to_contain_text('added to “Closing”')
    assert '12' in playlist(page, 'Closing') and menu.is_hidden()
    # The playlists have the covers of the sidebar, and a command has none.
    row(page, 12).get_by_text('+', exact=True).click()
    until(page, "document.querySelectorAll('#listMenu .face img').length > 8")
    page.keyboard.press('Escape')
    # The tick goes away with a click.
    before = playlist(page, 'Warm-up')
    page.keyboard.press('Shift+Enter')
    expect(menu).to_be_visible()
    # Return right after it never takes the song out of a playlist: the line of the keys is one without a tick.
    assert page.evaluate('document.activeElement.getAttribute("aria-checked")') == 'false'
    menu.get_by_text('Warm-up').click()
    quiet(page)
    assert playlist(page, 'Warm-up') == [one for one in before if one != '12']
    # The same button closes it again.
    plus = row(page, 12).get_by_text('+', exact=True)
    plus.click()
    expect(menu).to_be_visible()
    plus.click()
    expect(menu).to_be_hidden()
    # The arrows go round, and a letter goes to the next line that begins with it.
    page.keyboard.press('Shift+Enter')
    line = lambda: page.evaluate('document.activeElement.textContent')
    page.keyboard.press('Home')
    page.keyboard.press('ArrowUp')
    assert line() == 'Song info'
    page.keyboard.press('ArrowDown')
    assert line() == 'Friday at the Cellar'
    page.keyboard.press('e')
    assert line().startswith('Everything')
    page.keyboard.press('e')
    assert line() == 'Empty'
    # A new one, only with the keyboard.
    page.keyboard.press('n')
    assert line() == 'New playlist…'
    page.keyboard.press('Enter')
    # Without a name there is nothing to make.
    expect(menu.get_by_role('button', name='Create')).to_be_disabled()
    page.keyboard.press('Enter')
    expect(menu).to_be_visible()
    page.keyboard.type('Late <b>hours</b>')
    page.keyboard.press('Enter')
    quiet(page)
    assert playlist(page, 'Late <b>hours</b>') == ['12']
    assert page.evaluate('document.activeElement.id') == 'list'
    # Escape changes nothing, and a key that stays down doesn't either.
    sent = len(asked(page))
    page.keyboard.down('Shift')
    page.keyboard.down('Enter')
    expect(menu).to_be_visible()
    for _ in range(3):
        page.keyboard.down('Enter')
    page.keyboard.up('Enter')
    page.keyboard.up('Shift')
    expect(menu).to_be_visible()
    page.keyboard.press('Escape')
    expect(menu).to_be_hidden()
    assert [op for op, _ in asked(page)[sent:] if op.startswith('playlist')] == []



def name_a_new_one(page, name, n=12):
    """+ beside a song, New playlist, and the name. Nothing has saved it yet."""
    row(page, n).scroll_into_view_if_needed()
    row(page, n).hover()
    row(page, n).get_by_text('+', exact=True).click()
    page.locator('#listMenu').get_by_text('New playlist').click()
    page.keyboard.type(name)


def test_every_way_out_of_the_menu_keeps_the_new_playlist(page):
    page.locator('#screens button', has_text='Library').click()
    menu, made = page.locator('#listMenu'), lambda: len(asked(page, 'playlistMake'))
    name_a_new_one(page, 'With the button')
    picture(page, 'naming')
    menu.get_by_role('button', name='Create').click()
    quiet(page)
    assert playlist(page, 'With the button') == ['12'] and menu.is_hidden()
    expect(page.locator('#say')).to_contain_text('added to “With the button”')
    name_a_new_one(page, 'With a click elsewhere')
    page.locator('#bar h1').click()
    quiet(page)
    assert playlist(page, 'With a click elsewhere') == ['12'] and menu.is_hidden()
    name_a_new_one(page, 'With the list')
    page.locator('#list').evaluate('list => { list.scrollTop += 200 }')
    until(page, "app.playlists.some(one => one.name === 'With the list')")
    # Tab goes to the button, and Space presses it.
    name_a_new_one(page, 'With Tab')
    page.keyboard.press('Tab')
    page.keyboard.press('Space')
    quiet(page)
    assert playlist(page, 'With Tab') == ['12']
    # Another Tab leaves the menu, so it closes, and the name is kept.
    name_a_new_one(page, 'With two Tabs')
    page.keyboard.press('Tab')
    page.keyboard.press('Tab')
    quiet(page)
    assert playlist(page, 'With two Tabs') == ['12'] and menu.is_hidden()
    # Each one is made once. Escape makes none, and neither does a menu that is closed after it.
    name_a_new_one(page, 'Oops')
    page.keyboard.press('Escape')
    expect(menu).to_be_hidden()
    page.keyboard.press('Shift+Enter')
    page.locator('#bar h1').click()
    page.wait_for_timeout(50)
    assert made() == 5 and not asked(page, 'mixPress')


def test_a_name_in_the_menu_is_saved_when_decks_quits(page):
    name_a_new_one(page, 'Half a na', 2)
    assert page.evaluate('decksBeforeQuit()')
    assert [one['name'] for one in asked(page, 'playlistMake')] == ['Half a na']


def test_an_empty_playlist_says_where_the_songs_are(page):
    page.get_by_role('button', name='New playlist').click()
    page.keyboard.type('Tonight')
    page.keyboard.press('Enter')
    none, go = page.locator('#listNone'), page.get_by_role('button', name='Go to All music')
    expect(none).to_contain_text('onto “Tonight” on the left')
    picture(page, 'empty')
    go.click()
    expect(none).to_be_hidden()
    assert page.evaluate('app.open') == 'all'
    row(page, 3).hover()
    row(page, 3).get_by_text('+', exact=True).click()
    page.locator('#listMenu').get_by_text('Tonight').click()
    quiet(page)
    assert playlist(page, 'Tonight') == ['3']
    # Other lists without songs don't offer it.
    page.locator('#search').fill('zzzz')
    expect(none).to_contain_text('No song with these words')
    expect(go).to_be_hidden()


def test_the_other_mouse_button_shows_what_is_possible(page):
    open_list(page, 'Closing', 12)
    ids = playlist(page, 'Closing')
    row(page, 1).click(button='right', position={'x': 200, 'y': 20})
    page.locator('#listMenu').get_by_text('Load on deck B').click()
    until(page, f'app.decks[1]?.id === "{ids[1]}"')
    row(page, 1).click(button='right', position={'x': 200, 'y': 20})
    page.locator('#listMenu').get_by_text('Remove from “Closing”').click()
    quiet(page)
    assert playlist(page, 'Closing') == [ids[0], *ids[2:]]
    expect(page.locator('#say')).to_contain_text('removed from “Closing”. ⌘Z brings it back.')
    # The + has the way out too, and the playlist that is open isn't offered.
    row(page, 0).hover()
    row(page, 0).get_by_text('+', exact=True).click()
    assert 'Closing' not in page.evaluate('() => [...document.querySelectorAll("#listMenu .lines button")].map(one => one.textContent)')
    page.locator('#listMenu').get_by_text('Remove from “Closing”').click()
    quiet(page)
    assert playlist(page, 'Closing') == ids[2:]


def test_a_search_in_a_playlist_goes_on_in_all_music(page):
    open_list(page, 'Closing', 12)
    assert page.locator('#search').get_attribute('placeholder') == 'Search in “Closing”'
    page.locator('#search').fill('etude river')
    page.get_by_role('button', name='Search in All music').click()
    until(page, "document.querySelector('#song-0')?.textContent.includes('Étude')")
    assert page.evaluate('app.open') == 'all' and page.locator('#search').input_value() == 'etude river'
    page.locator('#search').fill('zzzz')
    page.get_by_role('button', name='Clear the search').click()
    expect(page.locator('#count')).to_have_text('5,000 songs')
    assert page.locator('#search').input_value() == ''


# ---------- the wall of covers ----------

def test_the_wall_has_the_same_songs_and_the_same_hands(page):
    page.locator('#screens button', has_text='Library').click()
    page.locator('#list').focus()
    for _ in range(40):
        page.keyboard.press('ArrowDown')
    page.get_by_role('button', name='Covers', exact=True).click()
    # The chosen song stays on the screen.
    expect(row(page, 40)).to_be_visible()
    assert chosen(page) == [40] and page.locator('.row').count() == 0 and page.locator('.tile').count() < 90
    across = page.evaluate('() => { const top = one => one.getBoundingClientRect().top; const all = [...document.querySelectorAll(".tile:not([hidden])")]; const at = top(document.querySelector("#song-40")); return all.filter(one => top(one) === at).length }')
    assert across >= 5
    page.keyboard.press('ArrowRight')
    page.keyboard.press('ArrowDown')
    assert chosen(page) == [41 + across]
    page.keyboard.press('Home')
    until(page, '[...document.querySelectorAll(".tile:not([hidden]) img")].filter(one => one.src).length > 6')
    page.wait_for_timeout(200)
    picture(page, 'covers')
    row(page, 1).hover()
    row(page, 1).get_by_text('A', exact=True).click()
    until(page, 'app.decks[0]?.id === "1"')
    row(page, 2).locator('.listen').click()
    until(page, 'app.hearing?.id === "2"')
    # The same songs stay when the list comes back.
    page.get_by_role('button', name='List', exact=True).click()
    expect(row(page, 2)).to_be_visible()
    assert page.locator('.tile').count() == 0


def test_a_playlist_is_sorted_on_the_wall(page):
    page.locator('#screens button', has_text='Library').click()
    open_list(page, 'Warm-up', 40)
    page.get_by_role('button', name='Covers', exact=True).click()
    ids = playlist(page, 'Warm-up')
    start, end = row(page, 0).bounding_box(), row(page, 3).bounding_box()
    drag(page, (start['x'] + 60, start['y'] + 60), (end['x'] + 10, end['y'] + 60))
    quiet(page)
    assert playlist(page, 'Warm-up') == [*ids[1:3], ids[0], *ids[3:]]
    page.keyboard.press('Alt+ArrowRight')
    quiet(page)
    assert playlist(page, 'Warm-up') == [*ids[1:4], ids[0], *ids[4:]]


# ---------- a short listen ----------

def test_listening_from_the_cover_and_from_a_place_in_the_song(page):
    strip = row(page, 1).locator('.strip')
    box = strip.bounding_box()
    page.mouse.click(box['x'] + box['width'] / 2, box['y'] + 14)
    until(page, 'app.hearing?.id === "1"')
    seconds = page.evaluate('app.songs.get("1").seconds')
    assert abs(page.evaluate('app.hearing.time') - seconds / 2) < 5
    line = row(page, 1).locator('.strip u')
    expect(line).to_be_visible()
    assert abs(line.bounding_box()['x'] - box['x'] - box['width'] / 2) < 12
    # The button on the cover ends it, and begins another one at its first beat.
    row(page, 1).locator('.pic').hover()
    row(page, 1).get_by_role('button', name='Stop').click()
    until(page, '!app.hearing')
    expect(line).to_be_hidden()
    row(page, 0).locator('.pic').hover()
    row(page, 0).get_by_role('button', name='Listen to').click()
    until(page, 'app.hearing?.id === "0"')
    assert page.evaluate('app.hearing.time') < 3
    # When its row is gone, there is still a way to stop it.
    stop = page.locator('#listStop')
    expect(stop).to_be_hidden()
    in_sidebar(page, 'Records').click()
    expect(stop).to_be_visible()
    stop.click()
    until(page, '!app.hearing')
    expect(stop).to_be_hidden()
    # With the keys.
    page.keyboard.press('ArrowDown')
    page.keyboard.press('Shift+Space')
    until(page, 'app.hearing?.id === "101"')
    page.keyboard.press('Shift+Space')
    until(page, '!app.hearing')


def test_the_space_bar_listens_while_the_decks_are_empty(page):
    row(page, 2).click(position={'x': 200, 'y': 20})
    page.keyboard.press('Space')
    until(page, 'app.hearing?.id === "2"')
    page.keyboard.press('Space')
    until(page, '!app.hearing')
    # With a song on a deck, it is Play as always.
    page.keyboard.press('Enter')
    until(page, 'app.decks[0]?.id === "2" && app.loading[0] === null')
    page.keyboard.press('Space')
    until(page, 'app.moving(0)')
    assert page.evaluate('app.hearing') is None


def test_a_carry_from_the_cover_or_the_bars_starts_no_sound(page):
    open_list(page, 'Closing', 12)
    ids = playlist(page, 'Closing')
    for part in ('.pic', '.strip'):
        box = row(page, 0).locator(part).bounding_box()
        page.mouse.move(box['x'] + 20, box['y'] + 14)
        page.mouse.down()
        page.mouse.move(box['x'] + 34, box['y'] + 20, steps=4)
        expect(page.locator('#carried')).to_be_visible()
        page.mouse.up()
    page.wait_for_timeout(100)
    assert page.evaluate('app.hearing') is None and asked(page, 'audio') == []
    assert playlist(page, 'Closing') == ids


# ---------- the library changes ----------

def test_the_list_stays_under_the_hand_when_songs_arrive(page):
    page.evaluate('() => { document.querySelector("#list").scrollTop = 48 * 200 }')
    until(page, 'document.querySelector("#song-202:not([hidden])")')
    row(page, 202).click(position={'x': 200, 'y': 20})
    before = row(page, 202).bounding_box()['y']
    id = page.evaluate('document.querySelector("#song-202").cell.id')
    page.evaluate('''() => { const { list, search } = pretend.answers, fresh = [0, 1, 2].map(n => ({ ...pretend.tracks[0], id: 'new' + n, title: 'New ' + n }))
        pretend.answers.list = () => { const all = list(); return { ...all, tracks: [...fresh, ...all.tracks] } }
        pretend.answers.search = args => { const all = search(args); return { ...all, ids: [...fresh.map(one => one.id), ...all.ids] } }
        return app.refresh() }''')
    until(page, f'document.querySelector("#song-205")?.cell.id === "{id}"')
    assert row(page, 205).bounding_box()['y'] == before and chosen(page) == [205]
    page.locator('#list').press('Home')
    assert titles(page, 3) == ['New 0', 'New 1', 'New 2']


@opens(songs=0)
def test_a_library_without_songs(page):
    # The invitation to add music takes the place of the list, and nobody gets to what lies under it.
    expect(page.locator('#first')).to_be_visible()
    assert page.locator('.row').count() == 0
    assert page.evaluate("document.querySelector('#music').inert")
    for key in ('ArrowDown', 'End', 'Enter', 'Shift+Space', 'Shift+Enter', 'Backspace', 'Meta+a'):
        page.keyboard.press(key)
    expect(page.locator('#first')).to_be_visible()
    assert page.evaluate("pretend.asks.every(([op]) => !['mixLoad', 'choose'].includes(op) && !op.startsWith('playlistA'))")


def test_the_place_in_each_playlist_is_kept(page):
    page.evaluate('() => { document.querySelector("#list").scrollTop = 48 * 300 }')
    until(page, 'document.querySelector("#song-301:not([hidden])")')
    row(page, 301).click(position={'x': 200, 'y': 20})
    open_list(page, 'Warm-up', 40)
    assert chosen(page) == [0]
    open_list(page, 'All music', '5,000')
    expect(row(page, 301)).to_be_visible()
    assert chosen(page) == [301]


# ---------- thousands ----------

# The work for one picture while the list goes by, in milliseconds: the rows with their layout, and what all parts draw.
SCROLL = '''async ([step, pictures]) => {
  const list = document.querySelector('#list'), rows = list.onscroll, work = []
  let spent = 0
  list.onscroll = event => { const start = performance.now(); rows(event); list.scrollHeight; spent += performance.now() - start }
  frameTimes.length = 0
  for (let n = 0; n < pictures; n++) {
    list.scrollTop += step
    await new Promise(done => requestAnimationFrame(() => setTimeout(done)))
    work.push(spent)
    spent = 0
  }
  list.onscroll = rows
  const drawn = frameTimes.map(one => one[1])
  const say = all => { all.sort((a, b) => a - b); return [all.reduce((sum, one) => sum + one, 0) / all.length, all[Math.floor(all.length * .99)]].map(one => +one.toFixed(2)) }
  return { rows: say(work), drawn: say(drawn), top: list.scrollTop }
}'''


def scrolls(page, songs):
    for n in (0, 1):
        load(page, n, n)
        until(page, f'app.decks[{n}]')
        page.evaluate('n => app.press(n, "play")', n)
    until(page, 'app.moving(0) && app.moving(1)')
    for look in ('List', 'Covers'):
        page.get_by_role('button', name=look, exact=True).click()
        for step, pictures, most in ((23, 90, 6), (900, 60, 9)):
            # Another job on the same machine can slow one try. Rows that are too slow are so each time.
            for _ in range(3):
                page.evaluate('() => { document.querySelector("#list").scrollTop = 0 }')
                cost = page.evaluate(SCROLL, [step, pictures])
                print(f'        {songs:,} songs, {look}, {step} pixels for each picture: rows {cost["rows"][0]} ms and at most {cost["rows"][1]}, '
                      f'all parts together {cost["drawn"][0]} ms and at most {cost["drawn"][1]}')
                assert cost['top'] > 0
                if cost['rows'][0] < most:
                    break
            # A picture has 16.7 ms. A machine of GitHub is a few times slower than a Mac.
            # Other machines are shared, and their times mean nothing.
            # 900 pixels are a whole new screen of rows. WebKit needs 5 to 8.5 ms for it there. On 2026-12-26 that was the same
            # before and after the redesign, in five turns on one machine: 5.9 and 5.6 ms on average.
            assert cost['rows'][0] < most or not os.getenv('GITHUB_ACTIONS'), cost


# The pretend program lives in the page. With a pause before each answer, making one doesn't count as work of the rows.
PAUSE = 'pretend => { pretend.slow = 4 }'


@opens(size=(1728, 1080), before=PAUSE)
def test_scrolling_with_5000_songs_and_both_decks(page):
    scrolls(page, 5000)
    assert page.evaluate('document.querySelectorAll("#sheet > *").length') < 140


@opens(songs=50000, size=(1728, 1080), before=PAUSE)
def test_scrolling_with_50000_songs_and_both_decks(page):
    expect(page.locator('#count')).to_have_text('50,000 songs')
    scrolls(page, 50000)
    page.get_by_role('button', name='List', exact=True).click()
    page.locator('#list').press('End')
    expect(row(page, 49999)).to_be_visible()


def three_screens(page, size):
    """Nothing is wider than its place, in any screen, with a song on each deck."""
    load(page, 0, 2)
    load(page, 1, 5)
    until(page, 'app.decks[0] && app.decks[1]')
    page.evaluate('() => app.press(0, "play")')
    fits = """() => ['#bar', '#list'].every(one => document.querySelector(one).scrollWidth <= document.querySelector(one).clientWidth)"""
    for name in ['One deck', 'Two decks', 'Library', 'Covers']:
        page.get_by_role('button', name=name, exact=True).click()
        page.wait_for_timeout(500)
        assert page.evaluate(fits), name
        picture(page, f'{size}-{name.replace(" ", "-")}')
    # The cover ends above the title.
    image, words = row(page, 0).locator('img').bounding_box(), row(page, 0).locator('b').bounding_box()
    assert abs(image['width'] - image['height']) < 1 and image['y'] + image['height'] < words['y']


@opens(size=(1180, 760))
def test_the_screens_in_a_small_window(page):
    three_screens(page, 'small')


def test_the_screens(page):
    three_screens(page, 'middle')


@opens(size=(1728, 1080))
def test_the_screens_in_a_large_window(page):
    three_screens(page, 'large')


# The first rows come with an answer, a moment after the page is ready.
for name, test in list(globals().items()):
    if name.startswith('test_'):
        *more, begins = getattr(test, 'opens', STANDARD)
        test.opens = *more, begins if begins != STANDARD[3] else begins + " && document.querySelector('#song-0, #listNone:not([hidden])')"

@opens(songs=60)
def test_the_song_under_the_hand_goes_on_the_deck(page):
    """Three are chosen and the third one is dragged. A deck takes one song: that one."""
    page.locator('#song-0 b').click()
    page.locator('#song-2 b').click(modifiers=['Shift'])
    third = page.evaluate("document.querySelector('#song-2').cell.id")
    page.locator('#song-2 b').hover()
    page.mouse.down()
    box = page.locator('#decks .name.b').bounding_box()
    page.mouse.move(box['x'] + 40, box['y'] + 20, steps=6)
    page.mouse.up()
    until(page, f"app.decks[1]?.id === '{third}'")


@opens(songs=60)
def test_a_disk_that_is_out_and_delete_in_all_music(page):
    note = page.locator('#sheet [role=option]', has_text='Silver Circle').locator('.note')
    expect(note).to_have_text('File is missing')
    page.evaluate('pretend.music.folders[0].there = false; app.refresh()')
    page.evaluate("app.sources()")
    expect(note).to_have_text('Disk not connected')
    page.keyboard.press('Escape')
    page.locator('#song-0 b').click()
    page.keyboard.press('Backspace')
    expect(page.locator('#say')).to_have_text('Songs can only be removed from a playlist.')
    assert page.evaluate('app.songs.size') == 60


if __name__ == '__main__':
    run(globals())
