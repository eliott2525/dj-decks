#!/bin/sh
# Prepares, plays and checks deck-play on a Raspberry Pi 5. It never uses sudo:
#   engine/pi/pi.sh check               looks at this computer, changes nothing, and says what to do first
#   engine/pi/pi.sh build               builds deck-play for real sound cards, with its own copy of Rust
#   engine/pi/pi.sh build screen        builds deck-screen, the deck with its screen. startup/install.sh lets it start by itself
#   engine/pi/pi.sh cards               lists the sound cards, and what to write after --card
#   engine/pi/pi.sh run --card NAME     plays for 10 seconds and keeps a record, also when it fails
#   engine/pi/pi.sh compare ...         compares two versions of the engine: before-after.sh, with that Rust
#   engine/pi/pi.sh cargo ...           any other command of cargo in engine/, with that Rust
#   engine/pi/pi.sh health              the part of `check` for a player that is ready. `deck check` shows it
#
# Options of run:
# --card NAME     the sound card. `cards` says what to write
# --minutes N     play this long, or --seconds N (default: 10 seconds)
# --track FILE    a music file (default: a track that the tool makes up)
# --script NAME   what it presses meanwhile (default: everything)
# --block N       frames per block (default 256)
# --rate N        frames per second (default 48000)
# --busy N        threads that keep the processor busy meanwhile (default 0)
# --to clock      without a sound card, on the clock of the computer. `nowhere`: as fast as it can
#
# Everything it makes is in engine/target. Without that folder, nothing is left of it.
export LC_ALL=C
here=$(cd "$(dirname "$0")/.." && pwd) || exit 2
own=$here/target/pi
# A copy, because `compare` and `cargo` can put another deck-play where cargo builds it.
player=$own/deck-play
# Only for the tests: a folder that looks like the / of a Raspberry Pi.
root=${DECK_PI_ROOT-}
stop() { echo "$1" >&2; exit 2; }
# The first line of a small file of Linux, or nothing.
first() { [ -r "$1" ] && tr -d '\0' <"$1" 2>/dev/null | head -n 1; }

# ---- check

good() { echo "OK    $1"; }
look() { echo "LOOK  $1"; looks=$((looks + 1)); }
bad() { echo "STOP  $1"; stops=$((stops + 1)); }
# `echo` would turn the \n of a command into a new line.
hint() { printf '        %s\n' "$1"; }

check() {
  looks=0 stops=0 pi=
  check_computer
  check_room
  check_power
  check_clock
  check_priority
  check_sound
  check_tools
  echo
  if [ $stops -gt 0 ]; then
    echo "$stops to repair first (STOP), and $looks to know about (LOOK)."
    return 1
  fi
  echo "Ready. $looks to know about (LOOK)."
}

# What can be wrong with a player that nobody builds anything on. The rights of its deck are in deck.service.
health() {
  looks=0 stops=0 pi=
  check_computer
  check_power
  check_clock
  # The deck takes a USB card first too.
  card=$(cards_for_deck | grep '^USB') || card=$(cards_for_deck)
  card=$(echo "$card" | head -n 1 | cut -f 5)
  if [ -n "$card" ]; then good "A sound card for the deck: $card"; else
    bad "No sound card is plugged in, so nobody hears the deck. The sound comes by itself when one is there"
  fi
  who_plays deck-screen
}

check_computer() {
  model=$(first "$root/proc/device-tree/model")
  case $model in
    "Raspberry Pi 5 "*) pi=yes; good "$model" ;;
    *Raspberry*) pi=yes; look "This is a $model. The player is planned with a Raspberry Pi 5" ;;
    *) look "This isn't a Raspberry Pi, so its times say nothing about the player" ;;
  esac
  system=$(sed -n 's/^PRETTY_NAME="\{0,1\}\([^"]*\).*/\1/p' "$root/etc/os-release" 2>/dev/null)
  about="${system:-An unknown system}, Linux $(uname -r), memory in pages of $(($(getconf PAGESIZE) / 1024)) KB"
  # A 32-bit system can run on a 64-bit kernel, and then only its programs say so.
  if [ "$(getconf LONG_BIT)" = 64 ]; then
    good "$about, 64-bit"
  else
    bad "$about, but only 32-bit. Install the 64-bit version of Raspberry Pi OS"
  fi
}

