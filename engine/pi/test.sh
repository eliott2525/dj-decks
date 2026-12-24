#!/bin/sh
# Tests pi.sh with pretend Raspberry Pis: folders with the small files that Linux would show, and pretend commands.
# It builds nothing and plays nothing. The real program is tested in .github/workflows/pi.yml.
here=$(cd "$(dirname "$0")" && pwd) || exit 2
box=$(mktemp -d) && [ -n "$box" ] || exit 2
trap 'rm -rf "${box:?}"' EXIT
failed=0 passed=0

# A project of its own, so that the reports of the real one stay as they are.
mkdir -p "$box/project/engine/pi" "$box/bin"
cp "$here/pi.sh" "$box/project/engine/pi/"
pi=$box/project/engine/pi/pi.sh
reports=$box/project/engine/target/pi/reports

put() { mkdir -p "$(dirname "$box/$1")" && cat >"$box/$1"; }
pretend() { put "bin/$1" && chmod +x "$box/bin/$1"; }

# A Pi 5 on which all is well, with a USB card. The card is one of the plainest kind.
new_pi() {
  rm -rf "${box:?}/root"
  printf 'Raspberry Pi 5 Model B Rev 1.0\0' | put root/proc/device-tree/model
  printf '\000\000\023\210' | put root/proc/device-tree/chosen/power/max_current # 5000
  echo 'PRETTY_NAME="Debian GNU/Linux 13 (trixie)"' | put root/etc/os-release
  printf 'MemTotal:        4147728 kB\nMemFree:         2100000 kB\nMemAvailable:    3500000 kB\n' | put root/proc/meminfo
  echo 45000 | put root/sys/class/thermal/thermal_zone0/temp
  echo performance | put root/sys/devices/system/cpu/cpu0/cpufreq/scaling_governor
  : | put root/usr/lib/aarch64-linux-gnu/libasound.so.2
  put root/proc/asound/cards <<'END'
 0 [vc4hdmi0       ]: vc4-hdmi - vc4-hdmi-0
                      vc4-hdmi-0
 1 [vc4hdmi1       ]: vc4-hdmi - vc4-hdmi-1
                      vc4-hdmi-1
 2 [Device         ]: USB-Audio - USB Audio - Device
                      C-Media Electronics Inc. USB Audio Device at usb-xhci-hcd.0-1, full speed
END
  for card in 0 1 2; do echo closed | put root/proc/asound/card$card/pcm0p/sub0/status; done
  mkdir -p "$box/root/proc/asound/card2/pcm0c"
  echo 0d8c:0014 | put root/proc/asound/card2/usbid
  usb_card S16_LE 2 '44100, 48000'
  : | put root/dev/snd/controlC2
}
usb_card() {
  put root/proc/asound/card2/stream0 <<END
C-Media Electronics Inc. USB Audio Device at usb-xhci-hcd.0-1, full speed : USB Audio

Playback:
  Status: Stop
  Interface 1
    Altset 1
    Format: $1
    Channels: $2
    Endpoint: 0x01 (1 OUT) (ADAPTIVE)
    Rates: $3
    Bits: 16
    Channel map: FL FR

Capture:
  Status: Stop
  Interface 2
    Altset 1
    Format: S16_LE
    Channels: 1
    Rates: 48000
END
}
throttled() { printf '#!/bin/sh\n[ "$1" = get_throttled ] && echo throttled=%s\n' "$1" | pretend vcgencmd; }

