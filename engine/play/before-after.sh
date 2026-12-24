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
# --out FOLDER    where the reports go, a new or an empty one (default: engine/target/before-after/DATE)
#
# It builds the old engine in engine/target/before-after/, puts today's deck-play next to it, with the loader and
# the decoder that it needs, and changes nothing else. So the time to open a track is that of today in both.
# Every round waits until the processor is as cool as before the first one. Only one of these can run at a time.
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
# whole NAME VALUE MOST. A 0 in front would make it another kind of number.
whole() {
  case $2 in '' | *[!0-9]* | 0?* | ?????*) stop "$1 needs a whole number from 0 to $3." ;; esac
  [ "$2" -le "$3" ] || stop "$1 needs a whole number from 0 to $3."
}
whole --rounds "$rounds" 1000
whole --minutes "$minutes" 1440
whole --busy "$busy" 64
[ "$rounds$minutes" != 00 ] || stop "Without --rounds and --minutes there is nothing to compare."
case $track in made-up*) ;; *) [ -f "$track" ] || stop "There is no file $track."; track=$(cd -- "$(dirname -- "$track")" && pwd)/$(basename -- "$track") ;; esac
old=$(git -C "$here" rev-parse --short=7 "$old^{commit}" 2>/dev/null) || stop "This copy of the project doesn't have that commit. Try: git fetch --unshallow"
work=$here/target/before-after
mkdir -p "$work" || exit 2
# The system gives the lock back when this script and what it plays have ended, however they end. macOS has no flock.
if command -v flock >/dev/null; then
  exec 9>"$work/lock"
  flock -n 9 || stop "Another before-after.sh of this copy of the project still runs. Wait until it has finished."
fi
[ -n "$out" ] || out=$work/$(date +%Y-%m-%d-%H%M)
mkdir -p -- "$out" && out=$(cd -- "$out" && pwd) || exit 2
[ -z "$(ls -A "$out")" ] || stop "There is something in $out already. Give --out a new folder, so that old reports don't mix with new ones."
features=
[ -z "$card" ] || features="--features card"

# build ENGINE TARGET COPY OPTIONS... Says itself where the program goes, and an old one can't stay there. What plays is a
# copy, because another build during the measuring would replace the program. The lock isn't for what cargo may leave running.
build() {
  engine=$1 target=$2 copy=$3
  shift 3
  rm -f "$target/release/deck-play"
  (cd "$engine" && unset CARGO_BUILD_TARGET && CARGO_TARGET_DIR=$target cargo build --release -p deck-play $features "$@" 9>&-) || exit 2
  [ -x "$target/release/deck-play" ] || stop "cargo didn't put the program in $target/release."
  rm -f "$copy" && cp "$target/release/deck-play" "$copy" || exit 2
}
echo "Building the new version"
new=$work/deck-play-new
build "$here" "$here/target" "$new" --locked
echo "Building the old version, $old, with the same tool"
rm -rf "$work/engine" && git -C "$here/.." archive "$old" engine | tar -x -C "$work" || exit 2
# deck-play reads sticks with the library, which stands beside the engine.
rm -rf "$work/library" || exit 2
if [ -d "$here/../library" ]; then
  mkdir "$work/library" && (cd "$here/../library" && tar -cf - --exclude=./target .) | tar -xf - -C "$work/library" || exit 2
fi
for part in play load decode; do
  rm -rf "$work/engine/$part" && cp -R "$here/$part" "$work/engine/$part" || exit 2
done
cp "$here/Cargo.lock" "$work/engine/Cargo.lock" || exit 2
grep -q '"play"' "$work/engine/Cargo.toml" || sed -i.bak 's/^members = \[/members = ["play", /' "$work/engine/Cargo.toml"
export DECK_VERSION_AS="$old"
before=$work/deck-play-old
build "$work/engine" "$work/target" "$before"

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

code=0
for before_file in "$out"/*-old.json; do
  after_file=${before_file%-old.json}-new.json
  echo
  echo "== $(basename "${before_file%-old.json}")"
  "$new" compare "$before_file" "$after_file" || code=2
done >"$out/compare.txt" 2>&1
cat "$out/compare.txt"
echo
echo "All reports: $out"
[ $code -eq 0 ] || stop "Some reports can't be compared. compare.txt says why."
