//! The rules of `Track` and `TrackWriter`, from their doc comments.

// Only the code that makes sound has to do without threads.
#![allow(clippy::disallowed_methods)]

use deck_core::{CHUNK, Frame, LOUDEST, MAX_FRAMES, QUIETEST, SILENCE, Track};
use std::sync::Arc;
use std::thread;

/// Old content of an output list. A read must replace all of it.
const OLD: Frame = [9.0, -9.0];

/// Frame number `i` of a test track. It is never silent, left and right differ, and it is exact up to 16 million.
fn numbered(i: usize) -> Frame {
    let n = (i + 1) as f32 / (1 << 24) as f32;
    [n, -n]
}

fn numbers(frames: usize) -> Vec<Frame> {
    (0..frames).map(numbered).collect()
}

fn read(track: &Track, first: i64, frames: usize) -> (Vec<Frame>, usize) {
    let mut out = vec![OLD; frames];
    let missing = track.read(first, &mut out);
    (out, missing)
}

fn bits(frames: &[Frame]) -> Vec<[u32; 2]> {
    frames.iter().map(|f| f.map(f32::to_bits)).collect()
}

/// What a finished track of `len` numbered frames must give.
fn wanted(len: usize, first: i64, frames: usize) -> Vec<Frame> {
    (0..frames as i64).map(|i| usize::try_from(first + i).ok().filter(|p| *p < len).map_or(SILENCE, numbered)).collect()
}

#[test]
fn a_finished_track_gives_back_its_frames_bit_for_bit() {
    for len in [1, 2, CHUNK - 1, CHUNK, CHUNK + 1, 3 * CHUNK, 3 * CHUNK + 17] {
        let track = Track::from_frames(44_100, &numbers(len));
        assert_eq!(track.len(), Some(len as u64));
        assert_eq!(track.decoded(), len as u64);
        assert!(!track.is_empty());
        assert_eq!(read(&track, 0, len), (numbers(len), 0), "length {len}");
    }
}

#[test]
fn reading_across_pieces_and_ends_gives_the_right_frame_everywhere() {
    let len = 2 * CHUNK + 100;
    let track = Track::from_frames(44_100, &numbers(len));
    let edges = [0, CHUNK as i64, 2 * CHUNK as i64, len as i64];
    for edge in edges {
        for before in [0, 1, 2, 63, 300] {
            for frames in [0, 1, 2, 64, 127, 512] {
                let first = edge - before;
                assert_eq!(
                    read(&track, first, frames),
                    (wanted(len, first, frames), 0),
                    "{frames} frames from {first}"
                );
            }
        }
    }
}

#[test]
fn one_read_can_cover_the_whole_track_and_both_sides_of_it() {
    let len = 3 * CHUNK + 5;
    let track = Track::from_frames(44_100, &numbers(len));
    let frames = len + 2 * CHUNK;
    let first = -(CHUNK as i64) - 7;
    assert_eq!(read(&track, first, frames), (wanted(len, first, frames), 0));
}

#[test]
fn silence_replaces_what_was_in_the_output() {
    let (_writer, unfinished) = Track::new(44_100, None);
    assert_eq!(read(&unfinished, 0, 100).0, vec![SILENCE; 100]);
    assert_eq!(read(&unfinished, -100, 100).0, vec![SILENCE; 100]);
    let finished = Track::from_frames(44_100, &numbers(10));
    assert_eq!(read(&finished, 10, 100).0, vec![SILENCE; 100]);
}

#[test]
fn an_empty_read_misses_nothing() {
    let (_writer, track) = Track::new(44_100, None);
    for first in [i64::MIN, -1, 0, 1, i64::MAX] {
        assert_eq!(track.read(first, &mut []), 0);
    }
}

#[test]
fn places_at_the_limits_are_silent_and_not_missing() {
    let (_writer, unfinished) = Track::new(44_100, None);
    let finished = Track::from_frames(44_100, &numbers(CHUNK + 3));
    for track in [&unfinished, &finished] {
        for first in [i64::MIN, i64::MIN + 1, i64::MIN / 2, i64::MAX / 2, i64::MAX - 600, i64::MAX - 1, i64::MAX] {
            assert_eq!(read(track, first, 513), (vec![SILENCE; 513], 0), "from {first}");
        }
    }
}

