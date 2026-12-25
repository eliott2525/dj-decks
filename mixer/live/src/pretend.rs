//! Players and a sound card that exist only in software. Their clocks run in calculated time, so an hour takes seconds and
//! every run gives the same numbers. Nothing here is a real device, and nothing is played or saved.
#![allow(clippy::indexing_slicing, clippy::expect_used)]

use crate::{Blocks, Feed, LiveMixer, Nanos, Source, View, Watch, input};
use mixer_core::{Control, Frame, SILENCE};
use std::rc::Rc;

/// The number that a player sends as its frame `i`, counted by its own clock since the start of the run.
pub type Sound = Rc<dyn Fn(u64) -> Frame>;

#[derive(Clone)]
pub struct Player {
    /// How much faster than the clock of the mixer's card its clock is, in millionths.
    pub ppm: f64,
    /// Frames that it sends in one go.
    pub piece: usize,
    /// Each piece comes up to this many frames late, always other ones.
    pub late: usize,
    /// When it is there: from and to, in seconds. In between it goes on counting, as a player goes on when its cable is out.
    pub there: Vec<(f64, f64)>,
    pub sound: Sound,
}

impl Player {
    pub fn new(ppm: f64, sound: impl Fn(u64) -> Frame + 'static) -> Self {
        Self { ppm, piece: 128, late: 0, there: vec![(0.0, f64::INFINITY)], sound: Rc::new(sound) }
    }

    /// Is there only at these times.
    pub fn there(self, there: &[(f64, f64)]) -> Self {
        Self { there: there.to_vec(), ..self }
    }

    pub fn pieces(self, piece: usize, late: usize) -> Self {
        Self { piece, late, ..self }
    }
}

fn during(times: &[(f64, f64)], seconds: f64) -> bool {
    times.iter().any(|&(from, to)| from <= seconds && seconds < to)
}

/// How the two players reach the mixer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wires {
    /// Both into the inputs of the mixer's card. Its clock counts for them, so `ppm`, `piece` and `late` mean nothing.
    Card,
    /// Each one with a clock and a connection of its own.
    Own,
}

/// Everything that happens in one run.
#[derive(Clone)]
pub struct Scene {
    pub rate: u32,
    pub wires: Wires,
    pub players: [Player; 2],
    /// Frames in one block of the mixer's card, and its number of inputs and outputs.
    pub block: usize,
    pub ins: usize,
    pub outs: usize,
    /// When the mixer's card is away: from and to, in seconds.
    pub away: Vec<(f64, f64)>,
    /// Whether a driver says that the card is away. Otherwise it only stops asking.
    pub told: bool,
    /// What a hand does: when, in seconds, and what. In the order of the moments.
    pub hands: Vec<(f64, Control, f32)>,
    pub seconds: f64,
}

impl Scene {
    pub fn new(wires: Wires, players: [Player; 2], seconds: f64) -> Self {
        Self {
            rate: 48_000,
            wires,
            players,
            block: 128,
            ins: 4,
            outs: 4,
            away: Vec::new(),
            told: true,
            hands: Vec::new(),
            seconds,
        }
    }

    pub fn hands(self, hands: &[(f64, Control, f32)]) -> Self {
        Self { hands: hands.to_vec(), ..self }
    }

    pub fn away(self, away: &[(f64, f64)]) -> Self {
        Self { away: away.to_vec(), ..self }
    }

    /// The mixer for this scene, and the two ends that the players hold.
    pub fn mixer(&self) -> (LiveMixer, Vec<Feed>) {
        match self.wires {
            Wires::Card => (LiveMixer::new(self.rate, Source::card()), Vec::new()),
            Wires::Own => {
                let [(a, one), (b, two)] = self.players.each_ref().map(|p| {
                    let blocks = Blocks { piece: p.piece, card: self.block, late: p.late.max(48) };
                    input(self.rate, blocks)
                });
                let sources = [one, two].map(|inlet| Source::Own(Box::new(inlet)));
                (LiveMixer::new(self.rate, sources), vec![a, b])
            }
        }
    }
}

/// Always the same numbers, that look random (splitmix64, public domain).
struct Dice(u64);

impl Dice {
    fn unit(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) >> 11) as f64 / (1_u64 << 53) as f64
    }
}

/// A player with a connection of its own: it sends whole pieces, and says nothing when it goes.
struct Sender {
    player: Player,
    feed: Feed,
    rate: u32,
    made: u64,
    /// When the next piece arrives, in seconds.
    next: f64,
    dice: Dice,
    on: bool,
    piece: Vec<Frame>,
}

impl Sender {
    fn new(player: Player, feed: Feed, rate: u32, seed: u64) -> Self {
        let mut it = Self {
            piece: vec![SILENCE; player.piece],
            player,
            feed,
            rate,
            made: 0,
            next: 0.0,
            dice: Dice(seed),
            on: false,
        };
        it.plan();
        it
    }

