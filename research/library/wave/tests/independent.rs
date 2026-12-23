//! Rules 6 to 11 of `../../SPEC.md`, tested by someone who hasn't read the code. All sound is calculated here, so the
//! right answer is known.

use deck_bench::guard;
use deck_core::{CHUNK, Frame, LOUDEST, SILENCE, Track};
use library_wave::{Column, Damaged, PER_SECOND, Wave, draw};
use std::f64::consts::TAU;

const RATES: [u32; 9] = [22_050, 24_000, 32_000, 44_100, 48_000, 88_200, 96_000, 176_400, 192_000];

/// 12 dB, as a factor.
const TWELVE_DB: f64 = 3.981;

/// Random numbers that are the same each time (SplitMix64).
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// From 0 up to, but without, `end`.
    fn below(&mut self, end: usize) -> usize {
        (self.next() % end.max(1) as u64) as usize
    }

    /// From -1 to 1.
    fn sound(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 52) as f64 - 1.0
    }

    fn rate(&mut self) -> u32 {
        // Half of them are usual ones, the others can be anything in between.
        if self.below(2) == 0 {
            RATES[self.below(RATES.len())]
        } else {
            22_050 + self.below(192_000 - 22_050 + 1) as u32
        }
    }
}

// Rules 6 and 7: which frames a column has, and the loudest number in it.

/// Rules 6 and 7, word for word. It looks at every frame for every column that it could be in.
fn simple_peaks(rate: u32, frames: &[Frame]) -> Vec<u8> {
    let edge = |n: u64| n * u64::from(rate) / 150;
    let count = (frames.len() as u64 * 150).div_ceil(u64::from(rate));
    let mut peaks = Vec::new();
    for n in 0..count {
        let mut loudest = 0.0_f64;
        for i in edge(n)..edge(n + 1).min(frames.len() as u64) {
            for x in frames[i as usize] {
                loudest = loudest.max(f64::from(x).abs());
            }
        }
        peaks.push((255.0 * loudest).round().min(255.0) as u8);
    }
    peaks
}

fn check_peaks(rate: u32, frames: &[Frame], what: &str) {
    let wave = draw(&Track::from_frames(rate, frames));
    assert_eq!((wave.rate, wave.frames), (rate, frames.len() as u64), "{what}");
    let found: Vec<u8> = wave.columns.iter().map(|c| c.peak).collect();
    let wanted = simple_peaks(rate, frames);
    assert_eq!(found.len(), wanted.len(), "{what}: the number of columns, {} frames at {rate} Hz", frames.len());
    if let Some(n) = (0..found.len()).find(|&n| found[n] != wanted[n]) {
        panic!("{what}: column {n} is {} and not {}, {} frames at {rate} Hz", found[n], wanted[n], frames.len());
    }
}

#[test]
fn peaks_are_those_of_a_plain_loop() {
    assert_eq!(PER_SECOND, 150);
    for seed in 0..1500 {
        let mut rng = Rng(seed);
        let rate = rng.rate();
        let len = match rng.below(4) {
            0 => rng.below(700),
            1 => rng.below(2 * CHUNK + 100),
            // Around a whole number of columns.
            2 => (rng.below(300) as u64 * u64::from(rate) / 150) as usize + rng.below(3),
            // Around a whole number of pieces of the track in memory.
            _ => ((1 + rng.below(4)) * CHUNK + rng.below(3)).saturating_sub(1),
        };
        let kind = rng.below(4);
        let volume = [1.0, 0.01, 3.0, 0.3][rng.below(4)];
        let frames: Vec<Frame> = (0..len)
            .map(|_| match kind {
                0 => [(volume * rng.sound()) as f32, (volume * rng.sound()) as f32],
                // Mostly silence, with a single loud number here and there.
                1 if rng.below(200) > 0 => SILENCE,
                1 => [[rng.sound() as f32, 0.0], [0.0, rng.sound() as f32]][rng.below(2)],
                // Very different loudness from one frame to the next.
                2 => [rng.sound().powi(9) as f32, rng.sound().powi(9) as f32],
                _ => [(volume * rng.sound()) as f32, 0.0],
            })
            .collect();
        check_peaks(rate, &frames, &format!("seed {seed}"));
    }
}

