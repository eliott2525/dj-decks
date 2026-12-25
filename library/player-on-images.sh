#!/bin/sh
# The round trip of tests/player.rs with sticks on real file systems: FAT32 and exFAT, each in a new image file.
#   library/player-on-images.sh
#
# It mounts disks as root, so it only runs on GitHub's own machines. It needs dosfstools and exfatprogs.
[ "$GITHUB_ACTIONS" = true ] && [ "$RUNNER_ENVIRONMENT" = github-hosted ] || { echo "Only on GitHub's own machines."; exit 2; }
cd "$(dirname "$0")" || exit 2
work=$(mktemp -d) || exit 2
build=$(cargo test --locked -p decks-library --test player --no-run --message-format=json) || exit 1
program=$(printf '%s\n' "$build" | jq -r 'select(.executable != null and .target.name == "player") | .executable') || exit 1
# The program runs as this user, and only the mounting is done as root.
(cd ../engine && cargo build --locked -p deck-play) || exit 1
DECK_PLAY=$(cd ../engine && pwd)/target/debug/deck-play
export DECK_PLAY

# image NAME KIND MAKE...
image() {
  name=$1 kind=$2
  shift 2
  truncate -s 600M "$work/$name.img" && "$@" "$work/$name.img" >/dev/null && mkdir "$work/$name" &&
    sudo mount -t "$kind" -o "loop,uid=$(id -u)" "$work/$name.img" "$work/$name"
}
image fat32 vfat mkfs.vfat -F 32 || exit 1
image exfat exfat mkfs.exfat || exit 1
findmnt -n -o FSTYPE,TARGET "$work/fat32" && findmnt -n -o FSTYPE,TARGET "$work/exfat" || exit 1

# Both at the same time, each with its own output.
(cd cli && STICKS=$work/fat32 "$program") >"$work/fat32.txt" 2>&1 & fat32=$!
(cd cli && STICKS=$work/exfat "$program") >"$work/exfat.txt" 2>&1 & exfat=$!
code=0
wait $fat32 || code=1
wait $exfat || code=1
for name in fat32 exfat; do
  echo "== $name"
  cat "$work/$name.txt"
  sudo umount "$work/$name" || code=1
done
# Each image must still be a clean one.
fsck.vfat -n "$work/fat32.img" || code=1
fsck.exfat -n "$work/exfat.img" || code=1
exit $code
