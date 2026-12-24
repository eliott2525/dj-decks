#!/bin/sh
# Makes what test-boot.sh needs, where the program for the Pi can run:
#   engine/pi/startup/test-things.sh DECK_SCREEN MAKE_STICK FOLDER
# - `stick`: what our Mac app would copy to a stick, with one file: a steady measuring tone of 1000 Hz
# - `pictures`: what the deck must show, drawn by the same program without a screen (--robot)
set -eu
deck=$1 make_stick=$2 folder=$3
mkdir -p "$folder/music/music" "$folder/pictures" "$folder/stick"
cd "$folder"
python3 -c '
import array, math, wave
period = [round(16000 * math.sin(math.pi * n / 24)) for n in range(48)]
with wave.open("music/music/tone.wav", "wb") as out:
    out.setparams((2, 2, 48000, 0, "NONE", ""))
    out.writeframes(array.array("h", [v for v in period for side in "LR"] * 60000).tobytes())'
# number title artist album genre bpm key seconds first-beat added playlists file
printf '%s\t' 1 'Measuring tone 1000 Hz' 'Boot test' '' '' 120 Am 60 0 20000 'Boot test' >music/songs.tsv
echo tone.wav >>music/songs.tsv
"$make_stick" music stick

pictures() { sed 's/^picture /&pictures\//' | "$deck" --robot "$@" | grep -v '"ok":true' && exit 1 || true; }
pictures <<'END'
wait 1500
picture no-stick.png
card gone
wait 100
picture nothing.png
END
pictures --stick stick <<'END'
wait 1500
picture stick.png
tap browse
wait 1500
picture list.png
tap knob
wait 1500
picture loaded.png
END
pictures --stick stick <<'END'
wait 1500
pull
wait 1500
picture pulled.png
card gone
wait 200
picture pulled-silent.png
END
ls -l pictures
