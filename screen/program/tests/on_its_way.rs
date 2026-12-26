//! A press takes a moment until the deck has done it, and with some cards a long one. The deck must know what is on its way
//! (rules C2, C11, D4, D10, Q1 and W16 of `../SPEC.md`, and rule 22a of the engine). The cards are pretended, and so is
//! the clock. Each track sounds only on the left or only on the right, so what is heard tells which one it is.
use deck_board::{Edge, Top};
use deck_controls::{Act, Button};
use deck_core::{Beats, CHUNK, Engine, Frame, SILENCE, State, Track, TrackWriter, Wheel};
use deck_face::{OnDeck, Scene};
use deck_live::Player;
use deck_screen::{
    clock::{MS, Nanos, SECOND},
    deck::{self, DeckHandle},
    sound::RATE,
};
use std::sync::Arc;

const START: Nanos = 10 * SECOND;
const LOUD: f32 = 0.5;
/// Key lock calculates both sides together, and 1e-13 of one can stay in the other. Nothing below -120 dB counts.
const HEARD: f32 = 1e-6;
/// The last fall of a stop, and a little more.
const FALL: usize = RATE as usize / 80;

/// A card that asks for blocks when it wants to.
struct Card {
    player: Player<Engine>,
    /// When it asks for the next block.
    next: Nanos,
    /// The sizes of the next blocks, the last one first. Without any, `usual`.
    blocks: Vec<usize>,
    usual: usize,
    /// Everything that it was given.
    out: Vec<Frame>,
}

struct Test {
    deck: DeckHandle,
    card: Card,
    now: Nanos,
    ticked: Nanos,
    /// The tracks that were loaded. Those with an even number sound on the left.
    loads: usize,
}

/// The cards of the tests by hand: the usual size of a block, those before it, and when the first one comes.
const CARDS: [(&str, usize, &[usize], Nanos); 5] = [
    ("steady", 256, &[], 0),
    ("big blocks", 2048, &[], 0),
    // The one that found it: a card that first asks for a lot, and then for little.
    ("one long block", 128, &[5000, 128, 128, 128], 0),
    ("grows", 256, &[256, 256, 256, 4096, 4096, 256, 4096], 0),
    ("late", 256, &[], 400 * MS),
];

/// It sounds only on this side.
fn whole(side: usize) -> Arc<Track> {
    let mut piece = [0.0; 2];
    piece[side % 2] = LOUD;
    Track::repeating(RATE, &[piece; CHUNK], 60 * RATE as usize / CHUNK)
}

/// Two beats a second.
fn beats() -> Option<Arc<Beats>> {
    Some(Arc::new(Beats::new((0..120).map(|beat| f64::from(beat * RATE / 2)))))
}

impl Test {
    fn new(usual: usize, blocks: &[usize], late: Nanos) -> Test {
        let (remote, player) = deck::engine(RATE);
        let blocks = blocks.iter().rev().copied().collect();
        let card = Card { player, next: START + late, blocks, usual, out: Vec::new() };
        Test { deck: DeckHandle::new(remote, START), card, now: START, ticked: START, loads: 0 }
    }

    fn until(&mut self, end: Nanos) {
        while self.now < end {
            self.now = end.min(self.ticked + 16 * MS);
            let card = &mut self.card;
            while card.next <= self.now {
                let (at, from) = (card.next, card.out.len());
                card.out.resize(from + card.blocks.pop().unwrap_or(card.usual), SILENCE);
                let lasts = |frames: usize| frames as u64 * SECOND / u64::from(RATE);
                card.player.fill(&mut card.out[from..], Some(at + lasts(card.usual)), || at);
                card.next += lasts(card.out.len() - from);
            }
            if self.now >= self.ticked + 16 * MS {
                self.ticked = self.now;
                self.deck.tick(self.now);
            }
        }
    }

    fn wait(&mut self, ms: u64) {
        self.until(self.now + ms * MS);
    }

