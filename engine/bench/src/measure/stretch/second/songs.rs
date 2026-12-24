//! What each part of the second exam plays, chosen by its seed.

use super::song::{Air, Drum, Kind, Note, Song};
use super::{Case, Part};
use crate::measure::stretch::exam::Dice;

/// All songs are drawn from the first frame of the track to here, in seconds. The fastest ride needs less.
const END: f64 = 9.6;

fn up(hz: f64, semitones: f64) -> f64 {
    hz * 2.0_f64.powf(semitones / 12.0)
}

const SCALE: [f64; 7] = [0.0, 3.0, 5.0, 7.0, 8.0, 10.0, 12.0];
const CHORDS: [[f64; 3]; 4] = [[0.0, 3.0, 7.0], [0.0, 4.0, 7.0], [-2.0, 3.0, 7.0], [0.0, 5.0, 8.0]];
const BASS: [f64; 6] = [1.0, 0.55, 0.35, 0.25, 0.18, 0.12];

fn volume(db: f64) -> f64 {
    10.0_f64.powf(db / 20.0)
}

pub fn song(case: Case) -> Song {
    let mut dice = Dice::new(case.seed, 3000 + case.which);
    let dice = &mut dice;
    let mut song = Song::default();
    match case.part {
        Part::Close => close(&mut song, dice),
        Part::Rolls => rolls(&mut song, dice),
        Part::Notes => notes(&mut song, dice),
        Part::Voice => voice(&mut song, dice, 0.25),
        Part::VoiceInMix => {
            beat(&mut song, dice, 0.4);
            voice(&mut song, dice, 0.25);
        }
        Part::Sides => sides(&mut song, dice),
        Part::Loud => {
            beat(&mut song, dice, 0.7);
            voice(&mut song, dice, 0.12);
            song.master = Some(volume(dice.from(5.0, 8.0)));
        }
        Part::Moving => beat(&mut song, dice, 0.6),
        Part::Dense | Part::DenseMono => {
            dense(&mut song, dice);
            song.mono = case.part == Part::DenseMono;
            song.master = Some(volume(dice.from(6.0, 9.0)));
        }
        Part::Pads | Part::PadsMono => {
            pads(&mut song, dice);
            song.mono = case.part == Part::PadsMono;
        }
    }
    song.drums.sort_by(|a, b| a.at.total_cmp(&b.at));
    song
}

/// Groups of two and three hits, 5 to 40 ms from one to the next.
fn close(song: &mut Song, dice: &mut Dice) {
    use Kind::{Clap, Hat, Kick, Rim, Snare};
    let groups: [&[Kind]; 10] = [
        &[Kick, Clap],
        &[Hat, Kick],
        &[Snare, Snare],
        &[Rim, Kick],
        &[Hat, Kick, Clap],
        &[Clap, Hat],
        &[Kick, Kick],
        &[Rim, Rim, Snare],
        &[Snare, Kick],
        &[Hat, Rim, Kick],
    ];
    let mut at = dice.from(0.2, 0.4);
    while at < END {
        let group = dice.pick(&groups);
        let mut place = at;
        for (i, &kind) in group.iter().enumerate() {
            // The first hits of a group are often softer, as in a flam.
            let last = i + 1 == group.len();
            let level = volume(if last { dice.from(-4.0, 0.0) } else { dice.from(-12.0, 0.0) });
            song.drums.push(Drum::new(kind, place, 0.8 * level, dice));
            place += dice.hz(0.005, 0.040);
        }
        at += dice.from(0.24, 0.42);
    }
}

fn chord(song: &mut Song, dice: &mut Dice, at: f64, length: f64, root: f64, level: f64) {
    for semitones in dice.pick(&CHORDS) {
        let mut note = Note::new(at, length, up(root, semitones), vec![1.0, 0.3]);
        note.overtones.iter_mut().for_each(|overtone| *overtone *= level);
        note.wide = dice.from(0.02, 0.12);
        song.notes.push(note);
    }
}

fn bass(at: f64, length: f64, hz: f64, level: f64) -> Note {
    Note::new(at, length, hz, BASS.iter().map(|overtone| level * overtone).collect())
}