check_room() {
  memory=$(awk '/^MemTotal:/ {total = $2} /^MemAvailable:/ {free = $2} END {printf "%.1f %.1f %d", total / 1e6, free / 1e6, free / 1e3}' \
    "$root/proc/meminfo" 2>/dev/null)
  all=${memory%% *} free=${memory#* }
  if [ "${free#* }" -ge 1500 ]; then
    good "${free% *} GB of ${all} GB of memory are free"
  else
    look "Only ${free% *} GB of ${all} GB of memory are free. Building needs about 1.5"
  fi
  disk=$(df -Pk "$here" | awk 'NR == 2 {printf "%d", $4 / 1e6}')
  if [ "${disk:-0}" -ge 2 ]; then
    good "$disk GB are free where the project is"
  else
    bad "Only ${disk:-0} GB are free where the project is. Building needs 2"
  fi
}

# has BITS BIT
has() { [ $(($1 & $2)) -ne 0 ]; }

check_power() {
  heat=$(first "$root/sys/class/thermal/thermal_zone0/temp")
  if [ -n "$heat" ]; then
    heat=$((heat / 1000))
    if [ $heat -lt 70 ]; then good "The processor is at $heat °C"; else
      look "The processor is at $heat °C already. From 80 °C on it slows down. Does the cooler touch it, and does the fan turn?"
    fi
  fi
  [ -n "$pi" ] || return 0
  bits=$(vcgencmd get_throttled 2>/dev/null) && bits=${bits#throttled=}
  case $bits in
    0x*[!0-9a-fA-F]* | 0x) look "The Pi gave a strange answer about its power: $bits" ;;
    0x*)
      if has "$bits" 0x1; then
        bad "The Pi gets too little power right now ($bits). Use the 27 W power supply, straight into the Pi"
      elif has "$bits" 0x10000; then
        look "The Pi got too little power at some moment since it was switched on ($bits). Restart it and look again"
      fi
      if has "$bits" 0xe; then
        look "The Pi is slowing itself down right now ($bits). Let it cool"
      elif has "$bits" 0xe0000; then
        look "The Pi slowed itself down at some moment since it was switched on ($bits)"
      fi
      [ $((bits)) -ne 0 ] || good "Enough power, and never too hot since it was switched on"
      ;;
    *) look "The Pi doesn't say if it has enough power: 'vcgencmd get_throttled' doesn't work here" ;;
  esac
  # Four bytes, the biggest first.
  supply=$(od -An -tu1 "$root/proc/device-tree/chosen/power/max_current" 2>/dev/null |
    awk 'NF == 4 {print (($1 * 256 + $2) * 256 + $3) * 256 + $4}')
  if [ -n "$supply" ] && [ "$supply" -lt 5000 ]; then
    look "The power supply gives $supply mA. Below 5000, a Pi 5 leaves only 600 mA for everything on USB together"
  elif [ -n "$supply" ]; then
    good "The power supply gives $supply mA"
  fi
}

check_clock() {
  governor=$(first "$root/sys/devices/system/cpu/cpu0/cpufreq/scaling_governor")
  case $governor in
    performance) good "The clock of the processor is steady" ;;
    '') look "The system doesn't say if the clock of the processor can change" ;;
    *)
      look "The clock of the processor changes with the work ('$governor'). For a fair comparison, until the next restart:"
      hint "echo performance | sudo tee /sys/devices/system/cpu/cpu*/cpufreq/scaling_governor"
      ;;
  esac
}

check_priority() {
  priority=$(ulimit -r 2>/dev/null) memory=$(ulimit -l 2>/dev/null)
  [ "$priority" != unlimited ] || priority=99
  if [ "${priority:-0}" -ge 70 ] && [ "$memory" = unlimited ]; then
    good "The sound may go before all other work"
  else
    look "The sound can't go before other work yet. For the long test, once, and then log out and in again:"
    hint "printf '@audio - rtprio 95\\n@audio - memlock unlimited\\n' | sudo tee /etc/security/limits.d/99-deck.conf"
    hint "To undo it: sudo rm /etc/security/limits.d/99-deck.conf"
  fi
}

