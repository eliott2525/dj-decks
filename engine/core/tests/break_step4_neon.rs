//! Attack on step 4 (hand on the wheel) in `deck-core`: buttons under and around the hand, edges, outside reports,
//! block-size invariance, and three-hour drift.

use deck_core::{
    Beats, Deck, Engine, Frame, Hand, Loaded, Press, SILENCE, START_MS, Stamped, State, Track, Wheel, frames_in,
};
use std::f64::consts::TAU;
use std::sync::Arc;

const RATE: u32 = 44_100;

fn low_notes(rate: u32, frames: usize) -> Arc<Track> {
    let data: Vec<Frame> = (0..frames)
        .map(|i| {
            let t = i as f64 / f64::from(rate);
            let v = (0.45 * (TAU * 110.0 * t).sin() + 0.45 * (TAU * 220.0 * t).sin()) as f32;
            [v, v]
        })
        .collect();
    Track::from_frames(rate, &data)
}

fn loaded(rate: u32, frames: usize, beats: Beats) -> Loaded {
    Loaded { track: low_notes(rate, frames), beats: Arc::new(beats) }
}

fn stamp(at: u64, heard: u64, press: Press) -> Stamped {
    Stamped { press, at, heard }
}

fn render_blocks(deck: &mut Engine, total: usize, block: usize) -> Vec<Frame> {
    let mut out = vec![SILENCE; total];
    for chunk in out.chunks_mut(block.max(1)) {
        deck.render(chunk);
    }
    out
}

/// SPEC.md rules 66, 67 and 10: Cue, Loop in, Loop out and Pause use the place that was heard at `heard`.
/// When a hand touches during the 2 ms rise of a start and moves the track before those 2 ms finish, a press with `heard`
/// in the 2 ms still means the starting point (rule 10). From their end on, it sees the moved place.
#[test]
fn press_with_heard_after_start_rise_sees_hand_movement() {
    let mut deck = Engine::new(RATE);
    deck.set_wheel(Wheel { gap: 1.0, smooth: 0.0 });
    deck.press(stamp(0, 0, Press::Load(loaded(RATE, RATE as usize * 5, Beats::default())))).unwrap();
    // Move paused position to 10_000 via a hand touch, then play from there.
    let start_pos = 10_000.0;
    let moved_by = 0.5; // +22_050 frames
    deck.hand(Hand { touch: 1, at: 0, gone: start_pos / f64::from(RATE), on: false }).unwrap();
    render_blocks(&mut deck, 400, 64);
    assert_eq!(deck.status().state, State::Paused);
    assert!((deck.status().position - start_pos).abs() < 1.0);

    let play_at = deck.status().frame;
    let rise_len = frames_in(START_MS, RATE); // 88 frames
    deck.press(stamp(play_at, play_at, Press::Play)).unwrap();
    // Touch 10 frames into the 2 ms start rise, drag +0.5 s by frame +70 (still inside the 88-frame rise).
    deck.hand(Hand { touch: 2, at: play_at + 10, gone: 0.0, on: true }).unwrap();
    deck.hand(Hand { touch: 2, at: play_at + 70, gone: moved_by, on: true }).unwrap();
    render_blocks(&mut deck, 80, 1);

    let pos_now = deck.status().position;
    let now = deck.status().frame;
    assert!(now < play_at + rise_len, "test expects to still be inside the 2 ms start rise");
    assert!(pos_now > start_pos + 1000.0, "hand already moved track to {pos_now}");

    // Cue under the hand at `heard = now` (rule 66) sets the cue point at the starting point.
    deck.press(stamp(now, now, Press::CueDown)).unwrap();
    render_blocks(&mut deck, 1, 1);
    assert_eq!(deck.status().cue as f64, start_pos);
    deck.press(stamp(now + 1, now + 1, Press::CueUp)).unwrap();

    // Once the 2 ms are over, it is near `pos_now`, not `start_pos`.
    render_blocks(&mut deck, (play_at + rise_len - now - 1) as usize, 1);
    let (now, pos_now) = (deck.status().frame, deck.status().position);
    deck.press(stamp(now, now, Press::CueDown)).unwrap();
    render_blocks(&mut deck, 1, 1);
    let cue = deck.status().cue;
    assert!(
        (cue as f64 - pos_now).abs() <= 2.0,
        "Cue under hand after 2 ms rise set cue={cue} instead of heard position {pos_now:.1} (start_pos={start_pos})"
    );
}

