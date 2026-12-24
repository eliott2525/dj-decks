//! The sound that `--save` writes is the right one, and not only the same each time. Most tracks here hold their own
//! place in each frame, so we know which frame of the file sounds at each moment (`deck_bench::tracks::places`).
//! The rules in brackets are those of `engine/SPEC.md`.

mod tools;

use deck_bench::tracks::{low_notes, note, places};
use deck_core::{Frame, SILENCE};
use tools::*;

/// Ten seconds that know their place, at the rate of the card.
fn placed(folder: &Folder) -> String {
    folder.track("placed.wav", RATE, &places(0, 10 * RATE as usize))
}

/// The pieces that are longer than what the edge of a blend can make.
fn long(sound: &[Frame]) -> Vec<Piece> {
    pieces(sound).into_iter().filter(|piece| piece.frames >= 100).collect()
}

fn gaps(moments: &[u64]) -> Vec<u64> {
    moments.windows(2).map(|pair| pair[1] - pair[0]).collect()
}

#[test]
fn play_gives_the_frames_of_the_track_in_order() {
    let folder = Folder::new();
    let track = placed(&folder);
    // At 0% with key lock on, the output is the file too (rule 49).
    for switch in ["off", "on"] {
        let played = play(&folder, &track, &format!("0 key-lock {switch}\n0.1 play\n1 end\n"), &[]);
        let found = pieces(&played.sound);
        assert_eq!(found.len(), 1, "key lock {switch}: {found:?}");
        // The start rises before the first frame, where the track has nothing.
        assert_eq!(found[0].place, 0);
        assert_soon(found[0].at, 0.1);
        assert!(silent(&played.sound[..found[0].at as usize]));
        assert_eq!(found[0].end(), played.sound.len() as u64, "it plays to the last frame of the script");
    }
}

#[test]
fn play_is_exact_at_any_rate_and_any_block() {
    let folder = Folder::new();
    for (rate, block) in [(48_000, 1), (48_000, 8_192), (8_000, 256), (96_000, 256), (44_100, 127), (192_000, 64)] {
        let track = folder.track("track.wav", rate, &places(0, rate as usize));
        let options = ["--rate", &rate.to_string(), "--block", &block.to_string()];
        let played = play(&folder, &track, "0 key-lock off\n0.2 play\n0.9 end\n", &options);
        let found = pieces(&played.sound);
        assert_eq!(found.len(), 1, "rate {rate}, block {block}: {found:?}");
        assert_eq!((found[0].place, found[0].end()), (0, played.sound.len() as u64), "rate {rate}, block {block}");
        assert!(silent(&played.sound[..found[0].at as usize]));
        // The press waits for a block, and at most for two more and a tenth of a second.
        let (pressed, at) = (u64::from(rate) / 5, found[0].at);
        assert!(at + block >= pressed && at <= pressed + 2 * block + u64::from(rate) / 10, "it starts at frame {at}");
    }
}

#[test]
fn a_script_without_a_press_is_silent() {
    let folder = Folder::new();
    let played = play(&folder, &placed(&folder), "0.5 end\n", &[]);
    assert!(!played.sound.is_empty() && silent(&played.sound));
}

#[test]
fn a_pause_is_silence_and_play_goes_on_from_there() {
    let folder = Folder::new();
    let played = play(&folder, &placed(&folder), "0 key-lock off\n0.1 play\n0.5 play\n0.9 play\n1.3 end\n", &[]);
    let found = long(&played.sound);
    let [first, second] = found[..] else { panic!("two pieces, and not {found:?}") };
    assert_soon(first.end(), 0.5);
    // It falls for 10 ms (rule 5), and the next start rises for 2 ms (rule 4).
    let quiet = &played.sound[first.end() as usize + 480..second.at as usize - 96];
    assert!(quiet.len() > frame(0.25) as usize && silent(quiet));
    // It goes on from the place that was heard at the press (rule 10): not after the last sound, and not long before.
    let stopped = first.place + first.frames;
    assert!(second.place <= stopped && second.place + PATIENCE >= stopped, "{found:?}");
    assert_soon(second.at, 0.9);
}