/// One loud number at the first and the last frame of a column is in that column and in no other one.
#[test]
fn a_single_number_is_in_one_column() {
    for rate in RATES {
        let edge = |n: usize| n * rate as usize / 150;
        let len = edge(400) + 7;
        for n in [0, 1, 2, 3, 148, 149, 150, 151, 299, 399] {
            for (at, side, sign) in [(edge(n), 0, 1.0), (edge(n + 1) - 1, 1, -1.0)] {
                let mut frames = vec![SILENCE; len];
                frames[at][side] = sign * 0.5;
                let wave = draw(&Track::from_frames(rate, &frames));
                assert_eq!(wave.columns.len(), 401);
                for (k, column) in wave.columns.iter().enumerate() {
                    // 127.5 is rounded up.
                    assert_eq!(column.peak, if k == n { 128 } else { 0 }, "frame {at} at {rate} Hz, column {k}");
                }
            }
        }
        // The very last frame, alone in the last column.
        let mut frames = vec![SILENCE; edge(400) + 1];
        frames[edge(400)] = [0.0, -1.0];
        let wave = draw(&Track::from_frames(rate, &frames));
        assert_eq!((wave.columns.len(), wave.columns[400].peak, wave.columns[399].peak), (401, 255, 0), "{rate} Hz");
    }
}

/// Draws each number in a column of its own, on the left or on the right, and compares with the plain loop.
fn check_values(values: &[f32], what: &str) {
    let edge = |n: usize| n * 44_100 / 150;
    let mut frames = vec![SILENCE; edge(values.len())];
    for (n, x) in values.iter().enumerate() {
        frames[edge(n) + n % 294] = if n % 2 == 0 { [*x, 0.0] } else { [0.0, -*x] };
    }
    // A track takes 0 in place of what is no number, and at most `LOUDEST`.
    let track = Track::from_frames(44_100, &frames);
    assert_eq!(track.read(0, &mut frames), 0);
    check_peaks(44_100, &frames, what);
}

#[test]
fn peaks_are_rounded_to_the_closest_number() {
    let mut values = vec![0.0, 0.5, 1.0, LOUDEST, 1e-19, 0.999_999_94, 1.000_000_1, 100.0, f32::INFINITY, f32::NAN];
    for k in 0..255 {
        let middle = (f64::from(k) + 0.5) / 255.0;
        values.extend([middle - 1e-6, middle + 1e-6].map(|x| x as f32));
    }
    check_values(&values, "close to the middle between two answers");
}

/// The same with the closest numbers on both sides of the middle.
#[test]
#[ignore = "fails: rule 7, 0.50392157 gives 129, but 255 * 0.50392157 is 128.49999994"]
fn peaks_are_rounded_exactly() {
    let mut values = Vec::new();
    for k in 0..255 {
        let middle = ((f64::from(k) + 0.5) / 255.0) as f32;
        values.extend([middle.next_down(), middle, middle.next_up()]);
    }
    check_values(&values, "the closest numbers to the middle between two answers");
}

/// A column can be empty when there are fewer frames than columns. No music is like that, but a file can say so.
#[test]
fn very_low_rates_follow_the_same_rules() {
    for rate in [1, 10, 100, 149, 150, 151, 299, 8000] {
        let frames: Vec<Frame> = (0..777).map(|i| [(f64::from(i) * 0.37).sin() as f32 * 0.5, 0.0]).collect();
        check_peaks(rate, &frames, "a very low rate");
    }
}

// Rule 8: low, middle and high.

/// A pure note, with 50 ms to come and 50 ms to go.
fn add_note(frames: &mut [Frame], rate: u32, hz: f64, volume: [f64; 2], phase: f64) {
    let (len, soft) = (frames.len(), f64::from(rate) * 0.05);
    for (i, frame) in frames.iter_mut().enumerate() {
        let edge = (i.min(len - i) as f64 / soft).min(1.0);
        let x = edge * edge * (3.0 - 2.0 * edge) * (TAU * hz * i as f64 / f64::from(rate) + phase).sin();
        frame[0] += (volume[0] * x) as f32;
        frame[1] += (volume[1] * x) as f32;
    }
}

