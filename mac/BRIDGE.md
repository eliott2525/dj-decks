# The window and the library

The Mac window loads local HTML, CSS and JavaScript from the bundle. It gives
WebKit read access to the UI directory only. Each page creates a new session
number. The bridge pairs a reply with its session and request number, so a
reply from before a WebKit restart cannot satisfy a new request.

## UI contract

In [bridge.js](ui/bridge.js), call `await decks.call(op, args = {})`.
It rejects with an Error whose message can be shown. Treat all data as text.
All times are seconds. `decks.on({progress, song, listening})` registers what the
program tells without being asked:

- `progress({stage,done,total,name})` of the first pass. stage is a display
  string, total may be zero.
- `song(track)` when something new is known about one song, in both passes. The
  decks have its new beats already. A track that the page doesn't know comes with
  the next list.
- `listening({on,warnings,error})` when the AI model begins, stops, or gives way
  to a first pass. warnings is a list of strings, error a string or null.

- `"list"` returns {tracks, folders, model} and the answer of `"playlists"`.
  folders is a list of strings. model is a boolean.
- A track is {id,title,artist,album,seconds,grid,key,wheel,review,issues,gridEdited,
  keyEdited,available,waiting}. id is a string. grid is null or {first,bpm,bar},
  bar means first is a downbeat in a bar of 4. key is null or "Am" etc,
  wheel is null or "8A" etc. issues is an array of plain English strings
  (empty means no review needed). review is the short label for the first
  issue or null. gridEdited, keyEdited and available are booleans. waiting is
  "analysis" before the first pass, "model" until the AI model has heard the song,
  and then null. While a song waits, issues has no doubts about its beats.
- `"choose"` no arguments, native picker, then scan and the first pass. Null if
  picker dismissed. `"resume"` no arguments, the same for all saved folders.
  `"continue"` no arguments, looks for no music and only finishes what was begun.
  All three resolve at the end of the first pass, with a stopped flag and a list of
  warning strings, and then the AI model works. Refresh list afterwards, also on
  errors. Progress arrives while pending. The AI model and `"continue"` give way to
  the other two. `"cancel"` requests cancellation of both passes immediately. Keep
  browsing and edits responsive.
- `"focus", {id}` names the song that is open in the editor, or "" for none. It
  goes first in both passes, after the songs on the decks.
- `"wave", {id}` returns null or {rate, data}, rate = columns per second,
  data = base64, 4 bytes per column in peak, low, mid, high order. Fetch
  lazily with bounded concurrency/cache. Draw peaks with max over intervals.
- `"edit", {id,field,value}` returns {track,canUndo}. field is "grid" (value
  is a grid object), "key" (string), "resetGrid" or "resetKey" (no value).
  Sending the shown grid with bar true confirms its downbeat.
  `"undo"` takes no args and takes back the last correction or change of a
  playlist. It returns the same shape, or the answer of `"playlists"` without a
  track. Undo is per session. When it rejects, ask for `"playlists"` again. A step
  that can never be taken back is gone. One of a song whose file is missing waits
  below the others, and the next `"undo"` takes the one before it.
- `"cover", {id,side}` returns null or the address of a square PNG for the `src`
  of an image, with side pixels at most (16 to 1024). It is read from the music
  file each time, so fetch it like a waveform. A missing disk has no covers.