    fn load(&mut self, track: Arc<Track>) {
        let frames = 60 * u64::from(RATE);
        let on = OnDeck { rate: RATE, frames, read: track.decoded(), ..OnDeck::default() };
        self.deck.load(track, beats(), on, self.now);
        self.loads += 1;
    }

    /// The next track, on the other side.
    fn next(&mut self) {
        self.load(whole(self.loads));
    }

    fn down(&self, button: Button) {
        self.deck.act(Act::Down(button), self.now);
    }

    fn deck(&self) -> deck_face::Deck {
        self.deck.deck(self.now).0
    }

    /// Whether the screen asks before it loads a song, as in rules Q1 and Q2.
    fn asks(&self) -> bool {
        Scene { deck: self.deck(), ..Scene::default() }.playing()
    }

    /// In beats.
    fn place(&self) -> f64 {
        self.deck().place / f64::from(RATE / 2)
    }

    /// Something of this side was heard since this frame.
    fn heard(&self, side: usize, from: usize) -> bool {
        self.card.out[from..].iter().any(|frame| frame[side].abs() > HEARD)
    }
}

/// Q1: a new song, at each moment after a Play or a Cue.
#[test]
fn a_song_is_never_loaded_over_a_play_that_is_on_its_way() {
    for button in [Button::Play, Button::Cue] {
        for (name, usual, blocks, late) in CARDS {
            for wait in (0..600).step_by(3) {
                let mut test = Test::new(usual, blocks, late);
                test.next();
                // The deck knows of the first track, or not even that.
                test.wait(if wait % 2 == 0 { 2 } else { 300 });
                assert!(!test.asks(), "{name}: a new track plays nothing");
                test.down(button);
                test.wait(wait);
                if !test.asks() {
                    // The screen loads it at once.
                    let from = test.card.out.len();
                    test.next();
                    test.wait(2000);
                    let heard = test.heard(0, from);
                    panic!("{name}, {button:?}: no question after {wait} ms. The old song is heard: {heard}");
                }
            }
        }
    }
    // An empty deck never asks, whatever is pressed.
    let mut test = Test::new(256, &[], 0);
    for wait in [0, 10, 100] {
        test.down(Button::Play);
        assert!(!test.asks(), "{wait}");
        test.wait(wait);
    }
}

/// D4: when the old one was started since the choice, the music goes on with the new one, also when it lands before the
/// Play has arrived. And it doesn't when the old one was stopped, also when that is still on its way.
#[test]
fn the_music_goes_on_or_not_also_when_the_press_is_still_on_its_way() {
    for (name, usual, blocks, late) in CARDS {
        for wait in [0, 1, 5, 20, 60, 95, 120, 300] {
            for (stops, does) in [(false, State::Playing), (true, State::Paused)] {
                let mut test = Test::new(usual, &[], late);
                test.next();
                test.wait(500);
                test.deck.coming(Some(test.now));
                // The stick is slow, so the keys work on the old one again.
                test.wait(2100);
                test.card.blocks.extend(blocks.iter().rev());
                test.down(Button::Play);
                if stops {
                    test.wait(700);
                    test.card.blocks.extend(blocks.iter().rev());
                    test.down(Button::Play);
                }
                test.wait(wait);
                test.next();
                test.wait(1000);
                let deck = test.deck();
                assert_eq!((deck.status.track, deck.state), (2, does), "{name}: {wait} ms, {stops}");
            }
        }
    }
}

/// D4: Play while Cue is held keeps the old track playing. It doesn't stand still, so that press isn't for the new one.
#[test]
fn play_under_a_held_cue_is_for_the_track_that_sounds() {
    let mut test = Test::new(256, &[], 0);
    test.next();
    test.wait(300);
    test.down(Button::Cue);
    test.wait(300);
    test.deck.coming(Some(test.now));
    test.wait(100);
    test.down(Button::Play);
    test.wait(100);
    test.deck.act(Act::Up(Button::Cue), test.now);
    test.wait(300);
    assert_eq!((test.deck().status.track, test.deck().state), (1, State::Playing));
    test.next();
    test.wait(300);
    assert_eq!((test.deck().status.track, test.deck().state), (2, State::Playing));
}

