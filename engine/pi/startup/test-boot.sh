#!/bin/bash
# Starts a whole pretend computer with the deck on it, and takes away one part after the other: Debian 13 with its own kernel,
# a graphics card with a screen of 1280 x 720, a USB sound card, a USB stick, a USB keyboard and a small partition as on the
# memory card of a Pi. QEMU makes them all up. It is many times slower than a Pi, so no time and no late block from here
# means anything.
#   engine/pi/startup/test-boot.sh THINGS FOLDER     for GitHub's Linux ARM machines. Needs engine/target/pi/deck-screen,
#                                                    and THINGS from test-things.sh
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
project=$(cd "$here/../../.." && pwd)
things=$(cd "$1" && pwd)
mkdir -p "$2/shots" && cd "$2"

step() { printf '\n== %s (%s s)\n' "$1" $SECONDS; }
# It goes on after a mistake, so that one run shows them all.
failed=0
wrong() { echo "WRONG: $1"; failed=$((failed + 1)); }
right() { echo "right: $1"; }

# ---- the pretend computer

computer=
trap '[ -z "$computer" ] || kill $computer 2>/dev/null || true' EXIT
pi() { ssh -q -i key -p 2222 -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null -o ConnectTimeout=5 pi@127.0.0.1 "$@"; }
qemu() { echo "$1" | socat - unix-connect:monitor >/dev/null; }
# switch_on NAME WORDS_FOR_LINUX OPTIONS_OF_QEMU...
switch_on() {
  local name=$1 linux=$2 since=$SECONDS start
  shift 2
  start=(-kernel vmlinuz -initrd initrd.img -append "$linux")
  [ -n "$linux" ] || start=(-bios /usr/share/qemu-efi-aarch64/QEMU_EFI.fd -drive if=virtio,format=raw,file=seed.iso)
  qemu-system-aarch64 -machine virt -accel tcg,thread=multi -cpu cortex-a76 -smp 4 -m 3G \
    -drive if=virtio,file=disk.qcow2 -drive if=virtio,format=raw,file=memory-card.img "${start[@]}" \
    -nic user,model=virtio-net-pci,hostfwd=tcp:127.0.0.1:2222-:22 \
    -device virtio-gpu-pci,xres=1280,yres=720 -device qemu-xhci,id=usb -device usb-kbd,bus=usb.0 \
    -audiodev "wav,id=ear,path=heard-$name.wav,out.frequency=48000" \
    -blockdev driver=raw,node-name=stick,file.driver=file,file.filename=stick.img \
    -display none -serial "file:console-$name.txt" -monitor unix:monitor,server,nowait "$@" &
  computer=$!
  until pi true; do
    kill -0 $computer && [ $((SECONDS - since)) -lt 600 ] || { tail -n 50 "console-$name.txt"; exit 1; }
    sleep 2
  done
  echo "It answers after $((SECONDS - since)) s."
}
# Without a word to Linux, as when somebody pulls the plug.
cut_power() { qemu quit || true; wait $computer || true; computer=; }
usb_card=(-device usb-audio,id=card,bus=usb.0,audiodev=ear)
usb_stick=(-device usb-storage,id=stick,bus=usb.0,drive=stick)
key() { for one in "$@"; do qemu "sendkey $one"; sleep 0.4; done; }

# ---- what it looks at

