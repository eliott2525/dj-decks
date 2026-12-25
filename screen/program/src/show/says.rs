//! What the screen says when something goes wrong, for a moment or for as long as it is true. There is one place for it, so
//! these wait for each other: the time of a message only counts while somebody can read it (rules M1 to M5 of
//! `../../../SPEC.md`).
use crate::clock::{Nanos, SECOND};
use deck_catalogue::{Song, Source, SourceKind};
use deck_face::parts::{source_says, what_it_is};
use std::sync::Arc;

/// So long a message can be read, when nothing else is wrong.
const READ: Nanos = 4 * SECOND;
/// One that isn't true any more goes away. But not before it could be read for this long.
const AT_LEAST: Nanos = 2 * SECOND;
/// A stick that was pulled out breaks a reading off, and its news comes within this time.
pub const BROKE_OFF: Nanos = 3 * SECOND;
/// While the button board is gone.
const NO_BUTTONS: &str = "The buttons don’t answer";

/// Beside `Loading`, for as long as a song waits for memory.
const NO_ROOM: &str = "Waits for room in the memory";

/// The dark part of the waveform says how much of it is there (rule W18).
const ONLY_A_PART: &str = "Only a part of this file can be read";

/// What it is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum About {
    /// Something that went wrong once with the button board.
    Fault,
    /// The button board is gone.
    Buttons,
    /// The stick, the folder or the other player.
    Source,
    /// The track on the deck.
    Track,
    /// A song that should come, and doesn't.
    Waits,
}

/// What a song that should come waits for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Waits {
    /// The source is there, and gives nothing.
    Source,
    /// The songs before it still fill the memory (rule D12).
    Memory,
}

/// How long words were on the screen.
#[derive(Debug, Clone, Copy, Default)]
struct Read {
    long: Nanos,
    /// They are on the picture of this moment.
    since: Option<Nanos>,
}

impl Read {
    fn until(&mut self, now: Nanos) -> Nanos {
        self.long += self.since.take().map_or(0, |since| now.saturating_sub(since));
        self.long
    }
}

struct Note {
    about: About,
    words: Arc<str>,
    read: Read,
    /// It goes when it could be read for so long. `None`: it stays, because it is still true.
    ends: Option<Nanos>,
}

/// A song that can't be played now.
struct Refused {
    song: Song,
    words: Arc<str>,
    read: Read,
    at: Nanos,
}

/// The source went, and what was said about it.
struct Went {
    at: Nanos,
    words: String,
}

/// Where the hands and the eyes of the DJ are.
#[derive(Debug, Clone, Copy)]
pub struct Eyes {
    /// The screen says in another place what is wrong with the source, for as long as it is true.
    pub source_elsewhere: bool,
    /// A question stands in front of everything.
    pub asked: bool,
}

#[derive(Default)]
pub struct Says {
    refused: Option<Refused>,
    notes: Vec<Note>,
    went: Option<Went>,
    waits: Option<Waits>,
    source_elsewhere: bool,
}

impl Says {
    /// Something went wrong with the button board.
    pub fn fault(&mut self, words: &str) {
        self.say(About::Fault, &words.replace('\'', "’"), Some(READ));
    }

    pub fn buttons(&mut self, there: bool) {
        if there { self.over(About::Buttons) } else { self.say(About::Buttons, NO_BUTTONS, None) }
    }

    fn say(&mut self, about: About, words: &str, ends: Option<Nanos>) {
        let alone = self.notes.len() == 1;
        match self.notes.iter_mut().find(|note| *note.words == *words) {
            Some(note) => {
                note.ends = ends;
                // Said again. When others wait, it had its time.
                if alone {
                    note.read.long = 0;
                }
            }
            None => self.notes.push(Note { about, words: words.into(), read: Read::default(), ends }),
        }
    }

    /// It isn't true any more.
    fn over(&mut self, about: About) {
        for note in self.notes.iter_mut().filter(|note| note.about == about) {
            note.ends = Some(AT_LEAST);
        }
    }

    /// The source is another one, or it goes better or worse.
    pub fn source(&mut self, source: &Source, now: Nanos) {
        if !(source.is_away() || matches!(source, Source::Unreadable { .. })) {
            return self.over(About::Source);
        }
        let Some((words, _)) = source_says(source, 0) else { return };
        self.say(About::Source, &words, Some(READ));
        if source.is_away() {
            // A reading that it broke off can have said so before anybody knew why.
            if let Some(refused) = self.refused.as_mut().filter(|refused| now.saturating_sub(refused.at) < BROKE_OFF) {
                (refused.words, refused.read) = (not_loaded(&words), Read::default());
            }
            self.went = Some(Went { at: now, words });
        }
    }

