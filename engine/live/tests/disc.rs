//! The disc that goes on turning after a push (rule 70a of `engine/SPEC.md`), with a real engine and a made-up clock.

use deck_core::{Beats, Deck, Engine, Frame, Hand, Loaded, Press, SILENCE, Stamped, State, Status, Track};
use deck_live::{Nanos, Player, Remote, Weight, connect};
use std::sync::Arc;

const RATE: u32 = 48_000;
/// An event takes effect in the output frame that is this much later than its own: one block of 1000 frames, and 1 ms.
/// With smaller blocks the rig makes each event later by the difference, so it always falls on the same frame.
const DELAY: u64 = 1_000 + 48;
/// How far the ear is behind an event, in output frames.
const EAR: u64 = 1_000;
/// How much later the hand is heard, on top of that: `gap` and half of `smooth` of a trackpad.
const HAND_LATE: u64 = 1_152;
/// Where the track is when the hand comes, in seconds. The touch itself takes 5 ms of music.
const START: f64 = 40.0;
/// The hand comes, moves and lets go at these frames.
const TOUCH: u64 = 24_000;
const MOVES: u64 = 33_600;
const LETS_GO: u64 = MOVES + 9 * 384;
/// The time from the last report of the hand to its release.
const LIFTS: u64 = 240;

const WEIGHTS: [(Weight, f64); 3] = [(Weight::Light, 12.5), (Weight::Middle, 5.0), (Weight::Heavy, 2.5)];

fn ns(frame: u64) -> Nanos {
    frame * 1_000_000_000 / u64::from(RATE)
}

fn secs(frames: u64) -> f64 {
    frames as f64 / f64::from(RATE)
}

fn frames(secs: f64) -> u64 {
    (secs * f64::from(RATE)).round() as u64
}

fn track(len_secs: usize) -> Loaded {
    track_at(RATE, len_secs)
}

fn track_at(rate: u32, len_secs: usize) -> Loaded {
    let frames: Vec<Frame> = (0..len_secs * rate as usize)
        .map(|i| {
            let x = i as f64 * 220.0 * std::f64::consts::TAU / f64::from(rate);
            [0.5 * x.sin() as f32, 0.4 * (x * 1.5).cos() as f32]
        })
        .collect();
    Loaded {
        track: Track::from_frames(rate, &frames),
        beats: Arc::new(Beats::steady(120.0, 0.0, rate, frames.len() as u64)),
    }
}

enum Event {
    Press(Press),
    Hand(u64, f64, bool),
    /// Touch, way, speed, last report, weight.
    Push(u64, f64, f64, u64, Weight),
    Stop,
}

/// A deck, a window and a card.
struct Rig {
    remote: Remote,
    player: Player<Engine>,
    now: u64,
    block: usize,
    sound: Vec<Frame>,
    /// The deck after each block.
    trace: Vec<Status>,
}

impl Rig {
    /// The deck stands or plays at [`START`]. All rigs do everything at the same output frame, whatever their blocks.
    fn new(block: usize, plays: bool) -> Rig {
        Rig::with(track(80), START, block, plays)
    }

    fn with(loaded: Loaded, start: f64, block: usize, plays: bool) -> Rig {
        let (remote, player) = connect(Engine::new(RATE), RATE);
        let mut rig = Rig { remote, player, now: 0, block, sound: Vec::new(), trace: Vec::new() };
        // The hand brings the paused deck to its place.
        rig.run(
            vec![
                (0, Event::Press(Press::Load(loaded))),
                (4_000, Event::Hand(1, 0.0, true)),
                (4_800, Event::Hand(1, start, true)),
                (6_000, Event::Hand(1, start, false)),
            ],
            16_000,
        );
        let events = if plays { vec![(17_000, Event::Press(Press::Play))] } else { Vec::new() };
        rig.run(events, TOUCH);
        rig
    }

    /// The window sends each event in time. `late` is how many frames later than that the events from `LETS_GO` on arrive.
    fn run_late(&mut self, events: Vec<(u64, Event)>, until: u64, late: u64) {
        let mut events = events.into_iter().peekable();
        let shift = 1_000 - self.block as u64;
        while self.now < until {
            while let Some((at, event)) =
                events.next_if(|&(at, _)| at + shift + if at >= LETS_GO { late } else { 0 } <= self.now)
            {
                self.send(event, ns(at + shift), shift);
            }
            let len = self.block.min((until - self.now) as usize);
            let mut out = vec![SILENCE; len];
            let leaves = ns(self.now + 2_000 - self.block as u64);
            let now = ns(self.now);
            self.player.fill(&mut out, Some(leaves), || now);
            self.sound.extend(out);
            self.now += len as u64;
            // Only to see what the deck did: in the window this may come at any time, or never.
            self.trace.push(self.remote.report(now).status);
        }
        assert!(events.next().is_none(), "an event came after the end");
    }

    fn run(&mut self, events: Vec<(u64, Event)>, until: u64) {
        self.run_late(events, until, 0);
    }

    fn send(&mut self, event: Event, when: Nanos, shift: u64) {
        match event {
            Event::Press(press) => self.remote.press(press, when),
            Event::Hand(touch, gone, on) => self.remote.hand(touch, gone, on, when),
            Event::Push(touch, gone, speed, last, weight) => {
                self.remote.push(touch, gone, speed, ns(last + shift), weight, when);
            }
            Event::Stop => self.remote.stop_disc(when),
        }
    }

    fn status(&self) -> Status {
        *self.trace.last().unwrap()
    }

    /// The place at the end of the block that ends at `frame`, in seconds.
    fn place(&self, frame: u64) -> f64 {
        self.at(frame).position / f64::from(RATE)
    }

