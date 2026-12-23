use deck_app::beats_file::{BeatsFile, parse, path_for, write};
use deck_app::buttons::{Buttons, Key, MAX_TEMPO_TENTHS, WheelMode, loop_out_or_exit, tenths_to_tempo};
use deck_app::helpers::{
    DeckInput, MouseTarget, OverloadLog, PendingBeats, PointerMoveKind, Timeline, WheelDrag, WheelPointerEvent,
    effective_bpm_at, format_loop_info, format_tempo_info, format_tempo_percent, loop_labels_outside,
    loop_length_beats, silence_probe_capacity,
};
use deck_app::shape::{COLUMN, Shape};
use deck_app::{KEY_LOCK_STRETCH, make_engine, protect};
use deck_core::{Beats, CHUNK, Deck, Frame, Loaded, Loop, Press, SILENCE, Stamped, State, Status, Track};
use deck_live::{LateEvent, LateKind, Report, Weight, connect};
use std::collections::VecDeque;
use std::path::Path;
use std::sync::Arc;

#[test]
fn the_card_gets_finite_sound_and_keeps_each_in_range_bit() {
    protect(&mut []);
    let mut out = [
        [0.0, -0.0],
        [-1.0, 1.0],
        [f32::from_bits(1), -0.123456],
        [1.01, -8.0],
        [-f32::MAX, f32::MAX],
        [f32::NAN, f32::INFINITY],
        [f32::NEG_INFINITY, 0.75],
    ];
    let before = out;
    protect(&mut out);
    for (old, new) in before.into_iter().flatten().zip(out.into_iter().flatten()) {
        assert!(new.abs() <= 1.0);
        if old.is_finite() {
            assert_eq!(new.to_bits(), old.clamp(-1.0, 1.0).to_bits());
        }
    }
}

#[test]
fn holding_several_keys_never_repeats_a_press_or_loses_a_release() {
    let mut keys = Buttons::new();
    assert!(!keys.quantize());
    for key in [Key::C, Key::Space, Key::Q] {
        assert!(keys.up(key).is_none());
    }
    assert!(matches!(keys.down(Key::C), Some(Press::CueDown)));
    assert!(matches!(keys.down(Key::Space), Some(Press::Play)));
    assert!(matches!(keys.down(Key::Q), Some(Press::Quantize(true))));
    for key in [Key::Q, Key::Space, Key::C] {
        assert!(keys.down(key).is_none());
    }
    assert!(keys.quantize());
    assert!(keys.up(Key::Space).is_none());
    assert!(keys.up(Key::Q).is_none());
    assert!(matches!(keys.down(Key::Space), Some(Press::Play)));
    assert!(matches!(keys.up(Key::C), Some(Press::CueUp)));
    assert!(keys.up(Key::C).is_none());
    assert!(matches!(keys.down(Key::Q), Some(Press::Quantize(false))));
    assert!(!keys.quantize());
}

#[test]
fn losing_focus_releases_cue_once_and_keeps_the_quantize_setting() {
    let mut keys = Buttons::default();
    assert!(keys.focus_lost().is_none());
    for key in [Key::Space, Key::C, Key::Q] {
        assert!(keys.down(key).is_some());
    }
    assert!(matches!(keys.focus_lost(), Some(Press::CueUp)));
    assert!(keys.focus_lost().is_none());
    assert!(keys.up(Key::C).is_none());
    assert!(keys.quantize());
    assert!(matches!(keys.down(Key::C), Some(Press::CueDown)));
    assert!(matches!(keys.down(Key::Space), Some(Press::Play)));
    assert!(matches!(keys.down(Key::Q), Some(Press::Quantize(false))));
}

#[test]
fn the_beats_file_keeps_the_folder_accents_spaces_and_earlier_dots() {
    for name in ["Été 1.2.MP3", "Été 1.2.m4a"] {
        let folder = Path::new("Ma musique/Édits.2026");
        assert_eq!(path_for(&folder.join(name)), folder.join("Été 1.2.beats.txt"));
    }
    assert_eq!(path_for(Path::new("Song")), Path::new("Song.beats.txt"));
}

#[test]
fn a_handwritten_file_accepts_french_decimals_comments_and_any_line_ending() {
    for end in ["\r", "\n", "\r\n"] {
        let text = [" # début", " FiRst\t= 0,35# secondes", "", "\tBPM :124,5  # tempo", " "].join(end);
        assert_eq!(parse(&text).unwrap(), BeatsFile { bpm: 124.5, first: 0.35, bar: false });
    }
    assert_eq!(parse("bpm 1\nfirst 0").unwrap(), BeatsFile { bpm: 1.0, first: 0.0, bar: false });
    assert_eq!(parse("bpm=1000\nfirst:2.5").unwrap(), BeatsFile { bpm: 1000.0, first: 2.5, bar: false });
}

#[test]
fn writing_and_reading_preserves_even_the_last_decimal() {
    for beats in [
        BeatsFile { bpm: 124.12345678901234, first: 0.00000000000123, bar: false },
        BeatsFile { bpm: 1.0, first: 86_400.0, bar: false },
        BeatsFile { bpm: 1000.0, first: f64::from_bits(1), bar: false },
    ] {
        assert_eq!(parse(&write(&beats)).unwrap(), beats);
    }
}

#[test]
fn an_error_points_to_the_bad_line_even_after_comments_and_blank_lines() {
    for bad in
        ["tempo 120", "FIRST 3", "bpm 0.999", "bpm 1000.1", "bpm", "bpm 120 121", "bpm 1,2.3", "bpm NaN", "bpm inf"]
    {
        let error = parse(&format!("# title\r\n\r\nfirst 1\r\n{bad}")).unwrap_err();
        assert!(error.split(|c: char| !c.is_ascii_digit()).any(|n| n == "4"), "{bad}: {error}");
        assert!(error.contains(' '), "{bad}: {error}");
    }
    for text in [
        "",
        "# bpm 120",
        "first 1",
        "bpm 125",
        "bpm 1\nBPM 2\nfirst 0",
        "bpm 100\nfirst -1",
        "bpm 100\nfirst NaN",
        "bpm 100\nfirst inf",
    ] {
        assert!(!parse(text).unwrap_err().trim().is_empty(), "{text}");
    }
}

