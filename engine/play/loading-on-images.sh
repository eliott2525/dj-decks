#!/bin/bash
# How soon can a song of a stick play? Sticks on real file systems, FAT32 and exFAT, each in a new image file. The kernel
# limits their speed, and forgets everything that it has read before each measurement.
#   engine/play/loading-on-images.sh NEW OLD WRITE_STICK SHELF_NEW SHELF_OLD
# NEW and OLD are two versions of deck-play, and WRITE_STICK is the example of this package. SHELF_NEW and SHELF_OLD are
# the example `shelf_times` of screen/shelf, built with two versions of the shelf: what the program with the screen does.
#
# It mounts disks as root, so it only runs on GitHub's own machines (.github/workflows/loading.yml). It needs dosfstools,
# exfatprogs, dmsetup, ffmpeg and jq. The speeds are simulated: a real stick also has pauses of its own, and a Raspberry Pi
# has another processor.
[ "$GITHUB_ACTIONS" = true ] && [ "$RUNNER_ENVIRONMENT" = github-hosted ] || { echo "Only on GitHub's own machines."; exit 2; }
set -euo pipefail
new=$(realpath "$1") old=$(realpath "$2") write=$(realpath "$3")
shelf_new=$(realpath "$4") shelf_old=$(realpath "$5")
work=$(mktemp -d) && cd "$work"
say() { echo "$*" | tee -a "$GITHUB_STEP_SUMMARY"; }

# 6 minutes of kicks, notes and noise that the tool calculates itself.
mkdir music
"$new" run --runs 1 --script plain --seconds 360 --save long.wav made-up:360 >/dev/null
make_song() { ffmpeg -nostdin -loglevel error -i long.wav -ar 44100 "${@:2}" "music/$1"; }
make_song wav.wav -c:a pcm_s16le
make_song flac.flac -sample_fmt s16
make_song alac.m4a -c:a alac -sample_fmt s16p
make_song aac.m4a -c:a aac -b:a 256k
make_song mp3.mp3 -c:a libmp3lame -b:a 320k
rm long.wav
# The same with a big cover, for the player with the screen. A WAV has none.
mkdir covers
ffmpeg -nostdin -loglevel error -f lavfi -i testsrc2=s=1400x1400 -vf noise=alls=40 -frames:v 1 -q:v 3 cover.jpg
cp music/wav.wav covers
for file in flac.flac alac.m4a aac.m4a mp3.mp3; do
  ffmpeg -nostdin -loglevel error -i music/$file -i cover.jpg -map 0:a -map 1:v -c copy -disposition:v:0 attached_pic covers/$file
done
ls -l cover.jpg
ls -l music
songs="wav flac alac aac mp3"

# stick NAME: an image, behind a device that can fail as if somebody had pulled the stick out.
sectors=$((600 * 2048))
stick() {
  truncate -s 600M "$1.img"
  if [ "$1" = fat32 ]; then mkfs.vfat -F 32 "$1.img" >/dev/null; else mkfs.exfat "$1.img" >/dev/null; fi
  loop=$(sudo losetup --find --show "$1.img")
  sudo dmsetup create stick --table "0 $sectors linear $loop 0"
  # Linux reads 128 KB ahead on a stick. These machines do 4 MB, which makes the first piece of a slow file come late.
  sudo blockdev --setra 256 /dev/mapper/stick
  mkdir -p mnt
  sudo mount -t "$([ "$1" = fat32 ] && echo vfat || echo exfat)" -o "uid=$(id -u)" /dev/mapper/stick mnt
}
drop() {
  sudo umount --lazy mnt
  sudo dmsetup remove --retry --force stick
  sudo losetup --detach "$loop"
}
pull_out() {
  sudo dmsetup suspend --noflush --nolockfs stick
  sudo dmsetup load stick --table "0 $sectors error"
  sudo dmsetup resume stick
}
cold() { sync; echo 3 | sudo tee /proc/sys/vm/drop_caches >/dev/null; }
# at SPEED COMMAND...: with so many MB per second from the stick, as this user.
at() {
  sudo systemd-run --quiet --scope --uid="$(id -u)" -p "IOReadBandwidthMax=/dev/mapper/stick $1M" -- "${@:2}"
}
# Late blocks are no failure here, because these machines are shared.
may_be_late() { "$@" || [ $? -eq 1 ]; }

