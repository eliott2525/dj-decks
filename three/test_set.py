#!/usr/bin/env python3
"""`set.py` must notice what goes wrong. The first tests give its verdict evenings that somebody wrote down, with one known
fault each, and start nothing. The other ones play small sets with the real programs, and need `set.py --build` before."""

import json
import os
import subprocess
import sys
import tempfile
import time
import unittest

sys.dont_write_bytecode = True

import small
import verdict
import watch

HERE = os.path.dirname(os.path.abspath(__file__))


def evening(plan, mixer_says=True):
    """The events of a set that went as it should, for failures that are apart from each other."""
    end = plan["seconds"]
    events = [{"at": 0, "what": "set"}, {"at": -2.0, "what": "starts", "who": "mixer", "life": 1}]
    for who, lives in plan["lives"].items():
        for number, life in enumerate(lives, 1):
            events.append({"at": life["at"] - 0.1, "what": "starts", "who": who, "life": number})
            how = "end" if life["until"] == end else "crash"
            events.append({"at": life["until"], "what": "ends", "who": who, "life": number, "how": how, "code": 0})
    connections, losses = {"A": 1, "B": 1}, 0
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
        events.append({"at": round(at, 3), "what": "seen", "life": 1, "look": look})
        at += 0.05
    events.append({"at": end + 0.1, "what": "end", "whole": True})
    return sorted(events, key=lambda event: event["at"])


def wrong(plan, events, **more):
    """The checks that didn't say yes, by their first words, with what they said."""
    return {check.what: check for check in verdict.judge(plan, events, **more)[1] if check.right is not True}


class Verdicts(unittest.TestCase):
    PLAN = small.plan(60, small.failure(10, "crash", "A"), small.failure(20, "cable", "B"), small.failure(30, "card", None),
                      small.failure(40, "freeze", "A"), small.failure(50, "stick", "B"))

    def assertWrong(self, what, events, right=False, plan=None, **more):
        found = wrong(plan or self.PLAN, events, **more)
        self.assertEqual([(name, check.right) for name, check in found.items()], [(what, right)], found)
        return found[what].measured

    def seen(self, events, since, until):
        return [event for event in events if event["what"] == "seen" and since <= event["at"] < until]

    def test_an_evening_as_it_should_be(self):
        self.assertEqual(wrong(self.PLAN, evening(self.PLAN)), {})
        text = verdict.table(verdict.judge(self.PLAN, evening(self.PLAN))[0])
        self.assertIn("Player A crashes for 0.90 s", text)
        self.assertIn("0.10 s later the mixer says: Player A sends nothing", text)

    def test_a_failure_that_never_happens(self):
        for number in range(5):
            events = [event for event in evening(self.PLAN) if event.get("failure") != number]
            found = wrong(self.PLAN, events)
            self.assertIn("Every planned failure really happened", found, number)
        # The mixer has never lost the card, although somebody told it.
        events = evening(self.PLAN)
        events[[event.get("failure") == 2 and event["what"] == "failed" for event in events].index(True)]["proof"] = None
        for event in self.seen(events, 0, 60):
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
            events.append({"at": 45.05, "what": "stands", "cpu": 0, "late": 0.02})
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

    def test_a_mixer_that_says_nothing(self):
        self.assertIn("Player A crashes", self.assertWrong("The mixer says what is missing", evening(self.PLAN, mixer_says=False)))

    def test_a_set_that_was_stopped(self):
        events = [event for event in evening(self.PLAN) if event["at"] < 55]
        events += [{"at": 55, "what": "wrong", "why": "Player A ended with 101."}, {"at": 55, "what": "end", "whole": False}]
        self.assertIn("101", self.assertWrong("The set came to its end, and no program ended or stood still by itself", events))

    def test_what_a_player_says_about_itself(self):
        report = {"late": {"events": []}, "missing_frames": 0, "memory": {"allocations": 0}, "sound": {"broken": 0}}
        good = {("B", 1): report, ("A", 2): None}
        self.assertEqual(wrong(self.PLAN, evening(self.PLAN), reports=good), {})
        missed = {("B", 1): {**report, "missing_frames": 3}}
        self.assertIn("3 missing", self.assertWrong("They missed no frame of their songs, and reserved no memory for a block", evening(self.PLAN), reports=missed))
        late = {("B", 1): {**report, "late": {"events": [{"at": 45.0, "blocks": 2}]}}}
        self.assertIn("0:44.9 player B had 2 late", self.assertWrong("The players had every block ready in time", evening(self.PLAN), reports=late))
        # Just after its cable was put back, nothing of the kind is expected either, but the plan explains it.
        late = {("B", 1): {**report, "late": {"events": [{"at": 21.0, "blocks": 2}]}}}
        self.assertEqual(wrong(self.PLAN, evening(self.PLAN), reports=late), {})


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


if __name__ == "__main__":
    unittest.main()