shot=0
# picture_of FILE: what is on the screen now
picture_of() { rm -f now.ppm; qemu 'screendump now.ppm'; sleep 0.3; python3 -c 'import sys; from PIL import Image; Image.open("now.ppm").save(sys.argv[1])' "$1"; }
# sees PICTURE [SECONDS]: the screen shows this picture, or does so within that time. The edge of a letter can come out one
# step of 255 lighter or darker, after what was drawn before it.
sees() {
  local until=$((SECONDS + ${2:-60})) said=
  shot=$((shot + 1))
  while :; do
    rm -f now.ppm; qemu 'screendump now.ppm'; sleep 0.3
    said=$(python3 - "$things/pictures/$1.png" "shots/$(printf %02d $shot)-$1.png" <<'END' || true
import sys
from PIL import Image, ImageChops
try:
    now = Image.open("now.ppm").convert("RGB")
except (OSError, SyntaxError) as why:
    sys.exit(print(f"no picture: {why}"))
now.save(sys.argv[2])
wanted = Image.open(sys.argv[1]).convert("RGB")
if now.size != wanted.size:
    sys.exit(print(f"the screen has {now.size}"))
off = [max(one) for one in ImageChops.difference(now, wanted).getdata() if one != (0, 0, 0)]
same = max(off, default=0) <= 1
if same and off:
    print(f"   {len(off)} points are 1 of 255 lighter or darker", file=sys.stderr)
print("same" if same else f"{len(off)} points are different, by up to {max(off)} of 255")
END
    )
    if [ "$said" = same ]; then right "the screen shows '$1'"; return; fi
    if [ $SECONDS -ge $until ]; then wrong "the screen doesn't show '$1': $said"; return; fi
    sleep 1
  done
}
# has FILE TEXT, hasnt FILE TEXT
has() { if grep -qF -- "$2" "$1"; then right "'$2'"; else wrong "no '$2' in this:"; cat "$1"; fi; }
hasnt() { if grep -qF -- "$2" "$1"; then wrong "'$2' in this:"; cat "$1"; else right "no '$2'"; fi; }
# until_true SECONDS WHAT COMMAND... The command runs on the pretend computer.
until_true() {
  local seconds=$1 until=$((SECONDS + $1)) what=$2
  shift 2
  until pi "$@" >/dev/null 2>&1; do
    if [ $SECONDS -ge $until ]; then wrong "not within $seconds s: $what"; return; fi
    sleep 1
  done
  right "$what"
}
check() { pi deck check >said.txt 2>&1 || true; cat said.txt; }
log() { pi sudo deck log >log.txt; }
# The words on the first text screen, where the login is.
login() { pi "sudo cat /dev/vcs1 | fold -w \$(stty size -F /dev/tty1 </dev/null 2>/dev/null | cut -d' ' -f2 | grep . || echo 160)" >said.txt; }
front() { until_true 60 "text screen $1 is in front" "[ \"\$(cat /sys/class/tty/tty0/active)\" = tty$1 ]"; }
# Everything where the deck puts something, with its rights.
files() { pi "sudo find /etc /opt /usr/local /usr/lib/systemd /usr/lib/udev /boot -xdev ! -path '/boot/grub*' -printf '%p %M %u %l\n' | sort"; }
# screen off|detect: pulls the cable of the screen, or puts it in
screen() { pi "echo $1 | sudo tee /sys/class/drm/card*-Virtual-1/status >/dev/null"; }

# ---- the disks

step "Make the computer"
curl -fsSL --retry 3 -o disk.qcow2 https://cloud.debian.org/images/cloud/trixie/latest/debian-13-generic-arm64.qcow2
qemu-img resize -q disk.qcow2 6G
truncate -s 64M memory-card.img && mkfs.vfat -F 32 -n bootfs memory-card.img >/dev/null
# As a Mac does it: a list of parts, and one part with the files.
truncate -s 96M stick.img && echo 'start=2048, type=c' | sfdisk -q stick.img
mkfs.vfat -F 32 -n 'TEST STICK' --offset 2048 stick.img $((95 * 1024)) >/dev/null
mcopy -s -i stick.img@@1M "$things/stick/DECKS" ::
truncate -s 32M plain.img && mkfs.exfat -q -L 'Été PLAIN' plain.img
ssh-keygen -q -t ed25519 -N '' -f key
echo 'instance-id: pretend-pi' >meta-data
cat >user-data <<END
#cloud-config
users:
  - name: pi
    groups: [adm]
    shell: /bin/bash
    lock_passwd: false
    plain_text_passwd: test
    sudo: 'ALL=(ALL) NOPASSWD:ALL'
    ssh_authorized_keys: ['$(cat key.pub)']
END
genisoimage -quiet -output seed.iso -volid cidata -joliet -rock user-data meta-data

