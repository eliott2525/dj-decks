//! Songs that somebody calculates, so that a set needs no music of anybody. They behave like club music: a kick on every
//! beat, bass, hats and chords, only drums at both ends, a part without kick in the middle, and a loud master.
//!
//! A song is made of beats that were calculated once and come back. What a tape would hold a second time is told apart by a
//! little noise that never repeats, about 50 dB below full volume. So each place of a song can be found again by its numbers.
//!
//! It only adds, multiplies and divides, so every processor gives the same numbers.

use crate::dice::Dice;
use crate::plan::Song;
use deck_core::{Frame, Track};
use std::sync::Arc;

/// Frames per second of this song. A stick has both kinds.
pub fn rate(song: &Song) -> u32 {
    if Dice::of(song.seed, "rate").chance(0.7) { 44_100 } else { 48_000 }
}

/// How many frames it has.
pub fn frames(song: &Song) -> u64 {
    (song.seconds * f64::from(rate(song))).round().max(0.0) as u64
}

/// What is heard in a beat.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    /// Both ends, where one song is mixed into the other.
    Drums,
    /// With the bass.
    Groove,
    /// With the chords too.
    Full,
    /// No kick and no bass.
    Break,
}

const PARTS: usize = 4;
/// Beats until the chords begin again: four bars.
const ROUND: usize = 16;

/// The loudest that a beat can be. The noise on top still fits below full volume.
const CEILING: f32 = 0.965;
const NOISE: f32 = 0.0035;
/// How long everything takes to end at the end of a beat, so that nothing clicks.
const FADE: f64 = 0.004;

/// One full turn for `x` from 0 to 1, with a mistake below 0.0002.
fn sine(x: f64) -> f64 {
    let x = x - x.floor();
    // Folded to the first quarter, where a short sum is enough.
    let (half, sign) = if x < 0.5 { (x, 1.0) } else { (x - 0.5, -1.0) };
    let angle = std::f64::consts::TAU * if half > 0.25 { 0.5 - half } else { half };
    let square = angle * angle;
    sign * angle * (1.0 - square / 6.0 * (1.0 - square / 20.0 * (1.0 - square / 42.0)))
}

/// The frequency of a note. 69 is the A of 440 Hz.
fn hertz(note: i32) -> f64 {
    const HALF_TONE: f64 = 1.059_463_094_359_295_3;
    let steps = note - 69;
    (0..steps.abs()).fold(440.0, |hz, _| if steps > 0 { hz * HALF_TONE } else { hz / HALF_TONE })
}

/// By how much something is multiplied in each frame, when it falls to about a third in so many seconds.
fn falls(seconds: f64, rate: f64) -> f64 {
    1.0 - 1.0 / (seconds * rate)
}

/// What makes this song another one than all others.
#[derive(Debug)]
struct Character {
    rate: f64,
    /// Frames in one beat. Not a whole number.
    gap: f64,
    kick: (f64, f64, f64),
    /// How loud the open hat, the closed ones and the clap are.
    hats: [f64; 3],
    /// Which quarters of a beat have a bass note, for the four beats of a bar.
    bass: [[bool; 4]; 4],
    /// The lowest note of each of the four chords, and whether it is a minor one.
    chords: [(i32, bool); 4],
    /// How far the notes of the left and of the right side are apart.
    wide: f64,
    drive: f64,
    level: f32,
    seed: u64,
}

impl Character {
    fn of(song: &Song) -> Character {
        let mut dice = Dice::of(song.seed, "song");
        let rate = f64::from(rate(song));
        let root = 33 + dice.below(12) as i32;
        // Steps above the root, in half tones. All of them are in the same minor key.
        let rows: [[(i32, bool); 4]; 5] = [
            [(0, true), (8, false), (3, false), (10, false)],
            [(0, true), (5, true), (8, false), (10, false)],
            [(0, true), (0, true), (8, false), (7, true)],
            [(0, true), (10, false), (8, false), (10, false)],
            [(0, true), (3, false), (5, true), (8, false)],
        ];
        let chords = dice.one_of(&rows).map(|(step, minor)| (root + step, minor));
        let mut bass = [[false; 4]; 4];
        for quarter in bass.iter_mut().flatten() {
            *quarter = dice.chance(0.55);
        }
        // Always one between two kicks.
        bass.iter_mut().for_each(|beat| beat[2] = true);
        // One in five is as quiet as an old record.
        let quiet = dice.chance(0.2);
        Character {
            rate,
            gap: 60.0 / song.bpm * rate,
            kick: (dice.between(43.0, 56.0), dice.between(150.0, 260.0), dice.between(0.09, 0.16)),
            hats: [dice.between(0.2, 0.4), dice.between(0.05, 0.16), dice.between(0.25, 0.5)],
            bass,
            chords,
            wide: dice.between(0.001, 0.004),
            drive: if quiet { dice.between(0.55, 0.7) } else { dice.between(0.75, 1.05) },
            level: if quiet { dice.between(0.35, 0.6) as f32 } else { 1.0 },
            seed: dice.number(),
        }
    }