    fn at(&self, frame: u64) -> &Status {
        self.trace.iter().find(|status| status.frame >= frame).unwrap()
    }
}

/// A hand that comes at `TOUCH`, stands still, and pushes with `speed` until `LETS_GO`. Then `more`.
fn push(speed: f64, weight: Weight, more: Vec<(u64, Event)>) -> Vec<(u64, Event)> {
    let gone = |frame: u64| speed * secs(frame - MOVES);
    let mut events = vec![(TOUCH, Event::Hand(2, 0.0, true)), (MOVES, Event::Hand(2, 0.0, true))];
    for i in 1..=9 {
        let at = MOVES + i * 384 - LIFTS;
        events.push((at, Event::Hand(2, gone(at), true)));
    }
    let last = LETS_GO - LIFTS;
    events.push((LETS_GO, Event::Push(2, gone(last), speed, last, weight)));
    events.extend(more);
    events
}

/// The way of a disc after `time`, straight from the rule.
fn way(speed: f64, to: f64, slowing: f64, time: f64) -> f64 {
    let slows = time.min((speed - to).abs() / slowing);
    speed * slows - (speed - to).signum() * slowing * slows * slows / 2.0 + to * (time - slows)
}

/// Where the hand was when it began to move.
fn still_place(rig: &Rig) -> f64 {
    rig.place(MOVES + DELAY)
}

/// The way of the hand itself.
fn hand_way(speed: f64) -> f64 {
    speed * secs(LETS_GO - LIFTS - MOVES)
}

/// The output frame at which the disc is heard to begin.
const TURNS: u64 = LETS_GO - LIFTS + DELAY + HAND_LATE;

#[test]
fn the_place_after_a_push_is_where_the_maths_says() {
    std::thread::scope(|scope| {
        for (weight, slowing) in WEIGHTS {
            scope.spawn(move || {
                for (plays, away) in [(false, 5.0), (false, -5.0), (true, 5.0), (true, -5.0)] {
                    let to: f64 = if plays { 1.0 } else { 0.0 };
                    let speed = to + away;
                    let time = 5.0 / slowing;
                    let mut rig = Rig::new(48, plays);
                    rig.run(push(speed, weight, vec![]), TURNS + frames(time) + 24_000);
                    let from = still_place(&rig) + hand_way(speed);
                    // In the first 14 ms, the average still holds the hand. After that, everything is the disc.
                    for part in [0.1, 0.3, 0.5, 0.8, 0.96] {
                        // The release comes one `gap` after the turn. A hand is heard later than that, so the deck does
                        // it when the disc still has 7 ms to go.
                        let at = TURNS + frames((time * part).min(time - 0.01));
                        let status = rig.at(at);
                        let since = secs(status.frame) - secs(TURNS);
                        let off = status.position / f64::from(RATE) - from - way(speed, to, slowing, since);
                        assert!(off.abs() < 0.001, "{weight:?} {speed} to {to} at {part}: {off} s off");
                        let want = speed - away.signum() * slowing * since;
                        assert!((status.speed - want).abs() < 0.01, "{weight:?} {part}: {} not {want}", status.speed);
                        assert!(status.hand);
                    }
                    let end = rig.status();
                    assert!(!end.hand);
                    assert_eq!(end.speed, to);
                    if !plays {
                        let off = end.position / f64::from(RATE) - from - way(speed, to, slowing, time);
                        assert!(off.abs() < 0.001, "{weight:?} {speed}: {off} s off at the end");
                    }
                    // The turn takes as long as the rule says, plus the release.
                    let over = rig.trace.iter().find(|s| s.frame > TURNS && !s.hand).unwrap().frame;
                    let took = secs(over - TURNS);
                    assert!((0.0..0.06).contains(&(took - time)), "{weight:?} {speed}: took {took}");
                }
            });
        }
    });
}

#[test]
fn a_push_below_1_5_or_without_weight_is_a_plain_release() {
    for (plays, speed, weight) in [
        (false, 1.45, Weight::Heavy),
        (false, -1.45, Weight::Heavy),
        (true, 2.45, Weight::Heavy),
        (true, -0.45, Weight::Heavy),
        // Far enough from the speed of the deck, but almost standing still: a slow pull back.
        (true, -0.5, Weight::Heavy),
        (true, -1.45, Weight::Heavy),
        (true, 8.0, Weight::Off),
    ] {
        let until = LETS_GO + 24_000;
        let mut pushed = Rig::new(256, plays);
        pushed.run(push(speed, weight, vec![]), until);
        let mut released = Rig::new(256, plays);
        let mut events = push(speed, weight, vec![]);
        if let Some((_, Event::Push(touch, gone, ..))) = events.pop() {
            events.push((LETS_GO, Event::Hand(touch, gone, false)));
        }
        released.run(events, until);
        assert!(!pushed.at(LETS_GO + DELAY + 2_400).hand, "{speed}");
        assert!(pushed.sound == released.sound, "{speed} {weight:?}: another sound");
    }
}

/// The biggest change of the speed from one frame of the trace to the next.
fn biggest_step(rig: &Rig, from: u64, until: u64) -> f64 {
    let speeds: Vec<f64> = rig.trace.iter().filter(|s| s.frame > from && s.frame <= until).map(|s| s.speed).collect();
    speeds.windows(2).map(|two| (two[1] - two[0]).abs()).fold(0.0, f64::max)
}

