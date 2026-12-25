"""Starts the three programs, gives them their controls, and breaks them on purpose. Each one is a process of its own."""

import json
import os
import pty
import re
import signal
import socket
import subprocess
import threading
import time


def now():
    return time.monotonic()


def until(found, seconds, what):
    """Waits until `found` gives something."""
    end = now() + seconds
    while True:
        value = found()
        if value:
            return value
        if now() > end:
            raise RuntimeError(f"it took more than {seconds} s: {what}")
        time.sleep(0.005)


class Program:
    """One process that can be frozen, crashed and started again."""

    def __init__(self, name):
        self.name = name
        self.process = None

    def is_running(self):
        return self.process is not None and self.process.poll() is None

    def freeze(self):
        os.kill(self.process.pid, signal.SIGSTOP)

    def thaw(self):
        os.kill(self.process.pid, signal.SIGCONT)

    def crash(self):
        """The hardest end there is: the program gets no chance to say or save anything."""
        self.process.kill()
        self.process.wait()


class Player(Program):
    """`deck-play` with a stick and a terminal of its own. The keys of that terminal are its buttons."""

    STATUS = re.compile(r"(playing|paused|cue) +(\d+):(\d\d\.\d)")

    def __init__(self, name, program, stick, song, mixer, folder):
        super().__init__(name)
        self.command = [program, "keys", "--to", "clock", "--stick", stick, "--mixer", mixer]
        self.song = song
        self.folder = folder
        self.starts = 0
        self.screen = ""
        self.terminal = None

    def start(self):
        self.starts += 1
        self.screen = ""
        self.report = os.path.join(self.folder, f"player-{self.name}-{self.starts}.json")
        self.terminal, theirs = pty.openpty()
        command = [*self.command, "--json", self.report, self.song]
        # In a session of its own, so that it doesn't find the terminal of whoever started this.
        self.process = subprocess.Popen(command, stdin=theirs, stdout=theirs, stderr=theirs, start_new_session=True)
        os.close(theirs)
        threading.Thread(target=self._read, args=(self.terminal,), daemon=True).start()
        until(lambda: self.status() or not self.is_running(), 20, f"player {self.name} shows its song")
        if not self.is_running():
            raise RuntimeError(f"player {self.name} ended: {self.screen}")

    def _read(self, terminal):
        # Always, because a full terminal would hold its hands up.
        while True:
            try:
                some = os.read(terminal, 4096)
            except OSError:
                some = b""
            if not some:
                os.close(terminal)
                return
            if terminal == self.terminal:
                self.screen = (self.screen + some.decode(errors="replace"))[-4000:]

    def status(self):
        """What its line on the screen says now: the state, and the place in the track in seconds."""
        found = self.STATUS.findall(self.screen)
        if not found:
            return None
        state, minutes, seconds = found[-1]
        return state, int(minutes) * 60 + float(seconds)

    def press(self, key):
        os.write(self.terminal, key.encode())

    def play(self):
        """Presses Play, and waits until the player says that it plays."""
        self.press(" ")
        until(lambda: self.status()[0] == "playing", 5, f"player {self.name} plays")

    def end(self):
        """Ends it as a person does, with Esc. Gives its own report."""
        self.press("\x1b")
        self.process.wait(20)
        with open(self.report) as file:
            return json.load(file)


class Mixer(Program):
    """`deck-mixer`, and the knobs and sliders of its box. They stay where they are when the program crashes."""

    def __init__(self, program, folder):
        super().__init__("mixer")
        self.program = program
        self.at = os.path.join(folder, "at")
        os.mkdir(self.at, 0o700)
        self.folder = folder
        self.starts = 0
        self.controls = {}
        self.runs = []
        self.hands = None

    def socket(self, name):
        return os.path.join(self.at, name)

    def start(self):
        self.starts += 1
        keep = os.path.join(self.folder, f"mixer-{self.starts}")
        os.mkdir(keep)
        with open(os.path.join(keep, "log"), "w") as log:
            # It ends when its input ends, so nothing stays behind when this program is stopped.
            self.process = subprocess.Popen(
                [self.program, "--at", self.at, "--save", keep], stdin=subprocess.PIPE, stdout=log, stderr=log
            )
        self.hands = until(self._connect, 10, "the mixer listens")
        for name, value in self.controls.items():
            self._send(f"turn {name} {value}")
        self._send("ready")
        before = now()
        clock = self.look()["now"] / 1e9
        self.runs.append((keep, (before + now()) / 2 - clock))

    def _connect(self):
        if not self.is_running():
            with open(os.path.join(self.folder, f"mixer-{self.starts}", "log")) as log:
                raise RuntimeError(f"the mixer ended: {log.read()}")
        hands = socket.socket(socket.AF_UNIX)
        try:
            hands.connect(self.socket("hands"))
        except OSError:
            hands.close()
            return None
        hands.settimeout(10)
        return hands

    def _send(self, line):
        self.hands.sendall(line.encode() + b"\n")

    def turn(self, **controls):
        """Moves controls: `a` and `b` are the sliders, `cue_a` and `cue_b` the buttons for the headphones."""
        names = {"a": "Slider(A)", "b": "Slider(B)", "cue_a": "Cue(A)", "cue_b": "Cue(B)", "main": "Main", "phones": "Phones"}
        for name, value in controls.items():
            self.controls[names[name]] = value
            if self.is_running():
                self._send(f"turn {names[name]} {value}")

    def pull(self, name):
        self._send(f"pull {name}")

    def look(self):
        self._send("look")
        text = b""
        while not text.endswith(b"\n"):
            some = self.hands.recv(65_536)
            if not some:
                raise RuntimeError("the mixer is gone")
            text += some
        answer = json.loads(text)
        if "error" in answer:
            raise RuntimeError(answer["error"])
        return answer

    def crash(self):
        super().crash()
        self.hands.close()

    def end(self):
        self.process.stdin.close()
        self.process.wait(20)
        self.hands.close()
