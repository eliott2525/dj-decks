//! Attacks on the deck around the key lock machine, step 3.

use deck_bench::{guard, measure, report, tracks};
use deck_core::{Beats, CHUNK, Deck, Engine, Frame, Loaded, Press, SILENCE, Stamped, Status, Track};
use std::f64::consts::TAU;
use std::sync::Arc;

const R: u32 = 48_000;

/// The start rises for 2 ms.
const S: usize = 96;

fn deck(rate: u32) -> Engine {
    Engine::with_key_lock(rate, Some(stretch_own::make))
}

fn press(d: &mut impl Deck, at: usize, p: Press) {
    guard::forbid(|| d.press(Stamped { at: at as u64, heard: at as u64, press: p })).unwrap();
}

fn start(d: &mut impl Deck, track: Arc<Track>, tempo: f64, lock: bool) {
    for p in [
        Press::Load(Loaded { track, beats: Arc::new(Beats::new([6000.0, 24_000.0])) }),
        Press::Tempo(tempo),
        Press::KeyLock(lock),
        Press::Quantize(true),
        Press::Play,
    ] {
        press(d, 0, p);
    }
}

fn play(d: &mut impl Deck, len: usize, block: usize) -> Vec<Frame> {
    let mut out = vec![SILENCE; len];
    guard::forbid(|| {
        for dst in out.chunks_mut(block) {
            d.render(dst);
        }
    });
    out
}

/// Rules 29, 30, 32, 45 and 46. Slowing during a blend moves the jump later.
/// Exit while the straight place is still short of the end must keep the original lap.
#[test]
fn exit_before_a_delayed_jump() {
    let mut d = deck(R);
    start(&mut d, Track::from_frames(R, &vec![[1.0; 2]; 48_000]), 0.0, false);
    press(&mut d, S + 6000, Press::LoopIn);
    press(&mut d, S + 21_000, Press::LoopOut);
    // The blend has already begun when the speed starts to fall.
    let j = S + 24_000;
    press(&mut d, j - 432, Press::Tempo(-0.16));
    play(&mut d, j, 256);
    let before = d.status().position;
    press(&mut d, j, Press::LoopExit);
    play(&mut d, 2400, 256);
    let after = d.status().position;
    let straight = 24_000.0 - 0.16 * 432.0 * 432.0 / 960.0;
    let wanted = 24_000.0 + 2400.0 - 0.16 * (2400.0 + 432.0 - 240.0);
    assert!(
        (before - straight).abs() < 1.0 && (after - wanted).abs() < 1.0,
        "before {before} vs {straight}, after {after} vs {wanted}"
    );
}

/// Rules 40, 44 and 49. Two moves at the same frame are one. Staying at zero
/// keeps the file exact, even if the first move would have started key lock.
#[test]
fn last_move_wins() {
    let mut d = deck(R);
    let sound = tracks::low_notes(R, 24_000);
    start(&mut d, Track::from_frames(R, &sound), 0.0, true);
    press(&mut d, 4000, Press::Tempo(0.08));
    press(&mut d, 4000, Press::Tempo(0.0));
    let got = play(&mut d, 24_000, 256);
    let wrong = got[S..].iter().zip(&sound).filter(|(a, b)| a.map(f32::to_bits) != b.map(f32::to_bits)).count();
    assert_eq!(wrong, 0);
}

struct StuckKeyLock(Engine);

impl Deck for StuckKeyLock {
    fn press(&mut self, p: Stamped) -> Result<(), Stamped> {
        if self.0.status().state == deck_core::State::Playing && matches!(p.press, Press::KeyLock(_)) {
            return Ok(());
        }
        self.0.press(p)
    }
    fn status(&self) -> Status {
        self.0.status()
    }
    fn render(&mut self, out: &mut [Frame]) {
        self.0.render(out)
    }
    fn take_back(&mut self) -> Option<Loaded> {
        self.0.take_back()
    }
    fn set_rate(&mut self, rate: u32) {
        self.0.set_rate(rate)
    }
    fn set_loop_blend(&mut self, ms: f64) {
        self.0.set_loop_blend(ms)
    }
}

