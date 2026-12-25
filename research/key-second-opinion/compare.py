"""Is a second key finder worth asking when the first one isn't sure? Needs numpy.

    python compare.py fit  TRUTH --first FILE [FILE ...] --second FILE --rule rule.json
    python compare.py exam TRUTH --first FILE --second FILE --rule rule.json

`fit` learns three rules on pieces for trying things out, judges each one on pieces that were left out, and keeps the
best in rule.json. `exam` only reads rule.json, and changes nothing in it. Use other pieces there, and look once.

The files have one line for each piece, with tabs between the fields. Keys are written like Am, F# or Bbm.
    TRUTH     piece, key, group. A group (such as an artist) is never split between learning and judging.
    --first   piece and 24 chances: C to B major, then C to B minor. It must not have learned from these pieces: give
              its left-out chances to `fit`. Several files are several rounds of them.
    --second  piece, key, confidence from 0 to 1. The key is - when there is none.

The rules:
    swap          when the first isn't sure, take the key of the second if its confidence is high enough
    blend unsure  when the first isn't sure, weigh both
    blend all     weigh both for every piece
"""
import argparse
import json
from pathlib import Path

import numpy as np

SURE = 0.5  # the same as in ../library/key/src/lib.rs
CLOSE = 0.003  # rules this near to each other count as equal, and then the one that asks less wins
PULL = 3.0  # keeps the blend near the first finder, in pieces: with few pieces, little changes
POINTS = np.array([1, 0.5, 0.3, 0.2, 0, 0])  # the MIREX score
KINDS = ["right", "fifth", "relative", "parallel", "other", "no key"]
RULES = ["swap", "blend unsure", "blend all"]
NOTES = {"C": 0, "D": 2, "E": 4, "F": 5, "G": 7, "A": 9, "B": 11}


def key(text):  # 0 to 11 major, 12 to 23 minor, -1 none
    if text == "-":
        return -1
    note, minor = text.removesuffix("m"), text.endswith("m")
    if note[:1] not in NOTES or note[1:] not in ("", "#", "b"):
        raise ValueError(f"no key: {text!r}")
    return (NOTES[note[0]] + {"": 0, "#": 1, "b": -1}[note[1:]]) % 12 + 12 * minor


def kind(ours, right):  # the place in KINDS
    ours, right = np.broadcast_arrays(ours, right)
    up, same = (ours - right) % 12, ours // 12 == right // 12
    relative = ~same & (up == np.where(ours >= 12, 9, 3))
    fifth = same & ((up == 5) | (up == 7))
    return np.select([ours < 0, same & (up == 0), fifth, relative, ~same & (up == 0)], [5, 0, 1, 2, 3], 4)


def lines(path):
    rows = [line.rstrip("\n").split("\t") for line in open(path) if line.strip()]
    found = {row[0]: row[1:] for row in rows}
    if len(found) < len(rows):
        raise ValueError(f"{path}: a piece is there twice")
    return found


def load(truth, first, second):
    """Pieces in the order of TRUTH: keys, groups, chances (round, piece, 24), and the key and confidence of the second."""
    known, second = lines(truth), lines(second)
    rounds = [lines(path) for path in first]
    for name, found in [("second", second)] + [("first", r) for r in rounds]:
        if found.keys() != known.keys():
            raise ValueError(f"{name}: {len(known.keys() - found.keys())} pieces are missing, "
                             f"{len(found.keys() - known.keys())} are too many")
    p = np.array([[[float(x) for x in r[i]] for i in known] for r in rounds])
    if p.shape[2] != 24 or not (p >= 0).all() or abs(p.sum(2) - 1).max() > 0.01:
        raise ValueError("first: a piece needs 24 chances that add up to 1")
    keys = np.array([key(row[0]) for row in known.values()])
    if (keys < 0).any():
        raise ValueError("the truth has a piece without a key")
    groups = np.unique([row[1] for row in known.values()], return_inverse=True)[1]
    theirs = np.array([key(second[i][0]) for i in known])
    trust = np.array([float(second[i][1]) for i in known])
    if not ((trust >= 0) & (trust <= 1)).all():
        raise ValueError("second: a confidence isn't from 0 to 1")
    return keys, groups, p, theirs, trust


def facts(p, theirs, trust):
    """What the blend knows about each of the 24 keys of a piece: 11 numbers that don't depend on the name of the key."""
    each = np.arange(24)
    near = kind(each, np.where(theirs < 0, 0, theirs)[:, None])
    says = [theirs >= 12, (theirs >= 0) & (theirs < 12)]
    out = [np.log(p + 1e-6), np.broadcast_to(each >= 12, p.shape)]
    out += [(near == k) & s[:, None] for s in says for k in range(4)]
    out += [(near == 0) * np.where(theirs < 0, 0, trust - 0.5)[:, None]]
    return np.stack(out, 2).astype(float)


START = np.array([1.0] + [0.0] * 10)  # the blend that is the first finder itself


def chances(weights, x):
    fits = x @ weights
    fits = np.exp(fits - fits.max(1, keepdims=True))
    return fits / fits.sum(1, keepdims=True)


