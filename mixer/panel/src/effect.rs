//! The part of the panel for the effect, as on a DJM: choose the effect and the channel, set the time and the level, and
//! press one button. Rules 128 to 132.

use crate::Micros;
use board_message::mixer::Choice;
use mixer_core::{Channel, Control};

/// The times of the echo that `BEAT` goes through, in beats. The board gets the place in this list, counted from 1.
pub const BEATS: [f64; 8] = [0.0625, 0.125, 0.25, 0.5, 0.75, 1.0, 2.0, 4.0];
/// Where the list stands when the mixer starts, and after `TAP`.
const HALF: usize = 3;
const ONE: usize = 5;

/// The shortest and the longest time of the echo that `TIME` gives. The echo itself can't be shorter than 1/16 beat at 250
/// beats per minute.
pub const SHORTEST_MS: f64 = 15.0;
pub const LONGEST_MS: f64 = 4_000.0;

const TEMPO: (f64, f64) = (40.0, 250.0);

/// Clicks of `TIME` that follow each other faster than this count ten times.
const FAST: Micros = 40_000;
/// `BEAT` takes the reverb to the next one of 1, 10, 20 and so on up to 100, as the list of the DJM-A9 has them.
const REVERB_STEP: i32 = 10;

/// After a pause of this length, `TAP` starts to count anew.
const TAP_PAUSE: Micros = 2_000_000;
/// The tempo is the average of up to this many times between two taps.
const TAPS: usize = 8;
/// A time between two taps that is this far from the average so far is a slip or a new tempo.
const TAP_SLIP: f64 = 0.25;
/// Two times one after the other that are both this far from the average, on the same side, are a new tempo. A finger that
/// slips makes one time too long and the next one too short.
const TAP_NEW: f64 = 0.1;

const ECHO: u8 = 1;
const REVERB: u8 = 2;
/// The switch has this many places. Those after the reverb have no effect yet.
const PLACES: u8 = 6;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Time {
    /// A place in [`BEATS`]. The time follows the tempo.
    Beat(usize),
    /// Set by hand, beside the beats. It stays when the tempo changes.
    Ms(f64),
}

/// The times between the last taps.
#[derive(Debug, Clone, Default)]
struct Taps {
    last: Option<Micros>,
    /// How far the last time was from the average before it, as a part of it.
    off: f64,
    gaps: [f64; TAPS],
    count: usize,
}

impl Taps {
    /// The tempo, from the third tap on.
    fn tap(&mut self, at: Micros) -> Option<f64> {
        let gap = self.last.replace(at).map(|last| at.saturating_sub(last));
        let Some(gap) = gap.filter(|gap| (1..=TAP_PAUSE).contains(gap)) else {
            self.count = 0;
            return None;
        };
        let gap = gap as f64;
        let so_far = if self.count > 0 { self.average() } else { gap };
        let off = (gap - so_far) / so_far;
        let before = std::mem::replace(&mut self.off, off);
        if off.abs() > TAP_SLIP {
            self.count = 0;
            return None;
        }
        if off.abs() > TAP_NEW && before.abs() > TAP_NEW && off * before > 0.0 {
            // Only the last time and this one belong to the new tempo.
            if let Some(last) = self.count.checked_sub(1) {
                self.gaps.swap(0, last);
                self.count = 1;
            }
        }
        if let Some(slot) = self.gaps.get_mut(self.count.min(TAPS)) {
            *slot = gap;
            self.count += 1;
        } else {
            self.gaps.rotate_left(1);
            if let Some(slot) = self.gaps.last_mut() {
                *slot = gap;
            }
        }
        (self.count >= 2).then(|| 60e6 / self.average())
    }

    fn average(&self) -> f64 {
        self.gaps.iter().take(self.count).sum::<f64>() / self.count.max(1) as f64
    }

    fn forget(&mut self) {
        *self = Self::default();
    }
}

#[derive(Debug, Clone)]
pub(crate) struct Effect {
    pub(crate) choice: Choice,
    pub(crate) on: bool,
    pub(crate) tempo: f64,
    time: Time,
    /// The length of the reverb, from 1 to 100 percent of the way of the mixer's own control.
    reverb: i32,
    taps: Taps,
    turned: Micros,
}

/// To a tenth, as the display shows it.
fn tempo(bpm: f64) -> f64 {
    ((bpm * 10.0).round() / 10.0).clamp(TEMPO.0, TEMPO.1)
}

