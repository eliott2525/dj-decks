"""Tests of compare.py. No music and no real answers: the two finders are made of random numbers.

    python -m unittest -v
"""
import io
import json
import tempfile
import unittest
from contextlib import redirect_stdout
from pathlib import Path
from unittest import mock

import numpy as np

import compare as C

NAMES = ["C", "Db", "D", "Eb", "E", "F", "Gb", "G", "Ab", "A", "Bb", "B"]
NAMES += [n + "m" for n in NAMES]


def made_up(pieces=1500, seed=0, clear=3.2, second=0.65, rounds=1):
    """Two finders whose mistakes have nothing to do with each other. Two pieces in each group."""
    r = np.random.RandomState(seed)
    keys = r.randint(24, size=pieces)
    p = r.normal(size=(rounds, pieces, 24)) * 1.3
    p[:, np.arange(pieces), keys] += clear
    p = np.exp(p) / np.exp(p).sum(2, keepdims=True)
    theirs = np.where(r.rand(pieces) < second, keys, r.randint(24, size=pieces))
    return keys, np.arange(pieces) // 2, p, theirs, r.rand(pieces)


def change(rule, data):
    keys, groups, p, _, _ = data
    base = C.together([C.ask("first", None, q, *data[3:]) for q in p])
    return C.judge(C.left_out(rule, *data), base, keys, groups, 500)["change, right"]


class Keys(unittest.TestCase):
    def test_names(self):
        self.assertEqual([C.key(n) for n in NAMES], list(range(24)))
        self.assertEqual([C.key(n) for n in ("F#", "Cb", "B#", "A#m", "-")], [6, 11, 0, 22, -1])
        for bad in ("H", "", "m", "C##", "c", "Cmaj"):
            with self.assertRaises(ValueError):
                C.key(bad)

    def test_how_near_two_keys_are(self):
        for right, table in {
            "C": {"C": 0, "G": 1, "F": 1, "Am": 2, "Cm": 3, "D": 4, "Em": 4, "Ebm": 4, "-": 5},
            "Am": {"Am": 0, "Em": 1, "Dm": 1, "C": 2, "A": 3, "Gbm": 4, "E": 4, "Gb": 4, "-": 5},
        }.items():
            for ours, wanted in table.items():
                self.assertEqual(int(C.kind(C.key(ours), C.key(right))), wanted, (ours, right))
        self.assertEqual(C.POINTS.tolist(), [1, 0.5, 0.3, 0.2, 0, 0])  # in the order of KINDS, as MIREX counts


