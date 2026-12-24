//! Plays a script on the buttons and the wheel, as the hands of the owner would.

use crate::script::{Action, Script, Turns};
use deck_core::{Beats, Loaded, Press};
use deck_live::{Nanos, Remote};
use std::sync::Arc;

/// Between two reports of a hand.
const REPORT: Nanos = 1_000_000;

/// A hand that is on the wheel now.
#[derive(Debug, Clone, Copy)]
struct Moving {
    from: Nanos,
    turns: Turns,
    reports: u64,
}

impl Moving {
    /// The time of the next report. The last one is at the end, when the hand lets go.
    fn next(&self) -> Nanos {
        self.from + (self.reports * REPORT).min(self.turns.lasts)
    }

    /// Where the hand is at the next report, and whether that is the last one.
    fn report(&mut self) -> (f64, bool) {
        let after = self.next() - self.from;
        self.reports += 1;
        (self.turns.at(after), after >= self.turns.lasts)
    }
}

/// What comes next.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Next {
    Beats,
    Step,
    Hand,
    Edge,
    Round,
}

/// Gives each action of the script to the deck when its time has come. Each one carries the time of the script, also when
/// it is given a little later.
#[derive(Debug)]
pub struct Feeder {
    script: Arc<Script>,
    loaded: Loaded,
    /// Beats that were found for this track, and when the deck gets them.
    coming: Option<(Nanos, Arc<Beats>)>,
    /// When this round of the script started. `None` before the first one.
    round: Option<Nanos>,
    start: Nanos,
    step: usize,
    /// Play, Cue or a hand came since the last load, so the deck may play.
    started: bool,
    touch: u64,
    hand: Option<Moving>,
    edge: Option<Moving>,
    /// How far the edge had gone before this turn, and with it. It never starts again from 0.
    edge_before: f64,
    edge_now: f64,
}

impl Feeder {
    pub fn new(script: Arc<Script>, loaded: Loaded, start: Nanos) -> Feeder {
        Feeder {
            script,
            loaded,
            coming: None,
            round: None,
            start,
            step: 0,
            started: false,
            touch: 0,
            hand: None,
            edge: None,
            edge_before: 0.0,
            edge_now: 0.0,
        }
    }

    /// From this moment on, the deck has these beats for the track that is on it (rule 23a). When the script loads the
    /// track again, it has them from its start.
    pub fn beats_at(&mut self, when: Nanos, beats: Arc<Beats>) {
        self.coming = Some((when, beats));
    }

    fn next(&self) -> (Nanos, Next) {
        let Some(round) = self.round else {
            return (self.start, Next::Round);
        };
        let beats = self.coming.as_ref().map(|(when, _)| (*when, Next::Beats));
        let step = self.script.steps.get(self.step).map(|step| (round.saturating_add(step.at), Next::Step));
        let hand = self.hand.map(|hand| (hand.next(), Next::Hand));
        let edge = self.edge.map(|edge| (edge.next(), Next::Edge));
        let again = (round.saturating_add(self.script.length), Next::Round);
        [beats, step, hand, edge].into_iter().flatten().fold(again, Ord::min)
    }

    /// When there is something to do again.
    pub fn due(&self) -> Nanos {
        self.next().0
    }

    /// Does everything up to this moment.
    pub fn feed(&mut self, remote: &mut Remote, until: Nanos) {
        loop {
            let (when, next) = self.next();
            if when > until || when == Nanos::MAX {
                return;
            }
            match next {
                Next::Beats => {
                    if let Some((_, beats)) = self.coming.take() {
                        self.loaded.beats = Arc::clone(&beats);
                        remote.press(Press::Beats(beats), when);
                    }
                }
                Next::Step => self.take_step(remote, when),
                Next::Hand => {
                    if let Some(hand) = &mut self.hand {
                        let (gone, last) = hand.report();
                        remote.hand(self.touch, gone, !last, when);
                        if last {
                            self.hand = None;
                        }
                    }
                }
                Next::Edge => {
                    if let Some(edge) = &mut self.edge {
                        let (gone, last) = edge.report();
                        self.edge_now = self.edge_before + gone;
                        remote.nudge(self.edge_now, when);
                        if last {
                            self.edge = None;
                        }
                    }
                }
                Next::Round => self.begin_round(remote, when),
            }
        }
    }

