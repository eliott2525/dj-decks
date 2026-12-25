use std::fmt::Write as _;

use board_message::{Counts, News, Reader, SIZE, VERSION, mixer};

use crate::words;

/// One thing that happened at the player's end of the cable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Line {
    /// The player can listen to the board from now on.
    Opened,
    Message([u8; SIZE]),
    /// The cable is out.
    Closed,
    /// Nothing more was recorded.
    End,
}

/// What came over the cable, with the time of each thing in microseconds. As a file it is plain text, see `../SPEC.md`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tape {
    pub title: String,
    pub about: String,
    /// The hands were pretended, and no board was used.
    pub simulated: bool,
    pub lines: Vec<(u64, Line)>,
}

impl Tape {
    pub fn write(&self) -> String {
        let hands = if self.simulated { "SIMULATED: pretended hands, no real board" } else { "a real board" };
        let mut out = format!("board-tape 1\ntitle {}\nabout {}\nhands {hands}\n", self.title, self.about);
        for (at, line) in &self.lines {
            let _ = match line {
                Line::Opened => writeln!(out, "{at} opened"),
                Line::Closed => writeln!(out, "{at} closed"),
                Line::End => writeln!(out, "{at} end"),
                Line::Message(bytes) => {
                    let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
                    writeln!(out, "{at} message {hex}")
                }
            };
        }
        out
    }

    pub fn read(text: &str) -> Result<Tape, String> {
        let mut lines = text.lines();
        let mut head = |word: &str| {
            let line = lines.next().unwrap_or_default();
            line.strip_prefix(word)
                .map(|rest| rest.trim().to_string())
                .ok_or(format!("a line with `{word}` is missing"))
        };
        if head("board-tape")? != "1" {
            return Err("this tape has another version".into());
        }
        let (title, about, hands) = (head("title")?, head("about")?, head("hands")?);
        let mut tape = Tape { title, about, simulated: hands.starts_with("SIMULATED"), lines: Vec::new() };
        for (i, text) in lines.enumerate() {
            let wrong = || format!("line {} can't be read: {text}", i + 5);
            let mut words = text.split_whitespace();
            let at = words.next().and_then(|w| w.parse().ok()).ok_or_else(wrong)?;
            let line = match (words.next(), words.next()) {
                (Some("opened"), None) => Line::Opened,
                (Some("closed"), None) => Line::Closed,
                (Some("end"), None) => Line::End,
                (Some("message"), Some(hex)) => Line::Message(bytes(hex).ok_or_else(wrong)?),
                _ => return Err(wrong()),
            };
            if tape.lines.last().is_some_and(|(before, _)| *before > at) {
                return Err(format!("line {} is earlier than the one before", i + 5));
            }
            tape.lines.push((at, line));
        }
        Ok(tape)
    }

    /// Is this the mixer's board? One cable belongs to one board, so its first message says it for the whole tape.
    pub fn is_mixer(&self) -> bool {
        let kinds = self
            .lines
            .iter()
            .filter_map(|(_, line)| if let Line::Message(bytes) = line { Some(bytes[0]) } else { None });
        kinds.into_iter().find(|kind| [VERSION, mixer::KIND].contains(kind)) == Some(mixer::KIND)
    }

    /// All news of the tape, from the reader of its own board, and what that reader counted.
    pub fn tell(&self) -> (Vec<Told>, Counts) {
        if self.is_mixer() { tell(&self.lines, mixer::Reader::new()) } else { tell(&self.lines, Reader::new()) }
    }
}

/// One news in words, whichever board it came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Told {
    /// When it was told.
    pub at: u64,
    /// When the button moved, if it is about one.
    pub made: Option<u64>,
    /// For the files next to the tapes.
    pub line: String,
    /// For a person.
    pub story: String,
}

fn tell<R: Listen>(lines: &[(u64, Line)], mut reader: R) -> (Vec<Told>, Counts) {
    let mut all = Vec::new();
    play(lines, &mut reader, &mut |at, news| all.push(R::words(at, &news)));
    (all, reader.counts())
}

/// The readers of both boards are used in the same way.
pub trait Listen {
    type News;
    fn opened(&mut self, now: u64, news: &mut impl FnMut(Self::News));
    fn closed(&mut self, now: u64, news: &mut impl FnMut(Self::News));
    fn quiet(&mut self, now: u64, news: &mut impl FnMut(Self::News));
    fn take(&mut self, now: u64, bytes: &[u8], news: &mut impl FnMut(Self::News));
    fn counts(&self) -> Counts;
    fn words(at: u64, news: &Self::News) -> Told;
}

macro_rules! listen {
    ($reader:ty, $news:ident, $words:expr) => {
        impl Listen for $reader {
            type News = $news;
            fn opened(&mut self, now: u64, news: &mut impl FnMut($news)) {
                <$reader>::opened(self, now, news);
            }
            fn closed(&mut self, now: u64, news: &mut impl FnMut($news)) {
                <$reader>::closed(self, now, news);
            }
            fn quiet(&mut self, now: u64, news: &mut impl FnMut($news)) {
                <$reader>::quiet(self, now, news);
            }
            fn take(&mut self, now: u64, bytes: &[u8], news: &mut impl FnMut($news)) {
                <$reader>::take(self, now, bytes, news);
            }
            fn counts(&self) -> Counts {
                <$reader>::counts(self)
            }
            fn words(at: u64, news: &$news) -> Told {
                $words(at, news)
            }
        }
    };
}

use mixer::News as MixerNews;
listen!(Reader, News, words::told);
listen!(mixer::Reader, MixerNews, crate::mixer::told);

fn bytes(hex: &str) -> Option<[u8; SIZE]> {
    let mut out = [0; SIZE];
    if !hex.is_ascii() || hex.len() != 2 * SIZE {
        return None;
    }
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).ok()?;
    }
    Some(out)
}

/// Gives the lines to a reader as the player and the mixer do: when nothing comes, it says so every 20 ms.
pub fn play<R: Listen>(lines: &[(u64, Line)], reader: &mut R, news: &mut impl FnMut(u64, R::News)) {
    let mut last = lines.first().map_or(0, |(at, _)| *at);
    for (at, line) in lines {
        while last + 20_000 < *at {
            last += 20_000;
            reader.quiet(last, &mut |n| news(last, n));
        }
        last = *at;
        let mut tell = |n| news(*at, n);
        match line {
            Line::Opened => reader.opened(*at, &mut tell),
            Line::Closed => reader.closed(*at, &mut tell),
            Line::Message(bytes) => reader.take(*at, bytes, &mut tell),
            Line::End => {}
        }
    }
}
