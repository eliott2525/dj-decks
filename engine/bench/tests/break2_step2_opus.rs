//! The second attack on step 2 (loops), with what a DJ does: loops against a second deck that plays the same track
//! straight on, and an Exit with a new loop right after it.

use deck_bench::{measure, tracks};
use deck_core::{Beats, Deck, Engine, Frame, Loaded, Press, SILENCE, Stamped, Track};
use std::sync::Arc;

const R: u32 = 48_000;
/// 2 ms at that rate: track frame `p` of a track started at output frame 0 sounds at output frame `p + 96`.
const S: u64 = 96;
/// Half a second, one beat at 120 beats a minute.
const BEAT: u64 = 24_000;
/// The length of the track.
const FRAMES: u64 = 24 * BEAT;

/// Plays the presses on a track of kicks at 120 beats a minute. Each press is the moment it was heard, in output frames,
/// and it takes effect 16 ms later, as in the window with blocks of 5 ms and a card that needs 10 ms.
fn play(track: &Arc<Track>, first_beat: f64, frames: u64, presses: &[(u64, Press)]) -> (Vec<Frame>, Engine) {
    let beats = Arc::new(Beats::steady(120.0, first_beat, R, FRAMES));
    let mut deck = Engine::new(R);
    let load = Press::Load(Loaded { track: track.clone(), beats });
    for (heard, press) in std::iter::once((0, load)).chain(presses.iter().cloned()) {
        let at = if heard == 0 { 0 } else { heard + 768 };
        deck.press(Stamped { press, at, heard }).unwrap();
    }
    let mut out = vec![SILENCE; frames as usize];
    for block in out.chunks_mut(240) {
        deck.render(block);
    }
    (out, deck)
}

fn kicks(first_beat: f64) -> Arc<Track> {
    let beats = Beats::steady(120.0, first_beat, R, FRAMES);
    Track::from_frames(R, &tracks::kicks(R, FRAMES as usize, beats.places()))
}

/// How far each kick from output frame `from` on is from the nearest kick of a deck that plays straight on, in ms.
fn off_beat(sound: &[Frame], straight: &[Frame], from: usize) -> Vec<f64> {
    let places =
        |sound: &[Frame]| -> Vec<f64> { measure::kicks(&sound[from..], R, 1.0).iter().map(|k| k.at).collect() };
    let other = places(straight);
    let near =
        |at: f64| other.iter().map(|o| (at - o) * 1000.0 / f64::from(R)).min_by(|a, b| a.abs().total_cmp(&b.abs()));
    places(sound).into_iter().filter_map(near).map(|ms| ms.round()).collect()
}

/// A loop with quantize on, and what the kicks do against the other deck from output frame `from` on.
fn stays_on_the_beat(first_beat: f64, from: u64, presses: &[(u64, Press)]) {
    let track = kicks(first_beat);
    let frames = from + 10 * BEAT;
    let (sound, deck) = play(&track, first_beat, frames, presses);
    let (straight, _) = play(&track, first_beat, frames, &[(0, Press::Play)]);
    let beats = deck.status().looping.expect("a loop is on").length / BEAT as f64;
    let off = off_beat(&sound, &straight, from as usize);
    assert!(off.len() > 5, "only {} kicks were found", off.len());
    assert!(off.iter().all(|ms| ms.abs() < 1.0), "a loop of {beats} beats. The kicks are off by {off:?} ms");
}

/// Rule 28: with quantize on, "a loop of half a beat would leave the beat", so a loop must keep the beat. The owner loops
/// the intro: Q and I on the paused deck, Play, and Loop out exactly on a beat. The first beat is 300 ms after the start of
/// the file, more than half a beat. So rule 18 has no beat for Loop in, and the loop begins on frame 0.
#[test]
fn a_quantized_loop_from_the_first_frame_keeps_the_beat() {
    let end = S + 14_400 + 4 * BEAT;
    let hands = [(0, Press::Quantize(true)), (0, Press::LoopIn), (0, Press::Play), (end, Press::LoopOut)];
    stays_on_the_beat(0.3, end + BEAT, &hands);
}

/// The same promise. Loop in comes 40 ms after a beat. Then the owner sees that quantize is off and turns it on, and
/// presses Loop out 4 beats after Loop in. Only the end moves to a beat.
#[test]
fn quantize_turned_on_between_in_and_out_keeps_the_beat() {
    let start = S + 2 * BEAT + 1920;
    let end = start + 4 * BEAT;
    let hands =
        [(0, Press::Play), (start, Press::LoopIn), (start + BEAT, Press::Quantize(true)), (end, Press::LoopOut)];
    stays_on_the_beat(0.0, end + BEAT, &hands);
}

