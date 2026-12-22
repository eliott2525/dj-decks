use deck_bench::run::{Blocks, Script, run, slowest};
use deck_bench::{report::measure_real_deck, tracks};
use deck_core::{Beats, CHUNK, Deck, Engine, Frame, Loaded, Press, SILENCE, Stamped, State, Status, Track, frames_in};
use std::sync::Arc;

const RATE: u32 = 48_000;
const S: u64 = 96;

fn load(track: Arc<Track>, beats: &[f64]) -> Press {
    Press::Load(Loaded { track, beats: Arc::new(Beats::new(beats.iter().copied())) })
}

fn press(deck: &mut dyn Deck, heard: u64, delay: u64, press: Press) {
    deck.press(Stamped { press, at: heard + delay, heard }).unwrap();
}

struct Player {
    deck: Engine,
    hits: Vec<u64>,
    last_loud: Option<u64>,
}

impl Player {
    fn new(song: &Loaded, quantize: bool) -> Self {
        let mut deck = Engine::new(RATE);
        press(&mut deck, 0, 0, Press::Load(song.clone()));
        press(&mut deck, 0, 0, Press::Quantize(quantize));
        press(&mut deck, 0, 0, Press::Play);
        Self { deck, hits: Vec::new(), last_loud: None }
    }

    fn play_to(&mut self, end: u64) {
        let mut buf = [SILENCE; 256];
        let mut frame = self.deck.status().frame;
        while frame < end {
            let block = &mut buf[..(end - frame).min(256) as usize];
            self.deck.render(block);
            for sample in block {
                // A kick crosses this line many times. A 20 ms quiet gap separates two hits.
                if sample[0].abs() > 0.1 {
                    if self.last_loud.is_none_or(|last| frame - last > 960) {
                        self.hits.push(frame);
                    }
                    self.last_loud = Some(frame);
                }
                frame += 1;
            }
        }
        assert_eq!(self.deck.status().missing, 0);
    }
}

/// Rules 28 and 30 keep the beat. Each loop may leave half a frame when it ends, and the beat target allows 0.1 ms more.
/// At 133.59375 BPM the song repeats after 19 kicks. Both three and four
/// laps round up. Losing that fraction at each Exit would make us late.
/// Exit and mark the next In on the same beat, with a 10 ms wait for every button.
#[test]
fn four_laps_at_a_time_stay_with_the_other_deck() {
    let piece = 25 * CHUNK;
    let gap = piece as f64 / 19.;
    let grid = |i: u64| i as f64 * gap;
    let beat = |i| S + grid(i).round() as u64;
    let end = u64::from(RATE) * if cfg!(debug_assertions) { 60 } else { 3600 };
    let repeats = end.div_ceil(piece as u64) + 1;
    let kicks = tracks::kicks(RATE, piece, &(0..19).map(grid).collect::<Vec<_>>());
    let song = Loaded {
        track: Track::repeating(RATE, &kicks, repeats as usize),
        beats: Arc::new(Beats::new((0..19 * repeats).map(grid))),
    };
    let mut straight = Player::new(&song, false);
    let mut snapped = Player::new(&song, true);
    let mut free = Player::new(&song, false);
    let mut seed = 25_u32;
    let mut jitter = || {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        i64::from(seed % 3841) - 1920
    };
    let mut start = 1;
    let mut enter = beat(start).saturating_add_signed(jitter());
    while beat(start + 5) <= end {
        let out = beat(start + 1).saturating_add_signed(jitter());
        let exit = beat(start + 4).saturating_add_signed(jitter().min(1680));
        for player in [&mut snapped, &mut free] {
            press(&mut player.deck, enter, 480, Press::LoopIn);
            press(&mut player.deck, out, 480, Press::LoopOut);
            press(&mut player.deck, exit, 480, Press::LoopExit);
            player.play_to(beat(start + 2));
            assert!(player.deck.status().looping.is_some());
        }
        assert!((snapped.deck.status().looping.unwrap().length - gap).abs() < 0.001);
        start += 4;
        enter = (exit + 240).max(beat(start).saturating_add_signed(jitter()));
    }
    for player in [&mut straight, &mut snapped, &mut free] {
        player.play_to(end);
        assert!(player.deck.status().looping.is_none());
    }
    let errors: Vec<_> = snapped.hits.iter().zip(&straight.hits).map(|(&a, &b)| a as i64 - b as i64).collect();
    let worst = errors.iter().max_by_key(|e| e.abs()).unwrap();
    let first = errors.iter().position(|e| e.abs() > 4);
    let gaps_and_extras = |player: &Player| {
        let mut counts = vec![0_u64; straight.hits.len()];
        for &hit in &player.hits {
            let beat = (hit.saturating_sub(S) as f64 / gap).round() as usize;
            if let Some(count) = counts.get_mut(beat) {
                *count += 1;
            }
        }
        (counts.iter().filter(|&&n| n == 0).count(), counts.iter().map(|n| n.saturating_sub(1)).sum::<u64>())
    };
    println!("empty beats and extra attacks, on {:?}, off {:?}", gaps_and_extras(&snapped), gaps_and_extras(&free));
    println!(
        "{} loops, kicks straight {}, on {}, off {}, first outside 0.1 ms {first:?}, worst {worst} frames",
        start / 4,
        straight.hits.len(),
        snapped.hits.len(),
        free.hits.len()
    );
    assert_eq!(straight.hits.len(), (end as f64 / gap).ceil() as usize);
    assert_eq!(gaps_and_extras(&snapped), (0, 0));
    assert_eq!(snapped.hits.len(), straight.hits.len());
    assert!(worst.abs() <= 4 + (start / 8) as i64, "{} ms", *worst as f64 / 48.);
}