#[test]
fn columns_wait_for_the_decoder_and_remember_frames_between_small_budgets() {
    let (mut writer, track) = Track::new(48000, Some(99_999));
    let mut shape = Shape::new();
    let mut frames = vec![[0.25, 0.5]; CHUNK];
    frames[0][1] = 0.125;
    frames[COLUMN as usize - 1][0] = 0.75;
    writer.push(&frames[..CHUNK - 1]).unwrap();
    assert_eq!(shape.update(&track, u64::MAX), 0);
    assert_eq!(shape.between(0.0, 10.0), SILENCE);
    writer.push(&frames[CHUNK - 1..]).unwrap();
    assert_eq!(shape.update(&track, 0), 0);
    assert_eq!(shape.update(&track, COLUMN - 1), COLUMN - 1);
    assert!(shape.columns().is_empty());
    assert_eq!(shape.update(&track, 1), 1);
    assert_eq!(shape.columns(), [[0.125, 0.75]]);
    assert_eq!(shape.update(&track, CHUNK as u64), CHUNK as u64 - COLUMN);
    assert_eq!(shape.update(&track, 1), 0);
    writer.push(&[[-0.75, -0.5], [-0.25, -0.875]]).unwrap();
    writer.finish();
    assert_eq!(shape.update(&track, 1), 1);
    assert_eq!(shape.columns().len(), CHUNK / COLUMN as usize);
    assert_eq!(shape.update(&track, u64::MAX), 1);
    assert_eq!(shape.columns().last(), Some(&[-0.875, -0.25]));
    assert_eq!(shape.update(&track, 42), 0);
    assert_eq!(shape.between(CHUNK as f64, CHUNK as f64 + 2.0), [-0.875, -0.25]);
}

#[test]
fn a_range_uses_both_sides_of_every_column_it_crosses() {
    let mut shape = Shape::default();
    let width = COLUMN as usize;
    let mut frames = vec![SILENCE; 257 * width];
    for (i, chunk) in frames.chunks_exact_mut(width).enumerate() {
        let peak = ((i * 37) % 257) as f32 / 256.0;
        chunk[0][i % 2] = -peak;
        chunk[width - 1][1 - i % 2] = 1.0 - peak;
    }
    let track = Track::from_frames(44100, &frames);
    assert_eq!(shape.update(&track, u64::MAX), frames.len() as u64);
    for start in 0..257 {
        let mut expected = SILENCE;
        for end in start..257 {
            let chunk = &frames[end * width..(end + 1) * width];
            for &n in chunk.iter().flatten() {
                expected = [expected[0].min(n), expected[1].max(n)];
            }
            let from = (start * width) as f64 + 7.5;
            let to = (end * width) as f64 + 24.5;
            assert_eq!(shape.between(from, to), expected, "{start} through {end}");
        }
    }
    assert_eq!(shape.between(-512.0, -1.0), SILENCE);
    assert_eq!(shape.between(1e8, 2e8), SILENCE);
}

#[test]
fn empty_and_one_frame_tracks_need_no_padding() {
    for frames in [&[][..], &[[0.5, 0.125]][..]] {
        let mut shape = Shape::new();
        let track = Track::from_frames(48000, frames);
        assert_eq!(shape.update(&track, 1), frames.len() as u64);
        assert_eq!(shape.columns().len(), frames.len());
        assert_eq!(shape.between(0.0, 1.0), if frames.is_empty() { SILENCE } else { [0.125, 0.5] });
    }
}

#[test]
fn a_three_hour_track_only_draws_the_requested_piece() {
    let frames = 3 * 3600 * 48000;
    let piece = vec![[0.125, -0.5]; CHUNK];
    let track = Track::repeating(48000, &piece, frames / CHUNK);
    let mut shape = Shape::new();
    assert_eq!(shape.update(&track, 3 * COLUMN + 10), 3 * COLUMN + 10);
    assert_eq!(shape.columns(), [[-0.5, 0.125]; 3]);
    assert_eq!(shape.between(0.0, frames as f64), [-0.5, 0.125]);
    assert_eq!(shape.between(1_000_000.0, frames as f64), SILENCE);
}

/// Mock deck implementing rules 27-29 for testing the window's O-key decision across real press wait delays.
struct LoopPressDeck {
    frame: u64,
    mark: Option<u64>,
    looping: Option<Loop>,
    pending: VecDeque<Stamped>,
}

impl LoopPressDeck {
    fn new() -> Self {
        Self { frame: 0, mark: None, looping: None, pending: VecDeque::new() }
    }
}

impl Deck for LoopPressDeck {
    fn press(&mut self, stamp: Stamped) -> Result<(), Stamped> {
        self.pending.push_back(stamp);
        Ok(())
    }

    fn render(&mut self, out: &mut [Frame]) {
        for slot in out.iter_mut() {
            while let Some(front) = self.pending.front() {
                if front.at <= self.frame {
                    let s = self.pending.pop_front().unwrap();
                    match s.press {
                        Press::LoopIn if self.looping.is_none() => {
                            self.mark = Some(48_000);
                        }
                        Press::LoopOut if self.looping.is_none() => {
                            if let Some(start) = self.mark {
                                self.looping = Some(Loop { start, length: 24_000.0 });
                            }
                        }
                        Press::LoopExit => {
                            self.looping = None;
                            self.mark = None;
                        }
                        _ => {}
                    }
                } else {
                    break;
                }
            }
            *slot = SILENCE;
            self.frame += 1;
        }
    }

