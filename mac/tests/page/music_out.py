"""Music out: playlists onto a stick, for the player."""
import re
from hand import aside, asked, expect, load, opens, picture, run, until, work

HAS = "{had: {ids: pretend.tracks.slice(0, 40).map(song => song.id), lists: ['Friday at the Cellar', 'Old party']}}"
COPY = re.compile(r'^Copy \d+ songs?$')
FAR = re.compile(r'\d+ of \d+ songs')


def plug(page, name='MY STICK', more='{}'):
    page.evaluate(f'pretend.plug("{name}", {more})')


def side(page):
    """The place at the bottom of the sidebar."""
    return page.locator('#out')


def says(page, words):
    """What stands there. Only what can be seen counts, because what isn't needed now is hidden there."""
    expect(side(page)).to_contain_text(words, use_inner_text=True)


def look(page, *lists):
    """Opens the choice, and ticks these playlists."""
    side(page).get_by_role('button', name='Copy to a stick').click()
    panel = page.get_by_role('dialog', name='Copy to a stick')
    for name in lists:
        panel.get_by_role('checkbox', name=name).check()
    return panel


def seen(*parts):
    """They can be seen whole, and aren't only somewhere in the page."""
    for part in parts:
        expect(part).to_be_in_viewport(ratio=.99)


def begin(page, *lists):
    """Starts a copy, and closes the dialog as a DJ does."""
    look(page, *lists).get_by_role('button', name=COPY).click()
    running = page.get_by_role('dialog', name='Copying to')
    expect(running).to_contain_text(FAR)
    running.get_by_role('button', name='Close').click()
    expect(page.locator('#send')).to_be_hidden()


def ended(page, title, seconds=8):
    """Waits in the sidebar until the copy has ended, and opens what it says."""
    words = side(page).get_by_role('button', name=title)
    expect(words).to_be_visible(timeout=seconds * 1000)
    words.click()
    return page.get_by_role('dialog')


def test_a_stick_appears_by_itself_and_can_be_ejected(page):
    here = side(page)
    before = here.bounding_box()
    expect(here).not_to_contain_text('MY STICK', use_inner_text=True)
    plug(page)
    says(page, 'MY STICK · 28 GB free')
    here.get_by_role('button', name='Eject MY STICK').click()
    expect(page.locator('#say')).to_contain_text('You can pull MY STICK out now.')
    expect(here).not_to_contain_text('MY STICK', use_inner_text=True)
    # Nothing in the sidebar moved.
    assert here.bounding_box() == before
    # One that a program still uses stays, with a reason.
    plug(page, 'BUSY', '{busy: true}')
    here.get_by_role('button', name='Eject BUSY').click()
    panel = page.get_by_role('dialog', name='BUSY is still in')
    expect(panel).to_contain_text('Preview still uses')
    expect(panel).to_contain_text('Close its files and windows, and try again.')
    page.evaluate('pretend.sticks[0].busy = false')
    panel.get_by_role('button', name='Try again').click()
    expect(page.get_by_role('dialog', name='You can pull BUSY out now')).to_be_visible()
    page.get_by_role('button', name='Done').click()
    expect(here).not_to_contain_text('BUSY', use_inner_text=True)