#[test]
fn the_speed_has_no_jump() {
    // A hand that moves exactly like the playing track, and lets go. What the core does then is its own (rule 59).
    let mut plain = Rig::new(16, true);
    let mut events: Vec<_> = (0..=100).map(|i| (TOUCH + i * 192, Event::Hand(2, secs(i * 192), true))).collect();
    let release = TOUCH + 100 * 192;
    events.push((release, Event::Hand(2, secs(100 * 192), false)));
    plain.run(events, release + 9_600);
    let release_step = biggest_step(&plain, release, release + 9_600);

    std::thread::scope(|scope| {
        for (plays, speed) in [(false, 6.0), (true, -5.0), (true, 9.0)] {
            scope.spawn(move || {
                let mut rig = Rig::new(16, plays);
                let to: f64 = if plays { 1.0 } else { 0.0 };
                let time = (speed - to).abs() / 5.0;
                let end = TURNS + frames(time);
                rig.run(push(speed, Weight::Middle, vec![]), end + 9_600);
                // From the middle of the drag to 10 ms before the end, over the release of the finger and all reports.
                let turning = biggest_step(&rig, MOVES + 1_600 + DELAY + HAND_LATE, end - 480);
                let at_the_end = biggest_step(&rig, end - 480, end + 9_600);
                assert!(turning < 5.0 * secs(16) * 2.0, "push {speed}: the speed jumps by {turning}");
                assert!(
                    at_the_end < release_step + 5.0 * secs(16) * 2.0,
                    "push {speed}: jumps by {at_the_end} at the end"
                );
            });
        }
    });
}

/// The same events give the same sound, bit for bit, in blocks of every size.
fn same_in_all_blocks(name: &str, plays: bool, until: u64, events: impl Fn() -> Vec<(u64, Event)>) -> Rig {
    let mut rigs = [64, 256, 1000].map(|block| {
        let mut rig = Rig::new(block, plays);
        rig.run(events(), until);
        rig
    });
    let [first, others @ ..] = &mut rigs;
    for other in others {
        assert!(first.sound == other.sound, "{name}: blocks of {} sound different", other.block);
        assert_eq!(first.status().position, other.status().position, "{name}");
    }
    let [first, ..] = rigs;
    first
}

/// 0.5 s after the release, in the middle of a turn of 1 s.
const MIDDLE: u64 = LETS_GO + 24_000;

/// The way of the disc of `push(speed, Middle)` until something that was done at the frame `at`.
fn way_until(speed: f64, to: f64, at: u64) -> f64 {
    hand_way(speed) + way(speed, to, 5.0, secs(at - (LETS_GO - LIFTS)))
}

#[test]
fn pause_lets_the_disc_run_out_and_play_catches_it() {
    let rig = same_in_all_blocks("pause", true, LETS_GO + 72_000, || {
        push(6.0, Weight::Middle, vec![(MIDDLE, Event::Press(Press::Play))])
    });
    let end = rig.status();
    assert_eq!((end.state, end.hand, end.speed), (State::Paused, false, 0.0));
    // 1.2 s instead of 1 s.
    let off = end.position / f64::from(RATE) - still_place(&rig) - hand_way(6.0) - 6.0 * 6.0 / 10.0;
    assert!(off.abs() < 0.001, "{off} s off");

    // Backwards, the way to standing still is shorter than the way to playing.
    let rig = same_in_all_blocks("play", false, LETS_GO + 72_000, || {
        push(-5.0, Weight::Middle, vec![(MIDDLE, Event::Press(Press::Play))])
    });
    let end = rig.status();
    assert_eq!((end.state, end.hand, end.speed), (State::Playing, false, 1.0));
    let before = TURNS + frames(1.19);
    let off = rig.place(before)
        - still_place(&rig)
        - hand_way(-5.0)
        - way(-5.0, 1.0, 5.0, secs(rig.at(before).frame - TURNS));
    assert!(off.abs() < 0.001, "{off} s off");
}

#[test]
fn a_pause_after_the_disc_has_slowed_down_still_counts_from_its_frame() {
    // The disc has the speed of the deck and is about to let go.
    let at = LETS_GO - LIFTS + frames(1.005);
    let rig = same_in_all_blocks("late pause", true, LETS_GO + 72_000, || {
        push(6.0, Weight::Middle, vec![(at, Event::Press(Press::Play))])
    });
    let end = rig.status();
    assert_eq!((end.state, end.hand), (State::Paused, false));
    let off = end.position / f64::from(RATE) - still_place(&rig) - way_until(6.0, 1.0, at) - 0.1;
    assert!(off.abs() < 0.001, "{off} s off");
}

#[test]
fn the_tempo_changes_the_speed_that_the_disc_goes_to() {
    let rig = same_in_all_blocks("tempo", true, LETS_GO + 72_000, || {
        push(6.0, Weight::Middle, vec![(MIDDLE, Event::Press(Press::Tempo(0.1)))])
    });
    let end = rig.status();
    assert!(!end.hand && (end.speed - 1.1).abs() < 1e-12);
    // It arrives at 1.1 after 0.98 s, and never goes below.
    let slowest = rig.trace.iter().filter(|s| s.frame > TURNS && s.hand).map(|s| s.speed).fold(9.0, f64::min);
    assert!((slowest - 1.1).abs() < 0.001, "{slowest}");
}

#[test]
fn presses_that_change_nothing_under_a_hand_change_nothing_here() {
    let end = LETS_GO + 72_000;
    let presses = [
        || Press::Beats(Arc::default()),
        || Press::Quantize(true),
        || Press::KeyLock(true),
        || Press::LoopIn,
        || Press::LoopOut,
        || Press::LoopExit,
    ];
    for press in presses {
        let name = format!("{:?}", press());
        let rig =
            same_in_all_blocks(&name, false, end, || push(5.0, Weight::Middle, vec![(MIDDLE, Event::Press(press()))]));
        let off = rig.place(end) - still_place(&rig) - hand_way(5.0) - 2.5;
        assert!(off.abs() < 0.001, "{name}: {off} s off");
    }
}