    /// One beat, `number` counted from the start of a round of [`ROUND`], long enough for the longest gap.
    fn beat(&self, part: Part, number: usize) -> Vec<Frame> {
        let count = self.gap.ceil() as usize + 1;
        let mut sound = vec![[0.0_f64; 2]; count];
        if part != Part::Break {
            self.add_kick(&mut sound);
        }
        self.add_hats(&mut sound, part, number);
        if matches!(part, Part::Groove | Part::Full) {
            self.add_bass(&mut sound, number);
        }
        if matches!(part, Part::Full | Part::Break) {
            self.add_chord(&mut sound, part, number);
        }
        let fade = (FADE * self.rate).min(count as f64);
        sound
            .iter()
            .enumerate()
            .map(|(at, frame)| {
                let end = ((count - at) as f64 / fade).min(1.0);
                frame.map(|x| {
                    let x = (x * end * self.drive).clamp(-1.5, 1.5);
                    // Rounds the peaks off, as a master for a club does.
                    (x - x * x * x * (4.0 / 27.0)) as f32 * CEILING * self.level
                })
            })
            .collect()
    }

    fn add_kick(&self, sound: &mut [[f64; 2]]) {
        let (low, high, long) = self.kick;
        let (sinks, fades) = (falls(0.022, self.rate), falls(long, self.rate));
        let (mut above, mut volume, mut turn) = (high - low, 1.0, 0.0);
        for frame in sound {
            let x = sine(turn) * volume;
            frame.iter_mut().for_each(|to| *to += x);
            turn += (low + above) / self.rate;
            above *= sinks;
            volume *= fades;
        }
    }

    fn add_hats(&self, sound: &mut [[f64; 2]], part: Part, number: usize) {
        let mut dice = Dice::new(self.seed ^ (number as u64 * 0x9E37));
        let [open, closed, clap] = self.hats;
        let mut hit = |at: f64, volume: f64, long: f64, dark: f64| {
            let from = (at * self.gap) as usize;
            let fades = falls(long, self.rate);
            let (mut volume, mut before, mut soft) = (volume, [0.0; 2], [0.0; 2]);
            for frame in sound.iter_mut().skip(from).take((long * 7.0 * self.rate) as usize) {
                for ((to, before), soft) in frame.iter_mut().zip(&mut before).zip(&mut soft) {
                    let noise = dice.unit() * 2.0 - 1.0;
                    // Only the treble is left. `dark` lets more of the middle through.
                    let treble = noise - *before;
                    *before = noise;
                    *soft += (treble - *soft) * (1.0 - dark);
                    *to += *soft * volume;
                }
                volume *= fades;
            }
        };
        hit(0.5, open, 0.045, 0.0);
        for at in [0.0, 0.25, 0.75] {
            hit(at, closed, 0.012, 0.0);
        }
        if number % 2 == 1 && part != Part::Break {
            hit(0.0, clap, 0.05, 0.6);
        }
    }

    fn add_bass(&self, sound: &mut [[f64; 2]], number: usize) {
        let (root, _) = self.chords[number / 4 % 4];
        let step = hertz(root) / self.rate;
        let quarter = self.gap / 4.0;
        for (at, _) in self.bass[number % 4].iter().enumerate().filter(|(_, plays)| **plays) {
            let from = (at as f64 * quarter) as usize;
            // The kick has the first moment for itself.
            let volume = if at == 0 { 0.15 } else { 0.38 };
            for (i, frame) in sound.iter_mut().skip(from).take(quarter as usize).enumerate() {
                let (turn, on) = (i as f64 * step, i as f64 / quarter);
                let shape = (on * 40.0).min(1.0) * ((1.0 - on) * 12.0).min(1.0);
                let x = sine(turn) + sine(2.0 * turn) * 0.45 + sine(3.0 * turn) * 0.2 * (1.0 - on);
                frame.iter_mut().for_each(|to| *to += x * shape * volume);
            }
        }
    }