    fn status(&self) -> Status {
        Status {
            frame: self.frame,
            state: State::Playing,
            track: 1,
            position: self.frame as f64,
            mark: self.mark,
            looping: self.looping,
            ..Status::default()
        }
    }

    fn take_back(&mut self) -> Option<Loaded> {
        None
    }

    fn set_rate(&mut self, _rate: u32) {}
}

#[test]
fn pressing_o_twice_within_press_wait_never_turns_loop_on_and_off_again() {
    let rate = 48_000u32;
    let block = 240usize; // 5 ms
    let block_ns = 5_000_000u64;
    let card_delay = 10_000_000u64;
    let (mut remote, mut player) = connect(LoopPressDeck::new(), rate);
    let mut input = DeckInput::<u32>::new();
    let mut out = [SILENCE; 240];
    let mut now = 100_000_000u64;

    // Warm up the clock (fixed delay = 10 ms card + 5 ms block + 1 ms = 16 ms).
    for _ in 0..6 {
        player.fill(&mut out, Some(now + card_delay), || now);
        now += block_ns;
    }

    // Press I to mark Loop in, then wait for it to take effect.
    let rep = remote.report(now);
    let (_, press) = input.handle_key_with_report(34, Some(Key::I), true, false, true, &rep);
    assert!(matches!(press, Some(Press::LoopIn)));
    remote.press(press.unwrap(), now);
    let _ = input.handle_key_with_report(34, Some(Key::I), false, false, true, &rep);
    for _ in 0..6 {
        player.fill(&mut out, Some(now + card_delay), || now);
        now += block_ns;
    }
    assert_eq!(remote.report(now).status.mark, Some(48_000));
    assert_eq!(remote.report(now).status.looping, None);

    // Press O TWICE within 2 ms (well inside the 16 ms wait of the press) using keyboard and mouse.
    let rep1 = remote.report(now);
    let (_, p1) = input.handle_key_with_report(31, Some(Key::O), true, false, true, &rep1);
    assert!(matches!(p1, Some(Press::LoopOut)));
    remote.press(p1.unwrap(), now);
    let _ = input.handle_key_with_report(31, Some(Key::O), false, false, true, &rep1);

    let rep2 = remote.report(now + 2_000_000);
    let p2 = input.handle_left_mouse_with_report(true, Some(MouseTarget::LoopOut), &rep2);
    // Must STILL be LoopOut, NOT LoopExit!
    assert!(matches!(p2, Some(Press::LoopOut)));
    remote.press(p2.unwrap(), now + 2_000_000);
    assert!(input.handle_left_mouse_with_report(false, Some(MouseTarget::LoopOut), &rep2).is_none());

    // Run until both presses take effect: loop MUST be ON (second LoopOut was ignored by rule 28).
    for _ in 0..8 {
        player.fill(&mut out, Some(now + card_delay), || now);
        now += block_ns;
    }
    assert_eq!(remote.report(now).status.looping, Some(Loop { start: 48_000, length: 24_000.0 }));

    // Now press O TWICE within 2 ms while the loop IS on: both must emit LoopExit, and the loop ends cleanly.
    let rep3 = remote.report(now);
    let (_, p3) = input.handle_key_with_report(31, Some(Key::O), true, false, true, &rep3);
    assert!(matches!(p3, Some(Press::LoopExit)));
    remote.press(p3.unwrap(), now);
    let _ = input.handle_key_with_report(31, Some(Key::O), false, false, true, &rep3);

    let rep4 = remote.report(now + 2_000_000);
    let (_, p4) = input.handle_key_with_report(31, Some(Key::O), true, false, true, &rep4);
    assert!(matches!(p4, Some(Press::LoopExit)));
    remote.press(p4.unwrap(), now + 2_000_000);
    let _ = input.handle_key_with_report(31, Some(Key::O), false, false, true, &rep4);

    for _ in 0..8 {
        player.fill(&mut out, Some(now + card_delay), || now);
        now += block_ns;
    }
    let after_exit = remote.report(now);
    assert_eq!(after_exit.status.looping, None);
    assert_eq!(after_exit.status.mark, None);

    // Direct helper check and mouse LoopIn on down only.
    assert!(matches!(loop_out_or_exit(&Report::default()), Press::LoopOut));
    let mut on_rep = Report::default();
    on_rep.status.looping = Some(Loop { start: 0, length: 24_000.0 });
    assert!(matches!(loop_out_or_exit(&on_rep), Press::LoopExit));
    assert!(matches!(
        input.handle_left_mouse_with_report(true, Some(MouseTarget::LoopIn), &on_rep),
        Some(Press::LoopIn)
    ));
    assert!(input.handle_left_mouse_with_report(false, Some(MouseTarget::LoopIn), &on_rep).is_none());
    let _ = block;
}

#[test]
fn loop_keys_ignore_repeats_and_clear_on_focus_lost() {
    let mut b = Buttons::new();
    let rep = Report::default();
    assert!(matches!(b.down_for(Key::I, &rep), Some(Press::LoopIn)));
    assert!(b.down_for(Key::I, &rep).is_none());
    assert!(matches!(b.down_for(Key::O, &rep), Some(Press::LoopOut)));
    assert!(b.down_for(Key::O, &rep).is_none());
    assert!(b.focus_lost().is_none());
    assert!(matches!(b.down_for(Key::I, &rep), Some(Press::LoopIn)));
    assert!(matches!(b.down_for(Key::O, &rep), Some(Press::LoopOut)));
}

