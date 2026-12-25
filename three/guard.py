"""Ends every program that a run has started, and takes its folder away, whatever happens to the run itself.

It is a process of its own, and it waits at the end of a pipe that only the run holds. Linux closes the pipe when the run
ends: after its last line, by Ctrl-C, with its terminal, or by `kill -9`. Then the guard kills whatever carries the mark of
this run, also what is frozen, and removes the folder. The run itself cleans up nothing, so there is only this one way.
"""

import json
import os
import re
import secrets
import shutil
import signal
import subprocess
import sys
import tempfile
import time

# Each program inherits it in its environment, and so do the programs that this one starts.
MARK = "THREE_RUN"
# Between its birth and its first own instruction, a program doesn't carry the mark yet. That takes less than a millisecond.
BORN = 0.3
# Nobody can kill a program that waits for a broken disk. Then the guard says so, instead of waiting for ever.
PATIENCE = 20


class Guard:
    """What a run holds on to. Everything that is started after this one is ended with it."""

    def __init__(self, keep=None):
        """`keep` is a folder that stays. Without it there is a new one, which goes away at the end."""
        command = [sys.executable, os.path.abspath(__file__), *([keep] if keep else [])]
        # In a session of its own, so that no terminal can take it along.
        self.process = subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE, start_new_session=True)
        told = json.loads(self.process.stdout.readline())
        self.folder = told["folder"]
        os.environ[MARK] = told["mark"]

    def end(self):
        """Ends all programs, and comes back when nothing is left."""
        # The word says that nothing is being started any more.
        self.process.communicate(b"end\n")


def marked(mark):
    """The numbers of all programs that carry this mark. One that has ended, and that nobody has asked about, has none."""
    wanted, found = f"{MARK}={mark}".encode(), []
    for name in filter(str.isdigit, os.listdir("/proc")):
        try:
            with open(f"/proc/{name}/environ", "rb") as file:
                if wanted in file.read().split(b"\0"):
                    found.append(int(name))
        except OSError:
            # It has ended meanwhile, or it belongs to somebody else.
            pass
    return found


def kill_all(mark, quiet):
    """Until nothing was found for so many seconds. One that is killed could just have started another one."""
    end = time.monotonic() + PATIENCE
    empty_since = None
    while time.monotonic() < end:
        found = marked(mark)
        for number in found:
            try:
                os.kill(number, signal.SIGKILL)
            except ProcessLookupError:
                pass
        if found:
            empty_since = None
        else:
            empty_since = empty_since or time.monotonic()
            if time.monotonic() - empty_since >= quiet:
                return []
        time.sleep(0.01)
    return marked(mark)


def mounted(text, folder):
    """The places inside this folder where something is mounted. `text` is what Linux says in /proc/self/mounts: there each
    place has its real name, without links, and a space is written as \\040."""
    places = [re.sub(r"\\([0-7]{3})", lambda one: chr(int(one[1], 8)), line.split()[1]) for line in text.splitlines()]
    # The names are bytes, and each one was read as a character of its own.
    places = [os.fsdecode(place.encode("latin-1")) for place in places]
    return [place for place in places if place.startswith(os.path.realpath(folder) + "/")]


def unmount(folder):
    """Takes away the small disks that the run has put into its folder."""
    try:
        with open("/proc/self/mounts", encoding="latin-1") as file:
            text = file.read()
    except OSError:
        # Only Linux has it, and only there a run mounts something.
        return
    for place in mounted(text, folder):
        root = [] if os.getuid() == 0 else ["sudo", "-n"]
        subprocess.run([*root, "umount", "--lazy", place], check=False)


def main():
    for one in (signal.SIGINT, signal.SIGTERM, signal.SIGHUP):
        signal.signal(one, signal.SIG_IGN)
    keep = sys.argv[1] if len(sys.argv) > 1 else None
    folder, mark = os.path.abspath(keep or tempfile.mkdtemp(prefix="three-")), secrets.token_hex(16)
    try:
        print(json.dumps({"folder": folder, "mark": mark}), flush=True)
    except BrokenPipeError:
        # The run has already gone. Its pipe is closed too.
        pass
    said = sys.stdin.buffer.read()
    left = kill_all(mark, 0 if said == b"end\n" else BORN)
    unmount(folder)
    if not keep:
        shutil.rmtree(folder, ignore_errors=True)
    if left:
        print(f"These programs can't be ended: {left}", file=sys.stderr)


if __name__ == "__main__":
    main()
