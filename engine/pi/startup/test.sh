#!/bin/sh
# Tests install.sh and deck with a pretend Raspberry Pi: a folder with the small files that Linux would show, and pretend
# commands. It changes nothing outside that folder. test-boot.sh starts a whole pretend computer.
here=$(cd "$(dirname "$0")" && pwd) || exit 2
box=$(mktemp -d) && [ -n "$box" ] || exit 2
trap 'rm -rf "${box:?}"' EXIT
failed=0 passed=0
pi=$box/root
mkdir -p "$box/bin" "$pi"

put() { mkdir -p "$(dirname "$box/$1")" && cat >"$box/$1"; }
pretend() { put "bin/$1" && chmod +x "$box/bin/$1"; }
fail() { failed=$((failed + 1)); printf 'FAILED %s: %s\n%s\n\n' "$name" "$1" "$said"; }
pass() { passed=$((passed + 1)); }
has() { case $said in *"$1"*) pass ;; *) fail "without '$1'" ;; esac; }
hasnt() { case $said in *"$1"*) fail "with '$1'" ;; *) pass ;; esac; }
is() { if [ "$said" = "$1" ]; then pass; else fail "isn't '$1'"; fi; }
# run WANTED_CODE COMMAND... Leaves what it said in $said.
run() {
  wanted=$1
  shift
  said=$("$@" 2>&1)
  code=$?
  if [ $code -eq "$wanted" ]; then pass; else fail "'$*' ends with $code instead of $wanted"; fi
}
deck() { run "$1" sh "$here/deck" "$2" ${3+"$3"}; }
# Every file and folder with its rights and what is in it.
tree() { (cd "$1" && find . -printf '%P %M %l\n' | sort && find . -type f -exec sha256sum {} + | sort); }

# ---- pretend commands. What they were asked is in the file `asked`

cat >"$box/say" <<'END'
echo "${0##*/} $*" >>"$BOX/asked"
END
for tool in chvt agetty udevadm sync; do printf '#!/bin/sh\n. "$BOX/say"\n' | pretend $tool; done
pretend systemctl <<'END'
#!/bin/sh
. "$BOX/say"
case "$*" in
  *--property=ActiveState*) cat "$BOX/state" ;;
  *--property=NRestarts*) cat "$BOX/again" ;;
esac
END
pretend journalctl <<'END'
#!/bin/sh
case "$*" in *deck-screen*) cat "$BOX/said" ;; *) echo "deck.service: Failed to determine user credentials" ;; esac
END
pretend findmnt <<'END'
#!/bin/sh
for disk; do :; done
case "$*" in *--fstab*) list=fstab ;; *) list=mounted ;; esac
grep -qx "$disk" "$BOX/$list"
END
pretend blkid <<'END'
#!/bin/sh
for disk; do :; done
case "$*" in *TYPE*) cat "$disk.type" ;; *LABEL*) cat "$disk.label" ;; esac 2>/dev/null
END
pretend mount <<'END'
#!/bin/sh
. "$BOX/say"
[ ! -e "$BOX/damaged" ] || { echo "wrong fs type, bad superblock" >&2; exit 32; }
END
# What was on the stick is out of sight again.
pretend umount <<'END'
#!/bin/sh
. "$BOX/say"
for folder; do :; done
[ ! -d "$folder/DECKS" ] || rmdir "$folder/DECKS"
END
printf '#!/bin/sh\n[ "$1" = get_throttled ] && echo throttled=0x0\n' | pretend vcgencmd
printf '#!/bin/sh\n[ "$1" = -r ] && echo 6.12.47+rpt-rpi-2712 || echo aarch64\n' | pretend uname
printf '#!/bin/sh\n[ "$1" = LONG_BIT ] && echo 64 || echo 16384\n' | pretend getconf
printf '#!/bin/sh\necho "the program"\n' | pretend deck-screen
export BOX="$box" PATH="$box/bin:$PATH"

# ---- a Pi 5 on which all is well