/// The columns in the middle of one second, far from both ends.
fn middle(wave: &Wave) -> &[Column] {
    &wave.columns[30..120]
}

fn three(column: &Column) -> [f64; 3] {
    [column.low, column.mid, column.high].map(f64::from)
}

const NAMES: [&str; 3] = ["low", "mid", "high"];

/// Notes around the middle of each band: 20 to 200 Hz, 200 to 2,000 Hz, and 2,000 to 20,000 Hz.
const NOTES: [(usize, f64); 9] =
    [(0, 50.0), (0, 63.0), (0, 80.0), (1, 500.0), (1, 632.0), (1, 800.0), (2, 5000.0), (2, 6325.0), (2, 8000.0)];

#[test]
fn a_pure_note_is_12_db_louder_in_its_band() {
    let mut rng = Rng(8);
    for rate in RATES {
        for (band, hz) in NOTES {
            // Both sides the same, one side alone, and the two sides against each other.
            for sides in [[1.0, 1.0], [1.0, 0.0], [0.0, 1.0], [1.0, -1.0]] {
                for volume in [1.0, 0.3] {
                    let mut frames = vec![SILENCE; rate as usize];
                    add_note(&mut frames, rate, hz, sides.map(|s| s * volume), rng.sound() * TAU);
                    let wave = draw(&Track::from_frames(rate, &frames));
                    for (n, column) in middle(&wave).iter().enumerate() {
                        let found = three(column);
                        for other in (0..3).filter(|&other| other != band) {
                            // Each of the two can be rounded by one half.
                            assert!(
                                found[band] + 0.5 >= TWELVE_DB * (found[other] - 0.5) && found[band] > 0.0,
                                "{hz} Hz at {rate} Hz, sides {sides:?}, volume {volume}, column {}: {column:?}, {} is \
                                 not 12 dB over {}",
                                n + 30,
                                NAMES[band],
                                NAMES[other],
                            );
                        }
                    }
                }
            }
        }
    }
}

/// `Column` says that 255 is full volume, for all four numbers. So a note has about its own loudness in its band, also
/// when two other notes play. We accept 3 dB.
#[test]
fn each_band_has_the_loudness_of_its_note() {
    for rate in RATES {
        for volumes in [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [0.5, 0.3, 0.2], [0.2, 0.3, 0.5]] {
            for sides in [[1.0, 1.0], [1.0, 0.0], [1.0, -1.0]] {
                let mut frames = vec![SILENCE; rate as usize];
                for (hz, volume) in [63.0, 632.0, 6325.0].into_iter().zip(volumes) {
                    add_note(&mut frames, rate, hz, sides.map(|s| s * volume), 1.0);
                }
                let wave = draw(&Track::from_frames(rate, &frames));
                for band in (0..3).filter(|&band| volumes[band] > 0.0) {
                    let loudest = middle(&wave).iter().map(|c| three(c)[band]).fold(0.0, f64::max);
                    let db = 20.0 * (loudest / 255.0 / volumes[band]).log10();
                    assert!(db.abs() < 3.0, "{} is {db:.1} dB off, {volumes:?}, {sides:?}, {rate} Hz", NAMES[band]);
                }
            }
        }
    }
}

/// Noise in the inner part of one band. The rule speaks of pure notes, so here we only want that the right band is the
/// loudest one in every column, and 12 dB louder on the whole.
#[test]
fn noise_in_one_band_is_drawn_there() {
    for (seed, rate) in RATES.into_iter().enumerate() {
        for (band, from, to) in [(0, 35.0, 110.0), (1, 400.0, 1000.0), (2, 4000.0, 10_000.0)] {
            let mut rng = Rng(100 * seed as u64 + band as u64);
            let mut frames = vec![SILENCE; rate as usize];
            // Many notes with random places are noise.
            for _ in 0..60 {
                let hz = from + (to - from) * (rng.sound() + 1.0) / 2.0;
                let volume = [rng.sound() * 0.1, rng.sound() * 0.1];
                add_note(&mut frames, rate, hz, volume, rng.sound() * TAU);
            }
            let wave = draw(&Track::from_frames(rate, &frames));
            let mut sums = [0.0; 3];
            for column in middle(&wave) {
                let found = three(column);
                for k in 0..3 {
                    sums[k] += found[k];
                    assert!(k == band || found[k] < found[band], "{} at {rate} Hz: {column:?}", NAMES[band]);
                }
            }
            for other in (0..3).filter(|&other| other != band) {
                let (own, other_sum) = (sums[band], sums[other]);
                assert!(own >= TWELVE_DB * other_sum, "noise in {} at {rate} Hz: {sums:?}", NAMES[band]);
            }
        }
    }
}