step "Start it for the first time, without the deck"
switch_on first ''
pi 'cloud-init status --wait' || true
# The later starts are like those of a Pi: straight into Linux, and with its words on the first text screen.
pi 'sudo sh -c "cat /boot/vmlinuz-*"' >vmlinuz
pi 'sudo sh -c "cat /boot/initrd.img-*"' >initrd.img
linux="$(pi 'grep -o "root=[^ ]*" /proc/cmdline') rw console=ttyAMA0 console=tty1"
pi "sudo touch /etc/cloud/cloud-init.disabled
  sudo mkdir -p /boot/firmware && echo 'LABEL=bootfs /boot/firmware vfat defaults 0 2' | sudo tee -a /etc/fstab >/dev/null
  sudo systemctl daemon-reload && sudo mount /boot/firmware
  sudo apt-get update -q >/dev/null && sudo DEBIAN_FRONTEND=noninteractive apt-get install -qy alsa-utils >/dev/null 2>&1"
tar -C "$project" -c engine/pi engine/target/pi/deck-screen | pi 'mkdir dj-decks && tar -x -C dj-decks'
install=dj-decks/engine/pi/startup/install.sh

step "Install the deck"
files >before.txt
pi "sudo $install" >said.txt 2>&1 && wrong "it installs on any computer"
has said.txt "this isn't a Raspberry Pi, so nothing was changed"
pi "$install --not-a-pi" >said.txt 2>&1 && wrong "it installs without sudo"
has said.txt 'write sudo in front of it'
files | diff before.txt - || wrong "a refused installation changed something"
if ! pi "sudo $install --not-a-pi" >said.txt 2>&1; then
  cat said.txt
  # Raspberry Pi OS has all of it already.
  missing=$(grep -o 'sudo apt install.*' said.txt)
  pi "$missing -qy >/dev/null 2>&1"
  files >before.txt
  pi "sudo $install --not-a-pi" >said.txt 2>&1 || wrong "it can't be installed"
fi
cat said.txt
has said.txt 'The deck opens by itself when this computer is switched on again'
pi 'systemctl is-active deck' >said.txt || true
has said.txt inactive
pi 'sudo systemd-analyze verify deck.service deck-ended.service deck-stick@sda1.service; sudo udevadm verify /etc/udev/rules.d/90-deck.rules' >said.txt 2>&1 || true
hasnt said.txt deck.service; hasnt said.txt ': error'; hasnt said.txt ': warning'
pi 'sudo poweroff' || true
wait $computer || true

step "1. Switch it on with everything plugged in"
switch_on all "$linux" "${usb_card[@]}" "${usb_stick[@]}"
sees stick 240
check
has said.txt 'OK    The deck runs'
has said.txt 'OK    A screen is connected: Virtual-1, 1280x720'
has said.txt "OK    The stick 'TEST STICK' has a library"
has said.txt 'OK    A sound card for the deck: QEMU USB Audio'
hasnt said.txt 'Another program'
pi 'systemd-analyze; systemctl show deck -p ActiveEnterTimestampMonotonic -p NRestarts; ps -o user,cls,rtprio,comm -L -C deck-screen; findmnt -t vfat' || true
pi 'findmnt -no OPTIONS "/run/media/deck-player/TEST STICK"' >said.txt || true
has said.txt ro,
key b; sees list
key ret; sees loaded
key spc; sleep 8
pi 'cat /proc/asound/card*/pcm0p/sub0/status; cat /proc/asound/card*/pcm0p/sub0/hw_params' >said.txt
has said.txt RUNNING; head -n 20 said.txt
picture_of shots/playing.png

step "Pull the sound card out while it plays, and plug it in again"
log; before=$(grep -c 'Sound card: ' log.txt || true)
# QEMU begins its recording from nothing when the card is plugged in again.
cp heard-all.wav heard-before.wav
qemu 'device_del card'
until_true 60 "the deck says that it has no sound" "sudo deck log | grep -q 'No sound'"
qemu 'device_add usb-audio,id=card,bus=usb.0,audiodev=ear'
until_true 60 "the deck has the card again" "[ \$(sudo deck log | grep -c 'Sound card: ') -gt $before ]"
sleep 10
pi 'cat /proc/asound/card*/pcm0p/sub0/status' >said.txt; has said.txt RUNNING

