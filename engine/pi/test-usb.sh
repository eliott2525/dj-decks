#!/bin/bash
# Tests deck-play and pi.sh with a USB sound card that QEMU makes up, on a whole pretend computer: Debian 13 with its own
# kernel and its real driver for USB sound cards, 4 Cortex-A76 cores and 4 GB of memory, like a Raspberry Pi 5.
# It is many times slower than a Pi, so late blocks say nothing here. What counts is that it plays, and what the record
# says when the card is pulled out, missing or in use.
#   engine/pi/test-usb.sh FOLDER       for GitHub's Linux ARM machines. Needs engine/target/pi/deck-play
set -euo pipefail
here=$(cd "$(dirname "$0")/.." && pwd)
work=$1
mkdir -p "$work" && cd "$work"

image=https://cloud.debian.org/images/cloud/trixie/latest/debian-13-generic-arm64.qcow2
curl -fsSL --retry 3 -o disk.qcow2 "$image"
qemu-img resize -q disk.qcow2 6G
ssh-keygen -q -t ed25519 -N '' -f key
echo 'instance-id: pretend-pi' >meta-data
cat >user-data <<END
#cloud-config
users:
  - name: pi
    groups: [audio, adm]
    shell: /bin/bash
    sudo: 'ALL=(ALL) NOPASSWD:ALL'
    ssh_authorized_keys: ['$(cat key.pub)']
packages: [alsa-utils]
END
genisoimage -quiet -output seed.iso -volid cidata -joliet -rock user-data meta-data
qemu-system-aarch64 -machine virt -accel tcg,thread=multi -cpu cortex-a76 -smp 4 -m 4G \
  -bios /usr/share/qemu-efi-aarch64/QEMU_EFI.fd \
  -drive if=virtio,file=disk.qcow2 -drive if=virtio,format=raw,file=seed.iso \
  -nic user,model=virtio-net-pci,hostfwd=tcp:127.0.0.1:2222-:22 \
  -audiodev wav,id=ear,path=heard.wav,out.frequency=48000 \
  -device qemu-xhci,id=usb -device usb-audio,id=card,bus=usb.0,audiodev=ear \
  -display none -serial file:console.txt -monitor unix:monitor,server,nowait &
computer=$!
trap 'kill $computer 2>/dev/null || true' EXIT

pi() { ssh -q -i key -p 2222 -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null -o ConnectTimeout=10 pi@127.0.0.1 "$@"; }
qemu() { echo "$1" | socat - unix-connect:monitor >/dev/null; }
step() { printf '\n== %s (%s s)\n' "$1" $SECONDS; }
# It goes on after a mistake, so that one run shows them all.
failed=0
wrong() { echo "WRONG: $1"; failed=$((failed + 1)); }
# The last run must have this text in one of its files: has FILE TEXT
has() {
  pi "cat \$(ls -d dj-decks/engine/target/pi/reports/2* | tail -n 1)/$1" >file.txt || true
  grep -q -- "$2" file.txt || wrong "no '$2' in $1"
}
# `check` must say this. It ends with 1 here, because this computer has nothing to build with.
says() {
  pi 'dj-decks/engine/pi/pi.sh check' >file.txt || true
  grep -- "$1" file.txt || wrong "'check' doesn't say '$1'"
}
# play CODES OPTIONS... CODES is what it may end with, such as 01.
play() {
  local codes=$1 code=0
  shift
  pi "dj-decks/engine/pi/pi.sh run $*" || code=$?
  [[ $codes == *$code* ]] || wrong "it ended with $code, and not with one of $codes"
}

step "Start the computer"
until pi true; do
  kill -0 $computer && [ $SECONDS -lt 900 ] || { tail -n 50 console.txt; exit 1; }
  sleep 5
done
pi 'cloud-init status --wait' || true
tar -C "$here/.." -c engine/pi engine/target/pi/deck-play .github/workflows/engine.yml |
  pi 'mkdir dj-decks && tar -x -C dj-decks'

step "What pi.sh says about it"
pi 'uname -r; cat /proc/asound/cards /proc/asound/card*/stream0'
pi 'dj-decks/engine/pi/pi.sh check' || true
pi 'dj-decks/engine/pi/pi.sh cards' | tee cards.txt
card=$(sed -n 's/^ *--card \(hw:[^ ]*\).*/\1/p' cards.txt)
[ -n "$card" ]

step "Play on it, as after the first start"
play 01 --card "$card"
has report.json '"got": 0'
has report.json '"format": "i16"'
has card-opened.txt 'period_size: 256'

step "Give the sound its right to go first, with the command that pi.sh shows"
command=$(pi 'dj-decks/engine/pi/pi.sh check' | grep -o 'printf .*99-deck.conf' || true)
[ -n "$command" ]
pi "$command"
says 'OK    The sound may go before'
play 01 --card "$card" --block 1024 --seconds 20
has report.json '"got": 70'
has report.json '"memory_locked": true'

step "Pull the card out while it plays"
(sleep 25; qemu 'device_del card') &
play 1 --card "$card" --block 1024 --seconds 120
has report.json 'disconnected'
has report.json 'The card stopped asking for sound'
has kernel.txt 'USB disconnect'

step "Play without a card"
play 2 --card "$card"
has how.txt "couldn't play. deck-play: no sound card has"

step "Plug it in again, while another program uses it"
qemu 'device_add usb-audio,id=card,bus=usb.0,audiodev=ear'
sleep 10
pi "nohup aplay -q -D $card -f S16_LE -r 48000 -c 2 /dev/zero >/dev/null 2>&1 &"
sleep 5
says 'Another program uses a sound card: aplay'
play 2 --card "$card"
has how.txt 'busy'
pi 'pkill aplay' || true

step "Play after the connection is closed"
pi "nohup dj-decks/engine/pi/pi.sh run --card $card --block 1024 --seconds 15 >/dev/null 2>&1 &"
sleep 60
pi 'cat dj-decks/engine/target/pi/reports/all.txt'
has how.txt 'End code [01]:'

step "Take the records along"
pi 'tar -C dj-decks/engine/target/pi -c reports' | tar -x
qemu quit || true
echo
echo "$failed wrong."
[ $failed -eq 0 ]
