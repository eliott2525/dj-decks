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

/// Rule 33 says Out at the very end stands at the start of the loop.
/// With a 125 ms tail after the last kick, folding the whole position
/// puts both decks a quarter beat late. Check the first sound of Play too.
#[test]
fn out_after_the_song_ends_starts_on_the_first_kick() {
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
    assert_eq!(got, [(24_000., Some(24_000)); 2]);
}

/// Rule 29 says Exit goes back to the lap heard, even if it is now past EOF.
/// Rule 37 shortens the loop by 20 frames after its first jump. This must
/// not change what the owner heard before that jump.
#[test]
fn the_decoder_finishing_before_exit_does_not_change_the_heard_lap() {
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
    assert_eq!(got, [(State::Paused, 32_980., SILENCE); 2]);
}

/// Rule 29 promises a whole kick on the beat after the loop, even with
/// Exit just before it. The quiet loop makes any loss easy to measure.
#[test]
fn exit_one_ms_before_the_jump_keeps_the_next_kick() {
    let track = Track::from_frames(RATE, &tracks::kicks(RATE, 96_000, &[48_000.]));
    let play = |looping| {
        let mut deck = Engine::new(RATE);
        queue(&mut deck, 0, 0, load(track.clone(), &[0., 24_000., 48_000.]));
        queue(&mut deck, 0, 0, Press::Quantize(true));
        queue(&mut deck, 0, 0, Press::Play);
        if looping {
            queue(&mut deck, S + 24_480, 480, Press::LoopIn);
            queue(&mut deck, S + 43_680, 480, Press::LoopOut);
            queue(&mut deck, S + 47_952, 480, Press::LoopExit);
        }
        let sound = render(&mut deck, 62_400);
        let hits = measure::kicks(&sound[45_600..], RATE, 1.);
        assert_eq!(hits.len(), 1);
        hits[0]
    };
    let straight = play(false);
    let exited = play(true);
    assert!(straight.rest < -60.);
    assert!(
        exited.rest < -60. && exited.db.abs() <= 0.1 && (exited.at - straight.at).abs() <= 4.8,
        "straight {straight:?}, exited {exited:?}"
    );
}

/// Rule 31 protects the first kick of the loop. Out is heard 14 ms
/// before it and takes effect 4 ms before it. The next lap is the control.
#[test]
fn early_out_with_four_ms_left_keeps_the_first_kick() {
    let track = Track::from_frames(RATE, &tracks::kicks(RATE, 96_000, &[24_000.]));
    let level_change = |ms| {
        let mut deck = Engine::new(RATE);
        deck.set_loop_blend(ms);
        queue(&mut deck, 0, 0, load(track.clone(), &[0., 24_000., 48_000.]));
        queue(&mut deck, 0, 0, Press::Quantize(true));
        queue(&mut deck, 0, 0, Press::Play);
        queue(&mut deck, S + 24_480, 480, Press::LoopIn);
        queue(&mut deck, S + 47_808, 480, Press::LoopOut);
        let sound = render(&mut deck, 86_400);
        let energy = |hit: usize| sound[hit..hit + 9600].iter().flatten().map(|x| f64::from(*x).powi(2)).sum::<f64>();
        assert_eq!(energy(72_096), energy(24_096));
        10. * (energy(48_096) / energy(72_096)).log10()
    };
    let changes = [5., 10., 15., 20., 40.].map(level_change);
    assert!(changes.iter().all(|db| db.abs() <= 0.1), "5, 10, 15, 20, 40 ms: {changes:?} dB");
}

/// The beat target allows -45 dB of residual for a fractional loop.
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
    assert!(looped < -45., "straight {straight}, looped {looped}");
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
    for (file, card) in [
        (192_000, 44_100),
        (192_000, 48_000),
        (64_000, 48_000),
        (352_800, 44_100),
        (384_000, 48_000),
        (384_000, 44_100),
    ] {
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
