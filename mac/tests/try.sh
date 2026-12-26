#!/bin/bash
# Puts the new window with the pretend program into a folder, to open it in any browser: bash tests/try.sh <folder>
set -euo pipefail
here=$(cd "$(dirname "$0")/.." && pwd)
to=${1:?Give a folder}
mkdir -p "$to"
cp -L "$here"/window/*.css "$here"/window/*.js "$here/tests/pretend.js" "$to/"
sed 's|<script src="bridge.js">|<script src="pretend.js"></script>\n  &|' "$here/window/index.html" > "$to/index.html"
echo "Open $to/index.html"
