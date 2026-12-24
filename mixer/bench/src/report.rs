//! Measures a mixer against the targets of `mixer/SPEC.md`, "How we measure", and gives one line for each.
//!
//! The tests in `bench/tests/` ask the same questions at many more places. This is the short form, for people.

use crate::measure::curve::{answer, curve, point, quarter_turn, spread};
use crate::measure::ideal::{self, Scale};
use crate::measure::{
    self, both_through, db, echo, follow, frames, hands, knob, limiter, open, open_with, reverb, slide,
};
use crate::{Mix, at, play, signals};
use deck_bench::guard;
use mixer_core::{Channel, Control, Frame, Move};
use std::time::Instant;

use Control::*;

const A: Channel = Channel::A;
const B: Channel = Channel::B;
const RATES: [u32; 4] = [44_100, 48_000, 96_000, 192_000];

/// What a number must be.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Target {
    Most(f64),
    Least(f64),
    /// This number, give or take the second one.
    Near(f64, f64),
    /// It is shown, and no target exists.
    Shown,
}

/// One line of the report.
#[derive(Debug, Clone)]
pub struct Row {
    pub what: &'static str,
    pub on: String,
    pub measured: f64,
    pub unit: &'static str,
    pub target: Target,
}

impl Row {
    fn new(what: &'static str, on: impl Into<String>, measured: f64, unit: &'static str, target: Target) -> Self {
        Self { what, on: on.into(), measured, unit, target }
    }

    /// A number that isn't a number never passes.
    pub fn passed(&self) -> bool {
        match self.target {
            Target::Most(most) => self.measured <= most,
            Target::Least(least) => self.measured >= least,
            Target::Near(wanted, by) => (self.measured - wanted).abs() <= by,
            Target::Shown => true,
        }
    }

    pub fn target_text(&self) -> String {
        match self.target {
            Target::Most(x) => format!("at most {x}"),
            Target::Least(x) => format!("at least {x}"),
            Target::Near(x, by) => format!("{x} +- {by}"),
            Target::Shown => "shown".to_string(),
        }
    }

    pub fn json(&self) -> String {
        // JSON has no word for infinite, so nothing at all is null.
        let measured = if self.measured.is_finite() { self.measured.to_string() } else { "null".to_string() };
        format!(
            r#"{{"what":{:?},"on":{:?},"measured":{measured},"unit":{:?},"target":{:?},"passed":{}}}"#,
            self.what,
            self.on,
            self.unit,
            self.target_text(),
            self.passed()
        )
    }
}

/// The largest number of a row of numbers. Something that isn't a number wins.
fn most(all: impl IntoIterator<Item = f64>) -> f64 {
    all.into_iter().fold(f64::NEG_INFINITY, |m, x| if x.is_nan() || m.is_nan() { f64::NAN } else { m.max(x) })
}

/// Everything except the time.
pub fn rows<M: Mix>(make: impl Fn(u32) -> M + Sync + Copy) -> Vec<Row> {
    let mut rows = Vec::new();
    rows.extend(volumes(make));
    rows.extend(eq(make));
    rows.extend(filter(make));
    rows.extend(clicks(make));
    rows.extend(distortion(make));
    rows.extend(echoes(make));
    rows.extend(room(make));
    rows.extend(limits(make));
    rows.extend(lights(make));
    rows.extend(memory(make));
    rows
}