    fn add_chord(&self, sound: &mut [[f64; 2]], part: Part, number: usize) {
        let (root, minor) = self.chords[number / 4 % 4];
        let count = sound.len() as f64;
        for (note, volume) in [(24, 0.13), (if minor { 27 } else { 28 }, 0.1), (31, 0.11), (36, 0.06)] {
            let hz = hertz(root + note);
            for (side, apart) in [-self.wide, self.wide].into_iter().enumerate() {
                let step = hz * (1.0 + apart) / self.rate;
                for (i, frame) in sound.iter_mut().enumerate() {
                    let (turn, on) = (i as f64 * step, i as f64 / count);
                    // It makes room for the kick. Without one it only breathes a little.
                    let shape =
                        if part == Part::Break { (on * 60.0).min(1.0) * (1.6 - on * 0.5) } else { on * (2.0 - on) };
                    frame[side] += (sine(turn) + sine(2.0 * turn) * 0.4 + sine(3.0 * turn) * 0.2) * shape * volume;
                }
            }
        }
    }
}

/// Where the parts of a song begin and end, in beats after its first bar.
#[derive(Debug)]
struct Form {
    intro: i64,
    outro: i64,
    pause: std::ops::Range<i64>,
}

impl Form {
    fn of(song: &Song) -> Form {
        let mut dice = Dice::of(song.seed, "form");
        let beats = ((song.seconds - song.first) * song.bpm / 60.0).floor().max(0.0) as i64;
        let ends = |dice: &mut Dice| if dice.chance(0.5) { 64 } else { 32 };
        let (intro, outro) = (ends(&mut dice), ends(&mut dice));
        let round = |beat: i64| beat / 16 * 16;
        let middle = round(beats / 2);
        let long = if dice.chance(0.5) { 32 } else { 64 };
        Form { intro, outro: round(beats - outro), pause: middle..middle + long }
    }

    fn part(&self, beat: i64) -> Part {
        if beat < self.intro || beat >= self.outro {
            Part::Drums
        } else if self.pause.contains(&beat) {
            Part::Break
        } else if beat < self.intro + 32 {
            Part::Groove
        } else {
            Part::Full
        }
    }
}

/// Calculates the song from start to end, a beat at a time: left and right, 16 bits each.
pub fn calculate(song: &Song, mut each: impl FnMut(&[[i16; 2]])) {
    let (character, form, all) = (Character::of(song), Form::of(song), frames(song));
    let mut beats: [[Option<Vec<Frame>>; ROUND]; PARTS] = Default::default();
    let mut noise = Dice::of(song.seed, "noise");
    let mut out = Vec::new();
    let place =
        |beat: i64| ((song.first * character.rate + beat as f64 * character.gap).round().max(0.0) as u64).min(all);
    let mut beat = -(song.first * song.bpm / 60.0).floor() as i64;
    let mut at = 0;
    // What is before the first whole beat has only the noise.
    let mut until = place(beat);
    let mut sound: &[Frame] = &[];
    loop {
        out.clear();
        out.extend((0..(until - at) as usize).map(|i| {
            let [l, r] = sound.get(i).copied().unwrap_or_default();
            let bits = noise.number();
            let small = |bits: u64| (bits as u16 as i16) as f32 * (NOISE / 32_768.0);
            [l + small(bits), r + small(bits >> 16)].map(|x| (x * 32_767.0).round() as i16)
        }));
        each(&out);
        if until >= all {
            return;
        }
        let (part, number) = (form.part(beat), beat.rem_euclid(ROUND as i64) as usize);
        at = until;
        beat += 1;
        until = place(beat);
        sound = beats[part as usize][number].get_or_insert_with(|| character.beat(part, number));
    }
}

/// The song as the deck has it in memory, with the same numbers as when it had read them from the stick.
pub fn track(song: &Song) -> Arc<Track> {
    let (mut writer, track) = Track::new(rate(song), Some(frames(song)));
    let mut sound = Vec::new();
    calculate(song, |part| {
        sound.clear();
        sound.extend(part.iter().map(|frame| frame.map(|x| f32::from(x) * (1.0 / 32_768.0))));
        // Only a song of many hours would be too long.
        let _ = writer.push(&sound);
    });
    writer.finish();
    track
}

#[cfg(test)]
mod tests {
    use super::*;
    use mixer_core::Channel;
    use std::collections::HashSet;

    fn song(seed: u64) -> Song {
        let mut dice = Dice::of(seed, "test");
        Song {
            name: format!("song {seed:02}"),
            seed,
            bpm: (dice.between(120.0, 132.0) * 100.0).round() / 100.0,
            first: dice.between(0.02, 0.9),
            seconds: dice.between(300.0, 420.0),
            on: Channel::A,
        }
    }

    fn whole(song: &Song) -> Vec<[i16; 2]> {
        let mut all = Vec::new();
        calculate(song, |part| all.extend_from_slice(part));
        all
    }