check_sound() {
  closed=
  for file in "$root"/dev/snd/controlC*; do
    [ ! -e "$file" ] || [ -w "$file" ] || closed=yes
  done
  if [ -n "$closed" ]; then
    bad "You may not use the sound cards. Join the group audio, and then log out and in again:"
    hint "sudo usermod -aG audio \$USER        To undo it: sudo gpasswd -d \$USER audio"
  fi
  found=$(cards_for_deck | grep -c .)
  case $found in
    0) look "No sound card for the deck. A Pi 5 has no headphone socket: plug in a USB sound card" ;;
    1) good "1 sound card for the deck. 'engine/pi/pi.sh cards' says how to use it" ;;
    *) good "$found sound cards for the deck. 'engine/pi/pi.sh cards' lists them" ;;
  esac
  who_plays
}

# Which program has a sound card now, except this one.
who_plays() {
  for file in "$root"/proc/asound/card*/pcm*p/sub*/status; do
    user=$(sed -n 's/^owner_pid *: *//p' "$file" 2>/dev/null)
    [ -n "$user" ] || continue
    # That can be one thread of a program, with a name of its own.
    whole=$(sed -n 's/^Tgid:[[:space:]]*//p' "$root/proc/$user/status" 2>/dev/null)
    user=${whole:-$user}
    program=$(first "$root/proc/$user/comm")
    [ "$program" != "${1-}" ] || continue
    look "Another program uses a sound card: $program (process $user, ${file#"$root"}). Close it first"
  done
}

check_tools() {
  missing=
  for tool in cc:build-essential pkg-config:pkg-config curl:curl; do
    command -v "${tool%:*}" >/dev/null || missing="$missing ${tool#*:}"
  done
  # Raspberry Pi OS has the library for sound cards, and not always the part to build with. `build` can do without it.
  [ -e "$root$(library)" ] || pkg-config --exists alsa 2>/dev/null || missing="$missing libasound2-dev"
  if [ -z "$missing" ]; then
    good "Everything is there to build"
  else
    bad "To build, this is missing:"
    hint "sudo apt install$missing"
  fi
  if ! command -v git >/dev/null; then
    look "There is no git, so 'compare' can't get the old engine, and reports don't know their version:"
    hint "sudo apt install git"
  fi
  if [ -z "$(journalctl -k -q -n 1 --no-pager 2>/dev/null)" ]; then
    look "You may not read what Linux says about USB and power, so records don't have it. Join the group adm, and then log out and in again:"
    hint "sudo usermod -aG adm \$USER        To undo it: sudo gpasswd -d \$USER adm"
  fi
  if [ -x "$player" ]; then good "deck-play is built"; else look "deck-play isn't built yet: engine/pi/pi.sh build"; fi
}

# ---- cards

# One line for each way to play on each card: KIND, NUMBER, ID, DEVICE and the name for people, with tabs between.
every_card() {
  [ -r "$root/proc/asound/cards" ] || return 0
  # " 2 [Device         ]: USB-Audio - USB Audio Device", and then a second line that we don't need.
  sed -n 's/^ *\([0-9][0-9]*\) \[\([^] ]*\) *\]: [^ ]* - \(.*\)$/\1 \2 \3/p' "$root/proc/asound/cards" |
    while read -r number id name; do
      card=$root/proc/asound/card$number
      for file in "$card"/pcm*p; do
        [ -d "$file" ] || continue
        device=${file##*/pcm}
        kind=other
        [ ! -e "$card/usbid" ] || kind=USB
        case $id$name in *[Hh][Dd][Mm][Ii]*) kind=HDMI ;; esac
        printf '%s\t%s\t%s\t%s\t%s\n' $kind "$number" "$id" "${device%p}" "$name"
      done
    done
}

cards_for_deck() { every_card | grep -v '^HDMI'; }