new_pi() {
  rm -rf "${pi:?}/sys" "${pi:?}/proc" "${pi:?}/dev" "${pi:?}/run"
  rm -f "$box/damaged"
  : >"$box/asked"; : >"$box/mounted"; : >"$box/fstab"; echo "deck-screen: I don't know --tern. See --help." >"$box/said"; echo active >"$box/state"; echo 0 >"$box/again"
  mkdir -p "$pi/run/media" "$pi/boot/firmware" "$pi/dev"
  rm -f "$pi"/boot/firmware/deck-off*
  printf 'Raspberry Pi 5 Model B Rev 1.0\0' | put root/proc/device-tree/model
  printf '\000\000\023\210' | put root/proc/device-tree/chosen/power/max_current # 5000
  echo 'PRETTY_NAME="Debian GNU/Linux 13 (trixie)"' | put root/etc/os-release
  echo 45000 | put root/sys/class/thermal/thermal_zone0/temp
  echo performance | put root/sys/devices/system/cpu/cpu0/cpufreq/scaling_governor
  put root/proc/asound/cards <<'END'
 0 [vc4hdmi0       ]: vc4-hdmi - vc4-hdmi-0
                      vc4-hdmi-0
 1 [Device         ]: USB-Audio - USB Audio - Device
                      C-Media Electronics Inc. USB Audio Device at usb-xhci-hcd.0-1, full speed
END
  for card in 0 1; do echo closed | put root/proc/asound/card$card/pcm0p/sub0/status; done
  echo 0d8c:0014 | put root/proc/asound/card1/usbid
  echo connected | put root/sys/class/drm/card1-HDMI-A-1/status
  echo disconnected | put root/sys/class/drm/card1-HDMI-A-2/status
  printf '1280x720\n1920x1080\n' | put root/sys/class/drm/card1-HDMI-A-1/modes
  stick sda1 vfat MUSIC
  deck 0 stick-in sda1
  mkdir -p "$pi/run/media/deck-player/MUSIC/DECKS"
}
stick() { : >"$pi/dev/$1"; printf '%s\n' "$2" >"$pi/dev/$1.type"; printf '%s\n' "$3" >"$pi/dev/$1.label"; }
install() { run "$1" sh "$here/install.sh" --program "$box/bin/deck-screen" --into "$2"; }

# ---- install and remove

name="install"
# As on Raspberry Pi OS: these folders are there already, and something of somebody else is in them.
for folder in opt usr/local/bin etc/systemd/system/multi-user.target.wants etc/udev/rules.d; do mkdir -p "$pi/$folder"; done
echo theirs | put root/etc/systemd/system/theirs.service
tree "$pi" >"$box/before"
install 0 "$pi"
has "The deck is in $pi"
said=$(cat "$pi/opt/deck/files"); hasnt 'folder /etc/systemd'; hasnt 'folder /opt
'; has 'folder /etc/issue.d'; hasnt theirs
said=$(readlink "$pi/etc/systemd/system/multi-user.target.wants/deck.service"); is /etc/systemd/system/deck.service
said=$(find "$pi" -name '*.new'); is ''
tree "$pi" >"$box/once"
install 0 "$pi"; said=$(tree "$pi" | diff "$box/once" -); is ''

name="the same files each time"
mkdir "$box/one" "$box/two"
install 0 "$box/one"; (umask 077; sh "$here/install.sh" --program "$box/bin/deck-screen" --into "$box/two/" >/dev/null)
said=$(tree "$box/one" | sed 1d >"$box/one.txt"; tree "$box/two" | sed 1d | diff "$box/one.txt" -); is ''
name="nothing is left of it in an empty folder"
DECK_PI_ROOT=$box/one; export DECK_PI_ROOT
deck 0 remove; said=$(find "$box/one" -mindepth 1); is ''
export DECK_PI_ROOT="$pi"

name="a newer version keeps the options"
echo 'DECK_OPTIONS="--turn 270"' | put root/etc/deck.conf
echo '# newer' >>"$box/bin/deck-screen"
install 0 "$pi"
said=$(cat "$pi/etc/deck.conf"); is 'DECK_OPTIONS="--turn 270"'
said=$(tail -n 1 "$pi/opt/deck/deck-screen"); is '# newer'

name="remove"
echo 'file /etc/passwd
file /opt/deck/../../etc/passwd
folder /home' >>"$pi/opt/deck/files"
echo root | put root/etc/passwd
mkdir -p "$pi/home" "$pi/boot/firmware"; : >"$pi/boot/firmware/deck-off"
deck 0 remove
has "This isn't ours, so it stays: /etc/passwd"
has "This isn't ours, so it stays: /opt/deck/../../etc/passwd"
said=$(cat "$pi/etc/passwd"); is root
rm "$pi/etc/passwd"; rmdir "$pi/home" "$pi/boot/firmware" "$pi/boot"
said=$(tree "$pi" | diff "$box/before" -); is ''
deck 2 remove; has "I don't know what belongs to the deck"

