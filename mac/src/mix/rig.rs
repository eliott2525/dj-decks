//! Two decks and the mixer behind one output of the sound card.
//!
//! [`Rig::fill`] runs inside the card's deadline. It follows the rules for the code that makes sound in `engine/SPEC.md`:
//! no memory reserved or freed, no lock, no system call. The window only writes numbers into [`Shared`], and each block
//! takes the newest ones.
use deck_core::{Engine, Frame, SILENCE};
use deck_live::{Nanos, Player, Remote};
use mixer_core::{Control, Listen, Meters, Mixer, Move, Outputs};
use std::cell::Cell;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// The longest piece that is made in one go. A card that asks for more gets several.
const PIECE: usize = 4096;

/// The rates that the mixer is made for.
pub const RATES: std::ops::RangeInclusive<u32> = 44_100..=192_000;

const CONTROLS: usize = Control::ALL.len();

/// Numbers that the window and the card's callback share. Nobody waits for anybody.
#[derive(Debug)]
pub struct Shared {
    controls: [AtomicU32; CONTROLS],
    listen: AtomicU8,
    /// Nothing goes out: the card stops soon, or the desk hasn't yet seen which device it is.
    closed: AtomicBool,
    /// The computer slept, and the desk hasn't heard of it yet. Until then, a shared output has only the room.
    slept: AtomicBool,
    /// The two channels, the room, the headphones, and what the two limiters do.
    meters: [AtomicU32; 6],
    /// Blocks that were made since the start. It stands still when the card has stopped asking.
    pub blocks: AtomicU64,
    /// Blocks that took at least as long as they last, with both decks and the mixer.
    pub late: AtomicU64,
    /// The slowest block, as a part of the time it lasts.
    slowest: AtomicU32,
}

impl Shared {
    fn new() -> Self {
        Self {
            controls: Control::ALL.map(|c| AtomicU32::new(c.range().1.to_bits())),
            listen: AtomicU8::new(0),
            closed: AtomicBool::new(false),
            slept: AtomicBool::new(false),
            meters: Default::default(),
            blocks: AtomicU64::new(0),
            late: AtomicU64::new(0),
            slowest: AtomicU32::new(0),
        }
    }

    /// Moves a control. Only the newest place counts, so a fast hand never fills a queue.
    pub fn turn(&self, control: Control, value: f32) {
        if let Some(at) = Control::ALL.iter().position(|c| *c == control) {
            self.controls[at].store(value.to_bits(), Ordering::Relaxed);
        }
    }

    pub fn value(&self, control: Control) -> f32 {
        let at = Control::ALL.iter().position(|c| *c == control).unwrap_or(0);
        f32::from_bits(self.controls[at].load(Ordering::Relaxed))
    }

    pub fn set_listen(&self, to: Listen) {
        self.listen.store(to as u8, Ordering::Release);
    }

    pub fn listen(&self) -> Listen {
        let at = self.listen.load(Ordering::Acquire) as usize;
        Listen::ALL.get(at).copied().unwrap_or(Listen::Room)
    }

    /// Lets the sound rise. A card that was just opened is silent until then.
    pub fn sound(&self) {
        self.closed.store(false, Ordering::Release);
    }

    /// Whether the computer slept, and nobody has said [`Shared::awake`] since.
    pub fn slept(&self) -> bool {
        self.slept.load(Ordering::Acquire)
    }

    /// The desk has heard of it, and has gone back to the room before.
    pub fn awake(&self) {
        self.slept.store(false, Ordering::Release);
    }

    /// The two channels before their faders, the room, the headphones, and what each limiter leaves of them.
    pub fn meters(&self) -> [f32; 6] {
        self.meters.each_ref().map(|m| f32::from_bits(m.load(Ordering::Relaxed)))
    }

    pub fn slowest(&self) -> f32 {
        f32::from_bits(self.slowest.load(Ordering::Relaxed))
    }

    fn show(&self, m: Meters) {
        let [a, b] = m.channels;
        for (to, n) in self.meters.iter().zip([a, b, m.room, m.phones, m.room_held, m.phones_held]) {
            to.store(n.to_bits(), Ordering::Relaxed);
        }
    }
}

/// Everything that makes sound. It belongs to the card's callback while the card runs.
#[derive(Debug)]
pub struct Rig {
    rate: u32,
    decks: [Player<Engine>; 2],
    mixer: Mixer,
    /// The controls as the mixer knows them. Not a number until it was told.
    told: [u32; CONTROLS],
    outputs: Outputs,
    sound: [Vec<Frame>; 2],
    room: Vec<Frame>,
    phones: Vec<Frame>,
    shared: Arc<Shared>,
}

/// Makes two empty decks and a mixer. The two [`Remote`]s stay with the window.
pub fn rig(rate: u32) -> ([Remote; 2], Rig) {
    let deck = || deck_live::connect(Engine::with_key_lock_state(rate, Some(stretch_own::make), true), rate);
    let ((left, a), (right, b)) = (deck(), deck());
    let rig = Rig {
        rate,
        decks: [a, b],
        mixer: Mixer::new(rate),
        told: [f32::NAN.to_bits(); CONTROLS],
        outputs: Outputs::new(rate),
        sound: [vec![SILENCE; PIECE], vec![SILENCE; PIECE]],
        room: vec![SILENCE; PIECE],
        phones: vec![SILENCE; PIECE],
        shared: Arc::new(Shared::new()),
    };
    ([left, right], rig)
}

fn nanos(frames: usize, rate: u32) -> u64 {
    frames as u64 * 1_000_000_000 / u64::from(rate.max(1))
}

impl Rig {
    pub fn shared(&self) -> Arc<Shared> {
        self.shared.clone()
    }