/// A smooth fold to mono on Exit loses a stereo signal even though a mono signal keeps its level.
struct Fold {
    deck: Engine,
    rate: u32,
    exit: Option<u64>,
}

impl Fold {
    fn new(rate: u32) -> Self {
        Self { deck: Engine::new(rate), rate, exit: None }
    }
}

impl Deck for Fold {
    fn press(&mut self, event: Stamped) -> Result<(), Stamped> {
        let exit = matches!(event.press, Press::LoopExit);
        let at = event.at;
        self.deck.press(event)?;
        if exit {
            self.exit = Some(at);
        }
        Ok(())
    }

    fn render(&mut self, out: &mut [Frame]) {
        let from = self.deck.status().frame;
        self.deck.render(out);
        if let Some(at) = self.exit {
            let len = frames_in(10., self.rate);
            for (i, sample) in out.iter_mut().enumerate() {
                let frame = from + i as u64;
                if (at..at + len).contains(&frame) {
                    let t = (frame - at) as f64 / len as f64;
                    let mix = (std::f64::consts::PI * t).sin().powi(4) as f32;
                    let mid = 0.5 * (sample[0] + sample[1]);
                    *sample = sample.map(|x| x + mix * (mid - x));
                }
            }
        }
    }

    fn status(&self) -> Status {
        self.deck.status()
    }
    fn set_rate(&mut self, rate: u32) {
        self.rate = rate;
        self.deck.set_rate(rate);
    }
    fn set_loop_blend(&mut self, ms: f64) {
        self.deck.set_loop_blend(ms);
    }
    fn take_back(&mut self) -> Option<Loaded> {
        self.deck.take_back()
    }
}

