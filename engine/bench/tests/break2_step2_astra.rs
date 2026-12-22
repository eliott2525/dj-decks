mod reference;

use deck_bench::run::{Script, slowest};
use deck_bench::{guard, measure, report::measure_real_deck, tracks};
use deck_core::{Beats, CHUNK, Deck, Engine, Frame, Loaded, Press, SILENCE, Stamped, State, Status, Track, frames_in};
use std::sync::Arc;

const RATE: u32 = 48_000;
const S: u64 = 96;

fn load(track: Arc<Track>, beats: &[f64]) -> Press {
    Press::Load(Loaded { track, beats: Arc::new(Beats::new(beats.iter().copied())) })
}

fn queue(deck: &mut dyn Deck, at: u64, wait: u64, press: Press) {
    deck.press(Stamped { press, at, heard: at - wait }).unwrap();
}

fn render(deck: &mut dyn Deck, frames: u64) -> Vec<Frame> {
    let mut out = vec![SILENCE; frames as usize];
    for block in out.chunks_mut(256) {
        deck.render(block);
    }
    out
}

fn both<T>(run: impl Fn(&mut dyn Deck) -> T) -> [T; 2] {
    [run(&mut Engine::new(RATE)), run(&mut reference::Reference::new(RATE))]
}

/// Rule 33: with a 125 ms tail after the last kick, an Out after the end stands 125 ms after the start,
/// as if it had come just before the end. Check the first sound of Play too.
#[test]
fn out_after_the_song_ends_stands_as_far_after_the_start() {
    let track = Track::from_frames(RATE, &tracks::places(0, 54_000));
    let got = both(|deck| {
        queue(deck, 0, 0, load(track.clone(), &[0., 24_000., 48_000.]));
        queue(deck, 0, 0, Press::Quantize(true));
        queue(deck, 0, 0, Press::Play);
        queue(deck, S + 24_480, 480, Press::LoopIn);
        queue(deck, S + 60_000, 480, Press::LoopOut);
        render(deck, S + 62_000);
        let s = deck.status();
        assert_eq!(s.looping.unwrap().length, 24_000.);
        queue(deck, s.frame, 480, Press::Play);
        let sound = render(deck, S + 1);
        (s.position, tracks::place(sound[S as usize]))
    });
    assert_eq!(got, [(30_000., Some(30_000)); 2]);
}

/// Rule 37 shortens the loop by 20 frames after its first jump, and the laps count from 0 again.
/// So an Exit that was heard before that jump stays in the lap that plays.
#[test]
fn after_the_real_end_arrives_an_exit_stays_in_the_lap_that_plays() {
    let got = both(|deck| {
        let (mut writer, track) = Track::new(RATE, None);
        writer.push(&vec![[0.5; 2]; 32_980]).unwrap();
        assert_eq!(track.decoded(), 2 * CHUNK as u64);
        queue(deck, 0, 0, load(track, &[9000., 33_000.]));
        queue(deck, 0, 0, Press::Quantize(true));
        queue(deck, 0, 0, Press::Play);
        queue(deck, S + 10_440, 1440, Press::LoopIn);
        queue(deck, S + 28_440, 1440, Press::LoopOut);
        queue(deck, S + 33_240, 1440, Press::LoopExit);
        let before = render(deck, S + 33_120);
        assert_eq!(before[(S + 31_800) as usize], [0.5; 2]);
        assert_eq!(deck.status().position, 9120.);
        writer.finish();
        let after = render(deck, 2400);
        let s = deck.status();
        (s.state, s.position, after[2399])
    });
    assert_eq!(got, [(State::Playing, 11_520., [0.5; 2]); 2]);
}