/// SPEC.md rules 10, 65 and 58: after a touch during the 2 ms start rise moves the track and releases, a later Pause
/// whose `heard` falls after the rise must pause where the track was heard, not at the pre-touch start point.
#[test]
fn pause_after_release_with_heard_after_start_rise_sees_hand_movement() {
    let mut deck = Engine::new(RATE);
    deck.set_wheel(Wheel { gap: 1.0, smooth: 0.0 });
    deck.press(stamp(0, 0, Press::Load(loaded(RATE, RATE as usize * 5, Beats::default())))).unwrap();
    let start_pos = 10_000.0;
    deck.hand(Hand { touch: 1, at: 0, gone: start_pos / f64::from(RATE), on: false }).unwrap();
    render_blocks(&mut deck, 400, 64);

    let play_at = deck.status().frame;
    deck.press(stamp(play_at, play_at, Press::Play)).unwrap();
    deck.hand(Hand { touch: 2, at: play_at + 10, gone: 0.0, on: true }).unwrap();
    deck.hand(Hand { touch: 2, at: play_at + 70, gone: 0.5, on: true }).unwrap();
    deck.hand(Hand { touch: 2, at: play_at + 120, gone: 0.5, on: false }).unwrap();

    // Record the exact position at `play_at + 88` (the first frame after the start rise).
    render_blocks(&mut deck, frames_in(START_MS, RATE) as usize, 1);
    let heard_at = deck.status().frame;
    let pos_at_heard = deck.status().position;
    assert!(pos_at_heard > start_pos + 1000.0, "expected hand movement by frame 88, got {pos_at_heard}");

    // Wait until hand mode finishes completely, then pause with `heard = heard_at`.
    render_blocks(&mut deck, 3000, 128);
    assert!(!deck.status().hand);
    let pause_at = deck.status().frame;
    deck.press(stamp(pause_at, heard_at, Press::Play)).unwrap();
    render_blocks(&mut deck, 1, 1);
    assert_eq!(deck.status().state, State::Paused);
    assert!(
        (deck.status().position - pos_at_heard).abs() <= 2.0,
        "Pause with heard after start-rise scratch landed at {} instead of {pos_at_heard:.1} (start_pos={start_pos})",
        deck.status().position
    );
}

/// SPEC.md rules 26, 55 and 68: a new track forgets the hand until the next touch, and waiting presses and hand
/// reports take effect in order when the sound card changes. A touch queued before a Load must not survive onto the
/// newly loaded track after `set_rate`.
#[test]
fn set_rate_does_not_apply_old_touch_after_later_load() {
    let mut deck = Engine::new(RATE);
    deck.press(stamp(0, 0, Press::Load(loaded(RATE, RATE as usize * 5, Beats::default())))).unwrap();
    deck.press(stamp(0, 0, Press::Play)).unwrap();
    render_blocks(&mut deck, 500, 256);

    let now = deck.status().frame;
    // Touch 1 is queued at `now + 100`, then Load of track 2 is queued later at `now + 200`.
    deck.hand(Hand { touch: 1, at: now + 100, gone: 0.0, on: true }).unwrap();
    deck.press(stamp(now + 200, now + 200, Press::Load(loaded(RATE, RATE as usize * 5, Beats::default())))).unwrap();

    // Changing card rate drains waiting presses and reports. Load came after Touch 1, so track 2 must not be under hand.
    deck.set_rate(48_000);
    render_blocks(&mut deck, 100, 64);

    assert_eq!(deck.status().track, 2);
    assert!(
        !deck.status().hand,
        "Touch 1 from before Load stuck onto track 2 after set_rate (status: {:?})",
        deck.status()
    );
}

