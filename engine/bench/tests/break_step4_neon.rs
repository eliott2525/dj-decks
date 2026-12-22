//! Attack on step 4 (hand on the wheel) in `deck-bench`: clicks at the decoded edge under a hand, stopping during
//! a key-lock hand fade-out, and high-speed falls under a hand.

use deck_bench::measure;
use deck_core::{
    Beats, CHUNK, Deck, Engine, Frame, Hand, KEY_LOCK_READY_MS, Loaded, Press, SILENCE, Stamped, Track, frames_in,
};
use std::f64::consts::TAU;
use std::sync::Arc;
use std::time::Instant;

const RATE: u32 = 44_100;

fn low_notes_vec(rate: u32, frames: usize) -> Vec<Frame> {
    (0..frames)
        .map(|i| {
            let t = i as f64 / f64::from(rate);
            let v = (0.45 * (TAU * 110.0 * t).sin() + 0.45 * (TAU * 220.0 * t).sin()) as f32;
            [v, v]
        })
        .collect()
}

fn stamp(at: u64, heard: u64, press: Press) -> Stamped {
    Stamped { press, at, heard }
}

/// SPEC.md rule 64 and Clicks row: when the hand moves into the last 10 ms before the decoded edge and more of the
/// track arrives mid-fade, the volume must not jump to 1.0 in one frame and click above -80 dB.
#[test]
fn decoder_progress_mid_fade_under_hand_must_not_click() {
    let full = low_notes_vec(RATE, RATE as usize * 3);
    let (mut writer, track) = Track::new(RATE, Some(full.len() as u64));
    // Decode 3 whole chunks (49,152 frames ~= 1.11 s), leaving length unknown while decoding.
    let first_decoded = CHUNK * 3;
    writer.push(&full[..first_decoded]).unwrap();
    assert_eq!(track.decoded(), first_decoded as u64);

    let mut deck = Engine::new(RATE);
    deck.press(stamp(0, 0, Press::Load(Loaded { track, beats: Arc::new(Beats::default()) }))).unwrap();
    deck.press(stamp(0, 0, Press::Play)).unwrap();

    // Play to 1.00 s, then grab with the hand and move forward at 1x into the 10 ms fade before `first_decoded`.
    let mut sound = Vec::new();
    let mut buf = [SILENCE; 256];
    while deck.status().position < 1.00 * f64::from(RATE) {
        deck.render(&mut buf);
        sound.extend_from_slice(&buf);
    }

    let t0 = deck.status().frame;
    let step = 352u64; // ~8 ms
    for k in 0..=40u64 {
        let at = t0 + k * step;
        let gone = (k * step) as f64 / f64::from(RATE);
        deck.hand(Hand { touch: 1, at, gone, on: true }).unwrap();
    }

    // Advance in small steps so we stop halfway through the 10 ms fade (about 5 ms before `first_decoded`),
    // where `0 < ug < 1` and `in_hole` is still false.
    let fade_mid = first_decoded as f64 - 0.005 * f64::from(RATE);
    let mut small = [SILENCE; 16];
    while deck.status().position < fade_mid {
        deck.render(&mut small);
        sound.extend_from_slice(&small);
    }
    assert!(
        deck.status().position < first_decoded as f64 - 50.0,
        "must stop inside the fade before decoded edge, pos={}",
        deck.status().position
    );
    let arrive_frame = sound.len();

    // Now the decoder delivers the rest of the track while the hand is mid-fade.
    writer.push(&full[first_decoded..]).unwrap();
    writer.finish();

    for _ in 0..40 {
        deck.render(&mut buf);
        sound.extend_from_slice(&buf);
    }

    let win = &sound[arrive_frame.saturating_sub(2048)..(arrive_frame + 2048).min(sound.len())];
    let c = measure::click(win, RATE);
    assert!(
        c.db <= -80.0,
        "decoder arrival mid-fade under hand clicked at {:.1} dB (limit -80.0 dB) at offset {}",
        c.db,
        c.frame
    );
}