name="an installation that broke off"
for last in startup/deck pi.sh deck-screen deck.conf 90-deck.rules deck.service deck-stick@.service; do
  printf '#!/bin/sh\ncase "$3" in *%s) exit 1 ;; esac\nexec /usr/bin/install "$@"\n' "$last" | pretend install
  install 2 "$pi"; has "can't be written"
  [ ! -L "$pi/etc/systemd/system/multi-user.target.wants/deck.service" ] || fail "it would start"
  deck 0 remove; said=$(tree "$pi" | diff "$box/before" -); is ''
done
rm "$box/bin/install"

echo 'half a program' | put root/opt/deck/deck-screen.new
mkdir -p "$pi/opt/deck"; printf 'folder /opt/deck\nfile /opt/deck/files\nfile /opt/deck/deck-screen\n' >"$pi/opt/deck/files"
deck 0 remove; said=$(tree "$pi" | diff "$box/before" -); is ''

name="another program with the same name"
for theirs in usr/local/bin/deck etc/deck.conf etc/systemd/system/deck.service opt/deck/something; do
  echo theirs | put "root/$theirs"
  tree "$pi" >"$box/theirs"
  install 2 "$pi"; has "is there already and isn't ours, so nothing was changed"
  said=$(tree "$pi" | diff "$box/theirs" -); is ''
  rm "$pi/$theirs"
done
rmdir "$pi/opt/deck"

name="an installation that broke off at its first step"
for left in nothing empty half; do
  mkdir -p "$pi/opt/deck"
  [ $left = nothing ] || : >"$pi/opt/deck/files"
  [ $left != half ] || echo 'folder /op' >"$pi/opt/deck/files.new"
  deck 2 remove; has "First: install.sh"
  install 0 "$pi"; deck 0 remove; said=$(tree "$pi" | diff "$box/before" -); is ''
done

name="wrong use of install.sh"
run 2 sh "$here/install.sh" --program "$box/nothing"; has 'First: engine/pi/pi.sh build screen'
install 2 "$box/nowhere"; has "this folder isn't there"
run 2 sh "$here/install.sh" --into; has '--into needs a value'
run 2 sh "$here/install.sh" --into ''; has '--into needs a value'
run 2 sh "$here/install.sh" --fast; has "I don't know --fast"
run 0 sh "$here/install.sh" --help; has 'sudo engine/pi/startup/install.sh'; hasnt 'export'
# This computer is no Raspberry Pi, so the real / must stay as it is, however it is written. As root it isn't tried.
if [ "$(id -u)" != 0 ] && ! grep -qs 'Raspberry Pi' /proc/device-tree/model; then
  for into in / // /. /usr/..; do install 2 "$into"; has "this isn't a Raspberry Pi, so nothing was changed"; done
  run 2 sh "$here/install.sh" --not-a-pi --program "$box/bin/deck-screen"; has 'write sudo in front of it'
fi

# ---- deck check, with each part missing

install 0 "$pi"
rm "$pi/etc/deck.conf"
name="all is there"
new_pi
deck 0 check
has 'OK    The deck runs'
has 'OK    A screen is connected: HDMI-A-1, 1280x720'
has "OK    The stick 'MUSIC' has a library"
has 'OK    Raspberry Pi 5 Model B Rev 1.0'
has 'OK    A sound card for the deck: USB Audio - Device'
has 'OK    Enough power, and never too hot'
has 'Nothing to repair, and 0 to know about (LOOK).'

name="no screen"
echo disconnected | put root/sys/class/drm/card1-HDMI-A-1/status
deck 1 check; has 'STOP  No screen is connected'; has '1 to repair first'
rm -r "${pi:?}/sys/class/drm"
deck 1 check; has 'STOP  Linux has no graphics card ready'

name="no sound card"
new_pi
echo ' 0 [vc4hdmi0       ]: vc4-hdmi - vc4-hdmi-0' | put root/proc/asound/cards
rm -r "${pi:?}/proc/asound/card1"
deck 1 check; has 'STOP  No sound card is plugged in'; hasnt 'vc4'
rm -r "${pi:?}/proc/asound"
deck 1 check; has 'STOP  No sound card is plugged in'

name="the sound card is in use"
new_pi
printf 'state: RUNNING\nowner_pid   : 812\n' | put root/proc/asound/card1/pcm0p/sub0/status
# Linux names the thread that has the card. Its program is number 800.
echo sound | put root/proc/812/comm; printf 'Name:\tsound\nTgid:\t800\nPid:\t812\n' | put root/proc/812/status
echo deck-screen | put root/proc/800/comm
deck 0 check; hasnt 'Another program'
echo aplay | put root/proc/800/comm
deck 0 check; has 'LOOK  Another program uses a sound card: aplay (process 800'