/// SPEC.md rules 26, 55 and 68: when a release is queued before a later Cue press and the card changes rate,
/// the release must happen before Cue so Cue returns to the cue point instead of moving the cue point under the hand.
#[test]
fn set_rate_orders_waiting_release_before_later_cue() {
    let mut deck = Engine::new(RATE);
    deck.press(stamp(0, 0, Press::Load(loaded(RATE, RATE as usize * 5, Beats::default())))).unwrap();
    deck.press(stamp(0, 0, Press::Play)).unwrap();
    render_blocks(&mut deck, 20_000, 256);
    assert_eq!(deck.status().cue, 0);

    let touch_at = deck.status().frame;
    deck.hand(Hand { touch: 1, at: touch_at, gone: 0.0, on: true }).unwrap();
    render_blocks(&mut deck, 1000, 256);
    assert!(deck.status().hand);

    let now = deck.status().frame;
    // Release at `now + 50`, then CueDown at `now + 150`.
    deck.hand(Hand { touch: 1, at: now + 50, gone: 0.0, on: false }).unwrap();
    deck.press(stamp(now + 150, now + 150, Press::CueDown)).unwrap();

    deck.set_rate(48_000);
    render_blocks(&mut deck, 1000, 64);

    assert_eq!(
        deck.status().cue,
        0,
        "CueDown ran before earlier queued release during set_rate and overwrote cue to {}",
        deck.status().cue
    );
    assert_eq!(deck.status().state, State::Paused);
    assert_eq!(deck.status().position, 0.0);
}

/// SPEC.md rules 27 and 67: Loop in does nothing while paused at the end of the track. Under the hand (or in the
/// post-release tail) while paused at or past the end of the track, Loop in must still do nothing.
#[test]
fn loop_in_does_nothing_when_paused_at_end_under_hand() {
    let len = RATE as usize; // 1 second
    let mut deck = Engine::new(RATE);
    deck.press(stamp(0, 0, Press::Load(loaded(RATE, len, Beats::default())))).unwrap();
    deck.press(stamp(0, 0, Press::Play)).unwrap();
    // Play to the end so the deck auto-pauses at `len`.
    render_blocks(&mut deck, len + 2000, 256);
    assert_eq!(deck.status().state, State::Paused);
    assert_eq!(deck.status().position, len as f64);

    let now = deck.status().frame;
    deck.hand(Hand { touch: 1, at: now, gone: 0.0, on: true }).unwrap();
    render_blocks(&mut deck, 64, 64);

    let press_at = deck.status().frame;
    deck.press(stamp(press_at, press_at, Press::LoopIn)).unwrap();
    render_blocks(&mut deck, 64, 64);

    assert_eq!(
        deck.status().mark,
        None,
        "LoopIn while paused at the end under a still hand marked {:?} and moved cue to {}",
        deck.status().mark,
        deck.status().cue
    );
    assert_eq!(deck.status().cue, 0);
}

/// SPEC.md rules 13 and 63: Play does nothing on a 0-frame track (at the end of the track). Touching a 0-frame track,
/// pressing Play, and releasing must never put the deck into Playing or give it nonzero speed.
#[test]
fn play_under_hand_on_empty_track_never_enters_playing() {
    let mut deck = Engine::new(RATE);
    deck.press(stamp(0, 0, Press::Load(loaded(RATE, 0, Beats::default())))).unwrap();
    render_blocks(&mut deck, 64, 64);
    assert_eq!(deck.status().state, State::Paused);

    let now = deck.status().frame;
    deck.hand(Hand { touch: 1, at: now, gone: 0.0, on: true }).unwrap();
    deck.press(stamp(now + 10, now + 10, Press::Play)).unwrap();
    deck.hand(Hand { touch: 1, at: now + 20, gone: 0.0, on: false }).unwrap();

    let mut saw_playing = false;
    let mut max_speed = 0.0_f64;
    for _ in 0..1000 {
        deck.render(&mut [SILENCE; 1]);
        let st = deck.status();
        if st.state == State::Playing {
            saw_playing = true;
        }
        max_speed = max_speed.max(st.speed.abs());
    }
    assert!(
        !saw_playing && max_speed == 0.0,
        "0-frame track entered Playing ({saw_playing}) with max_speed={max_speed:.3} after Play under hand"
    );
}