/// Rule 29 promises a whole kick on the beat after the loop, even with
/// Exit just before it, and at most 1.5 dB less in the last 5 ms.
/// The quiet loop makes any loss easy to measure.
#[test]
fn an_exit_just_before_the_jump_keeps_the_next_kick() {
    let track = Track::from_frames(RATE, &tracks::kicks(RATE, 96_000, &[48_000.]));
    let play = |left: Option<u64>| {
        let mut deck = Engine::new(RATE);
        queue(&mut deck, 0, 0, load(track.clone(), &[0., 24_000., 48_000.]));
        queue(&mut deck, 0, 0, Press::Quantize(true));
        queue(&mut deck, 0, 0, Press::Play);
        if let Some(left) = left {
            queue(&mut deck, S + 24_480, 480, Press::LoopIn);
            queue(&mut deck, S + 43_680, 480, Press::LoopOut);
            queue(&mut deck, S + 48_000 - left, 480, Press::LoopExit);
        }
        let sound = render(&mut deck, 62_400);
        let hits = measure::kicks(&sound[45_600..], RATE, 1.);
        assert_eq!(hits.len(), 1);
        hits[0]
    };
    let straight = play(None);
    assert!(straight.rest < -60.);
    for left in [1, 5, 24, 48, 96, 144, 192, 239, 240, 300, 479, 480] {
        let exited = play(Some(left));
        println!("{left}: {exited:?}");
        let whole = left >= 240;
        let limit = if whole { 0.1 } else { 1.5 };
        assert!(!whole || exited.rest < -60., "{left}: {exited:?}");
        assert!((exited.db - straight.db).abs() <= limit, "{left}: straight {straight:?}, exited {exited:?}");
        assert!(
            (exited.at - straight.at).abs() <= if whole { 0.1 } else { 4.8 },
            "{left}: straight {straight:?}, exited {exited:?}"
        );
    }
}

/// Rule 31 protects the first kick of the loop. Out takes effect a few ms
/// before it. The next lap is the control.
#[test]
fn an_early_out_keeps_the_first_kick() {
    let track = Track::from_frames(RATE, &tracks::kicks(RATE, 96_000, &[24_000.]));
    let level_change = |ms, left: u64| {
        let mut deck = Engine::new(RATE);
        deck.set_loop_blend(ms);
        queue(&mut deck, 0, 0, load(track.clone(), &[0., 24_000., 48_000.]));
        queue(&mut deck, 0, 0, Press::Quantize(true));
        queue(&mut deck, 0, 0, Press::Play);
        queue(&mut deck, S + 24_480, 480, Press::LoopIn);
        queue(&mut deck, S + 48_000 - left, 480, Press::LoopOut);
        let sound = render(&mut deck, 86_400);
        let energy = |hit: usize| sound[hit..hit + 9600].iter().flatten().map(|x| f64::from(*x).powi(2)).sum::<f64>();
        assert_eq!(energy(72_096), energy(24_096));
        10. * (energy(48_096) / energy(72_096)).log10()
    };
    for left in [1, 5, 24, 48, 96, 144, 192, 239, 240, 480] {
        let changes = [5., 10., 15., 20., 40.].map(|ms| level_change(ms, left));
        println!("{left}: {changes:?}");
        let limit = if left >= 192 { 0.1 } else { 1.0 };
        assert!(changes.iter().all(|db| db.abs() <= limit), "{left} left, 5, 10, 15, 20, 40 ms: {changes:?} dB");
    }
}

/// The beat target allows -45 dB of residual for a fractional loop, for files of 44.1 kHz and more.
/// This file has fewer places to land on, so it gets 9 dB more, and never a wrong kick.
/// A 16 kHz file on a 48 kHz card makes half a file frame 1.5 output
/// frames. Compare the same kick with and without Out.
#[test]
fn a_half_frame_on_a_low_rate_recording_keeps_the_kick_shape() {
    let beats = [8000., 16_000.5, 24_001.];
    let track = Track::from_frames(16_000, &tracks::kicks(16_000, 32_000, &beats));
    let play = |looping| {
        let mut deck = Engine::new(RATE);
        queue(&mut deck, 0, 0, load(track.clone(), &beats));
        queue(&mut deck, 0, 0, Press::Quantize(true));
        queue(&mut deck, 0, 0, Press::Play);
        if looping {
            queue(&mut deck, S + 24_480, 480, Press::LoopIn);
            queue(&mut deck, S + 48_482, 480, Press::LoopOut);
        }
        let sound = render(&mut deck, 62_400);
        let hits = measure::kicks(&sound[45_600..], RATE, 1.);
        assert_eq!(hits.len(), 1);
        hits[0].rest
    };
    let straight = play(false);
    let looped = play(true);
    assert!(straight < -45., "straight {straight}");
    assert!(looped < -36., "straight {straight}, looped {looped}");
}