pub fn volumes<M: Mix>(make: impl Fn(u32) -> M) -> Vec<Row> {
    let mut rows = Vec::new();
    let different = most(RATES.map(|rate| {
        let start = frames(0.05, rate);
        let mut sound = signals::silence(start);
        sound.extend(signals::noise(1, 1.0, rate as usize));
        // What comes out was doubled, so it must be the input itself.
        let out = measure::through(&mut make(rate), &open(), &sound).room;
        out[start..].iter().zip(&sound[start..]).filter(|(a, b)| a != b).count() as f64
    }));
    rows.push(Row::new("Unchanged in the middle", "noise, 4 rates", different, "frames", Target::Most(0.0)));
    let late = most(RATES.map(|r| (make(r).delay() as f64 * 1000.0 / f64::from(r) - 1.5).abs()));
    rows.push(Row::new("Delay", "away from 1.5 ms, 4 rates", late, "ms", Target::Most(0.02)));

    let rate = 48_000;
    let mut moves = open_with(&[(Main, 0.0)]);
    moves.push(at(4800, Main, 1.0));
    let places: Vec<f64> = follow::volumes(&mut make(rate), &moves, 0, 0.3).room.iter().map(|v| v.sqrt()).collect();
    let time = |part| follow::time_to(part, &places, 4800, rate) * 1000.0;
    rows.push(Row::new("Follows the hand", "half of the way, main volume", time(0.5), "ms", Target::Near(4.0, 0.5)));
    rows.push(Row::new("Follows the hand", "99% of the way", time(0.99), "ms", Target::Near(13.0, 1.0)));
    let last = places[places.len() - 1];
    let still = places[4800 + 1440 + 16..].iter().filter(|p| **p != last).count() as f64;
    rows.push(Row::new("Follows the hand", "not at its place after 30 ms", still, "frames", Target::Most(0.0)));

    let room = |places: &[(Control, f64)], channel| follow::settled(&mut make(rate), &open_with(places), channel).0;
    let phones = |places: &[(Control, f64)], channel| follow::settled(&mut make(rate), &open_with(places), channel).1;
    for (on, place, wanted, by) in [("right end", 1.0, 9.0, 0.05), ("half to the left", -0.5, -13.0, 0.5)] {
        rows.push(Row::new("Gain", on, db(room(&[(Gain(A), knob(place))], 0)), "dB", Target::Near(wanted, by)));
    }
    rows.push(Row::new("Gain", "left end", room(&[(Gain(A), -1.0)], 0), "", Target::Most(0.0)));
    for (what, control) in [("Slider", Slider(A)), ("Main volume", Main), ("Headphones volume", Phones)] {
        let level =
            |place| if control == Phones { phones(&[(control, place)], 0) } else { room(&[(control, place)], 0) };
        let off = most((0..=20).map(|i| (level(slide(f64::from(i) / 20.0)) - (f64::from(i) / 20.0).powi(2)).abs()));
        rows.push(Row::new(what, "away from the square, 21 places", off, "", Target::Most(1e-6)));
    }
    let blend = |place: f64| {
        let cued = phones(&[(Blend, slide(place)), (Slider(A), 0.0)], 0);
        (cued, phones(&[(Blend, slide(place)), (Slider(B), 1.0)], 1))
    };
    let circle = most((0..=20).map(|i| {
        let (cued, room) = blend(f64::from(i) / 20.0);
        (cued.hypot(room) - 1.0).abs()
    }));
    rows.push(Row::new("Blend", "away from the circle, 21 places", circle, "", Target::Most(1e-6)));
    let (cued, heard) = blend(0.5);
    rows.push(Row::new("Blend", "middle, the quieter one", db(cued.min(heard)), "dB", Target::Near(-3.01, 0.05)));
    let loud = signals::note(1000.0, 1.0, rate, 9600);
    let one = measure::peak(&measure::through(&mut make(rate), &open(), &loud).room) / 2.0;
    rows.push(Row::new("Headroom", "one track at full volume", db(one), "dB", Target::Near(-6.02, 0.01)));
    let two = both_through(&mut make(rate), &open_with(&[(Slider(B), 1.0)]), [&loud, &loud]).room;
    rows.push(Row::new("Headroom", "two on top of each other", db(measure::peak(&two) / 2.0), "dB", Target::Shown));
    rows
}