name="no stick"
new_pi
deck 0 stick-out sda1
deck 0 check; has "LOOK  No USB stick is in, or Linux can't read it"

name="somebody switched it off with the command of Linux"
new_pi
mv "$pi/etc/systemd/system/multi-user.target.wants/deck.service" "$box/link"
deck 0 check; has "LOOK  The deck doesn't start by itself. To change that:"
deck 0 on; said=$(cat "$box/asked"); has 'systemctl -q enable deck.service'
mv "$box/link" "$pi/etc/systemd/system/multi-user.target.wants/deck.service"

name="how the deck is"
new_pi
echo 3 >"$box/again"; deck 0 check; has 'it stopped by itself and was started again. Times: 3'
echo failed >"$box/state"; deck 1 check
has 'STOP  The deck stopped by itself again and again'; has "I don't know --tern"
: >"$box/said"; deck 1 check; has '        deck.service: Failed to determine user credentials'
echo inactive >"$box/state"; deck 0 check; has 'LOOK  The deck is closed'
: >"$pi/boot/firmware/deck-off.txt"; deck 0 check; has "there is a file 'deck-off' on the memory card"; hasnt 'The deck is closed'

# ---- what stands on the screen

name="the deck gave up"
new_pi
words=$pi/run/issue.d/deck.issue
echo failed >"$box/state"
printf '%s\n' 'BAD\u\e[31m' >"$pi/dev/sda1.label"; deck 0 stick-out sda1; deck 0 stick-in sda1
: >"$box/asked"
deck 0 ended
said=$(cat "$words"); has 'THE DECK KEEPS STOPPING'; has "I don't know --tern"; has "BADue[31m"; hasnt '\'; has '45 °C'
said=$(cat "$box/asked"); has 'chvt 1'; has 'agetty --reload'
name="the deck was closed"
echo inactive >"$box/state"
deck 0 ended; said=$(cat "$words"); has 'The deck was closed. To open it again'; hasnt 'KEEPS STOPPING'
name="the deck opens"
deck 0 begins; said=$(cat "$box/asked"); has 'chvt 7'; [ ! -e "$words" ] || fail "the old words still stand there"

# ---- sticks

name="a stick"
new_pi
said=$(cat "$box/asked")
has "mount -t vfat -o ro,nosuid,nodev,noexec,utf8 $pi/dev/sda1 $pi/run/media/deck-player/MUSIC"
stick sdb1 exfat MUSIC; deck 0 stick-in sdb1
said=$(cat "$box/asked"); has "mount -t exfat -o ro,nosuid,nodev,noexec $pi/dev/sdb1 $pi/run/media/deck-player/MUSIC 2"
deck 0 check; has "LOOK  The stick 'MUSIC 2' has no library"
deck 0 stick-out sda1; deck 0 stick-out sdb1
said=$(cat "$box/asked"); has "umount -l $pi/run/media/deck-player/MUSIC 2"
said=$(find "$pi/run/media/deck-player" "$pi/run/deck-sticks" -mindepth 1 ! -name .lock); is ''
deck 0 stick-out sda1

