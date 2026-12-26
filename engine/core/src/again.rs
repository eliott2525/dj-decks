//! A new deck that goes on where another one stood: the sound card took that one with it (rule 26a of `engine/SPEC.md`).

use crate::engine::{Engine, Playback, TrackSnap};
use crate::ghost::Ghost;
use crate::laps::Laps;
use crate::loops::{Mark, wrap_paused_pos};
use crate::place::round_pause_pos;
use crate::sizes::SizedLoop;
use crate::slip::Away;
use crate::{BEND_MAX, Loaded, Loop, State, Status, TEMPO_MAX};

impl Engine {
    /// Goes on with this track as the deck that said `was`, as after another sound card (rule 26). `bend` is what a held key
    /// adds to the tempo. Only for a deck that has made no sound yet. It may reserve memory.
    pub fn take_over(&mut self, on: Option<Loaded>, was: &Status, bend: f64) {
        let speed = |by: f64, most: f64| if by.is_finite() { by.clamp(-most, most) } else { 0.0 };
        (self.quantize, self.key_lock) = (was.quantize, was.key_lock);
        (self.tempo, self.bend) = (speed(was.tempo, TEMPO_MAX), speed(bend, BEND_MAX));
        let Some(on) = on.filter(|_| was.state != State::Empty) else {
            return;
        };
        self.track = Some(on);
        self.track_count = 1;
        let snap = self.snapshot_track();
        self.known_len = snap.len;
        self.slip.on = was.slip;
        self.cue = round_pause_pos(was.cue as f64, snap.len);
        self.mark = was.mark.map(|start| Mark { start, exact: self.beat_of(start, snap) });
        self.looping = was.looping.filter(|lp| lp.length.is_finite() && lp.length >= 1.0).map(|lp| SizedLoop {
            lp,
            exact: self.beat_of(lp.start, snap),
            beats: was.loop_beats,
        });

        let place = was.position.max(0.0).min(snap.len.unwrap_or(crate::MAX_FRAMES) as f64);
        if was.state == State::Paused {
            (self.state, self.position) = (State::Paused, place);
            if let Some(ghost) = was.ghost {
                self.ghost_again(ghost.round(), true);
                self.slip.away = Some(Away::Runs(self.start_of_ghost(ghost.round())));
            }
            return;
        }
        // Without a loop, only a hand can have led the deck away from its ghost, and there it goes back to.
        let place = was.ghost.filter(|_| self.looping.is_none()).unwrap_or(place);
        let whole = match self.loop_on() {
            Some(lp) => wrap_paused_pos(round_pause_pos(place, snap.len), lp, snap.len),
            None if snap.len.is_some_and(|len| place >= len as f64) => {
                // It has just come to its end.
                (self.state, self.position) = (State::Paused, place);
                return;
            }
            None => round_pause_pos(place, snap.len),
        } as f64;
        self.state = was.state;
        if let Some(ghost) = was.ghost.filter(|_| self.looping.is_some()) {
            self.ghost_again(ghost.round(), false);
            self.begin_start(whole, snap);
            self.line_of_ghost_moved(whole as i64 - ghost.round() as i64);
        } else {
            self.begin_start(whole, snap);
        }
        debug_assert!(!matches!(self.playback, Playback::None));
    }

    /// Where the beat is that this whole frame was rounded from. The frame itself when it is no beat.
    fn beat_of(&self, start: u64, snap: TrackSnap) -> f64 {
        let place = start as f64;
        let beat = self.track.as_ref().and_then(|on| on.beats.nearest(place, snap.len));
        beat.filter(|beat| (beat - place).abs() <= 0.5).unwrap_or(place)
    }

    /// The ghost, on a line that is at `straight` now. A status doesn't say whether the loop was turned on in slip. While the
    /// deck plays it was, or there would be no ghost. On a paused deck it was if the ghost is outside.
    fn ghost_again(&mut self, straight: f64, paused: bool) {
        let mut ghost = Ghost::begin(Laps::default());
        let inside = |lp: &Loop| straight >= lp.start as f64 && straight < lp.end();
        if let Some(lp) = self.loop_on().filter(|lp| !paused || !inside(lp)) {
            ghost.loop_on(straight, &lp);
        }
        self.slip.ghost = Some(ghost);
        self.slip.since = self.frame;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Beats, Deck, Frame, Hand, Press, SILENCE, Stamped, Track};
    use std::sync::Arc;

