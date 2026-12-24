# The window and the library

The coordinator owns this interface, the native window and bridge, playback,
packaging and integration. One worker builds the UI. One connects the library.
The window uses local HTML, CSS and plain JS. No network or local HTTP server.
Use classic scripts, in order, at the end of index.html. The first is bridge.js.
The native window already has a title bar, three Mac buttons and an app menu.

## UI contract

The coordinator supplies bridge.js. Call `await decks.call(op, args = {})`.
It rejects with an Error whose message can be shown. Treat all data as text.
`decks.onProgress(callback)` registers a function of {stage,done,total,name}
(stage is a display string, total may be zero). All times are seconds.

- `"list"` returns {tracks, playlists, folders, model, canUndo}.
  folders is a list of strings. model is a boolean. Each playlist is
  {name, ids} in playlist order, possibly with duplicate ids.
- A track is {id,title,artist,album,seconds,grid,key,wheel,issues,gridEdited,
  keyEdited,available}. id is a string. grid is null or {first,bpm,bar},
  bar means first is a downbeat in a bar of 4. key is null or "Am" etc,
  wheel is null or "8A" etc. issues is an array of plain English strings
  (empty means no review needed). The last three fields are booleans.
- `"choose"` no arguments, native picker then scan and prepare. Null if picker
  dismissed. `"resume"` no arguments, rescan all saved folders and continue.
  Both resolve after work with {stopped,warnings} (strings). Refresh list
  afterwards, also on errors. Progress arrives while pending. `"cancel"`
  requests cancellation immediately. Keep browsing and edits responsive.
- `"wave", {id}` returns null or {rate, data}, rate = columns per second,
  data = base64, 4 bytes per column in peak, low, mid, high order. Fetch
  lazily with bounded concurrency/cache. Draw peaks with max over intervals.
- `"edit", {id,field,value}` returns {track,canUndo}. field is "grid" (value
  is a grid object), "key" (string), "resetGrid" or "resetKey" (no value).
  Sending the shown grid with bar true confirms its downbeat.
  `"undo"` takes no args and returns the same shape. Undo is per session.
- `"drives"` returns [{id,name,path,format}] with string values.
  `"preview", {id}` returns {add,remove,keep,warnings}, add and remove are
  arrays of names, keep is a number. Read-only, whole library, no write.
- `decks.player.play(id, start, end, loop)` returns a promise, rejects on
  failure. End is exclusive. `decks.player.stop()` is synchronous, cancels
  pending playback too. `decks.player.onTime(fn)` calls fn({id,time,playing})
  on play, progress, stop and end. UI stops on selection change.
- Dispatch window events "decks-open", "decks-find", "decks-undo" for Mac
  menu commands. UI listens and handles keyboard equivalents as well.

## Rust contract

mac/src/library.rs supplies `pub struct Catalog`, owned by a serial worker.
`Catalog::open(dir: &Path, model: Option<&Path>) -> Result<Self,String>`.
`pub fn request(&mut self, op: &str, args: &serde_json::Value)
-> Result<serde_json::Value,String>` for list, wave, edit, undo.
`pub fn source(&self, id: &str) -> Result<PathBuf,String>` only returns
a current, verified local file for playback. Coordinator implements USB,
cancel, native picker and dispatch. The background work is a free function
in library.rs, `pub fn prepare(dir: &Path, model: Option<&Path>, folder:
Option<&Path>, stop: &AtomicBool, progress: &mut dyn FnMut(serde_json::Value))
-> Result<serde_json::Value,String>`. Some(folder) is the picker result.
Progress and return values follow the UI contract. Use Home::open per worker.
