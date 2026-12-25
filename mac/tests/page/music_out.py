"""Music out: playlists onto a stick, for the player."""
import re
from hand import asked, expect, load, opens, picture, run, until, work

HAS = "{had: {ids: pretend.tracks.slice(0, 40).map(song => song.id), lists: ['Friday at the Cellar', 'Old party']}}"


def plug(page, name='MY STICK', more='{}'):
    page.evaluate(f'pretend.plug("{name}", {more})')


def look(page, stick='MY STICK', *lists):
    """Opens the choice, and ticks these playlists."""
    page.locator('#sticks').get_by_role('button', name='Copy to ' + stick).click()
    panel = page.get_by_role('dialog', name='Copy to a stick')
    for name in lists:
        panel.get_by_role('checkbox', name=name).check()
    return panel


def box(page):
    return page.get_by_role('region', name='Copy', exact=True)


def test_a_stick_appears_by_itself_and_can_be_ejected(page):
    expect(page.locator('#sticks')).to_be_empty()
    plug(page)
    row = page.locator('#sticks')
    expect(row).to_contain_text('MY STICK')
    expect(row).to_contain_text('28 GB free')
    row.get_by_role('button', name='Eject MY STICK').click()
    expect(box(page)).to_contain_text('You can pull “MY STICK” out now')
    expect(row).to_be_empty()
    box(page).get_by_role('button', name='OK').click()
    expect(box(page)).to_be_hidden()
    # One that a program still uses stays, with a reason.
    plug(page, 'BUSY', '{busy: true}')
    row.get_by_role('button', name='Eject BUSY').click()
    expect(box(page)).to_contain_text('Preview still uses “BUSY”')
    expect(row).to_contain_text('BUSY')


def test_two_playlists_go_to_a_new_stick(page):
    plug(page)
    panel = look(page, 'MY STICK', 'Friday at the Cellar', 'Warm-up')
    # The other screens have it too, and it is all music that was open.
    expect(panel.get_by_role('checkbox', name='All music')).not_to_be_checked()
    expect(panel.get_by_role('radio', name='MY STICK')).to_be_checked()
    expect(panel).to_contain_text('28 GB of 32 GB free · FAT32, files up to 4 GB')
    expect(panel).to_contain_text(re.compile(r'\d+ songs to copy, \d+ MB'))
    expect(panel).to_contain_text('1 song can’t come: the file is missing or has changed')
    expect(panel).to_contain_text('It fits.')
    picture(page, 'plan')
    panel.get_by_role('button', name=re.compile('Copy .* songs')).click()
    expect(panel).to_be_hidden()
    expect(box(page)).to_contain_text('Copying to “MY STICK”')
    expect(box(page)).to_contain_text(re.compile(r'\d+ of \d+'))
    picture(page, 'copying')
    start = asked(page, 'exportStart')[-1]
    assert start['quiet'] and start['chosen'] == {'all': False, 'keys': ['own0', 'own1']}, start
    expect(box(page)).to_contain_text('“MY STICK” is ready', timeout=8000)
    expect(box(page)).to_contain_text('Eject it before you pull it out.')
    picture(page, 'ready')
    assert page.evaluate('pretend.sticks[0].had.lists') == ['Friday at the Cellar', 'Warm-up']
    box(page).get_by_role('button', name='Eject').click()
    expect(box(page)).to_contain_text('You can pull “MY STICK” out now')


def test_the_second_time_it_says_what_goes(page):
    plug(page, more=HAS)
    panel = look(page)
    # What it had is chosen, as far as it is still there.
    expect(panel.get_by_role('checkbox', name='Friday at the Cellar')).to_be_checked()
    goes = panel.get_by_text('17 songs and 1 playlist go from the stick')
    expect(goes).to_be_visible()
    expect(panel.get_by_text('Playlist “Old party”')).to_be_hidden()
    goes.click()
    expect(panel.get_by_text('Playlist “Old party”')).to_be_visible()
    picture(page, 'goes')
    panel.get_by_role('button', name='Update').click()
    expect(box(page)).to_contain_text('is ready', timeout=8000)
    box(page).get_by_role('button', name='Close').click()
    panel = look(page)
    expect(panel).to_contain_text('Everything is on it already')
    expect(panel.get_by_role('button', name='Update')).to_be_disabled()


