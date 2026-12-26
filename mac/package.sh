#!/bin/bash
# Called after cargo build or cargo zigbuild. Keep executable permissions inside the artifact.
set -euo pipefail
cd "$(dirname "$0")"
exe=${1:-target/aarch64-apple-darwin/release/decks-prep}
# The page that the app opens: `ui` is the old one, and `window` the new one. This is the only place that chooses it.
page=${DECKS_PAGE:-window}
mkdir -p target
work=$(mktemp -d target/bundle.XXXXXX)
bundle="$work/Decks.app/Contents"
mkdir -p "$bundle/MacOS" "$bundle/Resources/ui"
install -m 755 "$exe" "$bundle/MacOS/Decks"
cp native/Info.plist "$bundle"
# "About Decks" says when this version was made, so that nobody has to guess which one is open.
build=$(TZ=UTC git log -1 --format=%cd --date=format-local:%Y%m%d.%H%M 2>/dev/null || true)
[[ -z $build ]] || sed -i.bak "/<key>CFBundleVersion</s|<string>.*</string>|<string>$build</string>|" "$bundle/Info.plist"
rm -f "$bundle/Info.plist.bak"
cp native/Decks.icns ../LICENSE ../engine/bar-finder/beat_this-LICENSE.txt "$bundle/Resources/"
cp -L "$page"/*.html "$page"/*.css "$page"/*.js "$bundle/Resources/ui/"
model="$bundle/Resources/beat_this.onnx"
if [[ -n ${DECKS_MODEL:-} ]]; then
    cp "$DECKS_MODEL" "$model"
else
    curl -fsSL --retry 3 -o "$model" https://github.com/danigb/beat-this-rs/releases/download/model-large/beat_this.onnx
fi
echo "5f810debe53459b559127fb55bbad40035bb47cc567b20e501670f968c770f02  $model" | shasum -a 256 -c
if [[ $(uname -s) == Darwin ]]; then
    codesign --force --sign - "$work/Decks.app"
    codesign --verify --strict "$work/Decks.app"
fi
(cd "$work" && zip -qr Decks.zip Decks.app)
mv "$work/Decks.zip" target/Decks.zip
# For the tests, which must know which page they meet.
echo "$page" > target/page
echo "Built mac/target/Decks.zip with the page of mac/$page"