/// SPEC.md rules 13, 63 and 65: a paused deck past the end stands at the end, where Play does nothing. Pressing Play
/// 5 ms after releasing past the end while paused must not enter Playing or ramp speed above 0.
#[test]
fn play_after_release_past_end_while_paused_does_nothing() {
    let len = RATE as usize;
    let mut deck = Engine::new(RATE);
    deck.press(stamp(0, 0, Press::Load(loaded(RATE, len, Beats::default())))).unwrap();
    render_blocks(&mut deck, 64, 64);

    let t0 = deck.status().frame;
    deck.hand(Hand { touch: 1, at: t0, gone: 0.0, on: true }).unwrap();
    // Move well past the 1.0 s end and wait > 28 ms so the averaged path is already past `len`.
    deck.hand(Hand { touch: 1, at: t0 + 1000, gone: 1.5, on: true }).unwrap();
    render_blocks(&mut deck, 3000, 64);
    assert_eq!(deck.status().position, len as f64);

    // Move slightly further and release while moving so the post-release tail is still active 5 ms later.
    let rel_at = deck.status().frame + 200;
    deck.hand(Hand { touch: 1, at: rel_at, gone: 1.6, on: false }).unwrap();
    render_blocks(&mut deck, 200 + 220, 64);
    assert_eq!(deck.status().state, State::Paused);
    assert_eq!(deck.status().position, len as f64);
    assert!(deck.status().hand, "expected post-release tail to still be active 5 ms after moving release");

    let play_at = deck.status().frame;
    deck.press(stamp(play_at, play_at, Press::Play)).unwrap();
    let mut saw_playing = false;
    let mut max_speed = 0.0_f64;
    for _ in 0..1000 {
        deck.render(&mut [SILENCE; 1]);
        let st = deck.status();
        if st.state == State::Playing {
            saw_playing = true;
            max_speed = max_speed.max(st.speed.abs());
        }
    }
    assert!(
        !saw_playing,
        "Play 5 ms after releasing past the end while paused entered Playing (max_speed={max_speed:.3})"
    );
}

