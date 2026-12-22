use deck_core::{Beats, CHUNK, Deck, Engine, Loaded, Press, SILENCE, Stamped, State, Track};
use std::sync::Arc;

const RATE: u32 = 48_000;
const RISE: u64 = 96;

fn playing(track: Arc<Track>, beats: &[f64]) -> Engine {
    let mut deck = Engine::new(RATE);
    let loaded = Loaded { track, beats: Arc::new(Beats::new(beats.iter().copied())) };
    for press in [Press::Load(loaded), Press::Quantize(true), Press::Play] {
        deck.press(Stamped { at: 0, heard: 0, press }).unwrap();
    }
    deck
}

fn press(deck: &mut Engine, place: u64, press: Press) {
    let heard = RISE + place;
    deck.press(Stamped { at: heard + 480, heard, press }).unwrap();
}

/// While the decoder is stalled, the next lap has more than 50 ms ready
/// at the jump. Rule 24 says to rise there. Decoder progress is identical
/// for both renders, so the block boundary must not decide when sound returns.
#[test]
fn recovery_at_a_jump_in_the_middle_of_a_blend_is_independent_of_blocks() {
    let (mut writer, track) = Track::new(RATE, None);
    writer.push(&vec![[0.5; 2]; CHUNK]).unwrap();
    let run = |block| {
        let mut deck = playing(track.clone(), &[0.0, 18_000.0]);
        press(&mut deck, 0, Press::LoopIn);
        press(&mut deck, 17_420, Press::LoopOut);
        let mut out = vec![SILENCE; 22_000];
        for part in out.chunks_mut(block) {
            deck.render(part);
        }
        let jump = RISE as usize + 18_000;
        let delay = out[jump..].iter().position(|f| *f != SILENCE).unwrap();
        (delay, deck.status().missing)
    };
    let single = run(1);
    let large = run(512);
    assert_eq!(single, large, "(delay after jump, missing) in frames");
}

/// The controls promise at least one beat with quantize on. Rule 28
/// clips the minimum to EOF. A DJ tapping In then Out on the last kick
/// should not get a running loop at twice the tempo.
#[test]
fn quantize_does_not_turn_the_last_half_beat_into_a_loop() {
    let track = Track::from_frames(RATE, &vec![[0.5; 2]; 60_000]);
    let mut deck = playing(track, &[0.0, 24_000.0, 48_000.0]);
    press(&mut deck, 48_000, Press::LoopIn);
    press(&mut deck, 49_000, Press::LoopOut);
    deck.render(&mut vec![SILENCE; 61_000]);
    let on = deck.status().looping;
    assert!(on.is_none_or(|lp| lp.length >= 24_000.0), "120 BPM, got {on:?}");
}

/// The owner pressed Out while still hearing the last 5 ms. The controls
/// say early Out plays on to the chosen end, then loops. Rules 28 and 36
/// should cover the press delay when that end is also the end of the file.
#[test]
fn loop_out_before_the_last_beat_does_not_stop_the_music() {
    let track = Track::from_frames(RATE, &vec![[0.5; 2]; 48_000]);
    let mut deck = playing(track, &[0.0, 24_000.0, 48_000.0]);
    press(&mut deck, 24_000, Press::LoopIn);
    press(&mut deck, 47_760, Press::LoopOut);
    let mut sound = vec![SILENCE; 60_000];
    deck.render(&mut sound);
    let silent = sound.iter().rev().take_while(|f| **f == SILENCE).count();
    assert_eq!(deck.status().state, State::Playing, "{silent} silent frames, {:?}", deck.status());
}

/// Rule 29 pauses at EOF at once when Exit returns beyond the track.
/// Even at the same frame the next In must see a paused deck at EOF
/// (rules 3 and 27). Cue should still take us to the original In.
#[test]
fn exit_past_eof_then_in_then_cue_obey_press_order() {
    let track = Track::from_frames(RATE, &vec![[0.5; 2]; 48_000]);
    let run = |gap: u64| {
        let mut deck = playing(track.clone(), &[0.0, 24_000.0, 48_000.0]);
        press(&mut deck, 24_000, Press::LoopIn);
        press(&mut deck, 44_000, Press::LoopOut);
        press(&mut deck, 47_760, Press::LoopExit);
        press(&mut deck, 47_760 + gap, Press::LoopIn);
        press(&mut deck, 47_760 + 2 * gap, Press::CueDown);
        deck.render(&mut vec![SILENCE; 52_000]);
        let s = deck.status();
        (s.state, s.position, s.cue, s.mark)
    };
    assert_eq!(run(1), (State::Paused, 24_000.0, 24_000, None));
    assert_eq!(run(0), run(1));
}