/// A track of a minute, of which this many beats were read.
fn partly(beats: usize) -> (TrackWriter, Arc<Track>) {
    let (mut writer, track) = Track::new(RATE, Some(60 * u64::from(RATE)));
    writer.push(&vec![[LOUD; 2]; beats * RATE as usize / 2]).expect("room");
    (writer, track)
}

/// C11: with 20 beats read, two jumps of 8 land on 16, and a third one does nothing. However fast they come.
#[test]
fn jumps_count_once_however_far_apart_they_are() {
    for (name, usual, blocks, late) in CARDS {
        for apart in [0, 10, 30, 60, 90, 99, 101, 150, 400] {
            let mut test = Test::new(usual, &[], late);
            let (_writer, track) = partly(20);
            test.load(track);
            test.wait(500);
            test.card.blocks.extend(blocks.iter().rev());
            for _ in 0..3 {
                test.deck.act(Act::Jump(8.0), test.now);
                test.wait(apart);
            }
            test.wait(1000);
            assert_eq!(test.place(), 16.0, "{name}: {apart} ms apart");
        }
    }
}

/// W16: a finger that slides sends place after place, and the last one counts.
#[test]
fn a_finger_lands_where_it_is_however_slow_the_deck_answers() {
    for (name, usual, blocks, late) in CARDS {
        for apart in [0, 16, 48, 96, 112, 160, 320] {
            let mut test = Test::new(usual, &[], late);
            test.next();
            test.wait(500);
            test.card.blocks.extend(blocks.iter().rev());
            for part in [0.5, 0.25, 0.75, 0.3] {
                test.deck.act(Act::Place(part), test.now);
                test.wait(apart);
            }
            test.wait(1000);
            let all = whole(0).len().expect("whole") as f64 / f64::from(RATE / 2);
            // The screen says how long the track is, and that is a little more than what is in it.
            assert!((test.place() - 0.3 * all.max(120.0)).abs() < 0.001, "{name}: {} after {apart} ms", test.place());
        }
    }
}

/// C2: each press turns a switch to its other state, also when the deck answers much later.
#[test]
fn a_switch_turns_once_for_each_press_however_slow_the_deck_answers() {
    for apart in [0, 100, 390, 410, 700] {
        for presses in 1..=4 {
            // The first block comes after 5 seconds.
            let mut test = Test::new(256, &[], 5 * SECOND);
            for _ in 0..presses {
                test.down(Button::Quantize);
                test.down(Button::KeyLock);
                test.wait(apart);
            }
            test.wait(6000);
            let status = test.deck().status;
            let on = presses % 2 == 0;
            assert_eq!((status.quantize, status.key_lock), (on, on), "{presses} presses, {apart} ms apart");
        }
    }
}

/// D10: at the end of what was read, the deck is stopped by itself. A DJ who pauses it at that moment doesn't start it
/// again.
#[test]
fn a_pause_at_the_end_of_what_was_read_stays_a_pause() {
    for early in (0..60).step_by(2) {
        let mut test = Test::new(1024, &[], 0);
        let (_writer, track) = partly(4);
        let on = OnDeck { rate: RATE, frames: 60 * u64::from(RATE), ..OnDeck::default() };
        let load = test.deck.load(track, None, on, test.now);
        test.deck.lost(load, true);
        test.wait(300);
        test.down(Button::Play);
        test.wait(2060 - early);
        test.down(Button::Play);
        test.wait(1000);
        assert_eq!(test.deck().state, State::Paused, "{early}");
    }
}