/// Loop hold allows 0.01 dB through an Exit. Check the report sees the loss
/// when both channels carry a constant, but different, signal.
#[test]
fn the_report_rejects_lost_stereo_on_exit() {
    let side = [0.5, -0.5];
    let track = Track::from_frames(RATE, &vec![side; 96_000]);
    let j = S + 48_000;
    let exit = j + 144;
    let script = Script::new(exit + 481)
        .press(0, load(track, &[0., 24_000., 48_000.]))
        .press(0, Press::Quantize(true))
        .press(0, Press::Play)
        .press(S + 24_000, Press::LoopIn)
        .press(S + 44_000, Press::LoopOut)
        .press_heard(exit, exit - 480, Press::LoopExit);
    let rec = run(&mut Fold::new(RATE), &script, &Blocks::Same(256));
    let out = &rec.sound[exit as usize..];
    assert_eq!([out[0], out[240], out[480]], [side, SILENCE, side]);
    let rows = measure_real_deck(true, &|rate| Box::new(Fold::new(rate)));
    let failed: Vec<_> = rows.iter().filter(|r| !r.info && !r.ok).map(|r| r.name).collect();
    let hold = rows.iter().find(|r| r.name == "Loop hold").unwrap();
    assert!(!failed.is_empty(), "Loop hold {}, failed rows {failed:?}", hold.display);
}

/// A 20 ms loop. The late Out starts a first blend at 6240, then a second at 6720.
/// Exit was heard before either one. Its way back waits until 7200.
fn pending() -> Script {
    let track = Track::from_frames(RATE, &tracks::places(0, 48_000));
    Script::new(S + 8400)
        .press(0, load(track, &[]))
        .press(0, Press::Play)
        .press_heard(S + 5280, S + 4800, Press::LoopIn)
        .press_heard(S + 6240, S + 5760, Press::LoopOut)
        .press_heard(S + 6840, S + 6060, Press::LoopExit)
}

/// Rule 29 says the track goes on from the lap heard at Exit. Rule 38 drops the blend
/// when changing cards. Dropping that blend should still leave us on the way back to lap 0.
#[test]
fn replacing_a_card_keeps_an_exit_that_is_still_waiting() {
    let mut places = Vec::new();
    for change in [7199, 7200, 7201] {
        let script = pending().rate(S + change, RATE);
        let rec = run(&mut Engine::new(RATE), &script, &Blocks::Same(256));
        let status = rec.blocks.last().unwrap().status;
        assert!(status.looping.is_none());
        let last = tracks::place(*rec.sound.last().unwrap()).unwrap();
        assert_eq!(last + 1, status.position as u64);
        places.push(last);
    }
    assert_eq!(places, [8399 - S; 3]);
}

/// Check both sides of the jumps, Exit and return, even while the return waits.
/// The second Exit must leave the first one alone (rule 29).
#[test]
fn a_second_exit_pause_and_cue_find_the_original_lap() {
    for h in [6239, 6240, 6241, 6719, 6720, 6721, 6839, 6840, 6841, 7000, 7199, 7200, 7201, 7679, 7680, 7681] {
        let pause = S + (h + 128).max(6900);
        let script = pending()
            .press_heard(S + 6850, S + 6100, Press::LoopExit)
            .press_heard(pause, S + h, Press::Play)
            .press(pause + 200, Press::CueDown);
        let mut deck = Engine::new(RATE);
        run(&mut deck, &script, &Blocks::Same(127));
        let s = deck.status();
        assert_eq!((s.state, s.cue, s.position), (State::Paused, h, h as f64));
    }
}