def learn(x, keys, share):
    """The weights that give the right keys the highest chance (Newton's method). `share`: a round counts for less than
    a piece when there are several."""
    w, each = START.copy(), np.arange(len(x))
    for _ in range(30):
        p = chances(w, x)
        mean = np.einsum("nk,nkf->nf", p, x)
        slope = share * (mean - x[each, keys]).sum(0) + PULL * (w - START)
        bend = share * (np.einsum("nk,nkf,nkg->fg", p, x, x) - mean.T @ mean) + PULL * np.eye(len(w))
        step = np.linalg.solve(bend, slope)
        w = w - step * min(1, 2 / (abs(step).max() + 1e-12))
        if abs(step).max() < 1e-9:
            break
    return w


def fit(rule, keys, p, theirs, trust):
    """What a rule learns. p has several rounds."""
    ours, sure = p.argmax(2), p.max(2)
    if rule == "swap":  # the limit that gives the most right keys, and the highest of those
        limits = np.append(np.unique(np.round(trust, 2)), 1.01)
        swapped = (sure < SURE) & (trust >= limits[:, None, None]) & (theirs >= 0)
        right = np.where(swapped, theirs == keys, ours == keys).mean((1, 2))
        return [float(limits[np.flatnonzero(right >= right.max() - 1e-12)[-1]])]
    x = np.concatenate([facts(q, theirs, trust) for q in p])
    use = np.ones(sure.size, bool) if rule == "blend all" else sure.ravel() < SURE
    return learn(x[use], np.tile(keys, len(p))[use], 1 / len(p)).tolist()


def ask(rule, learned, p, theirs, trust):
    """The key, how sure, and whether the second finder was asked. p is one round."""
    ours, sure = p.argmax(1), p.max(1)
    if rule == "first":
        return ours, sure, np.zeros(len(p), bool)
    unsure = sure < SURE
    if rule == "swap":  # a swapped key stays "not sure": no chance was learned for it
        asked = unsure & (learned[0] <= 1)  # a limit above 1 never swaps, so nobody needs to ask
        return np.where(asked & (trust >= learned[0]) & (theirs >= 0), theirs, ours), sure, asked
    q = chances(np.array(learned), facts(p, theirs, trust))
    asked = unsure | (rule == "blend all")
    return np.where(asked, q.argmax(1), ours), np.where(asked, q.max(1), sure), asked


def left_out(rule, keys, groups, p, theirs, trust, parts=5):
    """The answers of a rule for each piece, learned from the other parts. Whole groups stay together."""
    part = np.random.RandomState(100).permutation(groups.max() + 1)[groups] % parts
    out = [np.empty(p.shape[:2], t) for t in (int, float, bool)]
    for i in range(parts):
        t, now = part != i, part == i
        learned = fit(rule, keys[t], p[:, t], theirs[t], trust[t])
        for r in range(len(p)):
            for a, b in zip(out, ask(rule, learned, p[r][now], theirs[now], trust[now])):
                a[r, now] = b
    return out


def surest(sure, count):  # of all rounds together, the `count` surest answers of a round
    order = np.argsort(-sure.ravel(), kind="stable")[: count * len(sure)]
    chosen = np.zeros(sure.size, bool)
    chosen[order] = True
    return chosen.reshape(sure.shape)


def judge(answers, base, keys, groups, draws=4000):
    """The numbers of a rule, and its change against `base` with the range that holds 95 of 100 draws of groups."""
    (ours, sure, asked), (ours0, sure0, _) = answers, base
    n, k, k0 = len(keys), kind(ours, keys), kind(ours0, keys)
    many = int(round((sure0 >= SURE).mean() * n))  # as many sure answers as the first finder has
    same = surest(sure, many)
    out = {name: float((k == i).mean()) for i, name in enumerate(KINDS)}
    out |= {"score": float(POINTS[k].mean()), "asked": float(asked.mean()), "sure": float((sure >= SURE).mean())}
    out |= {"wrong but sure": float(((sure >= SURE) & (k > 0)).mean())}
    out |= {"right when sure": float((k == 0)[sure >= SURE].mean()) if (sure >= SURE).any() else None}
    out |= {"wrong but sure, same number": float((same & (k > 0)).mean())}
    out |= {"right, major": float((k == 0)[:, keys < 12].mean()), "right, minor": float((k == 0)[:, keys >= 12].mean())}
    out |= {"became right": float(((k == 0) & (k0 > 0)).mean() * n), "became wrong": float(((k > 0) & (k0 == 0)).mean() * n)}
    out["changed"] = float(((k == 0) != (k0 == 0)).mean())
    change = {
        "right": (k == 0).mean(0) - (k0 == 0).mean(0),
        "score": (POINTS[k] - POINTS[k0]).mean(0),
        "wrong but sure, same number": (same & (k > 0)).mean(0) - (surest(sure0, many) & (k0 > 0)).mean(0),
    }
    rng, size = np.random.RandomState(1), np.bincount(groups)
    drawn = np.stack([np.bincount(rng.randint(len(size), size=len(size)), minlength=len(size)) for _ in range(draws)])
    for name, value in change.items():
        means = drawn @ np.bincount(groups, value) / (drawn @ size)
        out["change, " + name] = [float(value.mean()), *map(float, np.percentile(means, [2.5, 97.5]))]
    return out


