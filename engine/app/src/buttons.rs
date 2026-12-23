//! Turns keys into presses.

use deck_core::{BEATS_MAX, BEATS_MIN, Press, TEMPO_MAX};
use deck_live::{Nanos, Report, Weight};

/// Maximum tempo magnitude in whole tenths of a percent (`160` = 16.0%).
pub const MAX_TEMPO_TENTHS: i32 = (TEMPO_MAX * 1000.0 + 0.5) as i32;

/// Small tempo step in tenths of a percent (0.1%).
pub const TEMPO_STEP_SMALL: i32 = 1;

/// Large tempo step in tenths of a percent (1.0%, with Shift).
pub const TEMPO_STEP_BIG: i32 = 10;

/// How much a nudge key changes the speed: 2%, and 4% with Shift.
pub const BEND_SMALL: f64 = 0.02;
pub const BEND_BIG: f64 = 0.04;

/// Turns whole tenths of a percent into the engine's tempo fraction, so 0 is always exact `0.0`.
pub fn tenths_to_tempo(tenths: i32) -> f64 {
    let clamped = tenths.clamp(-MAX_TEMPO_TENTHS, MAX_TEMPO_TENTHS);
    if clamped == 0 { 0.0 } else { f64::from(clamped) / 1000.0 }
}

/// The keys that do something.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    /// Play and pause.
    Space,
    /// Cue, held or tapped.
    C,
    /// Quantize, on and off.
    Q,
    /// Loop in.
    I,
    /// Loop out, or Exit when a loop is on.
    O,
    /// Key lock, on and off.
    K,
    /// Reset tempo to 0%.
    R,
    /// Tempo up by 0.1%.
    TempoUp,
    /// Tempo down by 0.1%.
    TempoDown,
    /// Tempo up by 1.0% (Shift + Up).
    TempoUpBig,
    /// Tempo down by 1.0% (Shift + Down).
    TempoDownBig,
    /// Switch wheel drag feel (Waveform 1:1 vs fixed CDJ turn).
    W,
    /// Automatic loop, with the size on the screen.
    L,
    /// Half the loop, or half the size on the screen.
    H,
    /// Twice the loop, or twice the size on the screen.
    D,
    /// Beat jump backwards (Left).
    JumpBack,
    /// Beat jump forwards (Right).
    JumpForward,
    /// Half the number of beats of a jump (Shift + Left).
    JumpHalve,
    /// Twice the number of beats of a jump (Shift + Right).
    JumpDouble,
    /// Nudge: slower while held.
    N,
    /// Nudge: faster while held.
    M,
    /// Slip, on and off.
    S,
    /// The next length of the blend at the jump of a loop.
    B,
    /// The next weight of the disc that goes on turning after a push.
    V,
}

impl Key {
    /// Whether holding this key repeats its press.
    pub fn repeats(self) -> bool {
        matches!(
            self,
            Key::TempoUp
                | Key::TempoDown
                | Key::TempoUpBig
                | Key::TempoDownBig
                | Key::JumpBack
                | Key::JumpForward
                | Key::JumpHalve
                | Key::JumpDouble
        )
    }
}

/// A number of beats that the owner can halve and double: the size of an automatic loop, or of a beat jump.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Size(f64);

impl Default for Size {
    fn default() -> Size {
        Size(4.0)
    }
}

impl Size {
    /// The size of a loop that was on. One that was doubled past the longest automatic loop is halved until L can make it
    /// again.
    fn of_loop(mut beats: f64) -> Size {
        while beats > BEATS_MAX && beats.is_finite() {
            beats /= 2.0;
        }
        Size(if (BEATS_MIN..=BEATS_MAX).contains(&beats) { beats } else { Size::default().0 })
    }

    pub fn beats(self) -> f64 {
        self.0
    }

    /// Stays as it is when the half would be too small.
    pub fn halve(&mut self) {
        if self.0 / 2.0 >= BEATS_MIN {
            self.0 /= 2.0;
        }
    }