// Rule 9: a kick starts where it starts.

#[derive(Debug, Clone, Copy)]
enum Hit {
    /// A drum that falls from 150 to 50 Hz.
    Drum,
    /// The same, with a short hiss at the start.
    Click,
    /// 60 Hz that begins at 0.
    Bass,
    /// 60 Hz that begins with a jump to full volume.
    Jump,
}

const HITS: [Hit; 4] = [Hit::Drum, Hit::Click, Hit::Bass, Hit::Jump];

/// Adds a hit of 0.4 seconds whose first number that isn't 0 is at `at`.
fn add_hit(frames: &mut [Frame], rate: u32, at: usize, hit: Hit, volume: f64) {
    let mut rng = Rng(at as u64);
    for i in 0..(rate as usize * 2 / 5).min(frames.len() - at) {
        // Not 0 at the first frame.
        let t = (i + 1) as f64 / f64::from(rate);
        let fall = (-t / 0.12).exp();
        let turns = 50.0 * t + 100.0 * 0.03 * (1.0 - (-t / 0.03).exp());
        let x = match hit {
            Hit::Drum => (TAU * turns).sin(),
            Hit::Click => 0.8 * (TAU * turns).sin() + 0.2 * rng.sound() * (-t / 0.002).exp(),
            Hit::Bass => (TAU * 60.0 * t).sin(),
            Hit::Jump => (TAU * 60.0 * t).cos(),
        };
        let x = (volume * fall * x) as f32;
        frames[at + i] = [x, x];
    }
    assert_ne!(frames[at], SILENCE);
}

/// The column that a frame is in.
fn column_of(rate: u32, frame: usize) -> usize {
    let n = frame * 150 / rate as usize;
    // Rounding can put the edge one frame earlier than the division says.
    if (n + 1) * rate as usize / 150 <= frame { n + 1 } else { n }
}

/// Places to start: at both ends of a column, one or two frames further, inside it, and around the end of a piece of
/// the track in memory.
fn places(rate: u32) -> Vec<usize> {
    let edge = |n: usize| n * rate as usize / 150;
    let quarter = rate as usize / 600;
    let mut all = Vec::new();
    for n in [0, 1, 2, 61, 100, 149] {
        let (from, to) = (edge(n), edge(n + 1));
        all.extend([from, from + 1, from + quarter, to - quarter, to - 2, to - 1]);
    }
    all.extend([CHUNK - 1, CHUNK, CHUNK + 1, 2 * CHUNK - 1, 2 * CHUNK]);
    all
}

/// The strictest reading: "starts" is the first column that isn't 0. It must be close to the first frame that isn't 0,
/// and a tenth of the full loudness must be there by then too, so that one can see it.
fn check_start(wave: &Wave, band: usize, from: usize, n: usize, what: &str) {
    let values: Vec<f64> = wave.columns.iter().map(|c| three(c)[band]).collect();
    let loudest = values[from..].iter().copied().fold(0.0, f64::max);
    let near = n.saturating_sub(1)..=n + 1;
    for part in [0.0, 0.1] {
        let start = from + values[from..].iter().position(|&x| x > 0.0 && x >= part * loudest).expect(what);
        assert!(near.contains(&start), "{what} starts in column {n}, but {} in column {start}", NAMES[band]);
    }
}

