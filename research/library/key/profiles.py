"""Makes the numbers in src/profiles.rs and src/sure.rs from those of examples/sums.rs. Needs numpy and scipy.

    python profiles.py artists.tsv sums.tsv [more.tsv ...]

artists.tsv has a line for each track: its name, a tab, and its artists with a comma between them.

Each key gets a score: the numbers of the track times the profile, turned to its tonic. We look for the two profiles
that give the right keys the highest chance (logistic regression). WEIGHT keeps them small, so that they don't learn
single tracks by heart. The first lines show the result on tracks that were left out: five parts, and each part is
judged by profiles made from the other four. All tracks of one artist are in the same part, and so are two copies of the
same track. Otherwise the result would look better than it is.
"""
import sys
import numpy as np
from scipy.optimize import minimize

WEIGHT = 1e-3


def nearer(x):  # as in src/profiles.rs
    return np.log1p(300 * x / x.sum((1, 2), keepdims=True))


def ready(x):  # as in src/profiles.rs
    x = nearer(x)
    x = x - x.mean(2, keepdims=True)
    return x / np.sqrt((x**2).sum((1, 2), keepdims=True))


def turned(x):  # track, tonic, number
    return np.stack([np.roll(x, -k, 2) for k in range(12)], 1).reshape(len(x), 12, -1)


def chances(profiles, offsets, x):  # track, 24 keys: 12 major, then 12 minor
    fits = np.concatenate([turned(x) @ profiles[m] + offsets[m] for m in range(2)], 1)
    fits = np.exp(fits - fits.max(1, keepdims=True))
    return fits / fits.sum(1, keepdims=True)


def fit(x, keys, weight):
    r, each = turned(x), np.arange(len(x))

    def cost(v):
        profiles, offsets = v[:-2].reshape(2, -1), v[-2:]
        p = chances(profiles, offsets, x)
        loss = -np.log(p[each, keys] + 1e-30).mean() + weight * (profiles**2).sum()
        p[each, keys] -= 1
        p /= len(x)
        slope = np.stack([np.einsum("nk,nkf->f", p[:, 12 * m : 12 * m + 12], r) for m in range(2)])
        return loss, np.concatenate([(slope + 2 * weight * profiles).ravel(), [p[:, :12].sum(), p[:, 12:].sum()]])

    v = minimize(cost, np.zeros(2 * 84 + 2), jac=True, method="L-BFGS-B", options={"maxiter": 500}).x
    return v[:-2].reshape(2, -1), v[-2:]


def points(ours, keys):  # the MIREX score of each track
    up, same = (ours - keys) % 12, ours // 12 == keys // 12
    relative = ~same & (up == np.where(ours >= 12, 9, 3))
    return np.select([same & (up == 0), same & ((up == 5) | (up == 7)), relative, ~same & (up == 0)], [1, 0.5, 0.3, 0.2])


def together(names, artists, x):  # a number for each track, the same for tracks that belong together
    up, first = list(range(len(names))), {}

    def top(i):
        while up[i] != i:
            i = up[i]
        return i

    for i, name in enumerate(names):
        for artist in filter(None, (a.strip().lower() for a in artists[name].split(","))):
            up[top(i)] = top(first.setdefault(artist, i))
    alike = x.reshape(len(x), -1) @ x.reshape(len(x), -1).T
    for i, k in zip(*np.where(np.triu(alike, 1) > 0.995)):
        up[top(i)] = top(k)
    return np.array([top(i) for i in range(len(names))])


def left_out(x, keys, groups, weight, seed):
    names, each = np.unique(groups, return_inverse=True)
    part = (np.random.RandomState(seed).permutation(len(names)) % 5)[each]
    p = np.zeros((len(x), 24))
    for i in range(5):
        p[part == i] = chances(*fit(x[part != i], keys[part != i], weight), x[part == i])
    return p, part


def facts(sums, p):  # as in src/sure.rs
    notes, ours, each = nearer(sums), p.argmax(1), np.arange(len(p))
    low, high = (notes[each, :, (ours + up) % 12].sum(1) for up in (3, 4))
    third = np.where(ours >= 12, low, high) / (low + high + notes.mean((1, 2)))
    return np.stack([np.log(p.max(1) / (1 - p.max(1) + 1e-4)), third, np.ones(len(p))], 1)


def fit_sure(facts, right):
    def cost(v):
        p = 1 / (1 + np.exp(-facts @ v))
        slope = facts.T @ (p - right) / len(right) + 2e-3 * v * [1, 1, 0]
        return -np.log(np.where(right, p, 1 - p) + 1e-15).mean() + 1e-3 * (v[:2] ** 2).sum(), slope

    return minimize(cost, [1, 0, 0], jac=True, method="L-BFGS-B").x


if __name__ == "__main__":
    artists = dict(line.rstrip("\n").split("\t") for line in open(sys.argv[1]))
    rows = sorted(line.split("\t") for file in sys.argv[2:] for line in open(file))
    keys = np.array([int(r[1]) + 12 * int(r[2]) for r in rows])
    sums = np.array([[float(n) for n in r[4:]] for r in rows]).reshape(-1, 7, 12)
    x = ready(sums)
    groups = together([r[0] for r in rows], artists, x)
    known, ours, sure, numbers = np.tile(keys, 3), [], [], []
    for seed in range(3):
        p, part = left_out(x, keys, groups, WEIGHT, seed)
        ours.append(p.argmax(1))
        seen, right, now = facts(sums, p), p.argmax(1) == keys, np.zeros(len(x))
        for i in range(5):
            now[part == i] = 1 / (1 + np.exp(-seen[part == i] @ fit_sure(seen[part != i], right[part != i])))
        sure.append(now)
        numbers.append(fit_sure(seen, right))
    ours, sure = np.concatenate(ours), np.concatenate(sure)
    print(f"// {len(x)} tracks by {len(set(groups))} groups of artists, {(keys < 12).sum()} in major")
    for name, k in [("all", known >= 0), ("major", known < 12), ("minor", known >= 12)]:
        print(f"// left out, {name}: score {100 * points(ours, known)[k].mean():.1f}, right {100 * (ours == known)[k].mean():.1f}")
    for low, high in [(0, 0.5), (0.5, 0.6), (0.6, 0.7), (0.7, 0.8), (0.8, 0.9), (0.9, 1.01), (0.7, 1.01)]:
        k = (sure >= low) & (sure < high)
        print(f"// sure {low} to {high}: {k.mean():.3f} of the tracks, {(ours == known)[k].mean():.3f} of them right")
    print("// src/sure.rs: CHANCE {:.2f}, THIRD {:.2f}, OFFSET {:.2f}".format(*np.mean(numbers, 0)))
    profiles, offsets = fit(x, keys, WEIGHT)
    offsets -= offsets.mean()
    print(f"const OFFSET: [f64; 2] = [{offsets[0]:.2f}, {offsets[1]:.2f}];")
    print("#[rustfmt::skip]\nconst PROFILES: [[[f64; 12]; OCTAVES]; 2] = [")
    for mode in profiles.reshape(2, 7, 12):
        print("    [")
        for octave in mode:
            print("        [" + ", ".join(f"{n:5.2f}" for n in octave) + "],")
        print("    ],")
    print("];")