def test_two_playlists_go_to_a_new_stick(page):
    plug(page)
    panel = look(page, 'Friday at the Cellar', 'Warm-up')
    # All music was open, and a playlist takes its place.
    expect(panel.get_by_role('checkbox', name='All music')).not_to_be_checked()
    expect(panel.get_by_role('radio', name='MY STICK')).to_be_checked()
    expect(panel).to_contain_text('28 GB free · FAT32, files up to 4 GB')
    expect(panel).to_contain_text(re.compile(r'\d+\s*songs are new\s*\d+ MB to copy'))
    expect(panel).to_contain_text('song can’t come along: its file is missing or has changed')
    expect(panel).to_contain_text(re.compile(r'\d+ songs, \d+ MB on the stick · \d+ GB stay free'))
    seen(panel.get_by_role('checkbox', name='All music'), panel.get_by_role('radio', name='MY STICK'), panel.locator('.sums'))
    picture(page, 'plan')
    panel.get_by_role('button', name=COPY).click()
    running = page.get_by_role('dialog', name='Copying to MY STICK')
    expect(running).to_contain_text(FAR)
    expect(running).to_contain_text('You can close this and play on. Leave the stick in.')
    # The sidebar says it too, and goes on when the dialog is closed.
    says(page, FAR)
    seen(running.get_by_role('progressbar'), running.locator('.job small'))
    picture(page, 'copying')
    running.get_by_role('button', name='Close').click()
    expect(running).to_be_hidden()
    expect(side(page).get_by_role('progressbar')).to_be_visible()
    start = asked(page, 'exportStart')[-1]
    assert start['quiet'] and start['chosen'] == {'all': False, 'keys': ['own0', 'own1']}, start
    done = ended(page, 'Stick is ready')
    expect(done).to_contain_text('Eject it before you pull it out.')
    expect(done).to_contain_text(re.compile(r'\d+\s*songs in 2 playlists'))
    seen(done.locator('.end .sums'))
    picture(page, 'ready')
    assert page.evaluate('pretend.sticks[0].had.lists') == ['Friday at the Cellar', 'Warm-up']
    done.get_by_role('button', name='Eject').click()
    expect(page.get_by_role('dialog', name='You can pull MY STICK out now')).to_be_visible()
    page.get_by_role('button', name='Done').click()
    expect(side(page).get_by_role('button', name='Copy to a stick')).to_be_focused()


def test_it_can_be_ejected_from_the_sidebar_when_it_is_ready(page):
    plug(page)
    begin(page, 'Closing')
    eject = side(page).get_by_role('button', name='Eject', exact=True)
    expect(eject).to_be_visible(timeout=8000)
    eject.click()
    expect(page.locator('#say')).to_contain_text('You can pull MY STICK out now.')
    expect(side(page).get_by_role('button', name='Copy to a stick')).to_be_visible()


def test_the_second_time_it_says_what_goes(page):
    plug(page, more=HAS)
    panel = look(page)
    # What it had is chosen, as far as it is still there.
    expect(panel.get_by_role('checkbox', name='Friday at the Cellar')).to_be_checked()
    expect(panel).to_contain_text(re.compile(r'17\s*songs go away from the stick'))
    expect(panel).to_contain_text(re.compile(r'1\s*playlist goes away from the stick\s*Old party'))
    expect(panel.locator('li')).to_have_count(0)
    panel.get_by_role('button', name='Show all: 17 songs go away').click()
    expect(panel.locator('li')).to_have_count(17)
    picture(page, 'goes')
    panel.get_by_role('button', name='Update').click()
    expect(page.get_by_role('dialog', name='MY STICK is ready')).to_be_visible(timeout=8000)
    page.get_by_role('button', name='Done').click()
    panel = look(page)
    expect(panel).to_contain_text('Everything is on it already.')
    expect(panel.get_by_role('button', name='Update')).to_be_disabled()


def test_a_stop_leaves_it_as_it_was(page):
    page.evaluate('pretend.pace = 200')
    plug(page)
    begin(page, 'Warm-up')
    # Another copy, or an eject, waits for the end of this one.
    expect(side(page).get_by_role('button', name='Copy to a stick')).to_be_hidden()
    expect(side(page).get_by_role('button', name='Eject MY STICK')).to_be_hidden()
    side(page).get_by_role('button', name='Stop').click()
    expect(page.locator('#say')).to_contain_text('Stopped. MY STICK is as it was before.')
    expect(side(page).get_by_role('button', name='Copy to a stick')).to_be_visible()
    assert asked(page, 'cancel') == [{'export': True}]
    assert page.evaluate('pretend.sticks[0].had') is None
    # The one in the dialog does the same.
    look(page, 'Warm-up').get_by_role('button', name=COPY).click()
    page.get_by_role('dialog', name='Copying to').get_by_role('button', name='Stop').click()
    expect(page.locator('#send')).to_be_hidden()
    assert page.evaluate('pretend.sticks[0].had') is None


def test_after_the_copying_only_the_check_can_be_skipped(page):
    page.evaluate('pretend.pace = 60')
    plug(page)
    begin(page, 'Closing')
    side(page).get_by_role('button', name='Skip this check').click()
    expect(ended(page, 'Stick is ready')).to_contain_text('Not all of it was read again')