    /// Stays as it is when the double would be too big.
    pub fn double(&mut self) {
        if self.0 * 2.0 <= BEATS_MAX {
            self.0 *= 2.0;
        }
    }
}

/// The lengths that B goes round, in milliseconds. The first is the one of a new deck.
pub const LOOP_BLENDS: [u32; 5] = [10, 5, 40, 20, 15];

/// The weight that V gives after this one. It goes round: off, light, middle, heavy.
pub fn next_weight(weight: Weight) -> Weight {
    match weight {
        Weight::Off => Weight::Light,
        Weight::Light => Weight::Middle,
        Weight::Middle => Weight::Heavy,
        Weight::Heavy => Weight::Off,
    }
}

/// The weight on the screen.
pub fn weight_label(weight: Weight) -> &'static str {
    match weight {
        Weight::Off => "off",
        Weight::Light => "light",
        Weight::Middle => "middle",
        Weight::Heavy => "heavy",
    }
}

/// Decides whether pressing O (key or on-screen button) means Loop out or Exit, from `report.status.looping`.
///
/// Use [`Buttons::loop_out_or_exit_for`] (or [`crate::helpers::DeckInput`]) for live presses: it keeps the first
/// decision until that press is heard (`report.now + report.delay`) so two taps during the wait cannot turn a loop on
/// and off again even when the sound card has already rendered the first press ahead of the speaker.
pub fn loop_out_or_exit(report: &Report) -> Press {
    if report.status.looping.is_some() { Press::LoopExit } else { Press::LoopOut }
}

/// How dragging on the large waveform turns pointer movement into seconds of music.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WheelMode {
    /// The drawing moves 1:1 under the finger: dragging across the 8-second window moves 8 seconds.
    #[default]
    Waveform,
    /// Fixed CDJ wheel feel: one full turn (1.8 seconds of music) is 400 points.
    FixedCdj,
}

impl WheelMode {
    /// Seconds of music in one full turn of a CDJ wheel.
    pub const CDJ_TURN_SECS: f64 = 1.8;

    /// Logical points for one full turn in [`WheelMode::FixedCdj`].
    pub const CDJ_TURN_POINTS: f64 = 400.0;

    /// Seconds of music visible across the large detail waveform.
    pub const DETAIL_WINDOW_SECS: f64 = 8.0;

    pub fn toggle(self) -> Self {
        match self {
            WheelMode::Waveform => WheelMode::FixedCdj,
            WheelMode::FixedCdj => WheelMode::Waveform,
        }
    }

    /// Seconds of music moved per logical point of horizontal drag.
    pub fn seconds_per_point(self, waveform_width: f64) -> f64 {
        match self {
            WheelMode::Waveform => Self::DETAIL_WINDOW_SECS / waveform_width.max(1.0),
            WheelMode::FixedCdj => Self::CDJ_TURN_SECS / Self::CDJ_TURN_POINTS,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            WheelMode::Waveform => "Waveform 1:1",
            WheelMode::FixedCdj => "CDJ fixed",
        }
    }
}

/// First O / Loop out decision held until that press is heard at the speaker.
#[derive(Debug, Clone, Copy)]
struct LockedLoopDecision {
    exit: bool,
    since: Nanos,
    until: Nanos,
    track: u64,
}

/// What is known about an Exit that is on its way, while the report still shows the loop.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum Leaving {
    #[default]
    No,
    Yes,
    /// H or D has already changed the size of the next loop.
    WithNewSize,
}

/// Which keys are down, and everything that a button changes and that the window keeps: quantize, key lock, wheel drag
/// mode, the length of a loop's blend, tempo in whole tenths of a percent, the two sizes and the nudge keys.
#[derive(Debug, Default)]
pub struct Buttons {
    /// The keys that are down, without those that repeat.
    down: Vec<Key>,
    /// The nudge button that the mouse holds: [`Key::N`] or [`Key::M`].
    mouse_nudge: Option<Key>,
    shift: bool,
    /// The last [`Press::Bend`] that was sent.
    bend: f64,
    disc_weight: Weight,
    /// The place in [`LOOP_BLENDS`].
    blend: usize,
    quantize: bool,
    key_lock_off: bool,
    wheel_mode: WheelMode,
    tempo_tenths: i32,
    loop_size: Size,
    jump_size: Size,
    locked_o: Option<LockedLoopDecision>,
    leaving: Leaving,
}