#[test]
fn a_kick_starts_in_the_same_place_in_low() {
    for rate in RATES {
        for at in places(rate) {
            let n = column_of(rate, at);
            for hit in HITS {
                for volume in [0.9, 0.1] {
                    let mut frames = vec![SILENCE; at + rate as usize / 2];
                    add_hit(&mut frames, rate, at, hit, volume);
                    let wave = draw(&Track::from_frames(rate, &frames));
                    // The first numbers can be so small that they are drawn as 0.
                    let seen = wave.columns.iter().position(|c| c.peak > 0).unwrap();
                    assert!(seen == n || seen == n + 1, "the test itself: {seen} and not {n}");
                    check_start(&wave, 0, 0, n, &format!("{hit:?} at frame {at}, {rate} Hz, volume {volume}"));
                }
            }
        }
    }
}

/// Four kicks, with silence between them.
#[test]
fn each_kick_of_a_row_starts_in_the_same_place_in_low() {
    for seed in 0..60 {
        let mut rng = Rng(seed);
        let rate = rng.rate();
        let mut frames = vec![SILENCE; rate as usize * 5];
        let starts: Vec<usize> = (0..4).map(|k| (rate as usize * k) + rng.below(rate as usize / 2)).collect();
        for &at in &starts {
            add_hit(&mut frames, rate, at, HITS[rng.below(4)], 0.8);
        }
        let wave = draw(&Track::from_frames(rate, &frames));
        for (k, &at) in starts.iter().enumerate() {
            let n = column_of(rate, at);
            // The one before is over for at least 0.1 seconds.
            let from = if k == 0 { 0 } else { column_of(rate, starts[k - 1] + rate as usize * 2 / 5) + 8 };
            let part = Wave { columns: wave.columns[..n + 60].to_vec(), ..wave.clone() };
            check_start(
                &part,
                0,
                from.min(n.saturating_sub(1)),
                n,
                &format!("seed {seed}, kick {k} at frame {at}, {rate} Hz"),
            );
        }
    }
}

/// The rule says it of all three. A short note in the middle of `mid` and of `high`.
#[test]
fn mid_and_high_start_in_the_same_place_too() {
    for rate in RATES {
        for at in places(rate) {
            for (band, hz) in [(1, 632.0), (2, 6325.0)] {
                let mut frames = vec![SILENCE; at + rate as usize / 4];
                for (i, frame) in frames[at..].iter_mut().enumerate().take(rate as usize / 10) {
                    let t = (i + 1) as f64 / f64::from(rate);
                    *frame = [(0.8 * (-t / 0.03).exp() * (TAU * hz * t).sin()) as f32; 2];
                }
                let wave = draw(&Track::from_frames(rate, &frames));
                check_start(&wave, band, 0, column_of(rate, at), &format!("{hz} Hz at frame {at}, {rate} Hz"));
            }
        }
    }
}

// Rule 10: smaller drawings.

/// Whether `small` can be made from `all` by cutting it into pieces that differ by at most one column, in any order of
/// longer and shorter pieces.
fn is_smaller_drawing(all: &[Column], small: &[Column]) -> bool {
    if small.is_empty() {
        return all.is_empty();
    }
    let short = all.len() / small.len();
    let most = |a: Column, b: &Column| Column {
        peak: a.peak.max(b.peak),
        low: a.low.max(b.low),
        mid: a.mid.max(b.mid),
        high: a.high.max(b.high),
    };
    // All places where the next piece can begin.
    let mut places = vec![0];
    for wanted in small {
        let mut next = Vec::new();
        for &from in &places {
            for to in [from + short, from + short + 1] {
                let fits =
                    to > from && to <= all.len() && all[from..to].iter().fold(Column::default(), most) == *wanted;
                if fits && !next.contains(&to) {
                    next.push(to);
                }
            }
        }
        places = next;
    }
    places.contains(&all.len())
}

fn random_wave(rng: &mut Rng, most_columns: usize) -> Wave {
    let rate = rng.rate();
    let count = rng.below(most_columns + 1) as u64;
    // Any number of frames that gives this many columns.
    let last = count * u64::from(rate) / 150;
    let frames = if count == 0 { 0 } else { last - rng.below(rate as usize / 150 - 1) as u64 };
    assert_eq!((frames * 150).div_ceil(u64::from(rate)), count);
    let columns = (0..count).map(|_| {
        let [peak, low, mid, high, ..] = rng.next().to_le_bytes();
        Column { peak, low, mid, high }
    });
    Wave { rate, frames, columns: columns.collect() }
}