# What a USB card can play, from its own list: one line "FORMAT CHANNELS RATES" for each way, without what it records.
usb_ways() {
  awk '/^Playback:/ {on = 1} /^Capture:/ {on = 0} !on {next}
    # One line can have several formats.
    $1 == "Format:" {count = NF - 1; for (i = 1; i <= count; i++) format[i] = $(i + 1)} $1 == "Channels:" {channels = $2}
    $1 == "Rates:" {sub(/^ *Rates: */, ""); for (i = 1; i <= count; i++) print format[i], channels, $0}' "$1" 2>/dev/null
}

# Whether one of these ways, on the input, takes 48000 Hz in numbers that deck-play knows.
fits() {
  awk '$1 ~ /^(S16_LE|S32_LE|FLOAT_LE)$/ {
      $1 = $2 = ""
      if (/continuous/) {split($0, ends, "-"); if (ends[1] + 0 <= 48000 && ends[2] + 0 >= 48000) ok = 1}
      else if (/(^|[ ,])48000([ ,]|$)/) ok = 1
    } END {exit !ok}'
}

cards() {
  tab=$(printf '\t')
  if [ -z "$(every_card)" ]; then echo "This computer has no sound card."; return; fi
  every_card | while IFS=$tab read -r kind number id device name; do
    case $kind in
      HDMI) echo "$name: the sound of the screen, not for the deck" ;;
      USB)
        ways=$(usb_ways "$root/proc/asound/card$number/stream$device")
        # `plughw` is the same card, and converts what it can't play itself.
        if [ -z "$ways" ] || echo "$ways" | fits; then how=hw why=; else
          how=plughw why=" (converts the sound, because the card itself can't play what deck-play makes at 48000 Hz)"
        fi
        echo "$name (USB)"
        echo "    --card $how:CARD=$id,DEV=$device$why"
        [ -z "$ways" ] || echo "$ways" | awk '{format = $1; channels = $2; $1 = $2 = ""; sub(/^ */, "")
          print "    it plays " format ", " channels " channels, " $0 " Hz"}'
        ;;
      *)
        echo "$name"
        echo "    --card hw:CARD=$id,DEV=$device        if it refuses: plughw:CARD=$id,DEV=$device"
        ;;
    esac
  done
}

# ---- build

library() { echo "/usr/lib/$(uname -m)-linux-gnu/libasound.so.2"; }

# From here on, `cargo` is our own one, and all that it downloads stays in our folder.
own_rust() {
  # The same version as in our tests on GitHub.
  version=$(sed -n 's/.*rustup toolchain install \([0-9.]*\).*/\1/p' "$here/../.github/workflows/engine.yml" | head -n 1)
  [ -n "$version" ] || stop "Which version of Rust? .github/workflows/engine.yml should say so."
  export RUSTUP_HOME="$own/rust/rustup" CARGO_HOME="$own/rust/cargo" RUSTUP_TOOLCHAIN="$version" RUSTUP_AUTO_INSTALL=0
  export PATH="$CARGO_HOME/bin:$PATH" CARGO_TARGET_DIR="$here/target"
  unset CARGO_BUILD_TARGET RUSTC RUSTFLAGS
  [ "$(cargo --version 2>/dev/null | cut -d ' ' -f 2)" = "$version" ] || (get_rust) || exit 2
}

get_rust() {
  echo "Getting Rust $version, only for this folder"
  from=https://static.rust-lang.org/rustup/dist/$(uname -m)-unknown-linux-gnu/rustup-init
  mkdir -p "$own/rust" && cd "$own/rust" || exit 2
  curl -fsSL --retry 3 -o rustup-init "$from" && curl -fsSL --retry 3 -o rustup-init.sha256 "$from.sha256" ||
    stop "Rust couldn't be downloaded. Is the Pi on the internet, and is its date right?"
  [ "$(sha256sum <rustup-init | cut -d ' ' -f 1)" = "$(cut -d ' ' -f 1 rustup-init.sha256)" ] ||
    stop "The download of Rust is damaged. Try again."
  chmod +x rustup-init
  # It would change the files of your shell, and complain about another Rust, without these.
  RUSTUP_INIT_SKIP_PATH_CHECK=yes ./rustup-init -y --quiet --no-modify-path --profile minimal \
    --default-toolchain "$version" >/dev/null || stop "Rust couldn't be installed."
}