#[test]
fn the_end_of_the_track_is_its_last_frame_and_then_silence() {
    let folder = Folder::new();
    let track = folder.track("short.wav", RATE, &places(0, 24_000));
    let played = play(&folder, &track, "0 key-lock off\n0.1 play\n1 play\n1.5 end\n", &[]);
    let found = pieces(&played.sound);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!((found[0].place, found[0].frames), (0, 24_000));
    // Play at the end does nothing (rule 13).
    assert!(silent(&played.sound[found[0].end() as usize..]));
}

#[test]
fn a_loop_repeats_exactly_its_length() {
    let folder = Folder::new();
    let track = placed(&folder);
    for (size, length) in [("1", BEAT), ("1/2", BEAT / 2), ("1/4", BEAT / 4), ("1/32", BEAT / 32)] {
        // Pressed before the start was heard, so the loop begins at the starting point (rule 10): the first frame.
        let script = format!("0 key-lock off\n0.1 play\n0.101 loop {size}\n1.7 end\n");
        let played = play(&folder, &track, &script, &[]);
        let start = pieces(&played.sound)[0].at;
        // The blend is over at the jump. It lasts 10 ms, or half the loop (rule 31).
        let blend = (length / 2).min(480);
        for (at, frame) in played.sound.iter().enumerate().skip(start as usize) {
            let place = (at as u64 - start) % length;
            match deck_bench::tracks::place(*frame) {
                Some(found) => assert_eq!(found, place, "loop {size}, output frame {at}"),
                None => assert!(place >= length - blend, "loop {size}: output frame {at} isn't the track at {place}"),
            }
        }
    }
}

#[test]
fn a_loop_between_two_presses_is_as_long_as_the_time_between_them() {
    let folder = Folder::new();
    let script = "0 key-lock off\n0 quantize off\n0.1 play\n0.3 loop-in\n0.6 loop-out\n2 end\n";
    let played = play(&folder, &placed(&folder), script, &[]);
    let laps: Vec<i64> = long(&played.sound).windows(2).map(|pair| pair[0].ahead() - pair[1].ahead()).collect();
    assert!(laps.len() >= 3, "{laps:?}");
    assert!(laps.iter().all(|lap| *lap == laps[0]), "every lap is as long as the first: {laps:?}");
    // Each press waits for its block, so the time between them can be off by one.
    assert!((laps[0] - frame(0.3) as i64).abs() <= BLOCK as i64, "{laps:?}");
}

#[test]
fn quantize_puts_both_ends_of_a_loop_on_the_beat_and_exit_plays_on() {
    let folder = Folder::new();
    // The presses are heard near the first and the second beat after the start, and the second one before it.
    let script = "0 key-lock off\n0.1 play\n0.63 loop-in\n1 loop-out\n2.4 loop-exit\n3.5 end\n";
    let played = play(&folder, &placed(&folder), script, &[]);
    let starts = moments(&pieces(&played.sound), BEAT);
    assert!(starts.len() >= 3, "{starts:?}");
    assert!(gaps(&starts).iter().all(|gap| *gap == BEAT), "{starts:?}");
    let last = *long(&played.sound).last().unwrap();
    assert_eq!(last.end(), played.sound.len() as u64);
    assert!(last.place < 2 * BEAT && last.place + last.frames > 2 * BEAT, "it plays past the end: {last:?}");
}

