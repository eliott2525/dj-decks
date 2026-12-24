"""Makes the table in src/profiles.rs from the numbers of examples/sums.rs. Needs numpy and scipy.

    python profiles.py sums.tsv [more.tsv ...]

Each key gets a score: the numbers of the track times the profile, turned to its tonic. We look for the two profiles
that give the right keys the highest chance (logistic regression). WEIGHT keeps them small, so that they don't learn
single tracks by heart. The first lines show the result on tracks that were left out: five parts, and each part is
judged by profiles made from the other four.
"""
import sys
import numpy as np
from scipy.optimize import minimize

WEIGHT = 1e-3


def ready(x):  # as in src/profiles.rs
    x = np.sqrt(x)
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


def left_out(x, keys, weight, seed):
    part = np.random.RandomState(seed).permutation(len(x)) % 5
    p = np.zeros((len(x), 24))
    for i in range(5):
        p[part == i] = chances(*fit(x[part != i], keys[part != i], weight), x[part == i])
    return p


if __name__ == "__main__":
    rows = sorted(line.split("\t") for file in sys.argv[1:] for line in open(file))
    keys = np.array([int(r[1]) + 12 * int(r[2]) for r in rows])
    x = ready(np.array([[float(n) for n in r[4:]] for r in rows]).reshape(-1, 7, 12))
    p = np.concatenate([left_out(x, keys, WEIGHT, seed) for seed in range(3)])
    known, ours, sure = np.tile(keys, 3), p.argmax(1), p.max(1)
    score = points(ours, known)
    print(f"// {len(x)} tracks. Left out: score {score.mean():.4f}, right {(ours == known).mean():.4f}")
    for low, high in [(0, 0.3), (0.3, 0.5), (0.5, 0.7), (0.7, 0.9), (0.9, 1.01)]:
        k = (sure >= low) & (sure < high)
        print(f"// chance {low} to {high}: {k.mean():.3f} of the tracks, {(ours == known)[k].mean():.3f} of them right")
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