    /// Why a song that should come doesn't.
    pub fn waits(&mut self, waits: Option<Waits>, source: &Source) {
        if waits == self.waits {
            return;
        }
        self.waits = waits;
        self.over(About::Waits);
        let from = source.named().map(|(_, kind)| format!("Nothing comes from {}", what_it_is(kind)));
        let words = match waits {
            Some(Waits::Source) => from,
            Some(Waits::Memory) => Some(NO_ROOM.into()),
            None => None,
        };
        if let Some(words) = words {
            self.say(About::Waits, &words, None);
        }
    }

    /// The file of the track on the deck is damaged: the reader came to an end before it should.
    pub fn only_a_part(&mut self) {
        self.say(About::Track, ONLY_A_PART, Some(READ));
    }

    /// This song was chosen at `chosen`, and can't be played. `why` comes from whoever tried.
    pub fn refuse(&mut self, song: Song, why: &str, chosen: Nanos, source: &Source, now: Nanos) {
        let went = self.went.as_ref().filter(|went| source.is_away() || went.at >= chosen);
        let words = went.map_or_else(|| reason(why, source), |went| not_loaded(&went.words));
        self.refused = Some(Refused { song, words, read: Read::default(), at: now });
    }

    /// Another song was chosen.
    pub fn chosen(&mut self) {
        self.refused = None;
    }

    pub fn refused(&self) -> Option<(&Song, &Arc<str>)> {
        self.refused.as_ref().map(|refused| (&refused.song, &refused.words))
    }

    /// What stands on the screen beside the song. A song that can't be played comes first: a hand has just asked for it.
    /// What is true for longer comes last, because it is still there afterwards.
    pub fn now(&self) -> Option<&Arc<str>> {
        self.turn().map(|i| &self.notes[i].words)
    }

    fn turn(&self) -> Option<usize> {
        let can = |note: &Note| !(note.about == About::Source && self.source_elsewhere);
        let moment = self.notes.iter().position(|note| note.ends.is_some() && can(note));
        moment.or_else(|| self.notes.iter().position(can)).filter(|_| self.refused.is_none())
    }

    /// How many messages still wait for their turn, for a test.
    pub fn waiting(&self) -> usize {
        self.notes.len() - usize::from(self.turn().is_some())
    }

    /// A picture of this moment comes next. What could be read for long enough goes away, and what stands on this picture is
    /// being read from now on.
    pub fn picture(&mut self, now: Nanos, eyes: Eyes) {
        self.source_elsewhere = eyes.source_elsewhere;
        self.refused.take_if(|refused| refused.read.until(now) >= READ);
        self.notes.retain_mut(|note| {
            let read = note.read.until(now);
            note.ends.is_none_or(|ends| read < ends)
        });
        if eyes.asked {
            return;
        }
        if let Some(refused) = &mut self.refused {
            refused.read.since = Some(now);
        }
        let turn = self.turn();
        for (i, note) in self.notes.iter_mut().enumerate() {
            if Some(i) == turn || note.about == About::Source && eyes.source_elsewhere {
                note.read.since = Some(now);
            }
        }
    }
}

/// The file isn't to blame: `Not loaded: the stick was pulled out`.
fn not_loaded(source: &str) -> Arc<str> {
    let mut words = source.to_owned();
    // `Player 1` is a name.
    if !words.starts_with("Player")
        && let Some(first) = words.get_mut(..1)
    {
        first.make_ascii_lowercase();
    }
    format!("Not loaded: {words}").into()
}