/// D10: a stick hangs for 5 seconds after 4.5 seconds of the song were read, and Play is pressed meanwhile. The deck plays
/// what it has. When the stick goes on before that ends, nothing is heard of it. Later, the deck has stopped there, and one
/// Play goes on from that place. No Play is lost, and none counts twice.
#[test]
fn a_stick_that_hangs_while_the_first_seconds_play() {
    for (hangs, stops) in [(3900, false), (4300, false), (4600, true), (6000, true)] {
        let mut test = Test::new(256, &[], 0);
        let (writer, track) = partly(9);
        let mut writer = Some(writer);
        let load = test.deck.load(track, None, OnDeck { rate: RATE, ..OnDeck::default() }, test.now);
        test.wait(500);
        let from = test.now;
        test.down(Button::Play);
        test.wait(500);
        // The show says so when nothing came for a second.
        test.deck.lost(load, true);
        let mut states = vec![State::Playing];
        while test.now < from + 12 * SECOND {
            if test.now >= from + hangs * MS
                && let Some(mut writer) = writer.take()
            {
                writer.push(&vec![[LOUD; 2]; 40 * RATE as usize]).expect("room");
                writer.finish();
                test.deck.lost(load, false);
            }
            test.wait(20);
            let state = test.deck().state;
            if states.last() != Some(&state) {
                states.push(state);
            }
        }
        if !stops {
            assert_eq!(states, [State::Playing], "{hangs}");
            assert!((test.place() / 2.0 - 12.0).abs() < 0.05, "{hangs}: {}", test.place());
            continue;
        }
        assert_eq!(states, [State::Playing, State::Paused], "{hangs}");
        assert!((4.4..=4.5).contains(&(test.place() / 2.0)), "{hangs}: {}", test.place());
        let place = test.place();
        test.down(Button::Play);
        test.wait(1000);
        assert_eq!(test.deck().state, State::Playing);
        assert!((test.place() - place - 2.0).abs() < 0.05, "{hangs}: {place} {}", test.place());
    }
}

/// A new sound card goes on with what was on its way, and counts from the start again.
#[test]
fn another_engine_begins_with_nothing_on_its_way() {
    let mut test = Test::new(256, &[], 0);
    let (_writer, track) = partly(20);
    test.load(track);
    test.wait(300);
    // The old card never answers any more.
    test.card.next += 1000 * SECOND;
    for _ in 0..2 {
        test.down(Button::Play);
        test.deck.act(Act::Jump(4.0), test.now);
    }
    test.wait(100);
    let player = test.deck.replace(RATE, test.now);
    (test.card.player, test.card.next) = (player, test.now);
    test.wait(300);
    // The new one does what the old one didn't do any more, once.
    assert_eq!((test.place(), test.deck().state, test.asks()), (8.0, State::Paused, false));
    test.deck.act(Act::Jump(8.0), test.now);
    test.wait(300);
    assert_eq!((test.place(), test.deck().state, test.asks()), (16.0, State::Paused, false));
}

/// B12: one wheel takes the record out of the hand on the other, and it goes on evenly. The drawn wheel reports every
/// 16 ms, and the real one every millisecond.
#[test]
fn a_record_that_goes_to_the_other_wheel_runs_evenly() {
    for drawn_first in [false, true] {
        let mut test = Test::new(64, &[], 0);
        test.deck.set_wheel(Wheel::JOG);
        test.next();
        test.wait(300);
        let mut speeds = Vec::new();
        for (drawn, speed) in [(drawn_first, 1.5), (!drawn_first, 2.0)] {
            speeds.clear();
            for ms in 0..480 {
                let gone = speed * ms as f64 / 1000.0;
                match drawn {
                    true if ms % 16 == 0 => test.deck.hand(gone, ms == 0, true, test.now),
                    true => {}
                    false => test.deck.wheel(gone, if ms == 0 { Top::Down } else { Top::Holds }, test.now),
                }
                test.wait(1);
                // The first one is over by then.
                if ms > 100 {
                    speeds.push(test.deck().status.speed);
                }
            }
        }
        let (low, high) = speeds.iter().fold((f64::MAX, f64::MIN), |(low, high), v| (low.min(*v), high.max(*v)));
        assert!(low > 1.98 && high < 2.02, "drawn first: {drawn_first}, the speed goes from {low} to {high}");
    }
}