#[test]
fn cue_ends_the_turning_first() {
    // While it plays: back to the cue point, as without a hand.
    let rig = same_in_all_blocks("cue, playing", true, LETS_GO + 48_000, || {
        push(
            6.0,
            Weight::Middle,
            vec![(MIDDLE, Event::Press(Press::CueDown)), (MIDDLE + 960, Event::Press(Press::CueUp))],
        )
    });
    let after = rig.at(MIDDLE + DELAY + 1);
    assert!(rig.at(MIDDLE + DELAY - 200).hand);
    assert_eq!((after.state, after.hand, after.position), (State::Paused, false, after.cue as f64));
    assert_eq!(rig.status().position, after.position);

    // Together with a Play before it, the deck plays when Cue comes, also when both are late.
    let mut rig = Rig::new(256, false);
    rig.run(push(5.0, Weight::Heavy, vec![]), MIDDLE + 4_800);
    let cue = rig.status().cue as f64;
    rig.run(vec![(MIDDLE, Event::Press(Press::Play)), (MIDDLE, Event::Press(Press::CueDown))], MIDDLE + 24_000);
    let end = rig.status();
    assert_eq!((end.state, end.hand, end.position, end.cue as f64), (State::Paused, false, cue, cue));
}

#[test]
fn cue_on_a_paused_deck_takes_the_place_that_was_heard() {
    let cue = |at| vec![(at, Event::Press(Press::CueDown)), (at + 960, Event::Press(Press::CueUp))];
    for (weight, slowing) in WEIGHTS {
        for speed in [5.0, -5.0] {
            // In the middle of the turn, whatever its length.
            let at = LETS_GO + frames(2.5 / slowing);
            let rig = same_in_all_blocks("cue, paused", false, at + 48_000, || push(speed, weight, cue(at)));
            let end = rig.status();
            assert!(rig.at(at + DELAY - 200).hand);
            assert_eq!((end.state, end.hand), (State::Paused, false));
            let heard = still_place(&rig) + hand_way(speed) + way(speed, 0.0, slowing, secs(at - EAR - TURNS));
            let off = end.cue as f64 / f64::from(RATE) - heard;
            assert!(off.abs() < 0.0001, "{weight:?} {speed}: {off} s off");
            // The turn is over, and the track stays about where the disc was at that moment.
            let further = (end.position - end.cue as f64) / f64::from(RATE) / speed;
            assert!((0.01..0.06).contains(&further), "{weight:?} {speed}: {further}");
        }
    }
}

#[test]
fn letting_go_of_a_held_cue_goes_back_to_the_cue_point() {
    let mut rig = Rig::new(128, false);
    // The cue point comes here, and then the track plays while Cue is held.
    rig.run(
        vec![
            (TOUCH, Event::Press(Press::CueDown)),
            (TOUCH + 480, Event::Press(Press::CueUp)),
            (TOUCH + 960, Event::Press(Press::CueDown)),
        ],
        TOUCH + 4_800,
    );
    assert_eq!(rig.status().state, State::Previewing);
    let cue = rig.status().cue as f64;
    let events = push(6.0, Weight::Middle, vec![(MIDDLE, Event::Press(Press::CueUp))]).split_off(1);
    rig.run(std::iter::once((TOUCH + 4_800, Event::Hand(2, 0.0, true))).chain(events).collect(), LETS_GO + 48_000);
    assert!(rig.at(MIDDLE + DELAY - 200).hand);
    let end = rig.at(MIDDLE + DELAY + 1);
    assert_eq!((end.state, end.hand, end.position), (State::Paused, false, cue));
}

#[test]
fn the_release_of_a_cue_that_was_pressed_under_the_hand_leaves_the_disc_alone() {
    let events = || {
        let mut events = push(5.0, Weight::Middle, vec![(MIDDLE, Event::Press(Press::CueUp))]);
        events.insert(2, (MOVES + 10, Event::Press(Press::CueDown)));
        events
    };
    let rig = same_in_all_blocks("cue under the hand", false, LETS_GO + 72_000, events);
    let off = rig.status().position / f64::from(RATE) - still_place(&rig) - hand_way(5.0) - 2.5;
    assert!(off.abs() < 0.001, "{off} s off");
}

#[test]
fn a_new_track_ends_the_turning() {
    let mut rig = Rig::new(256, true);
    rig.run(push(6.0, Weight::Heavy, vec![(MIDDLE, Event::Press(Press::Load(track(2))))]), LETS_GO + 48_000);
    assert!(rig.at(MIDDLE + DELAY - 300).hand);
    let after = rig.at(MIDDLE + DELAY + 1);
    assert_eq!((after.track, after.state, after.hand, after.position), (2, State::Paused, false, 0.0));
    // The next touch is an ordinary one.
    rig.run(
        vec![(LETS_GO + 48_000, Event::Hand(3, 0.0, true)), (LETS_GO + 50_000, Event::Hand(3, 0.5, true))],
        LETS_GO + 60_000,
    );
    assert!((rig.status().position - 24_000.0).abs() < 0.01);
}

#[test]
fn another_sound_card_ends_the_turning() {
    let mut rig = Rig::new(256, false);
    let until = TURNS + 24_000;
    rig.run(push(5.0, Weight::Middle, vec![]), until);
    let before = rig.status();
    assert!(before.hand && before.speed > 2.0);
    rig.player.set_rate(44_100);
    // At this rate the times of the rig are off, but the clock is only needed for events.
    rig.run(vec![], until + 9_600);
    let after = rig.status();
    assert!(!after.hand && after.speed == 0.0);
    // Only what was on its way in the average and the glide of a release.
    let further = (after.position - before.position) / f64::from(RATE);
    assert!((0.0..0.12).contains(&further), "{further}");
}