# called LABEL FOLDER
called() {
  stick sdc1 vfat "$1"
  deck 0 stick-in sdc1
  said=$(find "$pi/run" -mindepth 3 -type d | sort); is "$pi/run/media/deck-player/$2"
  deck 0 stick-out sdc1
}
name="two sticks with one name at the same moment"
new_pi; deck 0 stick-out sda1
for number in 1 2 3 4 5 6; do stick "sdf$number" vfat SAME; done
for number in 1 2 3 4 5 6; do sh "$here/deck" stick-in "sdf$number" >/dev/null & done; wait
said=$(cat "$pi"/run/deck-sticks/* | sort -u | wc -l); is 6
said=$(find "$pi/run/media/deck-player" -mindepth 1 | wc -l); is 6
for number in 1 2 3 4 5 6; do deck 0 stick-out "sdf$number"; done
said=$(find "$pi/run/media/deck-player" "$pi/run/deck-sticks" -mindepth 1 ! -name .lock); is ''

name="names of sticks"
called '' 'USB stick'
called ' ' 'USB stick'
called . 'USB stick'
called .. 'USB stick'
called '../../../etc' 'etc'
called '/' 'USB stick'
called ' ..hidden ' 'hidden'
called '-rf *' '-rf *'
called '$(reboot)' '$(reboot)'
called 'DECKS' 'DECKS stick'
called 'decks' 'decks stick'
called 'Été à la mer' 'Été à la mer'
called "$(printf 'one\ntwo')" one
called "$(printf 'bad\377byte')" badbyte
called "$(printf '%080d' 0)" "$(printf '%060d' 0)"

name="sticks that can't be used"
stick sdd1 ntfs WINDOWS; deck 0 stick-in sdd1; has 'reads FAT32 and exFAT'
deck 0 check; has "LOOK  The stick 'WINDOWS' can't be used: it is 'ntfs'"
deck 0 stick-out sdd1
stick sdd1 '' ''; deck 0 stick-in sdd1; deck 0 check; has "The stick 'USB stick' can't be used: it is 'empty'"
deck 0 stick-out sdd1
: >"$box/damaged"; stick sdd1 vfat BROKEN; deck 0 stick-in sdd1; has 'bad superblock'
deck 0 check; has "LOOK  The stick 'BROKEN' can't be used: it can't be read. It may be damaged"
deck 0 stick-out sdd1; rm "$box/damaged"
said=$(find "$pi/run/media/deck-player" "$pi/run/deck-sticks" -mindepth 1 ! -name .lock); is ''

name="disks that aren't ours"
: >"$box/asked"
echo "$pi/dev/sde1" >"$box/mounted"; stick sde1 vfat SYSTEM; deck 0 stick-in sde1
: >"$box/mounted"; echo "$pi/dev/sde1" >"$box/fstab"; deck 0 stick-in sde1
said=$(cat "$box/asked"); hasnt mount
for disk in '' ../sda1 'sda1 x' sda1/x SDA; do deck 2 stick-in "$disk"; has "isn't the name of a disk"; done
deck 2 stick-out ../../boot; has "isn't the name of a disk"

# ---- off and on

name="off and on"
new_pi
deck 0 off; [ -e "$pi/boot/firmware/deck-off" ] || fail "no file on the memory card"
deck 2 start; has 'First: sudo deck on'
mv "$pi/boot/firmware/deck-off" "$pi/boot/firmware/deck-off.txt"
: >"$box/asked"; deck 0 on; said=$(ls "$pi/boot/firmware"); is ''
said=$(cat "$box/asked"); has sync
deck 0 start; said=$(cat "$box/asked"); has 'systemctl start deck.service'
deck 0 stop; said=$(cat "$box/asked"); has 'systemctl stop deck.service'
for name in DECK-OFF Deck-Off.rtf; do : >"$pi/boot/firmware/$name"; deck 2 start; deck 0 on; done
name="a folder in place of the file"
mkdir "$pi/boot/firmware/deck-off"; : >"$pi/boot/firmware/deck-off/.DS_Store"; deck 2 start; deck 0 on; deck 0 start
mkdir "$pi/boot/firmware/deck-off"; : >"$pi/boot/firmware/deck-off/letter.txt"
deck 1 on; has "deck-off can't be taken away"; hasnt 'starts by itself'; [ -e "$pi/boot/firmware/deck-off/letter.txt" ] || fail "it deleted a letter"
rm -r "$pi/boot/firmware/deck-off"
rmdir "$pi/boot/firmware"; deck 2 off; has 'sudo systemctl disable deck'
deck 0 ''; has 'sudo deck remove'; hasnt 'export'
deck 2 dance; has "I don't know 'dance'"
if [ "$(id -u)" != 0 ]; then DECK_PI_ROOT= deck 2 off; has 'write sudo in front of it: sudo deck off'; fi

# ---- the files of systemd and udev

name="the units"
if command -v systemd-analyze >/dev/null; then
  units=$box/one
  install 0 "$units"
  mkdir -p "$units/usr/lib/systemd"; cp -r /usr/lib/systemd/system "$units/usr/lib/systemd/"
  said=$(systemd-analyze verify --man=no --root="$units" deck.service deck-ended.service deck-stick@sda1.service 2>&1 |
    grep deck)
  is ''
else
  echo "Not tested here: the units, because systemd-analyze is missing."
fi
name="the rule for sticks"
rm "$box/bin/udevadm"
if udevadm verify --help >/dev/null 2>&1; then
  run 0 udevadm verify --no-summary "$here/files/90-deck.rules"
else
  echo "Not tested here: the rule for sticks, because 'udevadm verify' is missing."
fi

echo "$passed checks passed, $failed failed."
[ $failed -eq 0 ]
