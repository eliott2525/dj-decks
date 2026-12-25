"""Says whether a set went as it should, from what `set.py` wrote down while it ran. It starts nothing and waits for nothing,
so `test_set.py` can give it evenings with one known fault each.

It looks at what one can see from outside: did each planned failure really happen, what did the mixer say, how soon was
everything there again, and was anything missing that nobody had planned? Whether each number of the sound is right is the work
of `sets replay`."""

import bisect
import itertools
import math
import re
from collections import namedtuple

import look
import watch

Check = namedtuple("Check", "what right measured")

# So soon must everything be there again after a repair, and so soon must the mixer say what is missing, in seconds. It needs
# 0.1 s to be sure that a player is gone and 0.2 s for its card, and a new player 0.2 s until its first sound.
BACK, SAYS = 1.0, 0.5
# A piece may come 10 ms late, and a block of the card lasts 2.7 ms. When a processor of the computer stood still for longer
# than that, a gap says nothing about the programs. A piece is missed up to so many seconds later. A block is counted by the
# mixer, and the hands ask it every 0.02 s. How long its threads had to wait is looked at as often, and maybe just after that.
STOOD_PIECE, STOOD_BLOCK = 0.005, watch.LATE
AROUND, JUST_BEFORE, JUST_AFTER = 0.3, 0.06, 0.025
# A player that lost its place in the mixer is heard again so soon. Whatever is away for longer than that and the standstill
# together has another reason.
HEARD_AGAIN = 0.3
# With each byte of a song a player needs this part of one more, for what it knows about the song. Measured with 146 songs of 227
# to 305 million bytes in six sets of two hours. Then no life of 29 needed more than 0.48 million bytes more at its end.
WITH_SONG = 0.031
SONGS = 500_000
# Shorter lives say nothing about growth: so many samples, one a second.
ENOUGH = 60
# Of so many seconds of each life there must be a sample. Measured: 0.98 of them at least.
SAMPLED = 0.8
# So much of one processor can a program need, over half a minute. Measured: 0.09 for the mixer, and 0.04 for a player.
SHARE = 0.5

# When the mixer had no block to make for so long, it closes its outputs and asks where the controls are: `STOOD_STILL` in
# mixer/program/src/desk.rs. The card can have been away for a little less than the hands know, so this is a bit shorter.
ASKS_AGAIN = 0.095

# So much one failure adds at most to what the mixer counts of a player: its gaps, lost pieces and new connections. Measured in
# the real sets, 132 failures that were alone. What fails at one player adds nothing to the other one.
ADDS = {
    "crash": {"stops": 1, "connections": 1},
    "cable": {"stops": 1, "connections": 1},
    "freeze": {"stops": 1},
    "card": {"stops": 1},
    "card_stalls": {"stops": 1},
}
A_FROZEN_MIXER_ADDS = {"stops": 2, "jumps": 1}

# The small processes that watch the computer sleep in between, so they miss some standstills that are hardly longer than a block:
# 6 of 254 that had cost one. When the thread of the mixer slept just then, it knows itself that it was woken up too late. When it
# was making a block, nobody knows. That is 1 of 80 blocks that were missed, and never more than one in a set of ten minutes or two
# hours. So it is a question on a computer that stands still all the time: once for every four minutes in which it was seen, and
# after the first one, once for every 40 blocks. On any other computer it is a no. When it had no time in half of the set, the
# minutes don't count: such a set ends with 4 anyway, however short it is.
MINUTES, MISSED, NO_TIME = 4, 40, 0.5
# One block of the card that the mixer has counted without a plan: when, what, and why: `busy`, `unseen` or None. It was after the
# moment `since`, and so many `blocks` at once. `known` says that the mixer itself knows the reason.
Lost = namedtuple("Lost", "at what reason since blocks known")
# A press or a hand has so much to spare, in seconds: the 1 ms in rule 2 of `engine/SPEC.md`. The script of a player begins at most
# so long after its program, and a hand on the wheel moves once in so much time.
TO_SPARE, BEGINS, MOVES = 0.001, 0.5, 0.001
WHEEL = ("scratch", "edge")

# What is missing when no player is: the card itself, and the outputs that the mixer keeps closed.
CARD = "card"

HAD_TIME = "The computer had time for them"

KINDS = {
    "crash": "{who} crashes",
    "freeze": "{who} freezes",
    "cable": "The cable of {who} is out",
    "card": "The sound card is gone, and its driver says so",
    "card_stalls": "The sound card stops asking, and nobody says so",
    "hands": "Nobody hears the hands",
    "stick": "The stick of {who} is gone",
    "disk": "The disk with the logs is full",
    "busy": "Other programs take all processors",
}


def clock(at):
    if at < 0:
        # The mixer starts a little before the set.
        return f"-{clock(-at)}"
    return f"{int(at // 60)}:{at % 60:04.1f}"


def name(who):
    return "the mixer" if who == "mixer" else f"player {who}"


def words(kind, who):
    text = KINDS[kind].format(who=name(who))
    return text[0].upper() + text[1:]


# What the mixer may say about a player, and the state in which that is true.
ABOUT = {"sends nothing any more": "stopped", "is coming": "coming", "has a gap": "a gap", "hasn't come yet": "not yet"}


def _untrue(look):
    """The sentences of the mixer that don't fit what it counts in the same answer."""
    states, found = dict(zip("AB", (player["state"] for player in look["players"]))), []
    for line in look["says"]:
        about = re.match(r"Player ([AB]) (.*?)\.", line)
        if about and about[2] in ABOUT:
            true = states[about[1]] == ABOUT[about[2]]
        elif line.startswith("Neither player sends"):
            true = set(states.values()) == {"stopped"}
        elif line.startswith("The sound card of the mixer is gone"):
            true = look["card"] != "running"
        else:
            true = not (line.startswith("The outputs are closed") and look["open"])
        found += [] if true else [line]
    return found


