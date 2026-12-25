#!/bin/bash
# How long our code works on a block, for the same driver with 2 and with 16 channels: calm, and with a busy machine.
app=$1
HOMEBREW_NO_AUTO_UPDATE=1 brew install --cask blackhole-16ch blackhole-2ch > "$TMPDIR/brew" 2>&1 || tail -5 "$TMPDIR/brew"
sudo killall coreaudiod
sleep 5
sysctl -n hw.model hw.ncpu
round() { echo "== $1: $(uptime | sed 's/.*load/load/')"; "$app" --sound-check 2>&1 | grep -v "^FAILED"; }
for n in 1 2 3 4; do round "calm $n"; done
for _ in $(seq $(($(sysctl -n hw.ncpu) * 2))); do yes > /dev/null & done
for n in 1 2 3 4; do round "busy $n"; done
kill $(jobs -p)
