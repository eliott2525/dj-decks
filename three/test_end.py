#!/usr/bin/env python3
"""Nothing may stay behind: no program and no folder, however a run ends. The first tests start small programs. The other
ones start the real ones, with `run.py --hands` in a terminal of its own, and need `run.py --build` before."""

import os
import pty
import select
import signal
import subprocess
import sys
import tempfile
import time
import unittest

sys.dont_write_bytecode = True

import guard

HERE = os.path.dirname(os.path.abspath(__file__))
RUN = os.path.join(HERE, "run.py")


def until(found, seconds):
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        if value := found():
            return value
        time.sleep(0.01)
    return found()


def using(folder):
    """All programs that were started for this test, with their command lines. Each one inherits TMPDIR. The guard looks for
    something else, so this can't make its mistakes. One that has ended has nothing of the kind."""
    found = []
    for name in filter(str.isdigit, os.listdir("/proc")):
        try:
            with open(f"/proc/{name}/environ", "rb") as file:
                if f"TMPDIR={folder}".encode() not in file.read().split(b"\0"):
                    continue
            with open(f"/proc/{name}/cmdline", "rb") as file:
                found.append((int(name), file.read().replace(b"\0", b" ").decode(errors="replace")))
        except OSError:
            pass
    return found


class Case(unittest.TestCase):
    def setUp(self):
        # The run makes its own folder in here.
        self.folder = tempfile.mkdtemp(prefix="test-end-")
        self.addCleanup(self._clean)

    def _clean(self):
        # What a run left behind in a test that failed.
        for number, _ in using(self.folder):
            os.kill(number, signal.SIGKILL)
        subprocess.run(["rm", "-rf", self.folder], check=False)

    def assertNothingStays(self, seconds=10):
        until(lambda: not using(self.folder) and not os.listdir(self.folder), seconds)
        self.assertEqual((using(self.folder), os.listdir(self.folder)), ([], []))


class Guards(Case):
    # A run with a program that has started another one, and with a program that is frozen.
    SMALL = """
import signal, subprocess, sys, time
sys.path.insert(0, sys.argv[1])
from guard import Guard
guard = Guard()
subprocess.Popen(["sh", "-c", "sleep 1000 & echo ready; wait"])
subprocess.Popen(["sleep", "1000"]).send_signal(signal.SIGSTOP)
# It goes on when the test has seen all of them.
sys.stdin.readline()
"""

    def small(self, rest):
        environment = {**os.environ, "TMPDIR": self.folder}
        command = [sys.executable, "-c", self.SMALL + rest, HERE]
        run = subprocess.Popen(command, env=environment, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
        self.addCleanup(run.stdout.close)
        self.assertEqual(run.stdout.readline(), "ready\n")
        # While one becomes another program, it has no name for a moment.
        self.assertTrue(until(lambda: len(using(self.folder)) >= 5, 5), using(self.folder))
        run.stdin.write("\n")
        run.stdin.close()
        return run

    def test_a_run_that_ends(self):
        run = self.small("guard.end()")
        self.assertEqual(run.wait(10), 0)
        self.assertNothingStays(0)

    def test_a_run_that_is_killed(self):
        run = self.small("time.sleep(1000)")
        run.kill()
        run.wait()
        self.assertNothingStays()

    def test_a_run_that_is_killed_while_it_starts_programs(self):
        # At another moment each time.
        for number in range(10):
            run = self.small("while True: subprocess.Popen(['sleep', '1000'])")
            time.sleep(0.0037 * number)
            run.kill()
            run.wait()
            self.assertNothingStays()


    def test_a_small_disk_behind_a_link_and_a_space(self):
        real, link = os.path.join(self.folder, "with a space, é"), os.path.join(self.folder, "link")
        os.mkdir(real)
        os.symlink(real, link)
        # So Linux writes it down.
        written = os.path.realpath(real).replace(" ", "\\040").encode().decode("latin-1")
        text = f"three-logs {written}/logs tmpfs rw 0 0\nproc /proc proc rw 0 0\nother {written}s/logs tmpfs rw 0 0\n"
        for folder in (real, link):
            self.assertEqual(guard.mounted(text, folder), [os.path.join(os.path.realpath(real), "logs")])


class Terminal:
    """`run.py` in a terminal of its own, as in a window that somebody can close."""

    def __init__(self, folder, *options):
        environment = {**os.environ, "TMPDIR": folder}
        self.number, self.end = pty.fork()
        if self.number == 0:
            os.execve(sys.executable, [sys.executable, RUN, "--no-build", *options], environment)
        self.seen = ""

    def reads(self, words, seconds=60):
        """Waits until the program has written these words, and forgets everything until there."""
        end = time.monotonic() + seconds
        while words not in self.seen:
            left = end - time.monotonic()
            if left <= 0 or not select.select([self.end], [], [], left)[0]:
                raise AssertionError(f"it never said '{words}': {self.seen}")
            self.seen += os.read(self.end, 4096).decode(errors="replace")
        self.seen = self.seen.split(words, 1)[1]

    def types(self, line):
        os.write(self.end, line.encode() + b"\n")

    def close(self):
        """The window is closed. Linux tells everybody in it, and then nobody can read or write there any more."""
        os.close(self.end)

    def wait(self):
        return os.waitstatus_to_exitcode(os.waitpid(self.number, 0)[1])


class Hands(Case):
    def begin(self, *lines):
        terminal = Terminal(self.folder, "--hands")
        terminal.reads("> ")
        self.assertEqual(len([line for _, line in using(self.folder) if "deck-" in line]), 3)
        for line in lines:
            terminal.types(line)
            terminal.reads("> ")
        return terminal

    def test_quit(self):
        terminal = self.begin("a play", "look")
        terminal.types("quit")
        self.assertEqual(terminal.wait(), 0)
        self.assertNothingStays(0)
        terminal.close()

    def test_the_window_is_closed_while_nothing_happens(self):
        terminal = self.begin("a play")
        terminal.close()
        self.assertNothingStays()
        terminal.wait()

    def test_the_window_is_closed_while_programs_are_frozen(self):
        terminal = self.begin("freeze a", "freeze mixer")
        terminal.close()
        self.assertNothingStays()
        terminal.wait()

    def test_the_window_is_closed_while_a_program_starts(self):
        for wait in (0, 0.01, 0.03, 0.1):
            with self.subTest(wait=wait):
                terminal = self.begin("crash b")
                terminal.types("start b")
                time.sleep(wait)
                terminal.close()
                self.assertNothingStays()
                terminal.wait()

    def test_the_window_is_closed_while_the_sticks_are_written(self):
        for wait in (0.2, 1, 2):
            with self.subTest(wait=wait):
                terminal = Terminal(self.folder, "--hands")
                time.sleep(wait)
                terminal.close()
                self.assertNothingStays()
                terminal.wait()

    def test_the_run_is_killed(self):
        terminal = self.begin("a play", "freeze b")
        os.kill(terminal.number, signal.SIGKILL)
        self.assertNothingStays()
        terminal.wait()
        terminal.close()


if __name__ == "__main__":
    unittest.main()
