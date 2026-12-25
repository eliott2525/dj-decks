"""Music in: folders and dropped songs, how far Decks is with them, the first start, and the songs that need the owner."""
from hand import asked, deck, expect, opens, picture, run, until, work

# One look that the test holds in its hand: it ends with `finish(answer)`.
HELD = """pretend => {
  window.looks = []
  const hold = args => new Promise(done => looks.push({ args, done }))
  Object.assign(pretend.answers, { choose: hold, dropped: hold, resume: hold })
  window.step = (stage, done, total) => pretend.tell({ progress: { stage, done, total, name: 'a.mp3' } })
  window.finish = (look, more) => looks.shift().done({ stopped: false, warnings: [], look: { places: [], troubles: [], new: 0, changed: 1, ...look }, ...more })
}"""


def line(page, words, how=''):
    """The one line of the sidebar: what Decks does, and how far it is."""
    expect(page.locator('#progress span')).to_have_text(words)
    expect(page.locator('#progress small')).to_have_text(how)


def add(page):
    return page.get_by_role('button', name='Add music', exact=True).first


def folders(page):
    page.locator('#folders').click()
    return page.get_by_role('dialog', name='Folders')


def no_file(page, n):
    """So many songs have lost their file, and the sidebar says it under “Folders”."""
    expect(page.locator('#missing')).to_be_visible(visible=bool(n))
    if n:
        expect(page.locator('#missing')).to_have_text(f'{n} file{"" if n == 1 else "s"} missing')


def unsure(page, n):
    until(page, f'app.doubts().length === {n}')


def doubt(page, song, *issues):
    page.evaluate("([id, issues]) => { Object.assign(pretend.tracks[id], { issues, review: 'Check' }); return app.refresh() }", [song, issues])


def question(page, song):
    """The question about this song, at a button as the list has it in its row."""
    page.evaluate("""id => {
      const at = document.createElement('button')
      at.id = 'at'
      at.textContent = app.doubt(id)
      at.style.cssText = 'position:absolute;left:300px;top:600px;z-index:1'
      document.body.append(at)
      at.onclick = () => app.question(id, at)
    }""", song)
    page.locator('#at').click()
    return page.locator('#question')


def pause(page):
    """Two clicks on the same place within half a second are one double-click. A hand that means two is slower."""
    page.wait_for_timeout(600)


def said(page):
    return page.locator('#say')


def missing(page, *ids):
    """These songs lose their file, and the page hears of it with the next list."""
    page.evaluate('ids => { for (const id of ids) pretend.tracks[id].available = false; return app.refresh() }', ids)


def test_a_folder_is_added(page):
    add(page).click()
    expect(page.locator('#in')).to_contain_text('of 60')
    assert asked(page, 'choose') == [{}]


@opens(songs=0, before=HELD)
def test_the_first_start_has_one_sentence_and_one_button(page):
    first = page.locator('#first')
    expect(first).to_contain_text('Add your music')
    expect(first.get_by_role('button')).to_have_count(1)
    picture(page, 'first')
    first.get_by_role('button', name='Choose a folder…').click()
    until(page, 'looks.length === 1')
    page.evaluate("step('Scanning', 0, 0)")
    expect(first).to_contain_text('Looking through your music')
    expect(first.get_by_role('button')).to_be_hidden()
    # The songs are in the library before the first of them is prepared, and the list shows them then.
    page.evaluate("""() => {
      const list = pretend.answers.list
      const song = { id: 'x', title: 'New one', artist: 'Somebody', album: '', seconds: 200, grid: null, key: null, wheel: null,
        review: null, issues: [], gridEdited: false, keyEdited: false, available: true, waiting: 'analysis' }
      pretend.answers.list = () => ({ ...list(), tracks: [song], folders: ['/Music'] })
      pretend.answers.search = () => ({ ids: ['x'], items: null })
      step('Analysing', 0, 1)
    }""")
    expect(first).to_be_hidden()
    expect(page.locator('#music')).to_contain_text('New one')
    line(page, 'Preparing', '0 of 1')
    page.evaluate('finish({ new: 1 })')
    expect(said(page)).to_have_text('1 song added.')