/// 16ths that get faster up to 64ths, again and again, over a held bass or a pad.
fn rolls(song: &mut Song, dice: &mut Dice) {
    let kind = dice.pick(&[Kind::Snare, Kind::Clap, Kind::Hat, Kind::Snare]);
    let hit = Drum::new(kind, 0.0, 0.6, dice);
    let sixteenth = 15.0 / dice.from(120.0, 145.0);
    let mut at = 0.1;
    let mut hit_at = |from: f64, way: f64| {
        // Quiet at the start and loud at the end. A drum machine plays the same sound each time.
        song.drums.push(Drum { at: from, level: hit.level * volume(-9.0 * (1.0 - way)), ..hit });
    };
    while at < END {
        let from = at;
        let length = dice.from(1.6, 2.6);
        while at < from + length {
            let way = (at - from) / length;
            hit_at(at, way);
            at += sixteenth * 0.25_f64.powf(way);
        }
        at = from + length + sixteenth;
    }
    let root = dice.hz(41.0, 62.0);
    let mut at = 0.05;
    while at < END {
        let length = dice.from(2.0, 3.2);
        if dice.from(0.0, 1.0) < 0.5 {
            song.notes.push(bass(at, length, up(root, dice.pick(&SCALE)), 0.25));
        } else {
            let higher = dice.pick(&SCALE[..5]);
            chord(song, dice, at, length, up(root, 24.0 + higher), 0.09);
        }
        at += length;
    }
}

/// A bass and a chord that change under hats and kicks at random places. Some notes start with a kick.
fn notes(song: &mut Song, dice: &mut Dice) {
    let root = dice.hz(41.0, 55.0);
    let mut starts = Vec::new();
    let mut at = 0.05;
    let mut before = -1.0;
    while at < END {
        let length = if dice.from(0.0, 1.0) < 0.25 { dice.from(0.9, 1.6) } else { dice.from(0.18, 0.6) };
        let mut step = dice.pick(&SCALE);
        while step == before {
            step = dice.pick(&SCALE);
        }
        before = step;
        song.notes.push(bass(at, length, up(root, step), 0.22));
        starts.push(at);
        at += length;
    }
    let mut at = dice.from(0.05, 0.3);
    while at < END {
        let length = dice.from(0.5, 1.8);
        let higher = dice.pick(&SCALE[..5]);
        chord(song, dice, at, length, up(root, 24.0 + higher), 0.07);
        starts.push(at);
        at += length;
    }
    let (kick, hat) = (Drum::new(Kind::Kick, 0.0, 0.6, dice), Drum::new(Kind::Hat, 0.0, 0.5, dice));
    let mut at = 0.2;
    while at < END {
        song.drums.push(Drum { at, level: 0.6 * volume(dice.from(-4.0, 0.0)), ..kick });
        at += dice.from(0.3, 0.8);
    }
    let on_kicks: Vec<f64> = starts.into_iter().filter(|_| dice.from(0.0, 1.0) < 0.35).collect();
    // A drum machine never plays the same kick twice within a few ms.
    song.drums.retain(|drum| on_kicks.iter().all(|start| (start - drum.at).abs() > 0.1));
    song.drums.extend(on_kicks.into_iter().map(|at| Drum { at, ..kick }));
    let mut at = 0.1;
    while at < END {
        song.drums.push(Drum { at, level: 0.5 * volume(dice.from(-10.0, 0.0)), ..hat });
        at += dice.hz(0.05, 0.26);
    }
}

/// Words: an S, then a note that slides, trembles and changes its colour, with breath over it.
fn voice(song: &mut Song, dice: &mut Dice, level: f64) {
    let root = dice.hz(190.0, 330.0);
    let mut at = dice.from(0.1, 0.4);
    while at < END {
        let s = dice.from(0.06, 0.14);
        let mut air = Air {
            at,
            length: s,
            edge: dice.from(0.008, 0.02),
            band: [dice.hz(4500.0, 6000.0), dice.hz(9000.0, 13_000.0)],
            level: 0.6 * level,
            sides: [1.0; 2],
            seed: dice.from(0.0, 1e6) as u64,
            breath: false,
        };
        song.airs.push(air);
        let length = dice.from(0.45, 1.2);
        let hz = up(root, dice.pick(&SCALE));
        // Its overtones stay below the breath and the S.
        let overtones = (1..=9).map(f64::from).take_while(|n| n * hz < 2200.0).map(|n| level * n.powf(-0.7));
        let mut note = Note::new(at + 0.8 * s, length, hz, overtones.collect());
        note.attack = 0.03;
        note.release = 0.05;
        note.slide = [dice.from(-200.0, 300.0), dice.from(0.08, 0.25)];
        note.trembles = [dice.from(4.8, 6.8), dice.from(20.0, 60.0)];
        note.mouth = true;
        (air.at, air.length, air.edge) = (note.at, length, 0.04);
        (air.band, air.level, air.seed) = ([5000.0, 14_000.0], 0.08 * level, air.seed + 1_000_000);
        air.breath = true;
        song.airs.push(air);
        song.notes.push(note);
        at += s + length + dice.from(0.02, 0.25);
    }
}