def test_pulled_out_in_the_middle(page):
    page.evaluate('pretend.pace = 100')
    plug(page, more=HAS)
    begin(page, 'Warm-up')
    says(page, re.compile('[2-9] of'))
    page.evaluate('pretend.pull("MY STICK")')
    # A mix can be on, so no dialog opens over the decks by itself. The words stay until somebody has read them.
    says(page, 'Not finished')
    expect(page.locator('#send')).to_be_hidden()
    panel = ended(page, 'Not finished')
    expect(panel).to_contain_text(re.compile(r'\d+ of \d+ songs were copied\. A player still finds on it what was there before\.'))
    go = panel.get_by_role('button', name='Go on')
    expect(go).to_be_disabled()
    seen(panel.locator('.alarm').filter(visible=True))
    picture(page, 'pulled')
    # It comes back with another number, and what the owner has agreed to already isn't asked again.
    plug(page, more=HAS[:-1] + ", chosen: {all: false, keys: ['own0', 'own1']}}")
    go.click()
    expect(page.get_by_role('dialog', name='Copying to MY STICK')).to_contain_text(FAR)
    expect(page.get_by_role('dialog', name='MY STICK is ready')).to_be_visible(timeout=8000)
    assert page.evaluate('pretend.sticks[0].had.lists') == ['Friday at the Cellar', 'Warm-up']


def test_it_asks_again_when_more_would_go_than_before(page):
    page.evaluate('pretend.pace = 100')
    plug(page)
    begin(page, 'Warm-up')
    page.evaluate('pretend.pull("MY STICK")')
    panel = ended(page, 'Not finished')
    # Another one with the same name, with songs that nobody has agreed to lose.
    plug(page, more=HAS)
    panel.get_by_role('button', name='Go on').click()
    expect(page.locator('#send')).to_contain_text('songs go away from the stick')
    page.wait_for_timeout(300)
    assert len(asked(page, 'exportStart')) == 1


def test_it_asks_again_on_an_empty_stick_with_the_same_name(page):
    page.evaluate('pretend.pace = 100')
    plug(page, 'NO NAME')
    begin(page, 'Warm-up')
    page.evaluate('pretend.pull("NO NAME")')
    panel = ended(page, 'Not finished')
    # Many sticks have this name. Nothing would go from this one, but it never got what the other one did.
    plug(page, 'NO NAME')
    panel.get_by_role('button', name='Go on').click()
    expect(page.locator('#send').get_by_role('button', name=COPY)).to_be_enabled()
    page.wait_for_timeout(300)
    assert len(asked(page, 'exportStart')) == 1


def test_it_never_begins_on_another_stick(page):
    plug(page)
    page.evaluate('''() => {
      const { exportStart } = pretend.answers
      pretend.answers.exportStart = async args => ({ ...await exportStart(args), failed: ['Levan Crow · Late Fever'] }) }''')
    begin(page, 'Closing')
    panel = ended(page, 'Stick is ready')
    expect(panel).to_contain_text('MY STICK is ready, without 1 song')
    expect(panel).to_contain_text('Levan Crow · Late Fever')
    page.evaluate('pretend.pull("MY STICK")')
    plug(page, 'OTHER')
    until(page, 'pretend.sticks[0].name === "OTHER"')
    panel.get_by_role('button', name='Try these again').click()
    panel = page.get_by_role('dialog', name='Copy to a stick')
    other, copy = panel.get_by_role('radio', name='OTHER'), panel.get_by_role('button', name=re.compile('^(Copy|Update)'))
    expect(other).to_be_enabled()
    page.wait_for_timeout(200)
    expect(other).not_to_be_checked()
    expect(copy).to_be_disabled()
    assert len(asked(page, 'exportStart')) == 1