pub fn eq<M: Mix>(make: impl Fn(u32) -> M) -> Vec<Row> {
    type Part = fn(f64, f64, Scale) -> f64;
    let parts: [(&str, Control, f64, Part); 3] = [
        ("bass", Low(A), 20.0, ideal::bass),
        ("middle", Mid(A), 707.0, ideal::middle),
        ("treble", High(A), 20_000.0, ideal::treble),
    ];
    let mut rows = Vec::new();
    for (name, control, own, ideal) in parts {
        let level = |v: f64, kill: f64| curve(&mut make(48_000), &[(control, v), (Kill, kill)], &[own], 0.2)[0].db();
        rows.push(Row::new("EQ, right end", name, level(1.0, 1.0), "dB", Target::Near(6.0, 0.5)));
        rows.push(Row::new("EQ, half to the left", name, level(knob(-0.5), 1.0), "dB", Target::Near(-12.0, 0.5)));
        rows.push(Row::new("EQ, setting off, left end", name, level(-1.0, 0.0), "dB", Target::Near(-26.0, 0.5)));
        let off = most(RATES.map(|rate| {
            let hz = spread(20.0, 20_000.0, 60);
            most([-1.0, 1.0].map(|v| {
                let g = if v < 0.0 { 0.0 } else { 2.0_f64.powf(6.0 / 6.020_6) };
                most(curve(&mut make(rate), &[(control, v)], &hz, 0.2).iter().map(|p| {
                    let wanted = db(ideal(g, p.hz, Scale::Bent(rate)));
                    (p.db().max(-60.0) - wanted.max(-60.0)).abs()
                }))
            }))
        }));
        rows.push(Row::new(
            "EQ, away from the curve",
            format!("{name} at both ends, 4 rates"),
            off,
            "dB",
            Target::Most(0.5),
        ));
    }
    let kill = |c: Control, hz: &[f64]| most(curve(&mut make(48_000), &[(c, -1.0)], hz, 0.2).iter().map(|p| p.db()));
    for (on, c, hz, wanted) in [
        ("bass, 100 Hz", Low(A), 100.0, -24.0),
        ("bass, 50 Hz", Low(A), 50.0, -48.0),
        ("bass, 25 Hz", Low(A), 25.0, -72.0),
        ("treble, 5 kHz", High(A), 5_000.0, -24.0),
        ("treble, 10 kHz", High(A), 10_000.0, -48.0),
        ("treble, 20 kHz", High(A), 20_000.0, -72.0),
    ] {
        rows.push(Row::new("EQ, how far off is off", on, kill(c, &[hz]), "dB", Target::Most(wanted)));
    }
    let middle = "EQ, how far off is off";
    rows.push(Row::new(
        middle,
        "middle, 700 to 1000 Hz",
        kill(Mid(A), &spread(700.0, 1000.0, 30)),
        "dB",
        Target::Most(-50.0),
    ));
    rows.push(Row::new(
        middle,
        "middle, 300 to 1650 Hz",
        kill(Mid(A), &spread(300.0, 1650.0, 60)),
        "dB",
        Target::Most(-18.0),
    ));
    let pairs = most([[Mid(A), High(A)], [Low(A), High(A)], [Low(A), Mid(A)]].iter().enumerate().map(|(part, off)| {
        let c = curve(&mut make(48_000), &off.map(|c| (c, -1.0)), &spread(20.0, 20_000.0, 100), 0.2);
        most(c.iter().map(|p| {
            let wanted = db(ideal::only(part, p.hz, Scale::Bent(48_000)));
            (p.db().max(-60.0) - wanted.max(-60.0)).abs()
        }))
    }));
    rows.push(Row::new("EQ, two knobs off", "away from the curve", pairs, "dB", Target::Most(0.5)));
    let mut over: f64 = f64::NEG_INFINITY;
    let places = [-1.0, -0.6, -0.1, 0.3, 1.0];
    let volume =
        |v: f64| db(curve(&mut make(48_000), &[(Low(A), v), (Mid(A), v), (High(A), v)], &[707.0], 0.1)[0].volume);
    let volumes = places.map(|p| volume(knob(p)));
    let hz = spread(20.0, 20_000.0, 60);
    for (i, low) in places.iter().enumerate() {
        for (j, mid) in places.iter().enumerate() {
            for (k, high) in places.iter().enumerate() {
                let knobs = [(Low(A), knob(*low)), (Mid(A), knob(*mid)), (High(A), knob(*high))];
                let loudest = volumes[i].max(volumes[j]).max(volumes[k]);
                if loudest.is_finite() {
                    over = over.max(most(curve(&mut make(48_000), &knobs, &hz, 0.1).iter().map(|p| p.db())) - loudest);
                }
            }
        }
    }
    rows.push(Row::new("EQ, over its loudest knob", "125 places of the knobs", over, "dB", Target::Most(0.01)));
    rows
}