/// Rule 29: after an Exit "the track goes on from what the owner was hearing". A loop of 4 beats ends. The owner presses
/// Exit a few ms before that and Loop in a few ms after, to loop the next 4 beats, and Loop out 4 beats later. The track does
/// go on past the end. So the new loop must be there too, and not begin in the old one.
#[test]
fn exit_and_loop_in_at_the_jump_loop_the_next_beats() {
    let track = kicks(0.0);
    // The loop goes from beat 4 to beat 8, and this is its second jump.
    let jump = S + 12 * BEAT;
    let mut bad = Vec::new();
    for quantize in [true, false] {
        for exit in [-12, -8, -4, 4] {
            for after in [2, 8, 12, 20] {
                let heard = |ms: i64| jump.saturating_add_signed(ms * 48);
                let hands = [
                    (0, Press::Quantize(true)),
                    (0, Press::Play),
                    (S + 4 * BEAT, Press::LoopIn),
                    (S + 8 * BEAT, Press::LoopOut),
                    (S + 9 * BEAT, Press::Quantize(quantize)),
                    (heard(exit), Press::LoopExit),
                    (heard(exit + after), Press::LoopIn),
                    (heard(exit + after) + 4 * BEAT, Press::LoopOut),
                ];
                let (_, deck) = play(&track, 0.0, jump + 5 * BEAT, &hands);
                let beats = deck.status().looping.expect("a loop is on").length / BEAT as f64;
                if (beats - 4.0).abs() > 0.001 {
                    bad.push(format!(
                        "Exit {exit} ms, Loop in {} ms, quantize {quantize}: {beats} beats",
                        exit + after
                    ));
                }
            }
        }
    }
    assert!(bad.is_empty(), "these loops should last 4 beats: {bad:#?}");
}

/// A loop of one beat with quantize on. The owner pauses somewhere in it and presses Cue to set the cue point there. The
/// loop must stay on, wherever that was. In the second half, the nearest beat is the end of the loop, and rule 34 then turns
/// the loop off, though the end and the start of a loop are the same moment.
#[test]
fn cue_on_a_deck_paused_in_a_loop_keeps_the_loop() {
    let track = kicks(0.0);
    let mut lost = Vec::new();
    for percent in [10, 30, 45, 55, 70, 90] {
        let pause = S + 6 * BEAT + BEAT * percent / 100;
        let hands = [
            (0, Press::Quantize(true)),
            (0, Press::Play),
            (S + 4 * BEAT, Press::LoopIn),
            (S + 5 * BEAT, Press::LoopOut),
            (pause, Press::Play),
            (pause + BEAT, Press::CueDown),
            (pause + BEAT + 4800, Press::CueUp),
        ];
        let (_, deck) = play(&track, 0.0, pause + 2 * BEAT, &hands);
        if deck.status().looping.is_none() {
            lost.push(percent);
        }
    }
    assert!(lost.is_empty(), "the loop is gone after a pause at {lost:?} percent of the beat");
}

/// Loop in, Loop out and Exit at any moment, bouncing, and at every length of the blend. With quantize on from the start,
/// and beats that don't fall on whole frames, the deck never leaves the beat of one that plays straight on. The place of a
/// loop and a way back are each rounded, so each of them can cost half a frame.
#[test]
fn hundreds_of_loop_presses_never_leave_the_beat() {
    const GAP: f64 = 22_500.37;
    let track = Track::repeating(R, &vec![[0.5; 2]; deck_core::CHUNK], 2000);
    let beats = Arc::new(Beats::new((0..1400).map(|i| f64::from(i) * GAP)));
    for seed in 1..40_u64 {
        let mut dice = seed;
        let mut below = |end: u64| {
            dice = dice.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (dice >> 33) % end
        };
        let mut deck = Engine::new(R);
        let load = Press::Load(Loaded { track: track.clone(), beats: beats.clone() });
        for press in [load, Press::Quantize(true), Press::Play] {
            deck.press(Stamped { press, at: 0, heard: 0 }).unwrap();
        }
        // From 10 ms to a wireless speaker.
        let wait = [480, 768, 1500, 9600][seed as usize % 4];
        let mut heard = 30_000;
        let mut out = vec![SILENCE; 1 << 16];
        for turn in 1..150 {
            deck.set_loop_blend([5.0, 10.0, 40.0][below(3) as usize]);
            heard += [below(1500), below(30_000), below(90_000)][below(3) as usize];
            let press = [Press::LoopIn, Press::LoopOut, Press::LoopExit][below(3) as usize].clone();
            deck.press(Stamped { press, at: heard + wait, heard }).unwrap();
            // As far as the presses that can still come before the next one.
            while deck.status().frame < heard {
                let frames = (heard - deck.status().frame).min(out.len() as u64) as usize;
                deck.render(&mut out[..frames]);
            }
            let status = deck.status();
            let away = (status.frame as f64 - S as f64 - status.position) / GAP;
            let off = (away - away.round()).abs() * GAP;
            assert!(off < 1.0 + f64::from(turn), "seed {seed}: {off} frames off the beat after {turn} presses");
        }
    }
}
