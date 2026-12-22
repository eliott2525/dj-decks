//! Do the measures of `measure::stretch` hear what an ear hears? Each test takes a sound that is perfect because it was
//! calculated directly at the new tempo, and puts one known fault in it. The measure must find the fault, with the right
//! size, and accept the sound without it.

use deck_bench::measure::stretch::{
    Hit, Model, Piece, Ride, Taste, Windows, distance, hits, hollow, leak, louder, louder_band, louder_highs, loudness,
    play, rest, sides_apart, without_key_lock,
};
use deck_bench::measure::{cents, click, noise, pitch};
use deck_core::Frame;
use std::f64::consts::TAU;

const RATES: [u32; 2] = [44_100, 48_000];
/// Different from the reference in ways that nobody hears.
const OTHER: Taste = Taste { whole_drums: true, turn: 0.15, apart: 1.7, noise: 3 };

struct Case {
    rate: u32,
    percent: f64,
    ride: Ride,
    frames: usize,
}

impl Case {
    fn new(rate: u32, percent: f64, seconds: f64) -> Self {
        Self { rate, percent, ride: Ride::steady(0.0, percent), frames: (seconds * f64::from(rate)) as usize }
    }

    fn all(seconds: f64) -> impl Iterator<Item = Self> {
        [(RATES[0], -16.0), (RATES[1], -6.0), (RATES[0], 4.0), (RATES[1], 16.0)]
            .into_iter()
            .map(move |(rate, percent)| Self::new(rate, percent, seconds))
    }

    fn perfect(&self, piece: Piece, taste: Taste) -> Vec<Frame> {
        piece.direct(self.rate, &self.ride, self.frames, None, taste)
    }

    fn track(&self, piece: Piece) -> Vec<Frame> {
        piece.material(self.rate, (self.frames as f64 * 1.2) as usize + 5000)
    }

    fn part(&self, piece: Piece) -> Vec<Frame> {
        piece.material(self.rate, self.ride.place(self.frames as i64) as usize)
    }

    fn windows(&self, piece: Piece) -> Vec<Frame> {
        play(&mut Windows::new(self.rate), &self.track(piece), &self.ride, self.frames)
    }

    fn at(&self) -> Vec<f64> {
        let last = self.frames - self.rate as usize / 2;
        Piece::Kicks
            .groove()
            .starts(self.rate, 2 * self.frames)
            .into_iter()
            .filter_map(|beat| self.ride.when(beat, last))
            .collect()
    }

    fn hits(&self, sound: &[Frame], piece: Piece) -> Vec<Hit> {
        let found = hits(sound, &self.perfect(piece, Taste::default()), self.rate, &self.at(), piece == Piece::Kicks);
        assert_eq!(found.len(), self.at().len());
        found
    }

    fn ms(&self, ms: f64) -> usize {
        (ms / 1000.0 * f64::from(self.rate)).round() as usize
    }
}

/// `sound` with a copy of `from` on top, `late` frames later.
fn with_copy(sound: &[Frame], from: &[Frame], late: usize, volume: f32) -> Vec<Frame> {
    let mut out = sound.to_vec();
    for (out, copy) in out[late..].iter_mut().zip(from) {
        out[0] += volume * copy[0];
        out[1] += volume * copy[1];
    }
    out
}

fn louder_by(sound: &[Frame], db: f64) -> Vec<Frame> {
    let volume = 10.0_f64.powf(db / 20.0) as f32;
    sound.iter().map(|frame| frame.map(|side| side * volume)).collect()
}

#[test]
fn perfect_kicks_pass() {
    for case in Case::all(3.0) {
        for piece in [Piece::Kicks, Piece::KicksInMusic] {
            for hit in case.hits(&case.perfect(piece, OTHER), piece) {
                let why = format!("{piece:?} at {}%: {hit:?}", case.percent);
                assert!(hit.late.abs() < 0.1 && hit.body_late.abs() < 0.2 && hit.rise.abs() < 0.15, "{why}");
                assert!(hit.attack.abs() < 0.8 && hit.level.abs() < 0.8, "{why}");
                assert!(hit.echo < -45.0 && !hit.missing() && !hit.twice(), "{why}");
                assert!(hit.before < if piece == Piece::Kicks { -100.0 } else { -40.0 }, "{why}");
            }
        }
    }
}

