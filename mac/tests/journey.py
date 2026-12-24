"""From an own playlist in Prepare to a press on Play on the player: the real page, the real program with the real AI
model, a new folder, and the real screen program of the player, which reads that folder.

  journey.py                 all of it. DECKS_MODEL is the file of the model, DECK_SCREEN the built `deck-screen`
  journey.py player EXPORT   the second half, for another computer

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

# The owner's order. It is neither the order of the names nor the one in which they were added.
PLAYLIST = 'Tonight'
DRUMS, OWN, SILENT = '01', 'Numbered', 'Böhm’s Garden'
ORDER = [DRUMS, OWN, SILENT]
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

    def load(self, title):
        """Goes to a song of the open playlist and loads it."""
        self.say('tap browse', 'wait 400', 'turn -20', 'wait 400')
        state = self.say(*['turn 1'] * ORDER.index(title), 'wait 400')
        assert state['list']['name'] == PLAYLIST and state['list']['song']['title'] == title, state['list']
        state = self.say('tap knob', 'wait 500')
        deck = state['deck']
        assert state['screen'] == 'wave' and deck['state'] == 'paused' and deck['track']['title'] == title, deck
        return deck

    def shot(self, name):
        if folder := os.environ.get('SHOTS'):
            self.say(f'picture {Path(folder).resolve() / name}.png')


def play(export):
    """The playlist is on the player in the owner's order, with the owner's beats and with covers, and it plays."""
    with Player(export) as player:
        state = player.say('wait 200')
        assert state['source']['is'] == 'ready' and state['source']['kind'] == 'prepared', state['source']
        assert state['source']['songs'] == len(ORDER), state['source']
        player.say('tap browse', 'wait 400')
        state = player.touch('Playlist', left=90)
        assert state['list']['kind'] == 'Playlist' and state['list']['naming'], state['list']
        assert state['list']['many'] == 1 and any(one['text'] == PLAYLIST for one in state['said']), state['said']
        state = player.say('tap knob', 'wait 400')
        assert state['list']['name'] == PLAYLIST and state['list']['many'] == len(ORDER), state['list']
        songs = [state['list']['song']] + [player.say('turn 1', 'wait 100')['list']['song'] for _ in ORDER[1:]]
        assert [song['title'] for song in songs] == ORDER, songs
        player.shot('player-playlist')

        # The corrected song. A loop of 4 beats has to begin on a beat that the owner has put there.
        deck = player.load(OWN)
        assert deck['track']['bpm'] == 120 and deck['has_beats'] and deck['has_wave'] and deck['has_cover'], deck
        deck = player.say('tap play', 'wait 1200')['deck']
        assert deck['state'] == 'playing' and 1 < deck['place'] < 1.5, deck
        loop = player.say('tap four', 'wait 700')['deck']['loop']
        beats = (loop['start'] - .501) * 2
        assert abs(beats - round(beats)) < 1e-3 and abs(loop['end'] - loop['start'] - 2) < 1e-3, loop
        player.shot('player-loop')
        state = player.say('wait 5000')
        deck = state['deck']
        assert deck['state'] == 'playing' and loop['start'] <= deck['place'] <= loop['end'], deck
        player.say('tap play', 'wait 100')

        # The others: beats that a program found and no cover, and a cover without beats.
        deck = player.load(DRUMS)
        assert deck['has_beats'] and deck['has_wave'] and not deck['has_cover'], deck
        assert abs(deck['track']['bpm'] - 119.5) < .1, deck['track']
        assert player.say('tap play', 'wait 1000')['deck']['state'] == 'playing'
        player.say('tap play', 'wait 100')
        deck = player.load(SILENT)
        assert deck['has_cover'] and not deck['has_beats'], deck
    print(f'The player shows “{PLAYLIST}” in the owner\'s order. {OWN} loops from {loop["start"]:.3f} s, on the '
          'corrected beats, and the covers are there')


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
            for n, title in enumerate([SILENT, DRUMS, OWN]):
                await at('.row', has=w.page.locator('strong', has_text=title)).locator('strong').click()
                await at('#addTo').select_option(label=PLAYLIST)
                await expect(own.locator('span').last).to_have_text(str(n + 1))
            await own.click()
            await w.order(SILENT, DRUMS, OWN)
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
            heard, start = [one for one in w.news if len(one) > 3], time.monotonic()
            await w.open()
            await expect(at('#exportTracks option:checked')).to_have_text(PLAYLIST)
            await w.choose(out, 'Creates “Decks test”')
            await expect(at('#exportScope')).to_contain_text('3 tracks, ')
            pressed = len(w.news)
            assert w.news[-1] != 'off', 'the model was finished too early to be in the way'
            await at('#exportStart').click()
            await expect(at('#message')).to_contain_text(f'3 tracks exported to {out / "Decks test"}', timeout=120000)
            seconds = time.monotonic() - start
            await w.shot('journey-exported')
            copy = everything(out)
            assert w.news[pressed:].count('off') >= 1, ('the model never gave way', w.news)
            # Nobody asks the model to go on.
            for _ in range(2400):
                if not any(track['waiting'] for track in await w.tracks()):
                    break
                await asyncio.sleep(.1)
            tracks = {track['title']: track for track in await w.tracks()}
            assert not any(track['waiting'] for track in tracks.values()), 'the model did not go on after the export'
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
