# The window and the library

The Mac window loads local HTML, CSS and JavaScript from the bundle. It gives
WebKit read access to the UI directory only. Each page creates a new session
number. The bridge pairs a reply with its session and request number, so a
reply from before a WebKit restart cannot satisfy a new request.

## UI contract

In [bridge.js](ui/bridge.js), call `await decks.call(op, args = {})`.
It rejects with an Error whose message can be shown. Treat all data as text.
`decks.onProgress(callback)` registers a function of {stage,done,total,name}
(stage is a display string, total may be zero). All times are seconds.

- `"list"` returns {tracks, playlists, folders, model, canUndo}.
  folders is a list of strings. model is a boolean. Each playlist is
  {name, ids} in playlist order, possibly with duplicate ids.
- A track is {id,title,artist,album,seconds,grid,key,wheel,review,issues,gridEdited,
  keyEdited,available}. id is a string. grid is null or {first,bpm,bar},
  bar means first is a downbeat in a bar of 4. key is null or "Am" etc,
  wheel is null or "8A" etc. issues is an array of plain English strings
  (empty means no review needed). review is the short label for the first
  issue or null. The last three fields are booleans.
- `"choose"` no arguments, native picker then scan and prepare. Null if picker
  dismissed. `"resume"` no arguments, rescan all saved folders and continue.
  Both resolve with a stopped flag and a list of warning strings. Refresh list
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
- Test export. `"exportTracks", {playlists}` (names, or null for all music; one
  name as `{playlist}` works too)
  returns {number,tracks,bytes,missing,withoutBeats}: how many tracks and bytes
  an export would copy, and the names of those that stay out because their file
  is gone or has changed. It only reads. `"exportTo"` takes no arguments and
  opens the Mac's folder panel. It returns {number,folder,name}, the picked
  folder and the name of the new one in it, or null when the panel was
  dismissed. `"exportStart", {tracks,place}` takes the two numbers and copies.
  It returns {stopped:true}, or {stopped:false,folder,tracks,bytes,playlists,
  failed}. When the picked folder is an earlier export of this Mac, `exportTo`
  also has `update`: {tracks,playlists}, what is in it now. Then
  `"exportChanges", {tracks,place}` returns {number,copy,bytes,stay,going}: how
  many tracks are new and their bytes, how many stay, and the names of those
  that will go. `exportStart` needs that number too, as `changes`. It returns
  {stopped:true,kept} with the name of the export that has what it had before,
  or the answer above with updated:true, new, went, corrections (how many new
  ones a player had written) and unchecked (it was cancelled while it was read
  again). The page never sends a path. Progress and `"cancel"` work as for a
  preparation, and only one of the two can run.
- `decks.player.play(id, start, end, loop)` returns a promise, rejects on
  failure. End is exclusive. `decks.player.stop()` is synchronous, cancels
  pending playback too. `decks.player.onTime(fn)` calls fn({id,time,playing})
  on play, progress, stop and end. UI stops on selection change.
- Dispatch window events "decks-open", "decks-find", "decks-undo" for Mac
  menu commands. UI listens and handles keyboard equivalents as well.

## Rust workers

[The dispatcher](src/main.rs) serializes edits and undo on one catalog
connection. [Preparation](src/library/prepare.rs) and [USB comparison](src/drives.rs)
use their own connections. [The test export](src/export.rs) has the
same worker as the USB comparison. Cancelling sets a flag immediately. On quit, AppKit
waits for the page to send its queued edits. The final `drain` request waits
until the analyser has saved completed work and cleared its in-progress record.

Each request gets one answer. A worker that stops because of a fault answers the
ones it still had with an error. When one of them was an edit, the window stays
open once and says so. After that Decks can quit, also without a catalog worker.

[The catalog](src/library.rs) resolves a track ID against the library and checks
the file. [The preview worker](src/audio.rs) checks the identity again before and
after opening it. `audio` starts decoding and reports the sample rate. `frames`
returns at most one second of little-endian stereo floats per request, wrapped
in base64. The page schedules up to three buffers. `stop` invalidates the token
on the Rust side and disconnects all queued buffers on the page.

## Mix

The Mix view plays through the program itself: two decks of the engine
(`engine/live`), the mixer (`mixer/core`) and one sound output. The page shows
the state and sends what the hands do. It makes no sound of its own there. Its
preview player only works in Prepare, and `"audio"` is refused while a deck
sounds.

- `"mixOpen"` opens the sound output and returns the state. `"mixRest"` says
  that the owner left the Mix view: the output closes when both decks are
  silent. `"mixClose"` stops the decks and the output before quitting. Only
  `"mixOpen"` opens it again.
- `"mixState"` returns {open,decks,output,trouble,follows,listen,note,controls,
  meters,late,slowest,blocks}. [desk.rs](src/mix/desk.rs) builds it. A deck is
  null or {id,title,artist,seconds,grid,state,busy,position,cue,speed,tempo,
  keyLock,quantize,loop,decoded,missing,damaged}, and state is "paused",
  "playing" or "cueing". note is {number,text}: show each number once.
- `"mixLoad", {deck,id}` takes the song with its saved corrections. It returns
  true, or false when a newer wish replaced it. A playing deck refuses. An edit
  that is saved while the file opens still comes with the track.
- `"mixPress", {deck,press,value,age}`: play, cueDown, cueUp, bend, tempo,
  keyLock, quantize, loop, loopHalve, loopDouble, loopExit, jump, seek. age is
  how many milliseconds ago the hand moved. bend holds until a bend of 0.
- `"mixTurn", {control,deck,value}`: gain, low, mid, high from -1 to 1, and
  fader, cue, blend, phones, main from 0 to 1.
- `"mixOutputs"` lists the outputs, `"mixOutput", {id}` chooses one ("" follows
  the system), and `"mixListen", {to}` chooses "room", "phones", "split" or
  "separate". The program goes back to "room" by itself when the output changes
  or loses channels. A device that changes what it plays on without becoming
  another device can only be noticed afterwards.

[One thread](src/mix.rs) owns [the desk](src/mix/desk.rs). Files open on threads
of their own. The card's callback runs [the rig](src/mix/rig.rs): the decks and
the mixer, without memory, locks or system calls. [On a Mac](src/mix/sound.rs)
the card is a CoreAudio output unit that never opens an input. On Linux,
[pretend cards](src/mix/pretend.rs) run at the same pace and measure what comes,
for the tests.