#[test]
fn a_late_kick_is_late_by_the_right_amount() {
    for case in Case::all(2.5) {
        let sound = case.perfect(Piece::Kicks, OTHER);
        for ms in [0.5, 1.5, 6.0] {
            let late = case.ms(ms);
            for hit in case.hits(&with_copy(&vec![[0.0; 2]; sound.len()], &sound, late, 1.0), Piece::Kicks) {
                assert!((hit.late - ms).abs() < 0.12 && (hit.body_late - ms).abs() < 0.25, "{ms} ms: {hit:?}");
            }
            let mut early = sound[late..].to_vec();
            early.resize(sound.len(), [0.0; 2]);
            for hit in case.hits(&early, Piece::Kicks) {
                assert!((hit.late + ms).abs() < 0.12 && (hit.body_late + ms).abs() < 0.25, "-{ms} ms: {hit:?}");
            }
        }
    }
}

/// Spreads each moment over about `width` frames, and keeps the level of every note exactly (four all-pass filters of
/// Schroeder, one after the other). A machine that loses the phases of a kick does that to it. Copies that are simply
/// added would be no good here: they cancel each other at some notes.
fn smeared(sound: &[Frame], width: usize) -> Vec<Frame> {
    const BACK: f32 = 0.6;
    let mut out = sound.to_vec();
    out.resize(sound.len() + width, [0.0; 2]);
    let mut late = 0;
    for share in [0.31, 0.19, 0.12, 0.07] {
        let delay = ((share * width as f64) as usize).max(1);
        late += delay;
        let before = out.clone();
        for n in 0..out.len() {
            for side in 0..2 {
                let (old, made) = if n < delay { (0.0, 0.0) } else { (before[n - delay][side], out[n - delay][side]) };
                out[n][side] = BACK * (made - before[n][side]) + old;
            }
        }
    }
    // On average, each moment is late by all the delays together.
    out[late..][..sound.len()].to_vec()
}

#[test]
fn the_more_a_kick_is_smeared_the_worse_it_measures() {
    for case in Case::all(2.0) {
        for piece in [Piece::Kicks, Piece::KicksInMusic] {
            let sound = case.perfect(piece, OTHER);
            let mean = |of: fn(&Hit) -> f64, found: &[Hit]| found.iter().map(of).sum::<f64>() / found.len() as f64;
            let marks = |ms: f64| {
                let blurred = if ms > 0.0 { smeared(&sound, case.ms(ms)) } else { sound.clone() };
                let found = case.hits(&blurred, piece);
                [mean(|h| h.rise, &found), mean(|h| h.attack, &found), mean(|h| h.before, &found)]
            };
            let found = [0.0, 6.0, 24.0].map(marks);
            let why = format!("{piece:?} at {}%, rise, attack, before: {found:.2?}", case.percent);
            for pair in found.windows(2) {
                let ([rise, attack, before], [rise_more, attack_more, before_more]) = (pair[0], pair[1]);
                assert!(rise_more > rise + 0.5 && attack_more < attack - 1.0 && before_more > before + 1.0, "{why}");
            }
        }
    }
}

#[test]
fn a_quiet_kick_and_a_missing_one_are_found() {
    let case = Case::new(48_000, 4.0, 3.0);
    let sound = case.perfect(Piece::Kicks, OTHER);
    let clean = case.hits(&sound, Piece::Kicks);
    for (hit, clean) in case.hits(&louder_by(&sound, -3.0), Piece::Kicks).iter().zip(&clean) {
        assert!((hit.attack - clean.attack + 3.0).abs() < 0.05 && (hit.level - clean.level + 3.0).abs() < 0.05);
        assert!((hit.late - clean.late).abs() < 0.01 && (hit.rise - clean.rise).abs() < 0.01);
    }
    let mut gap = sound.clone();
    let third = case.at()[2] as usize;
    gap[third - case.ms(20.0)..third + case.ms(300.0)].fill([0.0; 2]);
    let found = case.hits(&gap, Piece::Kicks);
    let missing: Vec<usize> = (0..found.len()).filter(|&i| found[i].missing()).collect();
    assert_eq!(missing, [2]);
}

