#!/usr/bin/env python3
"""The checks must be able to fail. These tests give them recordings with one known fault each. No program is started."""

import contextlib
import io
import os
import struct
import sys
import tempfile
import unittest
from array import array
from unittest import mock

sys.dont_write_bytecode = True

import look
import run
from tracks import FRAME, RATE, Track

A, B = Track("Alpha one", 4), Track("Bravo one", 4)
PIECE, BLOCK = 256, 128


def came(track, first, count, number=0, connection=1, at=0.0):
    """Pieces of a track as a player sends them, one every 256 frames."""
    sound = track.sound()
    return [
        look.Piece(connection, number + i * PIECE, PIECE, at + (i + 1) * PIECE / RATE,
                   sound[(first + i * PIECE) * FRAME : (first + (i + 1) * PIECE) * FRAME])
        for i in range(count)
    ]


def went(count, room=(), phones=(), delay=look.DELAY, at=0.0):
    """Blocks that play the tracks from their beginning, so many frames later. Tracks come with a volume."""
    out = []
    for k in range(count):
        samples = []
        for i in range(k * BLOCK - delay, (k + 1) * BLOCK - delay):
            for side in (room, phones):
                frame = [0.0, 0.0]
                for track, volume in side:
                    if i >= 0:
                        l, r = struct.unpack_from("<2f", track.sound(), i * FRAME)
                        frame = [frame[0] + l * volume, frame[1] + r * volume]
                samples += frame
        moment = at + k * BLOCK / RATE
        out.append(look.Block(k, moment, BLOCK, True, struct.pack(f"<{len(samples)}f", *samples), moment))
    return out


class Tracks(unittest.TestCase):
    def test_each_frame_knows_its_track_and_its_place(self):
        for place in [0, 1, 32_767, 32_768, 100_000, A.frames - 1]:
            self.assertEqual(A.place(A.sound()[place * FRAME : (place + 1) * FRAME]), place)
        for place in [0, 5_000, 70_000]:
            self.assertIsNone(B.piece(A.sound()[place * FRAME : (place + PIECE) * FRAME]))

    def test_silence_and_a_quieter_piece_are_no_part_of_it(self):
        self.assertIsNone(A.piece(bytes(PIECE * FRAME)))
        quiet = struct.pack("<512f", *(x * 0.999 for x in struct.unpack("<512f", A.sound()[: PIECE * FRAME])))
        self.assertIsNone(A.piece(quiet))


class Rows(unittest.TestCase):
    def test_a_whole_row_is_right(self):
        self.assertEqual(look.in_a_row(came(A, 1000, 100), A), (None, (1000, 1000 + 100 * PIECE)))

    def test_one_fault_is_found(self):
        whole = came(A, 1000, 100)
        changed = bytearray(whole[50].sound)
        changed[700] ^= 1
        faults = {
            "missing": whole[:50] + whole[51:],
            "twice": whole[:50] + whole[49:],
            "changed": [*whole[:50], whole[50]._replace(sound=bytes(changed)), *whole[51:]],
            "another connection": [*whole[:50], *(one._replace(connection=2) for one in whole[50:])],
            "lost on the way": [*whole[:50], *(one._replace(number=one.number + PIECE) for one in whole[50:])],
            "another track": [*whole[:50], *came(B, 1000 + 50 * PIECE, 50, 50 * PIECE)],
            "back to the start": [*whole[:50], *came(A, 0, 50, 50 * PIECE)],
            "nothing": [],
        }
        for name, one in faults.items():
            self.assertIsNotNone(look.in_a_row(one, A)[0], name)

    def test_a_deck_that_stood_still_while_nobody_listened_is_found(self):
        before = came(A, 0, 1)[0]
        self.assertEqual(look.went_on(before, came(A, 50_000, 1, 50_000)[0], A), (None, 50_000))
        for later in [came(A, 49_999, 1, 50_000)[0], came(A, 0, 1, 50_000)[0], came(B, 50_000, 1, 50_000)[0]]:
            self.assertIsNotNone(look.went_on(before, later, A)[0])


