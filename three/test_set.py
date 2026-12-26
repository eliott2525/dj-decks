#!/usr/bin/env python3
"""`set.py` must notice what goes wrong. The first tests give its verdict evenings that somebody wrote down, with one known
fault each, and start nothing. The other ones play small sets with the real programs, and need `set.py --build` before."""

import json
import os
import socket
import subprocess
import sys
import tempfile
import threading
import time
import unittest
from types import SimpleNamespace

sys.dont_write_bytecode = True

import set as player
import small
import verdict
import watch
from guard import Guard
from hands import Hands
from set import BEFORE, HERE, SETS, Set, reports

# Names, for the evenings that nobody plays.
SONGS = {"A": ["one", "two"], "B": ["three", "four"]}

WHOLE = "The set came to its end, and no program ended or stood still by itself"


def evening(plan, mixer_says=True):
    """The events of a set that went as it should. Two failures may only be at the same time when one of them is `hands` or
    concerns the mixer."""
    end = plan["seconds"]
    events = [{"at": 0, "what": "set"}, {"at": -2.0, "what": "starts", "who": "mixer", "life": 1}]
    for who, lives in plan["lives"].items():
        for number, life in enumerate(lives, 1):
            events.append({"at": life["at"] - 0.1, "what": "starts", "who": who, "life": number})
            how = "end" if life["until"] == end else "crash"
            events.append({"at": life["until"], "what": "ends", "who": who, "life": number, "how": how, "code": 0 if how == "end" else -9})
    connections, losses, mixer = {"A": 1, "B": 1}, 0, 1
    at = 0.2
    failures = plan["failures"]
    for number, one in enumerate(failures):
        begin, over = one["at"], one["at"] + one["lasts"]
        events += [{"at": begin, "what": "fails", "failure": number}, {"at": begin + 0.002, "what": "failed", "failure": number, "proof": True}]
        if one["what"] != "crash":
            events += [{"at": over, "what": "mends", "failure": number}, {"at": over + 0.001, "what": "mended", "failure": number}]
    done = set()
    while at < end:
        states, says, card = {"A": "playing", "B": "playing"}, [], "running"
        for number, one in enumerate(failures):
            begin, over = one["at"], one["at"] + one["lasts"]
            if one["who"] == "mixer":
                if one["what"] == "crash" and at >= over and number not in done:
                    # The new one has counted nothing yet.
                    events += [{"at": begin + 0.01, "what": "ends", "who": "mixer", "life": mixer, "how": "crash", "code": -9},
                               {"at": over, "what": "starts", "who": "mixer", "life": mixer + 1}]
                    mixer, connections, losses = mixer + 1, {"A": 1, "B": 1}, 0
                    done.add(number)
                continue
            if one["what"] in ("crash", "freeze", "cable") and begin + 0.1 <= at < over + 0.05:
                states[one["who"]] = "stopped"
                other = "B" if one["who"] == "A" else "A"
                says.append(f"Player {one['who']} sends nothing any more. Player {other} isn't touched by it.")
            if one["what"] in ("card", "card_stalls") and begin + 0.2 <= at < over + 0.05:
                card, says = "gone", ["The sound card of the mixer is gone. Neither player can be heard until it is back."]
                losses += number not in done
                done.add(number)
            if one["what"] in ("crash", "cable") and at >= over and number not in done:
                connections[one["who"]] += 1
                done.add(number)
        players = [{"state": states[who], "stops": connections[who] - 1, "connections": connections[who], "jumps": 0} for who in "AB"]
        look = {"open": True, "card": card, "losses": losses, "late": 0, "left_out": 0, "closed": 0, "not_saved": 0,
                "players": players, "says": says if mixer_says else []}
        # Nobody asks the mixer while the hands are away, and it answers nobody while it is away itself.
        if not any((one["what"] == "hands" or one["who"] == "mixer") and one["at"] <= at < one["at"] + one["lasts"] + 0.02 for one in failures):
            events.append({"at": round(at, 3), "what": "seen", "life": mixer, "look": look})
        at += 0.05
    events += [{"at": one["at"] + one["lasts"] + 0.01, "what": "told", "number": 2} for one in failures if one["what"] == "hands"]
    events.append({"at": end + 0.1, "what": "ends", "who": "mixer", "life": mixer, "how": "end", "code": 0})
    events.append({"at": end + 0.1, "what": "end", "whole": True})
    return sorted(events, key=lambda event: event["at"])


def wrong(plan, events, **more):
    """The checks that didn't say yes, by their first words, with what they said."""
    return {check.what: check for check in verdict.judge(plan, events, **more)[1] if check.right is not True}