impl Effect {
    pub(crate) fn new() -> Self {
        Self {
            choice: Choice::default(),
            on: false,
            tempo: 120.0,
            time: Time::Beat(HALF),
            reverb: 50,
            taps: Taps::default(),
            turned: 0,
        }
    }

    /// The switches stand here. What the board doesn't know stays as it was.
    ///
    /// A place without an effect turns the effect off, and what is inside rings out. The light never blinks for something
    /// that nobody can hear, and nothing starts by itself when the switch is turned back.
    pub(crate) fn chosen(&mut self, choice: Choice) {
        if (1..=PLACES).contains(&choice.effect) {
            self.choice.effect = choice.effect;
            self.on &= self.is_effect();
        }
        if (1..=3).contains(&choice.channel) {
            self.choice.channel = choice.channel;
        }
    }

    fn is_effect(&self) -> bool {
        [ECHO, REVERB].contains(&self.choice.effect)
    }

    /// `ON/OFF`. As long as nobody knows what to turn on, it does nothing.
    pub(crate) fn press(&mut self) {
        self.on = !self.on && self.is_effect() && self.choice.channel > 0;
    }

    /// `BEAT`: one place further in the list, or the next one beside a time that was set by hand. `tapping`: `TAP` is held,
    /// and the tempo changes by a tenth, as on the DJM-A9.
    pub(crate) fn beat(&mut self, longer: bool, tapping: bool) {
        let way = if longer { 1 } else { -1 };
        if tapping {
            self.set_tempo(self.tempo + 0.1 * f64::from(way));
        } else if self.choice.effect == REVERB {
            let tens = if longer { self.reverb / REVERB_STEP + 1 } else { (self.reverb - 1) / REVERB_STEP };
            self.reverb = (tens * REVERB_STEP).clamp(1, 100);
        } else if self.is_effect() {
            let now = self.beats();
            // A time that is off by less than 1% is that beat.
            let next = if longer {
                BEATS.iter().position(|beat| *beat > now * 1.01)
            } else {
                BEATS.iter().rposition(|beat| *beat < now / 1.01)
            };
            self.time = next.map_or(self.time, Time::Beat);
        }
    }

    /// `TIME`. With `TAP` held it sets the tempo, as on both DJMs.
    pub(crate) fn turn(&mut self, clicks: i32, at: Micros, tapping: bool) {
        let since = at.saturating_sub(std::mem::replace(&mut self.turned, at));
        if clicks == 0 {
            return;
        }
        if tapping {
            return self.set_tempo(self.tempo + f64::from(clicks));
        }
        if self.choice.effect == REVERB {
            self.reverb = self.reverb.saturating_add(clicks).clamp(1, 100);
            return;
        }
        if !self.is_effect() {
            return;
        }
        let fast = since < FAST.saturating_mul(clicks.unsigned_abs().into());
        let by = f64::from(clicks) * if fast { 10.0 } else { 1.0 };
        let ms = (self.ms().round() + by).clamp(SHORTEST_MS, LONGEST_MS);
        // A time that is shown as the one of a beat is that beat.
        let beat = BEATS.iter().position(|beat| self.beat_ms(*beat).round() == ms);
        self.time = beat.map_or(Time::Ms(ms), Time::Beat);
    }

    /// `TAP`, with the time at which the finger was there.
    pub(crate) fn tap(&mut self, at: Micros) {
        if let Some(bpm) = self.taps.tap(at) {
            self.tempo = tempo(bpm);
            self.time = Time::Beat(ONE);
        }
    }

    fn set_tempo(&mut self, bpm: f64) {
        self.tempo = tempo(bpm);
        self.taps.forget();
    }

    fn beat_ms(&self, beats: f64) -> f64 {
        let ms = beats * 60_000.0 / self.tempo;
        // As the mixer does (rule 62). Four beats at the slowest tempo need it once.
        if ms > LONGEST_MS { ms / 2.0 } else { ms }
    }

    /// The time between two echoes.
    fn ms(&self) -> f64 {
        match self.time {
            Time::Beat(i) => self.beat_ms(BEATS.get(i).copied().unwrap_or(1.0)),
            Time::Ms(ms) => ms,
        }
    }

    fn beats(&self) -> f64 {
        match self.time {
            Time::Beat(i) => BEATS.get(i).copied().unwrap_or(1.0),
            Time::Ms(ms) => ms * self.tempo / 60_000.0,
        }
    }

