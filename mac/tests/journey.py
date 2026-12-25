"""From an own playlist in Prepare to a press on Play on the player: the real page, the real program with the real AI
model, a new folder, and the real screen program of the player, which reads that folder.

  journey.py                 all of it. DECKS_MODEL is the file of the model, DECK_SCREEN the built `deck-screen`
  journey.py player EXPORT   the second half, for another computer
  journey.py corrected EXPORT [PLAYLIST]   only the corrected song, in any export that has it

KEEP=FOLDER keeps the export for that. SHOTS=FOLDER keeps pictures. All sound is calculated. The player has no window and
no sound card here: a script presses its buttons and reads what is on its screen."""
import asyncio
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time

# The owner's order. It is neither the order of the titles, nor of the files, nor the one in which they were added.
PLAYLIST = 'Tonight'
DRUMS, OWN, SILENT = '01', 'Numbered', 'Böhm’s Garden'
ORDER = [OWN, DRUMS, SILENT]
# So many songs of a minute that the model still has work when the export begins.
BUSY = 6


class Player:
    """The screen program, with a script in place of the hands."""

    def __init__(self, export):
        self.child = subprocess.Popen(
            [os.environ['DECK_SCREEN'], '--robot', '--today', '20000', '--stick', export],
            text=True, stdin=subprocess.PIPE, stdout=subprocess.PIPE)

    def __enter__(self):
        return self

    def __exit__(self, kind, *_):
        self.child.stdin.close()
        try:
            code = self.child.wait(30)
        except subprocess.TimeoutExpired:
            self.child.kill()
            raise
        assert kind or code == 0, code

    def say(self, *orders):
        """Gives orders, and gives the state after them."""
        for order in [*orders, 'state']:
            self.child.stdin.write(order + '\n')
            self.child.stdin.flush()
            line = self.child.stdout.readline()
            assert line, f'the player ended at: {order}'
            answer = json.loads(line)
            assert answer['ok'], (order, answer)
        assert answer['panics'] == 0 and answer['sound']['missing_frames'] == 0, answer
        return answer

    def touch(self, text, left=None):
        """A finger on these words."""
        words = [one for one in self.say()['said'] if one['text'] == text and (left is None or one['at'][0] < left)]
        assert words, f'{text} is not on the screen'
        x, y, w, h = words[0]['at']
        return self.say(f'finger {x + w / 2} {y + h / 2}', 'wait 400')

    def lists(self):
        # On the lists, this button goes back to the waveform.
        if self.say()['screen'] != 'browse':
            self.say('tap browse')
        return self.say('wait 400')

    def open(self, playlist):
        """Goes to a playlist, and gives the titles in it."""
        self.lists()
        state = self.touch('Playlist', left=90)
        if state['list']['naming']:
            state = self.say('turn -100', 'wait 400')
            for _ in range(state['list']['many']):
                if state['list']['name'] == playlist:
                    break
                state = self.say('tap knob', 'wait 400')
                if state['list']['name'] == playlist:
                    break
                state = self.say('tap back', 'wait 400', 'turn 1', 'wait 400')
        assert state['list']['name'] == playlist and not state['list']['naming'], state['list']
        return self.titles()

    def titles(self):
        many = self.say('turn -100', 'wait 400')['list']['many']
        songs = [self.say(*['turn 1'] * (n > 0), 'wait 100')['list']['song'] for n in range(many)]
        return [song['title'] for song in songs]

    def load(self, title):
        """Loads a song of the list that was open last."""
        self.lists()
        at = self.titles().index(title)
        state = self.say('turn -100', 'wait 400', *['turn 1'] * at, 'wait 400')
        assert state['list']['song']['title'] == title, state['list']
        state = self.say('tap knob', 'wait 500')
        deck = state['deck']
        assert state['screen'] == 'wave' and deck['state'] == 'paused' and deck['track']['title'] == title, deck
        return deck

    def corrected(self):
        """Loads the corrected song. A loop of 4 beats has to begin on a beat that the owner has put there."""
        deck = self.load(OWN)
        assert deck['track']['bpm'] == 120 and deck['has_beats'] and deck['has_wave'], deck
        cover = deck['has_cover']
        deck = self.say('tap play', 'wait 1200')['deck']
        assert deck['state'] == 'playing' and 1 < deck['place'] < 1.5, deck
        loop = self.say('tap four', 'wait 700')['deck']['loop']
        beats = (loop['start'] - .501) * 2
        assert abs(beats - round(beats)) < 1e-3 and abs(loop['end'] - loop['start'] - 2) < 1e-3, loop
        self.shot('player-loop')
        # Without the loop, the song would have ended by then.
        deck = self.say('wait 15000')['deck']
        assert deck['state'] == 'playing' and loop['start'] <= deck['place'] <= loop['end'], deck
        self.say('tap play', 'wait 100')
        print(f'The player loops {OWN} from {loop["start"]:.3f} s, on the corrected beats')
        return cover

    def shot(self, name):
        if folder := os.environ.get('SHOTS'):
            self.say(f'picture {Path(folder).resolve() / name}.png')