#[test]
fn a_new_touch_catches_the_disc_at_once() {
    let rig = same_in_all_blocks("touch", true, LETS_GO + 48_000, || {
        push(
            6.0,
            Weight::Heavy,
            vec![
                (MIDDLE, Event::Hand(3, 0.0, true)),
                // It holds the disc, pulls it back a little, and lets go.
                (MIDDLE + 9_600, Event::Hand(3, 0.0, true)),
                (MIDDLE + 10_400, Event::Hand(3, -0.02, true)),
                (MIDDLE + 14_400, Event::Hand(3, -0.02, true)),
                (MIDDLE + 14_800, Event::Hand(3, -0.02, false)),
            ],
        )
    });
    let caught = still_place(&rig) + hand_way(6.0) + way(6.0, 1.0, 2.5, secs(MIDDLE - (LETS_GO - LIFTS)));
    // It stands still 31 ms after the touch takes effect.
    for at in [1_500, 5_000, 9_000] {
        let status = rig.at(MIDDLE + DELAY + at);
        let off = status.position / f64::from(RATE) - caught;
        assert!(status.hand && status.speed == 0.0 && off.abs() < 0.001, "{off} s off, {status:?}");
    }
    let off = rig.place(MIDDLE + DELAY + 13_000) - caught + 0.02;
    assert!(off.abs() < 0.001, "{off} s off");
    assert_eq!((rig.status().hand, rig.status().speed), (false, 1.0));
}

#[test]
fn a_second_push_turns_the_disc_again() {
    let again = |i: u64| MIDDLE + i * 384;
    let rig = same_in_all_blocks("second push", false, LETS_GO + 96_000, || {
        let mut more = vec![(MIDDLE, Event::Hand(3, 0.0, true))];
        more.extend((1..6).map(|i| (again(i), Event::Hand(3, -4.0 * secs(i * 384), true))));
        more.push((again(5) + 100, Event::Push(3, -4.0 * secs(5 * 384), -4.0, again(5), Weight::Middle)));
        push(6.0, Weight::Middle, more)
    });
    let way = way_until(6.0, 0.0, MIDDLE) - 4.0 * secs(5 * 384) - 16.0 / 10.0;
    let off = rig.status().position / f64::from(RATE) - still_place(&rig) - way;
    assert!(!rig.status().hand && off.abs() < 0.001, "{off} s off");
}

#[test]
fn a_touch_right_after_the_push_loses_no_way() {
    // The touch and its moves are sent before the release of the push has taken effect.
    let rig = same_in_all_blocks("quick touch", false, LETS_GO + 24_000, || {
        push(
            5.0,
            Weight::Middle,
            vec![(LETS_GO + 48, Event::Hand(3, 0.0, true)), (LETS_GO + 960, Event::Hand(3, 0.01, true))],
        )
    });
    let off = rig.status().position / f64::from(RATE) - still_place(&rig) - way_until(5.0, 0.0, LETS_GO + 48) - 0.01;
    assert!(off.abs() < 0.001, "{off} s off");
}

#[test]
fn a_window_that_closes_or_loses_its_focus_ends_the_turning() {
    let rig =
        same_in_all_blocks("stop", false, LETS_GO + 48_000, || push(5.0, Weight::Heavy, vec![(MIDDLE, Event::Stop)]));
    assert!(rig.at(MIDDLE + DELAY - 100).hand);
    assert!(!rig.at(MIDDLE + DELAY + 2_000).hand);
    // Without a disc it does nothing.
    let mut plain = Rig::new(256, true);
    plain.run(vec![(TOUCH, Event::Stop)], TOUCH + 9_600);
    assert_eq!((plain.status().hand, plain.status().speed), (false, 1.0));
}

#[test]
fn a_late_window_changes_nothing() {
    let end = LETS_GO + 72_000;
    // After the push, the window hangs. The report that the rig asks for only reads, so this one never asks.
    let mut busy = Rig::new(256, true);
    busy.run(push(6.0, Weight::Middle, vec![]), end);
    let mut hangs = Rig::new(256, true);
    hangs.run(push(6.0, Weight::Middle, vec![]), LETS_GO + 1_024);
    while hangs.now < end {
        let mut out = vec![SILENCE; 256.min((end - hangs.now) as usize)];
        let now = ns(hangs.now);
        hangs.player.fill(&mut out, Some(ns(hangs.now + 1_744)), || now);
        hangs.now += out.len() as u64;
        hangs.sound.extend(out);
    }
    assert!(busy.sound == hangs.sound);

    // The release itself comes 100 ms late: the disc turns later, and goes just as far.
    let mut late = Rig::new(256, false);
    late.run_late(push(5.0, Weight::Middle, vec![]), end, 4_800);
    let off = late.status().position / f64::from(RATE) - still_place(&late) - hand_way(5.0) - 2.5;
    assert!(!late.status().hand && off.abs() < 0.001, "{off} s off");
    let fastest = late.trace.iter().filter(|s| s.frame > TOUCH).map(|s| s.speed).fold(0.0, f64::max);
    assert!(fastest < 5.05, "{fastest}");
}

#[test]
fn cue_and_a_touch_that_are_late_together_stay_in_their_order() {
    // Cue first, so the track goes to the cue point. The touch then finds a paused deck.
    let mut rig = Rig::new(256, true);
    let events = push(
        6.0,
        Weight::Heavy,
        vec![(LETS_GO + 9_600, Event::Press(Press::CueDown)), (LETS_GO + 9_700, Event::Hand(3, 0.0, true))],
    );
    let mut parts = events;
    let late = parts.split_off(parts.len() - 2);
    rig.run(parts, LETS_GO + 19_200);
    let cue = rig.status().cue as f64;
    assert!(rig.status().hand);
    rig.run(late, LETS_GO + 38_400);
    assert_eq!((rig.status().state, rig.status().position), (State::Paused, cue));
}

