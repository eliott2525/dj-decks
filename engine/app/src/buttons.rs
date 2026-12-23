//! Turns keys into presses.

use deck_core::{Press, TEMPO_MAX};
use deck_live::{Nanos, Report, Weight};

/// Maximum tempo magnitude in whole tenths of a percent (`160` = 16.0%).
pub const MAX_TEMPO_TENTHS: i32 = (TEMPO_MAX * 1000.0 + 0.5) as i32;

/// Small tempo step in tenths of a percent (0.1%).
pub const TEMPO_STEP_SMALL: i32 = 1;

/// Large tempo step in tenths of a percent (1.0%, with Shift).
pub const TEMPO_STEP_BIG: i32 = 10;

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
    /// The next length of the blend at the jump of a loop.
    B,
    /// The next weight of the disc that goes on turning after a push.
    V,
}

impl Key {
    /// Whether holding this key repeats its press.
    pub fn repeats(self) -> bool {
        matches!(self, Key::TempoUp | Key::TempoDown | Key::TempoUpBig | Key::TempoDownBig)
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

/// Which keys are down, quantize, key lock, wheel drag mode, and tempo in whole tenths of a percent.
#[derive(Debug, Default)]
pub struct Buttons {
    space_down: bool,
    c_down: bool,
    q_down: bool,
    i_down: bool,
    o_down: bool,
    k_down: bool,
    r_down: bool,
    w_down: bool,
    b_down: bool,
    v_down: bool,
    disc_weight: Weight,
    /// The place in [`LOOP_BLENDS`].
    blend: usize,
    quantize: bool,
    key_lock_off: bool,
    wheel_mode: WheelMode,
    tempo_tenths: i32,
    locked_o: Option<LockedLoopDecision>,
}

impl Buttons {
    /// Nothing is down. Key lock starts on and quantize starts off.
    pub fn new() -> Buttons {
        Buttons::default()
    }

    /// A key went down. `None` when it was down already: a computer repeats a key that is held.
    /// For [`Key::O`], use [`Buttons::down_for`] so the decision between Loop out and Exit comes from [`Report`].
    pub fn down(&mut self, key: Key) -> Option<Press> {
        self.down_for(key, &Report::default())
    }

    /// A key went down, with the newest [`Report`] so [`Key::O`] sends Loop out or Exit.
    pub fn down_for(&mut self, key: Key, report: &Report) -> Option<Press> {
        match key {
            Key::Space => {
                if self.space_down {
                    return None;
                }
                self.space_down = true;
                Some(Press::Play)
            }
            Key::C => {
                if self.c_down {
                    return None;
                }
                self.c_down = true;
                Some(Press::CueDown)
            }
            Key::Q => {
                if self.q_down {
                    return None;
                }
                self.q_down = true;
                self.quantize = !self.quantize;
                Some(Press::Quantize(self.quantize))
            }
            Key::I => {
                if self.i_down {
                    return None;
                }
                self.i_down = true;
                Some(Press::LoopIn)
            }
            Key::O => {
                if self.o_down {
                    return None;
                }
                self.o_down = true;
                Some(self.loop_out_or_exit_for(report))
            }
            Key::K => {
                if self.k_down {
                    return None;
                }
                self.k_down = true;
                Some(self.toggle_key_lock())
            }
            Key::R => {
                if self.r_down {
                    return None;
                }
                self.r_down = true;
                Some(self.reset_tempo())
            }
            Key::TempoUp => Some(self.step_tempo(TEMPO_STEP_SMALL)),
            Key::TempoDown => Some(self.step_tempo(-TEMPO_STEP_SMALL)),
            Key::TempoUpBig => Some(self.step_tempo(TEMPO_STEP_BIG)),
            Key::TempoDownBig => Some(self.step_tempo(-TEMPO_STEP_BIG)),
            Key::W => {
                if self.w_down {
                    return None;
                }
                self.w_down = true;
                self.wheel_mode = self.wheel_mode.toggle();
                None
            }
            // Not a press for the deck: the window reads [`Buttons::loop_blend`].
            Key::B => {
                if !self.b_down {
                    self.b_down = true;
                    self.blend = (self.blend + 1) % LOOP_BLENDS.len();
                }
                None
            }
            // Not a press for the deck either: each push carries the weight.
            Key::V => {
                if !self.v_down {
                    self.v_down = true;
                    self.change_disc_weight();
                }
                None
            }
        }
    }

    /// Decides between Loop out and Exit for key `O` or the on-screen button, keeping the first decision until that
    /// press is heard at the speaker (`report.now + report.delay`) so two taps during the wait cannot toggle a loop on
    /// and off again.
    pub fn loop_out_or_exit_for(&mut self, report: &Report) -> Press {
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

    /// A key came up. Only Cue does something then. `None` when it wasn't down.
    pub fn up(&mut self, key: Key) -> Option<Press> {
        match key {
            Key::Space => {
                self.space_down = false;
                None
            }
            Key::C => {
                if self.c_down {
                    self.c_down = false;
                    Some(Press::CueUp)
                } else {
                    None
                }
            }
            Key::Q => {
                self.q_down = false;
                None
            }
            Key::I => {
                self.i_down = false;
                None
            }
            Key::O => {
                self.o_down = false;
                None
            }
            Key::K => {
                self.k_down = false;
                None
            }
            Key::R => {
                self.r_down = false;
                None
            }
            Key::W => {
                self.w_down = false;
                None
            }
            Key::TempoUp | Key::TempoDown | Key::TempoUpBig | Key::TempoDownBig => None,
            Key::B => {
                self.b_down = false;
                None
            }
            Key::V => {
                self.v_down = false;
                None
            }
        }
    }

    /// The window lost the keyboard, so we won't hear about keys that come up from now on. All keys count as up: a held
    /// Cue is released.
    pub fn focus_lost(&mut self) -> Option<Press> {
        self.space_down = false;
        self.q_down = false;
        self.i_down = false;
        self.o_down = false;
        self.k_down = false;
        self.r_down = false;
        self.w_down = false;
        self.b_down = false;
        self.v_down = false;
        if self.c_down {
            self.c_down = false;
            Some(Press::CueUp)
        } else {
            None
        }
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
}