printf '#!/bin/sh\n[ "$1" = -r ] && echo 6.12.47+rpt-rpi-2712 || echo aarch64\n' | pretend uname
printf '#!/bin/sh\n[ "$1" = LONG_BIT ] && echo ${BITS:-64} || echo 16384\n' | pretend getconf
printf '#!/bin/sh\nprintf "Filesystem 1024-blocks Used Available\\nx 1 1 %%s\\n" ${DISK:-20000000}\n' | pretend df
printf '#!/bin/sh\ncat "%s"\n' "$box/kernel" | pretend journalctl
echo 'usb 1-1: new full-speed USB device number 4' >"$box/kernel"
for tool in cc pkg-config curl git; do printf '#!/bin/sh\nexit 1\n' | pretend $tool; done
# A pretend deck-play: does what the test wrote into the file `plays`.
put project/engine/target/pi/deck-play <<'END'
#!/bin/sh
[ "$1" != cards ] || { echo "hw:CARD=Device,DEV=0   USB Audio Device"; exit; }
echo "$@" >"$PLAYS.asked"
while [ $# -gt 0 ]; do [ "$1" != --json ] || json=$2; shift; done
. "$PLAYS"
END
chmod +x "$box/project/engine/target/pi/deck-play"
export DECK_PI_ROOT="$box/root" PLAYS="$box/plays" PATH="$box/bin:$PATH"

# run WANTED_CODE OPTIONS... Leaves what it said in $said.
run() {
  wanted=$1
  shift
  said=$(sh "$pi" "$@" 2>&1)
  code=$?
  [ $code -eq "$wanted" ] || fail "'$*' ends with $code instead of $wanted"
}
fail() { failed=$((failed + 1)); printf 'FAILED %s: %s\n%s\n\n' "$name" "$1" "$said"; }
has() { case $said in *"$1"*) passed=$((passed + 1)) ;; *) fail "without '$1'" ;; esac; }
hasnt() { case $said in *"$1"*) fail "with '$1'" ;; *) passed=$((passed + 1)) ;; esac; }

name="a good Pi 5"
new_pi; throttled 0x0
run 0 check
has 'OK    Raspberry Pi 5 Model B Rev 1.0'
has 'Debian GNU/Linux 13 (trixie), Linux 6.12.47+rpt-rpi-2712, memory in pages of 16 KB, 64-bit'
has '3.5 GB of 4.1 GB'
has 'OK    The power supply gives 5000 mA'
has 'OK    Enough power, and never too hot'
has 'OK    The clock of the processor is steady'
has 'OK    1 sound card for the deck'
has 'OK    deck-play is built'
hasnt STOP

name="too little power"
throttled 0x50005; run 1 check; has 'STOP  The Pi gets too little power right now (0x50005)'; has 'slowing itself down right now'
throttled 0x50000; run 0 check; has 'too little power at some moment'; has 'slowed itself down at some moment'
hasnt 'Enough power'
throttled 0x80008; run 0 check; has 'slowing itself down right now (0x80008)'; hasnt 'too little power'
throttled error=1; run 0 check; has "doesn't say if it has enough power"
rm "$box/bin/vcgencmd"; run 0 check; has "doesn't say if it has enough power"
throttled 0x0
printf '\000\000\013\270' | put root/proc/device-tree/chosen/power/max_current
run 0 check; has 'LOOK  The power supply gives 3000 mA'

name="other computers"
new_pi; printf 'Raspberry Pi 4 Model B Rev 1.4\0' | put root/proc/device-tree/model
run 0 check; has 'LOOK  This is a Raspberry Pi 4'
rm -r "${box:?}/root/proc/device-tree"; run 0 check; has "This isn't a Raspberry Pi"; hasnt 'Enough power'
new_pi; BITS=32; export BITS; run 1 check; has 'only 32-bit'; unset BITS
DISK=900000; export DISK; run 1 check; has 'Only 0 GB are free'; unset DISK
printf 'MemTotal: 2000000 kB\nMemAvailable: 900000 kB\n' | put root/proc/meminfo; run 0 check; has 'LOOK  Only 0.9 GB'
echo 78000 | put root/sys/class/thermal/thermal_zone0/temp; run 0 check; has '78 °C already'
echo ondemand | put root/sys/devices/system/cpu/cpu0/cpufreq/scaling_governor
run 0 check; has "changes with the work ('ondemand')"; has 'echo performance | sudo tee'
rm "$box/root/usr/lib/aarch64-linux-gnu/libasound.so.2"; run 1 check; has 'sudo apt install libasound2-dev'