@opens(songs=0, before=HELD)
def test_a_folder_without_songs_says_so(page):
    page.locator('#first').get_by_role('button').click()
    until(page, 'looks.length === 1')
    page.evaluate("""finish({ places: ['/m'], troubles: [
      { kind: 'file', place: '/m/a.ogg', why: "This is a kind of music file that we don't read: OGG." },
      { kind: 'file', place: '/m/c.mp3', why: "This isn't music, or it is a kind of music file that we don't read." },
      { kind: 'file', place: '/m/iCloud samples/Blink/b.mp3', why: 'This file is damaged.' }] })""")
    expect(page.locator('#first')).to_contain_text('Decks can’t use the files that it found.')
    expect(said(page)).to_have_text('3 files can’t be used. “Folders” says why.')
    page.locator('#first').get_by_role('button', name='Show why').click()
    dialog = page.get_by_role('dialog', name='Folders')
    expect(dialog).to_contain_text('1 file · Damaged, or without music in it')
    dialog.get_by_text('1 file · Damaged', exact=True).click()
    expect(dialog).to_contain_text('/m/iCloud samples/Blink/b.mp3')
    expect(dialog).to_contain_text('It plays MP3, AAC, ALAC, FLAC, WAV and AIFF.')


@opens(before="pretend => { pretend.answers.list = () => { throw Error('The library is newer than this Decks.') } }", begins='app.failed')
def test_a_library_that_does_not_open_can_be_tried_again(page):
    first = page.locator('#first')
    expect(first).to_contain_text('The library is newer than this Decks.')
    page.evaluate("pretend.answers.list = () => ({ tracks: [], folders: [], model: true, playlists: [], deleted: [], canUndo: false })")
    first.get_by_role('button', name='Try again').click()
    expect(first).to_contain_text('Add your music')


@opens(before=HELD)
def test_stop_and_go_on(page):
    add(page).click()
    until(page, 'looks.length === 1')
    # The panel is still open, so nothing runs.
    expect(page.locator('#progress')).to_be_hidden()
    page.evaluate("step('Scanning', 12, 0)")
    line(page, 'Finding music')
    page.evaluate("step('Analysing', 1200, 5000)")
    line(page, 'Preparing', '1,200 of 5,000')
    expect(page.locator('#progress [role=progressbar]')).to_have_attribute('aria-valuenow', '24')
    picture(page, 'preparing')
    page.get_by_role('button', name='Stop preparing music').click()
    until(page, "pretend.asks.some(([op]) => op === 'cancel')")
    page.evaluate('finish({}, { stopped: true })')
    # Song 7 waits for its analysis and song 8 for the model.
    line(page, 'Stopped', '2 songs wait')
    before = len(asked(page, 'continue'))
    pause(page)
    page.get_by_role('button', name='Go on preparing music').click()
    until(page, f"pretend.asks.filter(([op]) => op === 'continue').length === {before + 1}")
    assert asked(page, 'continue')[-1] == {'look': True}
    expect(page.locator('#progress')).to_be_hidden()


def test_the_model_listens_in_one_line(page):
    page.evaluate('pretend.tell({ listening: { on: true, warnings: [], error: null } })')
    line(page, 'Listening', '2 songs left')
    # Each song says when it is ready, and the number follows.
    page.evaluate('pretend.tell({ song: { ...pretend.tracks[8], waiting: null, review: null, issues: [] } })')
    line(page, 'Listening', '1 song left')
    page.evaluate('pretend.tell({ listening: { on: false, warnings: [], error: null } })')
    expect(page.locator('#progress')).to_be_hidden()


@opens(before="""pretend => {
  pretend.answers.continue = () => new Promise(done => { window.quiet = () => done({ stopped: false, warnings: [] }) })
}""")
def test_a_look_that_nobody_asked_for_speaks_late(page):
    page.evaluate("pretend.tell({ progress: { stage: 'Scanning', done: 1, total: 9, name: 'a' } })")
    page.wait_for_timeout(300)
    expect(page.locator('#progress')).to_be_hidden()
    line(page, 'Finding music', '1 of 9')
    page.evaluate('quiet()')
    expect(page.locator('#progress')).to_be_hidden()
    expect(said(page)).to_be_hidden()


def test_a_copy_to_a_stick_is_not_new_music(page):
    page.evaluate("pretend.tell({ progress: { stage: 'Copying', done: 3, total: 9, name: 'a' } })")
    page.wait_for_timeout(100)
    expect(page.locator('#progress')).to_be_hidden()


def test_a_dismissed_panel_changes_nothing(page):
    page.evaluate('() => { pretend.music.chosen = null }')
    lists = len(asked(page, 'list'))
    add(page).click()
    until(page, "pretend.asks.some(([op]) => op === 'choose')")
    page.wait_for_timeout(200)
    expect(said(page)).to_be_hidden()
    assert len(asked(page, 'list')) == lists


def test_a_click_right_after_a_dismissed_panel_counts(page):
    page.evaluate('() => { pretend.music.chosen = null }')
    # Both clicks are a few milliseconds apart, in the same place, and the panel was dismissed between them.
    add(page).click()
    until(page, "pretend.asks.filter(([op]) => op === 'choose').length === 1")
    page.wait_for_timeout(60)
    add(page).click()
    until(page, "pretend.asks.filter(([op]) => op === 'choose').length === 2")