class Rules(unittest.TestCase):
    def test_the_name_of_the_key_doesnt_matter(self):
        keys, groups, p, theirs, trust = made_up(300)
        up = 5
        turned = np.concatenate([np.roll(p[..., :12], up, 2), np.roll(p[..., 12:], up, 2)], 2)
        turn = lambda k: (k + up) % 12 + 12 * (k >= 12)
        for rule in C.RULES:
            a, b = C.fit(rule, keys, p, theirs, trust), C.fit(rule, turn(keys), turned, turn(theirs), trust)
            np.testing.assert_allclose(a, b, atol=1e-6)
            one, two = C.ask(rule, a, p[0], theirs, trust), C.ask(rule, a, turned[0], turn(theirs), trust)
            np.testing.assert_array_equal(turn(one[0]), two[0])
            np.testing.assert_allclose(one[1], two[1], atol=1e-12)

    def test_sure_answers_stay_and_cost_nothing(self):
        keys, groups, p, theirs, trust = made_up()
        ours, sure, _ = C.ask("first", None, p[0], theirs, trust)
        known = sure >= C.SURE
        self.assertTrue(0.2 < known.mean() < 0.8)
        for rule in ("swap", "blend unsure"):
            new, now, asked = C.ask(rule, C.fit(rule, keys, p, theirs, trust), p[0], theirs, trust)
            np.testing.assert_array_equal(new[known], ours[known])
            np.testing.assert_array_equal(now[known], sure[known])
            np.testing.assert_array_equal(asked, ~known)

    def test_a_good_second_finder_helps(self):
        for rule in C.RULES:
            gain, low, _ = change(rule, made_up(second=0.8))
            self.assertGreater(low, 0.03, rule)

    def test_nothing_new_gives_nothing(self):
        keys, groups, p, theirs, trust = made_up()
        for name, second in {"a copy of the first": p[0].argmax(1), "chance": np.random.RandomState(9).permutation(theirs),
                             "no answer at all": np.full(len(keys), -1)}.items():
            for rule in C.RULES:
                gain, _, high = change(rule, (keys, groups, p, second, trust))
                self.assertLess(abs(gain), 0.012, (name, rule))

    def test_the_blend_fits_best_where_it_stops(self):
        keys, _, p, theirs, trust = made_up(400)
        x = C.facts(p[0], theirs, trust)
        cost = lambda w: -np.log(C.chances(w, x)[np.arange(len(x)), keys]).sum() + C.PULL / 2 * ((w - C.START) ** 2).sum()
        w = C.learn(x, keys, 1)
        for i in range(len(w)):
            for step in (-0.05, 0.05):
                self.assertLess(cost(w), cost(w + step * (np.arange(len(w)) == i)))

    def test_without_pieces_the_blend_is_the_first_finder(self):
        _, _, p, theirs, trust = made_up(50)
        ours, sure, _ = C.ask("blend all", C.START, p[0], theirs, trust)
        np.testing.assert_array_equal(ours, p[0].argmax(1))
        np.testing.assert_allclose(sure, p[0].max(1), atol=1e-4)

    def test_the_rule_that_asks_less_wins_a_draw(self):
        results = {"swap": {"right": 0.660, "asked": 0.4}, "blend unsure": {"right": 0.668, "asked": 0.4}}
        self.assertEqual(C.choose(results | {"blend all": {"right": 0.670, "asked": 1.0}}), "blend unsure")
        self.assertEqual(C.choose(results | {"blend all": {"right": 0.680, "asked": 1.0}}), "blend all")


    def test_several_rounds_count_as_one_piece(self):
        keys, _, p, theirs, trust = made_up(400)
        for rule in C.RULES:
            one, three = (C.fit(rule, keys, q, theirs, trust) for q in (p, np.concatenate([p] * 3)))
            np.testing.assert_allclose(one, three, atol=1e-6)

    def test_what_a_rule_for_unsure_pieces_learns_from(self):
        keys, _, p, theirs, trust = made_up(400)
        other = np.where(p[0].max(1) >= C.SURE, (keys + 1) % 24, keys)  # the truth changes only where the first is sure
        same = lambda rule: np.allclose(C.fit(rule, keys, p, theirs, trust), C.fit(rule, other, p, theirs, trust), atol=1e-6)
        self.assertEqual([same(rule) for rule in C.RULES], [True, True, False])

    def test_swap_keeps_to_its_limit(self):
        p = np.full((4, 24), 0.7 / 23)
        p[:, 0] = 0.3
        p[3] = np.eye(24)[0]  # sure
        answer = lambda limit: C.ask("swap", [limit], p, np.array([5, 6, -1, 7]), np.array([0.4, 0.6, 0.9, 0.9]))
        self.assertEqual(answer(0.5)[0].tolist(), [0, 6, 0, 0])
        self.assertEqual(answer(0.4)[0].tolist(), [5, 6, 0, 0])
        self.assertEqual((answer(0.5)[2].tolist(), answer(1.01)[2].tolist()), ([True] * 3 + [False], [False] * 4))