def test_only_the_owner_chooses_another_stick(page):
    plug(page)
    plug(page, 'OLD', "{had: {ids: ['7', '8', '9'], lists: ['Last summer']}}")
    says(page, '2 sticks are in')
    panel = look(page, 'Warm-up')
    mine, old = (panel.get_by_role('radio', name=name) for name in ['MY STICK', 'OLD'])
    copy = panel.get_by_role('button', name=re.compile('^(Copy|Update)'))
    # With two of them, nothing is chosen at first.
    expect(panel).to_contain_text('Choose a stick.')
    for one in [mine, old]:
        expect(one).not_to_be_checked()
    mine.click()
    expect(copy).to_be_enabled()

    page.evaluate('pretend.pull("MY STICK")')
    expect(mine).to_have_count(0)
    expect(panel).to_contain_text('MY STICK was pulled out. Choose a stick.')
    page.wait_for_timeout(300)
    expect(old).not_to_be_checked()
    expect(copy).to_be_disabled()
    picture(page, 'choose-again')
    # Not when a hand presses it all the same, and not when others come and go.
    copy.click(force=True)
    plug(page, 'THIRD')
    expect(panel.get_by_role('radio', name='THIRD')).to_be_enabled()
    page.evaluate('pretend.pull("OLD")')
    expect(old).to_have_count(0)
    # Also the same one again waits for the owner.
    page.evaluate('pretend.pull("THIRD")')
    plug(page)
    expect(mine).to_be_enabled()
    page.wait_for_timeout(300)
    expect(mine).not_to_be_checked()
    expect(copy).to_be_disabled()
    assert not asked(page, 'exportStart')
    mine.click()
    expect(copy).to_be_enabled()


def test_a_double_click_on_copy_starts_one_copy_and_stops_nothing(page):
    # Long enough for the Stop at the end, also on a slow machine.
    page.evaluate('pretend.pace = 400')
    plug(page)
    copy = look(page, 'Warm-up').get_by_role('button', name=COPY)
    expect(copy).to_be_enabled()
    at = copy.bounding_box()
    # Stop and Close come to this place.
    for x in [.1, .5, .9]:
        assert page.evaluate('([x, y]) => document.elementFromPoint(x, y).closest("button").textContent.startsWith("Copy")',
                             [at['x'] + at['width'] * x, at['y'] + at['height'] / 2]), x
    page.mouse.dblclick(at['x'] + at['width'] * .1, at['y'] + at['height'] / 2)
    running = page.get_by_role('dialog', name='Copying to')
    expect(running).to_contain_text(FAR)
    assert len(asked(page, 'exportStart')) == 1 and not asked(page, 'cancel')
    # A moment later they work.
    running.get_by_role('button', name='Stop').click()
    expect(page.locator('#say')).to_contain_text('Stopped.')


def test_a_stop_before_it_has_begun(page):
    # A playlist is still being saved, and the copy waits for that.
    page.evaluate('''() => {
      pretend.answers.playlistName = () => new Promise(done => { window.saved = () => done(pretend.answers.list()) }) }''')
    plug(page)
    panel = look(page, 'Warm-up')
    expect(panel.get_by_role('button', name=COPY)).to_be_enabled()
    page.evaluate('() => { app.change("playlistName", {id: "own2", name: "Last ones"}) }')
    until(page, '!!window.saved')
    panel.get_by_role('button', name=COPY).click()
    page.get_by_role('dialog', name='Copying to').get_by_role('button', name='Stop').click()
    page.evaluate('saved()')
    expect(page.locator('#say')).to_contain_text('Stopped. MY STICK is as it was before.')
    assert asked(page, 'exportStart') == [] and asked(page, 'cancel') == []


def test_too_full(page):
    plug(page, more='{free: 2e8}')
    panel = look(page, 'Everything from the last')
    expect(panel).to_contain_text(re.compile(r'MY STICK is too full\s*\d.* GB more must be free\. Choose fewer playlists'))
    expect(panel.get_by_role('button', name=re.compile('^Copy'))).to_be_disabled()
    seen(panel.locator('.alarm').filter(visible=True))
    picture(page, 'full')
    # The new songs fit when the old ones go first, and only the owner can want that.
    page.evaluate('pretend.pull("MY STICK")')
    page.evaluate('''pretend.plug('SMALL', {free: 1e8, had: {ids: pretend.tracks.slice(2000, 2100).map(song => song.id), lists: []}})''')
    panel.get_by_role('radio', name='SMALL').click()
    panel.get_by_role('checkbox', name='Everything from the last').uncheck()
    panel.get_by_role('checkbox', name='Warm-up').check()
    expect(panel).to_contain_text('The old and the new songs don’t fit at once')
    expect(panel.get_by_role('button', name=COPY)).to_be_disabled()
    panel.get_by_role('button', name='Take the old songs off first').click()
    expect(page.get_by_role('dialog', name='Copying to SMALL')).to_be_visible()
    assert asked(page, 'exportStart')[-1]['inParts'] is True