impl Buttons {
    /// Nothing is down. Key lock starts on and quantize starts off.
    pub fn new() -> Buttons {
        Buttons::default()
    }

    /// A key went down. `None` when it was down already: a computer repeats a key that is held.
    /// For the keys that depend on the deck ([`Key::O`], [`Key::L`], [`Key::H`], [`Key::D`], [`Key::S`]), use
    /// [`Buttons::down_for`].
    pub fn down(&mut self, key: Key) -> Option<Press> {
        self.down_for(key, &Report::default())
    }

    /// A key went down, with the newest [`Report`] to know if a loop or slip is on.
    pub fn down_for(&mut self, key: Key, report: &Report) -> Option<Press> {
        if !key.repeats() {
            if self.down.contains(&key) {
                return None;
            }
            self.down.push(key);
        }
        self.act(key, report)
    }

    /// What a key does on the way down. A button on the screen does the same.
    pub fn act(&mut self, key: Key, report: &Report) -> Option<Press> {
        self.follow(report);
        match key {
            Key::Space => Some(Press::Play),
            Key::C => Some(Press::CueDown),
            Key::Q => Some(self.toggle_quantize()),
            Key::I => Some(Press::LoopIn),
            Key::O => Some(self.loop_out_or_exit_for(report)),
            Key::K => Some(self.toggle_key_lock()),
            Key::R => Some(self.reset_tempo()),
            Key::TempoUp => Some(self.step_tempo(TEMPO_STEP_SMALL)),
            Key::TempoDown => Some(self.step_tempo(-TEMPO_STEP_SMALL)),
            Key::TempoUpBig => Some(self.step_tempo(TEMPO_STEP_BIG)),
            Key::TempoDownBig => Some(self.step_tempo(-TEMPO_STEP_BIG)),
            Key::W => {
                self.toggle_wheel_mode();
                None
            }
            Key::L => {
                let size = match std::mem::take(&mut self.leaving) {
                    Leaving::WithNewSize => None,
                    _ => report.status.loop_beats,
                };
                Some(Press::LoopBeats(size.unwrap_or(self.loop_size.beats())))
            }
            // The press goes out without a loop too, and does nothing then. But an L or O that still waits for its moment
            // has turned the loop on by the time this one counts.
            Key::H => {
                if self.sizes_next_loop(report) {
                    self.loop_size.halve();
                }
                Some(Press::LoopHalve)
            }
            Key::D => {
                if self.sizes_next_loop(report) {
                    self.loop_size.double();
                }
                Some(Press::LoopDouble)
            }
            Key::JumpBack => Some(Press::Jump(-self.jump_size.beats())),
            Key::JumpForward => Some(Press::Jump(self.jump_size.beats())),
            Key::JumpHalve => {
                self.jump_size.halve();
                None
            }
            Key::JumpDouble => {
                self.jump_size.double();
                None
            }
            Key::N | Key::M => self.bend_change(),
            // Not a press for the deck: the window reads [`Buttons::loop_blend`].
            Key::B => {
                self.blend = (self.blend + 1) % LOOP_BLENDS.len();
                None
            }
            // From the deck, because a new track switches slip off. Pressed twice while the first press still waits, it
            // sends the same press twice, like O.
            Key::S => Some(Press::Slip(!report.status.slip)),
            // Not a press for the deck either: each push carries the weight.
            Key::V => {
                self.change_disc_weight();
                None
            }
        }
    }

    /// Whether H and D change the size on the screen: without a loop, and also right after O, when the report still shows
    /// a loop that is over by the time their press counts.
    fn sizes_next_loop(&mut self, report: &Report) -> bool {
        if self.leaving != Leaving::No {
            self.leaving = Leaving::WithNewSize;
        }
        report.status.looping.is_none() || self.leaving != Leaving::No
    }

