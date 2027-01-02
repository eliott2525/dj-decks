"""Music in: folders and dropped songs, how far Decks is with them, the first start, missing files, and one song."""
import re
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
    return page.get_by_role('dialog', name='Music folders')


def absent(page):
    """The songs without a file, from the line in the sidebar."""
    page.locator('#missing').click()
    return page.locator('#absentSongs')


def no_file(page, n):
    """So many songs have lost their file, and the sidebar says it above “Add music”."""
    expect(page.locator('#missing')).to_be_visible(visible=bool(n))
    if n:
        expect(page.locator('#missing')).to_have_text(f'{n:,} file{"" if n == 1 else "s"} missing')


def issues(page, song, review, *issues):
    page.evaluate("([id, issues, review]) => { Object.assign(pretend.tracks[id], { issues, review }); return app.refresh() }", [song, issues, review])


def foot(page):
    """What the open dialog says after a press."""
    return page.locator('dialog[open] footer [role=status]')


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
    expect(page.locator('#first')).to_contain_text('Decks can’t use the files in your folders.')
    expect(said(page)).to_have_text('3 files can’t be used.')
    page.locator('#first').get_by_role('button', name='Show why').click()
    dialog = page.get_by_role('dialog', name='Music folders')
    dialog.get_by_text('3 files can’t be used').click()
    expect(dialog).to_contain_text('Damaged, or without music in it. Download or copy them again.')
    expect(dialog.get_by_text('b.mp3', exact=True)).to_have_attribute('title', re.compile('/m/iCloud samples/Blink/b.mp3'))
    expect(dialog).to_contain_text('It plays MP3, AAC, ALAC, FLAC, WAV and AIFF.')


@opens(before="pretend => { pretend.answers.list = () => { throw Error('The library is newer than this Decks.') } }", begins='app.failed')
def test_a_library_that_does_not_open_can_be_tried_again(page):
    first = page.locator('#first')
    expect(first).to_contain_text('The library is newer than this Decks.')
    page.evaluate("pretend.answers.list = () => ({ tracks: [], folders: [], model: true, playlists: [], deleted: [], canUndo: false })")
    first.get_by_role('button', name='Try again').click()
    expect(first).to_contain_text('Add your music')


@opens(before=HELD)
def test_pause_and_continue(page):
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
    page.get_by_role('button', name='Pause preparing music').click()
    until(page, "pretend.asks.some(([op]) => op === 'cancel')")
    page.evaluate('finish({}, { stopped: true })')
    # Song 7 waits for its analysis and song 8 for the model.
    line(page, 'Paused', '2 songs wait')
    before = len(asked(page, 'continue'))
    pause(page)
    page.get_by_role('button', name='Continue preparing music').click()
    until(page, f"pretend.asks.filter(([op]) => op === 'continue').length === {before + 1}")
    assert asked(page, 'continue')[-1] == {'look': True}
    expect(page.locator('#progress')).to_be_hidden()


def test_the_model_listens_in_one_line(page):
    page.evaluate('pretend.tell({ listening: { on: true, warnings: [], error: null } })')
    line(page, 'Preparing', '2 songs left')
    # Each song says when it is ready, and the number follows.
    page.evaluate('pretend.tell({ song: { ...pretend.tracks[8], waiting: null, review: null, issues: [] } })')
    line(page, 'Preparing', '1 song left')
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
    # The sidebar keeps it until somebody has looked.
    refused = page.locator('#refused')
    expect(refused).to_have_text('1 file can’t be used')
    picture(page, 'refused')
    refused.click()
    dialog = page.get_by_role('dialog', name='Music folders')
    expect(refused).to_be_hidden()
    dialog.get_by_text('1 file can’t be used').click()
    expect(dialog).to_contain_text('In iCloud, and not on this Mac. Download them in Finder.')
    # The next look in the same place finds it whole.
    pause(page)
    dialog.get_by_role('button', name='Add music…').click()
    until(page, 'looks.length === 1')
    page.evaluate("finish({ places: ['/m'], new: 1 })")
    expect(foot(page)).to_have_text('1 song added.')
    expect(dialog).not_to_contain_text('can’t be used')