/// Rule 55. At one frame the deck does presses first, and a jump under a hand does nothing. A hand lets go, and right after
/// that comes a jump: it counts, also when both come so late that they fall on the same frame. A jump from before the
/// release is still under the hand, and a hand that comes back after the jump doesn't take it away.
#[test]
fn a_press_after_a_release_stays_after_it_also_when_both_are_late() {
    let place = |late: u64, block: usize, jumps: u64, back: Option<u64>| {
        let mut rig = Rig::new(block, false);
        let mut events = vec![
            (TOUCH, Event::Hand(2, 0.0, true)),
            (LETS_GO + 10, Event::Hand(2, 0.0, false)),
            (LETS_GO + jumps, Event::Press(Press::Jump(4.0))),
        ];
        events.extend(back.map(|at| (LETS_GO + at, Event::Hand(3, 0.0, true))));
        events.sort_by_key(|(at, _)| *at);
        rig.run_late(events, LETS_GO + 24_000, late);
        rig.status().position / f64::from(RATE) - START
    };
    for block in [64, 256, 1_000] {
        for late in [0, 1_000, 1_100, 4_800] {
            for jumps in [11, 12, 60] {
                assert_eq!(place(late, block, jumps, None), 2.0, "blocks of {block}, {late} late, {jumps}");
                assert_eq!(place(late, block, jumps, Some(jumps + 1)), 2.0, "touched again: {block}, {late}, {jumps}");
            }
            assert_eq!(place(late, block, 5, None), 0.0, "under the hand: blocks of {block}, {late} late");
        }
    }
}

#[test]
fn no_disc_turns_for_ever() {
    std::thread::scope(|scope| {
        // Into the end, far before the start, and a deck without a track. 12 is the hardest push.
        for (name, len, start, speed) in [
            ("end", 45, 44.0, 40.0),
            ("start", 45, 1.0, -40.0),
            ("end, small", 45, 44.9, 3.0),
            ("nothing", 0, 0.0, 40.0),
        ] {
            for plays in [true, false] {
                scope.spawn(move || {
                    let loaded = if len == 0 { track(1) } else { track(len) };
                    let mut rig = Rig::with(loaded, start, 512, plays && len > 0);
                    rig.run(push(speed, Weight::Heavy, vec![]), LETS_GO + 48_000 * 6);
                    assert!(!rig.status().hand, "{name}: still turns");
                    assert!((0.0..=45.0).contains(&(rig.status().position / f64::from(RATE))), "{name}");
                    if name.starts_with("end") {
                        assert_eq!((rig.status().state, rig.status().position), (State::Paused, 45.0 * 48_000.0));
                    }
                });
            }
        }
    });

    // Without a track at all, the disc is over at once, and the next push works.
    let (mut remote, mut player) = connect(Engine::new(RATE), RATE);
    let mut out = [SILENCE; 256];
    remote.hand(1, 0.0, true, 0);
    remote.push(1, 0.1, 9.0, 0, Weight::Heavy, 1_000_000);
    for i in 0..40u64 {
        player.fill(&mut out, Some(ns(i * 256 + 256)), || ns(i * 256));
    }
    remote.press(Press::Load(track(10)), ns(40 * 256));
    for i in 40..80u64 {
        player.fill(&mut out, Some(ns(i * 256 + 256)), || ns(i * 256));
    }
    let status = remote.report(ns(80 * 256)).status;
    assert!(!status.hand && status.position == 0.0, "{status:?}");
}

/// A push on a deck that stands or plays `from` seconds after the start, and where the edge comes.
struct Over {
    rig: Rig,
    /// The frame of the event at which the disc is at the edge.
    edge: u64,
}

const START_EDGE: f64 = 0.0;
const END_EDGE: f64 = 45.0;

/// How long the disc of `push` needs from its beginning until `to_edge` seconds of music further.
fn time_to(speed: f64, to: f64, slowing: f64, to_edge: f64) -> f64 {
    (0..100_000)
        .map(|i| f64::from(i) * 1e-4)
        .find(|&time| way(speed, to, slowing, time) * speed.signum() >= to_edge * speed.signum())
        .unwrap()
}

/// Pushes the track over the edge, in blocks of 64, 256 and 1000 frames, and gives back the first of them.
fn over(
    edge: f64,
    from: f64,
    plays: bool,
    speed: f64,
    weight: (Weight, f64),
    more: &dyn Fn(u64) -> Vec<(u64, Event)>,
) -> Over {
    let to = if plays { 1.0 } else { 0.0 };
    let mut rigs = [64, 256, 1000].map(|block| {
        let mut rig = Rig::with(track(END_EDGE as usize), from, block, plays);
        // Where the hand holds it, so that one knows when the edge comes.
        rig.run(vec![(TOUCH, Event::Hand(2, 0.0, true))], MOVES);
        let place = rig.status().position / f64::from(RATE);
        let at = LETS_GO - LIFTS + frames(time_to(speed, to, weight.1, edge - place - hand_way(speed)));
        let mut events = push(speed, weight.0, more(at));
        events.remove(0);
        rig.run(events, at + 48_000);
        Over { rig, edge: at }
    });
    let [first, others @ ..] = &mut rigs;
    for other in others {
        assert_eq!(first.edge, other.edge);
        assert!(first.rig.sound == other.rig.sound, "blocks of {} sound different", other.rig.block);
    }
    let [first, ..] = rigs;
    first
}