pub fn filter<M: Mix>(make: impl Fn(u32) -> M) -> Vec<Row> {
    let (mut edge, mut lift, mut shape): (f64, f64, f64) = (0.0, 0.0, 0.0);
    for rate in RATES {
        for place in [-1.0, -0.7, -0.5, -0.31, -0.2, -0.1, 0.1, 0.2, 0.31, 0.5, 0.7, 1.0] {
            let heard = answer(&mut make(rate), &[(Filter(A), knob(place))], 1.0);
            let wanted = ideal::edge(place);
            let top = (wanted * 1.5).min(0.499 * f64::from(rate));
            let Some((hz, db_there)) = quarter_turn(&heard, wanted / 1.5, top, rate) else {
                edge = f64::NAN;
                continue;
            };
            edge = most([edge, (hz / wanted - 1.0).abs() * 100.0]);
            if f64::abs(place) > 0.3 {
                lift = most([lift, (db_there - 3.0).abs()]);
                shape = most(
                    spread(20.0, 20_000.0, 40)
                        .iter()
                        .map(|&hz| {
                            let wanted = db(ideal::filter(wanted, 3.0, place < 0.0, hz, Scale::Bent(rate)));
                            (point(&heard, hz, rate).db().max(-60.0) - wanted.max(-60.0)).abs()
                        })
                        .chain([shape]),
                );
            }
        }
    }
    vec![
        Row::new("Filter, edge", "12 places, 4 rates", edge, "%", Target::Most(3.0)),
        Row::new("Filter, lift", "away from 3 dB, 6 places, 4 rates", lift, "dB", Target::Most(0.5)),
        Row::new("Filter, slope", "away from the curve", shape, "dB", Target::Most(0.5)),
    ]
}

/// The worst case of each control with a hand of 50 ms, and with a jump. For the filter knob the target is the perfect filter.
pub fn clicks<M: Mix>(make: impl Fn(u32) -> M + Sync) -> Vec<Row> {
    let mut cases = hands::cases();
    // Only the filter has to be explained here. For the others, what is measured is enough.
    for c in &mut cases {
        c.known = matches!(c.control, Filter(_));
    }
    let lines = hands::table(&make, &cases, &[50.0, 100.0], &[0.0, 0.05], &[48_000]);
    let mut rows = Vec::new();
    for case in &cases {
        let of = |hand: f64| lines.iter().filter(move |l| l.name == case.name && l.hand == hand);
        // The line that is nearest to its limit, or furthest over it.
        let over = |l: &hands::Line| l.change.worst_db() - l.change.limit_db(l.control);
        if let Some(l) = of(0.05).max_by(|a, b| over(a).total_cmp(&over(b))) {
            let on = format!("{}, {} Hz", case.name, l.hz);
            let limit = (l.change.limit_db(l.control) * 10.0).round() / 10.0;
            rows.push(Row::new("Click, hand of 50 ms", on, l.change.worst_db(), "dB", Target::Most(limit)));
        }
        // The lines are sorted, so the first one is the worst.
        if let Some(l) = of(0.0).next() {
            let on = format!("{}, {} Hz", case.name, l.hz);
            rows.push(Row::new("Click, jump", on, l.change.worst_db(), "dB", Target::Shown));
        }
    }
    rows
}

pub fn distortion<M: Mix>(make: impl Fn(u32) -> M) -> Vec<Row> {
    let worst = most(RATES.map(|rate| {
        most(
            [
                vec![],
                vec![(Gain(A), 0.5)],
                vec![(Low(A), -1.0), (Mid(A), 0.6), (High(A), 0.4)],
                vec![(Filter(A), -0.6)],
                vec![(Filter(A), 0.6)],
                vec![(Gain(A), 1.0), (Low(A), 1.0), (Mid(A), 1.0), (High(A), 1.0), (Main, 0.4), (Phones, 0.4)],
            ]
            .iter()
            .map(|places| {
                let sound = hands::long_note(1000.0, 1.0, rate, rate as usize);
                let out = measure::through(&mut make(rate), &open_with(places), &sound);
                let from = rate as usize / 2;
                most([&out.room, &out.phones].map(|s| measure::noise(&s[from..], rate).unwrap_or(f64::NAN)))
            }),
        )
    }));
    vec![Row::new("Noise and distortion", "1 kHz, 6 places, 4 rates", worst, "dB", Target::Most(-120.0))]
}