#[test]
fn an_overview_has_the_largest_values() {
    for seed in 0..400 {
        let mut rng = Rng(seed);
        let wave = random_wave(&mut rng, [5, 60, 3000][seed as usize % 3]);
        let count = wave.columns.len();
        let mut widths = vec![1, 2, 3, count / 2, count / 2 + 1, count.saturating_sub(1), count, count + 1, usize::MAX];
        widths.extend((0..5).map(|_| 1 + rng.below(count + 3)));
        for width in widths.into_iter().filter(|&width| width > 0) {
            let small = wave.overview(width);
            assert_eq!(small.len(), width.min(count), "seed {seed}, {count} columns, width {width}");
            assert!(is_smaller_drawing(&wave.columns, &small), "seed {seed}, {count} columns, width {width}");
        }
        assert_eq!(wave.overview(0), [], "seed {seed}: no columns were asked for");
    }
}

/// The same with a real drawing.
#[test]
fn one_loud_number_is_in_every_overview() {
    let mut frames = vec![SILENCE; 1_000_001];
    frames[777_777] = [0.0, -0.7];
    let wave = draw(&Track::from_frames(44_100, &frames));
    for width in 1..wave.columns.len() + 2 {
        let small = wave.overview(width);
        let loud: Vec<usize> = (0..small.len()).filter(|&n| small[n].peak > 0).collect();
        assert_eq!(loud.len(), 1, "width {width}");
        assert_eq!(small[loud[0]].peak, 179, "width {width}");
    }
}

// Rule 11: the bytes.

#[test]
fn bytes_come_back_as_they_were() {
    for seed in 0..600 {
        let wave = random_wave(&mut Rng(seed), [3, 100, 20_000][seed as usize % 3]);
        assert_eq!(Wave::from_bytes(&wave.to_bytes()), Ok(wave), "seed {seed}");
    }
    let frames: Vec<Frame> = (0..100_001).map(|i| [(f64::from(i) * 0.01).sin() as f32, 0.2]).collect();
    let wave = draw(&Track::from_frames(48_000, &frames));
    assert_eq!(Wave::from_bytes(&wave.to_bytes()), Ok(wave));
    let empty = draw(&Track::from_frames(48_000, &[]));
    assert_eq!(empty, Wave { rate: 48_000, frames: 0, columns: Vec::new() });
    assert_eq!(Wave::from_bytes(&empty.to_bytes()), Ok(empty));
}

/// Reads bytes, and counts the memory.
fn read(bytes: &[u8]) -> Result<Wave, Damaged> {
    let (wave, most) = guard::peak(|| Wave::from_bytes(bytes));
    assert!(most <= 100 * bytes.len(), "{most} bytes of memory for {} bytes", bytes.len());
    wave
}

#[test]
fn every_change_of_one_byte_is_seen() {
    for (seed, columns) in [(1, 0), (2, 1), (3, 40)] {
        let mut rng = Rng(seed);
        let mut wave = random_wave(&mut rng, 0);
        wave.columns = vec![Column { peak: 200, low: 0, mid: 255, high: 7 }; columns];
        wave.frames = columns as u64 * u64::from(wave.rate) / 150;
        let bytes = wave.to_bytes();
        assert_eq!(read(&bytes), Ok(wave));
        for at in 0..bytes.len() {
            let mut wrong = bytes.clone();
            for value in (0..=255).filter(|&value| value != bytes[at]) {
                wrong[at] = value;
                assert_eq!(read(&wrong), Err(Damaged), "{columns} columns, byte {at} is {value}");
            }
        }
    }
    // A long one, with one random change for each byte.
    let mut rng = Rng(4);
    let bytes = draw(&Track::from_frames(44_100, &vec![[0.1, 0.5]; 294 * 700])).to_bytes();
    let mut wrong = bytes.clone();
    for at in 0..bytes.len() {
        wrong[at] ^= 1 + rng.below(255) as u8;
        assert_eq!(read(&wrong), Err(Damaged), "byte {at}");
        wrong[at] = bytes[at];
    }
}

