// The words that the drawings show. Sources: engine/SPEC.md, engine/notes/, and the pull requests of steps 1 to 4.
// A snapshot of 22 December 2026.
export const PARTS = {
  app: ['The window', 'app', '8,500 lines', 'Shows the deck and takes your hands: keyboard, trackpad, later real buttons. It notes the time of each press.', 'If it freezes, the sound goes on. The screen never talks to the sound directly.', 'We draw it with a library, egui.'],
  decode: ['Reading files', 'decode', '3,400 lines', 'Turns a compressed file into plain numbers: MP3, AAC, ALAC, FLAC, WAV, AIFF.', 'The track is ready to play as soon as the first part is done, and the rest follows while it plays.', 'Symphonia does the decoding. Reading the whole track into memory while it plays is what OpenDeck does too.'],
  track: ['The track in memory', 'core', '127 MB for 6 minutes', 'All numbers of the track, in pieces of 16,384. The engine may read a piece as soon as it is complete.', 'Any place is there at once. A loop, a scratch or a Cue never waits for a disk.', 'The price is memory. We stop at 3.8 GB, about 3 hours.'],
  live: ['The clock', 'live', '6,900 lines', 'Talks to the sound card, and gives each press its moment: the number in the sound at which it counts.', 'Every press waits equally long, so your timing stays as you played it. It also counts late blocks, and tells the window.', 'OpenDeck gave us the idea to look up the sound that you heard at the press.'],
  core: ['The engine', 'core', '19,200 lines', 'Works out the place, reads the track, sets the volume. The six steps of one block are all in here.', 'It knows no file, no window and no sound card. Numbers go in, and numbers come out. So a test can run it much faster than music plays.', 'It uses no library at all.'],
  stretch: ['Key lock', 'stretch', '1,100 lines', 'Changes the speed without changing the notes.', 'It sits behind a small fixed door, so another machine can take its place. That is how three machines could take the same exam.', 'Built from published papers, first of all Laroche and Dolson, 1999.'],
  card: ['The sound card', 'cpal', 'library', 'Asks for the next block, again and again, and turns the numbers into a voltage for the speaker.', 'It never waits. A late block is a hole in the sound.', 'The library cpal talks to it on Mac, Linux and the Raspberry Pi.'],
}

export const JOURNEYS = {
  press: ['A press', [
    ['hands-app', 'You press Play. The window writes down the time.'],
    ['app-live', 'The clock adds a fixed wait: the delay of the card, one block, and 1 ms. It also works out what you were hearing.'],
    ['live-core', 'The press crosses the line through a queue. Nobody waits here, and 64 presses fit in.'],
    ['core-card', 'At exactly that number, the deck starts. It rises for 2 ms before the cue point.'],
    ['card-speaker', 'You hear the kick, whole.'],
  ]],
  track: ['A new track', [
    ['file-decode', 'The file is opened, on a thread of its own.'],
    ['decode-track', 'Piece after piece becomes plain numbers in memory.'],
    ['track-core', 'The engine gets the address of the track. No music is copied, so this is quick at any length.'],
    ['core-card', 'You can press Play before the end of the file is ready.'],
  ]],
  old: ['An old track', [
    ['track-core', 'You load another track. The engine lets the old one fall to silence in 10 ms.'],
    ['core-decode', 'It then sends the old one back up. Freeing 127 MB takes an unknown time, so the engine never does it.'],
  ]],
}

export const WORK = [
  ['Take the presses', 'Those whose moment falls in this block.'],
  ['Find the places', 'One place in the track for each number.'],
  ['Read', 'Weigh about 70 numbers around each place.'],
  ['Key lock', 'Join the grains, if it is on.'],
  ['Set the volume', 'Starts, stops, blends, the hand.'],
  ['Hand it over', '256 numbers for each side.'],
]