/// The real place of the deck, from its speed, because its position is cut at the edges. Gives back the lowest and the
/// highest one after `from`, in seconds.
fn real_places(rig: &Rig, from: u64, until: u64) -> (f64, f64) {
    let first = rig.trace.iter().position(|s| s.frame >= from).unwrap();
    let mut place = rig.trace[first].position / f64::from(RATE);
    let (mut low, mut high) = (place, place);
    for two in rig.trace[first..].windows(2).take_while(|two| two[1].frame <= until) {
        place += (two[0].speed + two[1].speed) / 2.0 * secs(two[1].frame - two[0].frame);
        (low, high) = (low.min(place), high.max(place));
    }
    (low, high)
}

#[test]
fn back_over_the_start_the_track_begins_at_once() {
    std::thread::scope(|scope| {
        for weight in WEIGHTS {
            for (plays, speed) in [(true, -10.0), (false, -10.0), (true, -4.0), (false, -4.0)] {
                scope.spawn(move || {
                    let Over { rig, edge } =
                        over(START_EDGE, if speed < -5.0 { 0.9 } else { 0.4 }, plays, speed, weight, &|_| vec![]);
                    // The disc is heard at the edge here.
                    let heard = edge + DELAY + HAND_LATE;
                    assert!(rig.at(heard - 480).hand);
                    let end = rig.status();
                    assert!(!rig.at(heard + 1_920).hand && !end.hand);
                    let (low, _) = real_places(&rig, TURNS, heard + 4_800);
                    assert!(low > -0.001, "{weight:?} {plays} {speed}: {low} s before the start");
                    if plays {
                        let off = end.position / f64::from(RATE) - secs(end.frame - heard);
                        assert_eq!((end.state, end.speed), (State::Playing, 1.0));
                        assert!((-0.001..0.004).contains(&off), "{weight:?} {speed}: {off} s off");
                    } else {
                        assert_eq!((end.state, end.position), (State::Paused, 0.0));
                    }
                });
            }
        }
    });
}

#[test]
fn forward_over_the_end_the_deck_stands_at_the_end() {
    std::thread::scope(|scope| {
        for weight in WEIGHTS {
            for (plays, speed) in [(true, 10.0), (false, 10.0), (true, 4.0), (false, 4.0)] {
                scope.spawn(move || {
                    let Over { rig, edge } =
                        over(END_EDGE, if speed > 5.0 { 44.0 } else { 44.4 }, plays, speed, weight, &|_| vec![]);
                    let heard = edge + DELAY + HAND_LATE;
                    assert!(rig.at(heard - 480).hand);
                    let end = rig.status();
                    assert!(!rig.at(heard + 1_920).hand);
                    assert_eq!((end.state, end.hand, end.position), (State::Paused, false, END_EDGE * f64::from(RATE)));
                    // A deck that plays goes on by itself from the release on, until the path is at rest (rule 63).
                    let (_, high) = real_places(&rig, TURNS, heard + 4_800);
                    let most = END_EDGE + if plays { 0.03 } else { 0.001 };
                    assert!(high < most, "{weight:?} {plays} {speed}: until {high}");
                });
            }
        }
    });
}

#[test]
fn a_touch_right_at_the_edge_catches_the_disc_there() {
    std::thread::scope(|scope| {
        for (edge, speed) in [(START_EDGE, -10.0), (END_EDGE, 10.0)] {
            for plays in [true, false] {
                for after in [-300, -1, 0, 1, 100, 815, 816, 817] {
                    scope.spawn(move || {
                        // It pulls the track back by half a second, holds it, and lets go.
                        let pull = if edge == START_EDGE { 0.5 } else { -0.5 };
                        let touch = |edge: u64| {
                            let at = edge.saturating_add_signed(after);
                            vec![
                                (at, Event::Hand(3, 0.0, true)),
                                (at + 9_600, Event::Hand(3, pull, true)),
                                (at + 30_000, Event::Hand(3, pull, true)),
                            ]
                        };
                        let from = if edge == START_EDGE { 0.9 } else { 44.0 };
                        let Over { rig, .. } = over(edge, from, plays, speed, WEIGHTS[1], &touch);
                        let end = rig.status();
                        assert!(end.hand && end.speed == 0.0);
                        // Before the edge, the disc still had some way to go. After the release, a deck plays a little.
                        let off = end.position / f64::from(RATE) - edge - pull;
                        let most = if after < 0 {
                            0.08
                        } else if after < 816 {
                            0.001
                        } else {
                            0.012
                        };
                        assert!(off.abs() < most, "{edge} {plays} {after}: {off} s off");
                    });
                }
            }
        }
    });
}