    /// Decides between Loop out and Exit for key `O` or the on-screen button, keeping the first decision until that
    /// press is heard at the speaker (`report.now + report.delay`) so two taps during the wait cannot toggle a loop on
    /// and off again.
    pub fn loop_out_or_exit_for(&mut self, report: &Report) -> Press {
        let press = self.locked_loop_out_or_exit(report);
        self.leaving = match press {
            Press::LoopExit if self.leaving == Leaving::No => Leaving::Yes,
            Press::LoopExit => self.leaving,
            _ => Leaving::No,
        };
        press
    }

    fn locked_loop_out_or_exit(&mut self, report: &Report) -> Press {
        if let Some(lock) = self.locked_o
            && lock.track == report.status.track
            && report.now >= lock.since
            && report.now < lock.until
        {
            return if lock.exit { Press::LoopExit } else { Press::LoopOut };
        }
        let exit = report.status.looping.is_some();
        let delay_ns = if report.delay.is_finite() && report.delay > 0.0 {
            (report.delay.min(10.0) * 1_000_000_000.0).round() as u64
        } else {
            0
        };
        self.locked_o = (delay_ns > 0).then_some(LockedLoopDecision {
            exit,
            since: report.now,
            until: report.now.saturating_add(delay_ns),
            track: report.status.track,
        });
        if exit { Press::LoopExit } else { Press::LoopOut }
    }

    /// A key came up. Only Cue and the nudge keys do something then. `None` when it wasn't down.
    pub fn up(&mut self, key: Key) -> Option<Press> {
        let place = self.down.iter().position(|down| *down == key)?;
        self.down.swap_remove(place);
        match key {
            Key::C => Some(Press::CueUp),
            Key::N | Key::M => self.bend_change(),
            _ => None,
        }
    }

    /// The window lost the keyboard, so we won't hear about keys that come up from now on. All keys count as up: a held
    /// Cue is released. The nudge keys need a press of their own: [`Buttons::bend_change`] or [`Buttons::stop_bend`].
    pub fn focus_lost(&mut self) -> Option<Press> {
        let cue = self.down.contains(&Key::C);
        self.down.clear();
        cue.then_some(Press::CueUp)
    }

    /// Shift went down or came up. It counts for a nudge key that is held already.
    pub fn set_shift(&mut self, shift: bool) -> Option<Press> {
        self.shift = shift;
        self.bend_change()
    }

    /// The mouse holds this nudge button, or none.
    pub fn set_mouse_nudge(&mut self, button: Option<Key>) -> Option<Press> {
        self.mouse_nudge = button;
        self.bend_change()
    }

    /// The nudge that is held now, as a change of speed. Both ways together cancel each other.
    pub fn bend(&self) -> f64 {
        let held = |key| self.down.contains(&key) || self.mouse_nudge == Some(key);
        let step = if self.shift { BEND_BIG } else { BEND_SMALL };
        match (held(Key::N), held(Key::M)) {
            (true, false) => -step,
            (false, true) => step,
            _ => 0.0,
        }
    }

    /// The press for the nudge that is held now, if the deck doesn't have it yet.
    pub fn bend_change(&mut self) -> Option<Press> {
        let bend = self.bend();
        (bend != std::mem::replace(&mut self.bend, bend)).then_some(Press::Bend(bend))
    }

    /// Lets go of both nudges. The press comes always, also when none was held: a deck that keeps a nudge would run away
    /// from the other one.
    pub fn stop_bend(&mut self) -> Press {
        self.down.retain(|key| !matches!(key, Key::N | Key::M));
        self.mouse_nudge = None;
        self.bend = 0.0;
        Press::Bend(0.0)
    }

    /// Keeps the size of the loop that is on, so that it is still there after the loop.
    pub fn follow(&mut self, report: &Report) {
        if report.status.looping.is_none() {
            self.leaving = Leaving::No;
        } else if self.leaving != Leaving::WithNewSize
            && let Some(beats) = report.status.loop_beats
        {
            self.loop_size = Size::of_loop(beats);
        }
    }