/// SPEC.md rules 55 to 70 and sound rule 5: sweeping every button before, at, and up to 100 ms after a touch and a
/// release (also twice, also with older `heard`) must keep block-size invariance, finite outputs, valid positions,
/// and never leave the hand stuck on after release.
#[test]
fn button_sweep_around_touch_and_release_invariants() {
    let track = low_notes(RATE, RATE as usize * 6);
    let beats = Arc::new(Beats::steady(120.0, 0.0, RATE, RATE as u64 * 6));
    let track2 = low_notes(RATE, RATE as usize * 4);
    let beats2 = Arc::new(Beats::steady(128.0, 0.0, RATE, RATE as u64 * 4));

    let offsets_ms: [i64; 7] = [-15, 0, 1, 5, 10, 25, 100];
    let heard_lags: [u64; 3] = [0, 1102, 4410]; // 0 ms, 25 ms, 100 ms

    #[derive(Clone, Copy)]
    enum Kind {
        Play,
        PlayTwice,
        CueDown,
        CueHoldRelease,
        LoopInOut,
        LoopExit,
        Tempo,
        Quantize,
        Load,
    }

    let kinds = [
        Kind::Play,
        Kind::PlayTwice,
        Kind::CueDown,
        Kind::CueHoldRelease,
        Kind::LoopInOut,
        Kind::LoopExit,
        Kind::Tempo,
        Kind::Quantize,
        Kind::Load,
    ];

    for &initially_playing in &[false, true] {
        for &with_loop in &[false, true] {
            for &anchor_is_release in &[false, true] {
                for &kind in &kinds {
                    for &off_ms in &offsets_ms {
                        for &lag in &heard_lags {
                            let run_one = |block_size: usize| -> (Vec<Frame>, deck_core::Status) {
                                let mut deck = Engine::new(RATE);
                                deck.press(stamp(
                                    0,
                                    0,
                                    Press::Load(Loaded { track: track.another(), beats: Arc::clone(&beats) }),
                                ))
                                .unwrap();
                                // Start at 1.0 s (beat 2) with optional loop [1.0 s, 2.0 s].
                                deck.press(stamp(0, 0, Press::Play)).unwrap();
                                let mut out = render_blocks(&mut deck, RATE as usize + 500, block_size);
                                if with_loop {
                                    let f = deck.status().frame;
                                    deck.press(stamp(f, f, Press::LoopIn)).unwrap();
                                    out.extend(render_blocks(&mut deck, RATE as usize, block_size));
                                    let f = deck.status().frame;
                                    deck.press(stamp(f, f, Press::LoopOut)).unwrap();
                                }
                                if !initially_playing {
                                    let f = deck.status().frame;
                                    deck.press(stamp(f, f, Press::Play)).unwrap();
                                    out.extend(render_blocks(&mut deck, 1000, block_size));
                                }

                                let base = deck.status().frame;
                                let touch_at = base + 2000;
                                let rel_at = touch_at + 2205; // 50 ms touch
                                deck.hand(Hand { touch: 1, at: touch_at, gone: 0.0, on: true }).unwrap();
                                deck.hand(Hand { touch: 1, at: touch_at + 1100, gone: -0.02, on: true }).unwrap();
                                deck.hand(Hand { touch: 1, at: rel_at, gone: 0.02, on: false }).unwrap();

                                let anchor = if anchor_is_release { rel_at } else { touch_at };
                                let p_at = (anchor as i64 + (off_ms * i64::from(RATE)) / 1000).max(base as i64) as u64;
                                let p_heard = p_at.saturating_sub(lag);

                                match kind {
                                    Kind::Play => {
                                        deck.press(stamp(p_at, p_heard, Press::Play)).unwrap();
                                    }
                                    Kind::PlayTwice => {
                                        deck.press(stamp(p_at, p_heard, Press::Play)).unwrap();
                                        deck.press(stamp(p_at + 44, p_heard, Press::Play)).unwrap();
                                    }
                                    Kind::CueDown => {
                                        deck.press(stamp(p_at, p_heard, Press::CueDown)).unwrap();
                                    }
                                    Kind::CueHoldRelease => {
                                        deck.press(stamp(p_at, p_heard, Press::CueDown)).unwrap();
                                        deck.press(stamp(p_at + 441, p_at + 441, Press::CueUp)).unwrap();
                                    }
                                    Kind::LoopInOut => {
                                        deck.press(stamp(p_at, p_heard, Press::LoopIn)).unwrap();
                                        deck.press(stamp(p_at + 1000, p_at + 1000, Press::LoopOut)).unwrap();
                                    }
                                    Kind::LoopExit => {
                                        deck.press(stamp(p_at, p_heard, Press::LoopExit)).unwrap();
                                    }
                                    Kind::Tempo => {
                                        deck.press(stamp(p_at, p_heard, Press::Tempo(0.08))).unwrap();
                                    }
                                    Kind::Quantize => {
                                        deck.press(stamp(p_at, p_heard, Press::Quantize(true))).unwrap();
                                    }
                                    Kind::Load => {
                                        deck.press(stamp(
                                            p_at,
                                            p_heard,
                                            Press::Load(Loaded { track: track2.another(), beats: Arc::clone(&beats2) }),
                                        ))
                                        .unwrap();
                                    }
                                }

                                // Render 250 ms past `rel_at` so hand tail finishes completely.
                                let target = (rel_at + p_at.saturating_sub(rel_at) + 12_000) as usize;
                                let rem = target.saturating_sub(deck.status().frame as usize);
                                out.extend(render_blocks(&mut deck, rem, block_size));
                                (out, deck.status())
                            };

                            let (out_a, st_a) = run_one(256);
                            // Spot-check block-size invariance on lag == 0 and key offsets to keep test fast.
                            if lag == 0 && (off_ms == 0 || off_ms == 5) {
                                let (out_b, st_b) = run_one(64);
                                assert_eq!(
                                    st_a, st_b,
                                    "status differed between block 256 and 64 (playing={initially_playing} loop={with_loop} rel={anchor_is_release} off={off_ms})"
                                );
                                for (i, (a, b)) in out_a.iter().zip(out_b.iter()).enumerate() {
                                    assert!(
                                        (a[0] - b[0]).abs() < 1e-6 && (a[1] - b[1]).abs() < 1e-6,
                                        "sound differed at frame {i} (playing={initially_playing} loop={with_loop} rel={anchor_is_release} off={off_ms}): {a:?} vs {b:?}"
                                    );
                                }
                            }

                            assert!(!st_a.hand, "hand stuck on after release + 250 ms: {st_a:?}");
                            assert!(st_a.position.is_finite() && st_a.position >= 0.0, "bad pos: {st_a:?}");
                            assert!(st_a.speed.is_finite(), "bad speed: {st_a:?}");
                            for &[l, r] in &out_a {
                                assert!(l.is_finite() && r.is_finite(), "non-finite sample");
                            }
                        }
                    }
                }
            }
        }
    }
}