class Judging(unittest.TestCase):
    def test_no_group_is_learned_and_judged(self):
        keys, groups, p, theirs, _ = made_up(200, rounds=2)
        name = np.arange(200) / 200  # the confidence tells which piece it is
        seen, real_fit, real_ask, judged = [], C.fit, C.ask, []

        def fit(rule, k, q, t, trust):
            seen.append(set(groups[(trust * 200).round().astype(int)]))
            return real_fit(rule, k, q, t, trust)

        def ask(rule, learned, q, t, trust):
            now = (trust * 200).round().astype(int)
            self.assertFalse(seen[-1] & set(groups[now]))
            judged.extend(now)
            return real_ask(rule, learned, q, t, trust)

        with mock.patch.object(C, "fit", fit), mock.patch.object(C, "ask", ask):
            C.left_out("blend all", keys, groups, p, theirs, name)
        self.assertEqual(sorted(judged), sorted(2 * list(range(200))))

    def test_counting_by_hand(self):
        keys = np.array([0, 0, 12, 21])  # C, C, Cm, Am
        base = [np.array([[0, 7, 0, 0]]), np.array([[0.9, 0.8, 0.3, 0.2]]), np.zeros((1, 4), bool)]  # C, G, C, C
        ours = [np.array([[0, 0, 0, 21]]), np.array([[0.9, 0.4, 0.6, 0.7]]), np.array([[False, True, True, True]])]
        a, b = C.judge(base, base, keys, np.arange(4), 200), C.judge(ours, base, keys, np.arange(4), 200)
        self.assertEqual([a[k] for k in ("right", "fifth", "parallel", "relative", "other")], [0.25] * 4 + [0])
        self.assertAlmostEqual(a["score"], (1 + 0.5 + 0.2 + 0.3) / 4)
        self.assertEqual((a["wrong but sure"], a["right when sure"], a["sure"], a["asked"]), (0.25, 0.5, 0.5, 0))
        self.assertEqual((b["right"], b["became right"], b["became wrong"], b["asked"]), (0.75, 2, 0, 0.75))
        self.assertEqual(b["wrong but sure"], 0.25)
        # Two sure ones at the start. The two surest of the second list are pieces 0 and 3, both right.
        self.assertEqual((a["wrong but sure, same number"], b["wrong but sure, same number"]), (0.25, 0))
        self.assertEqual(b["change, right"][0], 0.5)
        # The same answers, but now the two wrong ones at the end are the surest: 2 of 4 in place of 1 of 4.
        c = C.judge([base[0], np.array([[0.2, 0.3, 0.8, 0.9]]), base[2]], base, keys, np.arange(4), 200)
        self.assertEqual(c["change, wrong but sure, same number"][0], 0.25)

    def test_counting_two_rounds_by_hand(self):
        """Six pieces, all C but the last one, Am. Each kind of mistake comes up a different number of times."""
        keys, groups, no = np.array([0, 0, 0, 0, 0, 21]), np.array([0, 0, 1, 1, 2, 2]), np.zeros((2, 6), bool)
        base = [np.array([[0, 0, 7, 5, 2, 9], [0, 2, 7, 21, 2, 21]]), np.array([[0.9, 0.8, 0.7, 0.2, 0.3, 0.1]] * 2), no]
        ours = [np.array([[2, 0, 0, 0, 2, 21], [2, 0, 0, 0, 2, 21]]), np.array([[0.9, 0.8, 0.7, 0.2, 0.3, 0.1]] * 2), no]
        a, b = C.judge(base, base, keys, groups, 200), C.judge(ours, base, keys, groups, 200)
        for name, times in {"right": 4, "fifth": 3, "relative": 1, "parallel": 1, "other": 3}.items():
            self.assertAlmostEqual(a[name], times / 12)
        self.assertAlmostEqual(a["score"], (4 + 3 * 0.5 + 0.3 + 0.2) / 12)
        self.assertAlmostEqual(a["right, major"], 3 / 10)
        self.assertAlmostEqual(a["right, minor"], 1 / 2)
        self.assertAlmostEqual(a["wrong but sure"], 3 / 12)
        self.assertAlmostEqual(b["right"], 8 / 12)
        self.assertEqual((b["became right"], b["became wrong"]), (6 / 2, 2 / 2))
        self.assertAlmostEqual(b["changed"], 8 / 12)
        self.assertAlmostEqual(b["change, right"][0], 4 / 12)
        self.assertAlmostEqual(b["change, score"][0], (8 - 6) / 12)
        self.assertAlmostEqual(b["change, wrong but sure, same number"][0], (2 - 3) / 12)

    def test_the_range_holds_the_truth(self):
        """The first finder is a coin, and the second is right 10 points more often. The three pieces of a group always
        get the same answers. About 95 of 100 ranges should hold the 10 points: not many fewer, and not all."""
        r, inside, tries = np.random.RandomState(3), 0, 400
        keys, groups, no = np.zeros(300, int), np.arange(300) // 3, np.zeros((1, 300), bool)
        for _ in range(tries):
            one, two = (np.where(r.rand(1, 100) < q, 0, 2).repeat(3, 1) for q in (0.5, 0.6))
            _, low, high = C.judge([two, no + 0.6, no], [one, no + 0.6, no], keys, groups, 300)["change, right"]
            inside += low <= 0.1 <= high
        self.assertTrue(0.92 <= inside / tries <= 0.98, inside / tries)

    def test_how_wide_the_range_is(self):
        """For many groups of one piece, the range is 1.96 standard errors to each side."""
        r, no = np.random.RandomState(4), np.zeros((1, 2000), bool)
        one, two = (np.where(r.rand(1, 2000) < q, 0, 2) for q in (0.5, 0.6))
        middle, low, high = C.judge([two, no + 0.6, no], [one, no + 0.6, no], np.zeros(2000, int), np.arange(2000))["change, right"]
        error = ((two == 0) * 1.0 - (one == 0)).std() / 2000**0.5
        self.assertAlmostEqual((high - low) / (2 * 1.96 * error), 1, delta=0.05)

    def test_the_exam_learns_nothing(self):
        keys, groups, p, theirs, trust = made_up(400, second=0.1)  # a bad second finder: nobody would learn this rule
        base, result = C.run_exam({"rule": "swap", "learned": [0.0]}, (keys, groups, p, theirs, trust))
        wanted = np.where(p[0].max(1) < C.SURE, theirs, p[0].argmax(1))
        self.assertAlmostEqual(result["right"], (wanted == keys).mean())
        self.assertAlmostEqual(base["right"], (p[0].argmax(1) == keys).mean())
        self.assertLess(result["change, right"][2], -0.05)

    def test_the_numbers_of_fit_come_from_left_out_pieces(self):
        data = made_up(300, rounds=2)
        keys, groups, p, theirs, trust = data
        rule, base, results = C.run_fit(data)
        first = C.together([C.ask("first", None, q, theirs, trust) for q in p])
        self.assertEqual(base, C.judge(first, first, keys, groups))
        self.assertEqual(results["blend all"], C.judge(C.left_out("blend all", *data), first, keys, groups))
        self.assertEqual(rule["learned"], C.fit(rule["rule"], keys, p, theirs, trust))

    def test_where_there_is_something_to_win(self):
        p = np.full((1, 5, 24), 0.02)
        p[0, :, 0] = [0.9, 0.3, 0.3, 0.3, 0.3]  # says C each time, and is sure only once
        r = C.overlap(np.array([0, 0, 2, 4, 4]), p, np.array([5, 0, 2, 0, 5]))
        self.assertEqual((r["pieces"], r["both right"], r["only the first"], r["only the second"]), (4, 0.25, 0, 0.25))
        self.assertEqual((r["none"], r["the same wrong key"]), (0.5, 0.25))

    def test_pieces_needed(self):
        self.assertAlmostEqual(C.pieces_needed(0.02, 0.08), 7.85 * (0.08 - 0.0004) / 0.0004)
        self.assertEqual(C.pieces_needed(-0.01, 0.08), float("inf"))


