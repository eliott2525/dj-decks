#!/bin/sh
# Lets a Raspberry Pi open the deck by itself when it is switched on:
#   sudo engine/pi/startup/install.sh             on this Pi, with the program that `engine/pi/pi.sh build screen` made
#   engine/pi/startup/install.sh --into FOLDER    into a folder in place of a Pi. It changes nothing outside that folder
#
# Options:
# --program FILE   another deck-screen
# --not-a-pi       also on a computer that isn't a Raspberry Pi. Only for a pretend computer that nobody needs
#
# It changes no setting of the system and starts nothing: the deck comes when the Pi is switched on again. Once more on the
# same Pi puts in a newer version, and leaves /etc/deck.conf as it is. `sudo deck remove` takes all of it out again.
export LC_ALL=C
here=$(cd "$(dirname "$0")" && pwd) || exit 2
stop() { echo "install.sh: $1" >&2; exit 2; }

into=/ program=$here/../../target/pi/deck-screen any=
while [ $# -gt 0 ]; do
  case $1 in
    --into | --program) [ $# -gt 1 ] && [ -n "$2" ] || stop "$1 needs a value." ;;
  esac
  case $1 in
    --into) into=$2; shift ;;
    --program) program=$2; shift ;;
    --not-a-pi) any=yes ;;
    -h | --help) sed -n '2,/^export/{s/^# \{0,1\}//;/^export/d;p;}' "$0"; exit ;;
    *) stop "I don't know $1. See install.sh --help." ;;
  esac
  shift
done
[ -f "$program" ] && [ -x "$program" ] || stop "there is no program at $program. First: engine/pi/pi.sh build screen"
into=$(cd "$into" 2>/dev/null && pwd -P) || stop "this folder isn't there: $into"
root=${into%/}

if [ -z "$root" ]; then
  case $(tr -d '\0' 2>/dev/null </proc/device-tree/model) in
    *"Raspberry Pi"*) ;;
    *) [ -n "$any" ] || stop "this isn't a Raspberry Pi, so nothing was changed. '--into FOLDER' writes into a folder." ;;
  esac
  [ "$(id -u)" = 0 ] || stop "write sudo in front of it."
  missing=
  for tool in chvt:kbd agetty:util-linux blkid:util-linux findmnt:util-linux iconv:libc-bin udevadm:udev systemctl:systemd; do
    command -v "${tool%:*}" >/dev/null || missing="$missing ${tool#*:}"
  done
  [ -z "$missing" ] || stop "this is missing: sudo apt install$missing"
  # It says no word when it can't run here: made for another processor, or a library is missing.
  "$program" --help >/dev/null || stop "$program can't run on this computer."
fi

umask 022
# Every file and folder is written down in this list the moment it is there, so that `deck remove` also works after an
# installation that broke off. A folder that was there already is not on it, and stays when the deck goes.
list=$root/opt/deck/files
is_noted() { grep -qx "$1" "$list" 2>/dev/null; }
note() { is_noted "$1" || echo "$1" >>"$list" || stop "$list can't be written."; }
folder() {
  [ ! -d "$root$1" ] || return 0
  mkdir "$root$1" || exit 2
  note "folder $1"
}
# put MODE FROM TO. A new file takes the place of the old one in one step, also when the old one is running.
put() {
  note "file $3"
  install -m "$1" "$2" "$root$3.new" && mv -f "$root$3.new" "$root$3" || stop "$root$3 can't be written."
}
link() {
  note "file $2"
  ln -sfn "$1" "$root$2" || stop "$root$2 can't be written."
}

units="deck.service deck-ended.service deck-stick@.service"
wanted=/etc/systemd/system/multi-user.target.wants/deck.service
# Another program can have a command or a service with this name. It stays as it is.
for one in /opt/deck /usr/local/bin/deck /etc/deck.conf /etc/issue.d/deck.issue /etc/udev/rules.d/90-deck.rules \
  $(printf '/etc/systemd/system/%s ' $units) $wanted; do
  [ ! -e "$root$one" ] && [ ! -L "$root$one" ] || is_noted "file $one" || is_noted "folder $one" ||
    stop "$root$one is there already and isn't ours, so nothing was changed."
done

opt=
[ -d "$root/opt" ] || opt=ours
mkdir -p "$root/opt/deck" || exit 2
[ -z "$opt" ] || note "folder /opt"
note "folder /opt/deck"
put 755 "$here/deck" /opt/deck/deck
note "file /opt/deck/files"
for one in /usr /usr/local /usr/local/bin /etc /etc/issue.d /etc/systemd /etc/systemd/system \
  /etc/systemd/system/multi-user.target.wants /etc/udev /etc/udev/rules.d; do
  folder $one
done
link /opt/deck/deck /usr/local/bin/deck
put 755 "$here/../pi.sh" /opt/deck/pi.sh
put 755 "$program" /opt/deck/deck-screen
[ -e "$root/etc/deck.conf" ] || put 644 "$here/files/deck.conf" /etc/deck.conf
put 644 "$here/files/deck.issue" /etc/issue.d/deck.issue
put 644 "$here/files/90-deck.rules" /etc/udev/rules.d/90-deck.rules
for unit in $units; do put 644 "$here/files/$unit" /etc/systemd/system/$unit; done
# The last step: from here on it starts by itself.
link /etc/systemd/system/deck.service $wanted
# The power of a player can be cut at any moment.
sync

if [ -z "$root" ]; then
  systemctl daemon-reload && udevadm control --reload || stop "Linux didn't take the new files. Restart it."
  now="sudo deck start"
  ! systemctl -q is-active deck.service || now="sudo deck stop; sudo deck start"
  echo "The deck opens by itself when this computer is switched on again. To open it now: $now"
else
  echo "The deck is in $root"
fi