/// Wrap the history of Exits. Each one leaves the first jump of a 10 ms loop,
/// and each new In was heard in the previous jump. Follow that with a different song.
/// Rule 39 must keep old presses away from the new song.
#[test]
fn many_returns_and_a_load_do_not_depend_on_the_blocks() {
    let n = 150;
    let last = S + 4800 + (n - 1) * 1024;
    let track = Track::from_frames(RATE, &tracks::note(RATE, 180_000, 110., 0.9));
    let mut script = Script::new(last + 2400).press(0, load(track, &[])).press(0, Press::Play);
    for i in 0..n {
        let t = S + 4800 + i * 1024;
        script = script
            .press_heard(t + 480, t, Press::LoopIn)
            .press_heard(t + 960, t + 480, Press::LoopOut)
            .press_heard(t + 1080, t + 600, Press::LoopExit);
    }
    let pause = script.clone().press_heard(last + 1600, last + 1024, Press::Play);
    let load_at = script.frames;
    let mut next = script
        .press(load_at, load(Track::from_frames(RATE, &tracks::places(0, 16_000)), &[]))
        .press_heard(load_at + 100, load_at - 200, Press::LoopIn)
        .press_heard(load_at + 200, load_at - 100, Press::LoopOut)
        .press(load_at + 400, Press::Play);
    next.frames += 10_000;
    let mut deck = Engine::new(RATE);
    run(&mut deck, &pause, &Blocks::Same(256));
    assert_eq!(deck.status().position, (last + 1024 - S) as f64);
    let play = |blocks| {
        let mut deck = Engine::new(RATE);
        let rec = run(&mut deck, &next, &blocks);
        let s = deck.status();
        assert_eq!((s.track, s.mark, s.looping, s.position), (2, None, None, 9504.));
        (rec.sound, s)
    };
    let (sound, state) = play(Blocks::Same(1));
    for blocks in [Blocks::Same(256), Blocks::Same(4096), Blocks::Cycle(vec![0, 7, 62, 513, 239])] {
        let (other, status) = play(blocks);
        assert_eq!(state, status);
        assert_eq!(sound.iter().zip(other).position(|(a, b)| *a != b), None);
    }
}

/// Rule 28 counts from a fractional beat, including outside an uneven list.
/// The start is halfway through a gap. Each expected end is halfway through another.
#[test]
fn count_past_both_ends_of_an_uneven_grid() {
    let beats = [40_000., 60_000., 86_000., 108_000.];
    let track = Track::from_frames(RATE, &tracks::places(0, 160_000));
    for (start, end) in [(10_000, 30_000), (10_000, 73_000), (50_000, 97_000), (73_000, 141_000), (119_000, 141_000)] {
        let script = Script::new(S + end + 5000)
            .press(0, load(track.clone(), &beats))
            .press(0, Press::Play)
            .press(S + start, Press::LoopIn)
            .press(S + start + 500, Press::Quantize(true))
            .press_heard(S + end - 150, S + end - 500, Press::LoopOut);
        for ms in [5., 10., 40.] {
            let mut deck = Engine::new(RATE);
            deck.set_loop_blend(ms);
            let rec = run(&mut deck, &script, &Blocks::Same(256));
            assert_eq!(deck.status().looping.unwrap().length, (end - start) as f64);
            assert_eq!(tracks::place(*rec.sound.last().unwrap()), Some(start + 4999));
        }
    }
}

/// Rule 29 can blend a way back into a jump that is still running.
/// Include the rate conversion, the press and the lookup of a corrected frame in the deadline.
#[test]
fn a_return_during_a_jump_keeps_the_block_deadline() {
    if cfg!(debug_assertions) || std::env::var_os("CI").is_some() {
        return;
    }
    let mut worst = 0.0_f64;
    for (file, card) in [(192_000, 44_100), (192_000, 48_000), (48_000, 48_000)] {
        let ms = |x| frames_in(x, card);
        let track = Track::from_frames(file, &tracks::note(file, file as usize, 110., 0.9));
        let beats = Beats::steady(120., 0., file, u64::from(file));
        let script = Script::new(ms(620.))
            .press(0, Press::Load(Loaded { track, beats: Arc::new(beats) }))
            .press(0, Press::Quantize(true))
            .press(0, Press::LoopIn)
            .press(0, Press::Play)
            .press(ms(497.), Press::LoopOut)
            .press_heard(ms(501.), ms(491.), Press::LoopExit)
            .press_heard(ms(513.), ms(503.), Press::LoopIn);
        for blend in [5., 10., 40.] {
            let make = || -> Box<dyn Deck> {
                let mut deck = Engine::new(card);
                deck.set_loop_blend(blend);
                Box::new(deck)
            };
            let got = slowest(&make, &script, 256, card, 7);
            println!("{file} on {card}, {blend} ms: {got:?}");
            worst = worst.max(got.share);
        }
    }
    assert!(worst < 0.1, "worst {:.2}%", 100. * worst);
}