name="what 'deck check' shows of it"
new_pi
run 0 health; has 'OK    A sound card for the deck: USB Audio - Device'; has 'OK    Enough power'; hasnt 'build'; hasnt 'Ready'
throttled 0x50005; run 0 health; has 'STOP  The Pi gets too little power right now'; throttled 0x0

name="the real-time priority"
new_pi
said=$(ulimit -r 0; sh "$pi" check 2>&1)
has "LOOK  The sound can't go before other work yet"
has "printf '@audio - rtprio 95\\n@audio - memlock unlimited\\n' | sudo tee"

name="the messages of the kernel"
new_pi; : >"$box/kernel"; run 0 check; has 'LOOK  You may not read what Linux says about USB and power'; has 'sudo usermod -aG adm $USER'

name="sound cards"
new_pi
run 0 cards
has 'USB Audio - Device (USB)'
has '--card hw:CARD=Device,DEV=0'
has 'it plays S16_LE, 2 channels, 44100, 48000 Hz'
has 'vc4-hdmi-1: the sound of the screen'
hasnt 'CARD=vc4hdmi'
usb_card S24_3LE 2 '44100, 48000'; run 0 cards; has '--card plughw:CARD=Device,DEV=0'
usb_card 'U8 S16_LE' 2 48000; run 0 cards; has '--card hw:'; has 'it plays U8,'; has 'it plays S16_LE,'
usb_card S16_LE 2 44100; run 0 cards; has '--card plughw:'
usb_card S16_LE 2 '32000, 148000'; run 0 cards; has '--card plughw:'
usb_card S32_LE 6 '44100 - 192000 (continuous)'; run 0 cards; has '--card hw:'; has '6 channels, 44100 - 192000 (continuous) Hz'
usb_card S16_LE 2 '8000 - 44100 (continuous)'; run 0 cards; has '--card plughw:'
printf 'state: RUNNING\nowner_pid   : 812\n' | put root/proc/asound/card2/pcm0p/sub0/status
echo pipewire | put root/proc/812/comm
run 0 check; has 'Another program uses a sound card: pipewire (process 812'
rm -r "${box:?}/root/proc/asound/card2"; run 0 check; has 'LOOK  No sound card for the deck'
echo '--- no soundcards ---' | put root/proc/asound/cards; run 0 cards; has 'has no sound card'
rm -r "${box:?}/root/proc/asound"; run 0 cards; has 'has no sound card'