class Failure:
    """One failure of the plan, as it really was. It happened between `begins` and `sure`. It was `over` when it was repaired,
    or when the program was started again. Each of them is None when that never came."""

    def __init__(self, number, plan, events):
        self.kind, self.who, self.plan = plan["what"], plan["who"], plan
        mine = {event["what"]: event for event in events if event.get("failure") == number}
        self.begins = mine["fails"]["at"] if "fails" in mine else None
        self.sure = mine["failed"]["at"] if "failed" in mine else None
        self.proof = mine["failed"]["proof"] if "failed" in mine else False
        self.over = mine["mended"]["at"] if "mended" in mine else None
        if self.kind == "busy" and self.over is not None:
            # They should get all processors. Half of one is already more than somebody who isn't there.
            self.proof = mine["mended"].get("used", 0) > 0.5 * (self.over - self.begins)
        if self.kind == "crash" and self.begins is not None:
            again = (one["at"] for one in events if one["what"] == "starts" and one["who"] == self.who)
            self.over = next((at for at in again if at > self.begins), None)
        # What the mixer said, and how long after the beginning. How long after the repair everything was there again.
        self.says = self.said_after = self.back_after = None
        self.is_back = None
        # Whether the outputs stay closed for as long as nobody hears the hands.
        self.closes = False

    def players(self):
        """Whose sound can be missing because of it."""
        if self.closes:
            return "AB"
        if self.kind in ("stick", "disk", "hands"):
            return ""
        return self.who if self.who in ("A", "B") else "AB"

    def stops_card(self):
        """Whether the card can lose blocks because of it, or the outputs can be closed. One player that is away is no reason."""
        return self.who == "mixer" or self.kind in ("card", "card_stalls", "busy") or self.closes

    def sentence(self):
        """What the mixer has to say about it. None when it can't, or needs not."""
        if self.kind in ("card", "card_stalls"):
            return "sound card of the mixer is gone"
        if self.kind in ("crash", "freeze", "cable") and self.who != "mixer":
            return f"Player {self.who} sends nothing"
        return None