step "Pull the stick out, and put two others in"
qemu 'device_del stick'
until_true 60 "nothing is left of the stick" '[ -z "$(ls /run/media/deck-player)" ] && ! findmnt -t vfat | grep -q media'
qemu 'drive_add 0 if=none,id=plain,format=raw,file=plain.img'
qemu 'device_add usb-storage,id=plain,bus=usb.0,drive=plain'
until_true 60 "a stick with exFAT and an accent is there" 'findmnt "/run/media/deck-player/Été PLAIN" -t exfat'
qemu 'device_add usb-storage,id=stick,bus=usb.0,drive=stick'
until_true 60 "the first stick is there again" '[ -d "/run/media/deck-player/TEST STICK/DECKS" ]'
check
has said.txt "LOOK  The stick 'Été PLAIN' has no library"
has said.txt "OK    The stick 'TEST STICK' has a library"
qemu 'device_del plain'

step "The way back with a keyboard: Ctrl-C, and the login"
key ctrl-c; front 1
sleep 3; login; cat said.txt; picture_of shots/closed.png
has said.txt 'The deck was closed. To open it again, log in and type: sudo deck start'
has said.txt 'login:'
hasnt said.txt 'Password'
key p i ret; sleep 5; key t e s t ret; sleep 8; key d e c k ret; sleep 5
login; cat said.txt; picture_of shots/login.png
has said.txt 'sudo deck remove'
key s u d o spc d e c k spc s t a r t ret; front 7
sees stick 120
check; has said.txt 'OK    The deck runs'

step "2. The options are wrong, so the deck stops each time. The power was cut"
pi "echo 'DECK_OPTIONS=\"--tern 90\"' | sudo tee /etc/deck.conf >/dev/null; sync"
cut_power
switch_on broken "$linux" "${usb_card[@]}" "${usb_stick[@]}"
until_true 240 "it gives up" '[ "$(systemctl is-active deck)" = failed ] && [ "$(systemctl is-active deck-ended)" = inactive ]'
front 1; sleep 3; login; cat said.txt; picture_of shots/gave-up.png
has said.txt 'THE DECK KEEPS STOPPING'
has said.txt "'--tern' means nothing here"
has said.txt 'login:'
check; has said.txt 'STOP  The deck stopped by itself again and again'
pi "echo 'DECK_OPTIONS=\"--turn 0\"' | sudo tee /etc/deck.conf >/dev/null; sudo deck start; sync"
front 7; sees stick 120

step "It stops, and starts again, from another computer"
pi 'sudo deck stop'; front 1; sleep 3; login
has said.txt 'The deck was closed'
# Older words can still stand higher up on that screen.
pi 'sudo cat /run/issue.d/deck.issue' >said.txt; hasnt said.txt 'KEEPS STOPPING'
pi 'sudo deck stop; sudo deck start'; front 7; sees stick 120

step "It crashes once"
pi 'sudo pkill -ABRT deck-screen'
until_true 60 "it is back" '[ "$(systemctl is-active deck)" = active ] && [ "$(systemctl show deck -p NRestarts --value)" = 1 ]'
sees stick 120
check; has said.txt 'started again. Times: 1'
pi 'sudo deck off' >said.txt; has said.txt "From now on the deck doesn't start by itself"
cut_power
mdir -b -i memory-card.img :: >said.txt; has said.txt deck-off
mdel -i memory-card.img ::deck-off

step "3. A folder 'deck-off' on the memory card, made on another computer, as the README says"
mmd -i memory-card.img ::deck-off
switch_on off "$linux" "${usb_card[@]}" "${usb_stick[@]}"
until_true 120 "Linux has started" 'systemctl is-active multi-user.target'
front 1; login; cat said.txt; picture_of shots/off.png
has said.txt 'This is the DJ player. Log in and type: deck'
has said.txt 'login:'
pi 'systemctl is-active deck' >said.txt || true
has said.txt inactive
check; has said.txt "there is a file 'deck-off' on the memory card"
pi 'sudo deck on && sudo deck start'
front 7; sees stick 120
cut_power
mdir -b -i memory-card.img :: >said.txt
hasnt said.txt off