@opens(before=HELD)
def test_files_from_finder_are_dropped_on_the_window(page):
    page.evaluate("dispatchEvent(new CustomEvent('decks-over', { detail: true }))")
    expect(page.locator('#drop')).to_be_visible()
    picture(page, 'drop')
    page.evaluate("dispatchEvent(new CustomEvent('decks-over', { detail: false }))")
    expect(page.locator('#drop')).to_be_hidden()
    page.evaluate('pretend.tell({ dropped: { count: 2 } })')
    until(page, 'looks.length === 1')
    assert asked(page, 'dropped') == [{}]
    # More music comes before the first is ready. Both questions get the answer of the one look, and it is said once.
    page.evaluate('pretend.tell({ dropped: { count: 1 } })')
    until(page, 'looks.length === 2')
    page.evaluate("""() => {
      window.heard = []
      new MutationObserver(() => heard.push(document.getElementById('say').textContent)).observe(document.getElementById('say'), { childList: true })
      finish({ new: 14 }); finish({ new: 14 })
    }""")
    expect(said(page)).to_have_text('14 songs added.')
    page.wait_for_timeout(200)
    assert page.evaluate('heard') == ['14 songs added.']


@opens(before=HELD)
def test_what_went_wrong_is_one_sentence(page):
    add(page).click()
    until(page, 'looks.length === 1')
    page.evaluate("""finish({ new: 0, troubles: [{ kind: 'file', place: '/m/Long Night.mp3', why: "This song is in iCloud and not on this disk. Download it first." }] })""")
    expect(said(page)).to_have_text('“Long Night.mp3” can’t be used: in iCloud, and not on this Mac.')
    dialog = folders(page)
    dialog.get_by_text('1 file · In iCloud').click()
    expect(dialog).to_contain_text('Download them in Finder')
    # The next look in the same place finds it whole.
    dialog.get_by_role('button', name='Look for new music').click()
    until(page, 'looks.length === 1')
    page.evaluate("finish({ places: ['/m'], new: 1 })")
    expect(said(page)).to_have_text('1 song added.')
    expect(dialog).not_to_contain_text('iCloud')


def test_a_folder_is_forgotten_after_a_question(page):
    # The Mac puts everything of the owner into a folder with their name. That part says nothing to them.
    place = '/'.join(['', 'Users', 'somebody', 'Downloads', 'Bought'])
    page.evaluate("place => pretend.music.folders.push({ place, songs: 40, there: true, waits: false })", place)
    dialog = folders(page)
    expect(dialog).to_contain_text('~/Downloads/Bought')
    dialog.get_by_role('button', name='Forget the folder Bought').click()
    expect(dialog).to_contain_text('The files stay on the disk')
    picture(page, 'forget')
    assert not asked(page, 'leave')
    dialog.get_by_role('button', name='Keep').click()
    expect(dialog).not_to_contain_text('The files stay on the disk')
    dialog.get_by_role('button', name='Forget the folder Bought').click()
    dialog.get_by_role('button', name='Forget', exact=True).click()
    expect(said(page)).to_contain_text('“Bought” is forgotten')
    assert asked(page, 'leave') == [{'place': place}]
    expect(dialog).not_to_contain_text('Bought')


@opens(before=HELD)
def test_a_folder_leaves_while_music_is_prepared(page):
    add(page).click()
    until(page, 'looks.length === 1')
    page.evaluate("step('Analysing', 3, 90)")
    dialog = folders(page)
    dialog.get_by_role('button', name='Forget the folder Records').click()
    dialog.get_by_role('button', name='Forget', exact=True).click()
    until(page, "pretend.asks.some(([op]) => op === 'cancel')")
    page.wait_for_timeout(100)
    # The program is still busy with it.
    assert not asked(page, 'leave')
    page.evaluate('finish({}, { stopped: true })')
    until(page, "pretend.asks.some(([op]) => op === 'leave')")
    # And then it goes on with the others.
    until(page, "pretend.asks.at(-1)[0] !== 'leave' && pretend.asks.filter(([op]) => op === 'continue').length === 2")


def test_a_song_without_a_file_is_found_again(page):
    # Song 6 has no file.
    no_file(page, 1)
    dialog = folders(page)
    title = page.evaluate('app.songs.get("6").title')
    expect(dialog).to_contain_text('1 song without a file')
    expect(dialog).to_contain_text('/Music/Records/2019')
    picture(page, 'missing')
    dialog.get_by_role('button', name=f'Find {title}', exact=True).click()
    until(page, "pretend.asks.some(([op]) => op === 'choose')")
    assert asked(page, 'choose') == [{'find': '6'}]
    expect(said(page)).to_have_text(f'“{title}” is back.', timeout=8000)
    expect(dialog).not_to_contain_text('without a file')
    no_file(page, 0)