#[test]
fn halve_and_double_change_the_length_and_keep_the_start() {
    let folder = Folder::new();
    let script = "0 key-lock off\n0.1 play\n0.2 loop 1\n0.9 halve\n1.63 double\n3 end\n";
    let played = play(&folder, &placed(&folder), script, &[]);
    let found = pieces(&played.sound);
    // A frame at a fifth of the loop: it is in the half too.
    let gaps = gaps(&moments(&found, 4_800));
    assert!(gaps.iter().all(|gap| [BEAT, BEAT / 2].contains(gap)), "{gaps:?}");
    let halves = gaps.iter().filter(|gap| **gap == BEAT / 2).count();
    assert!(halves >= 2, "{gaps:?}");
    assert_eq!((gaps.first(), gaps.last()), (Some(&BEAT), Some(&BEAT)), "{gaps:?}");
    assert!(found.iter().all(|piece| piece.place + piece.frames <= BEAT), "it never leaves the loop");
}

#[test]
fn a_jump_lands_where_it_must() {
    let folder = Folder::new();
    let script = "0 key-lock off\n0.1 play\n0.5 jump 4\n1 jump -2\n1.5 jump 1/2\n2 end\n";
    let played = play(&folder, &placed(&folder), script, &[]);
    let found = long(&played.sound);
    let ways: Vec<i64> = found.iter().map(|piece| piece.ahead() - found[0].ahead()).collect();
    let beat = BEAT as i64;
    assert_eq!(ways, [0, 4 * beat, 2 * beat, 2 * beat + beat / 2]);
    for (pair, pressed) in found.windows(2).zip([0.5, 1.0, 1.5]) {
        assert_soon(pair[0].end(), pressed);
        // One blend of 5 ms (rule 72).
        assert!(pair[1].at - pair[0].end() <= 240, "{pair:?}");
    }
}

#[test]
fn a_jump_to_before_the_track_does_nothing() {
    let folder = Folder::new();
    let track = placed(&folder);
    let played = play(&folder, &track, "0.1 play\n0.5 jump -4\n1 end\n", &[]);
    let plain = play(&folder, &track, "0.1 play\n1 end\n", &[]);
    assert!(played.sound == plain.sound);
}

#[test]
fn cue_while_playing_goes_back_to_the_cue_point_and_stops() {
    let folder = Folder::new();
    // Held for a moment: nothing more happens then, nor at the release (rule 15).
    let script = "0 key-lock off\n0.1 play\n0.5 cue-down\n0.7 cue-up\n0.9 play\n1.3 end\n";
    let played = play(&folder, &placed(&folder), script, &[]);
    let found = long(&played.sound);
    let [first, second] = found[..] else { panic!("two pieces, and not {found:?}") };
    assert_eq!((first.place, second.place), (0, 0));
    assert!(silent(&played.sound[first.end() as usize + 480..second.at as usize]));
    assert_soon(second.at, 0.9);
}

#[test]
fn cue_on_a_paused_deck_sets_the_point_and_then_plays_as_long_as_it_is_held() {
    let folder = Folder::new();
    let presses = "0.1 play\n0.6 play\n0.8 cue-down\n0.85 cue-up\n1 cue-down\n1.3 cue-up\n1.5 play\n1.8 end\n";
    let track = placed(&folder);
    for quantize in ["on", "off"] {
        let script = format!("0 key-lock off\n0 quantize {quantize}\n{presses}");
        let played = play(&folder, &track, &script, &[]);
        let found = long(&played.sound);
        let [first, held, last] = found[..] else { panic!("three pieces, and not {found:?}") };
        assert_soon(held.at, 1.0);
        assert_soon(held.end(), 1.3);
        assert_eq!(held.place, last.place, "both start on the cue point");
        // The last frames of a rise can be exact already.
        let point = held.place..held.place + 96;
        if quantize == "on" {
            assert!(point.contains(&BEAT), "the nearest beat: {held:?}");
        } else {
            let stopped = first.place + first.frames;
            assert!(held.place <= stopped && held.place + PATIENCE >= stopped, "where it was paused: {found:?}");
        }
    }
}