def test_a_cancel_leaves_it_as_it_was(page):
    page.evaluate('pretend.pace = 200')
    plug(page)
    look(page, 'MY STICK', 'Warm-up').get_by_role('button', name=re.compile('Copy .* songs')).click()
    expect(box(page)).to_contain_text(re.compile('[2-9] of'))
    # Another copy, or an eject, waits for the end of this one.
    expect(page.get_by_role('button', name='Eject MY STICK')).to_be_disabled()
    box(page).get_by_role('button', name='Cancel').click()
    expect(page.locator('#say')).to_contain_text('Cancelled. “MY STICK” is as it was before.')
    expect(box(page)).to_be_hidden()
    assert asked(page, 'cancel') == [{'export': True}]
    assert page.evaluate('pretend.sticks[0].had') is None


def test_after_the_copying_only_the_check_can_be_skipped(page):
    page.evaluate('pretend.pace = 60')
    plug(page)
    look(page, 'MY STICK', 'Closing').get_by_role('button', name=re.compile('Copy .* songs')).click()
    box(page).get_by_role('button', name='Skip this check').click()
    expect(box(page)).to_contain_text('is ready')
    expect(box(page)).to_contain_text('Not all of it was read again.')


def test_pulled_out_in_the_middle(page):
    page.evaluate('pretend.pace = 100')
    plug(page, more=HAS)
    look(page, 'MY STICK', 'Warm-up').get_by_role('button', name=re.compile('Copy .* songs')).click()
    expect(box(page)).to_contain_text(re.compile('[2-9] of'))
    page.evaluate('pretend.pull("MY STICK")')
    expect(box(page)).to_contain_text('“MY STICK” was pulled out. A player still finds on it what was there before.')
    expect(box(page)).to_contain_text('Put it in again and copy again')
    picture(page, 'pulled')
    # The words stay until somebody has read them.
    plug(page, more=HAS)
    expect(box(page)).to_be_visible()
    box(page).get_by_role('button', name='Look again').click()
    expect(page.get_by_role('dialog').get_by_role('radio', name='MY STICK')).to_be_checked()


def test_too_full(page):
    plug(page, more='{free: 2e8}')
    panel = look(page, 'MY STICK', 'Everything from the last')
    expect(panel).to_contain_text(re.compile(r'Too full\. \d.* GB more must be free\. Choose fewer playlists'))
    expect(panel.get_by_role('button', name=re.compile('^Copy'))).to_be_disabled()
    picture(page, 'full')
    # The new songs fit when the old ones go first, and only the owner can want that.
    page.evaluate('pretend.pull("MY STICK")')
    page.evaluate('''pretend.plug('SMALL', {free: 1e8, had: {ids: pretend.tracks.slice(2000, 2100).map(song => song.id), lists: []}})''')
    panel.get_by_role('checkbox', name='Everything from the last').uncheck()
    panel.get_by_role('checkbox', name='Warm-up').check()
    expect(panel).to_contain_text('The old and the new songs don’t fit at once.')
    go = panel.get_by_role('button', name=re.compile('^Copy'))
    expect(go).to_be_disabled()
    panel.get_by_role('checkbox', name='Take the old songs off first').check()
    go.click()
    expect(box(page)).to_contain_text('Copying to “SMALL”')
    assert asked(page, 'exportStart')[-1]['inParts'] is True


def test_a_stick_that_cant_be_used_says_why(page):
    plug(page, 'MAC DISK', '''{format: 'APFS', why: 'Its format is APFS, and the player reads exFAT and FAT32.'}''')
    expect(page.locator('#sticks')).to_be_empty()
    page.get_by_role('button', name='Copy to a stick').click()
    panel = page.get_by_role('dialog')
    expect(panel.get_by_role('radio', name='MAC DISK')).to_be_disabled()
    expect(panel).to_contain_text('the player reads exFAT and FAT32')
    # The next one that comes is taken at once.
    plug(page, 'GOOD', "{format: 'exFAT'}")
    expect(panel.get_by_role('radio', name='GOOD')).to_be_checked()
    expect(panel).to_contain_text('exFAT, holds large files')


def test_a_folder_on_this_mac(page):
    page.get_by_role('button', name='Copy to a stick').click()
    panel = page.get_by_role('dialog')
    expect(panel).to_contain_text('Put a stick in. It appears here by itself.')
    panel.get_by_role('checkbox', name='Warm-up').check()
    panel.get_by_role('button', name='Choose a folder on this Mac…').click()
    expect(panel.get_by_role('radio', name='Decks test')).to_be_checked()
    expect(panel).to_contain_text('A new folder in /Volumes/Work/Sets')
    panel.get_by_role('button', name=re.compile('Copy .* songs')).click()
    expect(box(page)).to_contain_text('“Decks test” is ready', timeout=8000)
    expect(box(page)).to_contain_text('It is in /Volumes/Work/Sets.')