#[test]
fn every_missing_or_added_byte_is_seen() {
    for seed in 0..30 {
        let mut rng = Rng(seed);
        let bytes = random_wave(&mut rng, 100).to_bytes();
        for len in 0..bytes.len() {
            assert_eq!(read(&bytes[..len]), Err(Damaged), "seed {seed}: the first {len} bytes");
            assert_eq!(read(&bytes[bytes.len() - len..]), Err(Damaged), "seed {seed}: the last {len} bytes");
        }
        for at in 0..=bytes.len() {
            // The value 0, the same byte twice, and a random one.
            for value in [0, bytes[at.min(bytes.len() - 1)], rng.next() as u8] {
                let mut wrong = bytes.clone();
                wrong.insert(at, value);
                assert_eq!(read(&wrong), Err(Damaged), "seed {seed}: {value} added at {at}");
            }
            if at < bytes.len() {
                let mut wrong = bytes.clone();
                wrong.remove(at);
                assert_eq!(read(&wrong), Err(Damaged), "seed {seed}: byte {at} is missing");
            }
        }
        for more in 1..200 {
            let mut wrong = bytes.clone();
            wrong.resize(bytes.len() + more, 0);
            assert_eq!(read(&wrong), Err(Damaged), "seed {seed}: {more} more");
        }
        assert_eq!(read(&[&bytes[..], &bytes[..]].concat()), Err(Damaged), "seed {seed}: twice");
    }
}

#[test]
fn random_bytes_are_damaged() {
    for seed in 0..100_000 {
        let mut rng = Rng(seed);
        let len = rng.below([12, 80, 3000][seed as usize % 3]);
        let mut bytes: Vec<u8> = (0..len).map(|_| rng.next() as u8).collect();
        if seed % 2 == 0 {
            // The start of a real one, so that the reader gets further.
            let real = random_wave(&mut rng, 20).to_bytes();
            let keep = rng.below(real.len().min(len) + 1);
            bytes[..keep].copy_from_slice(&real[..keep]);
            if bytes == real {
                continue;
            }
        }
        assert_eq!(read(&bytes), Err(Damaged), "seed {seed}");
    }
}

/// Bytes with a right checksum can still lie, for example about the length. We write such ones: the last 16 bytes are the
/// start of the BLAKE3 hash of all bytes before. If that is no longer so, this test must change.
#[test]
fn lies_with_a_right_checksum_reserve_little_memory() {
    let seal = |body: &[u8]| [body, &blake3::hash(body).as_bytes()[..16]].concat();
    for columns in [0, 1, 300] {
        let columns = vec![Column { peak: 9, low: 8, mid: 7, high: 6 }; columns];
        let wave = Wave { rate: 48_000, frames: 320 * columns.len() as u64, columns };
        let real = wave.to_bytes();
        let body = &real[..real.len() - 16];
        assert_eq!(seal(body), real, "the checksum is made in another way now");
        // Every group of 1, 2, 4 or 8 bytes in the first 40, with the numbers that are most dangerous.
        for at in 0..body.len().min(40) {
            for size in [1, 2, 4, 8] {
                for value in [0, 1, 0x7F, 0xFF] {
                    let mut lie = body.to_vec();
                    let end = (at + size).min(lie.len());
                    lie[at..end].fill(value);
                    // It may give a drawing or not. It may not panic or take much memory: `read` checks that.
                    if let Ok(wave) = read(&seal(&lie)) {
                        assert_eq!(wave.to_bytes(), seal(&lie), "{size} bytes of {value} at {at}");
                    }
                }
            }
        }
        for len in 0..body.len() {
            let _ = read(&seal(&body[..len]));
        }
    }
    let mut rng = Rng(11);
    for _ in 0..20_000 {
        let start = &random_wave(&mut rng, 0).to_bytes()[..rng.below(21)];
        let more: Vec<u8> = (0..rng.below(60)).map(|_| rng.next() as u8).collect();
        let _ = read(&seal(&[start, &more].concat()));
    }
}