/// Rule 34 intends Cue on the beat ending the loop to turn it off,
/// as in loop_rules.rs. Here the start rounds up, the end rounds down,
/// and rounding their difference puts the lap boundary one frame later.
#[test]
fn cue_on_the_out_beat_works_when_the_beats_round_in_opposite_directions() {
    let track = Track::from_frames(RATE, &vec![[0.5; 2]; 96_000]);
    let mut deck = playing(track, &[24_000.6, 48_000.2, 71_999.8]);
    press(&mut deck, 24_000, Press::LoopIn);
    press(&mut deck, 43_200, Press::LoopOut);
    press(&mut deck, 46_000, Press::Play);
    press(&mut deck, 50_000, Press::CueDown);
    deck.render(&mut vec![SILENCE; 51_000]);
    let s = deck.status();
    assert_eq!((s.state, s.position, s.cue), (State::Paused, 48_000.0, 48_000));
    assert_eq!(s.looping, None);
}

/// Rule 37 can shorten a loop when the decoder reports EOF. This must not
/// erase the lap heard by an Exit still on its way. Rule 29 says to pause
/// if the lap the owner heard is already past the real end.
#[test]
fn learning_the_length_does_not_forget_a_jump_before_exit() {
    let (mut writer, track) = Track::new(RATE, None);
    writer.push(&vec![[0.5; 2]; 16_499]).unwrap();
    let mut deck = playing(track, &[0.0, 16_500.0]);
    press(&mut deck, 0, Press::LoopIn);
    press(&mut deck, 12_000, Press::LoopOut);
    deck.press(Stamped { press: Press::LoopExit, heard: RISE + 15_500, at: RISE + 16_700 }).unwrap();
    let mut before = vec![SILENCE; RISE as usize + 16_600];
    deck.render(&mut before);
    assert!(before[RISE as usize + 15_500][0] > 0.0);
    assert_eq!(deck.status().position, 100.0);
    writer.finish();
    deck.render(&mut [SILENCE; 2_400]);
    let s = deck.status();
    assert_eq!((s.state, s.position, s.looping), (State::Paused, 16_499.0, None));
}

/// Check every order of six controls with a held Cue, before, on and
/// after a jump. Rules 3 and 35 apply even to several stops within a
/// single block. Reload between scripts so a previous loop cannot leak.
#[test]
fn six_presses_at_the_jump_are_independent_of_blocks() {
    let frames: Vec<_> = (0..4096).map(|p| [p as f32 / 4096.0; 2]).collect();
    let track = Track::from_frames(RATE, &frames);
    let load = Press::Load(Loaded { track, beats: Arc::new(Beats::new([480.0, 960.0, 1440.0])) });
    let mut whole = Engine::new(RATE);
    let mut split = Engine::new(RATE);
    for order in 0..720 {
        let mut keys = [Press::LoopIn, Press::LoopOut, Press::LoopExit, Press::CueDown, Press::CueUp, Press::Play];
        let mut n = order;
        for i in 0..keys.len() {
            let left = keys.len() - i;
            keys.swap(i, i + n % left);
            n /= left;
        }
        for heard in [959, 960, 961] {
            for gap in [0, 1] {
                for deck in [&mut whole, &mut split] {
                    let base = deck.status().frame;
                    for (offset, press) in [
                        (0, load.clone()),
                        (0, Press::Quantize(true)),
                        (0, Press::CueDown),
                        (RISE + 480, Press::LoopIn),
                        (RISE + 600, Press::LoopOut),
                    ] {
                        deck.press(Stamped { press, at: base + offset, heard: base + offset }).unwrap();
                    }
                    for (i, press) in keys.iter().cloned().enumerate() {
                        let heard = base + RISE + heard + gap * i as u64;
                        deck.press(Stamped { press, at: heard + 96, heard }).unwrap();
                    }
                }
                let mut a = [SILENCE; 2048];
                let mut b = a;
                whole.render(&mut a);
                let mut tail = &mut b[..];
                for count in [512, 256, 127, 127, 64, 64, 1, 1, 1, 1, 1, 1, 1, 1, 1] {
                    let (part, rest) = tail.split_at_mut(count);
                    split.render(part);
                    tail = rest;
                }
                split.render(tail);
                assert_eq!(whole.status(), split.status(), "{keys:?}, heard {heard}, gap {gap}");
                assert!(a == b, "{keys:?}, heard {heard}, gap {gap}");
                for deck in [&mut whole, &mut split] {
                    let _ = deck.take_back();
                }
            }
        }
    }
}