struct Dice(u64);

impl Dice {
    fn throw(&mut self) -> u64 {
        // SplitMix64.
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: u64) -> u64 {
        self.throw() % n
    }

    fn one<T: Copy>(&mut self, of: &[T]) -> T {
        of[self.below(of.len() as u64) as usize]
    }
}

/// Random hands on a random card. As long as the screen would load a song without a question, nothing of the track on the
/// deck begins to sound, and neither does it after the load. Gives back how many songs were loaded like that.
fn script(seed: u64) -> u64 {
    let mut dice = Dice(seed);
    let late = dice.one(&[0, 0, 300, 2000]) * MS;
    let mut test = Test::new(dice.one(&[64, 256, 441, 1024]), &[], late);
    test.next();
    // Since when each side must be silent, in frames of the output.
    let mut silent: [Option<usize>; 2] = [None; 2];
    let (mut looked, mut free, mut hand_until, mut loads) = (0, false, 0, 0);
    // A song that was chosen: when, when it lands, and whether the deck was free.
    let mut coming: Option<(Nanos, Nanos)> = None;
    for step in 0..300 {
        let pause = dice.one(&[0, 1, 1, 2, 3, 5, 10, 20, 50, 200]) * MS + dice.below(MS);
        test.until(test.now + pause);
        for at in looked..test.card.out.len() {
            for (side, since) in silent.iter().enumerate() {
                let Some(since) = *since else { continue };
                let loud = |at: usize| test.card.out[at][side].abs();
                // In the first 2 ms of a start, the volume still rises while it falls, and under a hand it goes on with its
                // own change (rules 5 and 68 of the engine).
                let rises = test.now > hand_until && at > since + FALL / 5 && loud(at) > loud(at - 1) + 1e-3;
                let sounds = rises || at >= since + FALL && loud(at) > HEARD;
                assert!(!sounds, "seed {seed}, step {step}: side {side} sounds at frame {at}, silent since {since}");
            }
        }
        looked = test.card.out.len();
        free = !test.asks();
        let on = (test.loads - 1) % 2;
        if free && test.now > hand_until {
            silent[on] = silent[on].or(Some(looked));
        }
        if test.deck().status.track == test.loads as u64 {
            silent[1 - on] = silent[1 - on].or(Some(looked));
        }
        if let Some((_, lands)) = coming
            && test.now >= lands
        {
            coming = None;
            loads += u64::from(free);
            // On a deck that is free, the old one stays silent. Another one falls when this load has arrived.
            silent[1 - on] = None;
            test.next();
            continue;
        }
        let since = coming.map(|(since, _)| since);
        // While a song comes and the deck stands still, these don't reach it (D4).
        let mut starts = |button: Button| {
            if !(free && since.is_some_and(|since| test.now - since < 2 * SECOND)) {
                silent[on] = None;
            }
            test.down(button);
        };
        match dice.below(20) {
            0..=3 if coming.is_none() => {
                if free || dice.below(3) == 0 {
                    let long = dice.one(&[0, 0, 5, 40, 300, 2500]) * MS;
                    coming = Some((test.now, test.now + long));
                    test.deck.coming(Some(test.now));
                }
            }
            4..=8 => starts(Button::Play),
            9 | 10 => starts(Button::Cue),
            11 | 12 => test.deck.act(Act::Up(Button::Cue), test.now),
            13 => {
                let act = [
                    Act::Down(Button::Four),
                    Act::Down(Button::LoopOut),
                    Act::Down(Button::LoopIn),
                    Act::Down(Button::Slip),
                    Act::Down(Button::Quantize),
                    Act::Jump(4.0),
                    Act::Jump(-1.0),
                    Act::Place(0.5),
                    Act::Place(0.1),
                ];
                test.deck.act(dice.one(&act), test.now);
            }
            14 => {
                silent[on] = None;
                let speed = dice.one(&[-8.0, -2.0, 0.0, 3.0, 9.0]);
                let from = test.now;
                for ms in [0, 8, 16, 24] {
                    test.until(from + ms * MS);
                    test.deck.hand(speed * ms as f64 / 1000.0, ms == 0, ms < 24, test.now);
                }
                hand_until = test.now + 5 * SECOND;
            }
            15 => test.card.usual = dice.one(&[64, 256, 441, 1024, 4096]),
            16 => test.card.blocks.push(dice.one(&[64, 5000, 5000, 9000])),
            17 if dice.below(3) == 0 => {
                // The card asks for nothing for a while, or the computer sleeps.
                test.card.next += dice.one(&[10, 20, 20, 50, 50, 100, 100, 300, 3000]) * MS;
                if dice.below(2) == 0 {
                    test.card.player.restart_clock();
                }
            }
            18 if dice.below(8) == 0 => {
                // The card is gone, and the engine with it. The new one goes on.
                test.card.player = test.deck.replace(RATE, test.now);
            }
            19 => {
                // The edge, also over a hand and over a song that comes. One way, or to and fro. While a song comes and
                // the deck stands still, it moves nothing (B13).
                if !(free && since.is_some_and(|since| test.now + 50 * MS - since < 2 * SECOND)) {
                    silent[on] = None;
                    hand_until = test.now + 5 * SECOND;
                }
                let (speed, back) = (dice.one(&[-9.0, -1.0, 0.2, 2.0, 9.0]), dice.one(&[1.0, -1.0]));
                let (from, rests) = (test.now, dice.one(&[4, 8]));
                for n in 0..6 {
                    test.until(from + n * rests * MS);
                    let moved = speed * (rests * MS) as f64 / SECOND as f64 * if n < 3 { 1.0 } else { back };
                    test.deck.wheel_nudge(Edge { plays: moved / 20.0, stands: moved }, test.now);
                }
            }
            _ => {}
        }
    }
    let _ = free;
    // It isn't busy for ever.
    test.card.next = test.card.next.min(test.now);
    test.deck.act(Act::Up(Button::Cue), test.now);
    test.wait(3000);
    if test.deck().state != State::Paused {
        test.down(Button::Play);
        test.wait(1000);
    }
    assert!(!test.asks(), "seed {seed}: {:?}", test.deck());
    loads
}