/// Rules 48 and 50. Key lock must work when switched during a mix.
/// The report must reject a deck whose key lock button only works before Play.
#[test]
fn report_catches_dead_button() {
    let mut d = StuckKeyLock(deck(R));
    start(&mut d, Track::from_frames(R, &tracks::note(R, 60_000, 440.0, 0.8)), 0.06, false);
    play(&mut d, 5000, 256);
    press(&mut d, 6000, Press::KeyLock(true));
    let out = play(&mut d, 40_000, 256);
    let pitch = measure::pitch(&out[10_000..], R).unwrap();
    assert!((pitch - 466.4).abs() < 0.1);

    let rows = report::measure_real_deck(true, &|rate| Box::new(StuckKeyLock(deck(rate))));
    assert!(rows.iter().any(|r| r.key.starts_with("kl_") && !r.ok), "key lock passed at {pitch:.2} Hz");
}

/// A Hann window limits leakage from the nearby high tone.
fn component(note: impl Iterator<Item = f64>, len: usize, rate: f64, hz: f64) -> f64 {
    let (mut x, mut y) = (0.0, 0.0);
    for (i, s) in note.enumerate() {
        let a = TAU * i as f64;
        let window = 0.5 - 0.5 * (a / len as f64).cos();
        let (sin, cos) = (a * hz / rate).sin_cos();
        x += s * window * cos;
        y += s * window * sin;
    }
    20.0 * (4.0 * x.hypot(y) / len as f64).log10()
}

/// Rule 47 and the false note target. The output tone stays above 20 kHz.
/// At 18 kHz the level must stay below -90 dB, even during a single slider step.
/// An ideal copy of the bend checks that the pitch change itself passes.
#[test]
fn filter_switch() {
    let mut d = deck(R);
    let hz = 21_400.0;
    let track: Vec<_> = (0..20_000).map(|i| [(TAU * i as f64 * hz / 44_100.0).sin() as f32; 2]).collect();
    start(&mut d, Track::from_frames(44_100, &track), -0.048, false);
    let at = S + 5000;
    press(&mut d, at, Press::Tempo(-0.047));
    let out = play(&mut d, at + 1200, 256);
    let len = 1920;
    let from = at - 720;
    let ideal = (from..from + len).map(|i| {
        let k = i.saturating_sub(at) as f64;
        let area = (i - S) as f64 * 0.952 + 0.001 * (k.min(480.0).powi(2) / 960.0 + (k - 480.0).max(0.0));
        (TAU * area * hz / 48_000.0).sin()
    });
    let f = 18_000.0;
    let got = component(out[from..].iter().map(|x| f64::from(x[0])), len, 48_000.0, f);
    let wanted = component(ideal, len, 48_000.0, f);
    assert!(wanted < -100.0);
    assert!(got < -90.0, "at {f} Hz: {got:.1} dB vs {wanted:.1} dB");
}

/// Rules 5 and 51. A stop comes one frame before the blend of a jump that the
/// grains already contain. The jump goes on under the fall, as without the stop.
#[test]
fn stop_before_jump() {
    let mut sound = vec![SILENCE; 48_000];
    sound[..12_000].fill([1.0; 2]);
    let track = Track::from_frames(R, &sound);
    let j = S + (24_000.0_f64 / 1.06).ceil() as usize;
    let at = j - 481;
    let render = |stop| {
        let mut d = deck(R);
        start(&mut d, track.clone(), 0.06, true);
        press(&mut d, 6000, Press::LoopIn);
        press(&mut d, 17_000, Press::LoopOut);
        if stop {
            press(&mut d, at, Press::Play);
        }
        play(&mut d, j + 96, 256)
    };
    let (stopped, played) = (render(true), render(false));
    // Only the new lap has sound, so it is the jump that is heard here.
    let peak = stopped[at..].iter().map(|x| x[0].abs()).fold(0.0, f32::max);
    assert!(peak > 0.1, "no jump in the stop: {peak}");
    for (i, fall) in deck_core::rise(480).iter().enumerate() {
        let wanted = played[at + i][0] * (1.0 - fall);
        assert!((stopped[at + i][0] - wanted).abs() < 1e-6, "frame {i} of the stop");
    }
    assert!(stopped[at + 480..].iter().all(|x| *x == SILENCE));
}

