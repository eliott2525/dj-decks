#!/usr/bin/env bash
# Build the static viewer with local copies of the Three.js modules it uses.
set -euo pipefail
cd "$(dirname "$0")"
three=node_modules/three
mkdir -p dist/thumbs
cp "$three"/build/three.{core,module}.min.js dist/
cp "$three"/LICENSE dist/three-license.txt
cp "$three"/examples/jsm/{controls/OrbitControls,environments/RoomEnvironment,geometries/RoundedBoxGeometry,exporters/GLTFExporter}.js dist/
cp index.html console.js model.js viewer.js style.css left.png right.png dist/
cp thumbs/*.webp dist/thumbs/
touch dist/.nojekyll