def test_a_stick_that_cant_be_used_says_why(page):
    plug(page, 'MAC DISK', '''{format: 'APFS', why: 'Its format is APFS, and the player reads exFAT and FAT32.'}''')
    says(page, 'MAC DISK can’t be used')
    panel = look(page)
    expect(panel.get_by_role('radio', name='MAC DISK')).to_be_disabled()
    expect(panel).to_contain_text('the player reads exFAT and FAT32')
    # The next one that comes is taken at once.
    plug(page, 'GOOD', "{format: 'exFAT'}")
    expect(panel.get_by_role('radio', name='GOOD')).to_be_checked()
    expect(panel).to_contain_text('exFAT, holds large files')


def test_a_folder_on_this_mac(page):
    panel = look(page, 'Warm-up')
    expect(panel).to_contain_text('Put a stick in. It appears here by itself.')
    expect(panel.get_by_role('button', name='Copy', exact=True)).to_be_disabled()
    panel.get_by_role('button', name='Another folder…').click()
    expect(panel.get_by_role('radio', name='Decks test')).to_be_checked()
    expect(panel).to_contain_text('A new folder in /Volumes/Work/Sets')
    panel.get_by_role('button', name=COPY).click()
    done = page.get_by_role('dialog', name='Decks test is ready')
    expect(done).to_be_visible(timeout=8000)
    expect(done).to_contain_text('It is in /Volumes/Work/Sets.')
    expect(done.get_by_role('button', name='Eject')).to_have_count(0)


def test_it_waits_for_new_music(page):
    page.evaluate('pretend.preparing = true')
    plug(page)
    look(page, 'Closing').get_by_role('button', name=COPY).click()
    running = page.get_by_role('dialog', name='Copying to MY STICK')
    expect(running).to_contain_text('Waiting for your new music')
    page.evaluate('pretend.preparing = false')
    expect(page.get_by_role('dialog', name='MY STICK is ready')).to_be_visible(timeout=8000)
    page.get_by_role('button', name='Done').click()
    page.evaluate('pretend.preparing = true')
    look(page, 'Warm-up').get_by_role('button', name=COPY).click()
    expect(running).to_contain_text('Waiting for your new music')
    running.get_by_role('button', name='Stop').click()
    expect(page.locator('#say')).to_contain_text('is as it was before')
    assert asked(page, 'cancel') == []


def test_the_keyboard_does_all_of_it(page):
    load(page, 0, 20)
    until(page, 'app.decks[0]')
    plug(page)
    button = side(page).get_by_role('button', name='Copy to a stick')
    button.focus()
    page.keyboard.press('Enter')
    panel = page.get_by_role('dialog')
    expect(panel.get_by_role('checkbox', name='All music')).to_be_focused()
    warm = panel.get_by_role('checkbox', name='Warm-up')
    for _ in range(6):
        if warm.evaluate('box => box === document.activeElement'):
            break
        page.keyboard.press('Tab')
    # Space ticks the box, and no deck begins.
    page.keyboard.press('Space')
    expect(warm).to_be_checked()
    assert not page.evaluate('app.decks[0].busy')
    # With two sticks, Tab goes to the chosen one and the arrows to the next.
    plug(page, 'SECOND')
    first, second = (panel.get_by_role('radio', name=name) for name in ['MY STICK', 'SECOND'])
    expect(second).to_be_visible()
    first.focus()
    page.keyboard.press('ArrowDown')
    expect(second).to_be_checked()
    expect(second).to_be_focused()
    page.keyboard.press('ArrowUp')
    expect(first).to_be_checked()
    page.keyboard.press('Escape')
    expect(panel).to_be_hidden()
    expect(button).to_be_focused()