def test_a_folder_is_removed_after_a_question(page):
    # The Mac puts everything of the owner into a folder with their name. That part says nothing to them.
    place = '/'.join(['', 'Users', 'somebody', 'Downloads', 'Bought'])
    page.evaluate("place => pretend.music.folders.push({ place, songs: 40, there: true, waits: false })", place)
    dialog = folders(page)
    expect(dialog).to_contain_text('~/Downloads/Bought')
    dialog.get_by_role('button', name='Remove the folder Bought').click()
    expect(dialog).to_contain_text('Your files stay on the disk')
    picture(page, 'remove')
    assert not asked(page, 'leave')
    dialog.get_by_role('button', name='Cancel').click()
    expect(dialog).not_to_contain_text('Your files stay on the disk')
    dialog.get_by_role('button', name='Remove the folder Bought').click()
    dialog.get_by_role('button', name='Remove', exact=True).click()
    expect(foot(page)).to_have_text('“Bought” removed. Add it again, and all is as it was.')
    assert asked(page, 'leave') == [{'place': place}]
    expect(dialog.locator('.body')).not_to_contain_text('Bought')


@opens(before=HELD)
def test_a_folder_leaves_while_music_is_prepared(page):
    add(page).click()
    until(page, 'looks.length === 1')
    page.evaluate("step('Analysing', 3, 90)")
    dialog = folders(page)
    dialog.get_by_role('button', name='Remove the folder Records').click()
    dialog.get_by_role('button', name='Remove', exact=True).click()
    until(page, "pretend.asks.some(([op]) => op === 'cancel')")
    page.wait_for_timeout(100)
    # The program is still busy with it.
    assert not asked(page, 'leave')
    page.evaluate('finish({}, { stopped: true })')
    until(page, "pretend.asks.some(([op]) => op === 'leave')")
    # And then it goes on with the others.
    until(page, "pretend.asks.at(-1)[0] !== 'leave' && pretend.asks.filter(([op]) => op === 'continue').length === 2")


@opens(before=HELD)
def test_a_double_click_is_one_click_everywhere_else(page):
    add(page).dblclick()
    until(page, 'looks.length === 1')
    page.evaluate("step('Analysing', 3, 90)")
    before = len(asked(page, 'continue'))
    # “Continue” stands where “Pause” was.
    page.get_by_role('button', name='Pause preparing music').dblclick()
    page.evaluate('finish({}, { stopped: true })')
    expect(page.get_by_role('button', name='Continue preparing music')).to_be_visible()
    page.wait_for_timeout(200)
    assert (len(asked(page, 'choose')), len(asked(page, 'cancel')), len(asked(page, 'continue'))) == (1, 1, before)
    page.locator('#folders').dblclick()
    dialog = page.get_by_role('dialog', name='Music folders')
    expect(dialog).to_be_visible()
    dialog.get_by_role('button', name='Remove the folder Records').dblclick()
    expect(dialog.get_by_role('button', name='Cancel')).to_be_visible()
    assert not asked(page, 'leave')
    dialog.get_by_role('button', name='Remove', exact=True).dblclick()
    until(page, "pretend.asks.some(([op]) => op === 'leave')")
    page.wait_for_timeout(200)
    assert len(asked(page, 'leave')) == 1


def test_a_disk_that_is_away_is_not_a_wall_of_missing_songs(page):
    page.evaluate("""() => {
      pretend.music.folders.push({ place: '/Volumes/Old disk/Vinyl', songs: 60, there: false, waits: false })
      for (let id = 100; id < 160; id++) pretend.music.lost[id] = '/Volumes/Old disk/Vinyl'
    }""")
    missing(page, *map(str, range(100, 160)))
    until(page, "pretend.asks.some(([op]) => op === 'music')")
    dialog = folders(page)
    expect(dialog).to_contain_text('Not connected. 60 songs wait for it')
    # Only song 6. The disk brings the others back by itself.
    no_file(page, 1)
    picture(page, 'away')
    # The folder has another name now. All of its songs are found with one choice, and the old name leaves by itself.
    page.evaluate("""() => {
      const choose = pretend.answers.choose
      pretend.answers.choose = async args => { for (let id = 100; id < 160; id++) pretend.tracks[id].available = true; return choose(args) }
    }""")
    dialog.get_by_role('button', name='Find the folder Vinyl').click()
    until(page, "pretend.asks.some(([op]) => op === 'leave')", 8)
    assert asked(page, 'leave') == [{'place': '/Volumes/Old disk/Vinyl'}]
    expect(foot(page)).to_have_text('“Vinyl” is back.')
    expect(dialog).not_to_contain_text('Old disk')


