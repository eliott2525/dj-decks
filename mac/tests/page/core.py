"""What all parts of the window share: the messages in their order, answers that are older than the hand, a page that
begins again, and quitting with unsaved work."""
from hand import asked, deck, expect, load, opens, run, until

PLAYING = """pretend => {
  const { desk, tracks } = pretend, song = tracks[11]
  desk.open = true
  desk.decks[1] = { ...song, state: 'playing', busy: true, position: 40, cue: 0, speed: 1, tempo: 0, keyLock: false,
    quantize: true, loop: null, decoded: song.seconds, missing: 0, damaged: false, at: performance.now() }
  desk.note = { number: 4, text: 'An old note' }
  MORE
}"""


def test_one_part_that_fails_leaves_the_others(page):
    page.evaluate("""() => {
        console.error = () => {}
        app.on('songs', () => { throw Error('A fault') })
        app.on('songs', () => { window.heard = true })
        return app.refresh()
    }""")
    assert page.evaluate('heard && app.songs.size === 5000')


@opens(before=PLAYING.replace('MORE', 'const list = pretend.answers.list; pretend.answers.list = () => new Promise(done => setTimeout(() => done(list()), 800))'))
def test_a_page_that_begins_again_finds_the_decks_first(page):
    page.reload()
    # The list needs longer, and the deck doesn't wait for it.
    until(page, 'app.state')
    assert page.evaluate('!app.ready && app.moving(1) && app.place(1) > 39')
    until(page, 'app.ready')
    # What the program had said before was read by the owner already.
    expect(page.locator('#say')).to_be_hidden()
    page.evaluate('() => { pretend.desk.note = { number: 5, text: "A new note" } }')
    expect(page.locator('#say')).to_have_text('A new note')


@opens(before='pretend => { pretend.answers.mixOpen = () => { pretend.desk.open = true; pretend.desk.note = { number: 1, text: "Your headphones are gone" } } }')
def test_what_the_first_output_has_to_say_is_shown(page):
    expect(page.locator('#say')).to_have_text('Your headphones are gone')


@opens(before='pretend => { let n = 0; const list = pretend.answers.list; pretend.answers.list = () => { if (!n++) throw Error("The library is broken."); return list() } }', begins='app.failed')
def test_a_library_that_opens_later(page):
    assert page.evaluate('[app.failed, app.ready]') == ['The library is broken.', False]
    page.evaluate('app.refresh()')
    until(page, 'app.ready && !app.failed && app.songs.size === 5000')
    until(page, 'pretend.asks.some(([op]) => op === "continue")')


def test_an_answer_older_than_the_hand_moves_nothing(page):
    shown = page.evaluate("""async () => {
        pretend.slow = 120
        const shown = []
        const control = app.control(value => shown.push(value), value => app.turn('low', 0, value))
        app.on('state', asked => control.take(app.state.controls.low[0], asked))
        for (let n = 1; n <= 30; n++) {
            control.move(n / 30)
            await new Promise(requestAnimationFrame)
        }
        await new Promise(done => setTimeout(done, 700))
        return shown
    }""")
    assert shown == sorted(shown) and abs(shown[-1] - 1) < 1e-6, shown
    assert asked(page, 'mixTurn')[-1] == {'control': 'low', 'deck': 0, 'value': 1}


def test_who_presses_gets_an_answer_that_knows_it(page):
    load(page, 0, 1)
    states = page.evaluate("""async () => {
        pretend.slow = 40
        const states = []
        for (let n = 0; n < 6; n++) {
            await new Promise(done => setTimeout(done, 7 * n))
            await app.press(0, 'play')
            states.push(app.decks[0].state)
        }
        return states
    }""")
    assert states == ['playing', 'paused'] * 3, states


def test_a_turn_leaves_before_the_press_after_it(page):
    load(page, 0, 1)
    page.evaluate('() => { pretend.asks.length = 0; app.turn("fader", 0, .25); app.press(0, "play") }')
    names = [name for name, _ in asked(page) if name.startswith('mix')]
    assert names == ['mixTurn', 'mixPress'], names


def test_the_last_song_chosen_is_the_one_that_comes(page):
    page.evaluate("""() => {
        const load = pretend.answers.mixLoad
        pretend.answers.mixLoad = async args => {
            if (args.id === '1') { await new Promise(done => setTimeout(done, 300)); throw Error('Too late') }
            return load(args)
        }
        window.both = Promise.all([app.load(0, '1'), app.load(0, '2')])
    }""")
    assert page.evaluate('app.loading[0]') == '2'
    page.evaluate('both')
    assert deck(page, 0)['id'] == '2' and page.evaluate('app.loading[0]') is None
    expect(page.locator('#say')).to_be_hidden()