def ready(player, songs=None):
    source = player.say('wait 200')['source']
    assert source['is'] == 'ready' and source['kind'] == 'prepared' and songs in (None, source['songs']), source


def play(export):
    """The playlist is on the player in the owner's order, with the owner's beats and with covers, and it plays."""
    with Player(export) as player:
        ready(player, len(ORDER))
        titles = player.open(PLAYLIST)
        assert titles == ORDER, titles
        player.shot('player-playlist')
        assert player.corrected(), 'the cover is gone'
        # The others: beats that a program found and no cover, and a cover without beats.
        deck = player.load(DRUMS)
        assert deck['has_beats'] and deck['has_wave'] and not deck['has_cover'], deck
        assert abs(deck['track']['bpm'] - 119.5) < .1, deck['track']
        assert player.say('tap play', 'wait 1000')['deck']['state'] == 'playing'
        player.say('tap play', 'wait 100')
        deck = player.load(SILENT)
        assert deck['has_cover'] and not deck['has_beats'], deck
    print(f'The player shows “{PLAYLIST}” in the owner\'s order, with the covers')


def corrected(export, playlist=None):
    """Any export with the corrected song, loaded from the list of all songs or from this playlist."""
    with Player(export) as player:
        ready(player)
        if playlist:
            print(f'“{playlist}” on the player:', player.open(playlist))
        player.corrected()