pub fn echoes<M: Mix>(make: impl Fn(u32) -> M) -> Vec<Row> {
    let (mut away, mut level, mut loss): (f64, f64, f64) = (0.0, 0.0, 0.0);
    let (mut bass, mut treble) = (0.0, 0.0);
    for rate in RATES {
        for (beats, tempo) in [(0.5, 120.0), (0.75, 133.0), (0.25, 174.0)] {
            let gap = (beats * 60.0 / tempo * f64::from(rate)).round() as usize;
            let places = [(Echo(A), 1.0), (EchoAmount, 0.5), (EchoBeats, beats), (Tempo, tempo)];
            let e = echo::echoes(&mut make(rate), &places, gap, 5, 200);
            for (k, e1) in e.iter().enumerate() {
                away = most([away, e1.frame.map_or(f64::NAN, |f| (f as f64 - ((k + 1) * gap) as f64).abs())]);
            }
            for hz in [950.0, 1100.0, 1300.0] {
                level = most([level, e[0].db(hz).abs()]);
                loss = most(e.windows(2).map(|w| (w[1].db(hz) - w[0].db(hz) - db(0.6)).abs()).chain([loss]));
            }
            bass = e[0].db(100.0) - e[0].db(50.0);
            treble = (e[1].db(10_000.0) - e[1].db(1100.0)) - (e[0].db(10_000.0) - e[0].db(1100.0));
        }
    }
    // Rule 65: sound that has died away never comes back, also when the time gets so long that it is still in the memory.
    let rate = 48_000;
    let (end, change) = (frames(0.5, rate), frames(2.0, rate));
    let mut sound = signals::noise(9, 1.0, end);
    sound.resize(frames(9.0, rate), mixer_core::SILENCE);
    let mut moves = open_with(&[(Echo(A), 1.0), (EchoAmount, 0.5), (EchoBeats, 0.0625)]);
    moves.push(at(change, EchoBeats, 4.0));
    let out = measure::through(&mut make(rate), &moves, &sound).room;
    let back = measure::peak(&out[change..]);
    vec![
        Row::new("Echo, when it has died", "1/16 beat to 4 beats, the loudest number", back, "", Target::Most(0.0)),
        Row::new("Echo, when", "5 echoes, 3 times, 4 rates", away, "frames", Target::Most(0.0)),
        Row::new("Echo, the first one", "away from the track, 950 to 1300 Hz", level, "dB", Target::Most(0.1)),
        Row::new("Echo, each next one", "away from -4.4 dB, 950 to 1300 Hz", loss, "dB", Target::Most(0.1)),
        Row::new("Echo, bass", "50 to 100 Hz, first echo", bass, "dB/octave", Target::Near(12.0, 0.5)),
        Row::new("Echo, treble", "10 kHz, lost each time", treble, "dB", Target::Near(-3.0, 0.5)),
    ]
}

/// The length of the reverb for a place of its knob: 0.4 s, 1.8 s and 8 s, with the same factor for each part of the way.
pub fn length(place: f64) -> f64 {
    0.4 * (8.0_f64 / 0.4).powf(place)
}

pub fn room<M: Mix>(make: impl Fn(u32) -> M) -> Vec<Row> {
    let mut rows = Vec::new();
    let rate = 48_000;
    for place in [0.0, 0.5, 1.0] {
        let wanted = length(place);
        let heard = reverb::answer(&mut make(rate), slide(place), wanted * 1.5 + 0.2);
        let sides = [reverb::side(&heard, 0), reverb::side(&heard, 1)];
        let on = |text: &str| format!("{text}, length {wanted:.1} s");
        let time = |hz, from, to| sides.each_ref().map(|s| reverb::time_to_60(s, hz, rate, from, to));
        let off = most(
            [500.0, 1000.0, 2000.0]
                .into_iter()
                .flat_map(|hz| time(hz, -5.0, -65.0))
                .map(|t| (t / wanted - 1.0).abs() * 100.0),
        );
        rows.push(Row::new("Reverb, length", on("500 Hz to 2 kHz, away"), off, "%", Target::Most(10.0)));
        let bent = most([500.0, 1000.0, 2000.0].into_iter().flat_map(|hz| {
            let (early, late) = (time(hz, -5.0, -35.0), time(hz, -35.0, -65.0));
            [0, 1].map(|i| (late[i] / early[i] - 1.0).abs() * 100.0)
        }));
        rows.push(Row::new("Reverb, evenness", on("late half against early half"), bent, "%", Target::Shown));
        let high = time(8000.0, -5.0, -65.0)[0] / time(1000.0, -5.0, -65.0)[0];
        rows.push(Row::new("Reverb, 8 kHz", on("part of the length"), high, "", Target::Near(0.6, 0.1)));
        let start = sides.each_ref().map(|s| reverb::starts_ms(s, rate));
        rows.push(Row::new(
            "Reverb, start",
            on("the earlier side"),
            start[0].min(start[1]),
            "ms",
            Target::Near(5.0, 0.1),
        ));
        let at_80 = sides.each_ref().map(|s| reverb::density(s, 0.08, rate));
        rows.push(Row::new(
            "Reverb, density",
            on("at 80 ms, the worse side"),
            at_80[0].min(at_80[1]),
            "",
            Target::Least(0.9),
        ));
        let mean = sides.each_ref().map(|s| reverb::density_between(s, 0.08, wanted, rate).0);
        rows.push(Row::new("Reverb, density", on("mean from there on"), mean[0].min(mean[1]), "", Target::Least(0.9)));
        let note = most(sides.each_ref().map(|s| {
            let late = reverb::evened(s, 0.08, wanted, reverb::time_to_60(s, 1000.0, rate, -5.0, -65.0), rate);
            reverb::loudest_note(&late, 300.0, 8000.0, rate).0
        }));
        rows.push(Row::new("Reverb, loudest note", on("against those around it"), note, "dB", Target::Most(0.0)));
        rows.push(Row::new(
            "Reverb, left and right",
            on("how alike"),
            measure::correlation(&heard).abs(),
            "",
            Target::Most(0.3),
        ));
        let back = reverb::returns_db(&sides[0], 20.0, 20_000.0, rate);
        rows.push(Row::new("Reverb, steady noise", on("20 Hz to 20 kHz"), back, "dB", Target::Near(0.0, 2.0)));
        let back = reverb::returns_db(&sides[0], 500.0, 2_000.0, rate);
        rows.push(Row::new("Reverb, steady noise", on("500 Hz to 2 kHz"), back, "dB", Target::Shown));
    }
    rows
}