    fn plan(&mut self) {
        let rate = f64::from(self.rate);
        let ready = (self.made + self.player.piece as u64) as f64 / (rate * (1.0 + self.player.ppm * 1e-6));
        self.next = self.next.max(ready + self.dice.unit() * self.player.late as f64 / rate);
    }

    /// Sends every piece that arrives until this moment.
    fn until(&mut self, seconds: f64) {
        while self.next <= seconds {
            let there = during(&self.player.there, self.next);
            if there && !self.on {
                self.feed.start(self.rate).expect("the same rate");
            }
            self.on = there;
            if there {
                for (i, x) in self.piece.iter_mut().enumerate() {
                    *x = (self.player.sound)(self.made + i as u64);
                }
                self.feed.push(&self.piece, to_nanos(self.next));
            }
            self.made += self.player.piece as u64;
            self.plan();
        }
    }
}

fn to_nanos(seconds: f64) -> Nanos {
    (seconds * 1e9) as Nanos
}

/// Plays a scene. `see` gets the time in seconds, what a window would show, and the block that the card got. While the card
/// is away the block is silent, because nothing comes out of it. Gives back everything that came out, with `outs` numbers
/// for each frame.
pub fn play(scene: &Scene, mut see: impl FnMut(f64, &View, &[f32])) -> Vec<f32> {
    let (mut mixer, feeds) = scene.mixer();
    let shared = mixer.shared();
    let rate = f64::from(scene.rate);
    let mut senders: Vec<Sender> = feeds
        .into_iter()
        .zip(&scene.players)
        .zip(1..)
        .map(|((feed, player), seed)| Sender::new(player.clone(), feed, scene.rate, seed))
        .collect();
    let blocks = (scene.seconds * rate / scene.block as f64) as u64;
    let mut all = Vec::with_capacity(blocks as usize * scene.block * scene.outs);
    let (mut input, mut out) = (vec![0.0; scene.block * scene.ins], vec![0.0; scene.block * scene.outs]);
    let (mut watch, mut hands, mut was_away) = (Watch::default(), scene.hands.iter().peekable(), false);
    for k in 1..=blocks {
        let first = k * scene.block as u64;
        // Just after the moment, so that a piece that ends at the same time is there.
        let seconds = first as f64 / rate + 1e-6;
        for sender in &mut senders {
            sender.until(seconds);
        }
        while let Some((_, control, value)) = hands.next_if(|(at, _, _)| *at <= seconds) {
            shared.turn(*control, *value);
        }
        let away = during(&scene.away, seconds);
        if away {
            if !was_away && scene.told {
                shared.card_gone();
            }
            out.fill(0.0);
        } else {
            if scene.wires == Wires::Card {
                // What the card measured during the block before this moment.
                for (i, frame) in input.chunks_exact_mut(scene.ins).enumerate() {
                    let at = first - scene.block as u64 + i as u64;
                    let sounds = scene
                        .players
                        .iter()
                        .map(|p| if during(&p.there, at as f64 / rate) { (p.sound)(at) } else { SILENCE });
                    for (to, x) in frame.iter_mut().zip(sounds.flatten()) {
                        *to = x;
                    }
                }
            }
            mixer.fill(&input, scene.ins, &mut out, scene.outs, to_nanos(seconds));
        }
        was_away = away;
        let view = shared.look(&mut watch, to_nanos(seconds));
        see(seconds, &view, &out);
        all.extend_from_slice(&out);
    }
    all
}

/// One of the outputs, counted from 1.
pub fn output(all: &[f32], outs: usize, number: usize) -> Vec<f32> {
    all.iter().skip(number - 1).step_by(outs).copied().collect()
}

/// How many frames pass between the moment when a player has a sound and the moment for which the card gets it. A single
/// number that isn't 0 goes through, with clocks that agree. For [`Wires::Card`] it includes the block that the card needs to
/// bring it. What the card needs to play a block comes on top, and only a real one can tell.
pub fn delay(wires: Wires, piece: usize, block: usize) -> usize {
    const AT: u64 = 30_011;
    let one = |i: u64| if i == AT { [0.5; 2] } else { SILENCE };
    let player = Player::new(0.0, one).pieces(piece, 0);
    let mut scene = Scene::new(wires, [player.clone(), player], 1.0);
    scene.block = block;
    let open = [Control::Slider(mixer_core::Channel::A), Control::Main].map(|c| (0.0, c, 1.0));
    let room = output(&play(&scene.hands(&open), |_, _, _| ()), 4, 1);
    let loudest = (0..room.len()).max_by(|&a, &b| room[a].abs().total_cmp(&room[b].abs())).expect("some sound");
    // The first block is asked for when one block of time has passed.
    loudest + block - AT as usize
}