#[test]
fn load_puts_the_track_at_its_beginning_paused() {
    let folder = Folder::new();
    // The cue point was somewhere else before.
    let script = "0 key-lock off\n0 quantize off\n0.1 play\n0.3 play\n0.4 cue-down\n0.45 cue-up\n0.5 play\n0.7 load\n\
                  0.9 cue-down\n1.1 cue-up\n1.3 end\n";
    let played = play(&folder, &placed(&folder), script, &[]);
    let found = long(&played.sound);
    let [_, second, third] = found[..] else { panic!("three pieces, and not {found:?}") };
    assert_soon(second.end(), 0.7);
    assert!(silent(&played.sound[second.end() as usize + 480..third.at as usize]));
    assert_eq!(third.place, 0);
}

#[test]
fn slip_brings_the_track_back_where_it_would_have_been() {
    let folder = Folder::new();
    let track = placed(&folder);
    for (slip, back) in [("on", true), ("off", false)] {
        let script = format!("0 key-lock off\n0 slip {slip}\n0.1 play\n0.3 loop 1/4\n1 loop-exit\n1.5 end\n");
        let found = long(&play(&folder, &track, &script, &[]).sound);
        assert!(found.len() > 3, "{found:?}");
        assert!(found[1].ahead() < found[0].ahead());
        assert_eq!(found.last().unwrap().ahead() == found[0].ahead(), back, "slip {slip}: {found:?}");
    }
}

#[test]
fn tempo_changes_the_pitch_only_without_key_lock() {
    let folder = Folder::new();
    let track = folder.track("note.wav", RATE, &note(RATE, 5 * RATE as usize, 440.0, 0.5));
    for (tempo, key_lock, hz, within) in
        [("8", "off", 475.2, 0.05), ("-16", "off", 369.6, 0.05), ("16", "off", 510.4, 0.05), ("8", "on", 440.0, 1.0)]
    {
        let script = format!("0 key-lock {key_lock}\n0 tempo {tempo}\n0.1 play\n1.6 end\n");
        let played = play(&folder, &track, &script, &[]);
        assert_clean(&played.sound);
        let found = pitch(&played.sound[frame(0.5) as usize..], RATE);
        assert!((found - hz).abs() < within, "tempo {tempo}, key lock {key_lock}: {found} Hz instead of {hz}");
    }
}

#[test]
fn a_nudge_lasts_until_bend_0() {
    let folder = Folder::new();
    let track = folder.track("note.wav", RATE, &note(RATE, 5 * RATE as usize, 440.0, 0.5));
    let script = "0 key-lock off\n0.1 play\n0.6 bend -4\n1.4 bend 0\n2.2 end\n";
    let sound = play(&folder, &track, script, &[]).sound;
    for (from, to, hz) in [(0.2, 0.58, 440.0), (0.75, 1.38, 422.4), (1.55, 2.2, 440.0)] {
        let found = pitch(&sound[frame(from) as usize..frame(to) as usize], RATE);
        assert!((found - hz).abs() < 0.05, "from {from} s: {found} Hz instead of {hz}");
    }
}

#[test]
fn a_file_of_another_rate_keeps_its_pitch() {
    let folder = Folder::new();
    for rate in [8_000, 44_100, 96_000] {
        let track = folder.track("note.wav", rate, &note(rate, 2 * rate as usize, 440.0, 0.5));
        let played = play(&folder, &track, "0.1 play\n1 end\n", &[]);
        assert_clean(&played.sound);
        let found = pitch(&played.sound[frame(0.3) as usize..], RATE);
        assert!((found - 440.0).abs() < 0.05, "a file of {rate}: {found} Hz");
    }
}

#[test]
fn a_mono_file_is_the_same_on_both_sides() {
    let folder = Folder::new();
    let one: Vec<f32> = note(RATE, 24_000, 440.0, 0.8).iter().map(|frame| frame[1]).collect();
    let track = folder.write("mono.wav", wav(RATE, 1, &one));
    let sound = play(&folder, &track, "0 key-lock off\n0.1 play\n1 end\n", &[]).sound;
    let start = sound.iter().position(|frame| *frame != SILENCE).expect("a sound");
    let expected: Vec<Frame> = one.iter().map(|n| [*n, *n]).collect();
    assert!(sound[start..start + one.len()] == expected[..]);
    assert!(silent(&sound[start + one.len()..]));
}

