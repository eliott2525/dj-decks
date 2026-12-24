//! What a moving control adds to a low note.
//!
//! A note of 50 Hz has nothing above 3 kHz, so what appears there while a control moves was made by the mixer. Not all of it
//! is a fault. A note that gets quieter in 10 ms isn't a single note any more, and even a perfect mixer makes some
//! high sound then. So each measure stands next to a second one: [`Change::must_db`] is what the move makes when the control
//! runs exactly as rule 5 says, in every frame, with no steps. Far above it, there is a real click.

use super::fourier::{Complex, one};
use super::{click, db, frames, ideal, knob, open_with, slide, through};
use crate::{Mix, at, signals};
use mixer_core::{Channel, Control, Frame, Move};
use std::f64::consts::{PI, TAU};

/// One control that moves, and where the others stand.
#[derive(Debug, Clone)]
pub struct Case {
    pub name: String,
    pub control: Control,
    /// Numbers as they are sent.
    pub from: f64,
    pub to: f64,
    pub others: Vec<(Control, f64)>,
    /// The peak of the note.
    pub level: f64,
    /// How long the note plays before the move, so that the effects are full.
    pub before: f64,
    /// Whether [`must_make`] can say something about it.
    pub known: bool,
}

/// The two controls that can't be known are the ones that choose a place in the memory of an effect.
impl Case {
    pub fn new(name: &str, control: Control, from: f64, to: f64, others: &[(Control, f64)]) -> Self {
        use Control::*;
        let effect = others.iter().any(|(c, _)| matches!(c, EchoAmount | ReverbAmount | Echo(_) | Reverb(_)));
        Self {
            name: name.to_string(),
            control,
            from,
            to,
            others: others.to_vec(),
            level: 1.0,
            before: if effect { 2.6 } else { 0.25 },
            known: !matches!(control, EchoBeats | Tempo | ReverbLength | Echo(_) | Reverb(_)),
        }
    }

    pub fn loud(mut self, level: f64) -> Self {
        self.level = level;
        self.name += ", limiter at work";
        self
    }

    pub fn back(&self) -> Self {
        Self { from: self.to, to: self.from, ..self.clone() }
    }
}