# cpal needs two things to build: where the library is, and a file that says so. Usually they come with libasound2-dev,
# which only sudo can install. But the library itself is there already, because the system plays sound with it.
own_alsa() {
  pkg-config --exists alsa 2>/dev/null && return
  [ -e "$(library)" ] || stop "The library for sound cards is missing: sudo apt install libasound2-dev"
  mkdir -p "$own/alsa" && ln -sf "$(library)" "$own/alsa/libasound.so" || exit 2
  printf 'Name: alsa\nDescription: the library of this system\nVersion: 1\nLibs: -L%s -lasound\n' \
    "$(echo "$own/alsa" | sed 's/ /\\ /g')" >"$own/alsa/alsa.pc"
  export PKG_CONFIG_PATH="$own/alsa${PKG_CONFIG_PATH:+:$PKG_CONFIG_PATH}"
}

build() {
  case ${1-} in
    '') from=$here made=$here/target program=deck-play ;;
    screen) from=$here/../screen made=$here/target/screen program=deck-screen ;;
    *) stop "I can build deck-play, or with 'build screen' deck-screen." ;;
  esac
  own_rust
  own_alsa
  export CARGO_TARGET_DIR="$made"
  (cd "$from" && cargo build --locked --release -p $program --features card >/dev/null) || stop "It couldn't be built."
  # A new file in place of the old one, which can still be running.
  cp "$made/release/$program" "$own/$program.new" && mv -f "$own/$program.new" "$own/$program" || exit 2
  echo "Built: $own/$program"
}

# ---- run

# How the card was really opened: Linux says it while the card plays.
watch_card() {
  tries=0
  while [ $tries -lt 20 ]; do
    sleep 0.5
    tries=$((tries + 1))
    for file in "$root"/proc/asound/card*/pcm*p/sub*/hw_params; do
      grep -q '^rate' "$file" 2>/dev/null || continue
      echo "${file#"$root"}" && cat "$file"
      tries=20
    done
  done
}

# What the kernel said since this moment about USB, sound, power and a lack of memory. Without what names this computer or
# its things: no serial numbers, and no addresses of network cards.
kernel_since() {
  journalctl -k -q --no-pager -o cat --since "@$1" 2>/dev/null |
    grep -Ei 'usb|snd|audio|voltage|thrott|xrun|out of memory|oom|killed process' |
    grep -Evi 'serial|([0-9a-f]{2}:){5}[0-9a-f]{2}'
}