#[test]
fn frames_that_are_not_decoded_yet_are_silent_and_counted() {
    let (mut writer, track) = Track::new(44_100, None);
    writer.push(&numbers(CHUNK)).unwrap();
    assert_eq!(track.decoded(), CHUNK as u64);
    let (out, missing) = read(&track, CHUNK as i64 - 10, 50);
    assert_eq!(out[..10], numbers(CHUNK)[CHUNK - 10..]);
    assert_eq!(out[10..], [SILENCE; 40]);
    assert_eq!(missing, 40);
}

#[test]
fn frames_before_the_start_are_not_missing_even_when_nothing_is_decoded() {
    let (_writer, track) = Track::new(44_100, None);
    assert_eq!(read(&track, -30, 100), (vec![SILENCE; 100], 70));
}

#[test]
fn nothing_is_missing_past_the_longest_possible_track() {
    let (_writer, track) = Track::new(44_100, None);
    assert_eq!(read(&track, MAX_FRAMES as i64 - 10, 50), (vec![SILENCE; 50], 10));
    assert_eq!(read(&track, MAX_FRAMES as i64, 50), (vec![SILENCE; 50], 0));
}

#[test]
fn the_announced_length_is_only_for_the_screen() {
    let (mut writer, track) = Track::new(44_100, Some(10));
    assert_eq!(track.len(), None);
    assert_eq!(track.expected_len(), Some(10));
    // The file said 10 frames. It has more, so what comes after frame 10 is missing for now.
    assert_eq!(read(&track, 0, 100).1, 100);
    writer.push(&numbers(CHUNK + 50)).unwrap();
    writer.finish();
    assert_eq!(track.len(), Some(CHUNK as u64 + 50));
    assert_eq!(track.expected_len(), Some(CHUNK as u64 + 50));
    assert_eq!(read(&track, 0, CHUNK + 50), (numbers(CHUNK + 50), 0));

    let (writer, track) = Track::new(44_100, Some(u64::MAX));
    assert_eq!(track.expected_len(), Some(u64::MAX));
    writer.finish();
    assert_eq!(track.expected_len(), Some(0));
}

#[test]
fn without_an_announced_length_the_screen_knows_nothing_until_the_end() {
    let (mut writer, track) = Track::new(44_100, None);
    assert_eq!(track.expected_len(), None);
    writer.push(&numbers(5)).unwrap();
    assert_eq!(track.expected_len(), None);
    writer.finish();
    assert_eq!(track.expected_len(), Some(5));
}

#[test]
fn frames_become_readable_one_piece_at_a_time() {
    let (mut writer, track) = Track::new(44_100, None);
    writer.push(&numbers(CHUNK - 1)).unwrap();
    assert_eq!(track.decoded(), 0);
    assert_eq!(read(&track, 0, 10), (vec![SILENCE; 10], 10));
    writer.push(&[numbered(CHUNK - 1)]).unwrap();
    assert_eq!(track.decoded(), CHUNK as u64);
    assert_eq!(read(&track, 0, CHUNK), (numbers(CHUNK), 0));
}

#[test]
fn the_size_of_each_push_changes_nothing() {
    let all = numbers(2 * CHUNK + 777);
    for size in [1, 1152, CHUNK - 1, CHUNK, CHUNK + 1, all.len()] {
        let (mut writer, track) = Track::new(44_100, None);
        for part in all.chunks(size) {
            writer.push(&[]).unwrap();
            writer.push(part).unwrap();
        }
        writer.finish();
        assert_eq!(read(&track, 0, all.len()), (all.clone(), 0), "pushed {size} at a time");
    }
}

#[test]
fn dropping_the_writer_finishes_the_track() {
    let (mut writer, track) = Track::new(44_100, Some(1_000_000));
    writer.push(&numbers(CHUNK + 9)).unwrap();
    drop(writer);
    assert_eq!(track.len(), Some(CHUNK as u64 + 9));
    assert_eq!(track.decoded(), CHUNK as u64 + 9);
    assert_eq!(read(&track, 0, 2 * CHUNK), (wanted(CHUNK + 9, 0, 2 * CHUNK), 0));
}