def test_a_song_without_a_file_is_found_again(page):
    # Song 6 has no file.
    no_file(page, 1)
    dialog = absent(page)
    title = page.evaluate('app.songs.get("6").title')
    expect(dialog.get_by_role('heading')).to_have_text('1 file missing')
    expect(dialog).to_contain_text('Was in /Music/Records/2019')
    picture(page, 'missing')
    dialog.get_by_role('button', name=f'Find {title}', exact=True).click()
    until(page, "pretend.asks.some(([op]) => op === 'choose')")
    assert asked(page, 'choose') == [{'find': '6'}]
    expect(foot(page)).to_have_text(f'“{title}” is back.', timeout=8000)
    expect(dialog.get_by_role('heading')).to_have_text('No files missing')
    no_file(page, 0)
    dialog.get_by_role('button', name='Done').click()
    expect(dialog).to_be_hidden()


def test_a_removed_song_comes_back(page):
    dialog, title = absent(page), page.evaluate('app.songs.get("6").title')
    dialog.get_by_role('button', name=f'Remove {title}').click()
    expect(foot(page)).to_have_text(f'“{title}” removed.')
    until(page, '!app.songs.has("6")')
    expect(dialog.get_by_role('heading')).to_have_text('No files missing')
    # Undo is a button here, and the keys do the same.
    dialog.get_by_role('button', name='Undo').click()
    until(page, 'app.songs.has("6")')
    expect(dialog.get_by_role('heading')).to_have_text('1 file missing')
    expect(dialog.get_by_role('button', name='Undo')).to_be_hidden()
    pause(page)
    dialog.get_by_role('button', name=f'Remove {title}').click()
    until(page, '!app.songs.has("6")')
    page.keyboard.press('Control+z')
    until(page, 'app.songs.has("6")')
    no_file(page, 1)


def test_songs_of_one_folder_are_one_row(page):
    missing(page, '61', '62')
    no_file(page, 3)
    dialog = absent(page)
    expect(dialog).to_contain_text('3 songs')
    expect(dialog.locator('.entry')).to_have_count(1)
    # One find brings all of them back, and each is there for whoever wants to look.
    dialog.get_by_text('Show songs').click()
    expect(dialog.locator('.entry')).to_have_count(4)
    picture(page, 'missing-folder')
    dialog.get_by_role('button', name='Find the songs from 2019').click()
    until(page, "pretend.asks.some(([op]) => op === 'choose')")
    assert asked(page, 'choose')[0]['find'] in ('6', '61', '62')
    until(page, 'app.songs.get("6").available', 8)
    pause(page)
    dialog.get_by_role('button', name='Remove the songs from 2019').click()
    until(page, "pretend.asks.some(([op]) => op === 'takeOut')")
    assert sorted(asked(page, 'takeOut')[0]['ids']) == ['61', '62']
    expect(foot(page)).to_have_text('2 songs removed.')


def test_all_missing_songs_can_go_at_once(page):
    page.evaluate("pretend.music.lost[61] = '/Music/Bought'")
    missing(page, '61', '62')
    no_file(page, 3)
    dialog = absent(page)
    expect(dialog.locator('.entry')).to_have_count(2)
    dialog.get_by_role('button', name='Remove all').click()
    until(page, "pretend.asks.some(([op]) => op === 'takeOut')")
    assert sorted(asked(page, 'takeOut')[0]['ids']) == ['6', '61', '62']
    no_file(page, 0)
    dialog.get_by_role('button', name='Undo').click()
    no_file(page, 3)