def test_a_song_without_a_file_is_taken_out_and_comes_back(page):
    dialog = folders(page)
    title = page.evaluate('app.songs.get("6").title')
    dialog.get_by_role('button', name=f'Take {title} out of the library').click()
    expect(said(page)).to_have_text(f'“{title}” taken out. ⌘Z brings it back.')
    until(page, '!app.songs.has("6")')
    expect(dialog).not_to_contain_text('without a file')
    page.evaluate("app.change('undo', {})")
    until(page, 'app.songs.has("6")')
    expect(dialog).to_contain_text('1 song without a file')
    no_file(page, 1)


def test_a_song_whose_place_nobody_knows(page):
    """Another song has the name of its file now."""
    page.evaluate("""() => {
      const music = pretend.answers.music
      pretend.answers.music = args => { const answer = music(args); answer.missing.find(one => one.id === '6').places = []; return answer }
    }""")
    dialog = folders(page)
    title = page.evaluate('app.songs.get("6").title')
    expect(dialog).to_contain_text('Decks doesn’t know where it was. Its file may hold another song now.')
    expect(dialog.get_by_role('button', name=f'Find {title}', exact=True)).to_be_visible()
    page.evaluate('app.about("6")')
    expect(page.get_by_role('dialog', name=title)).to_contain_text('Decks doesn’t know where it was.')


def test_a_double_click_takes_one_song_out(page):
    missing(page, '61', '62')
    dialog = folders(page)
    no_file(page, 3)
    titles = page.evaluate("Object.fromEntries(['6', '61', '62'].map(id => [id, app.songs.get(id).title]))")
    # The panel is drawn once more when the last answer is there.
    pause(page)
    # The program answers at once, so another song is under the finger when it comes down again.
    dialog.get_by_role('button', name=f'Take {titles["6"]} out of the library').hover()
    box = dialog.get_by_role('button', name=f'Take {titles["6"]} out of the library').bounding_box()
    at = box['x'] + box['width'] / 2, box['y'] + box['height'] / 2
    page.mouse.click(*at)
    until(page, '!app.songs.has("6")')
    page.mouse.click(*at, click_count=2)
    expect(said(page)).to_have_text(f'“{titles["6"]}” taken out. ⌘Z brings it back.')
    no_file(page, 2)
    assert asked(page, 'takeOut') == [{'ids': ['6']}]
    # Now it takes its time. One double-click, and one more click that comes too late to belong to it.
    page.evaluate("""() => {
      const takeOut = pretend.answers.takeOut
      pretend.answers.takeOut = async args => { await new Promise(next => setTimeout(next, 1500)); return takeOut(args) }
    }""")
    button = dialog.get_by_role('button', name=f'Take {titles["61"]} out of the library')
    button.dblclick()
    page.wait_for_timeout(700)
    button.click()
    expect(said(page)).to_have_text(f'“{titles["61"]}” taken out. ⌘Z brings it back.')
    no_file(page, 1)
    page.wait_for_timeout(300)
    assert asked(page, 'takeOut') == [{'ids': ['6']}, {'ids': ['61']}]
    page.evaluate("app.change('undo', {}).then(() => app.change('undo', {}))")
    until(page, 'app.songs.has("6") && app.songs.has("61")')
    no_file(page, 3)


@opens(before=HELD)
def test_a_double_click_is_one_click_everywhere_else(page):
    add(page).dblclick()
    until(page, 'looks.length === 1')
    page.evaluate("step('Analysing', 3, 90)")
    before = len(asked(page, 'continue'))
    # “Go on” stands where “Stop” was.
    page.get_by_role('button', name='Stop preparing music').dblclick()
    page.evaluate('finish({}, { stopped: true })')
    expect(page.get_by_role('button', name='Go on preparing music')).to_be_visible()
    page.wait_for_timeout(200)
    assert (len(asked(page, 'choose')), len(asked(page, 'cancel')), len(asked(page, 'continue'))) == (1, 1, before)
    page.locator('#folders').dblclick()
    dialog = page.get_by_role('dialog', name='Folders')
    expect(dialog).to_be_visible()
    dialog.get_by_role('button', name='Forget the folder Records').dblclick()
    expect(dialog.get_by_role('button', name='Keep')).to_be_visible()
    assert not asked(page, 'leave')
    dialog.get_by_role('button', name='Forget', exact=True).dblclick()
    until(page, "pretend.asks.some(([op]) => op === 'leave')")
    page.wait_for_timeout(200)
    assert len(asked(page, 'leave')) == 1