    const RATE: u32 = 44_100;

    /// 20 seconds in which each frame has another number, with a beat each half a second.
    fn on(file: u32) -> Loaded {
        let frames: Vec<Frame> =
            (0..20 * file).map(|n| [(n % 9973) as f32 / 20_000.0, (n % 101) as f32 / 300.0]).collect();
        let beats = Beats::new((0..40).map(|beat| f64::from(beat) * f64::from(file) / 2.0 + 100.4));
        Loaded { track: Track::from_frames(file, &frames), beats: Arc::new(beats) }
    }

    fn play(deck: &mut Engine, frames: usize) -> Vec<Frame> {
        let mut out = vec![SILENCE; frames];
        deck.render(&mut out);
        out
    }

    fn press(deck: &mut Engine, press: Press) {
        let at = deck.status().frame;
        deck.press(Stamped { press, at, heard: at }).expect("room");
    }

    /// What was done before the card broke: presses, and for how many frames it went on after each.
    type Before = &'static [(Press, usize)];

    const ALL: [(&str, Before); 14] = [
        ("plays", &[(Press::Play, 100_000)]),
        ("pauses", &[(Press::Play, 100_000), (Press::Play, 5000)]),
        ("new", &[(Press::Quantize(true), 5000)]),
        (
            "cue is held",
            &[
                (Press::Play, 9000),
                (Press::Play, 900),
                (Press::CueDown, 100),
                (Press::CueUp, 100),
                (Press::CueDown, 30_000),
            ],
        ),
        (
            "tempo and keys",
            &[(Press::Tempo(0.043), 100), (Press::KeyLock(false), 10), (Press::Bend(0.02), 10), (Press::Play, 70_000)],
        ),
        ("a loop of beats", &[(Press::Quantize(true), 1), (Press::Play, 60_000), (Press::LoopBeats(4.0), 150_000)]),
        ("a loop by hand", &[(Press::Play, 60_000), (Press::LoopIn, 40_001), (Press::LoopOut, 70_000)]),
        ("a marked start", &[(Press::Quantize(true), 1), (Press::Play, 60_000), (Press::LoopIn, 40_001)]),
        (
            "paused in a loop",
            &[(Press::Quantize(true), 1), (Press::Play, 60_000), (Press::LoopBeats(2.0), 50_000), (Press::Play, 900)],
        ),
        (
            "a loop, and the cue point behind it",
            &[
                (Press::Play, 200_000),
                (Press::CueDown, 900),
                (Press::Play, 200_000),
                (Press::Play, 900),
                (Press::CueDown, 900),
                (Press::CueUp, 900),
                (Press::Play, 900),
                (Press::Jump(-8.0), 900),
                (Press::LoopBeats(1.0), 9000),
            ],
        ),
        (
            "a loop in slip",
            &[
                (Press::Quantize(true), 1),
                (Press::Slip(true), 1),
                (Press::Play, 60_000),
                (Press::LoopBeats(2.0), 150_000),
            ],
        ),
        ("a pause in slip", &[(Press::Slip(true), 1), (Press::Play, 60_000), (Press::Play, 50_000)]),
        (
            "a pause in slip in a loop",
            &[(Press::Play, 60_000), (Press::LoopBeats(2.0), 60_000), (Press::Slip(true), 1), (Press::Play, 50_000)],
        ),
        ("at the end", &[(Press::Play, 900_000)]),
    ];

