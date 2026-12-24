//! A player that is often busy, behind a Linux that keeps 63 messages and then drops the newest. The person who attacked the
//! first version found a stuck Cue this way. The world here is made without `Stage`, so that it can't share its mistakes.
use std::collections::{HashMap, HashSet, VecDeque};

use board_message::{Button, Flags, Message, News, Reader, SIZE, TOO_LATE, Why};
use board_tapes::Dice;
use board_watch::pins::{Use, gp};
use board_watch::{Board, LOOK, Looks};

const BUTTONS: [Button; 3] = [Button::Play, Button::Cue, Button::LoopIn];
const END: u64 = 20_000_000;
/// In the last second nothing goes wrong and no finger moves, so then nothing may be held any more.
const CALM: u64 = END - 1_000_000;
/// The player's clock shows this much more than the board's.
const APART: u64 = 5_000_000;

#[derive(Default)]
struct World {
    /// One message waits in the board, up to 63 in Linux.
    chip: Option<[u8; SIZE]>,
    linux: VecDeque<[u8; SIZE]>,
    /// When each press was made, and which ones the player did.
    made: Vec<(Button, u64)>,
    done: HashSet<(Button, u64)>,
    /// When the player saw that something was wrong.
    signs: Vec<u64>,
    held: HashMap<Button, bool>,
}

impl World {
    fn hear(&mut self, now: u64, news: News) {
        match news {
            News::Down { button, at } => {
                assert_ne!(self.held.insert(button, true), Some(true), "{button:?} goes down twice at {now}");
                let near = self.made.iter().filter(|m| m.0 == button).min_by_key(|m| (m.1 + APART).abs_diff(at));
                let near = *near.unwrap_or_else(|| panic!("nobody ever pressed {button:?}"));
                // While the player is busy for a long time, its idea of the board's clock gets worse, but never by much.
                assert!((near.1 + APART).abs_diff(at) <= 25_000, "{button:?} at {at}, but the last one was {near:?}");
                assert!(now <= at + TOO_LATE, "{button:?} was made at {at} and done at {now}");
                assert!(self.done.insert(near), "{near:?} is done twice");
            }
            News::Up { button, why, .. } => {
                assert_eq!(self.held.insert(button, false), Some(true), "{button:?} comes up without a press");
                if why != Why::Finger {
                    self.signs.push(now);
                }
            }
            News::Fault(_) | News::Gone(_) | News::Here { .. } => self.signs.push(now),
            _ => {}
        }
    }
}

fn live(seed: u64) -> (usize, usize) {
    let mut dice = Dice(seed);
    let mut world = World::default();
    let mut board = Board::new(7, Flags(Flags::SIMULATED));
    let mut reader = Reader::new();
    let mut looks = Looks { pins: !(1 << gp(Use::Hand)), tempo: [2_048; 2], angle: None };
    // A wheel that turns makes a message each millisecond, and then 63 of them are soon full.
    let wheel = seed.is_multiple_of(2);
    let mut fingers = BUTTONS.map(|b| (b, false, dice.from(20_000, 300_000)));
    let (mut open, mut next_plug) = (false, dice.from(1_000, 2_000_000));
    let (mut busy, mut next_busy) = (0, 0);
    for t in (0..END).step_by(LOOK as usize) {
        let now = t + APART;
        for (button, down, next) in &mut fingers {
            if t < *next || t >= CALM && !*down {
                continue;
            }
            *down = !*down;
            *next = t + dice.from(15_000, if *down { 200_000 } else { 400_000 });
            looks.pins ^= 1 << gp(Use::Key(*button));
            if *down {
                world.made.push((*button, t));
            }
        }
        looks.angle = wheel.then_some((t / 1_000 * 7 % 16_384) as u16);
        board.look(t as u32, &looks);
        if t.is_multiple_of(1_000)
            && open
            && let Some(message) = world.chip.take()
            && world.linux.len() < 63
        {
            world.linux.push_back(message);
        }
        if world.chip.is_none()
            && let Some(message) = board.draft()
        {
            board.sent(&message);
            world.chip = Some(message.write());
        }

        if t >= next_plug && t < CALM || t == CALM && !open {
            open = !open;
            world.linux.clear();
            let mut news = Vec::new();
            if open {
                reader.opened(now, &mut |n| news.push(n));
                busy = busy.max(t + dice.from(0, 200_000));
            } else {
                reader.closed(now, &mut |n| news.push(n));
            }
            news.into_iter().for_each(|n| world.hear(now, n));
            assert!(open || world.held.values().all(|held| !held), "the cable is out: {:?}", world.held);
            next_plug = t + if open { dice.from(100_000, 4_000_000) } else { dice.from(1_000, 700_000) };
        }
        if t >= next_busy && t < CALM {
            let long = dice.from(0, 9) == 0;
            busy = busy.max(t + if long { dice.from(100_000, 3_000_000) } else { dice.from(0, 90_000) });
            next_busy = busy + dice.from(20_000, 700_000);
        }
        busy = busy.min(CALM + 100_000);
        // The player looks each millisecond, when it isn't busy.
        if t % 1_000 == 500 && t >= busy && open {
            let mut news = Vec::new();
            while let Some(message) = world.linux.pop_front() {
                assert!(Message::read(&message).is_ok());
                reader.take(now, &message, &mut |n| news.push(n));
            }
            reader.quiet(now, &mut |n| news.push(n));
            news.into_iter().for_each(|n| world.hear(now, n));
            for button in BUTTONS {
                let told = world.held.get(&button).copied().unwrap_or(false);
                assert_eq!(told, reader.held().has(button), "the reader forgot {button:?} at {t}");
            }
        }
    }
    assert!(world.held.values().all(|held| !held), "stuck: {:?}", world.held);
    let mut lost = 0;
    for (button, at) in world.made.iter().filter(|m| !world.done.contains(m)) {
        // The longest that the player is busy or the cable is out, one after the other.
        let until = at + APART + 4_500_000;
        assert!(
            world.signs.iter().any(|s| (at + APART..until).contains(s)),
            "{button:?} at {at} is lost without a sign"
        );
        lost += 1;
    }
    (world.done.len(), lost)
}

#[test]
fn nothing_sticks_and_nothing_is_lost_in_silence_when_the_player_is_slow() {
    let (mut done, mut lost) = (0, 0);
    for seed in 0..600 {
        let (d, l) = std::panic::catch_unwind(|| live(seed)).unwrap_or_else(|_| panic!("seed {seed}"));
        (done, lost) = (done + d, lost + l);
    }
    println!("{done} presses done, {lost} not done and shown");
    assert!(done > 50_000 && lost > 5_000);
}
