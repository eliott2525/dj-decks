use deck_bench::guard;
use deck_bench::measure::{cents, click, kicks, noise, pitch};
use deck_bench::pretend::{Fault, Pretend};
use deck_bench::run::{Blocks, Script, run};
use deck_bench::tracks;
use deck_core::{Beats, CHUNK, Deck, Frame, Loaded, Press, SILENCE, Stamped, State, Status, Track};
use std::sync::Arc;
use std::time::{Duration, Instant};

const RATE: u32 = 48_000;

/// The spec includes 20 ms loops. Each lap starts the kick again, so
/// measure::kicks should find exactly one attack per lap.
#[test]
fn a_short_loop_has_one_kick_per_lap() {
    let lap = tracks::kicks(RATE, 960, &[0.0]);
    let found = kicks(&lap.repeat(10), RATE, 1.0);
    assert_eq!(found.len(), 10, "first kick {:?}", found.first());
    for (i, kick) in found.iter().enumerate() {
        assert!((kick.at - (960 * i) as f64).abs() <= 4.8, "{kick:?}");
    }
}

/// measure::kicks promises to catch doubles. The two attacks are each
/// 1 ms away from the expected beat, ten times the allowed error.
#[test]
fn two_kicks_do_not_make_one_on_time_kick_between_them() {
    let early = tracks::kicks(RATE, 12_000, &[1000.0]);
    let late = tracks::kicks(RATE, 12_000, &[1096.0]);
    let mix: Vec<Frame> = early.iter().zip(&late).map(|(a, b)| [a[0].midpoint(b[0]), a[1].midpoint(b[1])]).collect();
    let found = kicks(&mix, RATE, 1.0);
    assert_eq!(found.len(), 2, "{found:?}");
}

/// The spec allows 0.1 ms of beat error. Right is 20 frames late
/// (0.417 ms), so the recording cannot pass as one on-time kick.
#[test]
fn a_late_right_kick_cannot_hide_behind_the_left() {
    let mut sound = tracks::kicks(RATE, 12_000, &[1000.0]);
    for (frame, late) in sound.iter_mut().zip(tracks::kicks(RATE, 12_000, &[1020.0])) {
        frame[1] = late[1];
    }
    let found = kicks(&sound, RATE, 1.0);
    assert!(!matches!(&found[..], [one] if (one.at - 1000.0).abs() <= 4.8), "{found:?}");
}

/// Kick::db is zero for an unchanged kick. Stopping the recording
/// 20 ms into the kick leaves the level of every recorded sample intact.
#[test]
fn a_shorter_recording_does_not_turn_the_kick_down() {
    let sound = tracks::kicks(RATE, 12_000, &[1000.0]);
    let found = kicks(&sound[..1960], RATE, 1.0);
    assert_eq!(found.len(), 1);
    assert!(found[0].db.abs() < 0.1, "{found:?}");
}

fn jump(at: u64, to: u64) -> Vec<Frame> {
    let track = Track::from_frames(RATE, &tracks::low_notes(RATE, 48_000));
    let mut deck = Pretend::new(track, RATE, &[(at, to)], Fault::None);
    run(&mut deck, &Script::new(36_000), &Blocks::Same(256)).sound
}

/// Pretend::new promises a clean blend and exact sound from the jump.
/// Even just inside the track, the blend must cross frame zero smoothly.
#[test]
fn a_jump_near_the_start_does_not_click_during_the_blend() {
    let sound = jump(5000, 100);
    assert_eq!(sound[5000], tracks::low_notes(RATE, 101)[100]);
    let peak = click(&sound, RATE);
    assert!(peak.db < -80.0, "{peak:?}");
}

/// measure::click says cutting out a piece of a recording does not
/// create a click. This piece ends 4 ms after a clean 10 ms blend.
#[test]
fn ending_a_recording_after_a_clean_blend_does_not_make_a_click() {
    let sound = jump(24_000 - 192, 4321);
    let whole = click(&sound, RATE);
    let cut = click(&sound[..24_000], RATE);
    assert!(whole.db < -80.0 && cut.db < -80.0, "whole {whole:?}, cut {cut:?}");
}

/// measure::click promises that a slice of low_notes creates no click.
/// The spec permits changing blocks, including very short final blocks.
#[test]
fn five_clean_frames_do_not_click() {
    let music = tracks::low_notes(RATE, 4101);
    let peak = click(&music[4096..], RATE);
    assert!(peak.db < -80.0, "{peak:?}");
}

#[test]
fn a_quiet_click_survives_loud_music_at_a_block_boundary() {
    let mut music = tracks::low_notes(96_000, 48_000);
    let at = (2206..45_000).step_by(2206).find(|&i| music[i][1].abs() > 0.5).unwrap();
    music[at][1] += 0.0002;
    let peak = click(&music, 96_000);
    assert!(peak.db > -80.0 && peak.frame.abs_diff(at) <= 96, "{peak:?}, expected frame {at}");
}

/// The spec rejects bad values at every block size, including one.
/// A bad frame alone must not get the same click score as silence.
#[test]
fn one_bad_frame_is_not_silence() {
    let peak = click(&[[0.0, f32::NAN]], RATE);
    assert!(peak.db.is_nan() || peak.db >= -80.0, "{peak:?}");
}

/// Click::db measures what is above 3 kHz. A 2600 Hz tone multiplied
/// by eight raised cosines at 1 Hz has no component above 2608 Hz.
#[test]
fn a_tone_below_the_click_band_is_not_in_the_peak() {
    let mut sound = tracks::low_notes(RATE, 48_000);
    for (i, frame) in sound.iter_mut().enumerate() {
        let angle = std::f64::consts::TAU * i as f64 / f64::from(RATE);
        let gain = (0.5 - 0.5 * angle.cos()).powi(8);
        frame[0] += (0.01 * gain * (2600.0 * angle).sin()) as f32;
    }
    let peak = click(&sound, RATE);
    assert!(peak.db < -80.0, "{peak:?}");
}