/// Every control from end to end, alone and where it could be worst. The other direction is made with [`Case::back`].
pub fn cases() -> Vec<Case> {
    use Control::*;
    let a = Channel::A;
    let (echo, reverb) = ((Echo(a), 1.0), (Reverb(a), 1.0));
    let mut all = vec![
        Case::new("gain", Gain(a), -1.0, 1.0, &[]),
        Case::new("gain, middle to left", Gain(a), 0.0, -1.0, &[]),
        Case::new("bass", Low(a), -1.0, 1.0, &[]),
        Case::new("bass, middle to left", Low(a), 0.0, -1.0, &[]),
        Case::new("bass, the others off", Low(a), -1.0, 1.0, &[(Mid(a), -1.0), (High(a), -1.0)]),
        Case::new("bass, 26 dB setting", Low(a), -1.0, 1.0, &[(Kill, 0.0)]),
        Case::new("middle", Mid(a), -1.0, 1.0, &[]),
        Case::new("middle, the others off", Mid(a), -1.0, 1.0, &[(Low(a), -1.0), (High(a), -1.0)]),
        Case::new("middle, bass off", Mid(a), -1.0, 1.0, &[(Low(a), -1.0)]),
        Case::new("treble", High(a), -1.0, 1.0, &[]),
        Case::new("treble, the others off", High(a), -1.0, 1.0, &[(Low(a), -1.0), (Mid(a), -1.0)]),
        Case::new("filter", Filter(a), -1.0, 1.0, &[]),
        Case::new("filter, middle to left", Filter(a), 0.0, -1.0, &[]),
        Case::new("filter, middle to right", Filter(a), 0.0, 1.0, &[]),
        Case::new("filter, most lift", Filter(a), -1.0, 1.0, &[(Resonance, 1.0)]),
        Case::new("filter, no lift", Filter(a), -1.0, 1.0, &[(Resonance, 0.0)]),
        Case::new("lift, filter at the left", Resonance, 0.0, 1.0, &[(Filter(a), -1.0)]),
        Case::new("lift, filter near 100 Hz", Resonance, 0.0, 1.0, &[(Filter(a), 0.4)]),
        Case::new("kill setting, bass off", Kill, 0.0, 1.0, &[(Low(a), -1.0)]),
        Case::new("kill setting, all off", Kill, 0.0, 1.0, &[(Low(a), -1.0), (Mid(a), -1.0), (High(a), -1.0)]),
        Case::new("slider", Slider(a), 0.0, 1.0, &[]),
        Case::new("Cue button", Cue(a), 0.0, 1.0, &[]),
        Case::new("blend", Blend, 0.0, 1.0, &[]),
        Case::new("blend, nothing cued", Blend, 0.0, 1.0, &[(Cue(a), 0.0)]),
        Case::new("headphones volume", Phones, 0.0, 1.0, &[]),
        Case::new("main volume", Main, 0.0, 1.0, &[]),
        Case::new("Echo button, half", Echo(a), 0.0, 1.0, &[(EchoAmount, 0.5)]),
        Case::new("Echo button, all", Echo(a), 0.0, 1.0, &[(EchoAmount, 1.0)]),
        Case::new("echo amount", EchoAmount, 0.0, 1.0, &[echo]),
        Case::new("echo time", EchoBeats, 0.0625, 4.0, &[echo, (EchoAmount, 1.0)]),
        Case::new("tempo", Tempo, 40.0, 250.0, &[echo, (EchoAmount, 1.0)]),
        Case::new("Reverb button, half", Reverb(a), 0.0, 1.0, &[(ReverbAmount, 0.5)]),
        Case::new("Reverb button, all", Reverb(a), 0.0, 1.0, &[(ReverbAmount, 1.0)]),
        Case::new("reverb amount", ReverbAmount, 0.0, 1.0, &[reverb]),
        Case::new("reverb length", ReverbLength, 0.0, 1.0, &[reverb, (ReverbAmount, 1.0)]),
        Case::new(
            "slider, echo and reverb on",
            Slider(a),
            0.0,
            1.0,
            &[echo, reverb, (EchoAmount, 0.5), (ReverbAmount, 0.5)],
        ),
    ];
    // A note that is 7 dB too loud, so the limiter always has something to do.
    let loud = [
        Case::new("gain", Gain(a), -1.0, 1.0, &[]),
        Case::new("bass", Low(a), -1.0, 1.0, &[]),
        Case::new("filter", Filter(a), -1.0, 1.0, &[]),
        Case::new("slider", Slider(a), 0.0, 1.0, &[]),
        Case::new("Cue button", Cue(a), 0.0, 1.0, &[]),
        Case::new("blend", Blend, 0.0, 1.0, &[]),
        Case::new("headphones volume", Phones, 0.0, 1.0, &[]),
        Case::new("main volume", Main, 0.0, 1.0, &[]),
    ];
    all.extend(loud.into_iter().map(|c| c.loud(4.0)));
    all
}

/// The loudest moment above 3 kHz while a control moved, in dB of a track at full volume.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Change {
    pub room_db: f64,
    pub phones_db: f64,
    /// The same piece of the same sound with a control that never moves.
    pub still_db: f64,
    /// The same move with a note that is far too quiet for the limiter, counted up again.
    pub free_db: f64,
    /// What even a perfect mixer makes, when it is known.
    pub must_db: Option<f64>,
}

impl Change {
    pub fn worst_db(self) -> f64 {
        self.room_db.max(self.phones_db)
    }

    /// The most that a hand of 50 ms may make: -80 dB. A filter whose edge runs through nine octaves in that time can't reach
    /// this, whoever builds it. So the filter knob may be 3 dB louder than a perfect filter with the same hand.
    pub fn limit_db(self, control: Control) -> f64 {
        match (control, self.must_db) {
            (Control::Filter(_), Some(must)) => (must + 3.0).max(-80.0),
            _ => -80.0,
        }
    }
}