    /// The loudness of a whole programme (ITU-R BS.1770), in LUFS. Only for 48,000 Hz.
    fn loudness(sound: &[[i16; 2]]) -> f64 {
        let filter = |x: Vec<f64>, b: [f64; 3], a: [f64; 2]| {
            let mut z = [0.0; 2];
            x.into_iter()
                .map(|x| {
                    let y = b[0] * x + z[0];
                    z = [b[1] * x - a[0] * y + z[1], b[2] * x - a[1] * y];
                    y
                })
                .collect::<Vec<f64>>()
        };
        let sides: Vec<Vec<f64>> = (0..2)
            .map(|side| {
                let x = sound.iter().map(|frame| f64::from(frame[side]) / 32_768.0).collect();
                let x = filter(
                    x,
                    [1.535_124_859_586_97, -2.691_696_189_406_38, 1.198_392_810_852_85],
                    [-1.690_659_293_182_41, 0.732_480_774_215_85],
                );
                filter(x, [1.0, -2.0, 1.0], [-1.990_047_454_833_98, 0.990_072_250_366_21])
            })
            .collect();
        let power: Vec<f64> = (0..sound.len() / 19_200)
            .map(|n| {
                let sum = |side: &Vec<f64>| side[n * 19_200..][..19_200].iter().map(|x| x * x).sum::<f64>() / 19_200.0;
                sides.iter().map(sum).sum()
            })
            .collect();
        let lufs = |power: f64| -0.691 + 10.0 * power.log10();
        let mean = |least: f64| {
            let loud: Vec<f64> = power.iter().copied().filter(|power| lufs(*power) > least).collect();
            loud.iter().sum::<f64>() / loud.len() as f64
        };
        lufs(mean(lufs(mean(-70.0)) - 10.0))
    }

    #[test]
    fn a_song_is_loud_as_a_master_and_some_are_quieter() {
        let songs: Vec<Song> = (0..40).map(song).filter(|song| rate(song) == 48_000).take(8).collect();
        let mut loud = 0;
        for song in &songs {
            let sound = whole(song);
            let peak = sound.as_flattened().iter().map(|x| x.unsigned_abs()).max().unwrap();
            let level = loudness(&sound);
            println!("{}: {level:.1} LUFS, peak {peak}, drive {:.2}", song.name, Character::of(song).drive);
            if Character::of(song).level == 1.0 {
                loud += 1;
                assert!((-13.0..-7.0).contains(&level), "{level}");
                assert!(peak > 28_000 && peak < 32_767, "{peak}");
            } else {
                assert!((-26.0..-13.0).contains(&level), "{level}");
            }
        }
        assert!(loud > 0 && loud < songs.len());
    }

    #[test]
    fn the_same_seed_gives_the_same_song_and_another_one_doesnt() {
        let one = Song { seconds: 40.0, ..song(1) };
        assert_eq!(whole(&one), whole(&one));
        assert_eq!(whole(&one).len() as u64, frames(&one));
        assert_ne!(whole(&one), whole(&Song { seed: 2, ..one.clone() }));
    }

    #[test]
    fn a_kick_comes_with_each_beat_and_not_in_the_middle() {
        let song = song(3);
        let (sound, form, rate) = (whole(&song), Form::of(&song), f64::from(rate(&song)));
        // How much sound there is just after the beat, against just before it.
        let hit = |beat: i64| {
            let place = ((song.first + beat as f64 * 60.0 / song.bpm) * rate).round() as usize;
            let power = |from: usize| sound[from..from + 700].iter().map(|f| f64::from(f[0]).powi(2)).sum::<f64>();
            power(place + 60) / power(place - 800).max(1.0)
        };
        for beat in (1..form.intro).chain([form.outro, form.outro + 7]) {
            assert!(hit(beat) > 4.0, "beat {beat}: {}", hit(beat));
        }
        assert!(form.pause.clone().all(|beat| hit(beat + 1) < 4.0 || beat + 1 == form.pause.end));
        assert!(form.intro < form.pause.start && form.pause.end < form.outro);
    }

    #[test]
    fn each_place_has_its_own_numbers() {
        let sound = whole(&song(4));
        let mut seen = HashSet::new();
        // Eight frames are enough to tell any two places apart, also those of two beats that are the same but for the noise.
        assert!(sound.windows(8).step_by(3).all(|eight| seen.insert(<[[i16; 2]; 8]>::try_from(eight).unwrap())));
    }

    #[test]
    fn the_sine_is_one() {
        for i in 0..1000 {
            let x = f64::from(i) / 1000.0;
            assert!((sine(x) - (x * std::f64::consts::TAU).sin()).abs() < 2e-4);
        }
    }
}