#[test]
fn a_kick_heard_twice_is_found_from_6_ms_on() {
    for case in Case::all(2.5) {
        for piece in [Piece::Kicks, Piece::KicksInMusic] {
            let sound = case.perfect(piece, OTHER);
            // The copy is a kick alone, so the notes of the music stay as they are.
            let kicks = louder_by(&case.perfect(Piece::Kicks, OTHER), if piece == Piece::Kicks { 0.0 } else { -4.4 });
            for ms in [6.0, 9.0, 25.0, 90.0] {
                for hit in case.hits(&with_copy(&sound, &kicks, case.ms(ms), 0.6), piece) {
                    assert!(hit.twice(), "{piece:?} at {}%, copy after {ms} ms: {hit:?}", case.percent);
                }
            }
            for hit in case.hits(&with_copy(&sound, &kicks, case.ms(40.0), 0.01), piece) {
                assert!((hit.echo + 40.0).abs() < 3.0, "a copy at -40 dB: {hit:?}");
            }
        }
    }
}

/// Held sounds, from almost pure to music.
const HELD: [Piece; 11] = [
    Piece::Bass,
    Piece::Fifth,
    Piece::Chord,
    Piece::FilterBass,
    Piece::BassAndChord(-20.0),
    Piece::BassAndChord(-40.0),
    Piece::TwoNotes,
    Piece::FourNotes,
    Piece::Vibrato,
    Piece::Pad,
    Piece::BassUnderKick,
];

fn moving(sound: &[Frame], volume: impl Fn(f64) -> f64, rate: u32) -> Vec<Frame> {
    let at = |n: usize| volume(n as f64 / f64::from(rate)) as f32;
    sound.iter().enumerate().map(|(n, frame)| frame.map(|side| side * at(n))).collect()
}

#[test]
fn held_sounds_pass_when_perfect_and_each_fault_has_its_own_measure() {
    let cases = [Case::new(48_000, -8.0, 4.0), Case::new(44_100, 16.0, 4.0)];
    std::thread::scope(|scope| {
        for case in &cases {
            for pieces in HELD.chunks(4) {
                scope.spawn(|| held_sounds(case, pieces));
            }
        }
    });
}

fn held_sounds(case: &Case, pieces: &[Piece]) {
    for &piece in pieces {
        let model = Model::new(piece, case.rate, &case.ride, case.frames);
        let sound = case.perfect(piece, OTHER);
        let why = |found| format!("{piece:?} at {}%: {found:?}", case.percent);

        let clean = model.compare(&sound);
        assert!(clean.moves < 0.3 && clean.added < -100.0 && clean.rough < -100.0, "{}", why(clean));

        // 2 dB from the quietest to the loudest moment, 4 times a second. The window hides a bit of it.
        let slow = model.compare(&moving(&sound, |t| 10.0_f64.powf((TAU * 4.0 * t).sin() / 20.0), case.rate));
        // The pad beats by itself, so only a larger move can be told from its own.
        assert!(piece == Piece::Pad || (slow.moves > 1.3 && slow.moves < 2.2), "{}", why(slow));
        let steady = !matches!(piece, Piece::Pad | Piece::BassUnderKick);
        assert!(!steady || (slow.moves_hz - 4.0).abs() < 0.5, "{}", why(slow));
        assert!(slow.rough < -45.0, "{}", why(slow));

        // The level goes up and down by a tenth each way, 187.5 times a second, as a machine with grains of 256 frames
        // may do: two notes at -26 dB beside each note, and a roughness of -20 dB. Notes that are far from each other or
        // that beat fast by themselves give a bit more or less.
        let fast = model.compare(&moving(&sound, |t| 1.0 + 0.1 * (TAU * 187.5 * t).sin(), case.rate));
        // Between kicks the model leaves more room for what a perfect sound may have, and that hides a part of the fault.
        let hidden = if piece == Piece::BassUnderKick { 6.0 } else { 0.0 };
        assert!(fast.added > -31.0 - hidden && fast.added < -22.0, "{}", why(fast));
        assert!(fast.rough > -30.0 - hidden && fast.rough < -12.0, "{}", why(fast));

        // Plain windows put wrong notes beside the right ones. Where only one wrong note is left in the place of each
        // right one, the sound is out of tune and not rough.
        let windows = model.compare(&case.windows(piece));
        assert!(windows.added > -20.0, "{}", why(windows));
        let one_wrong_note = piece == Piece::TwoNotes || (piece == Piece::Pad && case.percent > 10.0);
        assert!(one_wrong_note || windows.rough > -40.0, "{}", why(windows));
    }
}

