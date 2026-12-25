//! The controls. In the box they are knobs and sliders that somebody reads all the time. Here they are lines of text.
//!
//! The mixer asks `where N` when somebody connects, and after each standstill. The answer is one `turn` for each control
//! that a hand has ever moved, and then `ready N`. One that is left out stays where this mixer last had it. Until then, the
//! card gets silence. At any time:
//!
//! - `turn NAME VALUE` moves one control, such as `turn Slider(A) 0.5`. The names are those of [`Control`];
//! - `pull A` ends the connection of a player;
//! - `card out` takes the pretend card away, and its driver says so. `card stalls` does it without a word. `card in` brings
//!   it back;
//! - `look N` is answered with one line of JSON, in which `answer` is N.

use crate::card::{OUT, STALLED, THERE, Told};
use crate::clock::Clock;
use crate::input::Line;
use mixer_core::Control;
use mixer_live::{Nanos, Shared, View, Watch};
use std::fmt::Write as _;
use std::io::{ErrorKind, Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

/// The longest line that anybody needs.
const LONGEST: usize = 200;
/// How long it waits for a line before it looks whether somebody else is there.
const TURN: Duration = Duration::from_millis(2);

/// What the card and the controls tell each other.
#[derive(Debug, Default)]
pub struct Known {
    woke: AtomicU64,
    at: AtomicU64,
}

impl Known {
    /// The card needs to know where the controls are after this moment.
    pub fn ask(&self, woke: Nanos) {
        self.woke.store(woke, Ordering::Release);
    }

    fn asked(&self) -> Nanos {
        self.woke.load(Ordering::Acquire)
    }

    /// The controls are where the hands had them at this moment, or later. 0 as long as nobody has said it.
    pub fn at(&self) -> Nanos {
        self.at.load(Ordering::Acquire)
    }

    fn set(&self, moment: Nanos) {
        self.at.store(moment, Ordering::Release);
    }
}

/// What everybody may read about the mixer, in its own words. `open` is [`Told::open`]. The card can change it at any moment,
/// so whoever needs it for something else too looks once.
pub fn says(view: &View, open: bool) -> Vec<String> {
    if open { view.says() } else { vec!["The outputs are closed until the controls have said where they are.".into()] }
}

pub struct Hands {
    pub shared: Arc<Shared>,
    pub known: Arc<Known>,
    pub told: Arc<Told>,
    pub lines: [Arc<Line>; 2],
    pub not_saved: Arc<AtomicU64>,
    pub clock: Clock,
}

fn control(name: &str) -> Option<Control> {
    Control::ALL.into_iter().find(|control| format!("{control:?}").eq_ignore_ascii_case(name))
}

/// Whoever connected last, when somebody did. The listener doesn't wait.
fn newest(at: &UnixListener) -> Option<UnixStream> {
    let mut last = None;
    while let Ok((stream, _)) = at.accept() {
        last = Some(stream);
    }
    last.filter(|stream| {
        // It never waits long for one of them, because another one could come with newer hands.
        stream.set_nonblocking(false).is_ok()
            && stream.set_read_timeout(Some(TURN)).is_ok()
            && stream.set_write_timeout(Some(TURN * 50)).is_ok()
    })
}

impl Hands {
    /// Whoever connected last has the hands on the controls. When that connection ends, everything stays where it is.
    pub fn listen(&self, at: &UnixListener) {
        let (mut watch, mut number, mut next) = (Watch::default(), 0, None);
        loop {
            match next.take().or_else(|| newest(at)) {
                Some(stream) => next = self.serve(stream, at, &mut number, &mut watch),
                None => std::thread::sleep(TURN),
            }
        }
    }

    /// Until this connection ends, or until somebody else comes, who is given back.
    fn serve(
        &self,
        mut stream: UnixStream,
        at: &UnixListener,
        number: &mut u64,
        watch: &mut Watch,
    ) -> Option<UnixStream> {
        let (mut text, mut some) = (Vec::new(), [0; 4096]);
        let mut asked: Option<Nanos> = None;
        loop {
            if let Some(newer) = newest(at) {
                return Some(newer);
            }
            let question = match asked.filter(|moment| *moment > self.known.asked()) {
                Some(moment) => moment,
                None => {
                    // The time from before the question. What the answer says is newer.
                    let moment = self.clock.now();
                    *number += 1;
                    stream.write_all(format!("where {number}\n").as_bytes()).ok()?;
                    asked = Some(moment);
                    moment
                }
            };
            match stream.read(&mut some) {
                Ok(0) => return None,
                Ok(count) => text.extend(some.iter().take(count)),
                Err(err)
                    if matches!(err.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted) =>
                {
                    continue;
                }
                Err(_) => return None,
            }
            while let Some(end) = text.iter().position(|byte| *byte == b'\n') {
                let line: Vec<u8> = text.drain(..=end).collect();
                let line = String::from_utf8_lossy(&line);
                let answer = match self.act(line.trim(), (*number, question), watch) {
                    Ok(None) => continue,
                    Ok(Some(answer)) => answer,
                    Err(why) => format!("{{\"error\": {why:?}}}"),
                };
                stream.write_all(format!("{answer}\n").as_bytes()).ok()?;
            }
            if text.len() > LONGEST {
                return None;
            }
        }
    }

    /// `question` is the number of the last one, and when it was asked.
    fn act(&self, line: &str, question: (u64, Nanos), watch: &mut Watch) -> Result<Option<String>, String> {
        let words: Vec<&str> = line.split_whitespace().collect();
        match words.as_slice() {
            ["turn", name, value] => {
                let control = control(name).ok_or_else(|| format!("there is no control {name}"))?;
                let value = value.parse::<f32>().ok().filter(|value| value.is_finite());
                self.shared.turn(control, value.ok_or("a control needs a number")?);
                Ok(None)
            }
            ["ready", number] => {
                // An answer to an older question can be older than the standstill.
                if number.parse() == Ok(question.0) {
                    self.known.set(question.1);
                }
                Ok(None)
            }
            ["pull", name] => {
                let [a, b] = &self.lines;
                match *name {
                    "A" => a.pull(),
                    "B" => b.pull(),
                    _ => return Err("there are only A and B".into()),
                }
                Ok(None)
            }
            ["card", what] => {
                let card = match *what {
                    "in" => THERE,
                    "out" => OUT,
                    "stalls" => STALLED,
                    _ => return Err("the card can be in, out or stalls".into()),
                };
                self.told.card.store(card, Ordering::Relaxed);
                Ok(None)
            }
            ["look", number] => {
                let number: u64 = number.parse().map_err(|_| "look needs a number")?;
                let now = self.clock.now();
                Ok(Some(self.json(number, &self.shared.look(watch, now), now)))
            }
            _ => Err("it can be turn, ready, pull, card or look".into()),
        }
    }

    fn json(&self, answer: u64, view: &View, now: Nanos) -> String {
        // The card raises `overslept` first. So nobody reads that a block is missing and not yet why.
        let of = |count: &AtomicU64| count.load(Ordering::Acquire);
        let (late, left_out) = (of(&self.told.late), of(&self.told.left_out));
        let open = self.told.open.load(Ordering::Relaxed);
        let mut text = format!(
            "{{\"answer\": {answer}, \"now\": {now}, \"open\": {open}, \"card\": \"{}\", \"losses\": {}, \"blocks\": {}, \"late\": {late}, \"left_out\": {left_out}, \
             \"overslept\": {}, \"closed\": {}, \"not_saved\": {}, \"players\": [",
            view.card,
            view.losses,
            self.shared.blocks(),
            of(&self.told.overslept),
            of(&self.told.closed),
            of(&self.not_saved)
        );
        for (i, (seen, line)) in view.players.iter().zip(&self.lines).enumerate() {
            let _ = write!(
                text,
                "{}{{\"state\": \"{}\", \"reserve\": {:.1}, \"line\": {}, \"ppm\": {:.1}, \"stops\": {}, \
                 \"connections\": {}, \"jumps\": {}}}",
                if i > 0 { ", " } else { "" },
                seen.state,
                seen.reserve,
                seen.line,
                seen.ppm,
                seen.stops,
                of(&line.connections),
                of(&line.jumps)
            );
        }
        let levels = view.levels.map_or("null".into(), |levels| format!("{levels:.4?}"));
        // The sentences are ours, and Rust writes such text as JSON does.
        let _ = write!(text, "], \"levels\": {levels}, \"says\": {:?}}}", says(view, open));
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mixer_core::Channel;
    use std::sync::atomic::AtomicBool;

    #[test]
    fn every_control_has_a_name() {
        for one in Control::ALL {
            assert_eq!(control(&format!("{one:?}")), Some(one));
        }
        assert_eq!(control("slider(b)"), Some(Control::Slider(Channel::B)));
        assert_eq!((control("Slider"), control("")), (None, None));
    }
    /// A connection to the controls, and what it reads.
    struct Person(UnixStream);

    impl Person {
        fn says(&mut self, line: &str) {
            self.0.write_all(line.as_bytes()).unwrap();
        }

        fn reads(&mut self) -> String {
            let mut some = [0; 4096];
            let count = self.0.read(&mut some).unwrap();
            String::from_utf8_lossy(&some[..count]).into_owned()
        }
    }

    /// The card opens and closes the outputs at any moment, also in the middle of an answer.
    #[test]
    fn one_answer_never_says_two_things() {
        let blocks = mixer_live::Blocks { piece: 256, card: 128, late: 480 };
        let source = || mixer_live::Source::Own(Box::new(mixer_live::input(48_000, blocks).1));
        let mixer = mixer_live::LiveMixer::new(48_000, [source(), source()]);
        let hands = Hands {
            shared: mixer.shared(),
            known: Arc::default(),
            told: Arc::default(),
            lines: Default::default(),
            not_saved: Arc::default(),
            clock: Clock::start(),
        };
        let (over, view) = (AtomicBool::new(false), hands.shared.look(&mut Watch::default(), 0));
        let seen = std::thread::scope(|scope| {
            scope.spawn(|| {
                while !over.load(Ordering::Relaxed) {
                    hands.told.open.fetch_not(Ordering::Relaxed);
                }
            });
            let mut seen = [0; 2];
            for _ in 0..50_000 {
                let text = hands.json(1, &view, 0);
                let open = text.contains("\"open\": true");
                if open == text.contains("The outputs are closed") {
                    over.store(true, Ordering::Relaxed);
                    panic!("{text}");
                }
                seen[usize::from(open)] += 1;
            }
            over.store(true, Ordering::Relaxed);
            seen
        });
        assert!(seen.iter().all(|count| *count > 0), "it was always the same: {seen:?}");
    }

    #[test]
    fn only_the_newest_hands_and_a_new_answer_count() {
        let path = std::env::temp_dir().join(format!("deck-hands-{}", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let at = UnixListener::bind(&path).unwrap();
        at.set_nonblocking(true).unwrap();
        let connect = || {
            let stream = UnixStream::connect(&path).unwrap();
            stream.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
            Person(stream)
        };
        let blocks = mixer_live::Blocks { piece: 256, card: 128, late: 480 };
        let source = || mixer_live::Source::Own(Box::new(mixer_live::input(48_000, blocks).1));
        let mixer = mixer_live::LiveMixer::new(48_000, [source(), source()]);
        let known = Arc::new(Known::default());
        let hands = Hands {
            shared: mixer.shared(),
            known: Arc::clone(&known),
            told: Arc::default(),
            lines: Default::default(),
            not_saved: Arc::default(),
            clock: Clock::start(),
        };
        let clock = hands.clock;
        std::thread::spawn(move || hands.listen(&at));

        let mut first = connect();
        assert_eq!(first.reads(), "where 1\n");
        assert_eq!(known.at(), 0, "nobody has answered yet");
        // The answer to `look` comes after everything before it was read.
        first.says("turn Slider(A) 1\nready 1\nlook 7\n");
        assert!(first.reads().starts_with("{\"answer\": 7, "));
        let before = known.at();
        assert!(before > 0);

        // The mixer stood still. An answer from before doesn't count.
        let woke = clock.now();
        known.ask(woke);
        assert_eq!(first.reads(), "where 2\n");
        first.says("ready 1\nlook 8\n");
        assert!(first.reads().starts_with("{\"answer\": 8, "));
        assert_eq!(known.at(), before);

        // The first one is frozen and says nothing more. Somebody else takes the controls.
        let mut second = connect();
        assert_eq!(second.reads(), "where 3\n");
        assert_eq!(known.at(), before);
        second.says("turn Slider(A) 0\nready 3\nlook 9\n");
        assert!(second.reads().starts_with("{\"answer\": 9, "));
        assert!(known.at() > woke);
        assert_eq!(first.0.read(&mut [0; 8]).unwrap(), 0, "the first one has lost its connection");
        std::fs::remove_file(&path).unwrap();
    }
}
