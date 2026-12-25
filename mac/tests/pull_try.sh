#!/bin/bash
# Pulls a disk image out while a script writes a long file to it, without Decks. Only for a throwaway Mac of GitHub.
[[ ${GITHUB_ACTIONS:-} == true && $(uname -s) == Darwin ]] || exit 1
work=$(mktemp -d); sw_vers -productVersion; uname -m
within() { perl -e 'alarm shift; exec @ARGV' "$@"; }
cat > "$work/write.py" <<'P'
import fcntl, os, sys, time
top, began = sys.argv[1], time.monotonic()
piece = os.urandom(1 << 20)
try:
    file = os.open(top + '/large', os.O_WRONLY | os.O_CREAT, 0o644)
    for n in range(400):
        os.write(file, piece)
    fcntl.fcntl(file, fcntl.F_FULLFSYNC)
    print(f'   writer: all written after {time.monotonic() - began:.1f} s', flush=True)
    os.close(file)
    print('   writer: closed', flush=True)
except OSError as error:
    print(f'   writer: {error} after {time.monotonic() - began:.1f} s', flush=True)
P
hung=0
round() {
    local format=$1 name=$2 image=$work/$2.dmg top=/Volumes/$2 began took
    hdiutil create -quiet -size 900m -layout MBRSPUD -fs "$format" -volname "$name" "$image" && hdiutil attach -quiet "$image" || { echo "no image"; return; }
    python3 "$work/write.py" "$top" > "$work/said" 2>&1 & local writer=$!
    for _ in $(seq 500); do [[ -n $(find "$top" -type f -size +40M 2> /dev/null) ]] && break; sleep 0.02; done
    began=$(python3 -c 'import time; print(time.time())')
    hdiutil detach -quiet -force "$top" & local pull=$!
    for _ in $(seq 100); do kill -0 $pull 2> /dev/null || break; sleep 0.25; done
    took=$(python3 -c "import time; print(round(time.time() - $began, 1))")
    if kill -0 $pull 2> /dev/null; then
        echo "HUNG $format: the pull isn't over after $took s"; hung=$((hung + 1))
        ps -axo pid,stat,wchan,etime,command | grep -i "hdiutil\|write.py\|exfat\|msdos\|fskit\|diskimages" | grep -v grep
        within 10 sample $pull 1 2> /dev/null | sed -n '/Call graph/,/Total number/p' | head -30
        within 10 sample $writer 1 2> /dev/null | sed -n '/Call graph/,/Total number/p' | head -20
        kill -9 $writer $pull 2> /dev/null
    else
        for _ in $(seq 40); do kill -0 $writer 2> /dev/null || break; sleep 0.25; done
        kill -0 $writer 2> /dev/null && { echo "   the writer still hangs after 10 s"; kill -9 $writer; }
        echo "$format: out after $took s"
    fi
    cat "$work/said"
}
for n in 1 2 3 4 5 6 7 8; do round ExFAT "X$n"; done
for n in 1 2 3; do round "MS-DOS FAT32" "F$n"; done
echo "RESULT: $hung of 11 pulls hung"