class Verdicts(unittest.TestCase):
    PLAN = small.plan(SONGS, 60, small.failure(10, "crash", "A"), small.failure(20, "cable", "B"), small.failure(30, "card", None),
                      small.failure(40, "freeze", "A"), small.failure(50, "stick", "B"))

    def assertWrong(self, what, events, right=False, plan=None, **more):
        found = wrong(plan or self.PLAN, events, **more)
        self.assertEqual([(name, check.right) for name, check in found.items()], [(what, right)], found)
        return found[what].measured

    def seen(self, events, since, until):
        return [event for event in events if event["what"] == "seen" and since <= event["at"] < until]

    GAP = "Nothing was missing that nobody had planned"

    def test_a_player_that_is_away_excuses_no_lost_block(self):
        plan = small.plan(SONGS, 60, small.failure(10, "cable", "A", 30))
        for change in ({"left_out": 7}, {"late": 1}, {"losses": 1}):
            events = evening(plan)
            for event in self.seen(events, 20, 61):
                event["look"].update(change)
            self.assertWrong(self.GAP, events, plan=plan)
        for change, text in [({"card": "gone"}, "the sound card"), ({"open": False}, "the outputs")]:
            events = evening(plan)
            for event in self.seen(events, 20, 24):
                event["look"].update(change)
            self.assertIn(text, self.assertWrong(self.GAP, events, plan=plan))
        # A card that was planned to be away does.
        plan = small.plan(SONGS, 60, small.failure(10, "card", None, 30))
        events = evening(plan)
        for event in self.seen(events, 20, 61):
            event["look"]["left_out"] = 7
        self.assertEqual(wrong(plan, events), {})

    def test_a_player_that_needs_time_to_end(self):
        plan = small.plan(SONGS, 60)
        for since, right in [(59.99, True), (58.5, False)]:
            events = [event for event in evening(plan) if event["at"] < 60]
            for event in self.seen(events, since, 60):
                event["look"]["players"][1] |= {"state": "stopped", "stops": 1}
            look = next(event for event in reversed(events) if event["what"] == "seen")["look"]
            look = {**look, "players": [look["players"][0], {**look["players"][1], "state": "stopped", "stops": 1}]}
            events += [{"at": 60.02, "what": "seen", "life": 1, "look": look}]
            events += [{"at": 60.09, "what": "ends", "who": who, "life": 1, "how": "end", "code": 0} for who in ("A", "B", "mixer")]
            events.append({"at": 60.1, "what": "end", "whole": True})
            self.assertEqual(wrong(plan, events) == {}, right, since)

    def test_a_short_standstill_excuses_no_long_silence(self):
        stands = lambda at, late=0.0051: {"at": at, "what": "stands", "cpu": 0, "late": late}
        plan = small.plan(SONGS, 60)
        for long, right in [(0.2, None), (0.6, False), (4.9, False)]:
            events = [*evening(plan), stands(29.9)]
            for event in self.seen(events, 30, 30 + long):
                event["look"]["players"][1]["state"] = "stopped"
            self.assertWrong(self.GAP, events, right=right, plan=plan)
        # The same after a repair.
        plan = small.plan(SONGS, 60, small.failure(20, "cable", "B", 2))
        for late, right in [(0.0051, False), (4.0, None)]:
            events = [*evening(plan), stands(26.5, late)]
            for event in self.seen(events, 22, 26.8):
                event["look"]["players"][1]["state"] = "stopped"
            found = wrong(plan, events)
            self.assertEqual(found["After each repair, everything is there again"].right, right, found)

    def test_the_mixer_says_something_untrue(self):
        plan = small.plan(SONGS, 60)
        for line in ("Player A sends nothing any more. Player B isn't touched by it.", "Player B is coming.", "The outputs are closed until the controls",
                     "Neither player sends anything any more.", "The sound card of the mixer is gone. Neither player can be heard until it is back."):
            events = evening(plan)
            for event in self.seen(events, 20, 20.1):
                event["look"]["says"] = [line]
            self.assertIn(line, self.assertWrong("What the mixer says is true", events, plan=plan))

    def test_a_thread_of_a_player_that_waits_excuses_only_this_player(self):
        plan = small.plan(SONGS, 60)
        found = verdict.Evening(plan, [*evening(plan), {"at": 30.0, "what": "waits", "who": "A", "late": 0.009}])
        self.assertEqual([found.slowed("A", 30, 30), found.slowed("B", 30, 30), found.slowed("A", 40, 40), found.lost_a_block(30.01)], ["busy", None, None, None])

    def test_a_player_that_needs_too_long_to_begin(self):
        plan = small.plan(SONGS, 60)
        events = evening(plan)
        for event in self.seen(events, 0, 4.8):
            event["look"]["players"][1]["state"] = "coming"
        self.assertIn("player B was missing", self.assertWrong(self.GAP, events, plan=plan))

    def test_an_evening_as_it_should_be(self):
        self.assertEqual(wrong(self.PLAN, evening(self.PLAN)), {})
        text = verdict.table(verdict.judge(self.PLAN, evening(self.PLAN))[0])
        self.assertIn("Player A crashes, for 0.90 s", text)
        self.assertIn("0.10 s later the mixer says: Player A sends nothing", text)

    def test_a_failure_that_never_happens(self):
        for number in range(5):
            events = [event for event in evening(self.PLAN) if event.get("failure") != number]
            found = wrong(self.PLAN, events)
            self.assertIn("Every planned failure really happened", found, number)
        # The mixer has never lost the card, although somebody told it.
        events = evening(self.PLAN)
        events[[event.get("failure") == 2 and event["what"] == "failed" for event in events].index(True)]["proof"] = None
        for event in self.seen(events, 0, 61):
            event["look"].update(card="running", losses=0, says=[line for line in event["look"]["says"] if "card" not in line])
        self.assertIn("The sound card is gone", self.assertWrong("Every planned failure really happened", events))

    def test_a_gap_that_nobody_had_planned(self):
        for change, text in [
            (lambda look: look["players"][1].update(state="late"), "player B was missing"),
            (lambda look: look.update(card="gone"), "the sound card was missing"),
            (lambda look: look.update(open=False), "the outputs was missing"),
            (lambda look: look.update(left_out=1), "the card got no block"),
            (lambda look: look["players"][0].update(jumps=1), "player A lost pieces"),
        ]:
            events = evening(self.PLAN)
            change(self.seen(events, 45, 60)[0]["look"])
            said = self.assertWrong("Nothing was missing that nobody had planned", events)
            self.assertIn("0:45.0 " + text, said)
            # The same, but the computer stood still just then.
            events.append({"at": 44.99, "what": "stands", "cpu": 0, "late": 0.02})
            self.assertWrong("Nothing was missing that nobody had planned", events, right=None)

    def test_the_other_player_isnt_excused(self):
        events = evening(self.PLAN)
        self.seen(events, 10.5, 11)[0]["look"]["players"][1]["state"] = "late"
        self.assertIn("player B", self.assertWrong("Nothing was missing that nobody had planned", events))

    def test_a_player_that_comes_back_late_or_never(self):
        for until, text in [(23.5, "not back after 2.5 s"), (99, "it never came back")]:
            events = evening(self.PLAN)
            for event in self.seen(events, 21, until):
                event["look"]["players"][1]["state"] = "stopped"
            found = wrong(self.PLAN, events)
            self.assertIn(text, found["After each repair, everything is there again"].measured)

    def test_a_cable_that_is_out_until_the_end(self):
        plan = small.plan(SONGS, 30, small.failure(20, "cable", "A", 10))
        for state, right in [("stopped", True), ("playing", False)]:
            events = evening(plan)
            for event in self.seen(events, 20, 31):
                event["look"]["players"][0].update(state=state, stops=1, connections=1)
            found = verdict.judge(plan, events)[1][1]
            self.assertEqual(found.right, right, found)

    def test_a_mixer_that_wakes_up_while_nobody_hears_the_hands(self):
        hands, freeze = small.failure(10, "hands", None, 8), small.failure(12, "freeze", "mixer")
        for failures, until, right in [([hands, freeze], 18.2, True), ([hands, freeze], 20, False), ([hands], 18.2, False)]:
            plan = small.plan(SONGS, 30, *failures)
            events = evening(plan) + [{"at": 18.0, "what": "told", "number": 2}]
            for event in self.seen(events, 13, until):
                event["look"]["open"] = False
            self.assertEqual(wrong(plan, sorted(events, key=lambda event: event["at"])) == {}, right, failures)

    def test_what_fails_and_comes_back_while_nobody_could_ask(self):
        apart = small.failure(30, "cable", "B")
        for kind, who in [("crash", "A"), ("freeze", "A"), ("cable", "A"), ("card", None), ("card_stalls", None)]:
            # It begins and ends while the hands are away, before them, or after them.
            for at, lasts in [(12, 1), (9.7, 1), (9.7, 9), (17.8, 2), (5, 20)]:
                plan = small.plan(SONGS, 40, small.failure(10, "hands", None, 8), small.failure(at, kind, who, lasts), apart)
                self.assertEqual(wrong(plan, evening(plan)), {}, (kind, at, lasts))
            # When it goes on, the mixer has to say it once somebody can ask again.
            plan = small.plan(SONGS, 40, small.failure(10, "hands", None, 8), small.failure(12, kind, who, 10))
            self.assertWrong("The mixer says what is missing", evening(plan, mixer_says=False), plan=plan)

    def test_a_card_that_comes_back_while_nobody_hears_the_hands(self):
        # The mixer closes its outputs until the hands are back, when its card was away for 0.1 s. A shorter time closes nothing.
        for kind, lasts, closed, right in [("card", 1, 18.2, True), ("card_stalls", 0.12, 18.2, True), ("card_stalls", 0.05, 0, True),
                                           ("card_stalls", 0.05, 18.2, False), ("card", 1, 20, False)]:
            plan = small.plan(SONGS, 40, small.failure(10, "hands", None, 8), small.failure(12, kind, None, lasts), small.failure(30, "card", None))
            events = evening(plan)
            for event in self.seen(events, 18, closed):
                event["look"]["open"] = False
            self.assertEqual(wrong(plan, events) == {}, right, (kind, lasts, closed))

    def test_hands_that_are_away_hide_no_player(self):
        A, B = 0, 1
        # Player, from when to when it is silent, and which check says it.
        for player, since, until, what in [
            (A, 13, 22, "After each repair, everything is there again"),  # it doesn't come back when somebody asks again
            (A, 6, 10, "After each repair, everything is there again"),  # nor before the hands went away, 4 s later
            (B, 18, 22, self.GAP),  # the other one is away, and nothing of it had failed
        ]:
            cable = small.failure(12 if since == 13 else 5, "cable", "A")
            plan = small.plan(SONGS, 40, small.failure(10, "hands", None, 8), cable, small.failure(30, "cable", "B"))
            events = evening(plan)
            for event in self.seen(events, since, until):
                event["look"]["players"][player]["state"] = "stopped"
            self.assertIn(what, wrong(plan, events), (player, since))
        # The mixer has counted a gap of B, which nothing of the plan explains.
        plan = small.plan(SONGS, 40, small.failure(10, "hands", None, 8), small.failure(12, "cable", "A"), small.failure(30, "cable", "A"))
        events = evening(plan)
        for event in self.seen(events, 18, 41):
            event["look"]["players"][B]["stops"] += 1
        self.assertWrong(self.GAP, events, plan=plan)

    def test_a_mixer_that_is_away_when_the_hands_come_back(self):
        # It has nothing to say about a cable then, and nobody can know any more whether a short one was out.
        for at, lasts, unseen in [(9, 9, False), (9, 1, True)]:
            for kind, since, away in [("crash", 9.6, 1), ("freeze", 13.5, 3), ("crash", 13, 3.5)]:
                hands, cable = small.failure(8, "hands", None, 6), small.failure(at, "cable", "A", lasts)
                plan = small.plan(SONGS, 40, hands, cable, small.failure(since, kind, "mixer", away), small.failure(30, "cable", "B"))
                events = evening(plan)
                for event in self.seen(events, since, at + lasts):
                    event["look"]["says"] = ["Player A hasn't come yet."] if kind == "crash" else event["look"]["says"]
                found = wrong(plan, events)
                self.assertNotIn("The mixer says what is missing", found, (at, kind))
                if unseen and since + away > 15:
                    self.assertNotIn("Every planned failure really happened", found, (at, kind))
        # Alone, it still has to say it as soon as somebody asks again.
        plan = small.plan(SONGS, 40, small.failure(8, "hands", None, 6), small.failure(9, "cable", "A", 9))
        self.assertWrong("The mixer says what is missing", evening(plan, mixer_says=False), plan=plan)

    def test_what_a_player_did_while_nobody_could_ask_is_counted(self):
        # One failure explains one gap and one new connection of its own player, and no more.
        for kind, who, count, more, right in [
            ("cable", "A", "stops", 0, True), ("cable", "A", "stops", 1, False), ("cable", "A", "connections", 5, False),
            ("cable", "A", "jumps", 1, False), ("freeze", "A", "connections", 1, False),
            ("card_stalls", None, "stops", 1, True), ("card_stalls", None, "connections", 1, False),
            ("freeze", "mixer", "jumps", 1, True), ("freeze", "mixer", "jumps", 2, False),
        ]:
            plan = small.plan(SONGS, 40, small.failure(10, "hands", None, 8), small.failure(12, kind, who, 1), small.failure(30, "cable", "B"))
            events = evening(plan)
            for event in self.seen(events, 18, 41):
                event["look"]["players"][0][count] += more
            self.assertEqual(self.GAP not in wrong(plan, events), right, (kind, who, count, more))

    def restless(self, plan, stands, unseen, count="left_out", more=1):
        """The card misses a block at each of these moments. The computer was seen standing still at the first ones only."""
        events = evening(plan) + [{"at": at, "what": "stands", "cpu": 0, "late": 0.006} for at in stands]
        for event in events:
            if event["what"] == "seen":
                event["look"][count] += sum(at <= event["at"] for at in stands) + more * sum(at <= event["at"] for at in unseen)
        return sorted(events, key=lambda event: event["at"])

    def judged(self, plan, events, what, at, lasts):
        """What the verdict says when the judge has found this in the same evening."""
        judge = {"what": what, "right": False, "measured": "", "at": at, "lasts": lasts}
        found = {"lives": [{"folder": "mixer-1", "right": True, "blocks": 1, "different": 0, "odd": 0}], "judge": {"later": 60.0, "checks": [judge]}, "players": []}
        return verdict.replayed(found, verdict.Evening(plan, events))[-1].right

    def test_a_block_that_is_lost_once_on_a_restless_computer(self):
        plan = small.plan(SONGS, 60 * verdict.MINUTES)
        # Once in each of so many minutes.
        stands, block = [60 * minute + 10.01 for minute in range(verdict.MINUTES)], 128 / 48_000
        for count in ("left_out", "late"):
            found = self.assertWrong(self.GAP, self.restless(plan, stands, [42.01], count), None, plan)
            # What nobody can explain is told first.
            self.assertTrue(found.startswith("0:42.0 "), found)
            self.assertIn("stood still all the time", found.split(";")[0])
        found = self.assertWrong(self.GAP, self.restless(plan, stands[1:], [42.01]), False, plan)
        self.assertTrue(found.startswith("0:42.0 ") and "still" not in found.split(";")[0], found)
        for some, unseen, more in [
            # A quiet computer, many of them within one minute, a second one, and three blocks at once.
            ([], [42.01], 1), ([10.01 + number / 5 for number in range(100)], [42.01], 1), (stands, [42.01, 52.01], 1), (stands, [42.01], 3),
        ]:
            self.assertWrong(self.GAP, self.restless(plan, some, unseen, more=more), False, plan)
        # A computer that stood still in at least half of a short set. That set ends with 4 anyway.
        short = small.plan(SONGS, 20)
        for each, unseen, right in [(0.5, [12.26], None), (0.5, [12.26, 14.26], False), (2.5, [11.26], False)]:
            often = [0.01 + number * each for number in range(int(20 / each))]
            self.assertIs(wrong(short, self.restless(short, often, unseen))[self.GAP].right, right, (each, unseen))
        # The judge has heard the same block, and no other one.
        events = self.restless(plan, stands, [42.01])
        for at, lasts, right in [([42.0], block, None), ([42.0], 2 * block, False), ([41.99, 42.0], block, False), ([43.0], block, False), ([70.01, 42.0], block, None)]:
            self.assertIs(self.judged(plan, events, verdict.BLOCKS, at, [lasts] * len(at)), right, (at, lasts))
        self.assertIs(self.judged(plan, self.restless(plan, stands[1:], [42.01]), verdict.BLOCKS, [42.0], [block]), False)

    def test_a_standstill_while_nobody_asked_explains_only_its_own_block(self):
        plan = small.plan(SONGS, 60, small.failure(10, "hands", None, 30))
        events = self.restless(plan, [11.01], [35.01])
        for at, right in [(11.0, None), (35.0, False)]:
            self.assertIs(self.judged(plan, events, verdict.BLOCKS, [at], [128 / 48_000]), right, at)
        # What is lost after they are back has another reason.
        self.assertWrong(self.GAP, self.restless(plan, [11.01], [40.51]), False, plan)

    def test_the_mixer_knows_that_it_was_woken_up_too_late(self):
        plan = small.plan(SONGS, 60)
        # What the mixer has counted since these moments. Nobody saw the computer stand still.
        def counted(*news):
            events = evening(plan)
            for event in events:
                if event["what"] == "seen":
                    event["look"]["overslept"] = 0
                    for since, counts in news:
                        for name, more in counts.items():
                            event["look"][name] += more if event["at"] >= since else 0
            return events

        one = {"left_out": 1, "overslept": 1}
        for news, right in [
            ([(20, one)], None), ([(20, {"late": 1, "overslept": 1})], None), ([(20, {"left_out": 2, "late": 1, "overslept": 3})], None),
            # The reason can be read one answer earlier, and never later.
            ([(20, {"overslept": 1}), (20.05, {"left_out": 1})], None),
            ([(20, {"left_out": 1}), (20.05, {"overslept": 1})], False),
            # It explains no other block.
            ([(20, one), (30, {"late": 1})], False), ([(20, {"left_out": 2, "overslept": 1})], False),
        ]:
            self.assertWrong(self.GAP, counted(*news), right, plan)
        # The judge has found the same block, or more than the mixer has counted.
        for at, lasts, right in [([20.0], 0.0027, None), ([20.0], 0.0054, False), ([19.99, 20.0], 0.0027, False), ([30.0], 0.0027, False)]:
            self.assertIs(self.judged(plan, counted((20, one)), verdict.BLOCKS, at, [lasts] * len(at)), right, (at, lasts))

    def test_a_computer_that_was_busy(self):
        plan = small.plan(SONGS, 20, small.failure(10, "busy", None, 2))
        for used, right in [(20.0, True), (0.1, False)]:
            events = evening(plan)
            next(event for event in events if event["what"] == "mended")["used"] = used
            self.assertEqual(verdict.judge(plan, events)[1][1].right, right)

    def test_a_computer_that_had_no_time_at_all(self):
        events = evening(self.PLAN) + [{"at": at / 2, "what": "stands", "cpu": 0, "late": 0.006} for at in range(120)]
        self.assertIn("in 99.5% of the set", self.assertWrong("The computer had time for them", events, right=None))

    def test_a_mixer_that_says_nothing(self):
        self.assertIn("Player A crashes", self.assertWrong("The mixer says what is missing", evening(self.PLAN, mixer_says=False)))

    def test_a_set_that_was_stopped(self):
        events = [event for event in evening(self.PLAN) if event["at"] < 55]
        events += [{"at": 55, "what": "wrong", "why": "Player A ended with 101."}, {"at": 55, "what": "end", "whole": False}]
        self.assertIn("101", self.assertWrong(WHOLE, events))

    # What a player says when all was well.
    REPORT = {"late": {"events": [], "blocks": 0, "presses": 0, "hands": 0, "stood_still_ms": 0.0}, "missing_frames": 0,
              "memory": {"allocations": 0}, "sound": {"broken": 0}, "card_errors": {"xruns": 0, "other": 0}}
    ENDED = "Each program ended as it should, and no player says that something was wrong"

    def ended(self, plan, *odd, stands=(), waits=(), mount=None, **said):
        """An evening in which these ended with another code, (who, life, code), and with a change in what B says at its last end.
        The report of a player that ended with 2 is lost."""
        events = [*evening(plan), *({"at": at, "what": "stands", "cpu": 0, "late": late} for at, late in stands)]
        events += [{"at": at, "what": "waits", "who": who, "late": late} for at, who, late in waits]
        next(one for one in events if one["what"] == "set")["mount"] = mount
        ends = {(one["who"], one["life"]): one for one in events if one["what"] == "ends"}
        for who, life, code in odd:
            ends[who, life]["code"] = code
        reports = {key: self.REPORT for key, one in ends.items() if one["how"] == "end" and one["who"] != "mixer"}
        reports |= {(who, life): None for who, life, code in odd if code in (2, 101)}
        last = max(life for who, life in reports if who == "B")
        reports["B", last] = reports["B", last] and {**self.REPORT, **said}
        return wrong(plan, events, reports=reports)

    def test_how_a_program_ended(self):
        plan = small.plan(SONGS, 60)
        self.assertEqual(self.ended(plan), {})
        for who, life, code in [("A", 1, 101), ("mixer", 1, -11), ("mixer", 1, 1), ("B", 1, 2), ("A", 1, 1), ("B", 1, -6)]:
            found = self.ended(plan, (who, life, code))
            self.assertEqual([(what, one.right) for what, one in found.items()], [(self.ENDED, False)], (who, code))
        # It was gone before anybody crashed it.
        plan = small.plan(SONGS, 60, small.failure(20, "crash", "A"))
        self.assertIn("before anybody ended it", self.ended(plan, ("A", 1, 1))[self.ENDED].measured)

    def test_a_report_that_is_lost(self):
        # The disk was full at the end, or only before that.
        for at, lasts, mount, right in [(50, 20, True, True), (20, 5, True, False), (20, 5, False, True)]:
            found = self.ended(small.plan(SONGS, 60, small.failure(at, "disk", None, lasts)), ("B", 1, 2), mount=mount)
            self.assertEqual(self.ENDED not in found, right, (at, mount, found))
        found = self.ended(small.plan(SONGS, 60, small.failure(50, "disk", None, 20)), ("B", 1, 101), mount=True)
        self.assertIs(found[self.ENDED].right, False)

    def test_what_a_player_says_about_itself(self):
        plan = small.plan(SONGS, 60)
        for change in ({"missing_frames": 3}, {"memory": {"allocations": 1}}, {"sound": {"broken": 1}}, {"card_errors": {"xruns": 0, "other": 1}}):
            self.assertIs(self.ended(plan, ("B", 1, 1), **change)[self.ENDED].right, False, change)
        late = lambda **change: {**self.REPORT["late"], **change}
        # Its sound can only have stood still when somebody was slow in this life.
        slow, code = late(stood_still_ms=12.5), ("B", 1, 1)
        self.assertIs(self.ended(plan, code, late=slow)[self.ENDED].right, False)
        self.assertIsNone(self.ended(plan, code, late=slow, stands=[(30.0, 0.006)])[self.ENDED].right)
        self.assertEqual(self.ended(small.plan(SONGS, 60, small.failure(20, "freeze", "B")), code, late=slow), {})
        self.assertIs(self.ended(small.plan(SONGS, 60, small.failure(20, "freeze", "A")), code, late=slow)[self.ENDED].right, False)
        # A press alone has 1 ms to spare. A thread of this player has to have waited for that, in the same life.
        plan = small.plan(SONGS, 60, small.failure(20, "crash", "B"))
        press = lambda *waits, **stands: self.ended(plan, ("B", 2, 1), late=late(presses=1), waits=waits, **stands)[self.ENDED].right
        self.assertIsNone(press((21.1, "B", 0.0012)))
        self.assertIsNone(press(stands=[(21.1, 0.003)]))
        for waits in [], [(21.1, "B", 0.0009)], [(21.1, "A", 0.0012)], [(19.0, "B", 0.0012)]:
            self.assertIs(press(*waits), False, waits)
        self.assertIs(self.ended(plan, ("B", 2, 1), late=slow, waits=[(21.1, "B", 0.0012)])[self.ENDED].right, False)
        # One of the two has a reason. The other one still needs its own.
        both = self.ended(plan, ("B", 2, 1), late=late(presses=1, stood_still_ms=12.5), waits=[(21.1, "B", 0.0012)])[self.ENDED]
        self.assertIs(both.right, False)
        self.assertIn("12.5 ms", both.measured)
        plan = small.plan(SONGS, 60)
        # It counts more late blocks than it lists.
        self.assertIn("7 more late blocks", self.ended(plan, code, late=late(blocks=7))[self.ENDED].measured)

    def test_a_wait_excuses_only_the_presses_that_fall_into_it(self):
        plan = small.plan(SONGS, 60)
        plan["lives"]["B"][0]["script"] = "0.05 play\n10 bend 1\n10.001 bend 0\n20 bend 1\n30 scratch 1 80 2\n60 end\n"
        frozen = {**plan, "failures": [small.failure(19.5, "freeze", "B")]}

        def right(waits=(), stands=(), plan=plan, loads=(), **counts):
            waits = [(at, "B", late) for at, late in waits]
            found = self.ended(plan, ("B", 1, 1), late={**self.REPORT["late"], **counts}, waits=waits, stands=stands, loads=loads)
            return found[self.ENDED].right if self.ENDED in found else True

        short, long = 0.0012, 0.003
        # Two watchers and the player tell the same standstill.
        same = {"waits": [(30.51, long)], "stands": [(30.5, long), (30.5004, long)]}
        # The player gives a song to the deck, and then its beats.
        loads = [{"at": None, "on_deck_at": 0.0, "beats_at": 0.001}, {"at": 40.0, "on_deck_at": None, "beats_at": 40.05}]
        for expected, cases in {
            None: [
                {"waits": [(20.1, short)], "presses": 1}, {"stands": [(20.1, long)], "presses": 1},
                {"waits": [(10.1, short)], "presses": 2},
                # The script began 0.3 s after its program, for both of them.
                {"waits": [(10.35, short), (20.33, short)], "presses": 3},
                {"waits": [(30.5, long)], "hands": 4}, {"waits": [(20.1, short), (30.5, long)], "presses": 1, "hands": 4},
                {**same, "hands": 4}, {"waits": [(30.3, long), (30.6, long)], "hands": 7},
                {"waits": [(0.2, short)], "loads": loads, "presses": 3}, {"waits": [(40.1, short)], "loads": loads, "presses": 1},
            ],
            False: [
                {**same, "hands": 5}, {"waits": [(0.2, short)], "presses": 2}, {"waits": [(40.1, short)], "loads": loads, "presses": 2},
                # Many at once, after one short wait.
                {"waits": [(20.1, short)], "presses": 2}, {"waits": [(20.1, short)], "presses": 5000}, {"waits": [(30.5, long)], "hands": 5},
                {"waits": [(30.5, short)], "hands": 100_000}, {"stands": [(30.5, long)], "hands": 100_000},
                # Nobody pressed anything just then, or it was the other hand.
                {"waits": [(25.0, long)], "presses": 1}, {"waits": [(35.0, long)], "hands": 1}, {"waits": [(20.1, long)], "hands": 1},
                {"waits": [(30.5, long)], "presses": 1}, {"waits": [(20.1, short)], "presses": 1, "hands": 1},
                # The script can't have begun at two moments.
                {"waits": [(10.45, short), (20.1, short)], "presses": 3},
                {"plan": frozen, "presses": 2}, {"plan": frozen, "hands": 1},
            ],
            True: [{"plan": frozen, "presses": 1}],
        }.items():
            for case in cases:
                self.assertIs(right(**case), expected, case)

    def test_blocks_that_were_late(self):
        what, plan = "The players had every block ready in time", small.plan(SONGS, 60, small.failure(10, "freeze", "B"), small.failure(20, "cable", "B"))
        late = lambda at: {**self.REPORT["late"], "blocks": 2, "events": [{"at": at, "blocks": 2}]}
        found = self.ended(plan, ("B", 1, 1), late=late(45.0))
        self.assertIn("0:44.9 player B had 2 late", found[what].measured)
        self.assertIs(found[what].right, False)
        self.assertIsNone(self.ended(plan, ("B", 1, 1), late=late(45.0), stands=[(44.9, 0.01)])[what].right)
        self.assertEqual(self.ended(plan, ("B", 1, 1), late=late(10.5)), {})
        # It was frozen just after a block had begun, which was ready 1 s later. Without that it has no reason.
        middle = lambda took: {**late(9.9 - 0.004), "events": [{"at": 10.1 - 0.02, "blocks": 1, "took_us": took}]}
        for took, reasons in [(1_005_000.0, []), (5_000.0, [False])]:
            found = self.ended(plan, ("B", 1, 1), late=middle(took))
            self.assertEqual([one.right for name, one in found.items() if name == what], reasons, took)
        # A cable that is out makes nobody late.
        self.assertIs(self.ended(plan, ("B", 1, 1), late=late(20.5))[what].right, False)

    def test_how_it_ends(self):
        self.assertEqual(verdict.code(verdict.judge(self.PLAN, evening(self.PLAN))[1]), 0)
        stands = lambda every: [{"at": at, "what": "stands", "cpu": 0, "late": 0.02} for at in range(1, 60, every)]
        some, most = (verdict.judge(self.PLAN, [*evening(self.PLAN), *stands(every)])[1] for every in (3, 1))
        self.assertEqual([verdict.code(some), verdict.code(most)], [0, 4])
        open_one, wrong_one = verdict.Check("one", None, ""), verdict.Check("two", False, "")
        self.assertEqual([verdict.code([*some, open_one]), verdict.code([*most, open_one, wrong_one])], [3, 1])

    def replayed(self, stands=(), judge=None, players=(), **more):
        """What the verdict says about this JSON of `sets replay`: the last check. The computer stood still at `stands`."""
        life = {"folder": "mixer-1", "right": True, "blocks": 1000, "different": 0, "odd": 0}
        events = [*evening(self.PLAN), *({"at": at, "what": "stands", "cpu": 0, "late": late} for at, late in stands)]
        found = {"lives": [life], "judge": judge and {"later": 3.0, "checks": [judge]}, "players": players, **more}
        return verdict.replayed(found, verdict.Evening(self.PLAN, events))[-1]

    def test_what_the_replay_has_found(self):
        self.assertIs(self.replayed().right, True)
        self.assertIs(self.replayed(lives=[{"folder": "mixer-1", "right": False, "blocks": 9, "different": 1, "odd": 0}]).right, False)
        self.assertIs(self.replayed(lives=[]).right, False)
        # Nobody has kept what the card got, so nothing was compared.
        found = self.replayed(lives=[{"folder": "mixer-1", "right": True, "compared": False, "blocks": 9, "different": 0, "odd": 0}])
        self.assertIsNone(found.right)
        self.assertIn("from mixer-1", found.measured)
        # It can find something that is in none of its checks.
        self.assertIn("has no end", self.replayed(right=False, wrong=["the file 'events.jsonl' has no end"]).measured)
        self.assertIs(self.replayed(right=False, wrong=[]).right, False)
        with open(os.path.join(HERE, "sets/src/judge/mod.rs")) as file:
            text = file.read()
        self.assertEqual([name for name in verdict.NEEDS_TIME if f'"{name}"' not in text], [], "the judge says something else now")

    def test_many_short_standstills_are_as_bad_as_a_long_one(self):
        hole = lambda *stands: self.replayed(stands, players=[{**self.PLAYER, "holes_alone": [[30.0, 256]]}]).right
        ended = lambda *stands: self.replayed(stands, {"what": "no sound ends without a reason", "right": False, "measured": "", "at": [30.0], "lasts": [0.0]}).right
        for finds in (hole, ended):
            # Together they need the whole 10 ms that a piece may be late.
            self.assertIsNone(finds((29.8, 0.004), (29.9, 0.004), (29.99, 0.004)))
            self.assertIs(finds((29.9, 0.004), (29.99, 0.004)), False)
            self.assertIs(finds((29.6, 0.004), (29.9, 0.004), (29.99, 0.004)), False)
            # All processors at the same time count once.
            self.assertIs(finds((29.99, 0.004), (29.99, 0.004), (29.99, 0.004)), False)

    def test_a_standstill_excuses_only_its_own_moment(self):
        gap, bits, silent = ("no piece is missing or in the wrong place without a reason", "nothing is louder than the ceiling",
                             "the room isn't silent without a reason")
        one = lambda what, **more: {"what": what, "right": False, "measured": "2 times, at 0:00:28.000 A; at 0:00:38.000 B", **more}
        both = [(25.0, 0.006), (35.0, 0.006)]
        self.assertIs(self.replayed(both, {**one(gap), "right": True}).right, True)
        self.assertIsNone(self.replayed(both, one(gap)).right)
        self.assertIsNone(self.replayed((), {**one(gap), "right": True, "measured": "NOT LOOKED AT, because it was never calm"}).right)
        self.assertIsNone(self.replayed(both, one(gap, at=[25.1, 35.0], lasts=[0.0, 0.0])).right)
        # Its clock is 3 s ahead here, and everybody else tells the time of the set.
        self.assertTrue(self.replayed(both, one(gap)).measured.startswith("2 times, at 0:25.000 A; at 0:35.000 B"))
        for stands, judge in [
            ([], one(gap)), (both[:1], one(gap)), ([(55.0, 0.5)], one(gap)), ([(25.0, 0.003), (35.0, 0.003)], one(gap)),
            # A wrong number needs no time.
            (both, one(bits)),
            # Only some of the moments are told.
            (both, one(gap, measured="5 times, at 0:00:28.000 A; at 0:00:38.000 B")), (both, one(gap, at=[25.0] * verdict.MOMENTS, lasts=[0.0] * verdict.MOMENTS)),
            (both, one(gap, measured="it was so")),
            # Four minutes of silence don't come from 6 ms.
            (both, one(silent, measured="1 times, at 0:00:28.000 the room for 240000.0 ms")), (both, one(silent, at=[25.0], lasts=[2.0])),
        ]:
            self.assertIs(self.replayed(stands, judge).right, False, (stands, judge))
        self.assertIsNone(self.replayed(both, one(silent, measured="1 times, at 0:00:28.000 the room for 40.0 ms")).right)
        # A block is as far away as the standstill was long, just then and not a little before.
        clocks = lambda at, lasts: one(verdict.CLOCKS, at=[at], lasts=[lasts])
        for at, lasts, right in [(25.0, 0.0006, None), (25.01, 0.0059, None), (25.0, 0.0061, False), (25.1, 0.0006, False), (24.9, 0.0006, False)]:
            self.assertIs(self.replayed(both, clocks(at, lasts)).right, right, (at, lasts))
        self.assertIs(self.replayed((), clocks(25.0, 0.0)).right, False)
        # The cable of B is back at 21 s.
        back = lambda lasts: one("everything is back soon after a failure", at=[21.0], lasts=[lasts])
        self.assertIsNone(self.replayed([(22.0, 0.9)], back(1.5)).right)
        self.assertIs(self.replayed([(22.0, 0.006)], back(1.5)).right, False)
        lost = lambda lasts: one("the card gets every block that it asks for", at=[25.0], lasts=[lasts])
        self.assertIsNone(self.replayed(both, lost(0.012)).right)
        self.assertIs(self.replayed(both, lost(0.1)).right, False)

    PLAYER = {"who": "A", "life": 1, "right": True, "same": 1000, "first": None, "holes": [[1, 2]], "moved": [], "late_hands": 0, "came": [0.1, 9.0]}

    def test_what_the_players_sent(self):
        life = {"folder": "mixer-1", "right": True, "blocks": 1000, "different": 0, "odd": 0}

        def both(stands=(), plan=self.PLAN, **more):
            events = [*evening(plan), *({"at": at, "what": "stands", "cpu": 0, "late": late} for at, late in stands)]
            found = {"lives": [life], "judge": None, "players": [self.PLAYER, {**self.PLAYER, "life": 2, **more}]}
            return verdict.replayed(found, verdict.Evening(plan, events))[1]

        self.assertEqual(both().measured, "2,000 frames of 2 lives, 2 holes")
        odd = {"right": False, "first": {"frame": 5, "at": 53.0}}
        # Also when the computer stood still: the replay has looked at that already.
        self.assertEqual([both(**odd).right, both([(53.0, 0.1)], **odd).right], [False, False])
        self.assertIn("A, life 2: first 0:53.0", both(**odd).measured)
        self.assertIsNone(both(right=None, gave_up=50.0).right)
        self.assertIn("Not compared: A, life 2 from 0:50.0 on (too slow)", both(right=None, gave_up=50.0, open="too slow").measured)
        self.assertIsNone(both(right=None, unknown=True).right)
        self.assertIn("3 times a hand on the wheel was read late, by 2.0 ms", both(late_hands=3, late_hands_at=[[9.0, "hand", 96, "stood"]]).measured)
        moved = both(moved=[[9.0, "Play", -96, "hole"], [12.0, "Load", 4800, "loads"]]).measured
        self.assertIn("1 presses that counted at another moment, by 2.0 ms at most, 1 songs that came late from the stick while another one played, by 100.0 ms", moved)
        self.assertIn(", 1 times a player measured the delay of its card again", both(again=[6835200, 1]).measured)
        self.assertNotIn("measured the delay", both(again=None).measured)
        # Nothing of a life came. The cable was out from its beginning to its end, or nobody knows why.
        self.assertIsNone(both(right=None, came=None, open="nothing came").right)
        plan = small.plan(SONGS, 60, small.failure(10, "crash", "A"), small.failure(10.5, "cable", "A", 49.5))
        found = both(plan=plan, right=None, came=None, open="nothing came")
        self.assertIs(found.right, True)
        self.assertIn("Its cable was out all the time: A, life 2", found.measured)

    def test_blocks_that_a_player_left_out(self):
        hole = lambda at, stands=(): self.replayed(stands, players=[{**self.PLAYER, "holes_alone": [[at, 256]]}])
        self.assertIs(hole(25.0).right, False)
        self.assertIsNone(hole(25.0, [(25.1, 0.006)]).right)
        # It was frozen then.
        self.assertIs(hole(40.5).right, True)