def test_playing_and_sorting_go_on(page):
    page.evaluate('pretend.pace = 600')
    load(page, 0, 20)
    plug(page)
    panel = look(page, 'Warm-up')
    # A song leaves the playlist while the choice is open, so the plan is made again.
    before = panel.get_by_role('button', name=COPY).inner_text()
    page.evaluate('app.change("playlistRemove", {id: "own1", items: [1]})')
    expect(panel.get_by_role('button', name=COPY)).not_to_have_text(before)
    panel.get_by_role('button', name=COPY).click()
    page.get_by_role('dialog').get_by_role('button', name='Close').click()
    says(page, FAR)
    # With the hands, because a dialog that is still open would catch them.
    aside(page, 'Closing').click()
    page.evaluate('app.press(0, "play")')
    page.evaluate('app.change("playlistName", {id: "own2", name: "Last ones"})')
    until(page, 'app.moving(0) && app.open === "own2" && app.playlist("own2").name === "Last ones"')
    says(page, FAR)
    # The dialog comes back for whoever wants to look.
    side(page).get_by_role('button', name='Copying').click()
    expect(page.get_by_role('dialog', name='Copying to MY STICK')).to_be_visible()


def test_a_copy_costs_the_moving_pictures_nothing(page):
    page.evaluate('pretend.pace = 60')
    plug(page)
    begin(page, 'Everything from')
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
    says(page, re.compile(r'\d+ of \d+|Reading it again'))
    assert mean < 8 and news < 1, (mean, slowest, news)


def test_nothing_moves_under_the_hand(page):
    """A real stick takes a moment to answer, and just then the hand is on its way to a playlist."""
    plug(page, more=HAS)
    page.evaluate('pretend.slow = 700')
    panel = look(page)
    expect(panel).to_contain_text('Looking')
    boxes = panel.locator('.ticks label')
    was = [one.bounding_box() for one in boxes.all()[:5]]
    cancel = panel.get_by_role('button', name='Cancel')
    left = cancel.bounding_box()['x']
    aim = boxes.filter(has_text='All music').bounding_box()
    # The window ticks what the stick had before. A click that was on its way already doesn't take that off again.
    assert page.evaluate('''at => new Promise(done => {
      const ticks = document.querySelector('#send .ticks')
      new MutationObserver((_, watch) => {
        if (!ticks.classList.contains('calm')) return
        watch.disconnect()
        done(!document.elementFromPoint(at.x + 20, at.y + 10)?.closest('label'))
      }).observe(ticks, { attributes: true }) })''', aim)
    expect(panel.get_by_role('checkbox', name='Friday at the Cellar')).to_be_checked()
    expect(panel.locator('.plan')).not_to_be_empty()
    expect(panel.locator('.ticks.calm')).to_have_count(0)
    page.evaluate('pretend.slow = 0')
    assert [one.bounding_box() for one in boxes.all()[:5]] == was
    page.mouse.click(aim['x'] + aim['width'] / 2, aim['y'] + aim['height'] / 2)
    expect(panel.get_by_role('checkbox', name='All music')).to_be_checked()
    expect(panel).to_contain_text('to copy')
    # Copy has the name of thousands of songs now, and isn't where Cancel was.
    expect(panel.get_by_role('button', name=re.compile(r'^Copy [\d.,]{4,} songs$'))).to_be_visible()
    assert cancel.bounding_box()['x'] == left
    picture(page, 'still')
    # A stick that comes makes the other side longer.
    plug(page, 'OLD')
    expect(panel.get_by_role('radio', name='OLD')).to_be_visible()
    assert [one.bounding_box() for one in boxes.all()[:5]] == was


@opens(size=(1180, 760))
def test_it_fits_in_a_small_window(page):
    plug(page, more=HAS)
    panel = look(page, 'Warm-up')
    expect(panel).to_contain_text('to copy')
    for screen in ['one', 'two', 'music']:
        page.evaluate('view => app.show(view)', screen)
        at, foot = panel.bounding_box(), panel.locator('footer').bounding_box()
        assert at['x'] >= 0 and at['y'] >= 0 and foot['y'] + foot['height'] <= 760, (screen, at, foot)
        # The rest is reached by scrolling.
        seen(panel.get_by_role('checkbox', name='Warm-up'), panel.get_by_role('radio', name='MY STICK'), panel.locator('.sums > div').first)
        picture(page, screen)
    panel.get_by_role('button', name='Cancel').click()
    wide = page.locator('#side').bounding_box()['width']
    for part in side(page).get_by_role('button').all():
        at = part.bounding_box()
        assert at['x'] + at['width'] <= wide and at['y'] + at['height'] <= 760, at


if __name__ == '__main__':
    run(globals())