class Outputs(unittest.TestCase):
    def test_a_track_is_heard_at_its_place_and_another_one_isnt(self):
        a, b = came(A, 0, 300), came(B, 0, 300)
        out = went(400, room=[(A, 0.5), (B, 0.5)], phones=[(B, 0.5)])
        for part, delay in look.heard(out, b, B, look.PHONES, 0.5):
            self.assertGreater(part, 0.99)
            self.assertAlmostEqual(delay, look.DELAY, delta=2)
        for part, _ in look.heard(out, a, A, look.PHONES, 0.5):
            self.assertLess(part, 0.1)
        for came_in, track in [(a, A), (b, B)]:
            for part, delay in look.heard(out, came_in, track, look.ROOM, 0.5):
                self.assertGreater(part, 0.6)
                self.assertAlmostEqual(delay, look.DELAY, delta=2)

    def test_a_leak_of_16_db_less_is_found(self):
        out = went(400, room=[(B, 0.5), (A, 0.08)])
        for part, _ in look.heard(out, came(A, 0, 300), A, look.ROOM, 0.5):
            self.assertGreater(part, 0.1)

    def test_an_output_that_plays_from_another_place_is_found(self):
        b = came(B, 0, 300)
        for _, delay in look.heard(went(400, room=[(B, 0.5)], delay=look.DELAY + 200), b, B, look.ROOM, 0.5):
            self.assertAlmostEqual(delay, look.DELAY + 200, delta=2)
        for part, _ in look.heard(went(400, room=[(B, 0.5)], delay=look.DELAY + 2000), b, B, look.ROOM, 0.5):
            self.assertLess(part, 0.1)

    def test_a_hole_of_the_card_is_stepped_over(self):
        out = went(400, room=[(B, 0.5)])
        del out[190]
        for part, delay in look.heard(out, came(B, 0, 300), B, look.ROOM, 0.5):
            self.assertGreater(part, 0.99)
            self.assertAlmostEqual(delay, look.DELAY, delta=2)
        with self.assertRaises(ValueError):
            look.heard(out[::2], came(B, 0, 300), B, look.ROOM, 0.5)

    def test_a_block_that_the_card_got_late_changes_nothing(self):
        out, b = went(400, room=[(B, 0.5)]), came(B, 0, 300)
        # The first one of the stretch that is looked at.
        first = next(i for i, block in enumerate(out) if block.at >= 0.5)
        out[first] = out[first]._replace(at=out[first].at + 0.003)
        for _, delay in look.heard(out, b, B, look.ROOM, 0.5):
            self.assertAlmostEqual(delay, look.DELAY, delta=2)
        # When all of them are late, the output is.
        later = [block._replace(at=block.at + 0.003) for block in out]
        for _, delay in look.heard(later, b, B, look.ROOM, 0.5):
            self.assertAlmostEqual(delay, look.DELAY + 144, delta=2)

    def test_what_gets_out_after_a_freeze_is_found(self):
        silent, sound = bytes(BLOCK * 16), struct.pack("<f", 0.5) + bytes(BLOCK * 16 - 4)
        # The mixer stood still from 1 s to 1.15 s.
        ready = look.Block(0, 1.151, BLOCK, True, sound, 0.9999)
        quiet = [look.Block(i, 1.15 + i * 0.0027, BLOCK, False, silent, 1.15 + i * 0.0027) for i in range(1, 50)]
        self.assertEqual(look.loud(quiet, 1.15, 1.3), (0, 49, 0))
        # Ready before the freeze: nobody can say anything about it.
        self.assertEqual(look.loud([ready, *quiet], 1.15, 1.3), (0, 50, 1))
        # Made after it: that is what may never happen.
        self.assertEqual(look.loud([ready._replace(begun=1.1501), *quiet], 1.15, 1.3), (1, 50, 0))

    def test_one_dead_side_is_found(self):
        out = []
        for block in went(400, phones=[(B, 0.5)]):
            numbers = array("f", block.sound)
            numbers[3::4] = array("f", bytes(4 * block.count))
            out.append(block._replace(sound=numbers.tobytes()))
        left, right = look.heard(out, came(B, 0, 300), B, look.PHONES, 0.5)
        self.assertGreater(left[0], 0.99)
        self.assertEqual(right, (0.0, None))
        self.assertEqual(look.quietest(look.during(out, 0.1, 1), look.PHONES), 0)

    def test_a_deck_that_stood_still_is_late(self):
        whole = came(B, 0, 300)
        self.assertAlmostEqual(look.pace(whole), 0, delta=0.001)
        later = [*whole[:100], *(one._replace(at=one.at + 0.05) for one in whole[100:])]
        self.assertIsNone(look.in_a_row(later, B)[0])
        self.assertAlmostEqual(look.pace(later), 0.05, delta=0.001)

    def test_what_the_card_left_out_is_counted(self):
        out = went(10)
        self.assertEqual(look.left_out(out), [])
        self.assertEqual(look.left_out(out[:3] + out[5:]), [(out[2].at, 2)])

    def test_a_missing_block_is_only_excused_when_the_mixer_was_woken_up_too_late(self):
        out = went(200)
        del out[100]
        at = out[99].at
        told = lambda left_out=0, late=0, overslept=0: {"left_out": left_out, "late": late, "overslept": overslept}
        for said, right in [
            ([(0, told()), (0.5, told(1, 0, 1))], 1),
            # What was there before says nothing about this time.
            ([(0, told(3, 1, 2)), (0.5, told(4, 1, 3))], 1),
            # The mixer needed too long itself: for this block, or for another one in the same time.
            ([(0, told()), (0.5, told(1))], 0),
            ([(0, told()), (0.5, told(1, 1, 1))], 0),
            ([(0, told()), (0.2, told()), (0.4, told(1)), (0.5, told(1))], 0),
            # Nobody asked before it, or after it.
            ([(at, told()), (0.5, told(1, 0, 1))], 0),
            ([(0, told()), (0.3, told(1, 0, 1))], 0),
        ]:
            self.assertEqual(look.overslept(out, said, at - 0.1, 0.4), right, said)
        said = [(0, told()), (0.5, told(1, 0, 1))]
        self.assertEqual(look.overslept(out, said, at + 0.01, 0.4), 0)
        self.assertEqual(look.overslept(out, said, 0, at - 0.01), 0)

    def test_one_quiet_block_is_a_gap(self):
        out = look.during(went(200, phones=[(B, 0.5)]), 0.1, 1)
        self.assertGreater(look.quietest(out, look.PHONES), 0.8)
        out[50] = out[50]._replace(sound=bytes(len(out[50].sound)))
        self.assertLess(look.quietest(out, look.PHONES), 0.1)

    def test_the_smallest_number_isnt_silence(self):
        silent = look.Block(0, 0, 2, True, bytes(32), 0)
        self.assertTrue(look.is_silent(silent))
        self.assertTrue(look.is_silent(silent._replace(sound=struct.pack("<8f", *[-0.0] * 8))))
        self.assertFalse(look.is_silent(silent._replace(sound=struct.pack("<8f", 0, 0, 0, 0, 1e-38, 0, 0, 0))))