/// Why a song can't be played, in one line that a DJ understands. What the reader says is for whoever builds the player: it
/// goes to the log. Words that are new here only leave the reason out.
fn reason(why: &str, source: &Source) -> Arc<str> {
    let has = |part: &str| why.contains(part);
    let number =
        |after: &str| why.split(after).nth(1).and_then(|rest| rest.split_whitespace().next()).map(str::to_owned);
    if let Some((_, SourceKind::Player(player))) = source.named()
        && has("the other player can't be reached")
    {
        return not_loaded(&format!("Player {player} doesn’t answer"));
    }
    if has("isn't there any more") || has("No such file") || has("doesn't have it") {
        return "This file isn’t there any more".into();
    }
    if has("still fill the memory") {
        return "Not loaded: the memory is still full".into();
    }
    if has("no room for more work") {
        return "Not loaded: the player is too busy".into();
    }
    let because = if let Some(kind) = why.strip_prefix("unsupported audio format: ") {
        format!("it is {}", kind.replace('\'', "’"))
    } else if has("not a supported audio file") {
        "unknown kind of file".into()
    } else if has("contains no audio") {
        "there is no sound in it".into()
    } else if has("isn't complete") {
        "it isn’t complete".into()
    } else if let Some(minutes) = number("t is ").filter(|_| has("minutes long")) {
        format!("{minutes} minutes is too long")
    } else if has("samples a second") || has(" GB") {
        "it is damaged".into()
    } else if has("cannot read file") {
        return "This file can’t be read".into();
    } else {
        return "This file can’t be played".into();
    };
    format!("This file can’t be played: {because}").into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    /// Whatever happens in whatever order: each message could be read for long enough before it went, and at last nothing is
    /// left.
    #[test]
    fn no_message_goes_before_it_could_be_read() {
        for seed in 1..=400_u64 {
            let mut dice = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15);
            let mut roll = move |sides: u64| {
                dice ^= dice << 13;
                dice ^= dice >> 7;
                dice ^= dice << 17;
                dice % sides
            };
            let kind = SourceKind::Player(1);
            let (mut says, mut now) = (Says::default(), SECOND);
            let mut eyes = Eyes { source_elsewhere: false, asked: false };
            // How long each could be read since it was said, and how long it must be.
            let mut read: HashMap<Arc<str>, (Nanos, Nanos)> = HashMap::new();
            let frame = SECOND / 60;
            for i in 0..7200 {
                now += frame;
                // Two minutes, and nothing new happens in the second one.
                if i < 3600 && roll(40) == 0 {
                    let mut must = |words: &str, long| {
                        read.entry(words.into()).or_insert((0, long)).1 = long;
                    };
                    match roll(9) {
                        n @ 0..3 => {
                            says.fault(["A", "B", "C"][n as usize]);
                            must(["A", "B", "C"][n as usize], READ);
                        }
                        3 => {
                            says.buttons(false);
                            must(NO_BUTTONS, AT_LEAST);
                        }
                        4 => says.buttons(true),
                        5 => {
                            says.source(&Source::Silent { name: "S".into(), kind }, now);
                            must("Player 1 doesn’t answer", AT_LEAST);
                        }
                        6 => says.source(&Source::Ready { name: "S".into(), kind }, now),
                        7 => eyes = Eyes { source_elsewhere: roll(3) == 0, asked: roll(5) == 0 },
                        _ => says.refuse(Song::default(), "", now, &Source::Ready { name: "S".into(), kind }, now),
                    }
                }
                if i == 3600 {
                    says.buttons(true);
                    eyes = Eyes { source_elsewhere: false, asked: false };
                }
                says.picture(now, eyes);
                let left: Vec<_> = says.notes.iter().map(|note| note.words.clone()).collect();
                read.retain(|words, (long, must)| {
                    let there = left.contains(words);
                    assert!(there || *long + 2 * frame >= *must, "{seed}, {i}: '{words}' for {long} of {must}");
                    there
                });
                if eyes.asked {
                    continue;
                }
                if eyes.source_elsewhere
                    && let Some((long, _)) = read.get_mut("Player 1 doesn’t answer")
                {
                    *long += frame;
                }
                if let Some((long, _)) = says.now().and_then(|words| read.get_mut(words)) {
                    *long += frame;
                }
            }
            assert!(says.refused.is_none() && says.notes.is_empty(), "{seed}: something stays for ever");
        }
    }

    #[test]
    fn a_reason_is_short_and_blames_the_right_one() {
        let kind = SourceKind::Player(1);
        let source = Source::Ready { name: "A".into(), kind };
        for (why, words) in [
            ("unsupported audio format: HE-AAC", "This file can’t be played: it is HE-AAC"),
            (
                "It is 192 minutes long, and this computer has no room for that.",
                "This file can’t be played: 192 minutes is too long",
            ),
            ("cannot read file: Input/output error (os error 5)", "This file can’t be read"),
            ("cannot read file: No such file or directory (os error 2)", "This file isn’t there any more"),
            (
                "cannot read file: the other player can't be reached: no cable is in",
                "Not loaded: Player 1 doesn’t answer",
            ),
            // The words of `deck-load`, after a minute.
            ("the songs before it still fill the memory of this computer", "Not loaded: the memory is still full"),
            ("something that nobody has thought of", "This file can’t be played"),
        ] {
            assert_eq!(&*reason(why, &source), words);
        }
        assert_eq!(&*not_loaded("The stick was pulled out"), "Not loaded: the stick was pulled out");
    }
}