def test_changes_go_one_after_the_other(page):
    names = page.evaluate("""async () => {
        pretend.slow = 60
        const add = name => app.change('playlistMake', { name })
        // The second one is worked out after the first one is there.
        const both = [add('One'), app.change('playlistName', () => ({ id: app.playlists.find(p => p.name === 'One').key, name: 'Two' }))]
        await Promise.all(both)
        return app.playlists.map(p => p.name)
    }""")
    assert 'Two' in names and 'One' not in names


def test_a_change_waits_for_the_list_on_its_way(page):
    """A player corrected a song, and the page hasn't heard of it. A press on the old beats must not take that back."""
    page.evaluate('''() => {
      const old = pretend.answers.list
      pretend.answers.list = async () => {
        await new Promise(done => setTimeout(done, 300))
        const all = structuredClone(await old())
        all.tracks.find(song => song.id === '5').grid = { first: 1, bpm: 99, bar: false }
        return all
      }
      app.refresh()
      app.change('edit', () => ({ id: '5', field: 'grid', value: { ...app.songs.get('5').grid, bar: true } }))
    }''')
    until(page, 'pretend.asks.some(([op]) => op === "edit")')
    assert asked(page, 'edit') == [{'id': '5', 'field': 'grid', 'value': {'first': 1, 'bpm': 99, 'bar': True}}]


def test_an_open_playlist_that_goes_away(page):
    told = page.evaluate("""async () => {
        app.browse('own1')
        const told = []
        app.on('open', () => told.push(app.open))
        await app.change('playlistDelete', { id: 'own1' })
        return told
    }""")
    assert told == ['all']


def test_a_screen_keeps_the_classes_of_other_parts(page):
    assert page.evaluate('() => { document.body.classList.add("carrying"); app.show("music"); return document.body.className }') == 'carrying music'


def test_what_is_shown_is_asked_once(page):
    page.evaluate("""() => {
        // Each one is so large that only a few fit.
        pretend.answers.wave = () => ({ rate: 150, data: btoa('x'.repeat(6e6)) })
        app.waves.want('test', Array.from({ length: 12 }, (_, n) => String(100 + n)))
    }""")
    until(page, 'app.waves.get("111")?.data')
    page.wait_for_timeout(500)
    # The list asks for its own rows too.
    songs = [one['id'] for one in asked(page, 'wave') if int(one['id']) >= 100]
    assert sorted(songs) == [str(100 + n) for n in range(12)], songs
    # The next ones push out what nobody shows any more.
    page.evaluate('app.waves.want("test", ["200"])')
    until(page, 'app.waves.get("200")?.data')
    assert page.evaluate('Array.from({ length: 12 }, (_, n) => app.waves.get(String(100 + n))).filter(Boolean).length') < 6


def test_a_cover_that_changed_in_its_file_is_shown(page):
    page.evaluate("""() => {
        window.covers = word => ({ id }) => `data:image/svg+xml,<svg xmlns='http://www.w3.org/2000/svg' id='${word}${id}'/>`
        window.now = () => app.covers.get('3000')?.data?.match(/id='(.*)'/)[1] ?? 'none'
        window.told = []
        window.seen = new Set()
        pretend.answers.cover = covers('old')
        app.on('cover', id => { if (id === '3000') told.push(now()) })
        app.on('frame', () => { if (told.length) seen.add(now()) })
        app.covers.want('test', ['3000'])
    }""")
    until(page, 'told.length === 1 && seen.size')
    page.evaluate("""() => {
        pretend.slow = 60
        pretend.answers.cover = covers('new')
        return app.refresh()
    }""")
    until(page, 'told.length === 2 && seen.has("new3000")')
    # The old one stays until the new one is there.
    assert page.evaluate('[...seen]') == ['old3000', 'new3000']
    # One that is still the same is read again, and nothing is drawn for it.
    before = len([one for one in asked(page, 'cover') if one['id'] == '3000'])
    page.evaluate('app.refresh()')
    until(page, f'pretend.asks.filter(([op, a]) => op === "cover" && a.id === "3000").length === {before + 1}')
    page.wait_for_timeout(300)
    assert page.evaluate('told.length') == 2


def test_decks_that_stop_answering(page):
    load(page, 0, 1)
    page.evaluate('app.press(0, "play")')
    page.evaluate('() => { window.good = pretend.answers.mixState; pretend.answers.mixState = () => new Promise(done => { window.late = done }) }')
    until(page, 'app.stale', 6)
    expect(page.locator('#say')).to_contain_text('don’t answer')
    # The picture doesn't show music that may have ended.
    first = page.evaluate('app.place(0)')
    page.wait_for_timeout(200)
    assert page.evaluate('app.place(0)') == first
    page.evaluate('() => { pretend.answers.mixState = good; late(good()) }')
    until(page, '!app.stale')
    expect(page.locator('#say')).to_be_hidden()