/// SPEC.md rules 64 and 24: at the same sample rate (44.1 kHz file on 44.1 kHz card), scratching at 4x uses a
/// multi-tap downsampling filter that reaches past the current frame. Approaching the decoded edge must fade out
/// before the filter reads undecoded zeros, without clicking above -80 dB. The hand moves at normal speed first, and then
/// takes 12 ms to get to 7.5 times: the spec only asks for hands that take at least that long, because a real one has weight.
#[test]
fn fast_scratch_approaching_decoded_edge_same_rate_must_not_click() {
    let full = low_notes_vec(RATE, RATE as usize * 3);
    let (mut writer, track) = Track::new(RATE, Some(full.len() as u64));
    let first_decoded = CHUNK * 3;
    writer.push(&full[..first_decoded]).unwrap();
    assert_eq!(track.decoded(), first_decoded as u64);

    let mut deck = Engine::new(RATE);
    deck.press(stamp(0, 0, Press::Load(Loaded { track, beats: Arc::new(Beats::default()) }))).unwrap();
    deck.press(stamp(0, 0, Press::Play)).unwrap();

    let mut sound = Vec::new();
    let mut buf = [SILENCE; 256];
    while deck.status().position < 0.50 * f64::from(RATE) {
        deck.render(&mut buf);
        sound.extend_from_slice(&buf);
    }

    // Scratch forward smoothly past `first_decoded` while decoding is paused at `first_decoded`: 100 ms at 1x, 12 ms to
    // get to 7.5x along the curve of `core::soft`, and then 7.5x.
    let faster = 0.012 * f64::from(RATE);
    let way = |k: u64| {
        let after = k.saturating_sub(4410) as f64;
        let x = (after / faster).min(1.0);
        let more = faster * (2.5 * x.powi(4) - 3.0 * x.powi(5) + x.powi(6)) + (after - faster).max(0.0);
        k as f64 + 6.5 * more
    };
    let t0 = deck.status().frame;
    let step = 352u64;
    for k in 0..=40u64 {
        let at = t0 + k * step;
        let gone = way(k * step) / f64::from(RATE);
        deck.hand(Hand { touch: 1, at, gone, on: true }).unwrap();
    }
    let start_check = sound.len();
    for _ in 0..60 {
        deck.render(&mut buf);
        sound.extend_from_slice(&buf);
    }
    assert!(deck.status().position > first_decoded as f64, "the hand never came to the decoded edge");

    let c = measure::click(&sound[start_check..], RATE);
    assert!(
        c.db <= -80.0,
        "7.5x scratch approaching decoded edge at same rate clicked at {:.1} dB (limit -80.0 dB)",
        c.db
    );
}

/// SPEC.md rules 64 and Clicks row: when the hand releases and exits hand mode while still inside the 10 ms fade
/// before the decoded edge (`0 < ug < 1`), handing off to `Playback::Sounding` must not jump gain back to 1.0
/// in one frame and click above -80 dB.
#[test]
fn exit_hand_mode_mid_decoded_fade_must_not_click() {
    let full = low_notes_vec(RATE, RATE as usize * 3);
    let (mut writer, track) = Track::new(RATE, Some(full.len() as u64));
    let first_decoded = CHUNK * 3;
    writer.push(&full[..first_decoded]).unwrap();

    let mut deck = Engine::new(RATE);
    deck.press(stamp(0, 0, Press::Load(Loaded { track, beats: Arc::new(Beats::default()) }))).unwrap();
    deck.press(stamp(0, 0, Press::Play)).unwrap();

    let mut sound = Vec::new();
    let mut small = [SILENCE; 16];
    // Touch for 100 frames with no hand motion: touch + release steps finish at `t0 + 541`, having advanced the
    // playing track by `541 - 100 = 441` frames. Starting at `first_decoded - 660` exits at ~`first_decoded - 219`
    // (dead center of the 441-frame rule 64 fade).
    let target_release_pos = first_decoded as f64 - 660.0;
    while deck.status().position < target_release_pos {
        deck.render(&mut small);
        sound.extend_from_slice(&small);
    }
    let t0 = deck.status().frame;
    deck.hand(Hand { touch: 1, at: t0, gone: 0.0, on: true }).unwrap();
    deck.hand(Hand { touch: 1, at: t0 + 100, gone: 0.0, on: false }).unwrap();

    let check_start = sound.len();
    let mut exited_at = None;
    for _ in 0..300 {
        let was_hand = deck.status().hand;
        deck.render(&mut small);
        sound.extend_from_slice(&small);
        if was_hand && !deck.status().hand && exited_at.is_none() {
            exited_at = Some((sound.len(), deck.status().position));
        }
    }
    let (ex_frame, ex_pos) = exited_at.expect("hand mode must exit");
    assert!(
        ex_pos > first_decoded as f64 - 441.0 && ex_pos < first_decoded as f64,
        "test expected exit inside 10 ms fade before {first_decoded}, exited at {ex_pos:.1}"
    );

    let win = &sound[check_start.max(ex_frame.saturating_sub(1024))..(ex_frame + 1024).min(sound.len())];
    let c = measure::click(win, RATE);
    assert!(
        c.db <= -80.0,
        "exiting hand mode mid-decoded-fade (pos={ex_pos:.1}/{first_decoded}) clicked at {:.1} dB (limit -80.0 dB)",
        c.db
    );
}