export const TRADES = [
  ['Whose engine?', 'Take Mixxx or OpenDeck', 'Write our own', 88,
    ['Years of work are done, and many people have tested them.', 'Mixxx has about 305,000 lines and OpenDeck 80,000. You could change them, and never know them. Their licence would count for our program too.'],
    ['You know every part, and it fits small hardware. The licence lets anyone reuse it.', 'Much more building and testing. Mistakes that they solved long ago, we had to make ourselves.']],
  ['Where is the music?', 'Read pieces from the disk', 'Whole track in memory', 92,
    ['A track costs almost no memory, and can be a day long.', 'A jump can land where nothing is ready. Then you hear a hole, or the jump waits.'],
    ['Every place is ready, so loops and scratches never wait.', '127 MB for 6 minutes, and a limit of about 3 hours.']],
  ['When does a press count?', 'As soon as it can', 'Always equally late', 90,
    ['The fastest press is some milliseconds quicker.', 'The wait changes from press to press. You can’t learn a wait that changes.'],
    ['Two presses keep their distance exactly. Your hand learns one wait.', 'Each press takes the longest wait: the card, one block and 3 ms.']],
  ['How many threads make the sound?', 'One', 'Two, with a store of sound', 6,
    ['A press or a new tempo counts in the next block. There is little that can go wrong between threads.', 'All work must fit in one block, 5.8 ms.'],
    ['Heavy work gets more time. OpenDeck keeps up to 300 ms ready.', 'A new tempo can wait behind that store, and two threads have to agree at every jump.']],
  ['How long is the blend of a loop?', '0 ms', '40 ms', 25,
    ['The rhythm stays sharp.', 'A cut clicks when the two places don’t fit.'],
    ['Held notes join more smoothly.', 'The end of the loop gets blurred. You gave 20 and 40 ms 3 points out of 5.'],
    ['10 ms. You couldn’t hear a click, and the rhythm stays sharp: 5 points out of 5.', 'Bass that points the other way can still dip for a moment.']],
  ['Whose key lock?', 'A finished library', 'Our own', 90,
    ['Bungee and Signalsmith Stretch are good. Kicks in a very full mix are better there.', 'Rolls and fast sound cards were their weak spots in our exam: 17.2 and 23.0 points, against our 11.0.'],
    ['The best score in our exam, no library, and we can repair what you hear.', 'The repairs are ours to make, and each one can break something else.']],
  ['What do you hear right after Play?', 'The stretched sound', 'The track itself, for 70 ms', 88,
    ['One kind of sound from the first moment.', 'Play would have to wait up to 60 ms, until the grains are ready.'],
    ['Play answers at once, and the first kick is the original.', 'At +6%, the sound is up to 3 ms off its place when the stretched sound takes over.']],
  ['How closely does the sound follow the hand?', 'At once', 'Later and calm', 62,
    ['A scratch answers sooner.', 'The pitch wobbles between two reports, on a trackpad by more than an octave.'],
    ['The more we average, the calmer the pitch.', 'You feel the delay, and small fast moves get lost.'],
    ['24 ms on a trackpad, and 4.5 ms on a wheel that reports each millisecond. The wobble is gone.', 'A trackpad will never feel like a real wheel.']],
  ['How many neighbours does each number get?', '2', '70', 92,
    ['Almost no work.', 'High notes get dull, and wrong notes appear.'],
    ['Wrong notes stay below −102 dB, also between 44.1 and 48 kHz.', 'About 35 times more work for each number.']],
]

export const CLICKS = [
  ['Very high notes that came back wrong', -15, -102],
  ['Pause during the rise of a start', -33, -114],
  ['A new tempo at once, now in 10 ms', -43, -97],
  ['Corners in the path of the hand', -46, -100],
]