name="records of a run"
new_pi
put root/proc/asound/card2/pcm0p/sub0/hw_params <<'END'
access: RW_INTERLEAVED
format: S16_LE
rate: 48000 (48000/1)
period_size: 256
END
last() { said=$(cat "$reports"/*/"$1" 2>&1); }
again() { rm -rf "${reports:?}"; }
put plays <<'END'
sleep 1; echo "{}" >"$json"; echo "Nothing was late, missing or broken."
END
run 0 run --card hw:CARD=Device,DEV=0 --track '/media/somebody/A secret song.mp3' --minutes 2
has 'Result: nothing was late, missing or broken'
said=$(cat "$box/plays.asked")
has '--to card --script everything --block 256 --rate 48000 --busy 0 --seconds 120 --card hw:CARD=Device,DEV=0 --json'
has '-- /media/somebody/A secret song.mp3'
last how.txt; has "To card, card 'hw:CARD=Device,DEV=0', script everything, blocks of 256 at 48000 Hz, 120 s, 0 busy"
has 'End code 0: nothing was late'; hasnt secret
last card-opened.txt; has 'period_size: 256'; has '/proc/asound/card2/pcm0p/sub0/hw_params'
last computer.txt; has 'Raspberry Pi 5'
last cards.txt; has 'hw:CARD=Device,DEV=0   USB Audio Device'
said=$(cat "$reports/all.txt"); has 'card hw:CARD=Device,DEV=0 block 256, 120 s, end code 0'; hasnt secret

again
put plays <<'END'
echo "deck-play: can't start the card: The requested device is temporarily busy" >&2; exit 2
END
run 2 run --card Device
has "Result: it couldn't play. deck-play: can't start the card: The requested device is temporarily busy"
said=$(ls "$reports"/*); hasnt report.json; has text.txt

name="nothing private in a record"
again
echo 'echo "{}" >"$json"' | put plays
run 0 run --card Device --script /media/somebody/presses.txt
last how.txt; has 'script presses.txt'; hasnt somebody
again
cat >"$box/kernel" <<'END'
usb 1-1: SerialNumber: 0123456789
ax88179_178a 2-1:1.0 eth1: register 'ax88179_178a' at usb-xhci-hcd.1-1, 12:34:56:78:9a:bc
usb 1-1: USB disconnect, device number 4
hwmon hwmon1: Undervoltage detected!
wlan0: connected to a network
END
put plays <<'END'
echo "deck-play: can't play '/media/somebody/A secret song.mp3': No such file" >&2; exit 2
END
run 2 run --card Device --track '/media/somebody/A secret song.mp3'
has "can't play '/media/somebody/A secret song.mp3': No such file"; has "Result: it couldn't play. text.txt says why"
said=$(cat "$reports/all.txt" "$reports"/*/how.txt); has 'text.txt says why'; hasnt secret; hasnt somebody
last kernel.txt; has 'USB disconnect'; has 'Undervoltage'; hasnt 0123456789; hasnt 12:34; hasnt wlan0
# The file with the beats has the name of the track too, and a script can be in a folder with a name.
for why in "'A secret song.beats.txt' has a mistake in line 3" "can't read the script '/media/somebody/presses.txt'"; do
  again; echo "echo \"deck-play: $why\" >&2; exit 2" | put plays
  run 2 run --card Device --track '/media/somebody/A secret song.mp3' --script /media/somebody/presses.txt
  said=$(cat "$reports/all.txt" "$reports"/*/how.txt); has 'text.txt says why'; hasnt secret; hasnt somebody
done
: >"$box/kernel"

name="records of a run"
again
put plays <<'END'
echo "{}" >"$json"; echo "PROBLEM: 3 blocks came late."; echo "PROBLEM: 1 other errors of the card."; exit 1
END
run 1 run --card Device; has 'Result: 3 blocks came late. 1 other errors of the card.'
again; echo 'kill -SEGV $$' | put plays; run 139 run --card Device; has 'Result: it crashed'
again; echo 'kill -KILL $$' | put plays; run 137 run --card Device; has 'Result: something killed it'

again; echo 'exec sleep 60.125' | put plays
(sleep 3; pkill -TERM -f "^sh $pi run") &
run 130 run --card Device; has 'Result: stopped by hand'
wait
[ -z "$(pgrep -f 'sleep 60.125')" ] || fail "the player still runs"
again; echo 'sleep 1; echo "{}" >"$json"' | put plays
sh "$pi" run --card Device >/dev/null 2>&1 & sh "$pi" run --card Device >/dev/null 2>&1 & wait
said=$(cat "$reports/all.txt"); [ "$(echo "$said" | grep -c 'end code 0')" -eq 2 ] || fail "two runs at once don't make two records"

name="wrong use"
again
run 2 run; has '--card hw:CARD=Device,DEV=0'; has 'Which card?'
run 2 run --card; has '--card needs a value'
run 2 run --loud 3; has "I don't know --loud"
for value in 0 08 -1 1.5 ten '' 99999; do run 2 run --card Device --minutes "$value"; has '--minutes needs a whole number'; done
run 2 dance; has "I don't know 'dance'"
run 2 build window; has "with 'build screen' deck-screen"
run 0 --help; has 'pi.sh check'
rm "$box/project/engine/target/pi/deck-play"; run 2 run --card Device; has "isn't built yet"
[ ! -e "$reports" ] || fail "wrong use leaves a record"

echo "$passed checks passed, $failed failed."
[ $failed -eq 0 ]