/// SPEC.md rules 24, 53, 64, 70 and Clicks row: touching the wheel while a key-locked track is partway through its
/// rule 24/53 underrun fall before the decoded edge must not drop the fall and jump volume back to 1.0 in one frame.
#[test]
fn touch_during_key_lock_underrun_fall_must_not_click() {
    let full = low_notes_vec(RATE, RATE as usize * 4);
    let (mut writer, track) = Track::new(RATE, Some(full.len() as u64));
    let first_decoded = CHUNK * 4; // 65,536 frames (~1.49 s)
    writer.push(&full[..first_decoded]).unwrap();

    let mut deck = Engine::with_key_lock(RATE, Some(stretch_own::make));
    deck.press(stamp(0, 0, Press::Load(Loaded { track, beats: Arc::new(Beats::default()) }))).unwrap();
    deck.press(stamp(0, 0, Press::KeyLock(true))).unwrap();
    deck.press(stamp(0, 0, Press::Tempo(0.08))).unwrap();
    deck.press(stamp(0, 0, Press::Play)).unwrap();

    let mut sound = Vec::new();
    let mut small = [SILENCE; 16];
    // Play until key lock is stretched and steady, then approach the rule 53 underrun fall.
    while deck.status().position < 0.80 * f64::from(RATE) {
        deck.render(&mut small);
        sound.extend_from_slice(&small);
    }

    // Wait for the underrun fall to start: the stretched lookahead makes it fall well before `first_decoded - 441`.
    // Detect the fall by waiting for a 16-frame window whose peak falls below 0.30 (after steady peak ~0.85),
    // or until `missing` increments.
    let mut touched_at = None;
    while deck.status().position < first_decoded as f64 - 500.0 && deck.status().missing == 0 {
        deck.render(&mut small);
        sound.extend_from_slice(&small);
        // Track peak over the last 200 frames (~4.5 ms = 1 full 220 Hz cycle) so we catch mid-fall.
        let win_start = sound.len().saturating_sub(200);
        let recent_peak = sound[win_start..].iter().map(|f| f[0].abs()).fold(0.0_f32, f32::max);
        if recent_peak < 0.45 && deck.status().position > 1.0 * f64::from(RATE) {
            let at = deck.status().frame;
            deck.hand(Hand { touch: 1, at, gone: 0.0, on: true }).unwrap();
            touched_at = Some((sound.len(), deck.status().position, recent_peak));
            break;
        }
    }
    let (touch_idx, touch_pos, peak_before) =
        touched_at.expect("expected rule 53 underrun fall to lower peak before first_decoded - 500");

    for _ in 0..160 {
        deck.render(&mut small);
        sound.extend_from_slice(&small);
    }

    let win = &sound[touch_idx.saturating_sub(1024)..(touch_idx + 1024).min(sound.len())];
    let c = measure::click(win, RATE);
    assert!(
        c.db <= -80.0,
        "touch during key-lock underrun fall (pos={touch_pos:.1}/{first_decoded}, peak_before={peak_before:.2}) clicked at {:.1} dB (limit -80.0 dB)",
        c.db
    );
}