/// Rule 29 allows 1.5 dB lost on the first kick after the loop for an Exit in
/// the last 5 ms. The hand is always that early. The card adds just 4 ms,
/// putting the press one frame before the jump, on it, or a little after it.
#[test]
fn the_kick_after_a_quiet_loop_survives_a_four_ms_wait() {
    let beats = [0., 24_000., 48_000.];
    let track = Track::from_frames(RATE, &tracks::kicks(RATE, 96_000, &[48_000.]));
    let j = S + 48_000;
    let energy = |ms, exit: Option<u64>| {
        let mut deck = Engine::new(RATE);
        deck.set_loop_blend(ms);
        let mut script = Script::new(j + 9600)
            .press(0, load(track.clone(), &beats))
            .press(0, Press::Quantize(true))
            .press(0, Press::Play);
        if let Some(at) = exit {
            script = script.press(S + 24_000, Press::LoopIn).press(S + 42_000, Press::LoopOut).press_heard(
                at,
                at - 192,
                Press::LoopExit,
            );
        }
        let rec = run(&mut deck, &script, &Blocks::Same(256));
        assert_eq!(deck.status().position, 57_600.);
        rec.sound[j as usize..].iter().flatten().map(|x| f64::from(*x).powi(2)).sum::<f64>()
    };
    let straight = energy(10., None);
    let loss =
        [5., 10., 40.].map(|ms| [j - 1, j, j + 1, j + 168].map(|at| 10. * (straight / energy(ms, Some(at))).log10()));
    println!("kick loss in dB for 5, 10, 40 ms at J-1, J, J+1, J+168: {loss:?}");
    // The last one comes 3.5 ms after the jump, so the kick has already begun without us.
    assert!(loss.iter().all(|ms| ms[..3].iter().all(|db| *db <= 1.5) && ms[3] <= 1.6));
}

/// Rule 28 counts the final beat at the end of the file. Rule 34 treats the end
/// of the loop as its start. The general Cue rule excludes that same beat.
/// Check what the DJ hears if the decoder adds one silent frame after it.
#[test]
fn cue_in_the_last_beat_plays_the_kick_without_a_wait() {
    let end = 4 * CHUNK;
    let start = end - 24_000;
    let beats = [(start - 24_000) as f64, start as f64, end as f64];
    let times = [1, 0].map(|extra| {
        let (mut writer, track) = Track::new(RATE, None);
        writer.push(&tracks::kicks(RATE, end + extra, &[start as f64])).unwrap();
        let mut deck = Engine::new(RATE);
        deck.set_loop_blend(40.);
        press(&mut deck, 0, 0, load(track, &beats));
        press(&mut deck, 0, 0, Press::Quantize(true));
        press(&mut deck, 0, 0, Press::Play);
        press(&mut deck, S + start as u64, 480, Press::LoopIn);
        press(&mut deck, S + 59_536, 480, Press::LoopOut);
        deck.render(&mut vec![SILENCE; S as usize + 64_000]);
        writer.finish();
        press(&mut deck, S + 64_000, 480, Press::Play);
        press(&mut deck, S + 69_000, 480, Press::CueDown);
        press(&mut deck, S + 72_000, 480, Press::CueUp);
        deck.render(&mut vec![SILENCE; 12_000]);
        let s = deck.status();
        assert_eq!(s.looping.unwrap().start, start as u64);
        assert_eq!(s.missing, 0);
        press(&mut deck, s.frame, 0, Press::CueDown);
        let mut preview = vec![SILENCE; 4800];
        deck.render(&mut preview);
        let first = preview.iter().position(|sample| sample[0].abs() > 0.1).unwrap();
        (s.cue, first)
    });
    println!("cue and first loud frame with and without a silent frame at the end: {times:?}");
    assert_eq!(times[0].0, start as u64);
    assert_eq!(times[1], times[0]);
}