/// Rules 49 and 51. A 375 ms loop jumps while key lock is getting ready.
/// The pulse 25 ms into the new lap is past the 70 ms takeover limit.
/// It must land within 1 ms of its beat even when Out comes at the start of the blend.
#[test]
fn out_during_start() {
    let mut d = deck(R);
    let mut sound = vec![SILENCE; 48_000];
    sound[7200..7248].fill([1.0; 2]);
    start(&mut d, Track::from_frames(R, &sound), 0.08, true);
    press(&mut d, 5600, Press::LoopIn);
    press(&mut d, 20_000, Press::Play);
    press(&mut d, 21_000, Press::Play);
    let paused = ((20_000 - S) as f64 * 1.08).round();
    let j = 21_000 + S + ((24_000.0 - paused) / 1.08).ceil() as usize;
    press(&mut d, j - 480, Press::LoopOut);
    let out = play(&mut d, j + 2200, 256);
    let pulse = out[j..].iter().position(|f| f[0] > 0.5).expect("pulse on the next lap");
    let expected = (24_000.0 - paused + 1200.0) / 1.08 + (21_000 + S) as f64 - j as f64;
    assert!((pulse as f64 - expected).abs() <= 48.0, "pulse {pulse} frames after jump, wanted {expected:.2}");
}

#[test]
fn switches_and_moves_sound_the_same_in_each_block_size() {
    for card in [44_100, 48_000] {
        let mut d = deck(card);
        for rate in [44_100, 96_000] {
            let track = Track::from_frames(rate, &tracks::low_notes(rate, rate as usize));
            let mut take = |block| {
                let t = d.status().frame as usize;
                for (i, p) in [
                    (0, Press::Load(Loaded { track: track.clone(), beats: Arc::default() })),
                    (0, Press::Tempo(-0.16)),
                    (0, Press::KeyLock(false)),
                    (0, Press::Play),
                    (3000, Press::Tempo(0.16)),
                    (5400, Press::Tempo(-0.16)),
                    (6432, Press::KeyLock(true)),
                    (7000, Press::Tempo(0.06)),
                    (7700, Press::LoopIn),
                    (11_111, Press::LoopOut),
                    (12_700, Press::Tempo(-0.16)),
                    (15_000, Press::LoopExit),
                    (16_545, Press::KeyLock(false)),
                    (16_666, Press::Play),
                ] {
                    press(&mut d, t + i, p);
                }
                let out = play(&mut d, 18_000, block);
                d.take_back();
                out
            };
            let reference = take(1);
            for block in [64, 127, 512, 4096] {
                let other = take(block);
                let diff = reference.iter().zip(&other).position(|(a, b)| a != b);
                assert_eq!(diff, None, "{rate}->{card}, block {block}");
            }
        }
    }
}

/// Rules 48 and 51. A late Out has already reached the new lap when Exit
/// is heard. Turning on key lock later must keep playing that lap.
#[test]
fn lock_after_exiting_a_late_blend() {
    let mut d = deck(R);
    // The two possible laps play on opposite sides.
    let mut sound = vec![[0.0, 1.0]; 48_000];
    sound[..20_000].fill([1.0, 0.0]);
    start(&mut d, Track::from_frames(R, &sound), 0.06, false);
    press(&mut d, 6000, Press::LoopIn);
    press(&mut d, 24_000, Press::LoopOut);
    press(&mut d, 24_240, Press::LoopExit);
    press(&mut d, 27_500, Press::KeyLock(true));
    let out = play(&mut d, 33_000, 256);
    let pos = d.status().position;
    let want = (33_000 - S) as f64 * 1.06 - 18_000.0;
    assert!((pos - want).abs() < 1.0);
    let f = out[32_999];
    assert!(f[0] > 0.9 && f[1] < 0.1, "at {pos}, heard {f:?}");
}