/// The question that decides between machines that turn the phases and machines that don't: what is heard before a kick?
#[test]
fn a_sound_before_a_kick_is_found_at_its_distance() {
    for case in Case::all(2.0) {
        let sound = case.perfect(Piece::Kicks, OTHER);
        let model = case.perfect(Piece::Kicks, Taste::default());
        let power = |part: &[Frame]| part.iter().flatten().map(|side| f64::from(*side).powi(2)).sum::<f64>();
        for (which, early) in [3.0, 12.0, 30.0].into_iter().enumerate() {
            let mut sound = sound.clone();
            let mut wanted = Vec::new();
            for kick in case.at() {
                let kick = kick.round() as usize;
                let whole = power(&model[kick..kick + case.ms(40.0)]);
                // A piece of 2 ms of a low note around that moment.
                let from = kick - case.ms(early + 1.0);
                for (n, frame) in sound[from..from + case.ms(2.0)].iter_mut().enumerate() {
                    *frame = [0.02 * (TAU * 200.0 * n as f64 / f64::from(case.rate)).cos() as f32; 2];
                }
                wanted.push(10.0 * (power(&sound[from..from + case.ms(2.0)]) / whole).log10());
            }
            for (hit, wanted) in case.hits(&sound, Piece::Kicks).iter().zip(wanted) {
                for (i, found) in hit.early.into_iter().enumerate() {
                    let right = if i == which { (found - wanted).abs() < 0.5 } else { found < -100.0 };
                    assert!(right, "{early} ms before, {wanted} dB: {hit:?}");
                }
            }
        }
    }
}

/// Grains with unrelated phases get quieter: four overlapping windows add up to 1 when they fit, and only their squares
/// add up when they don't. The measure must give the number that this theory gives.
#[test]
fn grains_that_do_not_fit_are_quieter_by_the_right_amount() {
    let squares: f64 = (0..4).map(|i| (0.25 - 0.25 * (TAU * (f64::from(i) + 0.5) / 4.0).cos()).powi(2)).sum();
    let sum: f64 = (0..4).map(|i| 0.25 - 0.25 * (TAU * (f64::from(i) + 0.5) / 4.0).cos()).sum();
    let wanted = 10.0 * (squares / sum.powi(2)).log10();
    assert!((wanted + 4.26).abs() < 0.01);
    for case in Case::all(3.0).filter(|case| case.percent.abs() > 5.0) {
        let found = louder(&case.windows(Piece::Noise), &case.part(Piece::Noise));
        assert!((found - wanted).abs() < 0.15, "{}%: {found} and {wanted}", case.percent);
    }
}