run() {
  card= track=made-up seconds=10 script=everything block=256 rate=48000 busy=0 to=
  while [ $# -gt 0 ]; do
    case $1 in
      --card | --track | --minutes | --seconds | --script | --block | --rate | --busy | --to)
        [ $# -gt 1 ] || stop "$1 needs a value." ;;
      *) stop "I don't know $1. See engine/pi/pi.sh --help." ;;
    esac
    case $1 in
      --card) card=$2 ;; --track) track=$2 ;; --script) script=$2 ;; --block) block=$2 ;; --rate) rate=$2 ;;
      --busy) busy=$2 ;; --to) to=$2 ;;
      *)
        case $2 in '' | *[!0-9]* | 0* | ?????*) stop "$1 needs a whole number from 1 to 9999." ;; esac
        seconds=$2
        [ "$1" = --seconds ] || seconds=$(($2 * 60))
        ;;
    esac
    shift 2
  done
  [ -x "$player" ] || stop "deck-play isn't built yet: engine/pi/pi.sh build"
  if [ -z "$to$card" ]; then cards >&2; stop "Which card? Write one of these behind 'run'."; fi
  [ -n "$to" ] || to=card
  set -- --to "$to" --script "$script" --block "$block" --rate "$rate" --busy "$busy" --seconds "$seconds"
  [ -z "$card" ] || set -- "$@" --card "$card"

  started=$(date +%s)
  name=$(date +%Y-%m-%d-%H%M%S)
  mkdir -p "$own/reports" || exit 2
  # Another run can have begun in the same second.
  mkdir "$own/reports/$name" 2>/dev/null || { name=$name-$$ && mkdir "$own/reports/$name"; } || exit 2
  folder=$own/reports/$name
  check >"$folder/computer.txt" 2>&1
  { cards; echo; echo "All names that deck-play knows:"; "$player" cards; } >"$folder/cards.txt" 2>&1
  # Without the name of the track and the folder of a script, so that this can be shared.
  echo "To $to, card '$card', script ${script##*/}, blocks of $block at $rate Hz, $seconds s, $busy busy threads" >"$folder/how.txt"

  echo "Playing for $seconds seconds. Ctrl-C ends it."
  watch_card >"$folder/card-opened.txt" &
  watcher=$!
  # deck-play gives up by itself when a card is stuck. This is for a card that doesn't even let it do that.
  limit=$((seconds * 2 + 60))
  timeout -k 10 $limit "$player" run "$@" --json "$folder/report.json" -- "$track" >"$folder/text.txt" 2>&1 &
  playing=$!
  by_hand=
  trap 'by_hand=yes; kill $playing 2>/dev/null' INT TERM HUP
  wait $playing
  code=$?
  # A signal ends the first `wait` before the player has ended. Another one mustn't end the second.
  trap '' INT TERM HUP
  [ -z "$by_hand" ] || wait $playing 2>/dev/null
  kill $watcher 2>/dev/null
  wait $watcher 2>/dev/null
  [ -s "$folder/card-opened.txt" ] || rm "$folder/card-opened.txt"
  [ -s "$folder/report.json" ] || rm -f "$folder/report.json"
  kernel_since "$started" >"$folder/kernel.txt"
  kernel=$(grep -c . "$folder/kernel.txt")
  [ "$kernel" -gt 0 ] || rm "$folder/kernel.txt"

  # `timeout` also gives 137 when something else killed the player.
  [ $code -ne 137 ] || [ $(($(date +%s) - started)) -lt $limit ] || code=124
  if [ -n "$by_hand" ]; then code=130 what="stopped by hand, so there are no numbers"; else
    case $code in
      0) what="nothing was late, missing or broken" ;;
      1) what=$(sed -n 's/^PROBLEM: //p' "$folder/text.txt" | tr '\n' ' ') ;;
      2)
        # Other reasons can have the name of the track or a folder in them. Those stay in text.txt.
        what=$(grep '^deck-play: ' "$folder/text.txt" | tail -n 1)
        case $what in
          "deck-play: no sound card has "* | "deck-play: can't use the card "* | "deck-play: can't start the card"* | \
            "deck-play: the card '"*) what="it couldn't play. $what" ;;
          *) what="it couldn't play. text.txt says why" ;;
        esac
        ;;
      124) what="it hung, and was stopped from outside" ;;
      137) what="something killed it. Perhaps there was too little memory" ;;
      *) what="it crashed" ;;
    esac
  fi
  [ "$kernel" -eq 0 ] || what="$what The kernel said something meanwhile: see kernel.txt."
  echo "End code $code: $what" >>"$folder/how.txt"
  echo "$name  $to ${card:+$card }block $block, $seconds s, end code $code: $what" >>"$own/reports/all.txt"
  cat "$folder/text.txt"
  echo
  echo "Result: $what"
  echo "Record: $folder"
  exit $code
}

command=${1-}
[ $# -eq 0 ] || shift
case $command in
  check) check ;;
  health) health ;;
  cards) cards ;;
  build) build "$@" ;;
  run) run "$@" ;;
  compare)
    command -v git >/dev/null || stop "'compare' gets the old engine from git: sudo apt install git"
    own_rust && own_alsa && exec "$here/play/before-after.sh" "$@"
    ;;
  cargo) own_rust && own_alsa && cd "$here" && exec cargo "$@" ;;
  '' | help | -h | --help) sed -n '2,/^export/{s/^# \{0,1\}//;/^export/d;p;}' "$0" ;;
  *) stop "I don't know '$command'. See engine/pi/pi.sh --help." ;;
esac