pub fn limits<M: Mix>(make: impl Fn(u32) -> M) -> Vec<Row> {
    let mut rows = Vec::new();
    let top = most(RATES.map(|rate| {
        let n = rate as usize / 2;
        let mut sounds = vec![signals::noise(3, 7.9, n), signals::impulse(8.0, n / 2, n)];
        sounds.extend([30.0, 1000.0, 9000.0].map(|hz| signals::note(hz, 8.0, rate, n)));
        most(sounds.iter().map(|s| {
            let moves = open_with(&[(Slider(B), 1.0), (Cue(B), 1.0), (Gain(A), 1.0), (Low(A), 1.0)]);
            let out = both_through(&mut make(rate), &moves, [s, s]);
            measure::peak(&out.room).max(measure::peak(&out.phones)) / 2.0
        }))
    }));
    rows.push(Row::new(
        "Limiter, never above",
        "+18 dB and more, 4 rates",
        top,
        "",
        Target::Most(f64::from(mixer_core::CEILING)),
    ));
    let rate = 48_000;
    let twice = 2.0 * 2.0 * f64::from(mixer_core::CEILING);
    // A steady note has equal peaks. Music doesn't, so the same note also comes with peaks that differ a little.
    let bad = |places: &[(Control, f64)], fade: f64| {
        let mut sound = signals::silence(9_600);
        let note = hands::long_note(50.0, twice, rate, 96_000);
        let quieter = |i: usize| (1.0 - fade * i as f64 * 50.0 / f64::from(rate)) as f32;
        sound.extend(note.iter().enumerate().map(|(i, x)| x.map(|n| n * quieter(i))));
        let out = measure::through(&mut make(rate), &open_with(places), &sound).room;
        measure::noise(&out[57_600..], rate).unwrap_or(f64::NAN)
    };
    let what = "Limiter, distortion";
    rows.push(Row::new(what, "50 Hz, 6 dB too loud", bad(&[], 0.0), "dB", Target::Most(-60.0)));
    rows.push(Row::new(what, "each peak a millionth quieter", bad(&[], 1e-6), "dB", Target::Most(-60.0)));
    rows.push(Row::new(what, "with the treble knob off", bad(&[(High(A), -1.0)], 0.0), "dB", Target::Most(-60.0)));
    let bass = most([40.0, 50.0, 55.0].map(|hz| limiter::overtone(&mut make(rate), hz, 2.0, 0.4)));
    rows.push(Row::new(what, "40 to 55 Hz with an overtone", bass, "dB", Target::Most(-60.0)));
    let mut loud = vec![0.0; frames(4.0, rate)];
    loud[4800] = 7.0;
    let held = limiter::held(&mut make(rate), &[], &loud).volume;
    let ms = |frames: usize| frames as f64 * 1000.0 / f64::from(rate);
    let first = held[2400..].iter().position(|v| *v < 1.0).map_or(f64::NAN, |i| ms(2400) - ms(i));
    rows.push(Row::new("Limiter, looks ahead", "one impulse", first, "ms", Target::Near(1.5, 0.05)));
    let low = held[4800];
    let up = held[4800..].iter().position(|v| *v > low * 1.000_01).map_or(f64::NAN, ms);
    rows.push(Row::new("Limiter, stays down", "one impulse", up, "ms", Target::Near(30.5, 0.5)));
    let back = held[4800..].iter().position(|v| (v - low) / (1.0 - low) > 0.632).map_or(f64::NAN, ms) - up;
    rows.push(Row::new("Limiter, comes back", "63% of the way", back, "ms", Target::Near(150.0, 15.0)));
    let whole = held[4800..].iter().position(|v| *v == 1.0).map_or(f64::INFINITY, ms) - up;
    rows.push(Row::new("Limiter, comes back", "changes no bit again", whole, "ms", Target::Shown));
    let hiss = signals::noise(4, 8.0, 48_000);
    let out = measure::through(&mut make(rate), &open(), &hiss).room;
    let wave: Vec<f64> = out.iter().map(|x| f64::from(x[0]) / 2.0).collect();
    rows.push(Row::new("Limiter, wave between", "noise, +13 dB", db(limiter::true_peak(&wave)), "dB", Target::Shown));
    rows
}