#[test]
fn levels_are_measured_to_a_hundredth_of_a_db() {
    for case in Case::all(3.0) {
        for piece in [Piece::Noise, Piece::Note(440.0)] {
            let part = case.part(piece);
            let now = louder(&case.perfect(piece, OTHER), &part);
            assert!(now.abs() < 0.06, "{piece:?}: {now}");
            let quiet = louder_by(&part, -0.5);
            assert!((louder(&quiet, &part) + 0.5).abs() < 0.01);
            assert!((louder_band(&quiet, &part, case.rate) + 0.5).abs() < 0.01);
        }
        // The two perfect ways to play a mix differ by less than what the ear notices.
        let part = case.part(Piece::NoisyMix);
        let now = case.perfect(Piece::NoisyMix, OTHER);
        let whole = loudness(&now, case.rate) - loudness(&part, case.rate);
        let highs = louder_highs(&now, &part, case.rate);
        assert!(whole.abs() < 0.2 && highs.abs() < 0.2, "{}%: {whole} and {highs}", case.percent);
        let quiet = louder_by(&part, -0.5);
        assert!((loudness(&quiet, case.rate) - loudness(&part, case.rate) + 0.5).abs() < 0.01);
        assert!((louder_highs(&quiet, &part, case.rate) + 0.5).abs() < 0.01);
        // One dull band: the whole level hardly moves, and the worst band shows it.
        let part = case.part(Piece::Noise);
        let mut last = [0.0_f32; 2];
        let dull: Vec<Frame> = part
            .iter()
            .map(|frame| {
                let out = [0.5 * (frame[0] + last[0]), 0.5 * (frame[1] + last[1])];
                last = *frame;
                out
            })
            .collect();
        assert!(louder_band(&dull, &part, case.rate) < -3.0);
    }
}

#[test]
fn left_and_right_are_compared() {
    for case in Case::all(3.0) {
        let part = case.part(Piece::Wide);
        let clean = hollow(&case.perfect(Piece::Wide, OTHER), &part, case.rate);
        assert!(clean.abs() < 0.5, "{clean}");
        // Right half a millisecond late: high notes meet in the sum with the wrong turn.
        let late = case.ms(0.5);
        let apart: Vec<Frame> = (late..part.len()).map(|n| [part[n][0], part[n - late][1]]).collect();
        let found = hollow(&apart, &part, case.rate);
        assert!(found.abs() > 3.0, "{found}");
        // Both sides turned upside down together changes nothing.
        let turned: Vec<Frame> = part.iter().map(|frame| frame.map(|side| -side)).collect();
        assert!(hollow(&turned, &part, case.rate).abs() < 1e-6);
    }
    let one: Vec<Frame> = (0..9000).map(|n| [(f64::from(n) * 0.05).sin() as f32; 2]).collect();
    assert!(sides_apart(&one) < -100.0);
    let nearly: Vec<Frame> = one.iter().map(|[left, right]| [*left, right * 0.99]).collect();
    assert!((sides_apart(&nearly) + 40.0).abs() < 0.1);
    let leaking: Vec<Frame> = one.iter().map(|[left, _]| [*left, left * 0.01]).collect();
    assert!((leak(&leaking) + 40.0).abs() < 0.1);
    assert!((rest(&louder_by(&one, 0.0864), &one) + 40.0).abs() < 0.1);
}

#[test]
fn the_distance_grows_with_the_fault() {
    let case = Case::new(48_000, 4.0, 5.0);
    for piece in [Piece::Mix, Piece::Voice] {
        let wanted = case.perfect(piece, Taste::default());
        let far = |sound: &[Frame]| distance(sound, &wanted, case.rate);
        assert_eq!(far(&wanted), 0.0);
        let other = far(&case.perfect(piece, OTHER));
        assert!(other < 0.35, "{piece:?}, another perfect one: {other}");
        // What nobody hears stays small, and each worse fault is further away.
        let quiet = far(&louder_by(&wanted, -0.2));
        assert!((quiet - 0.2).abs() < 0.03, "{quiet}");
        let mut last = other;
        for volume in [0.05, 0.15, 0.5] {
            let now = far(&with_copy(&wanted, &wanted, case.ms(35.0), volume));
            assert!(now > last + 0.05, "{piece:?} with a copy at {volume}: {now} after {last}");
            last = now;
        }
        // Out of tune by more than a semitone.
        let record = far(&without_key_lock(&case.track(piece), &case.ride, case.frames));
        assert!(record > 1.0, "{piece:?} out of tune: {record}");
    }
}