    /// The size of the next automatic loop, in beats.
    pub fn loop_size(&self) -> f64 {
        self.loop_size.beats()
    }

    /// The size of a beat jump, in beats.
    pub fn jump_size(&self) -> f64 {
        self.jump_size.beats()
    }

    /// How long the blend at the jump of a loop lasts at most, in milliseconds.
    pub fn loop_blend(&self) -> u32 {
        LOOP_BLENDS[self.blend]
    }

    /// The weight of the disc for the next push.
    pub fn disc_weight(&self) -> Weight {
        self.disc_weight
    }

    /// Goes on to the next weight. The on-screen button does the same as V.
    pub fn change_disc_weight(&mut self) {
        self.disc_weight = next_weight(self.disc_weight);
    }

    /// Whether quantize is on.
    pub fn quantize(&self) -> bool {
        self.quantize
    }

    /// Flips quantize from an on-screen button so keyboard and mouse stay in sync.
    pub fn toggle_quantize(&mut self) -> Press {
        self.quantize = !self.quantize;
        Press::Quantize(self.quantize)
    }

    /// Whether key lock is on.
    pub fn key_lock(&self) -> bool {
        !self.key_lock_off
    }

    /// Flips key lock from an on-screen button so keyboard and mouse stay in sync.
    pub fn toggle_key_lock(&mut self) -> Press {
        self.key_lock_off = !self.key_lock_off;
        Press::KeyLock(self.key_lock())
    }

    /// Current tempo in whole tenths of a percent (`-160..=160`).
    pub fn tempo_tenths(&self) -> i32 {
        self.tempo_tenths
    }

    /// Current tempo as the engine's fraction (`-0.16..=0.16`).
    pub fn tempo(&self) -> f64 {
        tenths_to_tempo(self.tempo_tenths)
    }

    /// Moves tempo by `delta_tenths`, clamped to `[-160, 160]`.
    pub fn step_tempo(&mut self, delta_tenths: i32) -> Press {
        self.tempo_tenths = self.tempo_tenths.saturating_add(delta_tenths).clamp(-MAX_TEMPO_TENTHS, MAX_TEMPO_TENTHS);
        Press::Tempo(self.tempo())
    }

    /// Resets tempo to exact `0.0`.
    pub fn reset_tempo(&mut self) -> Press {
        self.tempo_tenths = 0;
        Press::Tempo(0.0)
    }

    /// Current waveform drag feel.
    pub fn wheel_mode(&self) -> WheelMode {
        self.wheel_mode
    }