    fn take_step(&mut self, remote: &mut Remote, when: Nanos) {
        let Some(step) = self.script.steps.get(self.step) else {
            return;
        };
        self.step += 1;
        match &step.action {
            Action::Load => self.load(remote, when),
            Action::Press(press) => {
                self.started |= matches!(press, Press::Play | Press::CueDown);
                remote.press(press.clone(), when);
            }
            Action::Scratch(turns) => {
                self.started = true;
                self.touch += 1;
                self.hand = Some(Moving { from: when, turns: *turns, reports: 0 });
            }
            Action::Edge(turns) => {
                self.started = true;
                self.edge_before = self.edge_now;
                self.edge = Some(Moving { from: when, turns: *turns, reports: 0 });
            }
        }
    }

    /// A deck ignores Play right after a load that interrupted another track (rule 22 of `engine/SPEC.md`). The script
    /// means it, so the deck stops first. A tap on Cue stops it, whatever it does.
    fn load(&mut self, remote: &mut Remote, when: Nanos) {
        if std::mem::take(&mut self.started) {
            remote.press(Press::CueDown, when);
            remote.press(Press::CueUp, when);
        }
        remote.press(Press::Load(self.loaded.clone()), when);
        // A hand that stays moves the new track too.
        self.started = self.hand.is_some() || self.edge.is_some();
    }

    /// Everything as at the start: hands off, the switches as in the window, and the track at its beginning.
    fn begin_round(&mut self, remote: &mut Remote, when: Nanos) {
        if let Some(mut hand) = self.hand.take() {
            let (gone, _) = hand.report();
            remote.hand(self.touch, gone, false, when);
        }
        self.edge = None;
        for press in
            [Press::Bend(0.0), Press::Slip(false), Press::Tempo(0.0), Press::KeyLock(true), Press::Quantize(true)]
        {
            remote.press(press, when);
        }
        if !self.script.loads_at_start() {
            self.load(remote, when);
        }
        self.round = Some(when);
        self.step = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::music::Music;
    use crate::options::Options;
    use crate::sound::{deck, frames_to_nanos};
    use deck_core::SILENCE;

    #[test]
    fn each_round_plays_and_sounds_the_same_whatever_came_before() {
        const BLOCK: u64 = 240;
        let options = Options::read(false, ["made-up:5".into()]).unwrap();
        let loaded = Music::open(&options.track, true).unwrap().with_beats(&options, None).unwrap().loaded;
        for end in [
            "",
            "0.3 play",
            "0.3 cue-down",
            "0.3 cue-down\n0.35 cue-up",
            "0.3 play\n0.4 cue-down",
            "0.3 slip on\n0.31 loop 1/32",
            "0.3 scratch 3 200 4",
            "0.3 bend 4\n0.3 tempo 9\n0.3 key-lock off",
            "0.3 load\n0.3 play",
            "0.3 edge 0.1 50 5",
            "0.3 edge 3 50 5",
            "0.49 scratch 3 200 4",
            "0.3 load\n0.35 scratch 3 100 4",
            "0.3 load\n0.35 edge 3 50 5",
            "0.2 scratch 3 100 4\n0.3 load",
            "0.2 edge 3 50 5\n0.3 load",
        ] {
            let script = Script::read(&format!("0 play\n{end}\n0.5 end")).unwrap();
            let (mut remote, mut player, _) = deck(48_000);
            let mut feeder = Feeder::new(Arc::new(script), loaded.clone(), 0);
            let mut sound = vec![SILENCE; 3 * 24_000];
            for (number, out) in sound.chunks_mut(BLOCK as usize).enumerate() {
                let now = frames_to_nanos(number as u64 * BLOCK, 48_000);
                feeder.feed(&mut remote, now);
                player.fill(out, Some(now + frames_to_nanos(BLOCK, 48_000)), || now);
            }
            // The end of the round before can still be heard for a moment.
            let rounds: Vec<_> = sound.chunks(24_000).map(|round| &round[2400..]).collect();
            assert!(rounds[0].iter().any(|frame| frame[0].abs() > 0.05), "{end:?} is silent");
            assert!(rounds[0] == rounds[1] && rounds[1] == rounds[2], "{end:?}");
        }
    }
}