async def window(root, out):
    from export import Window, correct
    from passes import song as drums
    from playlists import colour, song as silent, tags
    from playwright.async_api import async_playwright, expect
    from sounds import chunk, everything, numbered, wav

    class Decks(Window):
        def __init__(self, *args):
            super().__init__(*args)
            self.news, self.wide = [], {'width': 1200, 'height': 740}

        def hear(self, reply):
            if 'listening' in reply:
                self.news.append('on' if reply['listening']['on'] else 'off')
                assert not reply['listening']['error'] and not reply['listening']['warnings'], reply
            if 'song' in reply and reply['song']['waiting'] is None:
                self.news.append(reply['song']['id'])

        async def tracks(self):
            return (await self.page.evaluate("decks.call('list')"))['tracks']

        async def order(self, *titles):
            shown = """rows => rows.sort((a, b) => a.offsetTop - b.offsetTop)
                .map(row => row.querySelector('strong').textContent)"""
            for _ in range(100):
                now = await self.at('#rows .row').evaluate_all(shown)
                if now == list(titles):
                    return
                await asyncio.sleep(.05)
            raise AssertionError(f'{now} instead of {list(titles)}')

    source = root / 'source/Set'
    source.mkdir(parents=True)
    out.mkdir()
    for n in range(1, BUSY + 1):
        drums(source, n, 60)
    (source / 'silent.wav').write_bytes(silent(1))
    # The tags stand behind the sound, inside the whole.
    plain = wav(OWN, numbered())
    (source / 'numbered.wav').write_bytes(chunk(b'RIFF', plain[8:] + tags(OWN, 'Nobody', colour(5))))
    before = everything(source)

    async with async_playwright() as pw:
        # The Mac app shows its page with WebKit.
        browser = await pw.webkit.launch()
        # The first evening, without the model: the folder, a correction, and a playlist in another order.
        async with Decks(browser, root) as w:
            at, keys = w.at, w.page.keyboard
            await w.page.set_viewport_size(w.wide)
            await at('#choose').click()
            await w.idle()
            await expect(at('#total')).to_have_text(str(BUSY + 2))
            await correct(w)
            await at('#search').fill('')
            await at('#makeList').click()
            await expect(at('#listName')).to_be_focused()
            await keys.type(PLAYLIST)
            await keys.press('Enter')
            own = at('#ownLists button', has_text=PLAYLIST)
            await expect(own).to_have_attribute('aria-current', 'true')
            await at('#all').click()
            for n, title in enumerate([SILENT, OWN, DRUMS]):
                await at('.row', has=w.page.locator('strong', has_text=title)).locator('strong').click()
                await at('#addTo').select_option(label=PLAYLIST)
                await expect(own.locator('span').last).to_have_text(str(n + 1))
            await own.click()
            await w.order(SILENT, OWN, DRUMS)
            await at('.row', has=w.page.locator('strong', has_text=SILENT)).locator('strong').click()
            for _ in range(2):
                await keys.press('Alt+ArrowDown')
            await w.order(*ORDER)
            assert await w.page.evaluate('window.decksBeforeQuit()')

        # The next one, with the model. It has begun by itself when the owner exports the playlist.
        Decks.model = [os.environ['DECKS_MODEL']]
        async with Decks(browser, root) as w:
            at = w.at
            await w.page.set_viewport_size(w.wide)
            await expect(at('#listening')).to_contain_text('Finding first beats', timeout=60000)
            await at('#ownLists button', has_text=PLAYLIST).click()
            await w.order(*ORDER)
            assert any(track['waiting'] for track in await w.tracks()), 'the model had nothing left to do'
            start = time.monotonic()
            await w.open()
            await expect(at('#exportTracks label:has(:checked)')).to_have_text(PLAYLIST)
            await w.choose(out, 'Creates “Decks test”')
            await expect(at('#exportScope')).to_contain_text('3 tracks, ')
            pressed, heard = len(w.news), [one for one in w.news if len(one) > 3]
            assert w.news[-1] != 'off', 'the model was finished too early to be in the way'
            await at('#exportStart').click()
            await expect(at('#message')).to_contain_text(f'3 tracks exported to {out / "Decks test"}', timeout=120000)
            seconds = time.monotonic() - start
            await w.shot('journey-exported')
            copy = everything(out)
            assert 'off' in w.news[pressed:], ('the model never gave way', w.news)
            assert any(track['waiting'] for track in await w.tracks()), 'the export has waited for the model'
            # Nobody asks the model to go on.
            for _ in range(2400):
                if not any(track['waiting'] for track in await w.tracks()):
                    break
                await asyncio.sleep(.1)
            tracks = {track['title']: track for track in await w.tracks()}
            assert not any(track['waiting'] for track in tracks.values()), 'the model did not go on after the export'
            # At its own end, it would only have said that once.
            later = w.news[pressed:]
            assert 'on' in later[later.index('off'):], ('the model was at its end, and never gave way', later)
            said = [one for one in w.news if len(one) > 3]
            assert sorted(said) == sorted(track['id'] for track in tracks.values()), 'each song once'
            assert tracks[OWN]['gridEdited'] and tracks[OWN]['grid'] == {'first': .501, 'bpm': 120, 'bar': True}
            await w.order(*ORDER)
            assert await w.page.evaluate('window.decksBeforeQuit()')
            print(f'“{PLAYLIST}” was exported in {seconds:.1f} s while the model listened. It had heard {len(heard)} of '
                  f'{len(said)} songs, and went on by itself with the others')
        await browser.close()
    assert before == everything(source), 'a music file has changed'
    return copy


def main():
    if sys.argv[1:2] == ['player']:
        return play(sys.argv[2])
    if sys.argv[1:2] == ['corrected']:
        return corrected(*sys.argv[2:4])
    from sounds import everything
    with tempfile.TemporaryDirectory() as root:
        root = Path(root).resolve()
        out = root / 'My exports'
        copy = asyncio.run(window(root, out))
        play(out / 'Decks test')
        assert copy == everything(out), 'the player only reads'
        if keep := os.environ.get('KEEP'):
            shutil.copytree(out / 'Decks test', keep)


if __name__ == '__main__':
    main()