class Files(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.at = Path(folder.name)

    def write(self, data, name="a"):
        keys, groups, p, theirs, trust = data
        n = range(len(keys))
        text = {
            "truth": [f"p{i}\t{NAMES[keys[i]]}\tg{groups[i]}" for i in n],
            "first": [f"p{i}\t" + "\t".join(f"{v:.6f}" for v in p[0, i]) for i in reversed(n)],
            "second": [f"p{i}\t{NAMES[theirs[i]]}\t{trust[i]:.4f}" for i in [*n[7:], *n[:7]]],
        }
        for what, rows in text.items():
            (self.at / f"{name}.{what}").write_text("\n".join(rows) + "\n")
        return [self.at / f"{name}.{what}" for what in text]

    def run_it(self, what, files):
        truth, first, second = map(str, files)
        words = ["compare.py", what, truth, "--first", first, "--second", second, "--rule", str(self.at / "rule.json")]
        out = io.StringIO()
        with mock.patch("sys.argv", words), redirect_stdout(out):
            C.main()
        return out.getvalue()

    def test_learn_then_judge_other_pieces(self):
        said = self.run_it("fit", self.write(made_up(600, 1, second=0.8), "learn"))
        self.assertIn("kept: ", said)
        rule = (self.at / "rule.json").read_bytes()
        self.assertIn(json.loads(rule)["rule"], C.RULES)
        said = self.run_it("exam", self.write(made_up(600, 2, second=0.8), "exam"))
        self.assertEqual((self.at / "rule.json").read_bytes(), rule)
        self.assertIn("change: right +", said)
        self.assertIn("learned with learn.second", said)
        with mock.patch.object(C, "SURE", 0.6), self.assertRaises(ValueError):
            self.run_it("exam", self.write(made_up(600, 2, second=0.8), "exam"))

    def test_files_that_dont_fit_are_refused(self):
        good = made_up(20)
        truth, first, second = self.write(good)
        C.load(truth, [first], second)  # the order of the lines doesn't matter
        for ours, wanted in zip(C.load(truth, [first], second), good):
            np.testing.assert_allclose(ours, wanted, atol=1e-4)

        def broken(path, change):
            text = path.read_text()
            path.write_text("\n".join(change(text.splitlines())) + "\n")
            with self.assertRaises(ValueError):
                C.load(truth, [first], second)
            path.write_text(text)

        for path in (truth, first, second):
            broken(path, lambda rows: rows[1:])
            broken(path, lambda rows: rows + rows[:1])
            broken(path, lambda rows: rows + ["other" + rows[0][2:]])
        broken(first, lambda rows: [rows[0].rsplit("\t", 1)[0] + "\t0.5"] + rows[1:])
        broken(second, lambda rows: [rows[0].rsplit("\t", 1)[0] + "\t1.5"] + rows[1:])
        broken(second, lambda rows: [rows[0].rsplit("\t", 1)[0] + "\tnan"] + rows[1:])
        broken(truth, lambda rows: ["p0\t-\tg0"] + rows[1:])


if __name__ == "__main__":
    unittest.main()
