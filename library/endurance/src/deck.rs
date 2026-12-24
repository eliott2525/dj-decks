//! Two real decks that get the same presses at the same moments of a pretend clock. The **real** one plays what the
//! decoder reads from the stick. Its **twin** plays the same songs from memory, and never hears of a stick. Each number
//! that comes out must be the same.
//!
//! So nothing that happens to the stick, to other files or in other threads can change the sound without being seen. What
//! both do wrong can't be seen here: that is the work of the engine's own tests.

use crate::look;
use deck_core::{Engine, Frame, Loaded, Press, SILENCE, State, Status, Track, Wheel};
use deck_live::{Nanos, Player, Remote, Weight};
use std::collections::VecDeque;
use std::sync::{Arc, Weak};
use std::time::Duration;

pub const SECOND: Nanos = 1_000_000_000;
/// The start of the pretend clock.
const START: Nanos = SECOND;
/// The decoder is always at least this far ahead of the deck, in seconds. The pretend clock runs much faster than a real
/// one, and must not outrun a decoder that would be fast enough on a real evening. A hand can go this far, but no press
/// can: those that jump further wait for the end of the file.
const AHEAD: f64 = 10.0;
/// A decoder that needs longer than this hangs.
pub const PATIENCE: Duration = Duration::from_secs(60);

/// What the hands do.
#[derive(Debug, Clone)]
pub enum Do {
    Press(Press),
    Hand {
        touch: u64,
        gone: f64,
        on: bool,
    },
    /// The finger leaves with this speed, and its last report was so long ago.
    Push {
        touch: u64,
        gone: f64,
        speed: f64,
        since: Nanos,
    },
    Edge(f64),
}

impl Do {
    fn on(self, remote: &mut Remote, when: Nanos) {
        match self {
            Do::Press(press) => remote.press(press, when),
            Do::Hand { touch, gone, on } => remote.hand(touch, gone, on, when),
            Do::Push { touch, gone, speed, since } => {
                remote.push(touch, gone, speed, when - since, Weight::Middle, when)
            }
            Do::Edge(gone) => remote.nudge(gone, when),
        }
    }

    /// It can depend on where the track ends, and the real deck only knows that when the whole file is read.
    fn needs_the_end(&self) -> bool {
        matches!(self, Do::Push { .. } | Do::Press(Press::LoopDouble | Press::LoopBeats(_) | Press::Jump(_)))
    }
}

pub fn engine(rate: u32) -> Engine {
    Engine::with_key_lock_state(rate, Some(stretch_own::make), true)
}

struct Side {
    remote: Remote,
    player: Player<Engine>,
    out: Vec<Frame>,
}

impl Side {
    fn new(rate: u32, block: usize) -> Side {
        let (mut remote, player) = deck_live::connect(engine(rate), rate);
        remote.set_wheel(Wheel::JOG);
        Side { remote, player, out: vec![SILENCE; block] }
    }
}

pub struct Pair {
    real: Side,
    twin: Side,
    rate: u32,
    block: usize,
    /// The frames that were made so far.
    frame: u64,
    hands: VecDeque<(Nanos, Do)>,
    /// The track of the last load. It keeps nothing alive, or nobody could see who forgets to free it.
    track: Weak<Track>,
    pub status: Status,
    pub presses: u64,
    /// Frames that weren't silent.
    pub sounding: u64,
    /// Silence instead of the next block of the real deck, for the test of this test.
    pub drop_block: bool,
}

fn nanos(frames: u64, rate: u32) -> Nanos {
    (u128::from(frames) * u128::from(SECOND) / u128::from(rate)) as Nanos
}

impl Pair {
    pub fn new(rate: u32, block: usize) -> Pair {
        Pair {
            real: Side::new(rate, block),
            twin: Side::new(rate, block),
            rate,
            block,
            frame: 0,
            hands: VecDeque::new(),
            track: Weak::new(),
            status: Status::default(),
            presses: 0,
            sounding: 0,
            drop_block: false,
        }
    }

    pub fn now(&self) -> Nanos {
        START + nanos(self.frame, self.rate)
    }

    pub fn seconds(&self) -> f64 {
        self.frame as f64 / f64::from(self.rate)
    }

    /// How long the song on the deck is, when it is whole.
    pub fn length(&self) -> Option<f64> {
        let track = self.track.upgrade()?;
        Some(track.len()? as f64 / f64::from(track.rate()))
    }