#[test]
fn a_track_without_sound_is_empty_only_once_it_is_finished() {
    let (writer, track) = Track::new(44_100, None);
    assert!(!track.is_empty());
    writer.finish();
    assert!(track.is_empty());
    assert_eq!(track.len(), Some(0));
    assert_eq!(read(&track, -5, 20), (vec![SILENCE; 20], 0));
    assert!(Track::from_frames(44_100, &[]).is_empty());
    assert!(!Track::from_frames(44_100, &[SILENCE]).is_empty());
}

#[test]
fn the_rate_is_kept_and_is_never_zero() {
    for (given, kept) in [(0, 1), (1, 1), (44_100, 44_100), (96_000, 96_000), (u32::MAX, u32::MAX)] {
        assert_eq!(Track::new(given, None).1.rate(), kept);
        assert_eq!(Track::from_frames(given, &[]).rate(), kept);
        assert_eq!(Track::repeating(given, &[], 1).rate(), kept);
    }
}

#[test]
fn numbers_that_are_not_finite_become_zero_on_their_side_only() {
    for bad in [f32::NAN, -f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let track = Track::from_frames(44_100, &[[bad, 0.25], [0.5, bad], [bad, bad]]);
        assert_eq!(read(&track, 0, 3).0, [[0.0, 0.25], [0.5, 0.0], SILENCE], "{bad}");
    }
}

#[test]
fn numbers_that_are_too_large_are_limited() {
    let over = LOUDEST.next_up();
    let track = Track::from_frames(44_100, &[[over, -over], [f32::MAX, f32::MIN]]);
    assert_eq!(read(&track, 0, 2).0, [[LOUDEST, -LOUDEST]; 2]);
}

#[test]
fn every_other_number_is_kept_bit_for_bit() {
    let frames = [
        [LOUDEST, -LOUDEST],
        [LOUDEST.next_down(), -LOUDEST.next_down()],
        [1.0, -1.0],
        [0.0, 0.0],
        [QUIETEST, -QUIETEST],
        [QUIETEST.next_up(), -QUIETEST.next_up()],
        [0.1, -0.3],
    ];
    let track = Track::from_frames(44_100, &frames);
    assert_eq!(bits(&read(&track, 0, frames.len()).0), bits(&frames));
}

/// They would make a block late: a processor needs up to 40 times longer for them.
#[test]
fn numbers_far_below_anything_audible_become_silence() {
    let frames = [
        [QUIETEST.next_down(), -QUIETEST.next_down()],
        [f32::MIN_POSITIVE, -f32::MIN_POSITIVE],
        [f32::from_bits(1), -f32::from_bits(1)],
    ];
    let track = Track::from_frames(44_100, &frames);
    assert_eq!(read(&track, 0, frames.len()).0, [SILENCE; 3]);
}

#[test]
fn bad_numbers_are_stopped_in_every_piece_and_in_a_repeating_track() {
    let mut frames = numbers(2 * CHUNK + 10);
    for at in [0, CHUNK - 1, CHUNK, 2 * CHUNK + 9] {
        frames[at] = [f32::NAN, 100.0];
    }
    let whole = Track::from_frames(44_100, &frames);
    let repeating = Track::repeating(44_100, &frames, 2);
    for at in [0, CHUNK - 1, CHUNK, 2 * CHUNK + 9] {
        assert_eq!(read(&whole, at as i64, 1).0, [[0.0, LOUDEST]]);
    }
    for at in [0, CHUNK - 1, CHUNK, 2 * CHUNK, 3 * CHUNK] {
        assert_eq!(read(&repeating, at as i64, 1).0, [[0.0, LOUDEST]]);
    }
}

#[test]
fn a_repeating_track_repeats_its_piece_without_a_seam() {
    let piece = numbers(2 * CHUNK);
    let track = Track::repeating(48_000, &piece, 3);
    assert_eq!(track.len(), Some(6 * CHUNK as u64));
    assert_eq!(track.decoded(), 6 * CHUNK as u64);
    assert_eq!(read(&track, 0, 6 * CHUNK), (piece.repeat(3), 0));
    let (out, missing) = read(&track, 2 * CHUNK as i64 - 3, 6);
    assert_eq!(out, [&piece[2 * CHUNK - 3..], &piece[..3]].concat());
    assert_eq!(missing, 0);
}

