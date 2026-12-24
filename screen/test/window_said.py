"""What a window said about itself when it closed (`--close-after`): did it play, and draw all the time?
    window_said.py FILE [BEATS]        BEATS: it must be in a loop of so many"""

import json
import sys

told = json.loads(open(sys.argv[1]).read().strip().splitlines()[-1])
deck, sound = told["deck"], told["sound"]
print(f"{told['pictures']} pictures in {told['seconds']:.1f} s, the deck is {deck['state']}, at {deck['place']}")
print("sound:", sound)
assert deck["state"] == "playing", deck["state"]
# On a deck that stands still nothing changes, and nothing is drawn. One that plays has a new picture at each turn.
assert told["pictures"] > 100, told["pictures"]
assert told["panics"] == 0, told["panics"]
if len(sys.argv) > 2:
    assert deck["loop"] and deck["loop"]["beats"] == float(sys.argv[2]), deck["loop"]