class Evening:
    """Puts the events of a set in order."""

    def __init__(self, plan, events):
        of = lambda what: [event for event in events if event["what"] == what]
        self.plan, self.seen, self.turns, self.told = plan, of("seen"), of("turn"), of("told")
        self.wrong, self.ends = of("wrong"), of("ends")
        # Whether the logs have a small disk of their own. Without it, a program writes to a full disk all its life.
        self.mount = next((one.get("mount") for one in of("set")), None)
        # In a long set there can be a hundred thousand of them.
        self.stands = sorted((one["at"], one["late"]) for one in of("stands"))
        # The same for the threads of one player, which excuses nobody else.
        self.waits = {who: sorted((one["at"], one["late"]) for one in of("waits") if one["who"] == who) for who in "AB"}
        self.end = max((event["at"] for event in events), default=0.0)
        self._blocks = None
        # How long a block of the card lasts.
        self.block = next((one["block"] / one["rate"] for one in of("set") if "block" in one), 128 / 48_000)
        self.whole = any(event["whole"] for event in of("end"))
        self.times = [one["at"] for one in self.seen]
        # From when to when each player ran, for all of its lives.
        self.lives = {"A": [], "B": []}
        for start in of("starts"):
            if start["who"] in self.lives:
                over = (one["at"] for one in self.ends if (one["who"], one["life"]) == (start["who"], start["life"]))
                self.lives[start["who"]].append((start["at"], next(over, self.end)))
        self.mixers = [one["at"] for one in of("starts") if one["who"] == "mixer"]
        # The same for every program: (who, life): (from, to).
        over = {(one["who"], one["life"]): one["at"] for one in self.ends}
        self.ran = {(one["who"], one["life"]): (one["at"], over.get((one["who"], one["life"]), self.end)) for one in of("starts")}
        self.failures = [Failure(number, one, events) for number, one in enumerate(plan["failures"])]
        for one in self.failures:
            # A mixer that starts, wakes up or gets its card back plays nothing and takes nothing until the hands have said where
            # they are.
            one.closes = one.kind == "hands" and one.begins is not None and any(
                other.begins is not None and other.begins <= self._until(one) and self._until(other) >= one.begins
                for other in self.failures
                if other.who == "mixer" or other.kind in ("card", "card_stalls") and self._until(other) - (other.begins or 0) > ASKS_AGAIN
            )
        for one in self.failures:
            if one.begins is not None:
                self._proof(one)
                self._said(one)
                self._back(one)

    def between(self, since, until):
        """What was seen in this time."""
        return self.seen[bisect.bisect_left(self.times, since) : bisect.bisect_right(self.times, until)]

    def before(self, at):
        """The last thing that was seen before this moment."""
        place = bisect.bisect_left(self.times, at)
        return self.seen[place - 1] if place else None

    def missing(self, seen, players="AB"):
        """What isn't there in this answer of the mixer, although it should be when nothing has failed."""
        look, at = seen["look"], seen["at"]
        found = [] if look["card"] == "running" else ["the sound card"]
        found += [] if look["open"] else ["the outputs"]
        running = [who for who in players if any(since <= at <= until for since, until in self.lives[who])]
        return found + [f"player {who}" for who in running if look["players"]["AB".index(who)]["state"] != "playing"]

    def _until(self, one):
        return self.end if one.over is None else one.over

    def _unasked(self, since, until):
        """For how long nobody could ask the mixer in this time, because the hands were away. What was missing then, nobody knows."""
        away = [one for one in self.failures if one.kind == "hands" and one.begins is not None]
        return sum(max(0.0, min(until, self._until(one)) - max(since, one.begins)) for one in away)

    def _asks(self, at):
        """The first moment from this one on at which somebody can ask."""
        away = [one for one in self.failures if one.kind == "hands" and one.begins is not None]
        return next((self._until(one) for one in away if one.begins <= at < self._until(one)), at)

    def _asked(self, since, seconds):
        """When somebody could ask the mixer for so long in all since this moment."""
        until = since + seconds
        while (more := since + seconds + self._unasked(since, until)) > until + 1e-6:
            until = more
        return until

    def _beside(self, one, since, until):
        """Other failures in this time that can hide what this one does, or do the same."""
        return [
            other
            for other in self.failures
            if other is not one and other.begins is not None and set(other.players()) & set(one.players())
            if other.begins <= until and self._until(other) >= since
        ]

    def _proof(self, one):
        """Whether a failure happened that only the mixer can see."""
        first, after = self.before(one.begins), self.between(one.begins, self._asks(self._until(one)) + BACK)
        if not after and one.kind in ("cable", "card", "card_stalls"):
            # Nobody could ask, and then the mixer itself was away. When it comes back it has forgotten all of it.
            one.proof = None
            return
        changed = lambda count: any(at["life"] != first["life"] or count(at["look"]) != count(first["look"]) for at in after)
        if one.kind == "cable" and first:
            player = "AB".index(one.who)
            if changed(lambda look: look["players"][player]["connections"]):
                one.proof = True
            elif f"player {one.who}" not in self.missing(first) and any(a <= one.begins < b for a, b in self.lives[one.who]):
                # A cable that is out until the end of the set never connects again.
                gone = any(at["look"]["players"][player]["state"] != "playing" for at in after)
                one.proof = gone and self._until(one) > self.end - BACK
        if one.kind in ("card", "card_stalls") and first:
            if changed(lambda look: look["losses"]) or any("the sound card" in self.missing(at) for at in after):
                one.proof = True
            elif not self.missing(first, "") and self._until(one) - one.begins > 0.3:
                one.proof = False
        if one.kind == "hands" and one.over is not None:
            # The mixer asks again as soon as somebody is there.
            asked = any(one.over <= told["at"] <= one.over + BACK for told in self.told)
            heard = any(turn["sent"] for turn in self.turns if one.sure < turn["at"] < one.over)
            one.proof = False if heard else asked or None

    def _said(self, one):
        sentence = one.sentence()
        for at in self.between(one.begins, self._until(one)) if sentence else ():
            for line in at["look"]["says"]:
                if sentence in line or ("Neither player" in line and one.who):
                    one.says, one.said_after = line, at["at"] - one.begins - self._unasked(one.begins, at["at"])
                    return

    def _back(self, one):
        """When everything was there again. When something else has failed meanwhile, the last repair counts."""
        if not one.players() or one.over is None:
            return
        since = one.over
        while True:
            back = next((at["at"] for at in self.between(since, self.end) if not self.missing(at, one.players())), None)
            later = [self._until(other) for other in self._beside(one, since, back or self.end)]
            if not later or max(later) <= since:
                break
            since = max(later)
        one.is_back = back is not None
        one.back_after = (back or self.end) - since - self._unasked(since, back or self.end)

    def stood(self, since, until):
        """The longest time for which a processor stood still in this time, in seconds."""
        some = self.stands[bisect.bisect_left(self.stands, (since, 0)) : bisect.bisect_right(self.stands, (until, math.inf))]
        return max((late for _, late in some), default=0.0)

    def excused(self):
        """The part of the set in which a computer without time could be the reason of a gap."""
        some, until = 0.0, 0.0
        for at, late in self.stands:
            if late > STOOD_PIECE or self.still(at - AROUND, at, STOOD_BLOCK) >= 2 * STOOD_PIECE:
                some += max(0.0, min(at + AROUND, self.end) - max(at - AROUND, until))
                until = max(until, at + AROUND)
        return some / max(self.end, 1)

    def still(self, since, until, least=STOOD_PIECE):
        """For how long processors stood still in this time, all in all. Two at the same time count once."""
        # Each of them is written down when it is over.
        some = self.stands[bisect.bisect_left(self.stands, (since, 0)) : bisect.bisect_right(self.stands, (until + 10, math.inf))]
        total, over = 0.0, since
        for begun, ended in sorted((at - late, at) for at, late in some if late >= least):
            total += max(0.0, min(ended, until) - max(begun, over))
            over = max(over, ended)
        return total

    def late_pieces(self, since, until):
        """Whether the computer can have made a piece late in this time. A piece may be 10 ms late. What one standstill takes of that
        comes back slowly, so many short ones one after the other are as bad as a long one."""
        long = self.stood(since - AROUND, until + AROUND) > STOOD_PIECE
        return long or self.still(since - AROUND, until + JUST_AFTER, STOOD_BLOCK) >= 2 * STOOD_PIECE

    def lost_a_block(self, at, since=None):
        """Why the card can have missed a block at this moment, or since that one."""
        since = at - JUST_BEFORE if since is None else since
        return self.planned(at, CARD, since) or ("busy" if self.stood(since, at + JUST_AFTER) >= STOOD_BLOCK else None)

    def counted_since(self, before, after):
        """Since when the mixer can have counted what is new in the second of these answers. The hands ask all the time, and only
        write down what is new. While they were away, nobody asked."""
        away = [one.begins for one in self.failures if one.kind == "hands" and one.begins is not None and one.begins <= after["at"] and self._until(one) >= before["at"]]
        return min([after["at"], *(max(before["at"], begins) for begins in away)]) - JUST_BEFORE

    def blocks(self):
        """Every time that the card got no block or a late one without a plan, as [`Lost`]."""
        if self._blocks is None:
            found, life, most = [], None, 0
            for before, after in zip(self.seen, self.seen[1:]):
                if before["life"] != after["life"]:
                    continue
                if life != after["life"]:
                    life, most = after["life"], look.own(before["look"])
                # Whether the mixer itself can be the reason. It never counts the reason later than the block.
                known, most = look.own(after["look"]) <= most, max(most, look.own(after["look"]))
                since = self.counted_since(before, after)
                for count, text in [("left_out", "the card got no block"), ("late", "a block came too late")]:
                    more = after["look"][count] - before["look"][count]
                    if more > 0 and (reason := self.lost_a_block(after["at"], since)) != "planned":
                        found.append(Lost(after["at"], text, "busy" if known else reason, since, more, known))
            busy = [one for one in found if one.reason == "busy"]
            # Many blocks at once are no standstill that was too short to be seen.
            unseen = [one.blocks for one in found if one.reason is None]
            most = max(1, len(busy) // MISSED) if busy else 0
            if self.excused() < NO_TIME:
                most = min(most, len({one.at // 60 for one in busy}) // MINUTES)
            few = len(unseen) <= most and all(more == 1 for more in unseen)
            self._blocks = [one._replace(reason=one.reason or ("unseen" if few else None)) for one in found]
        return self._blocks

    def reason(self, at, what, since=None):
        """Why this can be missing at this moment, or since that one: `planned`, `busy` when the computer had no time, or None.
        `what` is `A`, `B`, or CARD for what the players have nothing to do with."""
        return self.planned(at, what, since) or ("busy" if self.late_pieces(at if since is None else since, at) else None)

    def planned(self, at, what, since=None):
        """Why this can be missing at this moment, or since that one, when somebody planned it: `planned`, or None."""
        since = at if since is None else since
        for one in self.failures:
            hits = one.stops_card() if what == CARD else what in one.players()
            if hits and one.begins is not None and one.begins - 0.01 <= at and since <= self._until(one) + BACK:
                return "planned"
        # A player that starts or ends, and a mixer that starts.
        moments = self.mixers + [moment for life in self.lives.get(what, ()) for moment in life]
        # Its sound ends when its script does. The program may need a little longer.
        moments += [life["until"] for life in self.plan["lives"].get(what, ())]
        if any(-0.05 <= at - moment and since - moment <= BACK for moment in moments):
            return "planned"
        return None


    def adds(self, who, count, since, until):
        """How much the failures of the plan can have added to this count of a player in this time."""
        most = 0
        for one in self.failures:
            if one.begins is not None and one.begins - 0.01 <= until and since <= self._until(one) + BACK:
                if one.kind == "busy":
                    return float("inf")
                if one.who == "mixer":
                    most += A_FROZEN_MIXER_ADDS.get(count, 0)
                elif one.who in (who, None):
                    most += ADDS.get(one.kind, {}).get(count, 0)
        return most

    def slowed(self, who, since, until, over=None):
        """Why this player can have been late in this time: `planned`, `busy` or None. A cable that is out is no reason. A block
        that began then was ready when it was `over`: a planned failure can come in the middle of it."""
        for one in self.failures:
            slows = one.kind == "busy" or (one.kind, one.who) == ("freeze", who)
            if slows and one.begins is not None and one.begins - 0.01 <= max(until, over or 0.0) and self._until(one) + BACK >= since:
                return "planned"
        if self.late_pieces(since, until):
            return "busy"
        return "busy" if any(since - AROUND <= at <= until + AROUND and late >= STOOD_BLOCK for at, late in self.waits[who]) else None

    def pressed_late(self, who, life, report):
        """Why presses and movements of a hand came late in this life: `planned`, `busy` or None. That needs less than a late block.
        But each time that was lost explains only what falls into it."""
        begun, over = self.ran[who, life]
        planned = [(one.begins, self._until(one) + BACK) for one in self.failures
                   if (one.kind == "busy" or (one.kind, one.who) == ("freeze", who)) and one.begins is not None]
        # A wait is somewhere in the time since the last question. A standstill is seen when it is over.
        waits = [(at - late - JUST_BEFORE, at, late) for at, late in self.waits[who] if begun <= at <= over and late >= TO_SPARE]
        stands = [(at - late, at) for at, late in self.stands if begun <= at <= over and late >= STOOD_BLOCK]
        steps = [line.split() for line in self.plan["lives"][who][life - 1]["script"].splitlines()]
        pressed = [float(at) for at, what, *_ in steps if what not in (*WHEEL, "end")]
        # The player itself gives each song to the deck, and then its beats when they are found.
        pressed += [load[when] for load in report.get("loads", ()) for when in ("on_deck_at", "beats_at") if load.get(when) is not None]
        pressed = sorted(begun + at for at in pressed)
        for reason, own in [("planned", 0), ("busy", 1)]:
            most = 0
            for at, what, *rest in steps:
                if what in WHEEL:
                    on, off = begun + float(at), begun + float(at) + float(rest[0])
                    lost = sum(until - since for since, until in planned if since - BEGINS <= off and on <= until)
                    # The processes that watch, and the player itself, can all tell the same standstill. It counts once.
                    waited = sum(late for since, until, late in waits if since - BEGINS <= off and on <= until)
                    lost += own * max(waited, self.still(on, off + BEGINS, STOOD_BLOCK))
                    # It is counted in whole movements, and the first one may have begun before it.
                    most += 1 + int(min(lost, off - on) / MOVES + 0.01) if lost else 0
            times = planned + own * [*((since, until) for since, until, _ in waits), *stands]
            if report["late"]["presses"] <= _fall_into(pressed, times) and report["late"]["hands"] <= most:
                return reason
        return None

    def was_full(self, who, life):
        """Whether the disk was full when this life of a player came to its end and wrote its report."""
        since, until = self.ran[who, life]
        since = until - BACK if self.mount else since
        return any(one.kind == "disk" and one.begins is not None and one.begins <= until and self._until(one) >= since for one in self.failures)


def _fall_into(presses, lost):
    """How many of these presses fall into one of these times, at most. When its script really began, a player doesn't say, only that
    it is the same for all of them. So every beginning is tried."""
    edges, times = [], []
    for since, until in sorted(lost):
        if times and since <= times[-1][1]:
            since, before = times.pop()
            until = max(until, before)
        times.append((since, until))
    for since, until in times:
        for press in presses[bisect.bisect_left(presses, since - BEGINS) : bisect.bisect_right(presses, until)]:
            edges += [(max(since - press, 0.0), 0, 1), (min(until - press, BEGINS), 1, -1)]
    return max(itertools.accumulate(step for _, _, step in sorted(edges)), default=0)


# What a player can say in its report beside its late blocks, and what it means. For the first ones somebody has to be slow.
PRESSES = [("/late/presses", "presses came late"), ("/late/hands", "movements of a hand came late")]
SLOW = [("/late/stood_still_ms", "ms its sound stood still")]
NEVER = [("/missing_frames", "missing frames"), ("/memory/allocations", "times memory was reserved in its sound"), ("/sound/broken", "numbers that aren't numbers"),
         ("/card_errors/xruns", "times its card had no sound"), ("/card_errors/other", "other errors of its card")]


def _said(report, place):
    for name in place.strip("/").split("/"):
        report = report[name]
    return report


def _endings(evening, reports):
    """How each program ended, and what the players said about themselves then."""
    odd, slow, told, lost, late = [], [], 0, [], []
    for end in evening.ends:
        who, life, code = end["who"], end["life"], end["code"]
        life_of = f"{name(who)}, life {life}"
        if end["how"] == "crash":
            if code != -9:
                odd.append(f"{life_of} was gone with {code} before anybody ended it")
            continue
        if who == "mixer":
            if code != 0:
                odd.append(f"{life_of} ended with {code}")
            continue
        report = (reports or {}).get((who, life))
        if reports is not None and report is None or code == 2:
            # It says so with a 2.
            full = evening.was_full(who, life)
            (lost if full and code == 2 else odd).append(life_of if full and code == 2 else f"{life_of} ended with {code} and has no report")
            continue
        if code not in (0, 1):
            odd.append(f"{life_of} ended with {code}")
            continue
        reason = evening.slowed(who, *evening.ran[who, life])
        if report is None:
            if code == 1:
                slow.append((end["at"], f"{life_of} ended with 1", reason))
            continue
        told += 1
        since = evening.lives[who][life - 1][0]
        # It counts from the first block, about 0.1 s later.
        for one in report["late"]["events"]:
            begun = since + one["at"]
            late.append((begun, f"player {who} had {one['blocks']} late blocks", evening.slowed(who, begun, begun, begun + one.get("took_us", 0.0) / 1e6)))
        presses = [f"{count:,} {what}" for place, what in PRESSES if (count := _said(report, place))]
        slows = [f"{count:,} {what}" for place, what in SLOW if (count := _said(report, place))]
        # It lists only so many of them with their moment.
        if (count := report["late"]["blocks"] - sum(one["blocks"] for one in report["late"]["events"])) > 0:
            slows.append(f"{count:,} more late blocks")
        nevers = [f"{count:,} {what}" for place, what in NEVER if (count := _said(report, place))]
        odd += [f"{life_of}: {what}" for what in nevers]
        if presses:
            slow.append((end["at"], f"{life_of}: {', '.join(presses)}", evening.pressed_late(who, life, report)))
        if slows:
            slow.append((end["at"], f"{life_of}: {', '.join(slows)}", reason))
        if code == 1 and not (presses or slows or nevers or report["late"]["blocks"]):
            odd.append(f"{life_of} ended with 1, and its report doesn't say why")
        if code == 0 and nevers:
            odd.append(f"{life_of} ended with 0 all the same")
    planned = [text for _, text, reason in slow if reason == "planned"]
    slow = [one for one in slow if one[2] != "planned"]
    if reports is None:
        text = f"{len(evening.ends)} endings. Nobody has kept what the players said"
    else:
        text = f"{len(evening.ends)} endings, {told} reports"
    text += f". Because of a failure of the plan: {'; '.join(planned)}" if planned else ""
    text += f". No report, because the disk was full: {'; '.join(lost)}" if lost else ""
    checks = [Check("Each program ended as it should, and no player says that something was wrong", False if odd else _worst(slow),
                    "; ".join([*odd, *([_some(slow)] if slow else [])]) or text)]
    late, planned = [one for one in late if one[2] != "planned"], sum(one[2] == "planned" for one in late)
    if reports is not None:
        checks.append(Check("The players had every block ready in time", _worst(late) if told else None,
                            _some(late) if late else f"{told} reports, and {planned} times late because of a failure of the plan"))
    return checks


def _surprises(evening):
    """What was missing without a plan: when, what, and whether the computer was too busy."""
    found, gone = [], {}
    # What is missing now, and since when and why it is so without a plan. None as long as the plan is the reason.
    for at in [*evening.seen, None]:
        now = set(evening.missing(at)) if at else set()
        over = at["at"] if at else evening.end
        for what in [what for what in gone if what not in now]:
            if told := gone.pop(what):
                since, reason = told
                if reason == "busy" and over - since > HEARD_AGAIN + evening.still(since - AROUND, over):
                    # Nobody is away for seconds because a processor stood still for some milliseconds.
                    reason = None
                found.append((since, f"{what} was missing for {over - since:.2f} s", reason))
        for what in sorted(now):
            if gone.get(what) is None:
                # Also when it began with a failure of the plan, and goes on for too long after it.
                reason = evening.reason(over, what[-1] if what.startswith("player") else CARD)
                gone[what] = None if reason == "planned" else (over, reason)
    # Something can be gone and back between two looks. The mixer counts it.
    for before, after in zip(evening.seen, evening.seen[1:]):
        if before["life"] != after["life"]:
            continue
        for who, one, two in zip("AB", before["look"]["players"], after["look"]["players"]):
            for count, text in [("stops", "had a gap"), ("jumps", "lost pieces on the way"), ("connections", "connected again")]:
                # It was at some moment between the two looks, and they are far apart when nobody could ask.
                more, since, until = two[count] - one[count], before["at"], after["at"]
                if more <= 0:
                    continue
                reason = evening.reason(until, who, since)
                if reason == "planned" and evening._unasked(since, until) and more > evening.adds(who, count, since, until):
                    # Nobody saw them one by one, so they are counted: the plan explains only so many.
                    reason, text = "busy" if evening.late_pieces(since, until) else None, f"{text}, {more} times"
                if reason != "planned":
                    found.append((until, f"player {who} {text}", reason))
        if after["look"]["losses"] > before["look"]["losses"] and (reason := evening.lost_a_block(after["at"], evening.counted_since(before, after))) != "planned":
            found.append((after["at"], "the card was gone", reason))
    return sorted(found + [(one.at, one.what, one.reason) for one in evening.blocks()], key=lambda one: one[0])


def _worst(found):
    """No when something has no reason, None when the computer was the reason, yes when there is nothing."""
    reasons = [reason for _, _, reason in found]
    return False if None in reasons else None if reasons else True


WHY = {None: "", "busy": ", when the computer stood still", "unseen": ", and the computer stood still all the time"}


def _some(found):
    # What has no reason comes first, because only that makes it a no.
    found = sorted(found, key=lambda one: list(WHY).index(one[2] if one[2] != "unseen" else None))
    lines = [f"{clock(at)} {text}{WHY[reason]}" for at, text, reason in found]
    return "; ".join(lines[:5]) + (f"; and {len(lines) - 5} more" if len(lines) > 5 else "") or "nothing"


def _needs(evening, samples):
    """What the programs need: memory, threads, files and time. `samples` has a line for each second of each program."""
    lives, asked = {}, {}
    for one in samples:
        lives.setdefault((one["who"], one["life"]), []).append(one)
        if one["who"] != "mixer":
            # A song needs a hundred times more memory than everything else, and each one has another length.
            if one.get("songs") is None:
                continue
            one = {**one, "private": one["private"] - (1 + WITH_SONG) * one["songs"]}
        asked.setdefault((one["who"], one["life"]), []).append(one)

    holes = []
    for (who, life), (since, until) in sorted(evening.ran.items()):
        many = len(lives.get((who, life), ()))
        if many < SAMPLED * (until - since) - 2:
            holes.append(f"{name(who)}, life {life}: {many} of {until - since:.0f} seconds")
    checks = [Check("Somebody looked at each program once a second", not holes, "; ".join(holes) or f"{len(evening.ran)} lives")]

    grown, judged, least = [], {"mixer": 0, "A": 0, "B": 0}, {}
    for (who, life), some in sorted(lives.items()):
        if len(some) >= ENOUGH:
            # Threads and files have nothing to do with the songs.
            grown += [(who, life, *one) for one in watch.grows([{**one, "private": 0} for one in some])]
    for (who, life), some in sorted(asked.items()):
        if len(some) >= ENOUGH:
            judged[who] += 1
            songs = SONGS if who != "mixer" else 0
            grown += [(who, life, *one) for one in watch.grows([{**one, "threads": 0, "files": 0} for one in some], songs)]
            # Half of the life lies between the two quarters that are compared.
            least[who] = min(least.get(who, math.inf), (watch.MORE["private"] + songs) / (len(some) / 2))
    # Both players are the same program, so one of them says enough about it.
    never = [who for who, many in [("the mixer", judged["mixer"]), ("any player", judged["A"] + judged["B"])] if not many]
    text = "; ".join(f"{name(who)}, life {life}: {what} from {before:,.0f} to {after:,.0f}" for who, life, what, before, after in grown)
    text = text or ", ".join(f"{name(who)}: {judged[who]} lives long enough, and {least[who] / 1000:.1f} kB more each second would be found" for who in judged if judged[who])
    text += f"{'. ' if text else ''}Not judged, because no life was long enough: {', '.join(never)}" if never else ""
    checks.append(Check("No program needs more and more memory, threads or files", False if grown else None if never else True, text))

    most, hungry = {}, []
    for (who, life), some in sorted(lives.items()):
        if len(some) <= 30:
            continue
        share = max((after["cpu"] - before["cpu"]) / (after["at"] - before["at"]) for before, after in zip(some, some[30:]))
        most[who] = max(most.get(who, 0), share)
        if share > SHARE:
            hungry.append(f"{name(who)}, life {life}: {share:.0%} of a processor")
    looked = ", ".join(f"{name(who)} {share:.1%}" for who, share in most.items())
    checks.append(Check("No program needs much time of a processor", False if hungry else True if looked else None,
                        "; ".join(hungry) or (f"{looked} at most, over half a minute" if looked else "not judged, because no life was long enough")))
    return checks


def judge(plan, events, samples=None, reports=None):
    """Gives the failures and the checks. `reports` are what the players said about themselves, as (player, life): report, with
    None for one that couldn't be read. Without `samples` or `reports` nothing is said about them."""
    evening, checks = Evening(plan, events), []

    def check(what, right, measured):
        checks.append(Check(what, right, measured))

    why = [one["why"] for one in evening.wrong]
    check("The set came to its end, and no program ended or stood still by itself", evening.whole and not why, " ".join(why) or clock(plan["seconds"]))

    never = [one for one in evening.failures if not one.proof and one.proof is not None]
    unseen = sum(one.proof is None for one in evening.failures)
    text = "; ".join(f"{clock(one.plan['at'])} {words(one.kind, one.who)}: it didn't" for one in never[:5])
    done = f"{len(evening.failures) - unseen} of {len(evening.failures)}"
    short = sum(one.over is not None and one.over - one.begins < min(one.plan["lasts"], evening.end - one.begins) - 0.5 for one in evening.failures if one.begins is not None)
    check("Every planned failure really happened", not never, text or done + (f". {unseen} couldn't be seen from outside" if unseen else "")
          + (f". {short} were shorter than planned" if short else ""))

    # Only failures that were alone and long enough: the mixer needs some time to be sure, and it says one thing at a time. Time in
    # which nobody could ask it doesn't count, and hands that are away are nothing that it has to say.
    mute, slowest, heard = [], 0.0, 0
    for one in evening.failures:
        lasted = evening._until(one) - one.sure - evening._unasked(one.sure, evening._until(one)) if one.proof and one.sure is not None else 0
        beside = evening._beside(one, one.begins - BACK, evening._asked(one.begins, SAYS)) if one.sentence() and lasted > SAYS else ()
        if one.sentence() and lasted > SAYS and all(other.kind == "hands" for other in beside):
            if one.said_after is None or one.said_after > SAYS:
                needed = lasted if one.said_after is None else one.said_after
                busy = needed <= SAYS + evening.still(one.begins, one.begins + needed)
                mute.append((one.begins, f"nothing about: {words(one.kind, one.who)}", "busy" if busy else None))
            else:
                slowest, heard = max(slowest, one.said_after), heard + 1
    could = sum(one.sentence() is not None for one in evening.failures)
    # Yes only when it was asked, or when there was nothing to say.
    check("The mixer says what is missing", _worst(mute) if mute or heard or not could else None,
          _some(mute) if mute else f"after {slowest:.2f} s at most, {heard} of {could} failures. The others were too short, not alone, or nobody could ask" if could else "nothing failed that it has to say")

    untrue = [(at["at"], line, None) for at in evening.seen for line in _untrue(at["look"])]
    check("What the mixer says is true", not untrue, _some(untrue) if untrue else f"looked at {len(evening.seen):,} answers")

    slow = []
    for one in evening.failures:
        if one.is_back is not None and (not one.is_back or one.back_after > BACK) and one.over < evening.end - BACK:
            # Only as much later as the computer stood still.
            busy = one.back_after <= BACK + evening.still(one.over, one.over + one.back_after)
            gone = f"not back after {one.back_after:.1f} s" if one.is_back else "it never came back"
            slow.append((one.begins, f"{words(one.kind, one.who)}: {gone}", "busy" if busy else None))
    back = [one.back_after for one in evening.failures if one.is_back]
    check("After each repair, everything is there again", _worst(slow), _some(slow) if slow else f"after {max(back):.2f} s at most, {len(back)} repairs" if back else "nothing had to be repaired")

    found = _surprises(evening)
    check("Nothing was missing that nobody had planned", _worst(found), _some(found))

    checks += _endings(evening, reports)

    excused, longest = evening.excused(), max((late for _, late in evening.stands), default=0)
    check(HAD_TIME, True if excused < NO_TIME else None,
          f"it stood still for {longest * 1000:.0f} ms at most, and in {excused:.1%} of the set a player could be late because of it")

    lost = max((at["look"]["not_saved"] for at in evening.seen), default=0)
    check("The mixer has kept everything on its tapes", lost == 0, f"{lost} entries are missing")

    if samples is not None:
        checks += _needs(evening, samples)
    return evening.failures, checks


def code(checks):
    """The number with which `set.py` ends."""
    answers = {check.what: check.right for check in checks}
    return 1 if False in answers.values() else 4 if answers.get(HAD_TIME, True) is None else 3 if None in answers.values() else 0


# What the judge also finds when a computer has no time for the programs, and how long it may last then, on top of the standstill.
# Everything else must be right even then. The names are the ones in `three/sets/src/judge/mod.rs`. The judge knows the
# standstills itself, and has left out what a short one explains.
BLOCKS, CLOCKS = "the card gets every block that it asks for", "the clocks are corrected"
NEEDS_TIME = {
    BLOCKS: 0.01,
    "no piece is missing or in the wrong place without a reason": HEARD_AGAIN,
    "no sound ends without a reason": HEARD_AGAIN,
    "the room isn't silent without a reason": HEARD_AGAIN,
    "a player whose slider is up is heard": HEARD_AGAIN,
    CLOCKS: 0.0,
    "everything is back soon after a failure": BACK,
    "the mixer says what is missing": SAYS,
}
# The judge gives so many moments of one check at most.
MOMENTS = 1000


def _moments(check, later):
    """When the judge has found something in this check: the moment in seconds of the set, and for how long. None when it hasn't
    said all of them."""
    if (at := check.get("at")) is not None:
        lasts = check["lasts"]
        return list(zip(at, lasts)) if 0 < len(at) < MOMENTS and len(at) == len(lasts) else None
    # An older judge tells only the first ones, in words, on a clock of its own.
    times = re.match(r"(\d+) times", check["measured"])
    found = [(int(h) * 3600 + int(m) * 60 + float(s) - later, float(long or 0) / 1000)
             for h, m, s, long in re.findall(r"at (\d+):(\d\d):(\d\d\.\d+)(?:[^;]*? for ([\d.]+) ms)?", check["measured"])]
    return found if times and found and int(times[1]) == len(found) else None


def _explained(evening, moments):
    """Whether the mixer has a reason for each block that the judge has missed. What it has counted once explains one block."""
    left = {number: one.blocks for number, one in enumerate(evening.blocks()) if one.known or one.reason == "unseen"}
    for at, lasts in moments:
        blocks = max(1, round(lasts / evening.block))
        fits = (number for number, more in left.items() if more >= blocks and evening.blocks()[number].since <= at <= evening.blocks()[number].at + JUST_AFTER)
        if (number := next(fits, None)) is None:
            return False
        left[number] -= blocks
    return True


def _excused(evening, check, later):
    """Whether the computer stood still at each moment of this check. One standstill excuses its own moment, and nothing else."""
    if check["what"] not in NEEDS_TIME or not (moments := _moments(check, later)):
        return False
    if check["what"] == CLOCKS:
        # A block that is made late is farther from its line by as much as the computer stood still just then. The judge allows
        # 5 ms to each block, and here `lasts` is only what is more than that.
        return all(STOOD_BLOCK <= (stood := evening.stood(at - JUST_BEFORE, at + JUST_AFTER)) and lasts <= stood for at, lasts in moments)
    blocks = check["what"] == BLOCKS
    rest = [(at, lasts) for at, lasts in moments
            if not (evening.late_pieces(at, at + max(0.0, lasts - AROUND)) or blocks and evening.lost_a_block(at) == "busy")
            or lasts > NEEDS_TIME[check["what"]] + evening.still(at - AROUND, at + max(AROUND, lasts))]
    return not rest or blocks and _explained(evening, rest)


def _sent(evening, players):
    """What the replay says about the sound of each life of a player. It follows from its script alone. So nothing that fails
    around it may change a number of it, and a computer without time doesn't either: the replay knows itself what that can do."""
    of = lambda one: f"{one['who']}, life {one['life']}"
    odd = [of(one) + (f": first {clock(one['first']['at'])}" if one["first"] else "") for one in players if one["right"] is False]
    text = "; ".join(odd) or f"{sum(one['same'] for one in players):,} frames of {len(players)} lives"
    # Somebody should wonder when these numbers are high.
    count = lambda name: sum(len(one[name]) if isinstance(one.get(name), list) else one.get(name) or 0 for one in players)
    moved = [late for one in players for late in one.get("moved") or ()]
    loads, presses = [late for late in moved if late[3] == "loads"], [late for late in moved if late[3] != "loads"]
    latest = lambda some: f"by {max((abs(late[2]) for late in some), default=0) / 48:.1f} ms at most"
    for many, what in [
        (count("holes"), "holes"), (len(presses), f"presses that counted at another moment, {latest(presses)}"),
        (len(loads), f"songs that came late from the stick while another one played, {latest(loads)}"),
        (count("late_hands"), f"times a hand on the wheel was read late, {latest([late for one in players for late in one.get('late_hands_at') or ()])}"),
        (sum(bool(one.get("again")) for one in players), "times a player measured the delay of its card again"),
    ]:
        text += f", {many:,} {what}" if many else ""
    # Some can't be compared, or not to their end.
    out, left = [], []
    for one in players:
        if one["right"] is None or one.get("unknown") or one.get("gave_up") is not None:
            since, until = evening.ran.get((one["who"], one["life"]), (0, 0))
            cable = any((other.kind, other.who) == ("cable", one["who"]) and other.begins is not None and other.begins <= since + BACK
                        and evening._until(other) >= until - BACK for other in evening.failures)
            if cable and not one.get("came", True):
                out.append(of(one))
            else:
                left.append(of(one) + (f" from {clock(one['gave_up'])} on" if one.get("gave_up") is not None else "") + (f" ({one['open']})" if one.get("open") else ""))
    text += f". Its cable was out all the time: {', '.join(out)}" if out else ""
    text += f". Not compared: {', '.join(left)}" if left else ""
    right = False if odd else None if left or len(out) == len(players) else True
    checks = [Check("Each player sent exactly what the calculated one plays", right, text)]

    # A block that a player left out, although nobody has seen that the computer stood still.
    holes = [(at, f"player {one['who']} left out {frames} frames", evening.slowed(one["who"], at, at)) for one in players for at, frames in one.get("holes_alone") or ()]
    planned = sum(reason == "planned" for *_, reason in holes)
    holes = [one for one in holes if one[2] != "planned"]
    checks.append(Check("No player left out a block without a reason", _worst(holes), _some(holes) if holes else f"{planned} times because of a failure of the plan"))
    return checks


def _on_this_clock(text, later):
    """What the judge says, with the moments of the set as everything else here tells them. Its own clock is so much ahead."""
    def there(when):
        at = round(int(when[1]) * 3600 + int(when[2]) * 60 + float(when[3]) - later, 3)
        return f"{'-' if at < 0 else ''}{int(abs(at) // 60)}:{abs(at) % 60:06.3f}"

    return re.sub(r"\b(\d+):(\d\d):(\d\d\.\d+)", there, text)


def replayed(found, evening):
    """The checks of `sets replay ... --json`. It has heard the same evening, and calculated every number again."""
    checks, lives = [], found["lives"]
    odd = [f"{life['folder']}: {life['different']} blocks are different, {life['odd']} times its files don't fit together" for life in lives if not life["right"]]
    blocks = f"{sum(life['blocks'] for life in lives):,} blocks of {len(lives)} mixers"
    blind = [life["folder"] for life in lives if life.get("compared") is False]
    text = f"{blocks}. Nobody has kept what the card got from {', '.join(blind)}" if blind else blocks
    checks.append(Check("Played again, the mixer gives the same numbers", False if odd or not lives else None if blind else True, "; ".join(odd) or text))
    judge = found["judge"] or {"checks": []}
    for one in judge["checks"]:
        excused = one["right"] is False and _excused(evening, one, judge.get("later", 0))
        # In a short set with many failures it can't look at everything. That is no yes.
        blind = one["right"] and one["measured"].startswith("NOT LOOKED AT")
        measured = _on_this_clock(one["measured"], judge.get("later", 0)) + (", when the computer stood still" if excused else "")
        checks.append(Check(f"The judge: {one['what']}", None if excused or blind else one["right"], measured))
    if players := found.get("players"):
        checks += _sent(evening, players)
    # It can find something that belongs to none of these.
    if found.get("wrong") or found.get("right") is False and all(check.right for check in checks):
        checks.append(Check("The replay found nothing else", False, "; ".join(found.get("wrong") or ["it says that something is wrong, and not what"])))
    return checks


def table(failures):
    """Each failure in plain words."""
    lines = []
    for one in failures:
        if one.begins is None:
            lines.append(f"{clock(one.plan['at']):>8}  {words(one.kind, one.who)}: this never came")
            continue
        lasted = f", for {one.over - one.begins:.2f} s" if one.over is not None else ", until the end"
        moment = f", {one.plan['moment']}" if one.plan.get("moment") else ""
        lines.append(f"{clock(one.begins):>8}  {words(one.kind, one.who)}{lasted}{moment}")
        if one.says:
            lines.append(f"{'':10}{one.said_after:.2f} s later the mixer says: {one.says}")
        if one.is_back:
            lines.append(f"{'':10}Everything was there again {one.back_after:.2f} s after the repair")
        elif one.is_back is False:
            lines.append(f"{'':10}It never came back")
    return "\n".join(lines)