def test_it_waits_for_new_music(page):
    page.evaluate('pretend.preparing = true')
    plug(page)
    look(page, 'MY STICK', 'Closing').get_by_role('button', name=re.compile('Copy .* songs')).click()
    expect(box(page)).to_contain_text('It begins when your new music is prepared')
    page.evaluate('pretend.preparing = false')
    expect(box(page)).to_contain_text('is ready', timeout=8000)
    page.evaluate('pretend.preparing = true')
    look(page, 'MY STICK', 'Warm-up').get_by_role('button', name=re.compile('Copy .* songs')).click()
    expect(box(page)).to_contain_text('It begins when')
    box(page).get_by_role('button', name='Cancel').click()
    expect(page.locator('#say')).to_contain_text('is as it was before')
    assert asked(page, 'cancel') == []


def test_the_keyboard_does_all_of_it(page):
    load(page, 0, 20)
    until(page, 'app.decks[0]')
    plug(page)
    page.get_by_role('button', name='Copy to a stick').focus()
    page.keyboard.press('Enter')
    panel = page.get_by_role('dialog')
    expect(panel.get_by_role('radio', name='MY STICK')).to_be_focused()
    warm = panel.get_by_role('checkbox', name='Warm-up')
    for _ in range(12):
        if warm.evaluate('box => box === document.activeElement'):
            break
        page.keyboard.press('Tab')
    # Space ticks the box, and no deck begins.
    page.keyboard.press('Space')
    expect(warm).to_be_checked()
    assert not page.evaluate('app.decks[0].busy')
    page.keyboard.press('Escape')
    expect(panel).to_be_hidden()
    expect(page.get_by_role('button', name='Copy to a stick')).to_be_focused()


def test_playing_and_sorting_go_on(page):
    page.evaluate('pretend.pace = 150')
    load(page, 0, 20)
    plug(page)
    panel = look(page, 'MY STICK', 'Warm-up')
    # A song leaves the playlist while the choice is open, so the plan is made again.
    before = panel.get_by_role('button', name=re.compile('Copy .* songs')).inner_text()
    page.evaluate('app.change("playlistRemove", {id: "own1", items: [1]})')
    expect(panel.get_by_role('button', name=re.compile('Copy .* songs'))).not_to_have_text(before)
    panel.get_by_role('button', name=re.compile('Copy .* songs')).click()
    expect(box(page)).to_contain_text(re.compile(r'\d+ of \d+'))
    page.evaluate('app.press(0, "play")')
    page.evaluate('app.browse("own2")')
    page.evaluate('app.change("playlistName", {id: "own2", name: "Last ones"})')
    until(page, 'app.moving(0) && app.playlist("own2").name === "Last ones"')
    expect(box(page)).to_contain_text(re.compile(r'\d+ of \d+'))


def test_a_copy_costs_the_moving_pictures_nothing(page):
    page.evaluate('pretend.pace = 60')
    plug(page)
    look(page, 'MY STICK', 'Everything from').get_by_role('button', name=re.compile('Copy .* songs')).click()
    for n in [0, 1]:
        load(page, n, n + 1)
        page.evaluate('n => app.press(n, "play")', n)
    until(page, 'app.moving(0) && app.moving(1) && app.waves.get("1") && app.waves.get("2")')
    pictures, mean, slowest = work(page, 1.5)
    # The program tells about ten times in a second how far it is.
    news = page.evaluate("""() => {
      const begin = performance.now()
      for (let done = 0; done < 200; done++) pretend.tell({ copying: { stage: 'Copying', done, total: 900, bytes: done * 9e6, of: 81e8 } })
      return (performance.now() - begin) / 200 }""")
    print(f'        {pictures:.0f} pictures in a second, {mean:.1f} ms each, 99% within {slowest:.1f} ms, {news:.2f} ms for each news')
    expect(box(page)).to_contain_text(re.compile(r'\d+ of \d+|Reading it again'))
    assert mean < 8 and news < 1, (mean, slowest, news)


@opens(size=(1180, 760))
def test_it_fits_in_a_small_window(page):
    plug(page, more=HAS)
    panel = look(page, 'MY STICK', 'Warm-up')
    expect(panel).to_contain_text('to copy')
    for screen in ['one', 'two', 'music']:
        page.evaluate('view => app.show(view)', screen)
        at = panel.bounding_box()
        assert at['x'] >= 190 and at['y'] >= 46 and at['y'] + at['height'] <= 760, (screen, at)
        picture(page, screen)
    side = page.locator('#side').bounding_box()
    for part in page.locator('#out button').all():
        at = part.bounding_box()
        assert at['x'] + at['width'] <= side['width'] and at['y'] + at['height'] <= 760, at


if __name__ == '__main__':
    run(globals())
