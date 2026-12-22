use deck_bench::guard;
use deck_bench::measure::kicks;
use deck_bench::pretend::{Fault, Pretend};
use deck_bench::report::measure_deck;
use deck_bench::run::{Blocks, Script, run};
use deck_bench::tracks;
use deck_core::{Beats, Deck, Frame, Loaded, Press, SILENCE, Stamped, Status, Track};
use std::sync::{Arc, Weak};

#[derive(Clone, Copy, Debug)]
enum Bug {
    FirstJumpOnly,
    DirectMono,
    OneSidedAttack,
    OneBased,
    StaleBlendClock,
}

struct Wrong {
    inner: Pretend,
    bug: Bug,
    first_jump: Option<u64>,
    quiet: usize,
    after_silence: bool,
}

impl Wrong {
    fn new(track: Arc<Track>, rate: u32, jumps: &[(u64, u64)], bug: Bug) -> Self {
        let jumps = if matches!(bug, Bug::FirstJumpOnly) { &jumps[..jumps.len().min(1)] } else { jumps };
        Self {
            inner: Pretend::new(track, rate, jumps, Fault::None),
            bug,
            first_jump: jumps.first().map(|j| j.0),
            quiet: 0,
            after_silence: false,
        }
    }
}

impl Deck for Wrong {
    fn press(&mut self, press: Stamped) -> Result<(), Stamped> {
        self.inner.press(press)
    }

    fn render(&mut self, out: &mut [Frame]) {
        self.inner.render(out);
        match self.bug {
            Bug::DirectMono if self.first_jump.is_none() => {
                for f in out {
                    f[1] = f[0];
                }
            }
            Bug::OneSidedAttack => {
                for f in out {
                    if *f == SILENCE {
                        self.quiet += 1;
                    } else {
                        self.after_silence |= self.quiet > 1000;
                        self.quiet = 0;
                        if self.after_silence {
                            *f = [1.43 * f[0], 0.0];
                        }
                    }
                }
            }
            _ => {}
        }
    }

    fn status(&self) -> Status {
        let mut s = self.inner.status();
        match self.bug {
            Bug::OneBased => {
                s.frame += 1;
                s.position += 1.0;
            }
            Bug::StaleBlendClock if self.first_jump.is_some_and(|at| s.frame < at && at - s.frame <= 441) => {
                s.frame = s.frame.saturating_sub(256);
            }
            _ => {}
        }
        s
    }

    fn take_back(&mut self) -> Option<Loaded> {
        self.inner.take_back()
    }

    fn set_rate(&mut self, rate: u32) {
        self.inner.set_rate(rate);
    }
}

fn check(bug: Bug) {
    let measured = measure_deck(true, |t, r, j| Box::new(Wrong::new(t, r, j, bug)));
    let values: Vec<_> = measured.iter().map(|m| (m.name, m.value)).collect();
    assert!(measured.iter().any(|m| !m.info && !m.ok), "{bug:?} passed everything: {values:?}");
}

/// Pretend must jump at each requested frame. Ignoring the second jump
/// leaves the low notes smooth but plays the wrong part of the track.
#[test]
fn the_second_jump_must_happen() {
    check(Bug::FirstJumpOnly);
}

/// The spec promises exact stereo sound in normal playback. A direct
/// copy path can use left for both sides even when the blend path is right.
#[test]
fn straight_playback_must_preserve_both_sides() {
    check(Bug::DirectMono);
}

/// The spec checks the level on each side. After silence this deck
/// sends all the kick energy to the left and nothing to the right.
#[test]
fn a_louder_left_cannot_replace_the_missing_right_kick() {
    check(Bug::OneSidedAttack);
}

/// measure_deck starts at zero. A deck numbering both clocks from one
/// is wrong by a whole frame even if its clocks agree with each other.
#[test]
fn counting_from_one_is_one_frame_wrong() {
    check(Bug::OneBased);
}

/// Status::frame always counts output frames. A blend can make a track
/// position ambiguous, but it cannot put the output clock a block behind.
#[test]
fn the_output_clock_must_keep_count_during_a_blend() {
    check(Bug::StaleBlendClock);
}

#[derive(Default)]
struct KeptWeak {
    frame: u64,
    back: Option<Loaded>,
    saved: Option<Weak<Track>>,
}

impl Deck for KeptWeak {
    fn press(&mut self, press: Stamped) -> Result<(), Stamped> {
        if let Press::Load(loaded) = press.press {
            self.saved = Some(Arc::downgrade(&loaded.track));
            self.back = Some(loaded);
        }
        Ok(())
    }

    fn render(&mut self, out: &mut [Frame]) {
        if self.frame > 0 {
            self.saved = None;
        }
        out.fill(SILENCE);
        self.frame += out.len() as u64;
    }

    fn status(&self) -> Status {
        Status { frame: self.frame, ..Status::default() }
    }

    fn take_back(&mut self) -> Option<Loaded> {
        self.back.take()
    }

    fn set_rate(&mut self, _: u32) {}
}

fn load() -> Press {
    Press::Load(Loaded { track: Track::from_frames(48_000, &[SILENCE]), beats: Arc::new(Beats::default()) })
}

/// After the window has freed the returned track, dropping the last
/// weak reference in the next callback really does free memory.
#[test]
#[should_panic(expected = "memory used inside guard::forbid")]
fn the_last_weak_reference_frees_memory_in_a_real_callback() {
    let mut deck = KeptWeak::default();
    deck.press(Stamped { press: load(), at: 0, heard: 0 }).unwrap();
    deck.render(&mut [SILENCE; 1]);
    drop(deck.take_back());
    guard::forbid(|| deck.render(&mut [SILENCE; 1]));
}

/// Deck::take_back forbids retaining any way to reach the returned
/// sound. Recording::returned keeps a weak reference usable in the bench.
#[test]
#[should_panic]
fn the_bench_must_catch_the_retained_weak_reference() {
    run(&mut KeptWeak::default(), &Script::new(2).press(0, load()), &Blocks::Same(1));
}

/// measure::kicks promises that two kicks under 15 ms apart never pass
/// as one good kick. These are two equal attacks 0.75 ms apart, with no clipping.
#[test]
fn two_hits_thirty_six_frames_apart_are_not_one_good_kick() {
    let mut sound = tracks::kicks(48_000, 12_000, &[1000.0]);
    for (a, b) in sound.iter_mut().zip(tracks::kicks(48_000, 12_000, &[1036.0])) {
        *a = [a[0].midpoint(b[0]), a[1].midpoint(b[1])];
    }
    let found = kicks(&sound, 48_000, 1.0);
    assert!(found.len() != 1 || found[0].rest > -50.0, "{found:?}");
}

/// measure::kicks promises each kick of a loop in its place, and in one
/// shorter than 80 ms possibly others too. Each lap has one attack at its start.
#[test]
fn five_laps_of_thirty_two_ms_have_a_kick_at_each_start() {
    for rate in [48_000, 44_100, 96_000] {
        let frames = (0.032 * f64::from(rate)).round() as usize;
        let lap = tracks::kicks(rate, frames, &[0.0]);
        let found = kicks(&lap.repeat(5), rate, 1.0);
        for i in 0..5 {
            let right = |k: &deck_bench::measure::Kick| (k.at - (i * frames) as f64).abs() <= 0.0001 * f64::from(rate);
            assert_eq!(found.iter().filter(|k| right(k)).count(), 1, "{rate} Hz, lap {i}: {found:?}");
        }
    }
}