def test_an_undo_right_after_taking_out(page):
    """Both within a quarter of a second, so the number of missing songs is the same as before."""
    dialog = folders(page)
    expect(dialog).to_contain_text('1 song without a file')
    page.evaluate("""async () => {
      document.querySelector('[data-key="out 6"]').click()
      while (app.songs.has('6')) await new Promise(next => setTimeout(next))
      await app.change('undo', {})
    }""")
    page.wait_for_timeout(600)
    expect(dialog).to_contain_text('1 song without a file')
    no_file(page, 1)


def test_a_song_that_the_folders_know_before_the_list(page):
    """The answer about the missing songs comes first, and the list with the song in it a moment later."""
    dialog = folders(page)
    expect(dialog).to_contain_text('1 song without a file')
    no_file(page, 1)
    page.evaluate("""async () => {
      const soon = ms => new Promise(next => setTimeout(next, ms))
      document.querySelector('[data-key="out 6"]').click()
      while (app.songs.has('6')) await soon()
      await soon(30)
      pretend.answers.undo({})
      app.about('3')
      await soon(30)
      document.querySelector('#have .back').click()
      await soon(30)
      await app.refresh()
    }""")
    expect(dialog).to_contain_text('1 song without a file')
    no_file(page, 1)


def test_a_click_counts_while_songs_arrive(page):
    """The panel isn't drawn again under a finger that is down."""
    dialog = folders(page)
    unsure(page, 1)
    button = dialog.get_by_role('button', name='Forget the folder Records')
    button.hover()
    page.mouse.down()
    doubt(page, '20', 'No steady beat found.')
    unsure(page, 2)
    page.mouse.up()
    expect(dialog.get_by_role('button', name='Keep')).to_be_visible()
    expect(dialog).to_contain_text('2 songs to check')
    dialog.get_by_role('heading', name='Where your music is').hover()
    page.mouse.down()
    doubt(page, '21', 'No steady beat found.')
    unsure(page, 3)
    expect(dialog).to_contain_text('2 songs to check')
    page.mouse.up()
    expect(dialog).to_contain_text('3 songs to check')


def test_a_disk_that_is_away_is_not_a_wall_of_missing_songs(page):
    page.evaluate("""() => {
      pretend.music.folders.push({ place: '/Volumes/Old disk/Vinyl', songs: 60, there: false, waits: false })
      for (let id = 100; id < 160; id++) pretend.music.lost[id] = '/Volumes/Old disk/Vinyl'
    }""")
    missing(page, *map(str, range(100, 160)))
    until(page, "pretend.asks.some(([op]) => op === 'music')")
    dialog = folders(page)
    expect(dialog).to_contain_text('60 songs wait for it. Connect its disk, or find the folder.')
    # Only song 6. The disk brings the others back by itself.
    no_file(page, 1)
    expect(dialog).to_contain_text('1 song without a file')
    picture(page, 'away')
    # The folder has another name now. All of its songs are found with one choice, and the old name leaves by itself.
    page.evaluate("""() => {
      const choose = pretend.answers.choose
      pretend.answers.choose = async args => { for (let id = 100; id < 160; id++) pretend.tracks[id].available = true; return choose(args) }
    }""")
    dialog.get_by_role('button', name='Find the folder Vinyl').click()
    until(page, "pretend.asks.some(([op]) => op === 'leave')", 8)
    assert asked(page, 'leave') == [{'place': '/Volumes/Old disk/Vinyl'}]
    expect(said(page)).to_have_text('Found again: “Vinyl”.')
    expect(dialog).not_to_contain_text('Old disk')


def test_a_key_is_corrected(page):
    page.evaluate("Object.assign(pretend.tracks[20], { wheel: '9A', key: 'Em' })")
    doubt(page, '20', 'The key may be wrong.')
    dialog = folders(page)
    title = page.evaluate('app.songs.get("20").title')
    key = dialog.get_by_label('Key of ' + title, exact=True)
    expect(key).to_have_value('9A')
    assert key.evaluate('list => list.selectedOptions[0].textContent') == 'Em · 9A'
    # Every name on the wheel, as the program reads it.
    names = key.evaluate('list => [...list.options].map(one => one.textContent)')
    assert all(name in names for name in ['Am · 8A', 'C · 8B', 'Abm · 1A', 'B · 1B', 'Dbm · 12A', 'E · 12B', 'Gbm · 11A']), names
    key.select_option('8A')
    until(page, "pretend.asks.some(([op]) => op === 'edit')")
    assert asked(page, 'edit') == [{'id': '20', 'field': 'key', 'value': '8A'}]


