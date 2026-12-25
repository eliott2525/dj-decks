//! Rule 55 of `engine/SPEC.md`: touches, releases and presses count in the order in which they were made. Also on a card that
//! stops for a moment, so that many of them come late together, and on one that changes.
use deck_core::{Beats, Engine, Loaded, Press, SILENCE, Track};
use deck_live::connect;
use std::sync::Arc;
use std::thread;

const MS: u64 = 1_000_000;
/// The random part begins here, on a deck that stands still at 40 seconds.
const BEGINS: u64 = 2000 * MS;

struct Dice(u64);

impl Dice {
    fn below(&mut self, many: u64) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let z = (self.0 ^ (self.0 >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        let z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        (z ^ (z >> 31)) % many
    }

    fn pick(&mut self, from: &[u64]) -> u64 {
        from[self.below(from.len() as u64) as usize]
    }
}

#[derive(Debug, Clone, Copy)]
enum Does {
    /// A hand comes down, or lets go. It never moves the track.
    Hand(bool),
    Jump(i8),
    /// The card asks for nothing for so many milliseconds.
    Stops(u64),
    Card(u32),
}

/// What happens, and how many beats the track must go: a jump under a hand does nothing.
fn script(dice: &mut Dice, stops: bool, cards: bool) -> (Vec<(u64, Does)>, i64) {
    let (mut all, mut beats, mut at, mut on) = (Vec::new(), 0, BEGINS, false);
    for _ in 0..30 + dice.below(40) {
        at += dice.pick(&[50_000, 300_000, MS, 5 * MS, 30 * MS]);
        let does = match dice.below(20) {
            0 | 1 if stops => Does::Stops(dice.pick(&[3, 10, 40, 200])),
            2 if cards => Does::Card([44_100, 48_000, 96_000][dice.below(3) as usize]),
            0..=9 => {
                on = !on;
                Does::Hand(on)
            }
            n => {
                let by = if n % 2 == 0 { 4 } else { -4 };
                beats += if on { 0 } else { i64::from(by) };
                Does::Jump(by)
            }
        };
        all.push((at, does));
    }
    all.push((at + MS, Does::Hand(false)));
    (all, beats)
}

/// Gives what went wrong.
fn run(seed: u64, on: &Loaded, stops: bool, cards: bool) -> Option<String> {
    let mut dice = Dice(seed);
    let mut out = vec![SILENCE; dice.pick(&[64, 256, 441, 1024, 4096]) as usize];
    let (all, beats) = script(&mut dice, stops, cards);
    let end = all.last()?.0 + 1000 * MS;
    let (mut remote, mut player) = connect(Engine::new(48_000), 48_000);
    let (mut now, mut next, mut rate, mut touch, mut done) = (1000 * MS, 1000 * MS, 48_000, 1, 0);
    remote.press(Press::Load(on.clone()), now);
    // A hand brings it to the middle.
    for (gone, on, ms) in [(0.0, true, 300), (40.0, true, 400), (40.0, false, 500)] {
        remote.hand(1, gone, on, now + ms * MS);
    }
    while now < end {
        now += MS / 4;
        while let Some(&(when, does)) = all.get(done).filter(|(when, _)| *when <= now) {
            done += 1;
            match does {
                Does::Hand(on) => {
                    touch += u64::from(on);
                    remote.hand(touch, 0.0, on, when);
                }
                Does::Jump(by) => remote.press(Press::Jump(f64::from(by)), when),
                Does::Stops(ms) => next = next.max(now + ms * MS),
                Does::Card(other) => {
                    rate = other;
                    player.set_rate(rate);
                }
            }
        }
        while next <= now {
            let lasts = out.len() as u64 * 1_000_000_000 / u64::from(rate);
            player.fill(&mut out, Some(now + lasts), || now);
            next += lasts;
        }
    }
    let status = remote.report(now).status;
    let went = (status.position / 48_000.0 - 40.0) * 2.0;
    let good = (went - beats as f64).abs() < 0.001 && !status.hand;
    (!good).then(|| format!("seed {seed}, blocks of {}: {went} beats and not {beats}: {all:?}", out.len()))
}

fn many(stops: bool, cards: bool) {
    let frames = vec![[0.1; 2]; 48_000 * 160];
    let beats = Arc::new(Beats::steady(120.0, 0.0, 48_000, frames.len() as u64));
    let on = Loaded { track: Track::from_frames(48_000, &frames), beats };
    let wrong: Vec<String> = thread::scope(|scope| {
        let on = &on;
        let parts: Vec<_> = (0..4)
            .map(|part| {
                scope.spawn(move || (0..75).filter_map(|n| run(4 * n + part, on, stops, cards)).collect::<Vec<_>>())
            })
            .collect();
        parts.into_iter().flat_map(|part| part.join().unwrap()).collect()
    });
    assert!(wrong.is_empty(), "{} of 300 are wrong, such as {}", wrong.len(), wrong[0]);
}

#[test]
fn on_a_card_that_is_never_late() {
    many(false, false);
}

#[test]
fn on_a_card_that_stops_for_a_moment() {
    many(true, false);
}

#[test]
fn on_a_card_that_stops_and_changes() {
    many(true, true);
}