/// `DECK_SCRIPTS=2000` plays that many, and `DECK_SEED=7` begins with that one.
#[test]
fn random_hands_never_hear_a_song_that_was_replaced() {
    let number = |name: &str, usual: u64| std::env::var(name).ok().map_or(usual, |n| n.parse().expect("a number"));
    let (scripts, first) = (number("DECK_SCRIPTS", 12), number("DECK_SEED", 0));
    let loads: u64 = (first..first + scripts).map(script).sum();
    println!("{scripts} scripts: {loads} songs were loaded on a deck that was free");
    assert!(loads > scripts, "{loads}");
}

/// The edge turns a paused deck on a random card, and buttons are pressed meanwhile (rule B13). At the end, the deck stands
/// where these presses put it. After a Cue that is the cue point to the frame, and each jump goes by its beats.
fn edge_script(seed: u64) {
    let mut dice = Dice(seed ^ 0xed6e);
    let mut test = Test::new(dice.one(&[64, 256, 441, 1024, 4096]), &[], 0);
    // The real wheel tells of itself each millisecond, and the drawn one 60 times a second.
    let every = dice.one(&[1, 16]);
    test.deck.set_wheel(if every == 1 { Wheel::JOG } else { Wheel::default() });
    test.next();
    test.wait(500);
    test.deck.act(Act::Place(0.5), test.now);
    for button in [Button::Quantize, Button::Slip] {
        if dice.below(2) == 0 {
            test.down(button);
        }
    }
    test.wait(500);
    let start = test.deck().place;
    let mut story = format!("seed {seed}: blocks of {}, every {every} ms", test.card.usual);
    let mut presses: Vec<_> = (0..1 + dice.below(4)).map(|_| 100 + dice.below(400)).collect();
    presses.sort_unstable();
    let speed = dice.one(&[-1.5, -0.4, 0.1, 0.9]);
    // How far the presses since the last Cue moved the deck, in beats.
    let (mut cue, mut moved, mut held, mut stops) = (false, 0.0, false, false);
    for ms in 1..=600 {
        test.wait(1);
        if ms % every == 0 {
            let stands = speed * every as f64 / 1000.0;
            let edge = Edge { plays: stands / 20.0, stands };
            if every == 1 { test.deck.wheel_nudge(edge, test.now) } else { test.deck.nudge(edge, test.now) }
        }
        if dice.below(150) == 0 {
            // The computer is busy, and all that was pressed comes late.
            let late = dice.one(&[5, 20, 60, 300]);
            test.card.next += late * MS;
            stops = true;
            story += &format!(", at {ms} the card stops for {late} ms");
        }
        while presses.first() == Some(&ms) {
            presses.remove(0);
            if std::mem::take(&mut held) {
                test.deck.act(Act::Up(Button::Cue), test.now);
            }
            // The board says so a moment after the finger.
            let when = test.now - dice.one(&[0, 0, 200, 1000, 3000, 5000]) * 1000;
            let act = dice.one(&[
                Act::Down(Button::Cue),
                Act::Down(Button::Cue),
                Act::Jump(8.0),
                Act::Jump(-8.0),
                Act::LoopSize(4.0),
            ]);
            test.deck.act(act, when);
            story += &format!(", at {ms} {act:?} from {} us before", (test.now - when) / 1000);
            match act {
                Act::Jump(by) => moved += by,
                Act::Down(Button::Cue) => (cue, moved, held) = (true, 0.0, true),
                _ => {}
            }
        }
    }
    if held {
        test.deck.act(Act::Up(Button::Cue), test.now);
    }
    // The card was away for up to a few seconds.
    test.wait(5000);
    let deck = test.deck();
    let beat = f64::from(RATE / 2);
    let from = if cue { deck.status.cue as f64 } else { start };
    let far = (deck.place - from) / beat - moved;
    // Without a Cue, the turn itself is in it: at most 0.9 seconds, and a jump is 4. Reports that wait for a card that stopped
    // come all at one frame, which is a very fast hand, and nobody can say how far that runs out.
    let most = if cue { 0.0 } else { 2.5 };
    assert!(far.abs() <= most || stops && !cue, "{story}: {far} beats beside\n{deck:?}");
    assert_eq!((deck.state, deck.status.hand), (State::Paused, false), "{story}");
}