def test_a_song_whose_place_nobody_knows(page):
    """Another song has the name of its file now."""
    page.evaluate("""() => {
      const music = pretend.answers.music
      pretend.answers.music = args => { const answer = music(args); answer.missing.find(one => one.id === '6').places = []; return answer }
    }""")
    dialog = absent(page)
    title = page.evaluate('app.songs.get("6").title')
    expect(dialog).to_contain_text('Decks doesn’t know where it was.')
    expect(dialog.get_by_role('button', name=f'Find {title}', exact=True)).to_be_visible()
    page.evaluate('app.about("6")')
    expect(dialog).to_be_hidden()
    expect(page.get_by_role('dialog', name=title)).to_contain_text('Decks doesn’t know where it was.')


def test_a_double_click_removes_one_song(page):
    # Each of them was in a folder of its own, so there is a row for each.
    page.evaluate("Object.assign(pretend.music.lost, { 61: '/Music/A', 62: '/Music/B' })")
    missing(page, '61', '62')
    no_file(page, 3)
    dialog = absent(page)
    titles = page.evaluate("Object.fromEntries(['6', '61', '62'].map(id => [id, app.songs.get(id).title]))")
    pause(page)
    # The program answers at once, so another song is under the finger when it comes down again.
    box = dialog.get_by_role('button', name=f'Remove {titles["6"]}').bounding_box()
    at = box['x'] + box['width'] / 2, box['y'] + box['height'] / 2
    page.mouse.click(*at)
    until(page, '!app.songs.has("6")')
    page.mouse.click(*at, click_count=2)
    expect(foot(page)).to_have_text(f'“{titles["6"]}” removed.')
    no_file(page, 2)
    assert asked(page, 'takeOut') == [{'ids': ['6']}]
    # Now it takes its time. One double-click, and one more click that comes too late to belong to it.
    page.evaluate("""() => {
      const takeOut = pretend.answers.takeOut
      pretend.answers.takeOut = async args => { await new Promise(next => setTimeout(next, 1500)); return takeOut(args) }
    }""")
    button = dialog.get_by_role('button', name=f'Remove {titles["61"]}')
    button.dblclick()
    page.wait_for_timeout(700)
    button.click()
    expect(foot(page)).to_have_text(f'“{titles["61"]}” removed.')
    no_file(page, 1)
    page.wait_for_timeout(300)
    assert asked(page, 'takeOut') == [{'ids': ['6']}, {'ids': ['61']}]
    page.evaluate("app.change('undo', {}).then(() => app.change('undo', {}))")
    until(page, 'app.songs.has("6") && app.songs.has("61")')
    no_file(page, 3)


def test_an_undo_right_after_removing(page):
    """Both within a quarter of a second, so the number of missing songs is the same as before."""
    dialog = absent(page)
    page.evaluate("""async () => {
      document.querySelector('[data-key="out 6"]').click()
      while (app.songs.has('6')) await new Promise(next => setTimeout(next))
      await app.change('undo', {})
    }""")
    page.wait_for_timeout(600)
    expect(dialog.get_by_role('heading')).to_have_text('1 file missing')
    expect(dialog.locator('.entry')).to_have_count(1)
    no_file(page, 1)


def test_a_song_that_the_folders_know_before_the_list(page):
    """The answer about the missing songs comes first, and the list with the song in it a moment later."""
    dialog = absent(page)
    page.evaluate("""async () => {
      const soon = ms => new Promise(next => setTimeout(next, ms))
      document.querySelector('[data-key="out 6"]').click()
      while (app.songs.has('6')) await soon()
      await soon(30)
      pretend.answers.undo({})
      await soon(30)
      await app.refresh()
    }""")
    expect(dialog.get_by_role('heading')).to_have_text('1 file missing')
    no_file(page, 1)


def test_a_click_counts_while_songs_arrive(page):
    """The dialog isn't drawn again under a finger that is down."""
    dialog = folders(page)
    button = dialog.get_by_role('button', name='Remove the folder Records')
    button.hover()
    page.mouse.down()
    page.evaluate("() => { pretend.music.folders.push({ place: '/Music/Later', songs: 9, there: true, waits: false }); return app.refresh() }")
    missing(page, '61')
    no_file(page, 2)
    page.wait_for_timeout(100)
    expect(dialog).not_to_contain_text('Later')
    page.mouse.up()
    expect(dialog.get_by_role('button', name='Cancel')).to_be_visible()
    expect(dialog).to_contain_text('Later')