    /// Switches between 1:1 waveform drag and fixed CDJ turn feel.
    pub fn toggle_wheel_mode(&mut self) -> WheelMode {
        self.wheel_mode = self.wheel_mode.toggle();
        self.wheel_mode
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use deck_core::Loop;

    #[test]
    fn key_repeats_are_ignored_until_key_up() {
        let mut b = Buttons::new();
        assert!(!b.quantize());

        assert!(matches!(b.down(Key::Space), Some(Press::Play)));
        assert!(b.down(Key::Space).is_none());
        assert!(b.up(Key::Space).is_none());
        assert!(matches!(b.down(Key::Space), Some(Press::Play)));

        assert!(matches!(b.down(Key::Q), Some(Press::Quantize(true))));
        assert!(b.quantize());
        assert!(b.down(Key::Q).is_none());
        assert!(b.up(Key::Q).is_none());
        assert!(matches!(b.down(Key::Q), Some(Press::Quantize(false))));
        assert!(!b.quantize());
    }

    #[test]
    fn cue_releases_only_when_held() {
        let mut b = Buttons::new();
        assert!(b.up(Key::C).is_none());
        assert!(matches!(b.down(Key::C), Some(Press::CueDown)));
        assert!(b.down(Key::C).is_none());
        assert!(matches!(b.up(Key::C), Some(Press::CueUp)));
        assert!(b.up(Key::C).is_none());
    }

    #[test]
    fn focus_lost_releases_cue_and_clears_other_keys() {
        let mut b = Buttons::new();
        assert!(b.focus_lost().is_none());

        assert!(matches!(b.down(Key::Space), Some(Press::Play)));
        assert!(matches!(b.down(Key::C), Some(Press::CueDown)));
        assert!(matches!(b.down(Key::Q), Some(Press::Quantize(true))));

        assert!(matches!(b.focus_lost(), Some(Press::CueUp)));
        assert!(b.focus_lost().is_none());
        // Quantize keeps its state across focus loss, and keys can be pressed again.
        assert!(b.quantize());
        assert!(matches!(b.down(Key::Space), Some(Press::Play)));
        assert!(matches!(b.down(Key::C), Some(Press::CueDown)));
    }

    #[test]
    fn b_goes_round_the_lengths_and_presses_nothing() {
        let mut b = Buttons::new();
        assert_eq!(f64::from(b.loop_blend()), deck_core::LOOP_MS);
        for want in [5, 40, 20, 15, 10] {
            assert!(b.down(Key::B).is_none());
            assert_eq!(b.loop_blend(), want);
            // A computer repeats a key that is held.
            assert!(b.down(Key::B).is_none());
            assert_eq!(b.loop_blend(), want);
            assert!(b.up(Key::B).is_none());
        }
        b.down(Key::B);
        assert!(b.focus_lost().is_none());
        assert_eq!(b.loop_blend(), 5);
        b.down(Key::B);
        assert_eq!(b.loop_blend(), 40);
    }

    #[test]
    fn v_goes_round_the_weights_and_presses_nothing() {
        let mut b = Buttons::new();
        assert_eq!(b.disc_weight(), Weight::Middle);
        for want in ["heavy", "off", "light", "middle"] {
            assert!(b.down(Key::V).is_none());
            assert!(b.down(Key::V).is_none());
            assert_eq!(weight_label(b.disc_weight()), want);
            assert!(b.up(Key::V).is_none());
        }
        b.down(Key::V);
        assert!(b.focus_lost().is_none());
        b.down(Key::V);
        assert_eq!(b.disc_weight(), Weight::Off);
    }

    #[test]
    fn toggle_quantize_keeps_keyboard_in_sync() {
        let mut b = Buttons::new();
        assert!(matches!(b.toggle_quantize(), Press::Quantize(true)));
        assert!(b.quantize());
        assert!(matches!(b.down(Key::Q), Some(Press::Quantize(false))));
        assert!(!b.quantize());
    }

    fn report(loop_beats: Option<Option<f64>>, slip: bool) -> Report {
        let mut report = Report::default();
        report.status.looping = loop_beats.map(|_| Loop { start: 0, length: 1000.0 });
        report.status.loop_beats = loop_beats.flatten();
        report.status.slip = slip;
        report
    }

    fn tap(b: &mut Buttons, key: Key, report: &Report) -> Option<Press> {
        let press = b.down_for(key, report);
        assert!(b.down_for(key, report).is_none() || key.repeats(), "{key:?} repeats");
        assert!(b.up(key).is_none());
        press
    }

    #[test]
    fn sizes_go_from_a_thirty_second_to_64_and_stop_there() {
        let mut b = Buttons::new();
        let none = Report::default();
        assert_eq!((b.loop_size(), b.jump_size()), (4.0, 4.0));
        for _ in 0..20 {
            tap(&mut b, Key::H, &none);
        }
        assert_eq!((b.loop_size(), b.jump_size()), (BEATS_MIN, 4.0));
        assert!(matches!(tap(&mut b, Key::L, &none), Some(Press::LoopBeats(beats)) if beats == BEATS_MIN));
        for _ in 0..20 {
            tap(&mut b, Key::D, &none);
        }
        assert_eq!(b.loop_size(), BEATS_MAX);
        for _ in 0..20 {
            assert!(b.down(Key::JumpDouble).is_none());
        }
        assert!(matches!(b.down(Key::JumpBack), Some(Press::Jump(-64.0))));
        for _ in 0..20 {
            assert!(b.down(Key::JumpHalve).is_none());
        }
        assert!(matches!(b.down(Key::JumpForward), Some(Press::Jump(beats)) if beats == BEATS_MIN));
        assert_eq!(b.loop_size(), BEATS_MAX);
    }

    #[test]
    fn a_loop_that_is_on_sets_the_size_and_leaves_it_behind() {
        let mut b = Buttons::new();
        // The keys change the loop, and the size on the screen comes from the deck.
        let eight = report(Some(Some(8.0)), false);
        assert!(matches!(tap(&mut b, Key::H, &eight), Some(Press::LoopHalve)));
        assert_eq!(b.loop_size(), 8.0);
        b.follow(&report(Some(Some(4.0)), false));
        b.follow(&Report::default());
        assert_eq!(b.loop_size(), 4.0);
        assert!(matches!(tap(&mut b, Key::D, &Report::default()), Some(Press::LoopDouble)));
        assert_eq!(b.loop_size(), 8.0);

        // A loop set by hand has no number of beats: the size stays, and L gives it that one.
        let by_hand = report(Some(None), false);
        assert!(matches!(tap(&mut b, Key::D, &by_hand), Some(Press::LoopDouble)));
        assert!(matches!(tap(&mut b, Key::L, &by_hand), Some(Press::LoopBeats(8.0))));

        // A loop can be doubled past the biggest automatic one. L never makes it shorter while it is on, and works after it.
        let long = report(Some(Some(256.0)), false);
        assert!(matches!(tap(&mut b, Key::L, &long), Some(Press::LoopBeats(256.0))));
        assert!(matches!(tap(&mut b, Key::L, &Report::default()), Some(Press::LoopBeats(64.0))));
        b.follow(&report(Some(Some(3.0)), false));
        assert_eq!(b.loop_size(), 3.0);
        b.follow(&report(Some(Some(f64::NAN)), false));
        assert_eq!(b.loop_size(), 4.0);
    }

    #[test]
    fn slip_follows_the_deck() {
        let mut b = Buttons::new();
        assert!(matches!(tap(&mut b, Key::S, &Report::default()), Some(Press::Slip(true))));
        assert!(matches!(tap(&mut b, Key::S, &report(None, true)), Some(Press::Slip(false))));
        // A new track switched it off.
        assert!(matches!(tap(&mut b, Key::S, &Report::default()), Some(Press::Slip(true))));
    }

    #[test]
    fn a_nudge_is_held_and_follows_shift() {
        fn bend(press: Option<Press>) -> Option<f64> {
            press.map(|press| if let Press::Bend(bend) = press { bend } else { panic!("{press:?}") })
        }
        let mut b = Buttons::new();
        assert_eq!(bend(b.down(Key::M)), Some(0.02));
        assert_eq!(bend(b.down(Key::M)), None);
        assert_eq!(bend(b.set_shift(true)), Some(0.04));
        assert_eq!(bend(b.down(Key::N)), Some(0.0));
        assert_eq!(bend(b.set_shift(false)), None);
        assert_eq!(bend(b.up(Key::M)), Some(-0.02));
        assert_eq!(bend(b.up(Key::N)), Some(0.0));
        assert_eq!(bend(b.up(Key::N)), None);
        assert_eq!(bend(b.set_shift(true)), None);
        assert_eq!(bend(b.down(Key::N)), Some(-0.04));

        // The mouse on the same button changes nothing, and holds it when the key comes up.
        assert_eq!(bend(b.set_mouse_nudge(Some(Key::N))), None);
        assert_eq!(bend(b.up(Key::N)), None);
        assert_eq!(bend(b.set_mouse_nudge(None)), Some(0.0));

        // The press comes with nothing held too, and a key that is still down doesn't count any more.
        assert!(matches!(b.stop_bend(), Press::Bend(0.0)));
        assert!(b.down(Key::M).is_some());
        assert!(matches!(b.stop_bend(), Press::Bend(0.0)));
        assert_eq!(bend(b.up(Key::M)), None);
        assert_eq!(bend(b.set_shift(false)), None);
        assert_eq!(bend(b.down(Key::M)), Some(0.02));
    }
}