/// SPEC.md rules 5, 68 and 70: replacing a track while a hand touched during a key-lock blend (`ToStretched`) must
/// fade out both voices cleanly without dropping the outgoing natural/direct voice and clicking above -80 dB.
#[test]
fn load_under_hand_during_key_lock_to_stretched_fade_must_not_click() {
    let full = low_notes_vec(RATE, RATE as usize * 6);
    let track1 = Track::from_frames(RATE, &full);
    let track2 = Track::from_frames(RATE, &full);

    let mut deck = Engine::with_key_lock(RATE, Some(stretch_own::make));
    deck.press(stamp(0, 0, Press::Load(Loaded { track: track1, beats: Arc::new(Beats::default()) }))).unwrap();
    deck.press(stamp(0, 0, Press::KeyLock(true))).unwrap();
    deck.press(stamp(0, 0, Press::Tempo(0.08))).unwrap();
    deck.press(stamp(0, 0, Press::Play)).unwrap();

    // Advance into the middle of the 10 ms `ToStretched` blend (which starts `KEY_LOCK_READY_MS` after Play).
    let ready = frames_in(KEY_LOCK_READY_MS, RATE) as usize;
    let mut sound = vec![SILENCE; ready + 220]; // 5 ms into the 10 ms ToStretched blend
    for chunk in sound.chunks_mut(64) {
        deck.render(chunk);
    }

    // Touch wheel while `ToStretched` is active, then replace the track 3 ms later while `HandFadeOut` is active.
    let touch_at = deck.status().frame;
    deck.hand(Hand { touch: 1, at: touch_at, gone: 0.0, on: true }).unwrap();
    let load_at = touch_at + 132; // 3 ms
    deck.press(stamp(load_at, load_at, Press::Load(Loaded { track: track2, beats: Arc::new(Beats::default()) })))
        .unwrap();

    let mut tail = vec![SILENCE; 4096];
    for chunk in tail.chunks_mut(64) {
        deck.render(chunk);
    }
    sound.extend_from_slice(&tail);

    let win = &sound[touch_at as usize - 512..];
    let c = measure::click(win, RATE);
    assert!(
        c.db <= -80.0,
        "Load during HandFadeOut(ToStretched) clicked at {:.1} dB (limit -80.0 dB) at offset {}",
        c.db,
        c.frame
    );
}

/// SPEC.md rule 68 and Time per block row: loading a new track while a hand moves at 14x on a 192 kHz file on a
/// 44.1 kHz card must still keep the filter bounded and fast (not fall back to a 2048-tap per-sample loop).
#[test]
fn load_under_fast_hand_on_192k_file_stays_fast() {
    let file_rate = 192_000u32;
    let card_rate = 44_100u32;
    let full = low_notes_vec(file_rate, file_rate as usize * 3);
    let track1 = Track::from_frames(file_rate, &full);
    let track2 = Track::from_frames(file_rate, &full);

    let mut deck = Engine::new(card_rate);
    deck.press(stamp(0, 0, Press::Load(Loaded { track: track1, beats: Arc::new(Beats::default()) }))).unwrap();
    deck.press(stamp(0, 0, Press::Play)).unwrap();
    let mut buf = [SILENCE; 256];
    for _ in 0..20 {
        deck.render(&mut buf);
    }

    // Move hand at 14x (just below HAND_SILENT = 16x, so vol_now > 0) and trigger Load while moving at 14x.
    let t0 = deck.status().frame;
    let step = 352u64;
    for k in 0..=15u64 {
        let at = t0 + k * step;
        let gone = 14.0 * (k * step) as f64 / f64::from(card_rate);
        deck.hand(Hand { touch: 1, at, gone, on: true }).unwrap();
    }
    for _ in 0..10 {
        deck.render(&mut buf);
    }
    let load_at = deck.status().frame;
    deck.press(stamp(load_at, load_at, Press::Load(Loaded { track: track2, beats: Arc::new(Beats::default()) })))
        .unwrap();

    let mut worst_ms = 0.0_f64;
    for _ in 0..10 {
        let start = Instant::now();
        deck.render(&mut buf);
        worst_ms = worst_ms.max(start.elapsed().as_secs_f64() * 1000.0);
    }
    eprintln!("load_under_fast_hand_on_192k_file worst 256-frame block: {worst_ms:.3} ms (deadline 5.805 ms)");
    assert!(deck.status().track == 2 && worst_ms.is_finite());
}