#[test]
fn a_repeating_track_keeps_only_whole_pieces() {
    let track = Track::repeating(48_000, &numbers(CHUNK + CHUNK / 2), 4);
    assert_eq!(track.len(), Some(4 * CHUNK as u64));
    assert_eq!(read(&track, CHUNK as i64, 1).0, [numbered(0)]);
    assert!(Track::repeating(48_000, &numbers(CHUNK - 1), 1000).is_empty());
    assert!(Track::repeating(48_000, &numbers(CHUNK), 0).is_empty());
    assert!(Track::repeating(48_000, &[], 1000).is_empty());
}

#[test]
fn the_longest_track_can_be_read_to_its_last_frame_and_no_further() {
    let piece = numbers(CHUNK);
    let exact = MAX_FRAMES as usize / CHUNK;
    for times in [exact, exact + 1, usize::MAX] {
        let track = Track::repeating(44_100, &piece, times);
        assert_eq!(track.len(), Some(MAX_FRAMES));
        let (out, missing) = read(&track, MAX_FRAMES as i64 - 100, 300);
        assert_eq!(out[..100], piece[CHUNK - 100..]);
        assert_eq!(out[100..], [SILENCE; 200]);
        assert_eq!(missing, 0);
        assert_eq!(read(&track, MAX_FRAMES as i64 / 2, CHUNK), (piece.clone(), 0));
    }
}

#[test]
fn a_track_of_three_hours_is_exact_near_its_end() {
    let piece = numbers(3 * CHUNK);
    let three_hours = 3 * 3600 * 44_100;
    let track = Track::repeating(44_100, &piece, three_hours / piece.len() + 1);
    for first in [three_hours - 1000, three_hours / 2, three_hours / 3 + 1] {
        let (out, missing) = read(&track, first as i64, 512);
        let wanted: Vec<Frame> = (0..512).map(|i| piece[(first + i) % piece.len()]).collect();
        assert_eq!((out, missing), (wanted, 0));
    }
}

#[test]
fn the_writer_knows_when_nobody_wants_the_track() {
    let (mut writer, track) = Track::new(44_100, None);
    let second = Arc::clone(&track);
    assert!(writer.wanted());
    drop(track);
    assert!(writer.wanted());
    drop(second);
    assert!(!writer.wanted());
    // The decoder may notice late.
    writer.push(&numbers(CHUNK + 1)).unwrap();
    writer.finish();
}

#[test]
fn a_reader_never_sees_a_wrong_frame_while_another_thread_writes() {
    let len = 40 * CHUNK + 123;
    let (mut writer, track) = Track::new(44_100, None);
    let decoder = thread::spawn(move || {
        for part in numbers(len).chunks(1152) {
            writer.push(part).unwrap();
        }
    });
    let mut before = 0;
    let mut out = vec![OLD; 700];
    loop {
        let finished = track.len();
        let ready = track.decoded();
        assert!(ready >= before, "the decoded part became shorter");
        before = ready;
        // Around the end of what is decoded, where the two threads meet.
        let first = ready as i64 - 350;
        out.fill(OLD);
        let missing = track.read(first, &mut out);
        let mut silent = 0;
        for (i, frame) in out.iter().enumerate() {
            let place = first + i as i64;
            let right = usize::try_from(place).ok().filter(|p| *p < len).map(numbered);
            match right {
                Some(right) if *frame != right => {
                    assert_eq!(*frame, SILENCE, "frame {place} is neither right nor silent");
                    assert!(place as u64 >= ready, "frame {place} was decoded and is silent");
                    silent += 1;
                }
                Some(_) => {}
                None => assert_eq!(*frame, SILENCE, "frame {place} is outside the track"),
            }
        }
        assert!(missing >= silent, "{silent} silent frames, and only {missing} were called missing");
        if let Some(finished) = finished {
            assert_eq!(finished, len as u64);
            assert_eq!(missing, 0);
            break;
        }
    }
    decoder.join().unwrap();
    assert_eq!(read(&track, 0, len), (numbers(len), 0));
}