    pub fn is_playing(&self) -> bool {
        self.status.state == State::Playing
    }

    /// Does this so many nanoseconds from now. The moments must be in order.
    pub fn later(&mut self, after: Nanos, what: Do) {
        let when = self.now() + after;
        debug_assert!(self.hands.back().is_none_or(|(last, _)| *last <= when), "the hands go back in time");
        self.hands.push_back((when, what));
    }

    /// Presses a button now, before all that waits for later.
    pub fn press(&mut self, press: Press) -> Result<(), String> {
        self.hand_over(self.now())?;
        self.both(Do::Press(press), self.now());
        self.presses += 1;
        Ok(())
    }

    /// The hands do at once what they still had to do.
    pub fn finish_hands(&mut self) -> Result<(), String> {
        self.hand_over(Nanos::MAX)
    }

    pub fn load(&mut self, real: Loaded, twin: Loaded) -> Result<(), String> {
        self.finish_hands()?;
        let now = self.now();
        self.track = Arc::downgrade(&real.track);
        self.real.remote.press(Press::Load(real), now);
        self.twin.remote.press(Press::Load(twin), now);
        self.presses += 1;
        Ok(())
    }

    fn both(&mut self, what: Do, when: Nanos) {
        what.clone().on(&mut self.real.remote, when);
        what.on(&mut self.twin.remote, when);
    }

    fn hand_over(&mut self, until: Nanos) -> Result<(), String> {
        while let Some((when, what)) = self.hands.pop_front_if(|(when, _)| *when <= until) {
            if what.needs_the_end() {
                self.wait_for_decoder(f64::INFINITY)?;
            }
            // The clock never says a time that hasn't come.
            self.both(what, when.min(self.now()));
        }
        Ok(())
    }

    /// The song on the deck is still being read from its file.
    pub fn is_reading(&self) -> bool {
        self.track.upgrade().is_some_and(|track| track.len().is_none())
    }

    /// Waits until the decoder is this far, or has read the whole file.
    fn wait_for_decoder(&self, enough: f64) -> Result<(), String> {
        let Some(track) = self.track.upgrade() else { return Ok(()) };
        if look::until(PATIENCE, || track.len().is_some() || track.decoded() as f64 >= enough) {
            return Ok(());
        }
        Err(format!("the decoder hangs at frame {}", track.decoded()))
    }

    /// Plays for this long, and compares each number.
    pub fn play(&mut self, seconds: f64) -> Result<(), String> {
        let end = self.frame + (seconds * f64::from(self.rate)) as u64;
        while self.frame < end {
            self.block()?;
        }
        Ok(())
    }

    fn block(&mut self) -> Result<(), String> {
        let rate = self.track.upgrade().map_or(0, |track| track.rate());
        self.wait_for_decoder(self.status.position + AHEAD * f64::from(rate))?;
        let now = self.now();
        self.hand_over(now)?;
        // One block of sound is still in the card.
        let leaves = START + nanos(self.frame + self.block as u64, self.rate);
        for side in [&mut self.real, &mut self.twin] {
            side.player.fill(&mut side.out, Some(leaves), || now);
        }
        if std::mem::take(&mut self.drop_block) {
            self.real.out.fill(SILENCE);
        }
        let place = |at: usize| format!("{:.3} s", (self.frame + at as u64) as f64 / f64::from(self.rate));
        if let Some(at) = self.real.out.iter().position(|frame| !frame.iter().all(|x| x.is_finite())) {
            return Err(format!("the sound isn't a number at {}", place(at)));
        }
        if let Some(at) = self.real.out.iter().zip(&self.twin.out).position(|(real, twin)| real != twin) {
            let (real, twin) = (self.real.out[at], self.twin.out[at]);
            return Err(format!("the sound is another one at {}: {real:?} and not {twin:?}", place(at)));
        }
        let [real, twin] = [&mut self.real, &mut self.twin].map(|side| side.remote.report(now));
        if real != twin {
            return Err(format!("the decks stand elsewhere at {}: {real:?} and not {twin:?}", place(0)));
        }
        if real.status.missing > 0 {
            return Err(format!("{} frames weren't there in time at {}", real.status.missing, place(0)));
        }
        self.status = real.status;
        self.sounding += self.real.out.iter().filter(|frame| **frame != SILENCE).count() as u64;
        self.frame += self.block as u64;
        Ok(())
    }

    pub fn sounding_seconds(&self) -> f64 {
        self.sounding as f64 / f64::from(self.rate)
    }
}