step "4. Switch it on without a screen, a sound card or a stick"
switch_on nothing "$linux video=Virtual-1:d"
until_true 120 "the deck looks for a screen" "sudo deck log | grep -q 'No screen: '"
check
has said.txt 'STOP  No screen is connected'
has said.txt 'STOP  No sound card is plugged in'
has said.txt 'LOOK  No USB stick is in'
sleep 10; log
[ "$(grep -c 'No screen: ' log.txt)" = 1 ] && right "it says so once" || { wrong "it says it more than once, or never:"; cat log.txt; }
pi 'systemctl show deck -p NRestarts' >said.txt; has said.txt 'NRestarts=0'
echo "The screen:"; screen detect; sees nothing 120
plug_card='device_add usb-audio,id=card,bus=usb.0,audiodev=ear'
plug_stick='device_add usb-storage,id=stick,bus=usb.0,drive=stick'
echo "The sound card:"; qemu "$plug_card"; sees no-stick 60
echo "The stick:"; qemu "$plug_stick"; sees stick 60
echo "Without the stick:"; qemu 'device_del stick'; sees pulled 60
echo "Without the sound card:"; qemu 'device_del card'; sees pulled-silent 60
echo "The sound card again:"; qemu "$plug_card"; sees pulled 60
echo "The stick again:"; qemu "$plug_stick"; sees stick 60
check; has said.txt 'Nothing to repair'
step "Pull the cable of the screen, and plug it in again"
screen off; sleep 5
check; has said.txt 'OK    The deck runs'; has said.txt 'STOP  No screen is connected'
# Another picture than before, so that an old one doesn't count.
screen detect; sleep 2; key b; sees list 60
cut_power

step "5. Linux has no graphics card yet"
switch_on dark "$linux modprobe.blacklist=virtio_gpu" "${usb_card[@]}" "${usb_stick[@]}"
until_true 120 "the deck looks for a graphics card" "sudo deck log | grep -q '/dev/dri has no card'"
check; has said.txt 'STOP  Linux has no graphics card ready'
key ctrl-c
until_true 30 "Ctrl-C also ends it while it waits" '[ "$(systemctl is-active deck)" = inactive ]'
pi 'sudo deck start && sudo modprobe virtio_gpu'
sees stick 120

step "Take the deck off again"
pi 'sudo deck remove' | tee said.txt
has said.txt 'The deck is off this computer'
front 1
files | diff before.txt - && right "each file and folder is as before" || wrong "something is left, or missing"
# As long as a stick is in, Linux remembers the name of the service that it had, as "not-found".
pi 'systemctl list-units --all --no-legend "deck*" | grep -v not-found; ls -d /run/media/deck-player /run/deck-sticks /run/issue.d/deck.issue; pgrep deck-screen' >said.txt 2>/dev/null || true
[ ! -s said.txt ] && right "nothing of it runs" || { wrong "this is left:"; cat said.txt; }
cut_power

step "What the USB sound card got"
python3 - <<'END' || wrong "the tone wasn't heard"
import array, sys
missing = False
for when, file in ("Before it was pulled out", "heard-before.wav"), ("After it was plugged in again", "heard-all.wav"):
    # 44 bytes about the file, then the left and the right side, 48000 times a second. The length in front is only right in a
    # recording that ended.
    sound = open(file, "rb").read()[44:]
    left = array.array("h", sound[:len(sound) // 4 * 4])[::2]
    # In pieces of 0.1 s: silent, the tone of 1000 Hz, or something else. A slow computer leaves holes in it.
    silent = tone = other = 0
    for start in range(0, len(left) - 4800, 4800):
        piece = left[start:start + 4800]
        if max(piece) < 100:
            silent += 1
            continue
        up = sum(1 for a, b in zip(piece, piece[1:]) if a < 0 <= b)
        tone, other = tone + (98 <= up <= 102), other + (not 98 <= up <= 102)
    print(f"{when}, {len(left) / 48000:.1f} s: {silent / 10} s silent, {tone / 10} s of 1000 Hz, {other / 10} s with holes")
    missing |= tone < 10
sys.exit(missing)
END

echo
echo "$failed wrong."
[ $failed -eq 0 ]