/// Rules 40, 49 and 53. If two moves at one frame leave tempo at zero
/// the decoder must not run out earlier than on a deck that stayed at zero.
#[test]
fn cancelled_move_at_decoded_edge() {
    let (mut writer, track) = Track::new(R, None);
    writer.push(&vec![[1.0; 2]; CHUNK]).unwrap();
    let go = |cancel| {
        let mut d = deck(R);
        start(&mut d, track.clone(), 0.0, true);
        if cancel {
            press(&mut d, 4000, Press::Tempo(0.08));
            press(&mut d, 4000, Press::Tempo(0.0));
        }
        let out = play(&mut d, CHUNK + S, 256);
        (out, d.status().missing)
    };
    let (a, ma) = go(true);
    let (b, mb) = go(false);
    let n = a.iter().zip(&b).position(|(x, y)| x != y);
    assert_eq!(ma, mb, "different from {n:?}");
    assert_eq!(n, None);
}

/// Rules 37 and 46. The loop ends within the decoded part and Out is
/// early. A speed increase during the blend must not cut off the old lap.
#[test]
fn faster_during_jump() {
    let (mut writer, track) = Track::new(R, None);
    writer.push(&vec![[1.0; 2]; CHUNK]).unwrap();
    let mut d = deck(R);
    d.set_loop_blend(40.0);
    let end = CHUNK - 128;
    let j = S + (end as f64 / 0.92).ceil() as usize;
    for (at, p) in [
        (0, Press::Load(Loaded { track, beats: Arc::new(Beats::new([4000.0, end as f64])) })),
        (0, Press::Tempo(-0.08)),
        (0, Press::Quantize(true)),
        (0, Press::Play),
        (5000, Press::LoopIn),
        (14_000, Press::LoopOut),
        (j - 1872, Press::Tempo(0.08)),
    ] {
        press(&mut d, at, p);
    }
    let out = play(&mut d, j + 2000, 256);
    let found = measure::click(&out[j - 2000..], R);
    let min = out[j - 2000..].iter().map(|x| x[0]).fold(1.0, f32::min);
    assert!(found.db < -80.0, "{:.1} dB, minimum {min}, missing {}", found.db, d.status().missing);
}

/// A slow start in a long decoded loop must not read beyond the decoded part (rules 37 and 49).
#[test]
fn natural_at_decoded_edge() {
    let (mut writer, track) = Track::new(R, None);
    writer.push(&vec![[1.0; 2]; CHUNK]).unwrap();
    let mut d = deck(R);
    let end = CHUNK - 80;
    let pause = 14_200;
    let resume = 15_000;
    for (at, p) in [
        (0, Press::Load(Loaded { track, beats: Arc::new(Beats::new([4000.0, end as f64])) })),
        (0, Press::Quantize(true)),
        (0, Press::Play),
        (5000, Press::LoopIn),
        (12_000, Press::LoopOut),
        (pause, Press::Play),
        (pause, Press::Tempo(-0.08)),
        (pause, Press::KeyLock(true)),
        (resume, Press::Play),
    ] {
        press(&mut d, at, p);
    }
    let out = play(&mut d, resume + 6000, 256);
    let found = measure::click(&out[resume + 1000..], R);
    let min = out[resume + 1000..].iter().map(|x| x[0]).fold(1.0, f32::min);
    assert!(found.db < -80.0, "{:.1} dB, minimum {min}, missing {}", found.db, d.status().missing);
}

/// Rule 5. All parts of the sound follow the same stop curve, even if a
/// jump began during the switch from direct reading to key lock.
#[test]
fn stop_during_key_lock_and_loop_blends() {
    let track = Track::from_frames(R, &vec![[1.0; 2]; 48_000]);
    let render = |stop| {
        let mut d = deck(R);
        start(&mut d, track.clone(), 0.06, false);
        press(&mut d, 6000, Press::LoopIn);
        press(&mut d, 24_000 - 2880 - 24, Press::KeyLock(true));
        press(&mut d, 24_000, Press::LoopOut);
        if stop {
            press(&mut d, 24_048, Press::Play);
        }
        play(&mut d, 25_000, 256)
    };
    let a = render(true);
    let b = render(false);
    let (n, diff) = deck_core::rise(480)
        .iter()
        .enumerate()
        .map(|(i, g)| {
            let n = 24_048 + i;
            (n, (a[n][0] - b[n][0] * (1.0 - g)).abs())
        })
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .unwrap();
    assert!(diff < 1e-4, "error {diff} at {n}, playing {:?}, stopped {:?}", b[n], a[n]);
}