/// A note that rises and falls so slowly that its start is no click.
pub fn long_note(hz: f64, level: f64, rate: u32, n: usize) -> Vec<Frame> {
    let rise = frames(0.1, rate) as f64;
    (0..n)
        .map(|i| {
            let r = 0.5 - 0.5 * (PI * (i as f64 / rise).min(1.0)).cos();
            let x = (level * r * (TAU * hz * i as f64 / f64::from(rate)).sin()) as f32;
            [x; 2]
        })
        .collect()
}

/// Where the hand is: it moves evenly and needs `hand` seconds from end to end of the case.
fn hand_at(case: &Case, hand: f64, seconds: f64) -> f64 {
    let way = if seconds < 0.0 {
        0.0
    } else if hand == 0.0 {
        1.0
    } else {
        (seconds / hand).min(1.0)
    };
    case.from + (case.to - case.from) * way
}

/// The moves of the hand. It is read every millisecond, as a good control surface is.
fn moves(case: &Case, hand: f64, rate: u32) -> Vec<Move> {
    let start = frames(case.before, rate);
    let mut moves = open_with(&case.others);
    moves.push(at(0, case.control, case.from as f32));
    let count = (hand * 1000.0).round() as usize;
    for i in if count == 0 { 0..=0 } else { 1..=count } {
        let seconds = i as f64 / 1000.0;
        moves.push(at(start + frames(seconds, rate), case.control, hand_at(case, hand, seconds) as f32));
    }
    moves
}

/// Times this, no note is loud enough for the limiter. A power of two changes no digit.
const QUIET: f32 = 1.0 / 64.0;

/// Moves the control once, and measures. `make` gives a new mixer, and `known` is what [`still`] measured for this note.
pub fn change<M: Mix>(make: impl Fn() -> M, case: &Case, hz: f64, hand: f64, known: Option<&Still>) -> Change {
    let rate = make().rate();
    let start = frames(case.before, rate);
    // Long enough for the slowest thing that starts with a move: a blend of the echo after half a second of rest.
    let after = if matches!(case.control, Control::EchoBeats | Control::Tempo) { 0.7 } else { 0.1 };
    let sound = long_note(hz, case.level, rate, start + frames(hand + after, rate));
    let piece = |s: &[Frame]| click(&s[start - frames(0.03, rate)..], rate).db;
    let moved = through(&mut make(), &moves(case, hand, rate), &sound);
    let quiet = sound.iter().map(|x| x.map(|n| n * QUIET)).collect::<Vec<Frame>>();
    let free = through(&mut make(), &moves(case, hand, rate), &quiet);
    let still = through(&mut make(), &moves(case, hand, rate)[..open_with(&case.others).len() + 1], &sound);
    Change {
        room_db: piece(&moved.room),
        phones_db: piece(&moved.phones),
        still_db: piece(&still.room).max(piece(&still.phones)),
        free_db: piece(&free.room).max(piece(&free.phones)) - db(f64::from(QUIET)),
        must_db: if case.known { must_make(known, case, hz, hand, rate) } else { None },
    }
}

/// How far a control is on its way, from the number that was sent (rule 2), and back.
fn place(control: Control, value: f64) -> f64 {
    let (low, _, high) = control.range();
    if control.is_switch() {
        f64::from(u8::from(value >= 0.5))
    } else if low < 0.0 {
        value.signum() * ((value.abs() - 0.02) / 0.97).clamp(0.0, 1.0)
    } else if high == 1.0 {
        ((value - 0.01) / 0.98).clamp(0.0, 1.0)
    } else {
        value
    }
}

fn value(control: Control, place: f64) -> f64 {
    if control.range().0 < 0.0 { knob(place) } else { slide(place) }
}

/// How a note comes out with the control standing still at many places from one end to the other, in the room and in the
/// headphones. It is the same for both directions and for every hand.
pub struct Still {
    curves: [Vec<Complex>; 2],
}