/// `DECK_SCRIPTS` and `DECK_SEED`, as above.
#[test]
fn random_presses_while_the_edge_turns_leave_the_deck_where_they_say() {
    let number = |name: &str, usual: u64| std::env::var(name).ok().map_or(usual, |n| n.parse().expect("a number"));
    let (scripts, first) = (number("DECK_SCRIPTS", 100), number("DECK_SEED", 0));
    (first..first + scripts).for_each(edge_script);
}

/// `cargo test -p deck-screen --test on_its_way -- --ignored --nocapture`: how long the lock of the buttons is held when a
/// track of an hour goes (rule P1). It needs 1.3 GB.
#[test]
#[ignore = "for measuring"]
fn an_hour_of_sound_goes() {
    let mut test = Test::new(256, &[], 0);
    let (mut writer, track) = Track::new(RATE, None);
    let piece = vec![[LOUD; 2]; CHUNK];
    for _ in 0..3600 * RATE as usize / CHUNK {
        writer.push(&piece).expect("room");
    }
    writer.finish();
    test.load(track);
    test.wait(300);
    test.load(whole(1));
    let mut longest = std::time::Duration::ZERO;
    for _ in 0..500 {
        test.wait(1);
        let start = std::time::Instant::now();
        test.deck();
        longest = longest.max(start.elapsed());
    }
    println!("the longest look at the deck took {:.3} ms", longest.as_secs_f64() * 1e3);
}
