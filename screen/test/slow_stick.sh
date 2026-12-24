#!/bin/sh
# The sound never waits for the stick (P1 in ../SPEC.md): on the real clock, with a stick that answers late, and then not at
# all while the next track is being loaded, the drawn lists are used and the buttons are pressed. No block may be late.
#   slow_stick.sh PROGRAM STICK [MS]
set -eu
program=$1
stick=$(cd "$2" && pwd)
here=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d "${TMPDIR:-/tmp}/slow-stick.XXXXXX")
trap 'rm -rf "$work"' EXIT
cc -shared -fPIC -O1 -o "$work/slow.so" "$here/slow_stick.c" -ldl
export SLOW_DIR="$stick" SLOW_MS="${3:-40}" SLOW_STOP="$work/stop"
{
  echo 'wait 1000'
  printf '%s\n' 'tap browse' 'wait 500' 'tap knob' 'wait 6000' 'tap play' 'wait 500' state
  # Through the lists, with covers and small waveforms that come late.
  printf '%s\n' 'tap browse' 'wait 100' 'turn 30 40' 'wait 1500' 'turn -40 40' 'wait 1500'
  # The first song again, with the question. From then on the stick says nothing any more.
  printf '%s\n' 'down knob' 'wait 500' 'up knob' 'wait 400'
  sleep 13
  touch "$SLOW_STOP"
  printf '%s\n' 'tap knob' 'wait 1500' deck 'tap play' 'wait 1500' deck 'tap play' 'wait 500' deck
  printf '%s\n' 'tap four' 'wait 1500' deck 'tap search' 'wait 300' 'finger 640 443' 'wait 300' 'tap search' 'wait 1500' state
  sleep 9
  # It answers again, and the new track comes.
  rm "$SLOW_STOP"
  printf '%s\n' 'wait 8000' state quit
} | LD_PRELOAD="$work/slow.so" "$program" --robot --clock real --stick "$stick" >"$work/said"
python3 - "$work/said" <<'P'
import json, sys
told = [json.loads(line) for line in open(sys.argv[1])]
bad = [one for one in told if not one.get("ok")]
assert not bad, bad
looks = [one for one in told if "deck" in one]
first, *middle, last = looks
print("plays:", first["deck"]["track"]["title"], first["deck"]["state"])
print("while the stick says nothing:", [one["deck"]["state"] for one in middle])
print("the number of the load, before and after it answered again:", middle[-1]["deck"]["load"], last["deck"]["load"])
print("sound at the start:", first.get("sound"))
print("sound at the end:  ", last["sound"])
assert first["deck"]["state"] == "playing"
assert [one["deck"]["state"] for one in middle] == ["playing", "paused", "playing", "playing", "playing"]
assert middle[3]["deck"]["loop"]["beats"] == 4.0
assert middle[-1]["deck"]["load"] == first["deck"]["load"] < last["deck"]["load"], "the new track comes when it was read, and not before"
assert last["deck"]["state"] == "playing", "the old one was started again meanwhile, so the music goes on (D4)"
for what in ("late_blocks", "late_presses"):
    assert last["sound"][what] == first["sound"][what], what
P
