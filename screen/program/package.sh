#!/bin/bash
# Puts a finished deck-screen for the Mac into "Deck Screen.app", and that into a zip:
#   screen/program/package.sh PROGRAM ZIP
# On a Mac it signs the app too, without a name. A Mac with Apple Silicon starts nothing that isn't signed.
set -euo pipefail
exe=$(realpath "$1")
zip=$(realpath "$(dirname "$2")")/$(basename "$2")
here=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d)
trap 'rm -r "$work"' EXIT
app="$work/Deck Screen.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
install -m 755 "$exe" "$app/Contents/MacOS/deck-screen"
cp "$here/mac/Info.plist" "$app/Contents/"
cp "$here/../../LICENSE" "$app/Contents/Resources/"
if [[ $(uname -s) == Darwin ]]; then
    codesign --force --sign - "$app"
    codesign --verify --strict "$app"
fi
rm -f "$zip"
(cd "$work" && zip -qr "$zip" "Deck Screen.app")
echo "Built $zip"