/// Measures [`Still`] for each note. Nothing when the case is not [`Case::known`].
pub fn still<M: Mix>(make: impl Fn() -> M, case: &Case, hz: &[f64]) -> Vec<Still> {
    let effect = case.before > 1.0;
    let mut all: Vec<Still> = hz.iter().map(|_| Still { curves: [Vec::new(), Vec::new()] }).collect();
    let count = match (case.known, case.control.is_switch()) {
        (false, _) => return Vec::new(),
        _ if matches!(case.control, Control::Filter(_)) => return Vec::new(),
        (_, true) => 2,
        _ if effect => 21,
        _ => 61,
    };
    let (settle, ring) = (0.05, if effect { 2.6 } else { 0.2 });
    for i in 0..count {
        let place = lowest(case.control) + (1.0 - lowest(case.control)) * i as f64 / (count - 1) as f64;
        let mut others = case.others.clone();
        others.push((case.control, if case.control.is_switch() { place } else { value(case.control, place) }));
        let mut mix = make();
        let rate = mix.rate();
        let sound = signals::impulse(0.0625, frames(settle, rate), frames(settle + ring, rate));
        let heard = through(&mut mix, &open_with(&others), &sound);
        for (s, &hz) in all.iter_mut().zip(hz) {
            for (curve, out) in s.curves.iter_mut().zip([&heard.room, &heard.phones]) {
                curve.push(one(out[frames(settle, rate)..].iter().map(|x| f64::from(x[0]) / 0.0625), hz, rate));
            }
        }
    }
    all
}

/// The place that belongs to the lowest number.
fn lowest(control: Control) -> f64 {
    if control.range().0 < 0.0 { -1.0 } else { 0.0 }
}

/// The loudest moment above 3 kHz that the move itself makes, when the place follows the hand as in rule 5 and is new in every
/// frame. It draws the note with exactly the volumes and phases of [`Still`]. For the filter knob it runs the note through a
/// perfect filter instead, because the memory of a filter whose edge moves has a say too.
fn must_make(known: Option<&Still>, case: &Case, hz: f64, hand: f64, rate: u32) -> Option<f64> {
    let start = frames(0.03, rate);
    let n = frames(hand + 0.13, rate);
    let hand_place = |i: usize| {
        let seconds = (i as f64 - start as f64) / f64::from(rate);
        // The hand is read every millisecond.
        place(
            case.control,
            hand_at(case, hand, if hand == 0.0 { seconds } else { (seconds * 1000.0).floor() / 1000.0 }),
        )
    };
    let places = ideal::follow((0..n).map(hand_place), place(case.control, case.from), f64::from(rate));
    let wave = |i: usize| TAU * hz * i as f64 / f64::from(rate);
    let level =
        |sound: Vec<f64>| click(&sound.iter().map(|x| [(case.level * x) as f32; 2]).collect::<Vec<Frame>>(), rate).db;
    if matches!(case.control, Control::Filter(_)) {
        let setting = case.others.iter().find(|(c, _)| *c == Control::Resonance).map_or(0.4, |(_, v)| *v);
        // The filter first hears the note for a while, so that its own start is over.
        let before = frames(0.5, rate);
        let note = (0..before + n).map(|i| wave(i).sin());
        let way = (0..before + n).map(|i| places[i.saturating_sub(before)]);
        return Some(level(ideal::moving_filter(note, way, ideal::lift_db(setting), rate).split_off(before)));
    }
    let loudest = known?.curves.iter().map(|curve| {
        let drawn = places.iter().enumerate().map(|(i, &p)| {
            let v = between(curve, case.control, p);
            v.re * wave(i).sin() + v.im * wave(i).cos()
        });
        level(drawn.collect())
    });
    Some(loudest.fold(f64::NEG_INFINITY, f64::max))
}

