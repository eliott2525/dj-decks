//! What is left of a run: one line for each second and for each change. A person can read it, and a program can too: every
//! line is `seconds`, a word that says what kind of line it is, and then either `name=value` pairs or a sentence.

use crate::card::Facts;
use crate::measure::Sound;
use crate::tone::PITCHES;
use crate::worker::{Playing, Window};
use crate::{FOUR, Nanos, db};
use std::io::Write;

pub struct Log {
    to: Box<dyn Write>,
    began: Option<Nanos>,
    now: Nanos,
    last: Option<Window>,
    windows: u64,
    failed: bool,
}

const WHAT: &str = "\
# seconds, then what the line is about:
#   state   once a second and at each change. The levels of in, out and at are in dB, and 0 is a wave as large as possible.
#           card      what the mixer says about the card
#           losses    how often the card was away and came back
#           blocks    blocks that were made
#           short     frames that the card asked for and didn't bring
#           full      numbers at full volume that came in, for inputs 1 to 4
#           gaps      gaps that the driver reported. A gap in one direction stops both, so this can't say which one it was
#           pause     the longest pause between two blocks since the last line, in milliseconds
#           playing   what this program plays
#           in, peak  how loud inputs 1 to 4 are, and their largest number
#           at        the note alone on inputs 1 to 4, at PITCH Hz
#           out       how loud the numbers for outputs 1 to 4 are
#           missed    measurements and frames that were lost because this program was too slow. They should be 0
#   says    a sentence for the person
#   answer  what the person typed
#   result  yes, NO or not done";

fn list(x: impl IntoIterator<Item = String>) -> String {
    x.into_iter().collect::<Vec<_>>().join(",")
}

fn levels(sounds: &[Sound; FOUR], what: impl Fn(&Sound) -> f32) -> String {
    list(sounds.iter().map(|s| format!("{:.1}", db(what(s).into()))))
}

impl Log {
    pub fn new(to: Box<dyn Write>) -> Self {
        let mut it = Self { to, began: None, now: 0, last: None, windows: 0, failed: false };
        it.put(&WHAT.replace("PITCH", &list(PITCHES.map(|p| p.to_string())).replace(',', " and at (other=) ")));
        it
    }

    /// Whether something couldn't be written. The checks go on, and say it.
    pub fn failed(&self) -> bool {
        self.failed
    }

    fn put(&mut self, line: &str) {
        self.failed |= writeln!(self.to, "{line}").and_then(|()| self.to.flush()).is_err();
    }

    fn seconds(&self) -> f64 {
        self.now.saturating_sub(self.began.unwrap_or(self.now)) as f64 / 1e9
    }

    pub fn note(&mut self, kind: &str, text: &str) {
        for line in text.lines().filter(|l| !l.trim().is_empty()) {
            self.put(&format!("{:9.1}  {kind:<7} {}", self.seconds(), line.trim_end()));
        }
    }

    pub fn card(&mut self, facts: &Facts) {
        let what = if facts.other { "NOT THE REAL ONE, only for a test: " } else { "" };
        self.note("card", &format!("{what}{facts}"));
    }

    pub fn window(&mut self, w: &Window) {
        self.began.get_or_insert(w.now);
        self.now = w.now;
        self.windows += 1;
        let changed = self.last.is_none_or(|l| {
            let same = |w: &Window| (w.view.card, w.view.losses, w.view.full, w.view.outs, w.short, w.gaps, w.refused);
            same(&l) != same(w) || l.playing != w.playing || w.too_loud || w.missed != l.missed
        });
        // A pause that is hidden in a window without a line would be lost, so it stays until the next line.
        let mut w = *w;
        if !changed && self.windows % 2 == 1 {
            self.last = Some(w);
            return;
        }
        if let Some(last) = self.last.filter(|_| !changed) {
            w.pause = w.pause.max(last.pause);
        }
        self.last = Some(w);
        let playing = match w.playing {
            Playing::Nothing => "nothing".into(),
            Playing::Note(n) => format!("note{n}"),
            Playing::Mixer => "mixer".into(),
            Playing::Changing => "changing".into(),
        };
        let mut line = format!(
            "card={} losses={} outs={} blocks={} short={} full={} gaps={} pause={:.1} playing={playing} in={} peak={} at={} \
             other={} out={} missed={},{}",
            w.view.card,
            w.view.losses,
            w.view.outs,
            w.blocks,
            w.short,
            list(w.view.full.map(|x| x.to_string())),
            w.gaps,
            w.pause as f64 / 1e6,
            levels(&w.ins, |s| s.loud),
            levels(&w.ins, |s| s.peak),
            levels(&w.ins, |s| s.at[0]),
            levels(&w.ins, |s| s.at[1]),
            levels(&w.outs, |s| s.loud),
            w.missed,
            w.unwritten,
        );
        if let Some(refused) = w.refused {
            line += &format!(" CLOSED: {refused}");
        }
        if w.too_loud {
            line += " ENDED: an input was far too loud";
        }
        self.note("state", &line);
    }
}