export const CASES = [
  ['The kick that lost its punch', 'Exit pressed 40 ms before the end of the loop. The blend had already begun, and the next kick came out 15 dB softer.'],
  ['The deck that fell behind', 'Exit pressed while the tempo went down. At one wrong moment the deck came out 375 ms behind the beat.'],
  ['The kick that came twice', 'Our first key lock joined places that look alike. Two kicks look alike, so it played one twice or left one out.'],
  ['The loop of 4.6 beats', 'Some files begin before their first beat. A loop from the very start lasted 4.6 beats there, and drifted away from the other deck.'],
  ['The counter that said 0', 'The card dropped blocks, and the count of late blocks stayed at 0. The test said “fine” during a real fault.'],
]

export const EXAM = [['Ours', 11, 23], ['Bungee', 17.2, 23], ['Signalsmith Stretch', 23, 24], ['No key lock', 25.3, 24]]
export const EARS = [['No jump at all', 4], ['5 ms', 5], ['10 ms', 5], ['15 ms', 5], ['20 ms', 3], ['40 ms', 3]]

export const OTHERS = {
  left: {
    mixxx: ['Mixxx', 'The most complete open source DJ program, about 305,000 lines.', 'From it: one thread makes all sound. A loop’s blend ends at the jump, and a late Loop out goes back by whole loops. The rest of a lap is carried into the next one. The hand counts its way from the touch.', 'Different: our blend is always 10 ms long. We start 2 ms before the cue point, and slip follows the tempo.'],
    opendeck: ['OpenDeck', 'An open source club player, about 80,000 lines.', 'From it: the whole track in memory, a press placed on the sound you heard, fades with a fixed time, and a volume that follows the wheel near standstill.', 'Different: it cuts loops and rounds their length. Its second thread keeps a store of sound, and we have one thread.'],
    cdj: ['CDJ-3000 manual', 'The player in most clubs. We read its manual.', 'From it: how Cue, slip and loop sizes behave, and that a loop moves along with a beat jump.', 'Open: what the wheel does at the first kick of a loop. The manual doesn’t say.'],
    papers: ['Published papers', 'Laroche and Dolson 1997 and 1999, Driedger and Müller 2016, and work on how the ear hears.', 'From them: how to turn each note so that grains join, why drums get soft, and which faults the ear forgives.', 'Our own part: when a drum is copied as it is, and how the exam weighs the faults.'],
    libs: ['Four libraries', 'Symphonia, rtrb, cpal and egui. All with a free licence.', 'They read music files, carry presses across the line without waiting, talk to the sound card, and draw the window.', 'The engine in the middle uses none of them.'],
    stretchers: ['Bungee, Signalsmith', 'Two good open source libraries for key lock.', 'We built both in, repaired our side of the connection, and gave them the same exam as ours.', 'Ours had the best score, so both are out of the project. They stay better at kicks in a very full mix.'],
  },
  right: { load: 'Loading', press: 'A press', cue: 'Cue and starts', loop: 'Loops', lock: 'Key lock', hand: 'The hand', slip: 'Slip', card: 'Window and card' },
  links: [['mixxx', 'cue'], ['mixxx', 'loop'], ['mixxx', 'hand'], ['opendeck', 'load'], ['opendeck', 'press'], ['opendeck', 'cue'], ['opendeck', 'hand'], ['cdj', 'cue'], ['cdj', 'slip'], ['cdj', 'loop'], ['papers', 'lock'], ['libs', 'load', 'lib'], ['libs', 'press', 'lib'], ['libs', 'card', 'lib'], ['stretchers', 'lock', 'left']],
}

export const STEPS = [
  ['done', 'The test bench', 'Finished and merged.'],
  ['wait', 'Play, Pause and Cue', 'Finished. Waits for you to try it.'],
  ['wait', 'Loops', 'Finished, with your 10 ms blend. Waits for you to try it.'],
  ['doing', 'Tempo and key lock', 'Works. Other agents are trying to break it for the second time.'],
  ['doing', 'Scratching', 'The engine works. It is being joined with step 3.'],
  ['doing', 'Loop sizes, beat jump, nudge, slip', 'Rules, tests and window are written. The engine is being built.'],
  ['todo', 'Faster, and 30 minutes without a fault', 'Not started. It also needs a Raspberry Pi.'],
]