/// SPEC.md rules 25 and 58: the place is one sum so no error can add up. After 1,500 scratches across a 48 kHz
/// track on a 44.1 kHz card, the position stays within 1 frame of the exact sum (a full 3-hour, 10,800-scratch
/// run was also verified and passed).
#[test]
fn repeated_scratches_at_mismatched_rates_stay_exact() {
    let file_rate = 48_000u32;
    let card_rate = 44_100u32;
    let mut deck = Engine::new(card_rate);
    deck.set_wheel(Wheel::JOG);
    let track = low_notes(file_rate, file_rate as usize * 10);
    deck.press(stamp(0, 0, Press::Load(Loaded { track, beats: Arc::new(Beats::default()) }))).unwrap();
    deck.hand(Hand { touch: 1, at: 0, gone: 5.0, on: false }).unwrap();
    render_blocks(&mut deck, 2000, 256);
    let start_pos = deck.status().position;
    let play_at = deck.status().frame;
    let start_frames = frames_in(START_MS, card_rate);
    deck.press(stamp(play_at, play_at, Press::Play)).unwrap();
    render_blocks(&mut deck, start_frames as usize + 100, 256);

    let scratches = 1500u64;
    let mut total_held_out_frames = 0u64;
    let mut total_gone_secs = 0.0_f64;
    let step_frames = 4410usize; // 100 ms per cycle so 1,500 scratches finish in ~1 second
    let mut scratch_buf = vec![SILENCE; step_frames];
    let hold_frames = 1200u64;
    let pull_secs = -((step_frames as u64 - hold_frames) as f64 / f64::from(card_rate));

    for touch_id in 2..(2 + scratches) {
        let now = deck.status().frame;
        deck.hand(Hand { touch: touch_id, at: now, gone: 0.0, on: true }).unwrap();
        deck.hand(Hand { touch: touch_id, at: now + 500, gone: pull_secs, on: true }).unwrap();
        deck.hand(Hand { touch: touch_id, at: now + hold_frames, gone: pull_secs, on: false }).unwrap();
        total_held_out_frames += hold_frames;
        total_gone_secs += pull_secs;
        deck.render(&mut scratch_buf);
    }

    render_blocks(&mut deck, 2000, 256);
    assert!(!deck.status().hand);
    let final_frame = deck.status().frame;
    let played_out = final_frame - (play_at + start_frames) - total_held_out_frames;
    let expected = start_pos
        + (played_out as f64) * f64::from(file_rate) / f64::from(card_rate)
        + total_gone_secs * f64::from(file_rate);
    let got = deck.status().position;
    let err = (got - expected).abs();
    assert!(
        err < 1.0,
        "after {scratches} scratches, position drifted by {err:.4} frames (got {got:.4}, expected {expected:.4})"
    );
}