#[test]
fn loop_length_formats_beats_and_milliseconds_for_steady_live_and_missing_beats() {
    let rate = 48_000u32;
    let steady = Beats::steady(120.0, 0.5, rate, rate as u64 * 60);
    let one_beat = Loop { start: 24_000, length: 24_000.0 };
    assert!((loop_length_beats(one_beat, &steady).unwrap() - 1.0).abs() < 1e-9);
    assert_eq!(format_loop_info(None, Some(one_beat), rate, &steady), "Loop: 1 beat (500.0 ms)");

    let four_beats = Loop { start: 24_000, length: 96_000.0 };
    assert_eq!(format_loop_info(None, Some(four_beats), rate, &steady), "Loop: 4 beats (2000.0 ms)");

    let odd = Loop { start: 24_000, length: 30_000.0 };
    assert_eq!(format_loop_info(None, Some(odd), rate, &steady), "Loop: 1.25 beats (625.0 ms)");

    // Live drums with unequal gaps: 20000 then 30000 frames -> loop spanning both is still 2 beats.
    let live_beats = Beats::new([10_000.0, 30_000.0, 60_000.0]);
    let live_loop = Loop { start: 10_000, length: 50_000.0 };
    assert!((loop_length_beats(live_loop, &live_beats).unwrap() - 2.0).abs() < 1e-9);
    assert_eq!(format_loop_info(None, Some(live_loop), rate, &live_beats), "Loop: 2 beats (1041.7 ms)");

    // No beat grid, marked start only, and off.
    let empty = Beats::default();
    assert_eq!(loop_length_beats(one_beat, &empty), None);
    assert_eq!(format_loop_info(None, Some(one_beat), rate, &empty), "Loop: no beats (500.0 ms)");
    assert_eq!(format_loop_info(Some(24_000), None, rate, &steady), "Loop in: 00:00.500 (press O for Loop out)");
    assert_eq!(format_loop_info(None, None, rate, &steady), "Loop: off");
}

#[test]
fn overload_log_and_timeline_sort_events_chronologically() {
    let origin = 1_000_000_000u64;
    let log = OverloadLog::new();
    log.record(origin + 42_000_000);
    log.record(origin + 15_000_000);
    assert_eq!(log.count(), 2);

    let mut tl = Timeline::new(origin);
    tl.mark(origin + 10_000_000, "sound started");
    tl.mark(origin + 50_000_000, "window made");
    tl.extend_late(&[LateEvent {
        when: origin + 20_000_000,
        count: 4,
        kind: LateKind::LeftOut,
        took_ns: 120_000,
        frames: 128,
    }]);

    let text = tl.format(&log.timestamps());
    let i_start = text.find("sound started").unwrap();
    let i_ov1 = text.find("MAC OVERLOAD #2").unwrap();
    let i_late = text.find("LATE left-out x4").unwrap();
    let i_ov2 = text.find("MAC OVERLOAD #1").unwrap();
    let i_win = text.find("window made").unwrap();
    assert!(i_start < i_ov1 && i_ov1 < i_late && i_late < i_ov2 && i_ov2 < i_win, "{text}");
    let _ = Arc::new(Beats::default());
}

#[test]
fn tempo_keys_repeat_keep_exact_tenths_clamp_and_reset_to_zero() {
    let mut input = DeckInput::<u32>::new();
    let rep = Report::default();

    // Repeat before initial key-down (held before focus) is ignored.
    let (consumed, press) = input.handle_key_with_report(126, Some(Key::TempoUp), true, true, true, &rep);
    assert!(consumed && press.is_none());
    assert_eq!(input.tempo_tenths(), 0);

    // Initial key-down + 9 repeats of +0.1% -> +1.0% (+10 tenths).
    let (c, p) = input.handle_key_with_report(126, Some(Key::TempoUp), true, false, true, &rep);
    assert!(c && matches!(p, Some(Press::Tempo(v)) if (v - 0.001).abs() < 1e-12));
    for _ in 0..9 {
        let (c, p) = input.handle_key_with_report(126, Some(Key::TempoUp), true, true, true, &rep);
        assert!(c && p.is_some());
    }
    assert_eq!(input.tempo_tenths(), 10);

    // Shift pressed mid-hold switches repeat to +1.0%, 3 times -> +4.0% (+40 tenths).
    for _ in 0..3 {
        let (_, p) = input.handle_key_with_report(126, Some(Key::TempoUpBig), true, true, true, &rep);
        assert!(p.is_some());
    }
    assert_eq!(input.tempo_tenths(), 40);
    assert_eq!(input.tempo(), 0.04);

    // Step back down by 1% four times -> exact 0.0 (bit-exact positive zero).
    let _ = input.handle_key_with_report(126, Some(Key::TempoUp), false, false, true, &rep);
    for _ in 0..4 {
        let p = input.handle_left_mouse_with_report(true, Some(MouseTarget::TempoDownBig), &rep);
        assert!(p.is_some());
    }
    assert_eq!(input.tempo_tenths(), 0);
    assert_eq!(input.tempo().to_bits(), 0.0_f64.to_bits());

    // Clamp at +16.0% and -16.0%, and R / mouse Reset brings it back to exact 0.0.
    for _ in 0..25 {
        let _ = input.handle_left_mouse_with_report(true, Some(MouseTarget::TempoUpBig), &rep);
    }
    assert_eq!(input.tempo_tenths(), MAX_TEMPO_TENTHS);
    assert_eq!(input.tempo(), 0.16);

    let (_, p) = input.handle_key_with_report(15, Some(Key::R), true, false, true, &rep);
    assert!(matches!(p, Some(Press::Tempo(v)) if v.to_bits() == 0.0_f64.to_bits()));
    // Repeating R while held does nothing.
    assert!(input.handle_key_with_report(15, Some(Key::R), true, true, true, &rep).1.is_none());
    let _ = input.handle_key_with_report(15, Some(Key::R), false, false, true, &rep);

    for _ in 0..25 {
        let _ = input.handle_left_mouse_with_report(true, Some(MouseTarget::TempoDownBig), &rep);
    }
    assert_eq!(input.tempo_tenths(), -MAX_TEMPO_TENTHS);
    assert_eq!(input.tempo(), -0.16);
    let p = input.handle_left_mouse_with_report(true, Some(MouseTarget::TempoReset), &rep);
    assert!(matches!(p, Some(Press::Tempo(v)) if v.to_bits() == 0.0_f64.to_bits()));
    assert_eq!(tenths_to_tempo(0).to_bits(), 0.0_f64.to_bits());

    // Key lock toggles via K (no repeat) and via mouse button on down only, staying in sync.
    assert!(input.key_lock());
    let (_, p) = input.handle_key_with_report(40, Some(Key::K), true, false, true, &rep);
    assert!(matches!(p, Some(Press::KeyLock(false))));
    assert!(!input.key_lock());
    assert!(input.handle_key_with_report(40, Some(Key::K), true, true, true, &rep).1.is_none());
    let _ = input.handle_key_with_report(40, Some(Key::K), false, false, true, &rep);
    let p = input.handle_left_mouse_with_report(true, Some(MouseTarget::KeyLock), &rep);
    assert!(matches!(p, Some(Press::KeyLock(true))));
    assert!(input.handle_left_mouse_with_report(false, Some(MouseTarget::KeyLock), &rep).is_none());
    assert!(input.key_lock());
}