def test_no_question_about_beats_or_keys(page):
    """Decks finds them alone. What it isn't sure about is no task, also not for most of a library."""
    page.evaluate("""() => { for (let id = 20; id < 91; id++) Object.assign(pretend.tracks[id], { review: 'Check first beat',
      issues: ['The first beat of the bar may be wrong.', 'The key may be wrong.', 'The beats may be wrong.'] }); return app.refresh() }""")
    before = page.locator('#side').inner_text()
    dialog = folders(page)
    page.wait_for_timeout(300)
    for words in 'check', 'beat', 'sure', 'right', 'may be wrong':
        assert words not in dialog.inner_text().lower() and words not in before.lower(), words
    page.keyboard.press('Escape')
    page.evaluate('app.about("20")')
    alone = page.get_by_role('dialog')
    expect(alone).to_contain_text('BPM')
    assert 'wrong' not in alone.inner_text() and 'sure' not in alone.inner_text()


def test_one_song(page):
    page.evaluate("Object.assign(pretend.tracks[20], { wheel: '9A', key: 'Em' }); app.refresh()")
    until(page, "app.songs.get('20').wheel === '9A'")
    page.evaluate('app.about("20")')
    title = page.evaluate('app.songs.get("20").title')
    dialog = page.get_by_role('dialog', name=title)
    key = dialog.get_by_label('Key of ' + title, exact=True)
    expect(key).to_have_value('9A')
    assert key.evaluate('list => list.selectedOptions[0].textContent') == 'Em · 9A'
    # Every name on the wheel, as the program reads it.
    names = key.evaluate('list => [...list.options].map(one => one.textContent)')
    assert all(name in names for name in ['Am · 8A', 'C · 8B', 'Abm · 1A', 'B · 1B', 'Dbm · 12A', 'E · 12B', 'Gbm · 11A']), names
    expect(dialog.get_by_role('button')).to_have_count(1)
    key.select_option('8A')
    until(page, "pretend.asks.some(([op]) => op === 'edit')")
    assert asked(page, 'edit') == [{'id': '20', 'field': 'key', 'value': '8A'}]
    expect(dialog).to_contain_text('Set by you')
    picture(page, 'one')
    dialog.get_by_role('button', name='Back to the key that Decks found').click()
    until(page, "pretend.asks.some(([op, args]) => op === 'edit' && args.field === 'resetKey')")


def test_a_fault_of_the_file_is_said(page):
    issues(page, '20', 'Cut short', 'The file stops too early.')
    page.evaluate('app.about("20")')
    expect(page.get_by_role('dialog')).to_contain_text('Cut short')
    expect(page.get_by_role('dialog')).to_contain_text('The file stops too early.')


def test_a_song_without_an_artist_leaves_no_empty_line(page):
    page.evaluate("pretend.tracks[6].artist = ''; app.refresh()")
    until(page, "app.songs.get('6').artist === ''")
    words = absent(page).locator('.entry small').evaluate('small => small.textContent')
    assert words and words == words.strip() and '\n\n' not in words, words


def test_close_does_not_take_focus_back_after_the_next_move(page):
    page.locator('#folders').focus()
    page.keyboard.press('Enter')
    dialog = page.get_by_role('dialog', name='Music folders')
    expect(dialog).to_be_focused()
    no_file(page, 1)
    # Move in the same turn so the browser cannot deliver the queued close event first.
    focused = dialog.evaluate("""dialog => new Promise(resolve => {
        dialog.addEventListener('close', () => resolve(document.activeElement.id), { once: true })
        dialog.close()
        document.querySelector('#missing').focus()
    })""")
    assert focused == 'missing', focused


