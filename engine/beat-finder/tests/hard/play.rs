//! Plays a plan: puts each sound at its place, and writes down where the beats are.

use super::plan::*;
use super::tools::*;
use crate::truth::Truth;
use std::collections::HashMap;
use std::rc::Rc;

/// One bar, or the piece of a bar at the start.
#[derive(Clone, Copy)]
struct Bar {
    /// Its first beat.
    beat: usize,
    /// The first and the last sixteenth of the pattern that it has.
    from: usize,
    to: usize,
    section: usize,
    /// Which bar of the section it is.
    number: usize,
    /// How far we are in the section, from 0 to 1.
    part: f64,
    last: bool,
}

fn bars(plan: &Plan) -> Vec<Bar> {
    let mut all = Vec::new();
    if plan.pickup > 0 {
        all.push(Bar { beat: 0, from: 16 - 4 * plan.pickup, to: 16, section: 0, number: 0, part: 0.0, last: true });
    }
    for (section, (s, beat)) in plan.sections.iter().zip(plan.borders()).enumerate() {
        for number in 0..s.bars {
            let last = number + 1 == s.bars;
            let to = if last { 4 * s.last } else { 16 };
            let part = number as f64 / s.bars as f64;
            all.push(Bar { beat: beat + 4 * number, from: 0, to, section, number, part, last });
        }
    }
    all
}

/// The time of each beat in seconds, and of the end.
fn times(plan: &Plan) -> Vec<f64> {
    let beats = plan.beats();
    let gap = 60.0 / plan.bpm;
    let Some(change) = plan.change else { return (0..=beats).map(|i| i as f64 * gap).collect() };
    let mut all = vec![0.0];
    for i in 0..beats {
        let times = if (change.from..change.to).contains(&i) {
            let part = if change.ramp == 0 { 1.0 } else { ((i - change.from) as f64 / change.ramp as f64).min(1.0) };
            1.0 + (change.times - 1.0) * part
        } else {
            1.0
        };
        all.push(all[i] + gap / times);
    }
    all
}

/// The sixteenth of a pattern, which starts again when it ends. An empty one is silent.
fn at(pattern: &str, step: usize) -> u8 {
    let bytes = pattern.as_bytes();
    if bytes.is_empty() { b'.' } else { bytes[step % bytes.len()] }
}

fn volume(letter: u8) -> f64 {
    match letter {
        b'X' => 1.0,
        b'x' => 0.8,
        b'o' => 0.5,
        b'-' => 0.2,
        _ => 0.0,
    }
}

/// The half tones of a letter in a line of notes.
fn tone(letter: u8) -> Option<i32> {
    char::from(letter).to_digit(16).map(|n| n as i32)
}

/// How many sixteenths until the next note of the line.
fn until_next(line: &str, step: usize) -> usize {
    (1..=line.len()).find(|n| tone(at(line, step + n)).is_some()).unwrap_or(line.len())
}

/// Calculates each note once, and keeps it.
struct Notes<'a> {
    world: &'a World,
    rate: f64,
    seed: u64,
    known: HashMap<(usize, i32, usize, u64), Rc<Sound>>,
}

impl Notes<'_> {
    /// `side` is 0 or 1: two slightly different sounds for left and right.
    fn get(&mut self, tone: Tone, timbre: Timbre, note: i32, seconds: f64, side: u64) -> Rc<Sound> {
        let ms = (seconds * 1000.0).round() as usize;
        let make = || {
            let dice = &mut Dice::new(&[self.seed, tone as u64, note as u64, ms as u64, side]);
            Rc::new((self.world.note)(tone, timbre, hz(note), ms as f64 / 1000.0, self.rate, dice))
        };
        self.known.entry((tone as usize, note, ms, side)).or_insert_with(make).clone()
    }
}

/// A note of a tune: when it comes in sixteenths, how high above the root, and how long.
type Phrase = Vec<(f64, i32, f64)>;

/// A tune of two bars that comes back. A voice doesn't sing exactly on the grid.
fn phrase(r: &mut Dice, scale: &[i32], voice: bool) -> Phrase {
    let mut all = Vec::new();
    let mut step = r.pick(&[0, 0, 2, 3, 4, 6]) as f64;
    let mut place = r.below(scale.len()) as i32;
    while step < 28.0 {
        let long = if voice { r.pick(&[1.5, 2.0, 3.0, 4.0]) } else { r.pick(&[1.0, 2.0, 2.0, 3.0, 4.0]) };
        place = (place + r.pick(&[-2, -1, -1, 0, 1, 1, 2])).clamp(-2, scale.len() as i32 + 2);
        let octave = place.div_euclid(scale.len() as i32);
        let note = scale[place.rem_euclid(scale.len() as i32) as usize] + 12 * octave;
        let off = if voice { r.between(-0.35, 0.35) } else { 0.0 };
        all.push(((step + off).max(0.0), note, long));
        step += long + r.pick(if voice { &[0.0, 0.0, 1.0, 6.0] } else { &[0.0, 0.0, 1.0, 2.0] });
    }
    all
}