def test_a_song_with_wrong_beats_opens_on_a_free_deck(page):
    page.evaluate('app.show("music")')
    dialog = folders(page)
    title = page.evaluate('app.songs.get("3").title')
    expect(dialog).to_contain_text('No steady beat found.')
    dialog.get_by_role('button', name=f'Look at the beat lines of {title} on a deck').click()
    until(page, 'app.decks[0]?.id === "3" && app.view === "two"')
    # The list stays open beside the decks, for the next song.
    expect(dialog).to_be_visible()
    page.evaluate("app.press(0, 'play')")
    until(page, 'app.decks[0].busy')
    pause(page)
    dialog.get_by_role('button', name=f'Look at the beat lines of {title} on a deck').click()
    until(page, 'app.decks[1]?.id === "3"')
    assert deck(page, 0)['busy']


def test_the_question_about_the_first_beat(page):
    doubt(page, '20', 'The first beat of the bar may be wrong.')
    until(page, 'app.doubts().join() === "3,20"')
    assert page.evaluate('app.doubt("20")') == 'Check first beat' and page.evaluate('app.doubt("21")') is None
    pop = question(page, '20')
    expect(pop).to_contain_text('Is the first beat of the bar right?')
    expect(page.locator('#at')).to_have_attribute('aria-expanded', 'true')
    picture(page, 'question')
    # The answer names the deck that is free, and closes the question. The owner listens there.
    pop.get_by_text('Look on deck A').click()
    until(page, 'app.decks[0]?.id === "20"')
    expect(pop).to_be_hidden()
    assert not asked(page, 'edit')
    # Then the beats are right as they are.
    page.locator('#at').click()
    expect(pop).to_contain_text('Look on deck B')
    grid = page.evaluate('app.songs.get("20").grid')
    pop.get_by_text('It’s right').click()
    until(page, "pretend.asks.some(([op]) => op === 'edit')")
    assert asked(page, 'edit') == [{'id': '20', 'field': 'grid', 'value': grid}]
    expect(pop).to_be_hidden()
    until(page, 'app.doubts().join() === "3"')


def test_a_first_beat_that_nobody_knows_is_asked_after_the_beats(page):
    page.evaluate("pretend.tracks[20].grid.bar = false")
    doubt(page, '20', 'The beats may be wrong.', 'The first beat of the bar is unknown.')
    # The program forgets only the doubt that was answered.
    page.evaluate("""() => {
      const edit = pretend.answers.edit
      pretend.answers.edit = args => {
        const answer = edit(args)
        pretend.tracks[20].issues = answer.track.issues = ['The first beat of the bar is unknown.']
        return answer
      }
    }""")
    pop = question(page, '20')
    expect(pop).to_contain_text('Are the beat lines right?')
    pop.get_by_text('It’s right').click()
    expect(pop).to_contain_text('Where does the bar begin?')
    assert asked(page, 'edit')[0]['value']['bar'] is False
    expect(pop.get_by_role('button')).to_have_count(1)


@opens(before="""pretend => {
  const edit = pretend.answers.edit
  pretend.answers.edit = args => {
    pretend.tracks[args.id].issues = []
    return edit({ ...args, value: 'Em' })
  }
}""")
def test_the_question_about_the_key(page):
    page.evaluate("Object.assign(pretend.tracks[20], { wheel: '9A', key: 'Em' })")
    doubt(page, '20', 'The key may be wrong.')
    pop = question(page, '20')
    expect(pop).to_contain_text('Is the key right?')
    picture(page, 'question-key')
    # The keys are in the question, and Escape gives them back to the words in the list.
    expect(pop).to_be_focused()
    page.keyboard.press('Tab')
    expect(pop.locator('select')).to_be_focused()
    page.keyboard.press('Escape')
    expect(pop).to_be_hidden()
    expect(page.locator('#at')).to_be_focused()
    page.keyboard.press('Enter')
    pop.get_by_text('It’s Em').click()
    until(page, "pretend.asks.some(([op]) => op === 'edit')")
    assert asked(page, 'edit') == [{'id': '20', 'field': 'key', 'value': '9A'}]
    expect(pop).to_be_hidden()


def test_a_question_closes_with_a_click_elsewhere_and_a_second_click(page):
    pop = question(page, '3')
    # Decks found no beats, so there is nothing to confirm.
    expect(pop).to_contain_text('Does this song have a steady beat?')
    expect(pop.get_by_role('button')).to_have_count(1)
    page.locator('#at').click()
    expect(pop).to_be_hidden()
    page.locator('#at').click()
    expect(pop).to_be_visible()
    page.mouse.click(1000, 20)
    expect(pop).to_be_hidden()