/// The simplest machine is right at normal speed and bad elsewhere, and everybody hears that.
#[test]
fn plain_windows_are_good_at_normal_speed_only() {
    let normal = Case::new(48_000, 0.0, 2.5);
    for hit in normal.hits(&normal.windows(Piece::Kicks), Piece::Kicks) {
        assert!(hit.late.abs() < 0.01 && hit.rise.abs() < 0.01 && hit.attack.abs() < 0.01 && hit.before < -100.0);
    }
    assert!(distance(&normal.windows(Piece::Mix), &normal.perfect(Piece::Mix, Taste::default()), 48_000) < 0.01);
    assert!(rest(&normal.windows(Piece::Mix), &normal.track(Piece::Mix)) < -100.0);

    for case in Case::all(2.5).filter(|case| case.percent.abs() > 5.0) {
        let (percent, rate) = (case.percent, case.rate);
        let clean = distance(&case.perfect(Piece::Mix, OTHER), &case.perfect(Piece::Mix, Taste::default()), rate);
        let bad = distance(&case.windows(Piece::Mix), &case.perfect(Piece::Mix, Taste::default()), rate);
        assert!(bad > clean + 1.5, "{percent}%: {bad} and {clean}");
        assert!(louder(&case.windows(Piece::Noise), &case.part(Piece::Noise)) < -1.0, "{percent}%");
        let model = Model::new(Piece::Chord, rate, &case.ride, case.frames);
        let gurgle = model.compare(&case.windows(Piece::Chord));
        assert!(gurgle.added > -20.0 && gurgle.rough > -25.0, "{percent}%: {gurgle:?}");
        let note = case.windows(Piece::Note(987.8));
        let tuned = pitch(&note, rate).is_some_and(|hz| cents(hz, 987.8).abs() < 1.0);
        assert!(!tuned || noise(&note, rate).is_none_or(|db| db > -30.0), "{percent}%");
        let perfect = case.perfect(Piece::Note(987.8), OTHER);
        assert!(cents(pitch(&perfect, rate).unwrap(), 987.8).abs() < 0.01 && noise(&perfect, rate).unwrap() < -120.0);
        for hit in case.hits(&case.windows(Piece::Kicks), Piece::Kicks) {
            assert!(hit.rise > 0.2 && hit.attack < -0.4, "{percent}%: {hit:?}");
        }
    }
}

/// Without key lock, kicks are right and notes are wrong. The measures must say both.
#[test]
fn a_record_has_sharp_kicks_and_is_out_of_tune() {
    let case = Case::new(48_000, 8.0, 2.5);
    let record = |piece| without_key_lock(&case.track(piece), &case.ride, case.frames);
    for hit in case.hits(&record(Piece::Kicks), Piece::Kicks) {
        assert!(hit.late.abs() < 0.2 && hit.rise.abs() < 0.2 && hit.before < -60.0 && !hit.twice(), "{hit:?}");
    }
    let off = cents(pitch(&record(Piece::Note(440.0)), 48_000).unwrap(), 440.0);
    assert!((off - 133.2).abs() < 0.1, "{off}");
}

/// A tempo that moves makes no click of its own, and a cut in the sound does.
#[test]
fn a_cut_while_the_tempo_moves_is_a_click() {
    let ride = Ride::moving(0.0, 48_000, 96_000, |now| if now < 1.0 { -16.0 } else { 16.0 });
    let mut sound = Piece::Low.direct(48_000, &ride, 96_000, None, OTHER);
    assert!(click(&sound, 48_000).db < -100.0);
    for frame in &mut sound[48_000..] {
        frame[0] += 0.01;
    }
    assert!(click(&sound, 48_000).db > -60.0);
}