    /// The place in [`BEATS`] counted from 1, or 0. Then the time in ms: of the echo, or until the reverb is 60 dB quieter
    /// (rule 66).
    pub(crate) fn shown(&self) -> (u8, u16) {
        if self.choice.effect == REVERB {
            let part = ((f64::from(self.reverb) / 100.0 - 0.01) / 0.98).clamp(0.0, 1.0);
            return (0, (400.0 * 20.0_f64.powf(part)).round() as u16);
        }
        if !self.is_effect() {
            return (0, 0);
        }
        let beat = match self.time {
            Time::Beat(i) => i as u8 + 1,
            Time::Ms(_) => 0,
        };
        (beat, self.ms().round() as u16)
    }

    /// The number for each of the mixer's controls that belongs to the effect, except how much of it.
    pub(crate) fn value(&self, control: Control) -> Option<f64> {
        let goes = |effect, channel| {
            let bit = if channel == Channel::A { 1 } else { 2 };
            f64::from(u8::from(self.on && self.choice.effect == effect && self.choice.channel & bit != 0))
        };
        // The mixer counts in beats. A time in ms is a number of beats at a tempo that never changes, so that a new tempo
        // doesn't move it. No single tempo reaches from the shortest time to the longest one.
        let (time, bpm) = match self.time {
            Time::Beat(_) => (self.beats(), self.tempo),
            Time::Ms(ms) if ms >= 62.5 => (ms / 1_000.0, 60.0),
            Time::Ms(ms) => (ms / 240.0, TEMPO.1),
        };
        match control {
            Control::Echo(channel) => Some(goes(ECHO, channel)),
            Control::Reverb(channel) => Some(goes(REVERB, channel)),
            Control::EchoBeats => Some(time),
            Control::Tempo => Some(bpm),
            Control::ReverbLength => Some(f64::from(self.reverb) / 100.0),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: Micros = 1_000;

    fn echo() -> Effect {
        let mut e = Effect::new();
        e.chosen(Choice { effect: ECHO, channel: 1 });
        e
    }

    /// The time that the mixer makes of the two numbers, in ms.
    fn made(e: &Effect) -> f64 {
        let [beats, bpm] = [Control::EchoBeats, Control::Tempo].map(|c| {
            let (low, _, high) = c.range();
            let value = e.value(c).unwrap() as f32;
            assert!((low..=high).contains(&value), "{c:?} {value}");
            f64::from(value)
        });
        let ms = beats * 60_000.0 / bpm;
        if ms > 4_000.0 { ms / 2.0 } else { ms }
    }

    fn taps(e: &mut Effect, times: &[u64]) -> Vec<f64> {
        times.iter().map(|ms| (e.tap(ms * MS), e.tempo).1).collect()
    }

    #[test]
    fn three_taps_give_the_tempo_and_one_beat() {
        let mut e = echo();
        assert_eq!(taps(&mut e, &[5_000, 5_480, 5_960, 6_440]), [120.0, 120.0, 125.0, 125.0]);
        assert_eq!(e.shown(), (6, 480));
        assert_eq!(made(&e), 480.0);
    }

    #[test]
    fn a_wrong_tap_never_gives_a_wrong_tempo() {
        let mut e = echo();
        taps(&mut e, &[0, 480, 960, 1_440]);
        // One beat was left out, then an extra tap, then a finger that slips by 60 ms. The tempo stays near the right one.
        for (times, most) in [
            (vec![2_400, 2_880, 3_360, 3_840], 0.0),
            (vec![4_000, 4_320, 4_800, 5_280, 5_760], 0.0),
            (vec![6_300, 6_720, 7_200], 6.0),
        ] {
            for bpm in taps(&mut e, &times) {
                assert!((bpm - 125.0).abs() <= most, "{times:?}: {bpm}");
            }
        }
        // Somebody taps to another track without a pause. Three taps later it is known.
        assert_eq!(taps(&mut e, &[7_600, 8_000, 8_400]).last(), Some(&150.0));
        // Two taps after a pause mean nothing yet.
        assert_eq!(taps(&mut e, &[20_000, 20_500]), [150.0, 150.0]);
    }

    #[test]
    fn many_taps_are_better_than_three() {
        // Taps that are off by up to 20 ms, always the same ones.
        let off = |i: u64| [0, 17, 4, 20, 9, 1, 13, 6, 18, 2][i as usize % 10];
        let mut e = echo();
        let all = taps(&mut e, &(0..30).map(|i| i * 480 + off(i)).collect::<Vec<_>>());
        assert!(all[2..].iter().all(|bpm| (bpm - 125.0).abs() < 5.0), "{all:?}");
        assert!(all[9..].iter().all(|bpm| (bpm - 125.0).abs() < 0.8), "{all:?}");
    }

    #[test]
    fn beat_goes_through_the_list_and_stops_at_its_ends() {
        let mut e = echo();
        assert_eq!(e.shown(), (4, 250));
        let up: Vec<_> = (0..5).map(|_| (e.beat(true, false), e.shown()).1).collect();
        assert_eq!(up, [(5, 375), (6, 500), (7, 1_000), (8, 2_000), (8, 2_000)]);
        for _ in 0..20 {
            e.beat(false, false);
        }
        assert_eq!(e.shown(), (1, 31));
        assert_eq!(made(&e), 31.25);
    }

    #[test]
    fn time_goes_beside_the_beats_and_back() {
        let mut e = echo();
        let second = 1_000 * MS;
        e.turn(3, second, false);
        assert_eq!(e.shown(), (0, 253));
        assert!((made(&e) - 253.0).abs() < 1e-3);
        // It stays when the tempo changes.
        e.turn(5, 2 * second, true);
        assert_eq!((e.tempo, e.shown()), (125.0, (0, 253)));
        assert!((made(&e) - 253.0).abs() < 1e-3);
        e.beat(true, false);
        assert_eq!(e.shown(), (5, 360));
        e.beat(false, false);
        e.turn(3, 3 * second, false);
        e.turn(-3, 4 * second, false);
        assert_eq!(e.shown(), (4, 240));
        // Fast clicks count ten times, and both ends hold.
        e.turn(2, 4 * second + 30 * MS, false);
        assert_eq!(e.shown(), (0, 260));
        for (clicks, ms) in [(i32::MAX, 4_000), (i32::MIN, 15)] {
            e.turn(clicks, 9 * second, false);
            assert_eq!(e.shown(), (0, ms));
            assert!((made(&e) - f64::from(ms)).abs() < 1e-3);
        }
    }

    #[test]
    fn every_time_reaches_the_mixer_as_it_is_shown() {
        let mut e = echo();
        for bpm in [40.0, 63.7, 120.0, 174.0, 250.0] {
            e.set_tempo(bpm);
            e.time = Time::Ms(SHORTEST_MS);
            for i in 0..4_000 {
                e.turn(1, i * 1_000 * MS, false);
                let (beat, ms) = e.shown();
                assert!((made(&e) - f64::from(ms)).abs() < 0.501, "{bpm} {ms} {}", made(&e));
                assert!(beat > 0 || (made(&e) - f64::from(ms)).abs() < 1e-3);
            }
        }
    }

    #[test]
    fn the_reverb_takes_percent() {
        let mut e = echo();
        e.chosen(Choice { effect: REVERB, channel: 0 });
        assert_eq!(e.choice, Choice { effect: 2, channel: 1 });
        assert_eq!(e.shown(), (0, 1_789));
        e.turn(4, 0, false);
        e.beat(true, false);
        assert_eq!(e.value(Control::ReverbLength), Some(0.6));
        let steps: Vec<i32> = [false, false, true].map(|longer| (e.beat(longer, false), e.reverb).1).to_vec();
        assert_eq!(steps, [50, 40, 50]);
        for (longer, ms, part) in [(true, 8_000, 1.0), (false, 400, 0.01)] {
            for _ in 0..12 {
                e.beat(longer, false);
            }
            assert_eq!((e.shown(), e.value(Control::ReverbLength)), ((0, ms), Some(part)));
        }
        assert_eq!(e.time, Time::Beat(HALF), "the echo keeps its own time");
    }

    #[test]
    fn nothing_goes_on_before_the_switches_are_known() {
        let mut e = Effect::new();
        e.press();
        assert!(!e.on);
        e.chosen(Choice { effect: 9, channel: 7 });
        assert_eq!(e.choice, Choice::default());
        e.chosen(Choice { effect: 3, channel: 3 });
        e.press();
        assert!(!e.on, "there is no third effect");
        e.chosen(Choice { effect: REVERB, channel: 3 });
        e.press();
        let on = [Channel::A, Channel::B].map(|c| [Control::Echo(c), Control::Reverb(c)].map(|c| e.value(c).unwrap()));
        assert_eq!(on, [[0.0, 1.0]; 2]);
    }
}