def test_the_keyboard_does_all_of_it(page):
    page.locator('#folders').focus()
    page.keyboard.press('Enter')
    dialog = page.get_by_role('dialog', name='Music folders')
    expect(dialog).to_be_focused()
    button = dialog.get_by_role('button', name='Remove the folder Records')
    expect(button).to_be_visible()
    for _ in range(12):
        page.keyboard.press('Tab')
        # In one step, because the dialog can be drawn again between two.
        if page.evaluate("document.activeElement.getAttribute('aria-label')") == 'Remove the folder Records':
            break
    page.keyboard.press('Enter')
    # The button is another one now, in the same place. Removing needs one more step to the side.
    expect(dialog.get_by_role('button', name='Cancel')).to_be_focused()
    page.keyboard.press('Enter')
    expect(button).to_be_focused()
    assert not asked(page, 'leave')
    page.keyboard.press('Escape')
    expect(dialog).to_be_hidden()
    expect(page.locator('#folders')).to_be_focused()
    # The dialog has looked for new music, and that line has a button of its own for a moment.
    expect(page.locator('#progress')).to_be_hidden()
    # The line about missing files goes with the last one, and the keys are on “Add music” then.
    page.keyboard.press('Tab')
    expect(page.locator('#missing')).to_be_focused()
    page.keyboard.press('Enter')
    expect(page.locator('#absentSongs')).to_be_focused()
    page.evaluate("pretend.tracks[6].available = true; app.refresh()")
    no_file(page, 0)
    page.keyboard.press('Enter')
    expect(page.locator('#absentSongs')).to_be_hidden()
    expect(add(page)).to_be_focused()


def test_a_press_beside_it_closes_it_and_play_stays_play(page):
    page.evaluate('app.load(0, "1")')
    until(page, 'app.decks[0]?.id === "1"')
    dialog = folders(page)
    pause(page)
    page.mouse.click(1300, 860)
    expect(dialog).to_be_hidden()
    assert page.evaluate('app.decks[0].id') == '1'
    page.keyboard.press('Space')
    until(page, 'app.decks[0].busy')


def test_the_sidebar_says_that_files_are_missing(page):
    """Above “Add music”, which stays where it is. Nothing is cut."""
    for width, height in ((1440, 900), (1180, 680)):
        page.set_viewport_size({'width': width, 'height': height})
        page.evaluate("pretend.tracks[6].available = true; for (let id = 1000; id < 2203; id++) pretend.tracks[id].available = true; app.refresh()")
        no_file(page, 0)
        before = add(page).bounding_box()
        page.evaluate("pretend.tracks[6].available = false; for (let id = 1000; id < 2203; id++) pretend.tracks[id].available = false; app.refresh()")
        no_file(page, 1204)
        assert add(page).bounding_box() == before
        picture(page, f'missing-{width}')
        note = page.locator('#missing').bounding_box()
        assert note['y'] + note['height'] <= before['y'], (note, before)
        for words in page.locator('#missing span'), page.locator('#add span'):
            assert words.evaluate('words => words.scrollWidth <= words.clientWidth'), words.text_content()


def test_the_dialogs_fit_in_a_small_window(page):
    page.set_viewport_size({'width': 1180, 'height': 680})
    missing(page, *map(str, range(100, 160)))
    page.evaluate("for (let n = 0; n < 12; n++) pretend.music.folders.push({ place: '/Music/Bought ' + n, songs: 9, there: true, waits: false })")
    no_file(page, 61)
    for dialog in folders, absent:
        box = dialog(page)
        if dialog is absent:
            box.get_by_text('Show songs').click()
        at, done = box.bounding_box(), box.get_by_role('button', name='Done').bounding_box()
        assert at['y'] >= 0 and done['y'] + done['height'] <= 680, (at, done)
        assert box.locator('.body').evaluate('body => body.scrollHeight > body.clientHeight && body.scrollWidth <= body.clientWidth')
        picture(page, 'small-' + dialog.__name__)
        page.keyboard.press('Escape')


@opens(before="""pretend => {
  for (let id = 0; id < 5000; id += 2) Object.assign(pretend.tracks[id], { issues: ['The first beat of the bar may be wrong.'], review: 'Check first beat' })
  for (let id = 1; id < 5000; id += 4) Object.assign(pretend.tracks[id], { waiting: 'model' })
}""")
def test_many_songs_change_while_both_decks_play(page):
    """5,000 songs, half of them with doubts, the folders open, and 20 songs ready in each second."""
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