def overlap(keys, p, theirs):
    """How much there is to win on the pieces where the first finder isn't sure, if somebody always knew whom to trust."""
    ours, unsure = p.argmax(2), p.max(2) < SURE
    a, b = (ours == keys)[unsure], np.broadcast_to(theirs == keys, ours.shape)[unsure]
    return {"pieces": len(a) / len(p), "first right": float(a.mean()), "second right": float(b.mean()),
            "both right": float((a & b).mean()), "only the first": float((a & ~b).mean()),
            "only the second": float((b & ~a).mean()), "none": float((~a & ~b).mean()),
            "the same wrong key": float((~a & ~b & np.broadcast_to(ours == theirs, ours.shape)[unsure]).mean())}


def pieces_needed(gain, changed):
    """So many pieces show a gain with 95% confidence in 8 of 10 tries, when `changed` of the pieces turn right or wrong."""
    return float("inf") if gain <= 0 else 7.85 * (changed - gain**2) / gain**2


def show(name, r):
    part = lambda x: "   - " if x is None else f"{100 * x:5.1f}"
    three = lambda x: f"{100 * x[0]:+.1f} ({100 * x[1]:+.1f} to {100 * x[2]:+.1f})"
    print(f"{name:13} right {part(r['right'])}  score {part(r['score'])}  " + "  ".join(f"{k} {part(r[k])}" for k in KINDS[1:5]))
    print(f"{'':13} major {part(r['right, major'])}  minor {part(r['right, minor'])}  asked {part(r['asked'])}  sure {part(r['sure'])}"
          f"  right when sure {part(r['right when sure'])}  wrong but sure {part(r['wrong but sure'])}"
          f"  the same number of sure ones: {part(r['wrong but sure, same number'])}")
    if name != "first":
        print(f"{'':13} change: " + ", ".join(f"{k} {three(r['change, ' + k])}" for k in ("right", "score", "wrong but sure, same number"))
              + f", became right {r['became right']:.1f}, became wrong {r['became wrong']:.1f}")
        need = pieces_needed(r["change, right"][0], r["changed"])
        print(f"{'':13} pieces needed to show a gain of this size: " + (f"{need:.0f}" if need < 1e6 else "more than a million"))


def together(answers):  # one (key, sure, asked) for each round, stacked
    return [np.stack(a) for a in zip(*answers)]


def choose(results):  # the most right keys. Among nearly equal ones, the rule that asks less, then the simpler one
    best = max(r["right"] for r in results.values())
    good = [n for n in results if results[n]["right"] >= best - CLOSE]
    return min(good, key=lambda n: (results[n]["asked"], RULES.index(n)))


def run_fit(data, rules=RULES):
    keys, groups, p, theirs, trust = data
    base = together([ask("first", None, q, theirs, trust) for q in p])
    results = {rule: judge(left_out(rule, *data), base, keys, groups) for rule in rules}
    best = choose(results)
    return {"rule": best, "learned": fit(best, keys, p, theirs, trust)}, judge(base, base, keys, groups), results


def run_exam(rule, data):
    keys, groups, p, theirs, trust = data
    base = together([ask("first", None, q, theirs, trust) for q in p])
    ours = together([ask(rule["rule"], rule["learned"], q, theirs, trust) for q in p])
    return judge(base, base, keys, groups), judge(ours, base, keys, groups)


def main():
    args = argparse.ArgumentParser(description="Is a second key finder worth asking?")
    args.add_argument("what", choices=["fit", "exam"])
    args.add_argument("truth")
    args.add_argument("--first", nargs="+", required=True)
    args.add_argument("--second", required=True)
    args.add_argument("--rule", required=True, help="the file that fit writes and exam reads")
    args.add_argument("--only", choices=RULES, nargs="+", default=RULES, help="fit: only these rules")
    args = args.parse_args()
    data = load(args.truth, args.first, args.second)
    print(f"{len(data[0])} pieces in {data[1].max() + 1} groups, {(data[0] < 12).sum()} in major. In percent:")
    print("not sure      " + ", ".join(f"{k} {v if k == 'pieces' else 100 * v:.1f}" for k, v in overlap(data[0], data[2], data[3]).items()))
    if args.what == "fit":
        rule, base, results = run_fit(data, args.only)
        show("first", base)
        for name, result in results.items():
            show(name, result)
        print("kept:", rule["rule"], np.round(rule["learned"], 3).tolist())
        Path(args.rule).write_text(json.dumps(rule | {"sure": SURE, "second": Path(args.second).name}))
    else:
        rule = json.loads(Path(args.rule).read_text())
        if rule["sure"] != SURE:
            raise ValueError(f"the rule was learned with SURE {rule['sure']}, and now it is {SURE}")
        print("the rule was learned with", rule["second"])
        base, result = run_exam(rule, data)
        show("first", base)
        show(rule["rule"], result)


if __name__ == "__main__":
    main()