for name in exfat fat32; do
  stick $name
  # In the order of their names, so 4.mp3 and 5.wav.
  "$write" mnt music/*
  say ""
  say "### $name on $(uname -m), $(findmnt -n -o FSTYPE mnt)"
  say "It reads $(($(sudo blockdev --getra /dev/mapper/stick) / 2)) KB ahead. First the limit itself, then ms after the choice of the song. Goals: 500 for the first sound, 2000 for everything."
  say ""
  say "| MB/s | song | MB | first sound | file read, beats | all decoded | from the disk |"
  say "|---|---|---|---|---|---|---|"
  for speed in 10 20 35 100; do
    cold
    took=$({ TIMEFORMAT=%R; time at $speed cat mnt/DECKS/MUSIC/5.wav >/dev/null; } 2>&1)
    size=$(stat -c %s mnt/DECKS/MUSIC/5.wav)
    really=$(jq -n "$size / 1e6 / $took")
    say "| $speed | only reading | | | | | $(printf %.1f "$really") MB/s |"
    # Otherwise the limit does nothing here, and all other numbers are wrong.
    jq -en "$really < $speed * 1.25 and $really > $speed * 0.6" >/dev/null
    for round in 1 2 3; do
      cold
      may_be_late at $speed "$new" load --stick mnt --json "load-$name-$speed-$round.json" >"load.txt"
      jq -e 'all(.loads[]; .file == "whole" and .refused == null and .from_disk > 0.95)' "load-$name-$speed-$round.json" >/dev/null ||
        { cat load.txt "load-$name-$speed-$round.json"; exit 1; }
    done
    # The middle one of three.
    jq -rs --arg speed $speed '[.[].loads] | transpose | to_entries[] | .value as $all |
      ["aac", "alac", "flac", "mp3", "wav"][.key] as $song |
      def mid(key): [$all[] | key] | sort | .[1] | round;
      "| \($speed) | \($song) | \($all[0].mb) | \(mid(.first_sound_ms)) | \(mid(.read_ms)) | \(mid(.whole_ms)) | \($all[0].from_disk * 100 | round)% |"' \
      load-$name-$speed-?.json | tee -a "$GITHUB_STEP_SUMMARY"
  done

  if [ $name = exfat ]; then
    say ""
    say "### Until the first sound of a song of a stick, in ms: the player before this change, and now"
    say ""
    say "| MB/s | song | before | now | beats came, s after the start | missing frames |"
    say "|---|---|---|---|---|---|"
    for speed in 10 35; do for song in $songs; do
      cold
      may_be_late at $speed "$old" run --to clock --priority 0 --script plain --seconds 1 --json old.json --stick mnt $song >/dev/null
      cold
      may_be_late at $speed "$new" run --to clock --priority 0 --script plain --seconds 8 --json new.json --stick mnt $song >/dev/null
      jq -e '.stick.file == "whole" and .missing_frames == 0 and .track.grid.from == "program"' new.json >/dev/null || { jq . new.json; exit 1; }
      jq -rs --arg speed $speed --arg song $song '"| \($speed) | \($song) | \([.[0].stick.check_ms, .[0].decode.first_sound_ms] | max | round) | \(.[1].decode.first_sound_ms | round) | \(.[1].loads[0].beats_at) | \(.[1].missing_frames) |"' \
        old.json new.json | tee -a "$GITHUB_STEP_SUMMARY"
    done; done
  fi

  say ""
  say "### A changed file, and a stick that is pulled out ($name)"
  # One bit in the middle. Nothing before the last byte can tell.
  cp mnt/DECKS/MUSIC/4.mp3 right.mp3
  printf '\001' | dd of=mnt/DECKS/MUSIC/4.mp3 bs=1 seek=7000000 conv=notrunc status=none
  cold
  may_be_late at 10 "$new" run --to clock --priority 0 --script plain --seconds 4 --json changed.json --stick mnt mp3 >changed.txt
  jq -e '.stick.file == "changed" and .track.grid == null and .decode.first_sound_ms < 500 and .missing_frames == 0' changed.json >/dev/null ||
    { cat changed.txt; exit 1; }
  say "- One changed bit: it plays after $(jq '.decode.first_sound_ms | round' changed.json) ms, without beats. The file was read after $(jq '.decode.read_ms | round' changed.json) ms, and is '$(jq -r .stick.file changed.json)'."
  cp right.mp3 mnt/DECKS/MUSIC/4.mp3

  # The first song is in memory after 0.5 s. The stick is gone after 2, and the script wants the next song after 3.
  printf '0 play\n3 load wav\n5 end\n' >next.txt
  cold
  (sleep 2; pull_out) & pulling=$!
  may_be_late at 35 "$new" run --to clock --priority 0 --script next.txt --json pulled.json --stick mnt mp3 >pulled.txt
  wait $pulling
  jq -e '.stick.file == "whole" and .loads[1].refused != null and .loads[1].on_deck_at == null and .missing_frames == 0' pulled.json >/dev/null ||
    { cat pulled.txt; jq . pulled.json; exit 1; }
  say "- Pulled out before the next song: '$(jq -r '.loads[1].refused' pulled.json)'. The song before played to the end of the run, with $(jq .missing_frames pulled.json) missing frames."
  drop

  stick $name
  "$write" mnt music/*
  # The WAV needs 6 seconds at this speed.
  cold
  (sleep 2; pull_out) & pulling=$!
  may_be_late at 10 "$new" run --to clock --priority 0 --script plain --seconds 6 --json pulled.json --stick mnt wav >pulled.txt
  wait $pulling
  jq -e '.stick.file == "unreadable" and .track.grid == null and .loads[0].cut and .missing_frames == 0' pulled.json >/dev/null ||
    { cat pulled.txt; jq . pulled.json; exit 1; }
  say "- Pulled out while a song was loading: it had $(jq '.memory.track_mb / 8 / 0.0441 | round' pulled.json) s of the song, and played $(jq .seconds pulled.json) s with $(jq .missing_frames pulled.json) missing frames and without beats."
  drop

  # The program with the screen has its own way from the choice of a song to the deck, and `deck-load` in it too.
  stick $name
  "$shelf_new" write mnt covers/*
  mkdir mnt/FOLDER
  cp covers/* mnt/FOLDER
  # shelf VERSION SPEED KIND TOP SONG [OTHER]: one line of JSON.
  forget="sync; echo 3 | sudo tee /proc/sys/vm/drop_caches >/dev/null"
  shelf() {
    local program=$shelf_new
    [ "$1" = new ] || program=$shelf_old
    # `sudo` takes the variables of this script away.
    at "$2" env SHELF_COLD="$forget" "$program" load "${@:3}" | jq -c --arg version "$1" --arg speed "$2" --arg kind "$3" --arg other "${6:-}" \
      '. + {version: $version, speed: ($speed | tonumber), kind: $kind, other: $other}' >>"shelf-$name.jsonl"
  }
  for speed in 10 20 35 100; do for song in $songs; do for version in old new; do
    for round in 1 2 3; do shelf $version $speed stick mnt $song; done
    [ $speed = 20 ] || [ $speed = 100 ] || shelf $version $speed folder mnt/FOLDER $song
    [ $speed != 10 ] || [ $song = wav ] || for round in 1 2 3; do shelf $version $speed stick mnt $song wav; done
  done; done; done
  # Each cell has the version before, and this one. The middle one of three, or the only one.
  table() {
    jq -rs --arg what "$1" 'def mid(all; key): [all[] | key // empty] | sort | if . == [] then "-" else .[length / 2 | floor] | round end;
      [.[] | select((if .other == "" then .kind else "other" end) == $what)] | group_by([.speed, .song])[] |
      [.[] | select(.version == "old")] as $a | [.[] | select(.version == "new")] as $b |
      def cell(key): "\(mid($a; key)), \(mid($b; key))";
      "| \(.[0].speed) | \(.[0].song) | \(cell(.first_sound_ms)) | \(cell(.wave_ms)) | \(cell(.cover_ms)) | \(cell(.beats_ms)) | \(cell(.whole_ms)) | \(cell(.asked_mb)) | \(cell(.disk_mb)) | \(cell(.peak_mb)) |"' \
      "shelf-$name.jsonl" | tee -a "$GITHUB_STEP_SUMMARY"
  }
  for what in stick folder other; do
    say ""
    case $what in
      stick) say "### The program with the screen: a prepared song ($name)" ;;
      folder) say "### The program with the screen: a file that nobody prepared, from the same stick ($name)" ;;
      other) say "### The program with the screen: chosen while the WAV before it is still being read ($name)" ;;
    esac
    say ""
    say "In each cell the shelf before this change, and now. Times in ms after the choice."
    say ""
    say "| MB/s | song | first sound | waveform | cover | beats | all of it | MB asked for | MB from the disk | peak MB in memory |"
    say "|---|---|---|---|---|---|---|---|---|---|"
    table $what
  done
  # Otherwise the times are those of the memory of the computer. The smallest song has 12 MB.
  jq -es 'length == 164 and all(.[]; .disk_mb > 12)' "shelf-$name.jsonl" >/dev/null || { cat "shelf-$name.jsonl"; exit 1; }
  # Another way to load gives the same sound, bit for bit.
  jq -es 'group_by(.song) | length == 5 and all(.[]; [.[].sound] | unique | length == 1)' "shelf-$name.jsonl" >/dev/null ||
    { echo "The sound is another one."; cat "shelf-$name.jsonl"; exit 1; }
  say ""
  say "Both versions gave the same sound, bit for bit."
  # The goals of chapter 5, for each single try.
  jq -c 'select(.version == "new" and .kind == "stick") |
    select(.whole != true or .beats_ms == null or .wave_ms == null or .first_sound_ms > 500 or
      (.speed >= 35 and .other == "" and ([.whole_ms, .beats_ms] | max) > 2000))' "shelf-$name.jsonl" >"missed-$name.jsonl"

  # The WAV needs 6 seconds at this speed.
  (sleep 3; pull_out) & pulling=$!
  at 10 env SHELF_COLD="$forget" "$shelf_new" load stick mnt wav >pulled.json
  wait $pulling
  say ""
  say "Pulled out while it loaded a song: $(cat pulled.json)"
  jq -e '.first_sound_ms < 500 and .whole == false and (.beats_ms == null or .beats_ms >= .whole_ms)' pulled.json >/dev/null
  drop
done
if [ -s missed-exfat.jsonl ] || [ -s missed-fat32.jsonl ]; then
  say ""
  say "**A goal was missed by the program with the screen:**"
  cat missed-*.jsonl | tee -a "$GITHUB_STEP_SUMMARY"
  exit 1
fi