def test_one_song_alone(page):
    page.evaluate('app.about("12")')
    title = page.evaluate('app.songs.get("12").title')
    dialog = page.get_by_role('dialog', name=title)
    expect(dialog).to_contain_text('Decks found it')
    dialog.get_by_label('Key of ' + title).select_option('5B')
    expect(dialog).to_contain_text('You have set it')
    picture(page, 'one')
    dialog.get_by_role('button', name='Back to the key that Decks found').click()
    until(page, "pretend.asks.some(([op, args]) => op === 'edit' && args.field === 'resetKey')")
    dialog.get_by_role('button', name='Back to all folders').click()
    expect(page.get_by_role('dialog', name='Folders')).to_be_visible()


def test_a_song_without_an_artist_leaves_no_empty_line(page):
    page.evaluate("pretend.tracks[6].artist = pretend.tracks[20].artist = ''")
    doubt(page, '20', 'No steady beat found.')
    page.evaluate('app.refresh()')
    dialog = folders(page)
    expect(dialog).to_contain_text('It stays in your playlists')
    for id in '6', '20':
        row = dialog.locator('.have').filter(has=page.get_by_text(page.evaluate('id => app.songs.get(id).title', id), exact=True))
        words = row.locator('small').evaluate('small => small.textContent')
        assert words and words == words.strip() and '\n\n' not in words, words
    page.evaluate('app.about("20")')
    alone = page.get_by_role('dialog', name=page.evaluate('app.songs.get("20").title'))
    expect(alone).to_contain_text('No steady beat found.')
    expect(alone.locator('h3')).to_be_hidden()


def test_the_keyboard_does_all_of_it(page):
    page.locator('#folders').focus()
    page.keyboard.press('Enter')
    dialog = page.get_by_role('dialog', name='Folders')
    expect(dialog).to_be_focused()
    button = dialog.get_by_role('button', name='Forget the folder Records')
    expect(button).to_be_visible()
    for _ in range(12):
        page.keyboard.press('Tab')
        # In one step, because the panel can be drawn again between two.
        if page.evaluate("document.activeElement.getAttribute('aria-label')") == 'Forget the folder Records':
            break
    page.keyboard.press('Enter')
    # The button is another one now, in the same place. Forgetting needs one more step to the side.
    expect(dialog.get_by_role('button', name='Keep')).to_be_focused()
    page.keyboard.press('Enter')
    expect(button).to_be_focused()
    assert not asked(page, 'leave')
    page.keyboard.press('Escape')
    expect(dialog).to_be_hidden()
    expect(page.locator('#folders')).to_be_focused()


def test_the_open_panel_leaves_the_decks_free(page):
    missing(page, *range(100, 160))
    dialog = folders(page)
    for width, height in ((1440, 900), (1180, 760), (1728, 1080)):
        page.set_viewport_size({'width': width, 'height': height})
        for view in ('one', 'two', 'music'):
            page.evaluate('view => app.show(view)', view)
            panel, decks = dialog.bounding_box(), page.locator('#decks').bounding_box()
            assert panel['y'] >= decks['y'] + decks['height'], (width, view, panel, decks)
            assert panel['height'] > 200 and panel['y'] + panel['height'] <= height, (width, view, panel)


def test_nothing_is_cut_in_a_narrow_window(page):
    doubt(page, '20', 'The first beat of the bar may be wrong.', 'The key may be wrong.')
    page.set_viewport_size({'width': 1180, 'height': 760})
    title = page.evaluate('app.songs.get("20").title')
    row = folders(page).locator('.have', has=page.get_by_text(title, exact=True))
    expect(row.get_by_role('button')).to_have_count(3)
    picture(page, 'narrow')
    for words in (page.locator('#add span'), row.locator('b')):
        assert words.evaluate('words => words.scrollWidth <= words.clientWidth'), words.text_content()