pub fn lights<M: Mix>(make: impl Fn(u32) -> M) -> Vec<Row> {
    let rate = 48_000;
    let quiet = signals::silence(frames(1.7, rate));
    let mut mix = make(rate);
    let sound = signals::note(1000.0, 1.0, rate, 9600);
    play(&mut mix, &open_with(&[(Slider(A), 0.0)]), [&sound, &signals::silence(9600)], &[64]);
    let one = f64::from(mix.meters().channels[0]);
    play(&mut mix, &[], [&quiet, &quiet], &[64]);
    let later = f64::from(mix.meters().channels[0]);
    vec![
        Row::new("Light of a channel", "full volume, slider closed", db(one), "dB", Target::Near(0.0, 0.1)),
        Row::new("Light of a channel", "1.7 s later", db(later) - db(one), "dB", Target::Near(-20.0, 0.2)),
    ]
}

/// The script that keeps everything busy: every knob, slider and time moves a little in every block, and both effects are on.
fn busy(block: usize, blocks: usize) -> Vec<Vec<Move>> {
    let mut random = signals::Random::new(5);
    let start = open_with(&[
        (Slider(B), 1.0),
        (Cue(B), 1.0),
        (Echo(A), 1.0),
        (Echo(B), 1.0),
        (Reverb(A), 1.0),
        (Reverb(B), 1.0),
    ]);
    let turning = [
        Gain(A),
        Low(A),
        Mid(A),
        High(A),
        Filter(A),
        Slider(A),
        Gain(B),
        Low(B),
        Mid(B),
        High(B),
        Filter(B),
        Slider(B),
        Blend,
        Phones,
        Main,
        EchoAmount,
        EchoBeats,
        ReverbAmount,
        ReverbLength,
        Tempo,
        Resonance,
    ];
    (0..blocks)
        .map(|b| {
            let mut moves = if b == 0 { start.clone() } else { Vec::new() };
            moves.extend(turning.map(|c| {
                let (low, _, high) = c.range();
                Move { control: c, value: low + (high - low) * random.unit(), at: (b * block) as u64 }
            }));
            moves
        })
        .collect()
}

/// How long each block took, in percent of the time that it lasts. The same script runs every time, so block 700 of one run
/// has the same work as block 700 of another one. The first blocks load the program and the memory, and are left out.
pub fn times<M: Mix>(make: impl Fn(u32) -> M, rate: u32, block: usize, seconds: f64) -> Vec<f64> {
    let mut mix = make(rate);
    let script = busy(block, frames(seconds, rate) / block);
    let sound = [signals::noise(6, 1.0, block * 64), signals::noise(7, 1.0, block * 64)];
    let (mut room, mut phones): (Vec<Frame>, Vec<Frame>) = (vec![[0.0; 2]; block], vec![[0.0; 2]; block]);
    let lasts = block as f64 / f64::from(rate);
    let mut all = Vec::with_capacity(script.len());
    for (b, moves) in script.iter().enumerate() {
        let from = b % 64 * block;
        let input = [&sound[0][from..from + block], &sound[1][from..from + block]];
        let start = Instant::now();
        for &m in moves {
            // The queue is empty again after each block, so there is always room.
            let _ = mix.turn(m);
        }
        mix.render(input, &mut room, &mut phones);
        all.push(start.elapsed().as_secs_f64() / lasts * 100.0);
    }
    all.split_off(16.min(all.len()))
}

pub fn mean(all: &[f64]) -> f64 {
    all.iter().sum::<f64>() / all.len() as f64
}