/// A curve that was measured at some places, at any place in between. Most controls follow another law on each side of their
/// middle, so the middle can be a corner, and each half is drawn on its own.
fn between(curve: &[Complex], control: Control, place: f64) -> Complex {
    let last = curve.len() - 1;
    let x = ((place - lowest(control)) / (1.0 - lowest(control)) * last as f64).clamp(0.0, last as f64);
    let k = (x as usize).min(last - 1);
    let t = x - k as f64;
    if last < 4 {
        let (b, c) = (curve[k], curve[k + 1]);
        return Complex { re: b.re + (c.re - b.re) * t, im: b.im + (c.im - b.im) * t };
    }
    let (from, to) = if k < last / 2 { (0, last / 2) } else { (last / 2, last) };
    let part = |of: fn(&Complex) -> f64| {
        let (b, c) = (of(&curve[k]), of(&curve[k + 1]));
        // At the end of a half, the curve goes on as it came.
        let a = if k > from { of(&curve[k - 1]) } else { 3.0 * b - 3.0 * c + of(&curve[k + 2]) };
        let d = if k + 1 < to { of(&curve[k + 2]) } else { 3.0 * c - 3.0 * b + a };
        // The usual cubic curve through four points (Catmull and Rom).
        b + 0.5 * t * (c - a + t * (2.0 * a - 5.0 * b + 4.0 * c - d + t * (3.0 * (b - c) + d - a)))
    };
    Complex { re: part(|x| x.re), im: part(|x| x.im) }
}

/// One line of the table of clicks.
#[derive(Debug, Clone)]
pub struct Line {
    pub name: String,
    pub control: Control,
    pub way: &'static str,
    pub hz: f64,
    pub hand: f64,
    pub rate: u32,
    pub change: Change,
}

impl Line {
    /// Where the sound above 3 kHz comes from. An explanation counts when it is at most 3 dB quieter than what was measured.
    pub fn from(&self) -> &'static str {
        let c = self.change;
        let explains = |db: f64| c.worst_db() <= db + 3.0;
        match c.must_db {
            _ if c.worst_db() < -120.0 => "nothing",
            _ if !explains(c.free_db) => "the limiter",
            None => "not known",
            Some(must) if explains(must) => "the move",
            Some(_) => "the mixer",
        }
    }
}

/// Moves every case both ways, for each note, hand and rate. The worst one comes first. Two cases run at the same time.
pub fn table<M: Mix>(
    make: impl Fn(u32) -> M + Sync,
    cases: &[Case],
    hz: &[f64],
    hands: &[f64],
    rates: &[u32],
) -> Vec<Line> {
    let one = |case: &Case, rate: u32| {
        let known = still(|| make(rate), case, hz);
        let mut lines = Vec::new();
        for (way, case) in [("there", case.clone()), ("back", case.back())] {
            for (i, &hz) in hz.iter().enumerate() {
                // A button has no slow hand: it is pressed or not.
                for &hand in hands.iter().filter(|&&h| h == 0.0 || !case.control.is_switch()) {
                    let change = change(|| make(rate), &case, hz, hand, known.get(i));
                    lines.push(Line { name: case.name.clone(), control: case.control, way, hz, hand, rate, change });
                }
            }
        }
        lines
    };
    let jobs: Vec<(&Case, u32)> = rates.iter().flat_map(|&r| cases.iter().map(move |c| (c, r))).collect();
    let half = |odd: usize| -> Vec<Line> { jobs.iter().skip(odd).step_by(2).flat_map(|(c, r)| one(c, *r)).collect() };
    let mut lines = std::thread::scope(|s| {
        let other = s.spawn(|| half(1));
        let mut lines = half(0);
        lines.extend(other.join().expect("the second half was measured"));
        lines
    });
    lines.sort_by(|a, b| b.change.worst_db().total_cmp(&a.change.worst_db()));
    lines
}

/// A line as text.
pub fn show(l: &Line) -> String {
    let c = l.change;
    let number = |x: f64| if x < -200.0 { "  none".to_string() } else { format!("{x:6.1}") };
    format!(
        "{:<38} {:<5} {:>4.0} Hz {:>4.0} ms {:>6}  room {}  phones {}  still {}  free {}  must {}  {}",
        l.name,
        l.way,
        l.hz,
        l.hand * 1000.0,
        l.rate,
        number(c.room_db),
        number(c.phones_db),
        number(c.still_db),
        number(c.free_db),
        c.must_db.map_or("     ?".to_string(), number),
        l.from()
    )
}
