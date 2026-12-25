#!/bin/sh
# Makes a folder of music that nobody prepared: several kinds of files, a folder inside, some damaged, one without tags
# and one that isn't music. MUSIC is what test/music.js made.
#
#   sh screen/test/folder.sh MUSIC FOLDER
set -eu
[ $# = 2 ] || { echo "say MUSIC and FOLDER" >&2; exit 2; }
music=$1 to=$2
mkdir -p "$to/Warm-up/Vinyl rips"
song() { ls "$music"/music/"$1"*.flac; }
cover() { echo "$music/covers/$(echo "$1" | sed 's/^0*//').png"; }
make() { # NUMBER FILE OPTIONS...
  number=$1 file=$2; shift 2
  ffmpeg -y -loglevel error -threads 2 -i "$(song "$number")" "$@" "$to/$file"
}
make 0017 "tide 1.mp3" -map 0 -c:v mjpeg -q:v 3 -b:a 320k -metadata TBPM=126 -metadata TKEY=8A
make 0042 "Late Light.m4a" -map 0 -c:v mjpeg -q:v 3 -c:a aac -b:a 256k -disposition:v attached_pic
make 0088 "Warm-up/station.aiff" -map 0 -c:v png -write_id3v2 1 -metadata TBPM=127.5
make 0131 "Warm-up/signal.wav" -map 0:a
make 0359 "Warm-up/no tags at all.mp3" -map 0:a -map_metadata -1 -write_xing 1 -id3v2_version 0 -b:a 192k
cp "$(song 0415)" "Warm-up.tmp" 2>/dev/null && mv Warm-up.tmp "$to/Warm-up/Vinyl rips/0415.flac"
# Stops in the middle.
flac=$(song 0424)
head -c "$(($(wc -c < "$flac") / 2))" "$flac" > "$to/cut in the middle.flac"
# A hole in the middle.
cp "$to/tide 1.mp3" "$to/a hole.mp3"
dd if=/dev/zero of="$to/a hole.mp3" bs=1000 seek=3000 count=300 conv=notrunc 2>/dev/null
echo "This is no music." > "$to/not music.mp3"
: > "$to/empty.wav"
echo "Read me" > "$to/notes.txt"
ls -lR "$to"