#[test]
fn a_hand_can_still_hold_the_track_before_its_start() {
    // From 0.2 s after the start to 0.8 s before it. There it is held for half a second.
    let pull = |rig: &mut Rig| {
        rig.run(vec![(TOUCH, Event::Hand(2, 0.0, true)), (TOUCH + 4_800, Event::Hand(2, 0.0, true))], TOUCH + 9_600);
        let place = rig.status().position / f64::from(RATE);
        let moves = (1..=40).map(|i| (TOUCH + 9_600 + i * 384, Event::Hand(2, -(place + 0.8) * i as f64 / 40.0, true)));
        rig.run(moves.collect(), TOUCH + 52_000);
        assert!(rig.status().hand && rig.status().position == 0.0);
        -(place + 0.8)
    };
    let lets_go = TOUCH + 52_000;
    let last = lets_go + 5 * 384;
    let pushes = |gone: f64, speed: f64| {
        let mut events: Vec<_> =
            (0..=5).map(|i| (lets_go + i * 384, Event::Hand(2, gone + speed * secs(i * 384), true))).collect();
        events.push((last + LIFTS, Event::Push(2, gone + speed * secs(5 * 384), speed, last, Weight::Middle)));
        events
    };
    for plays in [true, false] {
        // Further back: the push is over at once, and the deck is at the start.
        let mut rig = Rig::with(track(45), 0.2, 256, plays);
        let gone = pull(&mut rig);
        rig.run(pushes(gone, -6.0), last + 24_000);
        let end = rig.status();
        assert!(!rig.at(last + LIFTS + DELAY + 2_400).hand);
        let since = secs(end.frame - last - LIFTS - DELAY - HAND_LATE);
        let want = if plays { since } else { 0.0 };
        let off = end.position / f64::from(RATE) - want;
        assert!(off.abs() < 0.004, "{plays}: {off} s off");

        // Forwards: the disc brings the track back over its start, and goes on.
        let mut rig = Rig::with(track(45), 0.2, 256, plays);
        let gone = pull(&mut rig);
        rig.run(pushes(gone, 6.0), last + 48_000);
        let to = if plays { 1.0 } else { 0.0 };
        let at = rig.at(last + DELAY + HAND_LATE + 40_000);
        let place = -0.8 + 6.0 * secs(5 * 384) + way(6.0, to, 5.0, secs(at.frame - last - DELAY - HAND_LATE));
        let off = at.position / f64::from(RATE) - place;
        assert!(at.hand && off.abs() < 0.001, "{plays}: {off} s off");
    }
}

#[test]
fn while_the_end_is_not_known_only_the_start_counts() {
    let sound = vec![[0.5, 0.5]; 10 * RATE as usize];
    for (start, speed) in [(1.0, -10.0), (9.0, 10.0)] {
        let (mut writer, loading) = Track::new(RATE, Some(sound.len() as u64));
        writer.push(&sound).unwrap();
        let mut rig = Rig::with(Loaded { track: loading, beats: Arc::new(Beats::default()) }, start, 256, false);
        rig.run(push(speed, Weight::Middle, vec![]), LETS_GO + 120_000);
        let hand = rig.at(LETS_GO + DELAY + 48_000).hand;
        let end = rig.status().position / f64::from(RATE);
        assert!(!rig.status().hand);
        if speed < 0.0 {
            assert!(!hand && end == 0.0, "{end}");
        } else {
            let place = still_place(&rig) + hand_way(speed) + way(speed, 0.0, 5.0, 2.0);
            assert!(hand && (end - place).abs() < 0.001, "{end}, not {place}");
        }
    }
}

#[test]
fn the_edge_is_right_after_any_drag_and_at_any_rate() {
    // Reports at uneven times, some of them longer apart than `gap` and some at the same moment. A trackpad does this
    // when the computer is busy. The disc must still know where the hand is in the track.
    let mut state = 7_u64;
    let mut random = |most: u64| {
        state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (state >> 33) % most
    };
    for (round, rate) in [44_100, 48_000, 96_000, 44_100].into_iter().cycle().take(60).enumerate() {
        let back = round % 2 == 0;
        let start = if back { 2.0 } else { 18.0 };
        let mut rig = Rig::with(track_at(rate, 20), start, 16 + 48 * (round % 5), false);
        let (mut at, mut gone) = (TOUCH, 0.0);
        let mut events = vec![(at, Event::Hand(2, 0.0, true))];
        for _ in 0..40 {
            let wait = [0, 48, 384, 700, 1_500][random(5) as usize];
            at += wait;
            gone += (random(2_001) as f64 - 1_000.0) * 0.000_02;
            events.push((at, Event::Hand(2, gone, true)));
        }
        let speed = if back { -12.0 } else { 12.0 };
        events.push((at + LIFTS, Event::Push(2, gone, speed, at, Weight::Heavy)));
        rig.run(events, at + 72_000);
        let end = rig.status();
        let edge = if back { 0.0 } else { 20.0 };
        assert_eq!((end.hand, end.position), (false, edge * f64::from(rate)), "round {round}");
        let mut place = start;
        let mut last = TOUCH;
        for status in rig.trace.iter().filter(|s| s.frame > TOUCH) {
            place += status.speed * secs(status.frame - last);
            last = status.frame;
        }
        // The sum of the speeds in blocks isn't exact, but a turn of 12 that misses the edge would be far off.
        assert!((place - edge).abs() < 0.03, "round {round}: {place}");
    }
}

#[test]
fn the_deck_gives_the_real_place_outside_the_track() {
    for plays in [false, true] {
        let mut deck = Engine::new(RATE);
        let mut out = vec![SILENCE; 9_600];
        assert_eq!(deck.real_position(), 0.0);
        deck.press(Stamped { press: Press::Load(track(1)), at: 0, heard: 0 }).unwrap();
        if plays {
            deck.press(Stamped { press: Press::Play, at: 0, heard: 0 }).unwrap();
        }
        for (touch, gone, off) in [(1, -2.0, -2.0), (2, 5.0, 3.0)] {
            let at = deck.status().frame;
            deck.hand(Hand { touch, at, gone: 0.0, on: true }).unwrap();
            deck.hand(Hand { touch, at: at + 960, gone, on: true }).unwrap();
            deck.render(&mut out);
            let status = deck.status();
            // A deck that plays goes on for a moment at each touch.
            assert!((deck.real_position() / f64::from(RATE) - off).abs() < 0.02, "{plays}: {}", deck.real_position());
            assert_eq!(status.position, if off < 0.0 { 0.0 } else { f64::from(RATE) });
        }
    }
}