/// A 100 ms pitch error in the middle returns to the original phase.
/// The noise measurement must still catch it even if the global pitch passes.
#[test]
fn noise_catches_a_wrong_note_that_returns_to_phase() {
    let mut sound = tracks::note(44_100, 88_200, 440.0, 1.0);
    sound[44_100..48_510].copy_from_slice(&tracks::note(44_100, 4410, 450.0, 1.0));
    let hz = pitch(&sound, 44_100).unwrap();
    let db = noise(&sound, 44_100).unwrap();
    assert!(cents(hz, 440.0).abs() > 1.0 || db > -90.0, "{hz} Hz, {db} dB");
}

/// Status::missing counts output frames that were silent because of the decoder.
/// During the blend only the new source is missing. The old one still makes sound.
#[test]
fn missing_counts_silent_frames_in_a_blend() {
    let (mut writer, track) = Track::new(RATE, None);
    writer.push(&vec![[0.5; 2]; CHUNK]).unwrap();
    let mut deck = Pretend::new(track, RATE, &[(5000, 2 * CHUNK as u64)], Fault::None);
    let mut out = vec![SILENCE; 5000];
    deck.render(&mut out);
    assert_eq!(deck.status().missing, out.iter().filter(|f| **f == SILENCE).count() as u64);
}

/// The spec says the deck pauses at the end of the track.
/// Even a one-frame track has reached the end after one output frame.
#[test]
fn the_right_deck_pauses_at_the_end() {
    let mut deck = Pretend::new(Track::from_frames(RATE, &[[0.5; 2]]), RATE, &[], Fault::None);
    deck.render(&mut [SILENCE; 1]);
    assert_eq!(deck.status().state, State::Paused);
}

/// Deck::set_rate changes the sound card rate. The spec includes rate
/// changes at normal speed, so half a second still advances half a second.
#[test]
fn doubling_the_card_rate_does_not_double_the_track_speed() {
    let track = Track::from_frames(RATE, &tracks::note(RATE, 60_000, 440.0, 0.5));
    let mut deck = Pretend::new(track, RATE, &[], Fault::None);
    deck.render(&mut [SILENCE; 256]);
    deck.set_rate(96_000);
    assert_eq!(deck.status().position, 256.0);
    let mut out = vec![SILENCE; 48_000];
    deck.render(&mut out);
    let hz = pitch(&out, 96_000).unwrap();
    assert!(cents(hz, 440.0).abs() <= 1.0, "{hz} Hz, status {:?}", deck.status());
    assert_eq!(deck.status().position, 24_256.0);
}

#[derive(Default)]
struct BadDeck {
    frame: u64,
    beats: Option<Arc<Beats>>,
    slow_at: Option<u64>,
    elapsed: Duration,
}

impl Deck for BadDeck {
    fn press(&mut self, mut press: Stamped) -> Result<(), Stamped> {
        match press.press {
            Press::Load(loaded) => {
                self.beats = Some(loaded.beats);
                drop(loaded.track);
                Ok(())
            }
            Press::CueUp => {
                press.at += 256;
                Err(press)
            }
            _ => Ok(()),
        }
    }

    fn render(&mut self, out: &mut [Frame]) {
        out.fill(SILENCE);
        self.frame += out.len() as u64;
    }

    fn status(&self) -> Status {
        Status { frame: self.frame, ..Status::default() }
    }

    fn take_back(&mut self) -> Option<Loaded> {
        if self.slow_at == Some(self.frame) {
            let start = Instant::now();
            while start.elapsed() < Duration::from_millis(7) {
                std::hint::spin_loop();
            }
            self.elapsed = start.elapsed();
        }
        None
    }

    fn set_rate(&mut self, _: u32) {}
}

/// Deck::take_back runs inside the deadline. The measured block must
/// include at least the time spent in that method, even once in 10,000 blocks.
#[test]
fn the_deadline_includes_returning_tracks() {
    let mut deck = BadDeck { slow_at: Some(9999 * 256), ..BadDeck::default() };
    let rec = run(&mut deck, &Script::new(10_000 * 256), &Blocks::Same(256));
    let reported = Duration::from_nanos(rec.blocks[9998].nanos);
    assert!(deck.elapsed >= Duration::from_millis(7));
    assert!(reported >= deck.elapsed, "reported {reported:?}, take_back alone took {:?}", deck.elapsed);
}

/// run promises to stop if a track is dropped instead of returned.
/// A deck can keep the beat grid for the screen while discarding the track.
#[test]
#[should_panic]
fn losing_the_track_alone_must_stop_the_run() {
    let loaded = Loaded { track: Track::from_frames(RATE, &[SILENCE]), beats: Arc::new(Beats::default()) };
    let script = Script::new(256).press(0, Press::Load(loaded));
    run(&mut BadDeck::default(), &script, &Blocks::Same(256));
}

/// run promises to panic on a press still refused at the end.
/// Moving a refused CueUp to the next block still loses that release.
#[test]
#[should_panic]
fn postponing_a_refused_release_cannot_hide_it() {
    let script = Script::new(512).press(10, Press::CueDown).press(255, Press::CueUp);
    run(&mut BadDeck::default(), &script, &Blocks::Same(256));
}

#[test]
fn the_guard_sees_a_thread_start() {
    let attempt = std::panic::catch_unwind(|| guard::forbid(|| std::thread::spawn(|| {}).join().unwrap()));
    assert!(attempt.is_err());
}