/// Rules 29 and 51. Exiting a jump while key lock takes over must keep
/// the level of a constant track. Both laps play the same thing.
#[test]
fn exit_during_key_lock_and_loop_blends() {
    let track = Track::from_frames(R, &vec![[1.0; 2]; 48_000]);
    let mut d = deck(R);
    start(&mut d, track, 0.06, false);
    press(&mut d, 6000, Press::LoopIn);
    let j = S + (24_000.0_f64 / 1.06).ceil() as usize;
    press(&mut d, j - 480 - 2880 - 24, Press::KeyLock(true));
    press(&mut d, j - 480, Press::LoopOut);
    press(&mut d, j - 432, Press::LoopExit);
    let a = play(&mut d, j + 3000, 256);
    let (i, min) = a[j - 480..j + 480].iter().map(|x| x[0]).enumerate().min_by(|a, b| a.1.total_cmp(&b.1)).unwrap();
    assert!(min > 0.999, "down to {min} at {i} after the blend started");
}

#[test]
fn cue_and_back_to_zero() {
    for lock in [false, true] {
        let mut d = deck(R);
        let sound = tracks::low_notes(R, 96_000);
        start(&mut d, Track::from_frames(R, &sound), -0.08, lock);
        press(&mut d, 5000, Press::LoopIn);
        press(&mut d, 8200, Press::CueDown);
        for n in 0..20 {
            let t = 10_000 + n * 2400;
            press(&mut d, t, Press::CueDown);
            press(&mut d, t + 1800, Press::CueUp);
        }
        press(&mut d, 58_000, Press::Play);
        press(&mut d, 66_000, Press::Tempo(0.0));
        press(&mut d, 70_000, Press::Play);
        press(&mut d, 71_000, Press::Play);
        let out = play(&mut d, 80_000, 127);
        let click = measure::click(&out[5000..], R);
        // The 2 ms rise does not advance the position. The ramp averages 96% speed.
        let pos = 6000 + (((8000 - S) as f64) * 0.92 + 480.0 * 0.96 + 3520.0).round() as usize;
        assert_eq!(d.status().position, (pos + 8904) as f64);
        assert!(click.db < -80.0);
        assert!(out[71_000 + S..] == sound[pos..pos + 8904]);
    }
}

#[test]
fn halving_a_loop_keeps_the_beat() {
    let mut d = deck(R);
    let mut sound = vec![SILENCE; 96_000];
    for i in [6000, 18_000, 30_000, 42_000] {
        sound[i..i + 32].fill([1.0; 2]);
    }
    let load = Press::Load(Loaded {
        track: Track::from_frames(R, &sound),
        beats: Arc::new(Beats::new([6000.0, 18_000.0, 30_000.0, 42_000.0])),
    });
    for (t, p) in [
        (0, load),
        (0, Press::KeyLock(true)),
        (0, Press::Quantize(true)),
        (0, Press::Tempo(0.06)),
        (0, Press::Play),
        (5800, Press::LoopIn),
        (27_000, Press::LoopOut),
        (56_000, Press::LoopExit),
        (56_500, Press::LoopIn),
        (68_000, Press::LoopOut),
    ] {
        press(&mut d, t, p);
    }
    let out = play(&mut d, 100_000, 127);
    let mut worst = 0;
    for b in 0..9 {
        let k = S + ((6000 + 12_000 * b) as f64 / 1.06).round() as usize;
        let peak = out[k - 300..k + 300].iter().position(|f| f[0] > 0.5).unwrap();
        worst = worst.max(peak.abs_diff(300));
    }
    assert_eq!(d.status().looping.unwrap().length, 12_000.0);
    assert!(worst < 48);
}
