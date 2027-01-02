# DJ decks in 3D

[Open the player](https://eliott2525.github.io/dj-decks/#player) or [see both decks](https://eliott2525.github.io/dj-decks/). Drag to rotate and pinch or scroll to zoom. Choose **GLB** to download the current model.

This is an independent layout study inspired by [Teenage Engineering’s MOAD](https://teenage.engineering/now/2022#moad). The dimensions are estimates. The screens show fictional tracks. See the [layout decisions](../../DECISIONS.md#study-buttons).

## Controls

The [first board](../../board/SPEC.md#from-the-board-to-the-player-64-bytes) covers eight round buttons and the Select press. The [navigation study](../../DECISIONS.md#study-browse) adds Back and Browse. The [rim](../../DECISIONS.md#study-nudge) handles nudging. Test reach and touch browsing before choosing switches.

Proposed switches without a dedicated pin: `back`, `browse`, `quantize`, `slip`, `key-lock`.

The [dedicated Key Lock control](../../DECISIONS.md#d-043) is already available as the [MT button on screen](../../screen/play/src/below.rs). The study shows a physical switch as well. Its wiring is open.

The [14 mm gap](../../DECISIONS.md#study-select) is measured to the 233 mm housing in the model. Recheck the distance to the Back button seat with the chosen panel's outer dimensions and mount.

## Build and check

From this directory, run `bun install --frozen-lockfile` and `bun run build`. Serve the contents of `dist/` over HTTP. The build includes Three.js and its licence.

With Python, Playwright and its Chromium browser installed, run `python3 check.py` after building. It checks all seven exports, compares the players across views and saves desktop and phone screenshots in `shots/`.