#[test]
fn key_lock_starts_on_and_keeps_the_button_setting_across_loads() {
    let mut deck = make_engine(48_000);
    let mut buttons = Buttons::new();
    assert!(deck.status().key_lock);
    for (i, expected) in [true, false, true].into_iter().enumerate() {
        let at = deck.status().frame;
        if i > 0 {
            deck.press(Stamped { press: buttons.toggle_key_lock(), at, heard: at }).unwrap();
        }
        let loaded = Loaded { track: Track::from_frames(48_000, &[SILENCE; 512]), beats: Arc::default() };
        deck.press(Stamped { press: Press::Load(loaded), at, heard: at }).unwrap();
        deck.render(&mut [SILENCE; 128]);
        assert_eq!(deck.status().track, (i + 1) as u64);
        assert_eq!(deck.status().key_lock, expected);
        assert_eq!(buttons.key_lock(), expected);
    }
}

#[test]
fn effective_bpm_and_tempo_formatting_survive_steady_live_missing_and_frozen_beats() {
    let rate = 48_000u32;
    let steady = Beats::steady(120.0, 0.5, rate, rate as u64 * 60);

    assert_eq!(format_tempo_percent(0.0), "0.0%");
    assert_eq!(format_tempo_percent(-0.0), "0.0%");
    assert_eq!(format_tempo_percent(0.04), "+4.0%");
    assert_eq!(format_tempo_percent(-0.123), "-12.3%");
    assert_eq!(format_tempo_percent(f64::NAN), "0.0%");

    let bpm = effective_bpm_at(48_000.0, rate, 0.04, &steady).unwrap();
    assert!((bpm - 124.8).abs() < 1e-6, "got {bpm}");
    assert_eq!(format_tempo_info(0.04, true, Some(bpm)), "Tempo: +4.0% | BPM: 124.8 | Key lock: On");

    // Live drums: first gap 24000 (120 BPM), second gap 20000 (144 BPM).
    let live = Beats::new([0.0, 24_000.0, 44_000.0]);
    assert!((effective_bpm_at(12_000.0, rate, 0.0, &live).unwrap() - 120.0).abs() < 1e-6);
    assert!((effective_bpm_at(30_000.0, rate, 0.0, &live).unwrap() - 144.0).abs() < 1e-6);
    // Past the last beat uses the last gap cleanly.
    assert!((effective_bpm_at(999_000.0, rate, 0.0, &live).unwrap() - 144.0).abs() < 1e-6);

    // Missing, single-beat, frozen (sub-frame gap), and NaN inputs never panic or produce bad numbers.
    assert_eq!(effective_bpm_at(10_000.0, rate, 0.0, &Beats::default()), None);
    assert_eq!(effective_bpm_at(10_000.0, rate, 0.0, &Beats::new([1000.0])), None);
    assert_eq!(effective_bpm_at(10_000.0, rate, 0.0, &Beats::new([1000.0, 1000.25])), None);
    assert_eq!(effective_bpm_at(f64::NAN, rate, 0.0, &steady), None);
    assert_eq!(effective_bpm_at(10_000.0, 0, 0.0, &steady), None);
    assert_eq!(format_tempo_info(0.0, false, None), "Tempo: 0.0% | BPM: -- | Key lock: Off");

    // Key lock works in the window.
    assert!(KEY_LOCK_STRETCH.is_some());
    let deck = make_engine(48_000);
    assert_eq!(deck.status().state, State::Empty);
}