/// The slowest block when each block counts with its best time of all runs. Another program that takes the processor away
/// hits another block each time, and work that belongs to a block is there in every run.
pub fn slowest_in_every_run(runs: &[Vec<f64>]) -> f64 {
    let blocks = runs.iter().map(Vec::len).min().unwrap_or(0);
    most((0..blocks).map(|b| runs.iter().fold(f64::INFINITY, |m, run| m.min(run[b]))))
}

/// Each time is measured five times. The single slowest block of a run is shown too: on a computer that does
/// other things, it says more about them than about the mixer.
pub fn time<M: Mix>(make: impl Fn(u32) -> M) -> Vec<Row> {
    let mut rows = Vec::new();
    for rate in [48_000, 192_000] {
        for block in [64, 256] {
            let runs: Vec<Vec<f64>> = (0..5).map(|_| times(&make, rate, block, 2.0)).collect();
            let on = |text: &str| format!("{block} frames at {} kHz, {text}", rate / 1000);
            let mut slowest: Vec<f64> = runs.iter().map(|r| most(r.iter().copied())).collect();
            let mut means: Vec<f64> = runs.iter().map(|r| mean(r)).collect();
            slowest.sort_by(f64::total_cmp);
            means.sort_by(f64::total_cmp);
            let what = "Time, slowest block";
            rows.push(Row::new(what, on("in all 5 runs"), slowest_in_every_run(&runs), "%", Target::Most(10.0)));
            rows.push(Row::new(what, on("lowest of 5"), slowest[0], "%", Target::Shown));
            rows.push(Row::new(what, on("usual"), slowest[2], "%", Target::Shown));
            rows.push(Row::new("Time, mean block", on("lowest of 5"), means[0], "%", Target::Shown));
            rows.push(Row::new("Time, mean block", on("usual"), means[2], "%", Target::Shown));
        }
    }
    rows
}

/// The memory that a new mixer reserves.
pub fn memory<M: Mix>(make: impl Fn(u32) -> M) -> Vec<Row> {
    let mut rows = Vec::new();
    for rate in [48_000, 192_000] {
        let (_, bytes) = guard::peak(|| make(rate));
        let on = format!("reserved at {} kHz", rate / 1000);
        rows.push(Row::new("Memory", on, bytes as f64 / 1e6, "MB", Target::Most(20.0)));
    }
    rows
}

/// The measured curves of the EQ and of the filter, for a page that draws them. Below -120 dB it says -120.
pub fn curves_json<M: Mix>(make: impl Fn(u32) -> M) -> String {
    let rate = 48_000;
    let hz = spread(20.0, 20_000.0, 200);
    let list = |all: Vec<f64>| all.iter().map(|x| format!("{x:.3}")).collect::<Vec<_>>().join(",");
    let one = |places: &[(Control, f64)], seconds| {
        let sent: Vec<_> = places.iter().map(|&(c, p)| (c, knob(p))).collect();
        list(curve(&mut make(rate), &sent, &hz, seconds).iter().map(|p| p.db().max(-120.0)).collect())
    };
    let mut eq = Vec::new();
    for (i, control) in [Low(A), Mid(A), High(A)].into_iter().enumerate() {
        for place in [-1.0, -0.5, 0.5, 1.0] {
            let mut knobs = [0.0; 3];
            knobs[i] = place;
            eq.push((knobs, one(&[(control, place)], 0.2)));
        }
    }
    for left in 0..3 {
        let mut knobs = [-1.0; 3];
        knobs[left] = 0.0;
        eq.push((knobs, one(&[(Low(A), knobs[0]), (Mid(A), knobs[1]), (High(A), knobs[2])], 0.2)));
    }
    let eq: Vec<String> = eq
        .iter()
        .map(|([low, mid, high], db)| format!(r#"{{"low":{low},"mid":{mid},"high":{high},"db":[{db}]}}"#))
        .collect();
    let filter: Vec<String> = (-4..=4)
        .map(|i| f64::from(i) / 4.0)
        .map(|place| format!(r#"{{"place":{place},"db":[{}]}}"#, one(&[(Filter(A), place)], 1.0)))
        .collect();
    let (hz, eq, filter) = (list(hz.clone()), eq.join(",\n"), filter.join(",\n"));
    format!("{{\"rate\":{rate},\n\"hz\":[{hz}],\n\"eq\":[\n{eq}],\n\"filter\":[\n{filter}]}}\n")
}