/// Rules 30, 33 and 34. On a double-time grid one lap rounds to 11,520
/// frames and two round to 23,041. Pause was heard just before lap 2,
/// while Out was still in flight to a wireless speaker. The remaining
/// 11,520 frames put us at the start again when Play counts from lap 0.
/// Cue must do the same thing whatever block the card asks for.
#[test]
fn cue_after_a_late_pause_is_independent_of_the_card_block() {
    let beats = [24_000.6, 35_521., 47_041.4, 58_561.8];
    let track = Track::from_frames(RATE, &tracks::note(RATE, 96_000, 110., 0.9));
    let wait = 12_000;
    let pause = S + 47_041 + wait;
    let script = Script::new(pause + 4800)
        .press(0, load(track, &beats))
        .press(0, Press::Quantize(true))
        .press(0, Press::Play)
        .press_heard(S + 24_001 + wait, S + 24_001, Press::LoopIn)
        .press_heard(S + 35_521 + wait, S + 35_521, Press::LoopOut)
        .press_heard(pause, pause - wait, Press::Play)
        .press_heard(pause + 160, pause + 160 - wait, Press::CueDown);
    let play = |block| {
        let mut deck = Engine::new(RATE);
        let rec = run(&mut deck, &script, &Blocks::Same(block));
        (deck.status(), rec.sound)
    };
    let (a, small) = play(128);
    let (b, large) = play(256);
    let first = small.iter().zip(large).position(|(x, y)| *x != y);
    println!("128 {a:?}, 256 {b:?}, first different sound {first:?}");
    assert_eq!(first, None);
    assert_eq!(a, b);
}

/// Rule 37 preserves the jump at 66,800 when the real end arrives in its blend.
/// Exit can't undo it after the blend. The new loop uses the last known gap
/// of 22,800, jumps at 89,600 and comes back past the end. Play still finds
/// the corrected place 100 frames before the end (rules 13 and 29).
#[test]
fn the_next_loop_after_the_decoder_shortens_a_loop_during_a_blend() {
    let play = |block| {
        let (mut writer, track) = Track::new(RATE, None);
        writer.push(&tracks::places(0, 65_800)).unwrap();
        let mut deck = Engine::new(RATE);
        deck.set_loop_blend(40.);
        press(&mut deck, 0, 0, load(track, &[20_000., 42_800., 66_800.]));
        press(&mut deck, 0, 0, Press::Quantize(true));
        press(&mut deck, 0, 0, Press::Play);
        for (heard, button) in [
            (42_800, Press::LoopIn),
            (61_500, Press::LoopOut),
            (66_620, Press::LoopExit),
            (67_120, Press::LoopIn),
            (87_000, Press::LoopOut),
            (89_420, Press::LoopExit),
            (89_700, Press::Play),
        ] {
            press(&mut deck, S + heard, 480, button);
        }
        let mut out = vec![SILENCE; S as usize + 93_000];
        let (before, after) = out.split_at_mut(S as usize + 64_900);
        for part in before.chunks_mut(block) {
            deck.render(part);
        }
        writer.finish();
        for part in after.chunks_mut(block) {
            deck.render(part);
        }
        let s = deck.status();
        assert_eq!((s.state, s.position, s.missing), (State::Paused, 65_700., 0));
        assert_eq!(tracks::place(out[S as usize + 66_800]), Some(42_800));
        assert_eq!(tracks::place(out[S as usize + 89_600]), Some(42_800));
        out
    };
    let sound = play(1);
    for block in [127, 256, 4096] {
        assert_eq!(sound.iter().zip(play(block)).position(|(a, b)| *a != b), None);
    }
}