#[test]
fn wheel_drag_keeps_fractional_points_supports_both_modes_and_releases_once() {
    let mut drag = WheelDrag::new();
    assert!(!drag.is_active());
    assert!(drag.move_to(100.0).is_none());
    assert!(drag.release().is_none());

    // Waveform 1:1 mode on an 800-point wide detail waveform (8.0 s -> 0.01 s/pt).
    // Dragging left by 12.25 points moves forward by +0.1225 s so the drawing stays under the finger.
    let s0 = drag.start(400.0, 800.0, WheelMode::Waveform);
    assert_eq!((s0.touch, s0.gone, s0.on), (1, 0.0, true));
    let s1 = drag.move_to(387.75).unwrap();
    assert_eq!(s1.touch, 1);
    assert!(s1.on);
    assert!((s1.gone - 0.1225).abs() < 1e-12, "got {}", s1.gone);

    // Dragging right by 50.5 points from anchor pulls backwards by -0.505 s.
    let s2 = drag.move_to(450.5).unwrap();
    assert!((s2.gone + 0.505).abs() < 1e-12, "got {}", s2.gone);

    // Release carries the last total and fires only once (a second release after focus loss/leave does nothing).
    let rel = drag.release().unwrap();
    assert_eq!(rel.touch, 1);
    assert!(!rel.on);
    assert!((rel.gone + 0.505).abs() < 1e-12);
    assert!(drag.release().is_none());
    assert!(drag.move_to(500.0).is_none());

    // Fixed CDJ mode: 400 points = 1.8 s of music, regardless of waveform width.
    let t0 = drag.start(500.0, 1200.0, WheelMode::FixedCdj);
    assert_eq!(t0.touch, 2);
    let t1 = drag.move_to(100.0).unwrap(); // -400 points -> +1.8 s
    assert!((t1.gone - 1.8).abs() < 1e-12, "got {}", t1.gone);
    let t_rel = drag.release().unwrap();
    assert_eq!(t_rel.touch, 2);
    assert!(!t_rel.on);
    assert!((t_rel.gone - 1.8).abs() < 1e-12);

    // Key W and on-screen Wheel button stay in sync without repeating.
    let mut input = DeckInput::<u32>::new();
    let rep = Report::default();
    assert_eq!(input.wheel_mode(), WheelMode::Waveform);
    let (consumed, press) = input.handle_key_with_report(13, Some(Key::W), true, false, true, &rep);
    assert!(consumed && press.is_none());
    assert_eq!(input.wheel_mode(), WheelMode::FixedCdj);
    // OS repeat on W does not flip it back.
    let _ = input.handle_key_with_report(13, Some(Key::W), true, true, true, &rep);
    assert_eq!(input.wheel_mode(), WheelMode::FixedCdj);
    let _ = input.handle_key_with_report(13, Some(Key::W), false, false, true, &rep);
    assert!(input.handle_left_mouse_with_report(true, Some(MouseTarget::WheelMode), &rep).is_none());
    assert_eq!(input.wheel_mode(), WheelMode::Waveform);
}

#[test]
fn wheel_pointer_events_ignore_non_drag_moves_keep_drag_outside_window_and_use_release_time() {
    let mut drag = WheelDrag::new();
    let ms = 1_000_000u64;

    // Touch down at x = 400.0 on an 800-pt waveform (0.01 s/pt) at t = 100 ms.
    let (down, down_t) = drag
        .handle_event(WheelPointerEvent::Down { x: 400.0, width: 800.0, mode: WheelMode::Waveform, when: 100 * ms })
        .unwrap();
    assert_eq!((down.touch, down.gone, down.on, down_t), (1, 0.0, true, 100 * ms));

    // Real drag move at t = 108 ms emits a movement with its own event timestamp.
    let (m1, t1) = drag
        .handle_event(WheelPointerEvent::Moved { x: 390.0, kind: PointerMoveKind::DragOrMove, when: 108 * ms })
        .unwrap();
    assert_eq!((m1.touch, m1.on, t1), (1, true, 108 * ms));
    assert!((m1.gone - 0.1).abs() < 1e-12);

    // Leaving the window while the button is still down must NOT release the drag.
    assert!(drag.handle_event(WheelPointerEvent::LeftWindow).is_none());
    assert!(drag.is_active());

    // Drag continues outside the window at t = 116 ms.
    let (m2, t2) = drag
        .handle_event(WheelPointerEvent::Moved { x: -10.0, kind: PointerMoveKind::DragOrMove, when: 116 * ms })
        .unwrap();
    assert_eq!((m2.touch, m2.on, t2), (1, true, 116 * ms));
    assert!((m2.gone - 4.1).abs() < 1e-12);

    // Scroll, right click, or gesture CursorMoved mid-drag (with "now" = 130 ms) must emit nothing.
    assert!(
        drag.handle_event(WheelPointerEvent::Moved { x: -20.0, kind: PointerMoveKind::Other, when: 130 * ms })
            .is_none()
    );
    assert!(drag.is_active());

    // winit sends CursorMoved during LeftMouseUp BEFORE MouseInput(Released). It must NOT emit a movement
    // (even if handler "now" is 135 ms), and then Up must release with the final x and LeftMouseUp's timestamp (120 ms).
    assert!(
        drag.handle_event(WheelPointerEvent::Moved { x: -15.5, kind: PointerMoveKind::LeftRelease, when: 135 * ms })
            .is_none()
    );
    let (up, up_t) = drag.handle_event(WheelPointerEvent::Up { x: Some(-15.5), when: 120 * ms }).unwrap();
    assert_eq!((up.touch, up.on, up_t), (1, false, 120 * ms));
    assert!((up.gone - 4.155).abs() < 1e-12, "got {}", up.gone);
    assert!(!drag.is_active());

    // Focus loss and window close still release an active drag cleanly.
    let _ = drag
        .handle_event(WheelPointerEvent::Down { x: 200.0, width: 800.0, mode: WheelMode::Waveform, when: 200 * ms })
        .unwrap();
    let (rel_f, tf) = drag.handle_event(WheelPointerEvent::FocusLost { when: 210 * ms }).unwrap();
    assert_eq!((rel_f.touch, rel_f.on, tf), (2, false, 210 * ms));
    assert!(!drag.is_active());

    let _ = drag
        .handle_event(WheelPointerEvent::Down { x: 200.0, width: 800.0, mode: WheelMode::Waveform, when: 300 * ms })
        .unwrap();
    let (rel_c, tc) = drag.handle_event(WheelPointerEvent::WindowClosed { when: 310 * ms }).unwrap();
    assert_eq!((rel_c.touch, rel_c.on, tc), (3, false, 310 * ms));
    assert!(!drag.is_active());
}

#[test]
fn pending_beats_keeps_engine_beats_until_pause_and_load() {
    let old_beats = Arc::new(Beats::steady(120.0, 0.0, 48_000, 48_000 * 60));
    let new_beats = Arc::new(Beats::steady(60.0, 0.0, 48_000, 48_000 * 60));
    let mut active = Arc::clone(&old_beats);
    let mut pending = PendingBeats::default();

    // Save during playback: active beats stay the old ones while playing.
    pending.queue_for_pause(Arc::clone(&new_beats));
    assert!(pending.take_ready_for_pause(State::Playing).is_none());
    assert!(pending.take_loaded(1, true).is_none());
    assert_eq!(active.places(), old_beats.places());

    // Once paused, beats are sent to the engine, but active beats still wait until the engine loads track 2.
    let to_send = pending.take_ready_for_pause(State::Paused).unwrap();
    pending.mark_sent(2, to_send);
    assert!(pending.take_loaded(1, true).is_none());
    assert_eq!(active.places(), old_beats.places());

    // Once the engine reports track 2, active beats switch over.
    active = pending.take_loaded(2, true).unwrap();
    assert_eq!(active.places(), new_beats.places());
}