    /// Another card, or the same one after a pause. Only while no card runs: it reserves memory. Tracks, places and
    /// loops stay. It is silent until [`Shared::sound`], and rises then.
    pub fn restart(&mut self, rate: u32) {
        for deck in &mut self.decks {
            deck.set_rate(rate);
        }
        if rate != self.rate {
            self.rate = rate;
            self.mixer = Mixer::new(rate);
            self.told = [f32::NAN.to_bits(); CONTROLS];
        }
        self.outputs = Outputs::new(rate);
        self.shared.closed.store(true, Ordering::Release);
    }

    /// The computer slept. What the clocks said before counts no more. While nobody could look, somebody may have put
    /// speakers on the output of the headphones, so from the first number on it has only the room.
    pub fn woke(&mut self) {
        for deck in &mut self.decks {
            deck.restart_clock();
        }
        // Also a switch to the room that was still on its way.
        self.outputs.close();
        if self.shared.listen().shares() {
            self.shared.set_listen(Listen::Room);
        }
        self.shared.slept.store(true, Ordering::Release);
    }

    /// The card asks for the next frames, with `channels` numbers each. `leaves` is when the first one reaches the
    /// speaker, on the same clock as `clock`.
    pub fn fill(&mut self, out: &mut [f32], channels: usize, leaves: Option<Nanos>, clock: impl Fn() -> Nanos) {
        let frames = out.len().checked_div(channels).unwrap_or(0);
        if frames == 0 {
            return;
        }
        let start = clock();
        for ((control, told), now) in Control::ALL.into_iter().zip(&mut self.told).zip(&self.shared.controls) {
            let new = now.load(Ordering::Relaxed);
            if new != *told && self.mixer.turn(Move { control, value: f32::from_bits(new), at: 0 }).is_ok() {
                *told = new;
            }
        }
        // In this order: the desk says what to hear before it opens the way, and before it has dealt with a sleep.
        let open = !self.shared.closed.load(Ordering::Acquire);
        let slept = self.shared.slept();
        let listen = self.shared.listen();
        let listen = open.then_some(if slept && listen.shares() { Listen::Room } else { listen });

        let mut done = 0;
        for out in out.chunks_mut(PIECE * channels) {
            let n = out.len() / channels;
            // The mixer holds everything back for its limiter, so it is heard that much later.
            let late = nanos(done + self.mixer.delay(), self.rate);
            let leaves = leaves.map(|t| t.saturating_add(late));
            for (deck, sound) in self.decks.iter_mut().zip(&mut self.sound) {
                // Both decks begin at the same moment, whatever the first one took.
                let first = Cell::new(true);
                let sound = sound.get_mut(..n).unwrap_or_default();
                deck.fill(
                    sound,
                    leaves,
                    || if first.replace(false) { start + nanos(done, self.rate) } else { clock() },
                );
            }
            let [a, b] = &self.sound;
            let sound = [a, b].map(|s| s.get(..n).unwrap_or_default());
            let (room, phones) =
                (self.room.get_mut(..n).unwrap_or_default(), self.phones.get_mut(..n).unwrap_or_default());
            self.mixer.render(sound, room, phones);
            self.outputs.write(listen, room, phones, out, channels);
            done += n;
        }
        self.shared.show(self.mixer.meters());
        let part = clock().saturating_sub(start) as f64 / nanos(frames, self.rate).max(1) as f64;
        self.shared.late.fetch_add(u64::from(part >= 1.0), Ordering::Relaxed);
        self.shared.slowest.store(self.shared.slowest().max(part as f32).to_bits(), Ordering::Relaxed);
        self.shared.blocks.fetch_add(1, Ordering::Release);
    }
}

/// Where the card finds the [`Rig`]. The callback only tries the lock, and is silent for a block when it is taken: that
/// happens only while the card is being changed.
#[derive(Debug)]
pub struct Stage(Mutex<Rig>, Arc<Shared>);

impl Stage {
    pub fn new(rig: Rig) -> Arc<Self> {
        let shared = rig.shared();
        Arc::new(Self(Mutex::new(rig), shared))
    }

    /// For the thread that opens a card, before it starts. Also after a panic in the callback, which locks everybody out.
    pub fn restart(&self, rate: u32) {
        self.0.clear_poison();
        self.0.lock().unwrap_or_else(|e| e.into_inner()).restart(rate);
    }

    /// The card stops soon: lets the sound fall in 10 ms.
    pub fn hush(&self) {
        self.1.closed.store(true, Ordering::Release);
    }

    /// Lets the presses that still wait take effect without any sound, after the last card has gone. The decks go on for
    /// 50 ms: longer than the fall of a pause.
    pub fn settle(&self, from: Nanos) {
        const BLOCK: usize = 256;
        let mut rig = self.0.lock().unwrap_or_else(|e| e.into_inner());
        // With long blocks a press can wait for longer than that. This takes the ones that a deck already has at once.
        let rate = rig.rate;
        for deck in &mut rig.decks {
            deck.set_rate(rate);
        }
        let mut out = [0.0; 2 * BLOCK];
        for block in 0..(rig.rate as usize / 20).div_ceil(BLOCK) {
            let now = from + nanos(block * BLOCK, rig.rate);
            rig.fill(&mut out, 2, None, || now);
        }
    }

    /// For the card's callback.
    pub fn fill(
        &self,
        out: &mut [f32],
        channels: usize,
        slept: bool,
        leaves: Option<Nanos>,
        clock: impl Fn() -> Nanos,
    ) {
        match self.0.try_lock() {
            Ok(mut rig) => {
                if slept {
                    rig.woke();
                }
                rig.fill(out, channels, leaves, clock);
            }
            Err(_) => out.fill(0.0),
        }
    }
}
