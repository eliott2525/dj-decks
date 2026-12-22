//! Grain machines for the tests of key lock. They don't stretch well. They show what the deck does with them.
//!
//! All but [`Machine::Smooth`] give back the middle of their material as it is. So on a track whose frames say their own
//! place, the output says which place each grain got.
//!
//! Each one checks at every call what `core::Stretch` promises to a machine, and gives a very loud sound where the deck must
//! not play it. What they saw is in a diary for each thread, because the deck hides its machines.

use deck_core::{Frame, MakeStretch, Stretch};
use std::cell::RefCell;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Machine {
    /// One grain for every two output frames, so each frame is on the line to two thirds of a frame.
    Tiny,
    Small,
    /// Sizes that fit no block and no other size, and a grain that isn't in the middle of what it completes.
    Odd,
    /// Overlaps its grains, so it adds no click of its own.
    Smooth,
}

pub const MACHINES: [Machine; 4] = [Machine::Tiny, Machine::Small, Machine::Odd, Machine::Smooth];

#[derive(Debug, Clone, Copy)]
pub struct Sizes {
    pub hop: usize,
    pub reach: usize,
    pub behind: usize,
    pub lead: usize,
}

impl Machine {
    pub fn sizes(self) -> Sizes {
        let (hop, reach, behind, lead) = match self {
            Machine::Tiny => (2, 2, 1, 0),
            Machine::Small => (32, 64, 16, 2),
            Machine::Odd => (100, 333, 70, 3),
            Machine::Smooth => (512, 512, 512, 1),
        };
        Sizes { hop, reach, behind, lead }
    }

    pub fn make(self) -> MakeStretch {
        match self {
            Machine::Tiny => |_| Box::new(Grains::new(Machine::Tiny)),
            Machine::Small => |_| Box::new(Grains::new(Machine::Small)),
            Machine::Odd => |_| Box::new(Grains::new(Machine::Odd)),
            Machine::Smooth => |_| Box::new(Grains::new(Machine::Smooth)),
        }
    }

    /// How many output frames the sound may be from its line, when the speed changes the place by 16% at most: inside a
    /// grain it moves at normal speed, and the place of a grain is a whole frame.
    pub fn loose(self) -> f64 {
        let Sizes { hop, behind, .. } = self.sizes();
        match self {
            Machine::Smooth => f64::INFINITY,
            _ => behind.max(hop - 1 - behind.min(hop - 1)) as f64 * 0.16 + 1.0,
        }
    }
}

/// One call of [`Stretch::grain`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Made {
    /// The first output frame of the block that was being made, from [`block_begins`].
    pub block: u64,
    pub machine: usize,
    /// Counts from 0 after each `begin`.
    pub grain: usize,
    pub moved: usize,
    /// What `material[reach]` was.
    pub place: Frame,
    /// A number made of the whole material: two different ones hardly ever give the same.
    pub material: u64,
}

#[derive(Debug, Default)]
struct Diary {
    made: Vec<Made>,
    room: usize,
    block: u64,
    machines: usize,
    wrong: Option<String>,
}

thread_local! {
    static DIARY: RefCell<Diary> = RefCell::default();
}

/// Forgets the diary, and keeps the next `room` grains. Call it before the deck is made.
pub fn listen(room: usize) {
    DIARY.with_borrow_mut(|diary| *diary = Diary { made: Vec::with_capacity(room), room, ..Diary::default() });
}

pub fn block_begins(frame: u64) {
    DIARY.with_borrow_mut(|diary| diary.block = frame);
}

/// The grains since [`listen`].
#[track_caller]
pub fn grains() -> Vec<Made> {
    DIARY.with_borrow(|diary| {
        assert!(diary.made.len() < diary.room, "the diary is full");
        diary.made.clone()
    })
}

/// The first promise that was broken since the last call.
pub fn broken() -> Option<String> {
    DIARY.with_borrow_mut(|diary| diary.wrong.take())
}

struct Grains {
    machine: Machine,
    sizes: Sizes,
    id: usize,
    /// Grains since `begin`. `None` before the first one.
    grain: Option<usize>,
    window: Box<[f32]>,
    /// The half of the last grain that the next one completes.
    tail: Box<[Frame]>,
}

impl Grains {
    fn new(machine: Machine) -> Grains {
        let sizes = machine.sizes();
        let id = DIARY.with_borrow_mut(|diary| {
            diary.machines += 1;
            diary.machines
        });
        let turn = |i: usize| std::f64::consts::PI * (i as f64 + 0.5) / sizes.hop as f64;
        Grains {
            machine,
            sizes,
            id,
            grain: None,
            window: (0..2 * sizes.hop).map(|i| (0.5 - 0.5 * turn(i).cos()) as f32).collect(),
            tail: vec![[0.0; 2]; sizes.hop].into(),
        }
    }

    fn wrong(&self, material: &[Frame], moved: usize, out: &[Frame]) -> Option<&'static str> {
        let Sizes { hop, reach, .. } = self.sizes;
        let Some(grain) = self.grain else { return Some("a grain before begin") };
        if material.len() != 2 * reach {
            return Some("the material has another size than 2 x reach");
        }
        if out.len() != hop {
            return Some("the place for the sound has another size than hop");
        }
        if grain > 0 && moved > 2 * hop {
            return Some("moved is more than 2 x hop");
        }
        let bad = material.iter().flatten().any(|side| !side.is_finite());
        bad.then_some("the material has a number that isn't one")
    }
}

impl Stretch for Grains {
    fn hop(&self) -> usize {
        self.sizes.hop
    }

    fn reach(&self) -> usize {
        self.sizes.reach
    }

    fn behind(&self) -> usize {
        self.sizes.behind
    }

    fn lead(&self) -> usize {
        self.sizes.lead
    }

    fn begin(&mut self) {
        self.grain = Some(0);
        self.tail.fill([0.0; 2]);
    }

    fn grain(&mut self, material: &[Frame], moved: usize, out: &mut [Frame]) {
        if let Some(wrong) = self.wrong(material, moved, out) {
            // The message is made here, and memory reserved in a block stops the run. That is fine for a broken promise.
            DIARY.with_borrow_mut(|diary| {
                diary.wrong.get_or_insert_with(|| format!("{wrong}: grain {:?} of {:?}", self.grain, self.machine));
            });
            out.fill([0.0; 2]);
            return;
        }
        let Sizes { hop, reach, behind, lead } = self.sizes;
        let grain = self.grain.unwrap_or(0);
        self.grain = Some(grain + 1);
        DIARY.with_borrow_mut(|diary| {
            if diary.made.len() < diary.room {
                let made = Made {
                    block: diary.block,
                    machine: self.id,
                    grain,
                    moved,
                    place: material[reach],
                    material: number_of(material),
                };
                diary.made.push(made);
            }
        });
        if self.machine == Machine::Smooth {
            for i in 0..hop {
                let [now, next] = [i, i + hop].map(|i| material[i].map(|side| side * self.window[i]));
                out[i] = [self.tail[i][0] + now[0], self.tail[i][1] + now[1]];
                self.tail[i] = next;
            }
        } else {
            out.copy_from_slice(&material[reach - behind..reach - behind + hop]);
        }
        if grain < lead {
            out.fill([1000.0; 2]);
        }
    }
}

fn number_of(material: &[Frame]) -> u64 {
    material
        .iter()
        .flatten()
        .fold(0xcbf2_9ce4_8422_2325, |sum, side| (sum ^ u64::from(side.to_bits())).wrapping_mul(0x100_0000_01b3))
}