pub fn play(plan: &Plan, world: &World, split: u64) -> (Buses, Truth) {
    let rate = plan.rate;
    let r = &mut Dice::new(&[plan.seed, split, 77]);
    let kit = (world.kit)(r, plan.genre, rate);
    let mut notes = Notes { world, rate, seed: r.bits(), known: HashMap::new() };
    let times = times(plan);
    let long = *times.last().unwrap();
    let tail = r.between(0.3, 2.5);
    let frames = ((plan.lead + long + tail) * rate) as usize;
    let mut out = Buses {
        kick: vec![0.0; frames],
        drums: vec![[0.0; 2]; frames],
        music: vec![[0.0; 2]; frames],
        air: vec![[0.0; 2]; frames],
        send: vec![0.0; frames],
        kicks: Vec::new(),
    };
    let place = |beat: f64| {
        let whole = (beat as usize).min(times.len() - 2);
        let time = times[whole] + (beat - whole as f64) * (times[whole + 1] - times[whole]);
        plan.lead + time
    };
    let frame = |beat: f64, late_ms: f64| ((place(beat) + late_ms / 1000.0) * rate).round().max(0.0) as usize;

    let scale: &[i32] = if plan.minor { &[0, 3, 5, 7, 10] } else { &[0, 2, 4, 7, 9] };
    let chord: &[i32] = if plan.minor { &[0, 3, 7, 10] } else { &[0, 4, 7, 11] };
    let size = r.pick(&[3, 3, 4]);
    let tunes = [phrase(r, scale, false), phrase(r, scale, false)];
    let songs = [phrase(r, scale, true), phrase(r, scale, true)];
    let mut pans = [0.0; 5];
    pans.fill_with(|| r.between(-0.6, 0.6));
    let kick_strength = strength(&kit.kick, rate) * plan.levels.kick;

    let mut truth = Truth { steady: Some(plan.bpm), ..Truth::default() };
    truth.beats = (0..plan.beats()).map(|i| place(i as f64)).collect();

    // Something that swells before the first beat, in some tracks.
    if plan.lead > 0.6 && r.chance(0.4) {
        let mut swell = kit.crash.clone();
        swell.truncate((plan.lead * rate) as usize);
        swell.reverse();
        let start = frame(0.0, 0.0) - swell.len();
        add(&mut out.air, &swell, start, 0.15, 0.0);
    }

    let half = plan.beats() / 2;
    for bar in bars(plan) {
        let section = &plan.sections[bar.section];
        let on = section.on;
        let level = &plan.levels;
        let groove = plan.grooves[usize::from(bar.beat >= half)];
        let drums = section.rise.0 + (section.rise.1 - section.rise.0) * bar.part;
        let real_bar = bar.from == 0;
        if real_bar {
            truth.bars.push(place(bar.beat as f64));
        }
        let step_beat = |step: f64| bar.beat as f64 + (step - bar.from as f64) / 4.0;

        // A sampled break that is cut into beats, and put together in another order.
        let mut order = [0, 1, 2, 3];
        if groove.chop && bar.number % 2 == 1 {
            order = [r.pick(&[0, 0, 2]), r.pick(&[1, 1, 3]), r.pick(&[0, 1, 2]), r.pick(&[1, 3, 3])];
        }
        let fill = (bar.last && on.snare > 0.0 && !section.roll).then(|| r.pick(plan.fills));
        for step in bar.from..bar.to {
            let source = order[step / 4] * 4 + step % 4 + 16 * bar.number;
            let filled = |lane: usize, groove: u8| match fill.map(|f| at(f[lane], step)) {
                None | Some(b'=') => groove,
                Some(letter) => letter,
            };
            // Each second sixteenth comes later in music that swings.
            let odd = step % 2 == 1;
            let beat = step_beat(step as f64) + if odd { (plan.swing - 0.5) / 2.0 } else { 0.0 };
            let when = |r: &mut Dice| frame(beat, plan.loose_ms * r.noise());
            let touch = |r: &mut Dice| r.between(0.93, 1.0);

            let mut kick = volume(filled(0, at(groove.kick, source)));
            if (section.gap && bar.last) || (plan.no_one && step == 0 && bar.number > 0) {
                kick = 0.0;
            }
            let mut snare = volume(filled(1, at(groove.snare, source)));
            if section.roll {
                let roll = ["x...x...x...x...", "x.x.x.x.x.x.x.x.", "xxxxxxxxxxxxxxxx"];
                snare = volume(at(roll[(bar.part * 3.0) as usize], step)) * (0.3 + 0.7 * bar.part);
            }
            let (kick, snare) = (kick * on.kick * drums, snare * on.snare * drums);
            if kick > 0.0 {
                let start = when(r);
                add_one(&mut out.kick, &kit.kick, start, kick * level.kick * touch(r));
                if drums > 0.2 {
                    out.kicks.push(start);
                }
            }
            if snare > 0.0 {
                let ghost = snare < 0.3 && !section.roll;
                let volume = snare * level.snare * touch(r) * if ghost { 2.0 } else { 1.0 };
                let start = when(r);
                add(&mut out.drums, if ghost { &kit.ghost } else { &kit.snare }, start, volume, 0.0);
                add_one(&mut out.send, &kit.snare, start, 0.25 * volume);
            }
            // Ghost notes on a beat are too soft to say that a drum is there.
            if step % 4 == 0 && (kick >= 0.4 * on.kick * drums && kick > 0.0 || snare > 0.24) {
                let beat = place(step_beat(step as f64));
                truth.kicks.push((beat * rate).round() / rate);
            }

            let small = [
                (&kit.hat, volume(at(groove.hat, source)) * on.hat * level.hat, pans[0] * 0.5),
                (&kit.open, volume(at(groove.open, source)) * on.open * level.open, pans[1] * 0.5),
                (&kit.ride, volume(at(plan.ride, step)) * on.ride * level.ride, pans[2]),
                (&kit.shake, volume(at(groove.shake, source)) * on.shake * level.shake, pans[3]),
            ];
            for (sound, volume, pan) in small {
                if volume > 0.0 {
                    let volume = volume * drums * r.between(0.75, 1.0);
                    add(&mut out.drums, sound, when(r), volume, pan);
                }
            }
            let letter = filled(2, at(groove.perc, source));
            if (b'a'..=b'c').contains(&letter) && on.perc > 0.0 {
                let which = usize::from(letter - b'a');
                let volume = on.perc * level.perc * drums * r.between(0.7, 1.0);
                add(&mut out.drums, &kit.perc[which], when(r), volume, pans[4] * (which as f64 - 1.0));
            }

            // The harmony. A pushed chord comes a little before its bar.
            let place_in_song = 16 * bar.number + step + plan.push;
            let root = plan.key + plan.roots[place_in_song / (16 * plan.chord_bars) % plan.roots.len()];
            let sixteenth = 15.0 / plan.bpm;

            let turned = 16 * bar.number + step + 16 - 4 * plan.bass_turn % 16;
            if let Some(high) = tone(at(plan.bass.steps, turned)).filter(|_| on.bass > 0.0) {
                let long = plan.bass.gate.min(until_next(plan.bass.steps, turned) as f64);
                let left = (bar.to - step) as f64;
                let long = if bar.last { long.min(left) } else { long };
                let note = notes.get(Tone::Bass, plan.bass_timbre, root + high, long * sixteenth, 0);
                add(&mut out.music, &note, when(r), on.bass * level.bass, 0.0);
            }
            if on.chords > 0.0 {
                let volume = volume(at(plan.chords, 16 * bar.number + step)) * on.chords * level.chords;
                if volume > 0.0 {
                    let start = when(r);
                    for half in &chord[..size] {
                        for (side, pan) in [(0, -0.5), (1, 0.5)] {
                            let note = notes.get(Tone::Stab, plan.stab, root + 24 + half, plan.stab.decay, side);
                            add(&mut out.music, &note, start, 0.6 * volume, pan);
                            add_one(&mut out.send, &note, start, 0.2 * volume);
                        }
                    }
                }
            }
            for between in &plan.between {
                let playing = on.kick > 0.0 || (between.alone && bar.section > 0);
                let steps = 16 * bar.number + step;
                let Some(high) = tone(at(between.line.steps, steps)).filter(|_| playing) else { continue };
                let long = between.line.gate.min(until_next(between.line.steps, steps) as f64) * sixteenth;
                let base = root + 12 * between.octaves;
                let start = frame(beat, between.late_ms);
                // As strong as the plan says, whatever the instrument is.
                let volume = |sound: &[f32]| between.ratio * kick_strength / strength(sound, rate).max(1e-3);
                match between.what {
                    What::Pluck => {
                        let first = notes.get(Tone::Pluck, plan.pluck, base, long, 0);
                        let note = notes.get(Tone::Pluck, plan.pluck, base + high, long, 0);
                        add(&mut out.music, &note, start, volume(&first), 0.0);
                    }
                    What::Chord => {
                        for (i, half) in chord[..3].iter().enumerate() {
                            let note = notes.get(Tone::Stab, plan.stab, base + 12 + high + half, long, 0);
                            // Three notes that differ are 1.7 times as strong as one.
                            add(&mut out.music, &note, start, volume(&note) / 1.7, i as f64 * 0.3 - 0.3);
                            add_one(&mut out.send, &note, start, 0.1);
                        }
                    }
                    What::OpenHat => add(&mut out.drums, &kit.open, start, volume(&kit.open) * drums, 0.0),
                    What::Snare => add(&mut out.drums, &kit.snare, start, volume(&kit.snare) * drums, 0.0),
                }
            }
        }

        if bar.number == 0 && real_bar && (section.role == Role::Drop || r.chance(0.4)) && on.snare + on.pad > 0.0 {
            add(&mut out.drums, &kit.crash, frame(bar.beat as f64, 0.0), 0.25 * drums.max(0.3), 0.1);
        }
        // Long chords.
        if on.pad > 0.0 && real_bar && bar.number % plan.chord_bars == 0 {
            let root = plan.key + plan.roots[bar.number / plan.chord_bars % plan.roots.len()];
            let bars_left = (section.bars - bar.number).min(plan.chord_bars);
            let mut beats = 4 * bars_left;
            if bars_left == section.bars - bar.number {
                beats -= 4 - section.last;
            }
            let start = frame(bar.beat as f64, 0.0);
            for half in &chord[..size] {
                for (side, pan) in [(0, -0.8), (1, 0.8)] {
                    let note = notes.get(Tone::Pad, plan.pad, root + 24 + half, beats as f64 * 60.0 / plan.bpm, side);
                    add(&mut out.music, &note, start, on.pad * level.pad * 0.6, pan);
                }
            }
        }
        // The tunes last two bars.
        if real_bar && bar.number % 2 == 0 {
            let root = plan.key + plan.roots[bar.number / plan.chord_bars % plan.roots.len()];
            let which = usize::from(bar.number % 8 >= 6);
            let last = 4.0 * (4 * (section.bars - bar.number - 1) + section.last) as f64;
            let sixteenth = 15.0 / plan.bpm;
            for (step, high, long) in tunes[which].iter().filter(|n| on.lead > 0.0 && n.0 < last) {
                let note = notes.get(Tone::Lead, plan.lead_timbre, root + 36 + high, long * sixteenth, 0);
                let start = frame(step_beat(*step), 0.0);
                add(&mut out.air, &note, start, on.lead * level.lead, 0.15);
                add_one(&mut out.send, &note, start, 0.4 * on.lead * level.lead);
            }
            for (step, high, long) in songs[which].iter().filter(|n| on.voice > 0.0 && n.0 < last) {
                let note = notes.get(Tone::Voice, plan.voice, plan.key + 24 + high, long * sixteenth, 0);
                let start = frame(step_beat(*step), 0.0);
                add(&mut out.air, &note, start, on.voice * level.voice, 0.0);
                add_one(&mut out.send, &note, start, 0.35 * on.voice * level.voice);
            }
        }
    }
    dull(plan, &mut out, frame);
    (out, truth)
}

/// Takes the high sounds away from the drums, as a DJ does with a filter that opens slowly.
fn dull(plan: &Plan, out: &mut Buses, frame: impl Fn(f64, f64) -> usize) {
    let borders = plan.borders();
    for (section, border) in plan.sections.iter().zip(borders.windows(2)) {
        if section.dull.0 <= 0.0 {
            continue;
        }
        let (from, to) = (frame(border[0] as f64, 0.0), frame(border[1] as f64, 0.0));
        let mut filters = [Filter::default(), Filter::default(), Filter::default()];
        for i in from..to.min(out.kick.len()) {
            if (i - from) % 64 == 0 {
                let part = (i - from) as f64 / (to - from) as f64;
                let hz = section.dull.0 * (section.dull.1 / section.dull.0).powf(part);
                filters.iter_mut().for_each(|f| f.set(hz, 0.7, plan.rate));
            }
            out.kick[i] = filters[0].low(f64::from(out.kick[i])) as f32;
            for side in 0..2 {
                out.drums[i][side] = filters[1 + side].low(f64::from(out.drums[i][side])) as f32;
            }
        }
    }
}
