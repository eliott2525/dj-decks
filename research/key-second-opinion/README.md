# A second opinion on the key

**Question:** does a small neural model help [our key finder](../library/notes/02-key.md) when it isn't sure?

**Perhaps a little, and it isn't proven.** On 604 pieces that neither of them learned from, right keys went from 67.5% to 68.9%. Chance alone can make that much: the range is -0.7 to +3.3 points. The plan, written before, asked for a range above 0. So the finder in the library stays as it is, and we don't build this now.

- **The model that we tested can't ship.** S-KEY by Deezer may only be used for non-commercial research. So this measures what such a partner is worth.
- **It doesn't make the sure answers safer.** With as many sure keys as today, 13.9% of all pieces are sure and wrong, against 13.7% today.
- **It is slow.** S-KEY needs about 8.5 seconds for 2 minutes of music on one busy core. Ours needs a quarter of a second.

This ran on 24 December 2026, on answers that we had kept from the [first comparison](../library/notes/02-key.md#the-result). No music was fetched or played.

## What we did

Our finder says how sure it is, from 0 to 1. Below 0.5 it is "not sure": that is one piece in three. Only there, a small rule weighs both answers. It has 11 numbers. They say how much our 24 chances count, and how much a key gains when S-KEY names it, or a key close to it.

The rule was learned on 1,159 other pieces, and then fixed. Our finder had learned from those pieces, so there we used only answers that it gave without knowing the piece or its artist. The rule was chosen among three. Then it saw the 604 pieces once.

**Those 604 pieces aren't fresh.** Our finder's two versions had used them three times, and we knew S-KEY's own total. The rule had never seen them.

## The result

| 604 pieces | Ours | With S-KEY | Change, and the range that chance can make |
|---|---|---|---|
| **Right key** | 67.5% | 68.9% | **+1.3 (-0.7 to +3.3)** |
| A fifth away | 7.3% | 7.1% | |
| Relative key | 6.6% | 6.6% | |
| Parallel key | 4.6% | 4.5% | |
| Another key | 13.9% | 12.9% | |
| Score | 74.1 | 75.3 | +1.2 (-0.2 to +2.7) |
| Right in major (93) | 39.8% | 41.9% | |
| Right in minor (511) | 72.6% | 73.8% | |
| Sure and wrong, with as many sure ones | 13.7% | 13.9% | +0.2 (-2.2 to +2.3) |
| Pieces that S-KEY must hear | 0 | 33.4% | |

22 pieces became right, and 14 became wrong. On the 1,159 pieces for trying things out, each judged by a rule that hadn't seen it, the change was +0.8 (-0.5 to +2.1), from 66.0% to 66.8%.

**It is the neural model that helps, and not just any second program.** The same rule, learned anew for each partner:

| Partner | 1,159 pieces | 604 pieces |
|---|---|---|
| S-KEY | +0.8 (-0.5 to +2.1) | +1.3 (-0.7 to +3.3) |
| libKeyFinder, no AI | -0.4 (-1.3 to +0.6) | -0.7 (-2.2 to +0.8) |
| Essentia `edmm`, no AI | +0.2 (-0.5 to +0.9) | -1.3 (-2.8 to 0.0) |
| S-KEY's answers, mixed up between the pieces | -0.1 (-0.9 to +0.6) | -0.8 (-1.8 to 0.0) |

On the 604 pieces, S-KEY is 2.2 points better than its own mixed-up answers (+0.2 to +4.3). We calculated this one afterwards, so it is a hint. On the 1,159 pieces that gap was about 1 point, and its range held 0.

## Why so little

Pieces where our finder isn't sure:

| | 1,159 pieces | 604 pieces |
|---|---|---|
| Ours is right | 47.6% | 44.1% |
| S-KEY is right | 43.1% | 41.6% |
| Only S-KEY is right | 15.7% | 13.4% |
| **None of the two is right** | 36.7% | 42.6% |

The hard pieces are hard for both. S-KEY alone is even right a little less often there, so taking its key would make things worse. If somebody always knew whom to trust, we would win 6.4 points on the 1,159 pieces and 4.5 on the 604. The rule finds a part of that.

**What an agreement says** (1,159 pieces): when ours is sure and S-KEY says the same, 84.0% are right. When ours is sure and S-KEY says something else, 56.3%. So a second opinion could warn us of confident mistakes. But then S-KEY must hear every piece. The rule that does so lowered them from 12.5% to 11.6% of all pieces (-2.3 to +0.3), which isn't proven either.

**A trap:** the rule says "sure" more often, 84.3% of the pieces in place of 66.6%. Those extra ones are wrong more often, and sure mistakes go from 13.7% to 21.5% of all pieces. It happens with mixed-up answers too, so it says nothing about S-KEY. Whoever builds this must set a new limit for "sure".

## Which model could ship

Licences read at the source on 24 December 2026. The badge on GitHub often covers only the code.

| Model | Size | Right on the 604 pieces | Licence of the trained numbers | In an app that is sold? |
|---|---|---|---|---|
| [S-KEY](https://github.com/deezer/skey#-license) | 0.8 MB | 64.4%, measured by us | Only non-commercial research. [A copy](https://huggingface.co/musetric/skey-onnx) is marked MIT, and Deezer's own text says otherwise | No |
| [ASTX-KS-1](https://github.com/asterix-sh/astx-ks-1) | 0.5 MB | 68.5%, says its author | CC BY-NC 4.0. The code is MIT | No, or ask them |
| [Keysh](https://huggingface.co/dmckean44/keysh) | 0.7 MB | 71.8%, says its author | CC BY-NC-SA 4.0 | No |
| [MusicalKeyCNN](https://github.com/a1ex90/MusicalKeyCNN) | 1.9 MB | 66.7%, says its author | MIT for the whole folder, and the model is in it | Perhaps |
| [Basic Pitch](https://github.com/spotify/basic-pitch) | 0.2 MB | Doesn't find keys | Apache 2.0 | Yes, with its notice |

- **MusicalKeyCNN** learned from the same list as our finder, and that list [names no licence](../library/notes/02-key.md#licences). So it has the same open question. It may also make the same mistakes as ours.
- **Basic Pitch** by Spotify writes down the notes that it hears. It could be a better ear for our own finder, in place of a second opinion. Nobody tried that.
- We ran only S-KEY. The other models need the sound, and we may not fetch it again.

## What is missing to build one

1. **A model that we may ship.** MusicalKeyCNN, a permission, or a small one that we train ourselves.
2. **About 1,000 pieces with keys that we trust, and that no finder learned from.** About 7 of 100 pieces change their answer, so 604 pieces show a gain only from 3 points on (8 times out of 10). 1,000 show 2.3 points. **100 tracks show only 7 points.** They can tell if the finder works for the owner's music, and not which of two finders is better.
3. **Other pieces to learn the rule from.** MusicalKeyCNN and ASTX-KS-1 learned from our 1,159, so their answers there look too good.

## Try another finder

[`compare.py`](compare.py) does all of this for any two finders, from two lists of answers. It never touches music. It refuses lists with missing or double pieces.

```sh
# Learn the rule on pieces for trying things out, and see how it does on the ones that were left out
python compare.py fit dev.truth.tsv --first dev.ours.0.tsv dev.ours.1.tsv --second dev.other.tsv --rule rule.json
# Judge it once, on other pieces. Nothing is learned here
python compare.py exam exam.truth.tsv --first exam.ours.tsv --second exam.other.tsv --rule rule.json
```

The top of the file says what the lists look like. The lists of this test aren't in the repo: they hold answers about single tracks, and neither the keys nor S-KEY's answers are ours to publish.

## How it was checked

- The first step gives the same key as the finder in the library, for 604 of 604 pieces.
- An AI agent that didn't build it wrote the calculation again from nothing, before the exam. All numbers on the 1,159 pieces came out the same. Learning our finder again without any trace of the judged pieces changed the gain by 0.1 points.
- They planted 35 mistakes in the program, and the first tests found 7. With more tests, they now find 30 of 36. The six others change a setting or a detail of the rule, such as leaving out how sure S-KEY is, which made no difference here.
- **Choices that matter:** the gain on the 1,159 pieces is between +0.4 and +1.0 for 24 ways to divide them. With another limit than 0.5 for "not sure", it can fall to +0.1. Choosing the best of three rules made it look 0.2 to 0.3 points too good. The exam doesn't have that problem.
- The three other partners were run on the 604 pieces a few minutes after S-KEY, because a typing mistake had stopped them. The result with S-KEY was already there, and didn't run again.

**Not tried:** the owner's music, whole tracks, a Mac, S-KEY's memory, and any other model.