class Waits(unittest.TestCase):
    def test_a_program_that_shares_its_processor_waits(self):
        cpu = min(os.sched_getaffinity(0))
        work = [sys.executable, "-c", f"import os\nos.sched_setaffinity(0, {{{cpu}}})\nwhile True: pass"]
        programs = [subprocess.Popen(work) for _ in range(2)]
        for one in programs:
            self.addCleanup(one.wait)
            self.addCleanup(one.kill)
        time.sleep(0.3)
        waits = watch.Waits(programs[0].pid)
        self.assertEqual(waits.longest(), 0, "nobody has asked before")
        time.sleep(0.3)
        self.assertGreater(waits.longest(), 0.05)
        self.assertEqual(watch.Waits(2**22 + 1).longest(), 0)


class Growth(unittest.TestCase):
    def some(self, change, count=1000):
        return [{"private": 50_000_000 + change(at), "threads": 7, "files": 12} for at in range(count)]

    def test_only_what_grows_all_the_time_counts(self):
        self.assertEqual(watch.grows(self.some(lambda at: 0)), [])
        # What it needs at the beginning, and a peak.
        self.assertEqual(watch.grows(self.some(lambda at: min(at, 200) * 100_000)), [])
        self.assertEqual(watch.grows(self.some(lambda at: 90_000_000 if at % 100 == 0 else 0)), [])
        self.assertEqual([name for name, *_ in watch.grows(self.some(lambda at: at * 700))], ["private"])
        one_more = [{**one, "files": 12 + at // 300} for at, one in enumerate(self.some(lambda at: 0))]
        self.assertEqual([name for name, *_ in watch.grows(one_more)], ["files"])
        # A cable was out for a while, twice, and then there is one file more than ever before.
        cable = [{**one, "files": 10 if 300 < at < 600 or 700 < at < 720 else 12} for at, one in enumerate(self.some(lambda at: 0))]
        self.assertEqual(watch.grows(cable), [])
        leaks = [{**one, "files": one["files"] + (at > 600)} for at, one in enumerate(cable)]
        self.assertEqual([name for name, *_ in watch.grows(leaks)], ["files"])

    def test_a_long_song_needs_more_than_its_sound(self):
        plan = small.plan(SONGS, 1200)
        songs = lambda at: 227_000_000 if at < 700 else 305_000_000
        for step, right in [(0, True), (4000, False)]:
            samples = self.lives("mixer", "B") + self.lives("A", songs=songs, private=lambda at: 14_000_000 + int(1.031 * songs(at)) + step * at)
            check = self.needs(plan, samples)[self.MORE]
            self.assertIs(check.right, right, check)

    def test_the_songs_dont_hide_it(self):
        plan = small.plan(SONGS, 1200)
        for step, right in [(0, True), (1500, True), (8000, False)]:
            # Another song every five minutes, and 20 s in which two of them are there.
            samples = [
                {"at": at, "cpu": at / 40, "who": "A", "life": 1, "threads": 7, "files": 12, "private": 9_000_000 + size + at * step, "songs": None if at % 300 < 20 else size}
                for at in range(1200) for size in [100_000_000 + at // 300 * 7_000_000]
            ]
            check = self.needs(plan, samples + self.lives("mixer", "B"))[self.MORE]
            self.assertEqual(check.right, right, check)

    MORE, SHARE, LOOKED = ("No program needs more and more memory, threads or files", "No program needs much time of a processor",
                           "Somebody looked at each program once a second")

    def lives(self, *who, seconds=1200, **change):
        """Samples of programs that need nothing more. `change` says what is otherwise: a value for each second."""
        one = {"cpu": lambda at: at / 40, "private": lambda _: 9_000_000, "songs": lambda _: 0, "threads": lambda _: 7, "files": lambda _: 12, **change}
        return [{"at": at, "who": name, "life": 1, **{what: value(at) for what, value in one.items()}} for name in who for at in range(seconds)]

    def needs(self, plan, samples):
        return {check.what: check for check in verdict.judge(plan, evening(plan), samples)[1]}

    def test_it_says_for_whom_it_was_judged(self):
        plan, both = small.plan(SONGS, 1200), self.lives("mixer", "B")
        fine = self.needs(plan, self.lives("mixer", "A", "B"))
        self.assertEqual([fine[what].right for what in (self.MORE, self.SHARE, self.LOOKED)], [True] * 3)
        # Every life of a player has a song that isn't known.
        found = self.needs(plan, self.lives("mixer") + self.lives("A", "B", songs=lambda _: None))[self.MORE]
        self.assertIsNone(found.right)
        self.assertIn("Not judged, because no life was long enough: any player", found.measured)
        # Threads and files count all the same.
        for name in ("threads", "files"):
            found = self.needs(plan, both + self.lives("A", songs=lambda _: None, **{name: lambda at: 7 + at // 100}))[self.MORE]
            self.assertIn(f"player A, life 1: {name} from", found.measured)
            self.assertIs(found.right, False)
        # Four minutes were too short to find half a megabyte a second.
        found = self.needs(small.plan(SONGS, 239), self.lives("mixer", "B", seconds=239) + self.lives("A", seconds=239, private=lambda at: at * 500_000))
        self.assertIs(found[self.MORE].right, False)

    def test_samples_that_are_missing(self):
        plan = small.plan(SONGS, 1200)
        found = self.needs(plan, self.lives("mixer", "A") + self.lives("B", seconds=300))[self.LOOKED]
        self.assertIn("player B, life 1: 300 of 1200 seconds", found.measured)
        self.assertIs(found.right, False)
        self.assertIs(self.needs(plan, [])[self.LOOKED].right, False)

    def test_a_program_that_needs_a_whole_processor(self):
        plan = small.plan(SONGS, 1200)
        found = self.needs(plan, self.lives("A", "B") + self.lives("mixer", cpu=lambda at: at * 0.05 + max(0, at - 1100)))[self.SHARE]
        self.assertIn("the mixer, life 1: 105% of a processor", found.measured)
        self.assertIs(found.right, False)

    def test_a_real_program_that_grows_is_found(self):
        work = "import time\nkept = []\nwhile True: kept.append(bytearray(b'x' * {})); time.sleep(0.01)"
        for size, grows in [(0, False), (40_000, True)]:
            program = subprocess.Popen([sys.executable, "-c", work.format(size)])
            self.addCleanup(program.wait)
            self.addCleanup(program.kill)
            time.sleep(0.2)
            samples = []
            for _ in range(40):
                samples.append(watch.look(program.pid))
                time.sleep(0.02)
            self.assertEqual([name for name, *_ in watch.grows(samples)], ["private"] if grows else [])
        self.assertIsNone(watch.look(2**22 + 1))


class Looks(unittest.TestCase):
    """When a set can't go on. Nothing is started for these."""

    def looks(self, *seen):
        """What a set says when these states of player A are seen: (second, state). It was last repaired at 10 s."""
        with tempfile.TemporaryDirectory() as folder:
            for who in "AB":
                os.makedirs(os.path.join(folder, f"stick-{who}/DECKS/MUSIC"))
            one = Set(small.plan(SONGS, 60), folder, folder)
        still = SimpleNamespace(process=SimpleNamespace(poll=lambda: None))
        one.running, one.programs = {"A", "B", "mixer"}, {"A": still, "B": still, "mixer": still}
        one.log, one.hands = SimpleNamespace(), SimpleNamespace(problem=None)
        one.moved, one.heard, one.repaired = (None, 0.0), {"A": 0.0, "B": 0.0}, 10.0
        for number, (at, state) in enumerate(seen):
            one.log.now = lambda at=at: at
            one.hands.view, one.hands.view_at = {"blocks": number, "players": [{"state": state}, {"state": "playing"}]}, at
            if why := one.look():
                return why
        return None

    def test_a_player_that_is_away_for_one_moment(self):
        # Exactly when the time after a repair is over, so nobody had looked at the player before.
        self.assertIsNone(self.looks((14.9, "playing"), (15.1, "coming"), (15.2, "playing")))

    def test_a_player_that_stays_away(self):
        self.assertIsNone(self.looks((14.9, "playing"), (15.1, "coming"), (19.8, "coming")))
        self.assertIn("Nothing comes from player A", self.looks((14.9, "playing"), (15.1, "coming"), (20.0, "coming")))
        self.assertIn("Nothing comes from player A", self.looks((10.1, "coming"), (14.9, "coming"), (15.1, "coming")))


class HandsRest(unittest.TestCase):
    """The hands share the computer with the programs, so they must not keep it busy while they wait."""

    def test_hands_that_nobody_hears_take_no_time(self):
        with tempfile.TemporaryDirectory() as folder, socket.socket(socket.AF_UNIX) as mixer:
            path, begun = os.path.join(folder, "hands"), time.monotonic()
            log = lambda what, **more: None
            log.now = lambda: time.monotonic() - begun
            hands = Hands(path, [], log)
            hands.start()
            self.addCleanup(hands.stop)

            def used():
                before = time.process_time()
                time.sleep(0.5)
                return time.process_time() - before

            self.assertLess(used(), 0.1, "before the first mixer")
            mixer.bind(path)
            mixer.listen()
            mixer.settimeout(2)
            hands.mixer_starts(1)
            mixer.accept()[0].close()
            hands.let_go()
            self.assertLess(used(), 0.1, "while the hands are away")
            # They may have come back once more before they let go.
            mixer.setblocking(False)
            try:
                while True:
                    mixer.accept()[0].close()
            except BlockingIOError:
                pass
            mixer.settimeout(2)
            hands.take()
            mixer.accept()[0].close()


@unittest.skipUnless(os.path.exists(SETS), "needs `set.py --build`")
class Sets(unittest.TestCase):
    """The real programs."""

    def test_a_folder_for_the_events_that_is_there_already(self):
        begun = time.monotonic()
        command = [sys.executable, os.path.join(HERE, "set.py"), "--no-build", "--events", self.guard.folder, "seed=3", "minutes=120"]
        run = subprocess.run(command, capture_output=True, text=True, timeout=20)
        self.assertIn("FileExistsError", run.stderr)
        self.assertNotEqual(run.returncode, 0)
        self.assertLess(time.monotonic() - begun, 5)

    @classmethod
    def setUpClass(cls):
        cls.guard = Guard()
        cls.addClassCleanup(cls.guard.end)
        cls.songs = small.sticks(cls.guard.folder, SETS)

    def play(self, seconds, *failures, meanwhile=None, **change):
        """Plays a small set. `meanwhile` gets it 4 s after its beginning."""
        folder = tempfile.mkdtemp(dir=self.guard.folder)
        plan = small.plan(self.songs, seconds, *failures)
        one = Set(plan, folder, self.guard.folder)
        for name, value in change.items():
            setattr(one, name, value)
        if meanwhile:
            timer = threading.Timer(4 + BEFORE + 0.5, meanwhile, [one])
            timer.start()
            self.addCleanup(timer.cancel)
        one.play()
        with open(os.path.join(folder, "events.jsonl")) as file:
            self.assertEqual(list(map(json.loads, file)), one.log.events)
        with open(os.path.join(folder, "samples.jsonl")) as file:
            samples = list(map(json.loads, file))
        self.looks = [event["look"] for event in one.log.events if event["what"] == "seen"]
        failures, checks = verdict.judge(plan, one.log.events, samples, reports(one))
        self.said = verdict.table(failures) + "\n" + "\n".join(map(str, checks))
        # What a busy computer has done isn't a fault of anybody.
        return {check.what: check.measured for check in checks if check.right is False}

    def test_a_set_with_every_failure(self):
        f = small.failure
        found = self.play(
            20, f(2, "crash", "A", 0.8), f(4, "cable", "B", 0.6), f(5.5, "freeze", "mixer", 0.7), f(7, "card", None, 0.6),
            f(8.5, "card_stalls", None, 0.6), f(10, "hands", None, 0.5), f(11, "stick", "A", 0.5), f(12, "disk", None, 0.5),
            f(13, "crash", "mixer", 0.7), f(15, "freeze", "B", 0.6), f(16.5, "freeze", "mixer", 1), f(17, "crash", "B", 1),
        )  # fmt: skip
        self.assertEqual(found, {}, self.said)
        self.assertEqual(self.said.count("later the mixer says"), 6, self.said)
        # Twice the mixer was frozen for more than 200 blocks, and at least once while its thread slept. Then it knows the reason.
        self.assertTrue(any(look["overslept"] > 200 for look in self.looks), self.looks[-1])

    def test_a_program_that_ends_without_a_plan(self):
        for who in ("A", "mixer"):
            found = self.play(30, meanwhile=lambda one: one.programs[who].process.kill())
            self.assertIn("ended with -9", found[WHOLE])

    def test_a_program_that_is_stuck(self):
        for who, says in [("B", "Nothing comes from player B"), ("mixer", "The mixer doesn't answer")]:
            found = self.play(30, meanwhile=lambda one: one.programs[who].freeze())
            self.assertIn(says, found[WHOLE])

    def test_a_computer_whose_disk_is_nearly_full(self):
        before = player.ROOM
        self.addCleanup(setattr, player, "ROOM", before)
        found = self.play(30, meanwhile=lambda one: setattr(player, "ROOM", 1 << 60))
        self.assertIn("GB are free on the disk", found[WHOLE])

    def test_a_set_in_which_nothing_fails(self):
        # Longer than anybody waits for a player that should have ended.
        self.assertEqual(self.play(25), {}, self.said)

    def test_a_failure_that_does_nothing(self):
        f, nothing = small.failure, lambda _: None
        for failure, change in [
            (f(3, "cable", "A"), {"fail_cable": nothing, "over_cable": nothing}),
            (f(3, "card"), {"fail_card": nothing}),
            (f(3, "hands"), {"fail_hands": nothing}),
        ]:
            found = self.play(5, failure, **change)
            self.assertEqual(list(found), ["Every planned failure really happened"], self.said)
        # Nobody can crash a program that has crashed already.
        found = self.play(6, f(3, "crash", "A", 2), f(4, "freeze", "A", 0.5))
        self.assertIn("Player A freezes: it didn't", found["Every planned failure really happened"])


if __name__ == "__main__":
    unittest.main()