def test_the_sidebar_says_that_files_are_missing(page):
    """In words, close to “Folders”. The row keeps its height, and no button lies over another."""
    place = "element => { const { left, right, top, bottom } = element.getBoundingClientRect(); return { left, right, top, bottom } }"
    texts = "element => { const range = document.createRange(); range.selectNodeContents(element.firstChild); const { left, right, top, bottom } = range.getBoundingClientRect(); return { left, right, top, bottom } }"
    word, note, music, side = page.locator('#folders'), page.locator('#missing'), page.locator('#add span'), page.locator('#side')
    row = page.locator('#in .pair')
    for width, height in ((1440, 900), (1180, 760)):
        page.set_viewport_size({'width': width, 'height': height})
        page.evaluate("pretend.tracks[6].available = true; for (let id = 1000; id < 2203; id++) pretend.tracks[id].available = true; app.refresh()")
        no_file(page, 0)
        before, whole = [one.evaluate(texts) for one in (word, music)], row.evaluate(place)
        page.evaluate("pretend.tracks[6].available = false; app.refresh()")
        no_file(page, 1)
        picture(page, f'missing-{width}')
        page.evaluate("for (let id = 1000; id < 2203; id++) pretend.tracks[id].available = false; app.refresh()")
        expect(note).to_have_text('1,204 files missing')
        assert row.evaluate(place) == whole
        after = [one.evaluate(texts) for one in (word, music)]
        # Both words rise by the same few pixels, and stay where they were from left to right.
        assert [(one['left'], one['right']) for one in after] == [(one['left'], one['right']) for one in before]
        assert [old['top'] - new['top'] for old, new in zip(before, after)] == [7, 7], (before, after)
        boxes = [page.locator(one).evaluate(place) for one in ('#add', '#folders', '#missing')]
        assert max(boxes[0]['bottom'], boxes[1]['bottom']) <= boxes[2]['top'], boxes
        small, edge = note.evaluate(texts), side.evaluate(place)
        assert small['right'] <= edge['right'] - 8 and small['left'] >= edge['left'] + 8, (small, edge)
        # Close under its word, and clear of “Add music”.
        assert 0 <= small['top'] - after[0]['bottom'] <= 10, (small, after)
        assert small['top'] >= after[1]['bottom'], (small, after)
        assert small['bottom'] <= page.locator('#in').evaluate(place)['bottom'], small
    # With many folders, it opens at the songs that it speaks of.
    page.evaluate("for (let n = 0; n < 12; n++) pretend.music.folders.push({ place: '/Music/Bought ' + n, songs: 9, there: true, waits: false })")
    folders(page)
    page.keyboard.press('Escape')
    note.click()
    dialog = page.get_by_role('dialog', name='Folders')
    expect(dialog.get_by_role('heading', name='1,204 songs without a file')).to_be_in_viewport()
    expect(dialog.get_by_role('heading', name='Where your music is')).not_to_be_in_viewport()
    # The keys go back to it, and to “Folders” when nothing is missing any more.
    page.keyboard.press('Escape')
    expect(dialog).to_be_hidden()
    note.focus()
    page.keyboard.press('Enter')
    expect(dialog).to_be_focused()
    page.evaluate("pretend.tracks[6].available = true; for (let id = 1000; id < 2203; id++) pretend.tracks[id].available = true; app.refresh()")
    no_file(page, 0)
    page.keyboard.press('Escape')
    expect(word).to_be_focused()


def test_the_space_bar_stays_play_after_a_click(page):
    page.evaluate('app.load(0, "1")')
    until(page, 'app.decks[0]?.id === "1"')
    dialog = folders(page)
    dialog.get_by_role('button', name='Forget the folder Records').click()
    assert page.evaluate("document.activeElement.id") == 'have'


@opens(before="""pretend => {
  for (let id = 0; id < 5000; id += 2) Object.assign(pretend.tracks[id], { issues: ['The first beat of the bar may be wrong.'], review: 'Check first beat' })
  for (let id = 1; id < 5000; id += 4) Object.assign(pretend.tracks[id], { waiting: 'model' })
}""")
def test_many_songs_change_while_both_decks_play(page):
    """5,000 songs, half of them to check, the panel open, and 20 songs ready in each second."""
    for n in (0, 1):
        page.evaluate('n => app.load(n, String(n + 1))', n)
        until(page, f'app.decks[{n}]')
        page.evaluate("n => app.press(n, 'play')", n)
    until(page, 'app.decks.every(on => on.busy)')
    folders(page)
    page.evaluate("""() => {
      let id = 1
      pretend.tell({ listening: { on: true, warnings: [], error: null } })
      window.feed = setInterval(() => { pretend.tell({ song: { ...pretend.tracks[id], waiting: null } }); id += 4 }, 50)
    }""")
    pictures, mean, slow = work(page)
    page.evaluate('clearInterval(feed)')
    print(f'        {pictures:.0f} pictures in a second, {mean:.1f} ms each, the slowest hundredth {slow:.1f} ms')
    # Drawing the panel is no part of a picture, so count that as well.
    cost = page.evaluate("""() => { const start = performance.now(); app.tell('song', '1'); return new Promise(done => setTimeout(() => {
      done(performance.now() - start) }, 0)) }""")
    assert cost < 50, cost


if __name__ == '__main__':
    run(globals())