/// Notes and hats on one side only, a wide pad, and kick and bass in the middle.
fn sides(song: &mut Song, dice: &mut Dice) {
    let beat = 60.0 / dice.from(118.0, 134.0);
    let root = dice.hz(41.0, 55.0);
    let (kick, hat) = (Drum::new(Kind::Kick, 0.0, 0.6, dice), Drum::new(Kind::Hat, 0.0, 0.5, dice));
    let shaker = Drum::new(Kind::Hat, 0.0, 0.4, dice);
    let count = (END / beat) as usize;
    for i in 0..count {
        let at = 0.1 + i as f64 * beat;
        song.drums.push(Drum { at, ..kick });
        song.drums.push(Drum { at: at + 0.5 * beat, ..hat }.sides([1.0, 0.0]));
        // Some come with the kick, which sits in the middle.
        let late = dice.pick(&[0.25, 0.75, 0.0]);
        song.drums.push(Drum { at: at + late * beat, ..shaker }.sides([0.0, 1.0]));
    }
    // Two lines, one on each side. Each note has its own frequencies, so it can be followed next to all others.
    for (side, notes) in [(0, [10.2, 13.5, 17.0]), (1, [11.8, 15.2, 19.0])] {
        let mut at = dice.from(0.05, 0.4);
        while at < END {
            let length = dice.from(0.25, 0.8);
            let mut note = Note::new(at, length, root * dice.pick(&notes), vec![0.12]);
            note.sides[1 - side] = 0.0;
            song.notes.push(note);
            at += length + dice.from(0.0, 0.2);
        }
    }
    let mut at = 0.05;
    while at < END {
        let length = dice.from(1.5, 3.0);
        for times in [4.4, 5.7, 7.2] {
            let mut note = Note::new(at, length, times * root, vec![0.09]);
            note.wide = dice.pick(&[-1.0, 1.0]) * dice.from(0.12, 0.3);
            song.notes.push(note);
        }
        song.notes.push(Note::new(at, length, root, vec![0.2, 0.1]));
        at += length;
    }
}

/// A dance beat with a bass line and chords.
fn beat(song: &mut Song, dice: &mut Dice, level: f64) {
    let beat = 60.0 / dice.from(118.0, 136.0);
    let root = dice.hz(41.0, 55.0);
    let kick = Drum::new(Kind::Kick, 0.0, level, dice);
    let clap = Drum::new(dice.pick(&[Kind::Clap, Kind::Snare]), 0.0, 0.7 * level, dice);
    let hat = Drum::new(Kind::Hat, 0.0, 0.6 * level, dice);
    // Every second 16th comes a bit late, as a drum machine with swing plays it.
    let swing = dice.from(0.0, 0.06);
    let count = (END / beat) as usize;
    for i in 0..count {
        let at = 0.1 + i as f64 * beat;
        song.beats.push(at);
        song.drums.push(Drum { at, ..kick });
        if i % 2 == 1 {
            // Two sounds are never exactly together in a real track.
            song.drums.push(Drum { at: at + dice.from(0.004, 0.012), ..clap });
        }
        for sixteenth in 1..4 {
            if sixteenth == 2 || dice.from(0.0, 1.0) < 0.5 {
                let late = if sixteenth == 2 { 0.0 } else { swing };
                let soft = volume(if sixteenth == 2 { 0.0 } else { dice.from(-10.0, -4.0) });
                let place = at + (0.25 * f64::from(sixteenth) + late) * beat;
                song.drums.push(Drum { at: place, level: soft * hat.level, ..hat });
            }
        }
    }
    let mut place = 0;
    while (place as f64) < 4.0 * count as f64 {
        let length = dice.pick(&[2, 2, 3, 4, 6]);
        let at = 0.1 + f64::from(place) * 0.25 * beat;
        song.notes.push(bass(at, f64::from(length) * 0.25 * beat, up(root, dice.pick(&SCALE)), 0.35 * level));
        place += length;
    }
    for bar in 0..count.div_ceil(4) {
        let higher = dice.pick(&SCALE[..4]);
        let at = 0.1 + bar as f64 * 4.0 * beat;
        chord(song, dice, at, 4.0 * beat, up(root, 24.0 + higher), 0.1 * level);
    }
}