#[test]
fn a_track_of_one_frame_is_that_frame() {
    let folder = Folder::new();
    let track = folder.track("one.wav", RATE, &[[0.5, -0.25]]);
    let sound = play(&folder, &track, "0 key-lock off\n0.1 play\n0.5 end\n", &[]).sound;
    let heard: Vec<Frame> = sound.into_iter().filter(|frame| *frame != SILENCE).collect();
    assert_eq!(heard, [[0.5, -0.25]]);
}

#[test]
fn a_file_that_was_cut_plays_what_is_there() {
    let folder = Folder::new();
    let whole = wav(RATE, 2, places(0, 40_000).as_flattened());
    let track = folder.write("cut.wav", &whole[..44 + 20_000 * 8]);
    let script = folder.write("script.txt", "0 key-lock off\n0.1 play\n1 end\n");
    let saved = folder.path("saved.wav");
    let options = ["--script", &script, "--bpm", "120", "--first", "0", "--runs", "1", "--save", &saved];
    let done = deck_play(&[&["run"], &options[..], &[&track]].concat());
    // Whether a cut file is a reason to complain is left open. What it plays isn't.
    if done.code != Some(2) {
        let (_, sound) = read_wav(&std::fs::read(&saved).unwrap());
        let found = pieces(&sound);
        assert_eq!(found.iter().map(|piece| (piece.place, piece.frames)).collect::<Vec<_>>(), [(0, 20_000)]);
        assert!(silent(&sound[found[0].end() as usize..]));
    }
}

#[test]
fn bad_numbers_in_a_file_never_come_out() {
    let folder = Folder::new();
    let mut frames = note(RATE, 24_000, 440.0, 0.5);
    for (at, bad) in [(5_000, f32::NAN), (9_000, f32::INFINITY), (13_000, f32::NEG_INFINITY)] {
        frames[at] = [bad, bad];
    }
    let track = folder.track("bad.wav", RATE, &frames);
    assert_clean(&play(&folder, &track, "0 tempo 5\n0.1 play\n0.5 end\n", &[]).sound);
}

#[test]
fn nothing_clicks() {
    let folder = Folder::new();
    // The first frame of these notes isn't silent, and that click would be in the file. So they rise at first.
    let mut frames = low_notes(RATE, 5 * RATE as usize);
    for (at, frame) in frames.iter_mut().take(4_800).enumerate() {
        let volume = (1.0 - (at as f32 / 4_800.0 * std::f32::consts::PI).cos()) / 2.0;
        *frame = frame.map(|n| n * volume);
    }
    let track = folder.track("low.wav", RATE, &frames);
    let script = "0 key-lock off\n0.1 play\n0.7 play\n0.9 play\n1.2 loop 1/2\n1.9 halve\n2.2 loop-exit\n2.4 jump 1\n\
                  2.6 tempo 6\n2.8 jump -1\n3 cue-down\n3.1 cue-up\n3.2 play\n3.7 load\n4 end\n";
    let sound = play(&folder, &track, script, &[]).sound;
    assert_clean(&sound);
    // How much the slope changes in one frame. The notes alone reach 0.0005, and a hard cut makes about 0.5.
    let bend = |side: usize| {
        let turn = |w: &[Frame]| (w[2][side] - 2.0 * w[1][side] + w[0][side]).abs();
        sound.windows(3).map(turn).enumerate().fold((0, 0.0), |most, now| if now.1 > most.1 { now } else { most })
    };
    for side in [0, 1] {
        let (at, most) = bend(side);
        assert!(most > 0.0001 && most < 0.02, "a click of {most} at output frame {at}");
    }
}

