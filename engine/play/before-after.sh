#!/bin/sh
# Compares two versions of the engine on this computer, with the same tool, track and presses:
#   engine/play/before-after.sh                             the version before step 6, and this one
#   engine/play/before-after.sh --track Song.mp3 --minutes 30 --card USB
#
# --old COMMIT    the other version (default: the one saved before step 6)
# --track FILE    a music file (default: the track that the tool makes up)
# --rounds N      how often it takes turns, old, new, old, new (default 2)
# --minutes N     also plays in real time for so long, each version once
# --card NAME     plays that on a sound card. Without it, only the clock of the computer is used
# --busy N        threads that keep the processor busy meanwhile (default 0)
# --out FOLDER    where the reports go (default: engine/target/before-after/DATE)
#
# It builds the old engine in engine/target/before-after/, puts today's deck-play next to it, and changes nothing else.
# Every round waits until the processor is as cool as before the first one.
old=61c5302 track=made-up rounds=2 minutes=0 card= busy=0 out=
here=$(cd "$(dirname "$0")/.." && pwd) || exit 2
stop() { echo "$1" >&2; exit 2; }
while [ $# -gt 0 ]; do
  case $1 in
    --old | --track | --rounds | --minutes | --card | --busy | --out) [ $# -gt 1 ] || stop "$1 needs a value." ;;
    -h | --help) sed -n '2,/^old=/{s/^# \{0,1\}//;/^old=/d;p;}' "$0"; exit 0 ;;
    *) stop "I don't know $1. See --help." ;;
  esac
  case $1 in
    --old) old=$2 ;; --track) track=$2 ;; --rounds) rounds=$2 ;; --minutes) minutes=$2 ;;
    --card) card=$2 ;; --busy) busy=$2 ;; --out) out=$2 ;;
  esac
  shift 2
done
case $rounds$minutes$busy in *[!0-9]*) stop "--rounds, --minutes and --busy need whole numbers." ;; esac
case $track in made-up*) ;; *) [ -f "$track" ] || stop "There is no file $track."; track=$(cd "$(dirname "$track")" && pwd)/$(basename "$track") ;; esac
old=$(git -C "$here" rev-parse --short=7 "$old^{commit}" 2>/dev/null) || stop "This copy of the project doesn't have that commit. Try: git fetch --unshallow"
work=$here/target/before-after
[ -n "$out" ] || out=$work/$(date +%Y-%m-%d-%H%M)
mkdir -p "$out" && out=$(cd "$out" && pwd) || exit 2
features=
[ -z "$card" ] || features="--features card"

echo "Building the new version"
(cd "$here" && cargo build --locked --release -p deck-play $features) || exit 2
new=$here/target/release/deck-play
echo "Building the old version, $old, with the same tool"
rm -rf "$work/engine" && mkdir -p "$work" && git -C "$here/.." archive "$old" engine | tar -x -C "$work" || exit 2
rm -rf "$work/engine/play" && cp -R "$here/play" "$work/engine/play" && cp "$here/Cargo.lock" "$work/engine/Cargo.lock" || exit 2
grep -q '"play"' "$work/engine/Cargo.toml" || sed -i.bak 's/^members = \[/members = ["play", /' "$work/engine/Cargo.toml"
(cd "$work/engine" && DECK_VERSION_AS=$old CARGO_TARGET_DIR="$work/target" cargo build --release -p deck-play $features) || exit 2
before=$work/target/release/deck-play

heat() { cat /sys/class/thermal/thermal_zone0/temp 2>/dev/null || echo 0; }
cool=$(heat)
# Up to 5 minutes, until it is at most 3 degrees warmer than at the start.
rest() {
  tries=0
  while [ "$(heat)" -gt $((cool + 3000)) ] && [ $tries -lt 60 ]; do sleep 5; tries=$((tries + 1)); done
}
# play VERSION PROGRAM NAME OPTIONS...
play() {
  version=$1 program=$2 name=$3
  shift 3
  rest
  "$program" run "$@" --json "$out/$name-$version.json" "$track" >"$out/$name-$version.txt" 2>&1
  code=$?
  [ $code -lt 2 ] || { cat "$out/$name-$version.txt" >&2; exit 2; }
  [ $code -eq 0 ] || echo "  $name, $version: something was late or missing, see $out/$name-$version.txt"
}

for block in 256 64; do
  round=1
  while [ "$round" -le "$rounds" ]; do
    echo "Block of $block, round $round of $rounds"
    play old "$before" "block$block-$round" --to nowhere --block $block --runs 5
    play new "$new" "block$block-$round" --to nowhere --block $block --runs 5
    round=$((round + 1))
  done
done
if [ "$minutes" -gt 0 ]; then
  for version in old new; do
    echo "$minutes minutes in real time, $version"
    program=$new
    [ $version = new ] || program=$before
    if [ -n "$card" ]; then
      play $version "$program" real-time --to card --card "$card" --seconds $((minutes * 60)) --busy "$busy"
    else
      play $version "$program" real-time --to clock --seconds $((minutes * 60)) --busy "$busy"
    fi
  done
fi

for before_file in "$out"/*-old.json; do
  after_file=${before_file%-old.json}-new.json
  echo
  echo "== $(basename "${before_file%-old.json}")"
  "$new" compare "$before_file" "$after_file"
done | tee "$out/compare.txt"
echo
echo "All reports: $out"