/// A kick on each beat, a bass that plays between the kicks or through them, wide chords with many overtones that lie
/// where the kick is, and hats.
fn dense(song: &mut Song, dice: &mut Dice) {
    let beat = 60.0 / dice.from(118.0, 136.0);
    let root = dice.hz(41.0, 55.0);
    let mut kick = Drum::new(Kind::Kick, 0.0, 0.9, dice);
    // A kick that is heard in both bands: it falls slowly from 200 Hz or more.
    (kick.high, kick.fall) = (dice.from(200.0, 280.0), dice.from(0.020, 0.035));
    let hat = Drum::new(Kind::Hat, 0.0, 0.5, dice);
    let through = dice.from(0.0, 1.0) < 0.4;
    for i in 0..(END / beat) as usize {
        let at = 0.1 + i as f64 * beat;
        song.beats.push(at);
        song.drums.push(Drum { at, ..kick });
        for (place, soft) in [(0.25, 0.4), (0.5, 1.0), (0.75, 0.4)] {
            song.drums.push(Drum { at: at + place * beat, level: soft * hat.level, ..hat });
        }
        let hz = up(root, dice.pick(&SCALE));
        let (from, length) = if through { (0.0, 1.0) } else { (0.25, 0.72) };
        song.notes.push(bass(at + from * beat, length * beat, hz, 0.14));
        if i % 4 == 0 {
            let higher = dice.pick(&SCALE[..4]);
            for semitones in dice.pick(&CHORDS) {
                let overtones = (1..=8).map(|n| 0.045 / f64::from(n).powf(0.7)).collect();
                let mut note = Note::new(at, 4.0 * beat, up(root, 12.0 + higher + semitones), overtones);
                note.wide = dice.from(0.05, 0.25);
                song.notes.push(note);
            }
        }
    }
}

/// Chords that are held for 2 s or more, from a bright pad to a soft one. Nothing else sounds in the first half. In the
/// second, there are kicks that are softer than in any other part, so that a machine may take the chord for a kick.
fn pads(song: &mut Song, dice: &mut Dice) {
    let kicks = dice.from(4.0, 4.6);
    let root = dice.hz(80.0, 250.0);
    let overtones = 10 + dice.from(0.0, 5.0) as i32;
    let fall = dice.from(0.7, 1.7);
    let mut chords = |mut at: f64, end: f64| {
        // Less than this is only what is left by rounding.
        while at < end - 1.0 {
            let length = if end - at < 4.5 { end - at } else { dice.from(2.2, end - at - 2.0) };
            let higher = dice.pick(&SCALE[..4]);
            for semitones in dice.pick(&CHORDS) {
                let levels = (1..=overtones).map(|n| 0.06 / f64::from(n).powf(fall)).collect();
                let mut note = Note::new(at, length, up(root, higher + semitones), levels);
                (note.attack, note.release) = (0.03, 0.03);
                note.wide = dice.from(0.05, 0.25);
                song.notes.push(note);
            }
            at += length;
        }
    };
    chords(0.05, kicks);
    chords(kicks, END);
    let beat = 60.0 / dice.from(118.0, 136.0);
    let kick = Drum::new(Kind::Kick, 0.0, 0.9, dice);
    for i in 0..((END - kicks) / beat) as usize {
        let at = kicks + i as f64 * beat;
        song.beats.push(at);
        song.drums.push(Drum { at, level: 0.9 * volume(dice.from(-22.0, -10.0)), ..kick });
    }
}