/// A deck whose two gains dip together over 10 ms after Exit.
/// The transition is smooth, so measuring only clicks cannot catch it.
struct Dip {
    engine: Engine,
    rate: u32,
    exit: Option<u64>,
}

impl Dip {
    fn new(rate: u32) -> Self {
        Self { engine: Engine::new(rate), rate, exit: None }
    }
}

impl Deck for Dip {
    fn press(&mut self, press: Stamped) -> Result<(), Stamped> {
        let exit = matches!(press.press, Press::LoopExit);
        let at = press.at;
        self.engine.press(press)?;
        if exit {
            self.exit = Some(at);
        }
        Ok(())
    }
    fn render(&mut self, out: &mut [Frame]) {
        let from = self.engine.status().frame;
        self.engine.render(out);
        if let Some(at) = self.exit {
            let len = frames_in(10., self.rate);
            for (i, sample) in out.iter_mut().enumerate() {
                let n = from + i as u64;
                if (at..at + len).contains(&n) {
                    let t = (n - at) as f64 / len as f64;
                    let gain = (1. - (std::f64::consts::PI * t).sin().powi(4)) as f32;
                    *sample = sample.map(|x| x * gain);
                }
            }
        }
    }
    fn status(&self) -> Status {
        self.engine.status()
    }
    fn set_rate(&mut self, rate: u32) {
        self.rate = rate;
        self.engine.set_rate(rate);
    }
    fn take_back(&mut self) -> Option<Loaded> {
        self.engine.take_back()
    }
}

/// Rules 29 and 31 give two gains that sum to one on the way back.
/// A report that checks sound in blends must reject a silent midpoint.
#[test]
fn the_report_rejects_a_hole_on_exit() {
    let mut deck = Dip::new(RATE);
    let track = Track::from_frames(RATE, &vec![[0.5; 2]; 96_000]);
    queue(&mut deck, 0, 0, load(track, &[0., 24_000., 48_000.]));
    queue(&mut deck, 0, 0, Press::Quantize(true));
    queue(&mut deck, 0, 0, Press::Play);
    queue(&mut deck, S + 24_480, 480, Press::LoopIn);
    queue(&mut deck, S + 43_680, 480, Press::LoopOut);
    let exit = S + 48_144;
    queue(&mut deck, exit, 480, Press::LoopExit);
    let out = render(&mut deck, exit + 481);
    assert_eq!(out[exit as usize], [0.5; 2]);
    assert_eq!(out[exit as usize + 240], SILENCE);
    assert_eq!(out[exit as usize + 480], [0.5; 2]);
    let rows = measure_real_deck(true, &|rate| Box::new(Dip::new(rate)));
    let failed: Vec<_> = rows.iter().filter(|r| !r.info && !r.ok).map(|r| r.name).collect();
    assert!(failed.iter().any(|name| name.starts_with("Loop")), "failed rows {failed:?}");
}

/// Rule 6 and the block target cover an ordinary jump with no stops.
/// Compare the cost of the same low note at several file and card rates.
#[test]
fn a_single_long_blend_keeps_the_time_target() {
    if cfg!(debug_assertions) || std::env::var_os("CI").is_some() {
        return;
    }
    let mut worst = 0.0_f64;
    for (file, card) in [(192_000, 44_100), (192_000, 48_000), (64_000, 48_000)] {
        let track = Track::from_frames(file, &tracks::note(file, file as usize / 2, 110., 0.9));
        let script = Script::new(256 * 60)
            .press(0, load(track, &[]))
            .press(0, Press::Play)
            .press(frames_in(80., card), Press::LoopIn)
            .press(frames_in(190., card), Press::LoopOut);
        let make = || -> Box<dyn Deck> {
            let mut deck = Engine::new(card);
            deck.set_loop_blend(40.);
            Box::new(deck)
        };
        let got = slowest(&make, &script, 256, card, 7);
        let (_, bytes) = guard::peak(make);
        println!("{file} on {card}: {got:?}, {bytes} bytes");
        assert!(bytes < 20_000_000);
        worst = worst.max(got.share);
    }
    assert!(worst < 0.10, "worst {:.2}%", 100. * worst);
}