- `"search", {words,playlist,bpm,goesWith,sort}` returns {ids,items}, found by
  the code of the player ([rules F1 to F4](../library/SPEC.md#the-search)). All
  arguments are optional. playlist is a key, bpm is [slowest,fastest], goesWith a
  key like "Am", sort is "artist", "title", "bpm" or "added". Inside a playlist,
  the order is that of the playlist when sort is missing. The page has the same
  rules for words in JavaScript, and a test compares both.
- `"drives"` returns [{id,name,path,format}] with string values.
  `"preview", {id}` returns {add,remove,keep,warnings}, add and remove are
  arrays of names, keep is a number. Read-only, whole library, no write.
- Test export. `"exportTracks", {playlists}` (names, or null for all music; one
  name as `{playlist}` works too)
  returns {number,tracks,bytes,missing,tooLong,withoutBeats}: how many tracks and
  bytes an export would copy, and the names of those that stay out because their
  file is gone or has changed, or is longer than 4 GB. It only reads. `"exportTo"` takes no arguments and
  opens the Mac's folder panel. It returns {number,folder,name}, the picked
  folder and the name of the new one in it, or null when the panel was
  dismissed. `"exportStart", {tracks,place}` takes the two numbers and copies.
  It returns {stopped:true}, or {stopped:false,folder,tracks,bytes,playlists,
  failed}. When the picked folder is an earlier export of this Mac, `exportTo`
  also has `update`: {tracks,playlists,older}: what is in it now, and whether
  a newer list in it is damaged. Then `"exportChanges", {tracks,place}` returns
  {number,copy,bytes,waiting,stay,lost,going,listsGoing}: how many tracks will be
  copied and their bytes, how many new ones are there already from a copy that was
  stopped, how many stay, a sentence about damaged corrections of a player (or
  null), and the names of the tracks and playlists that will go.
  `exportStart` needs that number too, as `changes`. It returns
  {stopped:true,kept} with the name of the export that has what it had before,
  or the answer above with updated:true, new, went and unchecked (it was
  cancelled while it was read again). Both also have corrections (how many new
  ones a player had written) and lost, as above.
  The library has these corrections also after a rejection, so ask for the list
  again after each update. The page never sends a path. Progress and `"cancel"` work as for a
  preparation. It rejects while a folder is prepared that somebody asked for, and
  those two reject while it runs. The AI model and `"continue"` give way to it and
  go on afterwards, and `"cancel"` then stops the export alone. `"cancel",
  {export:true}` never stops anything else, also when no export runs yet or any more.
- `decks.player.play(id, start, end, loop)` returns a promise, rejects on
  failure. End is exclusive. `decks.player.stop()` is synchronous, cancels
  pending playback too. `decks.player.onTime(fn)` calls fn({id,time,playing})
  on play, progress, stop and end. UI stops on selection change.
- Dispatch window events "decks-open", "decks-find", "decks-undo" for Mac
  menu commands. UI listens and handles keyboard equivalents as well.

## Playlists

None of this knows how the page looks. [library.js](ui/library.js) is a plain
first version of the page's side.

- `"playlists"` returns {playlists, deleted, canUndo}. Each command below returns
  the same, with everything as it is now. So replace what you had.
- A playlist is {key,name,kind,ids,items}, and they come in the order to show. key
  stays the same after a new name or another order, and after a restart. kind is
  "own", "folder" or "file". Only "own" can be changed. ids are the songs in their
  order, possibly with duplicates, and in "own" also songs whose files are gone.
  items has the number of each place in "own", and is null otherwise. A number
  never changes, and no other place of the playlist ever gets it.
- deleted has {key,name,count}, the last deleted one first, without empty ones.
- `"playlistMake", {name,ids}` also returns made, the key of the new one. When the
  name is taken, it gets a number. ids can be missing.
- `"playlistName", {id,name}` refuses a name that is taken. `"playlistDelete", {id}`
  and `"playlistBack", {id}` delete one and bring it back.
  `"playlistPlace", {id,before}` moves the playlist before another one.
- `"playlistAdd", {id,ids,before,twice}` puts songs into it. A song that is there
  already stays where it is, unless twice is true.
- `"playlistMove", {id,items,before}` moves places together, in the order that they
  have. `"playlistRemove", {id,items}` takes them out.
- id is the key of an own playlist. before is the number of a place, or the key in
  `"playlistPlace"`, and missing or null means the end. A command with a number
  that isn't there any more changes nothing and rejects.
- The hand can be faster than an answer. Read what a command is about, the key of the
  playlist and the number of the place, when the hand does it. Work out before from
  the newest answer, when the command is sent.

## Rust workers

[The dispatcher](src/main.rs) serializes edits and undo on one catalog
connection. What the passes find goes through the same thread, so the page and the
decks never hear old beats after new ones. [The two passes](src/passes.rs) share one
thread. [Each of them](src/library/prepare.rs) and [USB comparison](src/drives.rs)
use their own connections. [The test export](src/export.rs) has the same worker as
the USB comparison. It needs the library for itself, as each pass does. So a pass
that nobody asked for stops, saves what it has, and goes on after the export.
Cancelling sets a flag immediately. On quit, AppKit
waits for the page to send its queued edits. The final `drain` request waits
until the analyser has saved completed work and cleared its in-progress record.

[One more worker](src/covers.rs) reads covers, one after the other, because a large
one can need 200 MB while it is unpacked.

Each request gets one answer. A worker that stops because of a fault answers the
ones it still had with an error. When one of them was an edit, the window stays
open once and says so. After that Decks can quit, also without a catalog worker.

[The catalog](src/library.rs) resolves a track ID against the library and checks
the file. [The preview worker](src/audio.rs) checks the identity again before and
after opening it. `audio` starts decoding and reports the sample rate. `frames`
returns at most one second of little-endian stereo floats per request, wrapped
in base64. The page schedules up to three buffers. `stop` invalidates the token
on the Rust side and disconnects all queued buffers on the page. Another place in
the same track keeps the token: the page disconnects its buffers and asks for the
frames from there, one request at a time. So the file is opened and decoded once.
When `frames` is still waiting for the decoder after 50 ms, it answers `{later: true}`
and the page asks again, or for the place that was clicked meanwhile.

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
  Play belongs to the newest load from the moment it is asked for: pressed
  while the file opens, it starts that song as soon as it is there, within a
  second. A second Play in that second takes it back, and a later one counts
  anew. A song that a newer load replaced before it was open never sounds. Cue
  is refused until the file is open. When the file changes while it is read, the
  deck says damaged, and note says why.
- `"mixPress", {deck,press,value,age}`: play, cueDown, cueUp, bend, tempo,
  keyLock, quantize, loop, loopHalve, loopDouble, loopExit, jump, seek. age is
  how many milliseconds ago the hand moved. bend holds until a bend of 0.
- `"mixTurn", {control,deck,value}`: gain, low, mid, high from -1 to 1, and
  fader, cue, blend, phones, main from 0 to 1.
- `"mixTurn"` also takes the effects. For a deck: filter from -1 to 1, where 0 is
  off, and echo and reverb, which are switches of 0 or 1. For both together:
  echoAmount, reverbAmount and reverbLength from 0 to 1, and echoBeats from 1/16
  to 4. mixState.controls has the same names. The two amounts begin at 0.5,
  because at 0 a switch would do nothing.
- controls.echoTempo is the tempo of the echo. The program takes it from the
  decks, with their tempo slider and without a bend: from the deck whose echo is
  on and that plays. When both are, the one whose echo was switched on last
  counts. When its song has no beats, the other one counts. When none is left,
  the tempo stays, so what still rings stays in time. A tempo outside of 40 to
  250 is halved or doubled.
- `"mixHear", {id,start}` plays a song of the list in the headphones, beside the
  mix, as loud as a deck with cue. start is in seconds, and without it the song
  begins on its first beat. It returns true, or false when a newer wish replaced
  it or something ended it before it began. It is only for "separate" on an
  output with four channels or more, and refuses with a reason everywhere else:
  it can never reach the room. Meanwhile the headphones have the song in place
  of their mix, and meters.phones is still the mix. mixState.hear is null or
  {id,position,speed}.
- `"mixHush"` ends it. So do the end of the song, another output, another choice
  of `"mixListen"`, a sleep of the Mac, `"mixRest"`, and a page that goes away.
- `"mixOutputs"` lists the outputs, and `"mixOutput", {id}` opens one. "" is the
  one that the system uses at that moment. Every output starts with "room". Two
  with the same name get a number behind it.
- `"mixListen", {to,alone}` chooses "room", "phones", "split" or "separate".
  "phones" and "split" take the place of the room on a shared output. So they
  need alone once, when the owner has said that only their headphones play it:
  the number output.opened. It changes with each opening and each sleep of the
  Mac, so a late answer doesn't count. output.alone says whether the word still
  counts, and output.never.phones and so on why this output can't do it, or
  null.
- mixState.late counts the blocks of sound that came too late since the start,
  each gap once. blocks counts all of them, slowest is the longest time that one
  took as a part of its own length, and recent is the same for the last second
  or two. From 1 on, a block is late.
- mixState.times helps to find the cause. slowest is null or
  {share,ms,frames,ago,decks,list,mixer}: how long the slowest block took, how
  many seconds ago, and how many milliseconds of it each deck, the song in the
  headphones and the mixer took. last is null or
  {why,count,ms,frames,ago,playing}, about the last late one, with the number of
  decks that played. whilePlaying is how many of the late ones came while a deck
  played. Only those can be gaps in the music: the others were in silence. The
  kinds are counted too. tookTooLong: the program needed
  more time than the block lasts. readyTooLate: it was fast enough, but the Mac
  called it too late. leftOut: the card went on without a block. silent: nobody
  could make it, because the output was being changed.
- When output is null and trouble isn't, an output was lost or didn't open.
  Both decks are paused, and only `"mixOutput"` opens one again.
  [What counts as lost](README.md#when-an-output-changes).

[One thread](src/mix.rs) owns [the desk](src/mix/desk.rs). Files open on threads
of their own. The card's callback runs [the rig](src/mix/rig.rs): the decks, the
mixer and the song in the headphones, without memory, locks or system calls. [On a Mac](src/mix/sound.rs)
the card is a CoreAudio output unit that never opens an input. On Linux,
[pretend cards](src/mix/pretend.rs) run at the same pace and measure what comes,
for the tests.