class Freezes(unittest.TestCase):
    class Mixer:
        """Freezes that last as long as somebody wants. Nothing else happens, and no time goes by."""

        def __init__(self, lasts):
            self.now, self.lasts = 0.0, list(lasts)

        def freeze(self):
            pass

        def turn(self, **_):
            pass

        def thaw(self):
            self.now += self.lasts.pop(0) - 0.15

        def sleep(self, seconds):
            self.now += seconds

    def freezes(self, lasts):
        mixer = self.Mixer(lasts)
        with mock.patch("run.now", lambda: mixer.now), mock.patch("run.time.sleep", mixer.sleep):
            return tuple(map(len, run.short_freezes(mixer)))

    def test_only_a_freeze_that_was_short_enough_counts(self):
        self.assertEqual(self.freezes([0.151] * 4), (4, 0))
        self.assertEqual(self.freezes([0.25, 0.151, 0.198, 0.151, 0.151, 0.151]), (4, 2))
        self.assertEqual(self.freezes([0.25] * 20), (0, 20))

    def test_a_computer_that_is_too_busy_for_a_short_freeze_is_no_fault(self):
        for count, open_ones in [(0, 2), (1, 1), (3, 1), (4, 0)]:
            asked, results = [], run.Results()
            with contextlib.redirect_stdout(io.StringIO()):
                run.check_short(results, [(n, n + 0.15, n + 0.6) for n in range(count)], *[lambda what, when: asked.append(when)] * 2)
            self.assertEqual([line["right"] for line in results.lines], [None] * open_ones, count)
            # What can be judged is judged, and never without a moment to look at.
            self.assertEqual(list(map(len, asked)), [count] * (2 - open_ones))


class Judged(unittest.TestCase):
    """Each moment has a delay in ms, or None when the track isn't heard there."""

    def judged(self, heard, late=()):
        def judge(moments):
            found = [heard[moment] for moment in moments]
            return None not in found and max(found) - min(found) <= 3, str(found)

        return run.judged(judge, list(range(len(heard))), lambda moment: 2 if moment in late else 0)

    def test_only_a_moment_that_the_computer_disturbed_is_excused(self):
        self.assertEqual(self.judged([22, 22, 22]), (True, "[22, 22, 22]"))
        self.assertEqual(self.judged([22, 23, 22], late=[1])[0], True)
        self.assertEqual(self.judged([22, None, 22])[0], False)
        self.assertEqual(self.judged([22, None, 22], late=[1])[0], None)
        self.assertEqual(self.judged([22, 27, 22], late=[1])[0], None)
        self.assertEqual(self.judged([None], late=[0])[0], None)

    def test_a_fault_at_another_moment_stays_a_fault(self):
        self.assertEqual(self.judged([22, None, None], late=[1]), (False, "[22, None]"))
        self.assertEqual(self.judged([22, None, 27], late=[1]), (False, "[22, 27]"))
        self.assertEqual(self.judged([22, None, 22], late=[0, 2]), (False, "[None]"))


class Files(unittest.TestCase):
    def test_an_entry_that_a_crash_cut_is_left_out(self):
        entry = lambda n, sound: struct.pack("<4Q", 1, n, len(sound) // FRAME, 2_000_000_000) + sound
        with tempfile.TemporaryDirectory() as folder:
            path = os.path.join(folder, "a")
            whole = entry(0, bytes(16)) + entry(2, bytes(24))
            for cut, count in [(len(whole), 2), (len(whole) - 1, 1), (32 + 16 + 5, 1), (47, 0), (0, 0)]:
                with open(path, "wb") as file:
                    file.write(whole[:cut])
                found = look.pieces(path, 10.0)
                self.assertEqual(len(found), count, cut)
            with open(path, "wb") as file:
                file.write(whole)
            self.assertEqual([(one.number, one.count, one.at) for one in look.pieces(path, 10.0)], [(0, 2, 12.0), (2, 3, 12.0)])


if __name__ == "__main__":
    unittest.main()
