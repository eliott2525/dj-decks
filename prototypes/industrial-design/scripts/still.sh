#!/bin/sh
# A small test still on this machine, under a minute:   sh scripts/still.sh <design> <finish> <views> [samples] [percent]
# Set BLENDER to the program. The final stills are made on GitHub, see README.md.
here=$(cd "$(dirname "$0")/.." && pwd); work=${WORK:-$here/renders/test}
bun "$here/scripts/scene.js" "$1" "$2" "$work/scene-$1-$2" "$3" "${SIZE:-2000x1125}" &&
timeout 58 "${BLENDER:-blender}" -b --factory-startup -P "$here/scripts/render.py" -- "$work/scene-$1-$2" "$work" "$3" "${4:-24}" "${5:-36}" 2>&1 | grep -E "^STILL|Error:"