def test_an_answer_that_gets_lost_is_asked_again(page):
    load(page, 0, 1)
    page.evaluate('() => { window.good = pretend.answers.mixState; pretend.answers.mixState = () => new Promise(done => { window.lost ??= done }) }')
    until(page, 'app.stale', 6)
    page.evaluate('() => { pretend.answers.mixState = good }')
    until(page, '!app.stale', 6)
    # The lost one comes after all. It is older than what the window knows, so it changes nothing.
    page.evaluate('() => { const old = structuredClone(good()); old.decks[0] = null; lost(old) }')
    page.wait_for_timeout(20)
    assert page.evaluate('app.decks[0]?.id') == '1'


def test_a_message_leaves_the_buttons_under_it_free(page):
    page.evaluate("app.say('A message that is long enough to lie over some of the buttons in the top bar, and it stays there for a while.')")
    assert page.evaluate('''() => {
        const { left, top, width, height } = document.getElementById('say').getBoundingClientRect()
        return document.elementFromPoint(left + width / 2, top + height / 2).id
    }''') != 'say'


def test_quitting_waits_for_what_is_not_saved_yet(page):
    done = page.evaluate("""async () => {
        pretend.slow = 80
        app.on('closing', () => app.change('playlistName', { id: 'own0', name: 'Typed until the end' }))
        app.change('playlistAdd', { id: 'own4', ids: ['1'] })
        const both = await Promise.all([decksBeforeQuit(), decksBeforeQuit()])
        const { playlists } = await decks.call('playlists')
        return [both, playlists[0].name, playlists[4].ids, document.body.inert]
    }""")
    assert done == [[True, True], 'Typed until the end', ['1'], True], done
    names = [name for name, _ in asked(page)]
    assert names.index('playlistName') < names.index('drain') < names.index('mixClose')
    assert names.count('drain') == 1


def test_a_change_that_fails_keeps_the_window_open_once(page):
    page.evaluate("""() => {
        window.good = pretend.answers.edit
        pretend.answers.edit = () => { throw Error('The disk is full.') }
        pretend.slow = 50
        app.change('edit', { id: '1', field: 'key', value: 'Am' }).catch(() => {})
    }""")
    assert page.evaluate('decksBeforeQuit()') is False
    expect(page.locator('#say')).to_have_text('The disk is full.')
    assert page.evaluate('[app.closing, document.body.inert]') == [False, False]
    # The window works on, and the owner can quit without it.
    load(page, 0, 1)
    until(page, 'app.decks[0]?.id === "1"')
    assert page.evaluate('decksBeforeQuit()') is True


def test_a_save_that_never_ends_can_not_lock_the_window(page):
    page.evaluate('''() => {
        pretend.answers.playlistAdd = () => new Promise(() => {})
        app.change('playlistAdd', { id: 'own4', ids: ['1'] })
    }''')
    assert page.evaluate('decksBeforeQuit()') is False
    expect(page.locator('#say')).to_contain_text('still saving')
    assert page.evaluate('[app.closing, document.body.inert]') == [False, False]
    # Nobody asked the decks for five seconds, and that doesn't mean that they are silent.
    page.wait_for_timeout(500)
    expect(page.locator('#say')).to_contain_text('still saving')
    assert not page.evaluate('app.stale')
    # The decks work on. Whoever quits again leaves.
    load(page, 0, 1)
    until(page, 'app.decks[0]?.id === "1"')
    assert page.evaluate('decksBeforeQuit()') is True
    assert [name for name, _ in asked(page)].count('mixClose') == 1


def test_the_words_about_quitting_are_read_before_all_others(page):
    page.evaluate('''() => {
        app.say('Quit again', true)
        app.say('The decks are silent')
    }''')
    expect(page.locator('#say')).to_have_text('Quit again')
    expect(page.locator('#say')).to_have_text('The decks are silent', timeout=6000)


def test_decks_that_hang_do_not_keep_the_window_open(page):
    page.evaluate('() => { pretend.answers.mixClose = () => new Promise(() => {}) }')
    assert page.evaluate('decksBeforeQuit()') is True


def test_nothing_changes_while_it_closes(page):
    said = page.evaluate("""async () => {
        pretend.slow = 50
        const left = decksBeforeQuit()
        app.change('playlistDelete', { id: 'own0' })
        const said = await app.change('playlistDelete', { id: 'own0' }).catch(error => error.message)
        await left
        return said
    }""")
    assert said == 'Decks is closing.' and not asked(page, 'playlistDelete')


def test_a_listen_ends_when_a_deck_starts(page):
    load(page, 0, 1)
    page.evaluate('app.hear("5")')
    until(page, 'app.hearing?.id === "5"')
    page.evaluate('app.press(0, "play")')
    until(page, '!app.hearing')
    until(page, 'app.decks[0].busy')
    page.evaluate('app.hear("5")')
    expect(page.locator('#say')).to_contain_text('Pause it')
    page.evaluate('dispatchEvent(new CustomEvent("decks-audio-error", { detail: "The file is damaged." }))')
    expect(page.locator('#say')).to_have_text('The file is damaged.')


if __name__ == '__main__':
    run(globals())