#[test]
fn silence_probe_reserves_for_long_runs_and_narrow_loop_labels_stay_in_order() {
    // A 30-minute run at 48 kHz / 128 frames needs 675,000 callbacks; capacity must exceed that with headroom.
    let cap_30m = silence_probe_capacity(1800.0, 48_000, Some(128));
    assert!(cap_30m >= 675_000 * 2, "got {cap_30m}");
    assert!(silence_probe_capacity(5.0, 48_000, Some(128)) >= 4096);

    // Narrow loops put IN left of its line and OUT right of its line; wide loops keep them inside.
    assert!(loop_labels_outside(100.0, 102.0));
    assert!(loop_labels_outside(100.0, 140.0));
    assert!(!loop_labels_outside(100.0, 200.0));
}

#[test]
fn mouse_and_key_o_keep_first_decision_until_press_is_heard() {
    let mut input = DeckInput::<u32>::new();
    let ms = 1_000_000u64;
    let loop_on = Some(Loop { start: 24_000, length: 24_000.0 });

    // First click with mouse at 21 ms while no loop is on -> LoopOut, locked until 37 ms.
    let mut rep1 = Report { now: 21 * ms, delay: 0.016, ..Default::default() };
    rep1.status.track = 1;
    assert!(matches!(
        input.handle_left_mouse_with_report(true, Some(MouseTarget::LoopOut), &rep1),
        Some(Press::LoopOut)
    ));
    let _ = input.handle_left_mouse_with_report(false, Some(MouseTarget::LoopOut), &rep1);

    // Second click 6 ms later after card already rendered the loop -> still LoopOut!
    let mut rep2 = Report { now: 27 * ms, delay: 0.016, ..Default::default() };
    rep2.status.track = 1;
    rep2.status.looping = loop_on;
    assert!(matches!(
        input.handle_left_mouse_with_report(true, Some(MouseTarget::LoopOut), &rep2),
        Some(Press::LoopOut)
    ));
    let _ = input.handle_left_mouse_with_report(false, Some(MouseTarget::LoopOut), &rep2);

    // Keyboard O during the same wait also keeps LoopOut.
    let (_, p) = input.handle_key_with_report(31, Some(Key::O), true, false, true, &rep2);
    assert!(matches!(p, Some(Press::LoopOut)));
    let _ = input.handle_key_with_report(31, Some(Key::O), false, false, true, &rep2);

    // Once the first press is heard (at 37 ms), O decides Exit and holds Exit until 53 ms.
    let mut rep3 = Report { now: 37 * ms, delay: 0.016, ..Default::default() };
    rep3.status.track = 1;
    rep3.status.looping = loop_on;
    assert!(matches!(
        input.handle_left_mouse_with_report(true, Some(MouseTarget::LoopOut), &rep3),
        Some(Press::LoopExit)
    ));
    let mut rep4 = Report { now: 43 * ms, delay: 0.016, ..Default::default() };
    rep4.status.track = 1;
    rep4.status.looping = None;
    assert!(matches!(
        input.handle_left_mouse_with_report(true, Some(MouseTarget::LoopOut), &rep4),
        Some(Press::LoopExit)
    ));
}

const MS: u64 = 1_000_000;

/// A drag on a waveform of 800 points that shows 8 s, so 1 point is 0.01 s. `moves` are the times in ms and the places.
fn drag_and_let_go(moves: &[(u64, f64)], end: WheelPointerEvent) -> (deck_app::helpers::HandSample, WheelDrag) {
    let mut drag = WheelDrag::new();
    drag.handle_event(WheelPointerEvent::Down { x: 400.0, width: 800.0, mode: WheelMode::Waveform, when: 100 * MS });
    for &(ms, x) in moves {
        drag.handle_event(WheelPointerEvent::Moved { x, kind: PointerMoveKind::DragOrMove, when: ms * MS });
    }
    let (sample, _) = drag.handle_event(end).unwrap();
    assert!(!sample.on);
    (sample, drag)
}

#[test]
fn a_push_has_the_speed_of_the_last_40_ms() {
    // Slowly to the right for 80 ms, then 5 points each 8 ms to the left: 6.25 times normal speed, forwards.
    let mut moves: Vec<(u64, f64)> = (1..=10).map(|i| (100 + 8 * i, 400.0 + i as f64)).collect();
    moves.extend((1..=6).map(|i| (180 + 8 * i, 410.0 - 5.0 * i as f64)));
    for lifts in [1, 8, 15] {
        let (sample, _) = drag_and_let_go(&moves, WheelPointerEvent::Up { x: None, when: (228 + lifts) * MS });
        let push = sample.push.unwrap();
        assert!((push.speed - 6.25).abs() < 1e-9, "{lifts}: {}", push.speed);
        assert_eq!(push.last_report, 228 * MS);
    }
}

#[test]
fn a_hand_that_stands_still_a_tap_and_a_lost_focus_push_nothing() {
    let speed = |sample: deck_app::helpers::HandSample| sample.push.map_or(0.0, |push| push.speed);
    let moves: Vec<(u64, f64)> = (1..=10).map(|i| (100 + 8 * i, 400.0 - 5.0 * i as f64)).collect();
    // Still for 60 ms, then the finger leaves.
    let (sample, _) = drag_and_let_go(&moves, WheelPointerEvent::Up { x: None, when: 240 * MS });
    assert_eq!(speed(sample), 0.0);
    let (sample, _) = drag_and_let_go(&[], WheelPointerEvent::Up { x: None, when: 130 * MS });
    assert_eq!(speed(sample), 0.0);
    let (sample, _) = drag_and_let_go(&moves, WheelPointerEvent::FocusLost { when: 181 * MS });
    assert!(sample.push.is_none());
}