/// The volume on the left never changes, and the right rises along the track. So the two together tell the place, also
/// when a hand makes the sound quieter.
fn slope(folder: &Folder) -> String {
    let frames = 10 * RATE as usize;
    let sound: Vec<Frame> = (0..frames).map(|at| [0.5, 0.05 + 0.4 * at as f32 / frames as f32]).collect();
    folder.track("slope.wav", RATE, &sound)
}

/// The places that sound, in seconds of the track.
fn places_on_the_slope(sound: &[Frame]) -> Vec<f64> {
    let loud = sound.iter().filter(|frame| frame[0].abs() > 0.05);
    loud.map(|frame| (f64::from(frame[1] / frame[0]) * 0.5 - 0.05) / 0.4 * 10.0).collect()
}

#[test]
fn a_scratch_moves_a_paused_track_back_and_forth() {
    let folder = Folder::new();
    let script = "0 key-lock off\n0.1 play\n2.1 play\n2.4 scratch 1 100 2\n";
    let sound = play(&folder, &slope(&folder), script, &[]).sound;
    assert!(silent(&sound[frame(2.25) as usize..frame(2.4) as usize - BLOCK]));
    let places = places_on_the_slope(&sound[frame(2.4) as usize - BLOCK..]);
    assert!(places.len() as u64 > frame(0.2), "it sounds");
    let (least, most) = places.iter().fold((f64::MAX, f64::MIN), |(a, b), place| (a.min(*place), b.max(*place)));
    // 100 ms each way: from one end to the other, or from the middle.
    assert!((0.08..0.22).contains(&(most - least)), "from {least} to {most} s");
    assert!((1.8..2.2).contains(&least), "around the place where it was paused: {least}");
    // The hand is gone, and the deck is still paused. Without `end`, the script goes on for a second.
    assert!(silent(&sound[frame(3.8) as usize..]));
    assert!((sound.len() as i64 - frame(4.4) as i64).unsigned_abs() <= BLOCK as u64, "{} frames", sound.len());
}

#[test]
fn a_track_that_plays_goes_on_after_a_scratch() {
    let folder = Folder::new();
    let track = folder.track("note.wav", RATE, &note(RATE, 5 * RATE as usize, 440.0, 0.5));
    let sound = play(&folder, &track, "0 key-lock off\n0.1 play\n0.5 scratch 0.5 50 4\n2 end\n", &[]).sound;
    assert_clean(&sound);
    let found = pitch(&sound[frame(1.4) as usize..], RATE);
    assert!((found - 440.0).abs() < 0.05, "{found} Hz");
}

#[test]
fn the_edge_of_the_wheel_nudges_a_track_that_plays_and_nothing_else() {
    let folder = Folder::new();
    let track = folder.track("note.wav", RATE, &note(RATE, 5 * RATE as usize, 440.0, 0.5));
    let script = |edge: &str| format!("0 key-lock off\n0.1 play\n{edge}\n1.5 end\n");
    let plain = play(&folder, &track, &script(""), &[]).sound;
    let nudged = play(&folder, &track, &script("0.5 edge 0.5 20 2"), &[]).sound;
    assert_eq!(plain.len(), nudged.len());
    let first = plain.iter().zip(&nudged).position(|(a, b)| a != b).expect("another sound");
    assert!(first + BLOCK >= frame(0.5) as usize, "nothing changes before frame {first}");
    // It doesn't make it quieter, as a hand on the wheel would (rule 86).
    let loudest = |from: usize| nudged[from..from + 480].iter().fold(0.0f32, |most, frame| most.max(frame[0].abs()));
    assert!((frame(0.2) as usize..frame(1.4) as usize).step_by(480).all(|from| loudest(from) > 0.45));
    // On a paused deck it counts for nothing (rule 85).
    assert!(silent(&play(&folder, &track, "0.1 edge 0.3 20 2\n1 end\n", &[]).sound));
}