    /// Rule 26a: the new deck is where the old one would be with another card, and does the same from then on.
    #[test]
    fn it_goes_on_as_with_another_card() {
        for file in [44_100, 48_000] {
            for (name, before) in ALL {
                let mut old = Engine::with_key_lock_state(RATE, None, true);
                press(&mut old, Press::Load(on(file)));
                play(&mut old, 10);
                let mut bend = 0.0;
                for (what, frames) in before {
                    if let Press::Bend(by) = what {
                        bend = *by;
                    }
                    press(&mut old, what.clone());
                    play(&mut old, *frames);
                }
                let mut new = Engine::with_key_lock_state(RATE, None, true);
                let beside = old.track.as_ref().map(|on| Loaded { track: on.track.clone(), beats: on.beats.clone() });
                new.take_over(beside, &old.status(), bend);
                old.set_rate(RATE);
                let same = |old: &Engine, new: &Engine, then: &str| {
                    let (a, b) = (old.status(), new.status());
                    let b = Status { frame: a.frame, missing: a.missing, position: b.position, ..b };
                    let far =
                        (a.position - b.position).abs().max((a.ghost.unwrap_or(0.0) - b.ghost.unwrap_or(0.0)).abs());
                    assert!(far <= 1.0, "{name}, {then}: {a:?} {b:?}");
                    let b = Status { position: a.position, ghost: b.ghost.and(a.ghost), ..b };
                    let b = if a.speed == b.speed { b } else { Status { speed: a.speed, ..b } };
                    assert_eq!(a, b, "{name}, {then}, a file of {file} Hz");
                };
                same(&old, &new, "at once");
                // It sounds the same, as long as no lap has a frame more or less than the other one.
                let (a, b) = (play(&mut old, 9000), play(&mut new, 9000));
                assert!(old.status().looping.is_some() || a == b, "{name}: it sounds different");
                assert_eq!(a.iter().any(|f| *f != SILENCE), b.iter().any(|f| *f != SILENCE), "{name}");
                for (then, what) in [
                    ("Exit", Press::LoopExit),
                    ("Play", Press::Play),
                    ("Play again", Press::Play),
                    ("Cue", Press::CueDown),
                ] {
                    for deck in [&mut old, &mut new] {
                        press(deck, what.clone());
                        play(deck, 20_000);
                    }
                    same(&old, &new, then);
                }
            }
        }
    }

    /// Slip and a hand: the hand is gone with the old card, and the track is where it would be.
    #[test]
    fn a_hand_in_slip_leaves_the_track_in_time() {
        let mut old = Engine::new(RATE);
        press(&mut old, Press::Load(on(RATE)));
        press(&mut old, Press::Slip(true));
        press(&mut old, Press::Play);
        play(&mut old, 100_000);
        for back in 0..50 {
            let at = old.status().frame;
            old.hand(Hand { touch: 1, at, gone: -0.01 * f64::from(back), on: true }).expect("room");
            play(&mut old, 441);
        }
        let was = old.status();
        assert!(was.ghost.expect("a ghost") - was.position > 20_000.0);
        let mut new = Engine::new(RATE);
        new.take_over(Some(on(RATE)), &was, 0.0);
        assert!((new.status().position - was.ghost.expect("a ghost")).abs() <= 0.5);
        assert_eq!((new.status().state, new.status().slip, new.status().ghost), (State::Playing, true, None));
    }

    /// A status that no deck gives can't break the new one.
    #[test]
    fn wrong_numbers_do_no_harm() {
        for bad in [f64::NAN, f64::INFINITY, -5.0, 1e300] {
            for state in [State::Playing, State::Paused, State::Previewing, State::Empty] {
                let was = Status {
                    state,
                    position: bad,
                    cue: u64::MAX,
                    tempo: bad,
                    mark: Some(u64::MAX),
                    looping: Some(Loop { start: 5, length: bad }),
                    ghost: Some(bad),
                    slip: true,
                    ..Status::default()
                };
                let mut new = Engine::new(RATE);
                new.take_over(Some(on(RATE)), &was, bad);
                press(&mut new, Press::LoopOut);
                press(&mut new, Press::Play);
                let out = play(&mut new, 5000);
                assert!(out.iter().flatten().all(|x| x.is_finite()));
            }
        }
    }
}