#[test]
fn the_window_keeps_the_smallest_step_of_all_drags() {
    let moves = [(108, 398.0), (116, 397.75), (124, 397.75), (132, 390.0)];
    let (_, mut drag) = drag_and_let_go(&moves, WheelPointerEvent::Up { x: None, when: 140 * MS });
    assert_eq!(drag.smallest_step(), Some(0.25));
    drag.handle_event(WheelPointerEvent::Down { x: 100.0, width: 800.0, mode: WheelMode::Waveform, when: 200 * MS });
    drag.handle_event(WheelPointerEvent::Moved { x: 99.0, kind: PointerMoveKind::DragOrMove, when: 208 * MS });
    assert_eq!(drag.smallest_step(), Some(0.25));
    assert_eq!(WheelDrag::new().smallest_step(), None);
}

#[test]
fn the_key_and_the_button_change_the_same_weight() {
    let mut input = DeckInput::<u32>::new();
    assert_eq!(input.disc_weight(), Weight::Middle);
    assert!(input.handle_logical_key(Key::V, true).is_none());
    assert_eq!(input.disc_weight(), Weight::Heavy);
    assert!(input.handle_logical_key(Key::V, false).is_none());
    assert!(input.handle_left_mouse(true, Some(MouseTarget::DiscWeight)).is_none());
    assert_eq!(input.disc_weight(), Weight::Off);
    assert!(input.handle_left_mouse(false, None).is_none());
    assert_eq!(input.disc_weight(), Weight::Off);
}

/// The speeds of the push after a drag. `speed` is the speed of the finger at each moment in ms, in normal speeds, and it
/// leaves after `leaves` ms. The trackpad looks each `every` ms, and reports a place in steps of `step` points when it has
/// changed. It begins to look at 32 different moments, and this gives back the lowest and the highest speed of them.
fn finger(speed: impl Fn(f64) -> f64, leaves: f64, every: f64, step: f64) -> (f64, f64) {
    let speeds = (0..32).map(|phase| {
        let (mut moves, mut gone, mut shown, mut next) = (Vec::new(), 0.0, 0.0, every * f64::from(phase) / 32.0);
        for tenth in 1..=(leaves * 10.0) as u64 {
            gone += speed(tenth as f64 / 10.0) * 0.01;
            if tenth as f64 / 10.0 >= next {
                next += every;
                let place = (gone / step).round() * step;
                if place != shown {
                    shown = place;
                    moves.push((tenth, place));
                }
            }
        }
        let mut drag = WheelDrag::new();
        drag.handle_event(WheelPointerEvent::Down { x: 400.0, width: 800.0, mode: WheelMode::Waveform, when: 0 });
        for (tenth, place) in moves {
            let kind = PointerMoveKind::DragOrMove;
            drag.handle_event(WheelPointerEvent::Moved { x: 400.0 - place, kind, when: tenth * MS / 10 });
        }
        let up = WheelPointerEvent::Up { x: None, when: (leaves * 10.0) as u64 * MS / 10 };
        drag.handle_event(up).unwrap().0.push.unwrap().speed
    });
    speeds.fold((f64::MAX, f64::MIN), |(low, high), speed| (low.min(speed), high.max(speed)))
}

/// Rule 70a, with the paths of real fingers, on trackpads that report at other times and in other steps.
#[test]
fn the_push_has_the_speed_that_the_finger_has_when_it_leaves() {
    for every in [8.0, 11.0, 16.7] {
        for step in [0.25, 1.0] {
            let path = format!("each {every} ms, {step} points");
            let rounding = if step == 1.0 { 1.1 } else { 0.3 };
            for fast in [3.0, 6.0, 10.0] {
                let (low, high) = finger(|_| fast, 200.0, every, step);
                assert!(low > fast - rounding && high < fast + rounding, "{path}, flick at {fast}: {low} to {high}");
            }
            // From 8 to 5 in the last 40 ms.
            let (low, high) = finger(|ms| 8.0 - 3.0 * ((ms - 160.0) / 40.0).max(0.0), 200.0, every, step);
            let wide = if step == 1.0 { 1.8 } else { 1.0 };
            assert!(low > 5.0 - wide && high < 5.0 + wide, "{path}, 8 to 5: {low} to {high}");
            // It holds the track, and then it flicks for only 30 ms.
            let (low, high) = finger(|ms| if ms > 200.0 { 5.0 } else { 0.0 }, 230.0, every, step);
            assert!(low > 3.0 && high < 6.0, "{path}, hold and flick: {low} to {high}");
            // From 6 to 0 in 40 ms, and then it rests.
            for rest in [0.0, 5.0, 10.0] {
                let (low, high) = finger(|ms| 6.0 * ((240.0 - ms) / 40.0).clamp(0.0, 1.0), 240.0 + rest, every, step);
                // With slow reports and no rest at all, the last one can come before the finger is slow.
                let most = if every > 16.0 && rest == 0.0 { 2.0 } else { 1.5 };
                assert!(low >= 0.0 && high < most, "{path}, stop and {rest} ms: {low} to {high}");
            }
            // From 6 to -6 in 12 ms. If it leaves before the trackpad has reported the way back, nobody can see that it
            // turned, so this is only sure after 10 ms with fast reports, and after 15 ms with all.
            for back in [10.0, 15.0] {
                if back == 15.0 || every == 8.0 {
                    let (_, high) = finger(|ms| 6.0 * ((206.0 - ms) / 6.0).clamp(-1.0, 1.0), 212.0 + back, every, step);
                    assert!(high < 0.5, "{path}, turns and leaves after {back} ms: {high}");
                }
            }
        }
    }
}
