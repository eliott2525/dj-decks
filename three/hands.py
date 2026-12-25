"""The hands on the mixer: one thread that moves the knobs at their moments, answers when the mixer asks where they are, and
asks the mixer all the time how it is. The mixer can freeze, end and come back meanwhile."""

import json
import math
import os
import select
import socket
import threading

# How often it asks how the mixer is. The answer to a failure can't be known more exactly than this.
LOOK = 0.02
# How often it tries to reach a mixer that isn't there.
AGAIN = 0.01
# So many answers are enough to know when the clock of a mixer was at 0.
ANSWERS = 20


class Hands(threading.Thread):
    def __init__(self, path, turns, log):
        """`turns` are (moment, control, value) in the order of time. `log(what, **more)` writes down what happens, and
        `log.now()` is the moment in the set."""
        super().__init__(daemon=True)
        self.path, self.turns, self.log = path, turns, log
        self.next = 0
        self.places = {}
        self.card = "in"
        self.life = 0
        # The last life whose clock was found, and when an answer was last written down.
        self.clocked, self.written = 0, -math.inf
        self.away = False
        self.over = False
        self.socket = None
        self.out = b""
        # What the mixer has said last, and when.
        self.view, self.view_at = None, None
        # Since when it waits for an answer.
        self.asked_at = None
        self.problem = None
        self._orders = []
        self._lock = threading.Lock()
        self._bell, self._ring = os.pipe()

    # For the other threads.

    def order(self, line):
        """Sends a line that isn't a turn, such as `pull A`. Says whether the mixer has got it."""
        if self.away:
            return self._whisper(line)
        return self._ask(lambda: self._send(line) is None and self.socket is not None)

    def put_card(self, how):
        """The pretend card is `in`, `out`, or `stalls`. A mixer that starts later is told the same."""
        self.card = how
        return self.order(f"card {how}")

    def let_go(self):
        """The connection ends, and nobody hears the hands. They go on moving."""
        self.away = True
        return self._ask(lambda: self._gone() or True)

    def take(self):
        self.away = False
        return self._ask(lambda: True)

    def mixer_starts(self, life):
        def new():
            self._gone()
            self.life, self.view, self.view_at = life, None, None

        return self._ask(new)

    def something_happened(self):
        """Writes the next answer down, also when there is no news in it. So one sees how it was just after this moment."""
        self.written = -math.inf

    def stop(self):
        def last():
            self._gone()
            self.over = True

        self._ask(last)
        self.join(5)

    def _ask(self, what):
        """Lets the thread of the hands do something, because only that one touches the connection. Gives its answer."""
        done, answer = threading.Event(), []
        with self._lock:
            self._orders.append((what, answer, done))
        os.write(self._ring, b"x")
        return answer[0] if done.wait(5) else None

    def _whisper(self, line):
        """Whoever connects last has the hands. So for a moment, somebody else connects and says only this."""
        try:
            with socket.socket(socket.AF_UNIX) as other:
                other.settimeout(1)
                other.connect(self.path)
                other.sendall(f"{line}\nlook 0\n".encode())
                heard = b""
                while b'"answer": 0' not in heard:
                    some = other.recv(65536)
                    if not some:
                        return False
                    heard += some
                return True
        except OSError:
            return False

    # Only for its own thread.

    def _gone(self):
        if self.socket:
            self.socket.close()
        self.socket, self.out, self.asked_at = None, b"", None

    def _connect(self):
        one = socket.socket(socket.AF_UNIX)
        try:
            one.connect(self.path)
        except OSError:
            one.close()
            return
        one.setblocking(False)
        self.socket, self.heard, self.number, self.answers, self.best = one, b"", 0, 0, None
        if self.card != "in":
            self._send(f"card {self.card}")

    def _send(self, line):
        # A frozen mixer doesn't read. What has no room waits here, in its order.
        if self.socket:
            self.out += line.encode() + b"\n"

    def _write(self):
        try:
            sent = self.socket.send(self.out)
            self.out = self.out[sent:]
        except BlockingIOError:
            pass

    def _read(self):
        some = self.socket.recv(1 << 16)
        if not some:
            raise ConnectionError("the mixer has ended this connection")
        *lines, self.heard = (self.heard + some).split(b"\n")
        for line in lines:
            if line.startswith(b"where "):
                number = int(line.split()[1])
                self.log("told", number=number)
                for name, value in self.places.items():
                    self._send(f"turn {name} {value!r}")
                self._send(f"ready {number}")
            else:
                self._answer(json.loads(line))

    def _answer(self, view):
        now = self.log.now()
        if "error" in view:
            self.problem = f"the mixer didn't understand the hands: {view['error']}"
            return
        asked, self.asked_at = self.asked_at, None
        took = now - asked
        self.answers += 1
        if self.best is None or took < self.best[0]:
            self.best = took, asked + took / 2 - view["now"] / 1e9
        if self.answers == ANSWERS and self.clocked != self.life:
            self.clocked = self.life
            self.log("clock", life=self.life, start=self.best[1], within=round(self.best[0] / 2, 6))
        before = self.view
        self.view, self.view_at = view, now
        # Numbers that move all the time are no news.
        news = lambda one: [one[name] for name in ("open", "card", "losses", "late", "left_out", "closed", "not_saved", "says")] + [
            [player[name] for name in ("state", "stops", "connections", "jumps")] for player in one["players"]
        ]
        if before is None or news(before) != news(view) or now - self.written >= 1:
            self.written = now
            self.log("seen", life=self.life, look=view)

    def _turn(self, now):
        while self.next < len(self.turns) and self.turns[self.next][0] <= now:
            _, name, value = self.turns[self.next]
            self.next += 1
            self.places[name] = value
            self.log("turn", control=name, value=value, sent=self.socket is not None)
            self._send(f"turn {name} {value!r}")

    def run(self):
        again = asks = -math.inf
        while not self.over:
            now = self.log.now()
            self._turn(now)
            with self._lock:
                orders, self._orders = self._orders, []
            for what, answer, done in orders:
                answer.append(what())
                done.set()
            try:
                # Nobody looks for a mixer before the first one starts, or while the hands are away on purpose.
                seeks = self.life and not self.away
                if self.socket is None and seeks and now >= again:
                    again = now + AGAIN
                    self._connect()
                if self.socket and self.asked_at is None and now >= asks:
                    asks = now + (LOOK if self.answers >= ANSWERS else 0)
                    self.number += 1
                    self.asked_at = now
                    self._send(f"look {self.number}")
                if self.out:
                    self._write()
                ends = [again if self.socket is None and seeks else now + 0.1]
                if self.next < len(self.turns):
                    ends.append(self.turns[self.next][0])
                if self.socket and self.asked_at is None:
                    ends.append(asks)
                reads = [self._bell, *([self.socket] if self.socket else [])]
                ready, *_ = select.select(reads, [self.socket] if self.out else [], [], max(0, min(ends) - self.log.now()))
                if self._bell in ready:
                    os.read(self._bell, 4096)
                if self.socket in ready:
                    self._read()
            except OSError:
                # The mixer is gone. It is looked for again.
                self._gone()
            except Exception as problem:  # noqa: BLE001 - a thread that ends in silence would look like a mixer that is stuck
                self.problem = f"the hands stopped: {problem!r}"
                return
