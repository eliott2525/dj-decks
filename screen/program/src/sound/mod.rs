//! The sound card. It asks the engine for blocks on a thread of its own, and that thread waits for nobody. When there is no
//! card, a pretend one asks for them at the same pace, so that everything else goes on.
use crate::{
    clock::{self, MS, Nanos, frames_to_nanos},
    deck::DeckHandle,
};
use deck_core::{Engine, Frame, SILENCE};
use deck_live::Player;
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, RecvTimeoutError, SyncSender, sync_channel},
    },
    thread::{self, JoinHandle},
    time::Duration,
};

#[cfg(any(target_os = "macos", all(target_os = "linux", feature = "card")))]
mod card;
#[cfg(any(all(target_os = "linux", feature = "card"), test))]
mod choice;
#[cfg(target_os = "macos")]
mod mac;

/// The rate without a card, and the block that a pretend card asks for: 5.3 ms.
pub const RATE: u32 = 48_000;
pub const BLOCK: usize = 256;
/// After `--card`: a USB card, or else another one, and never the sound of a screen. The panel takes this by itself.
pub const AUTO: &str = "auto";

/// The last thing before the card: nothing louder than full volume, and nothing that isn't a number.
pub fn protect(out: &mut [Frame]) {
    for sample in out.as_flattened_mut() {
        *sample = if sample.is_finite() { sample.clamp(-1.0, 1.0) } else { 0.0 };
    }
}

/// A pretend card with a pretend clock: the sound that belongs to a moment is made when that moment comes.
pub struct Steps {
    player: Player<Engine>,
    next: Nanos,
    out: Vec<Frame>,
    /// Sees each block, for a test.
    pub heard: Option<Vec<Frame>>,
}

impl Steps {
    pub fn new(player: Player<Engine>, start: Nanos) -> Steps {
        Steps { player, next: start, out: vec![SILENCE; BLOCK], heard: None }
    }

    /// Makes all blocks that a card would have asked for until `now`.
    pub fn until(&mut self, now: Nanos) {
        let lasts = frames_to_nanos(BLOCK as u64, RATE);
        while self.next <= now {
            let at = self.next;
            // One block of sound is still in the card, so this one leaves after it.
            self.player.fill(&mut self.out, Some(at + lasts), || at);
            protect(&mut self.out);
            if let Some(heard) = &mut self.heard {
                heard.extend(&self.out);
            }
            self.next += lasts;
        }
    }
}

/// A pretend card on the real clock. It has room for two blocks: while one plays, the thread makes the next.
pub struct Pretend {
    stop: Arc<AtomicBool>,
    thread: JoinHandle<Player<Engine>>,
}

impl Pretend {
    pub fn start(mut player: Player<Engine>) -> std::io::Result<Pretend> {
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        let thread = thread::Builder::new().name("pretend card".into()).spawn(move || {
            clock::be_exact();
            player.set_rate(RATE);
            let mut out = vec![SILENCE; BLOCK];
            let start = clock::now();
            let at = |block: u64| start + frames_to_nanos(block * BLOCK as u64, RATE);
            let mut block = 0;
            while !stopped.load(Ordering::Acquire) {
                clock::sleep_until(at(block));
                // The block before has played to its end, and the card has nothing left. It goes on with the first one that
                // can still be in time, as a real card would after such a hole.
                while clock::now() >= at(block + 1) {
                    block += 1;
                }
                player.fill(&mut out, Some(at(block + 1)), clock::now);
                protect(&mut out);
                block += 1;
            }
            player
        })?;
        Ok(Pretend { stop, thread })
    }

    pub fn finish(self) -> Option<Player<Engine>> {
        self.stop.store(true, Ordering::Release);
        self.thread.join().ok()
    }
}

/// Holds the player inside the callback of a card, and sends it back when the card lets go of the callback.
#[cfg_attr(not(any(target_os = "macos", feature = "card")), allow(dead_code))]
struct Lent {
    player: Option<Player<Engine>>,
    back: SyncSender<Player<Engine>>,
}

impl Drop for Lent {
    fn drop(&mut self) {
        if let Some(player) = self.player.take()
            && !thread::panicking()
        {
            let _ = self.back.send(player);
        }
    }
}

#[cfg_attr(not(any(target_os = "macos", feature = "card")), allow(dead_code))]
fn lend(player: Player<Engine>) -> (Lent, Receiver<Player<Engine>>) {
    let (back, returned) = sync_channel(1);
    (Lent { player: Some(player), back }, returned)
}

/// Why a card doesn't play, and the player, unless the card kept it.
type Refused = (Option<Box<Player<Engine>>>, String);

/// Waits a moment for a card to give the player back.
fn returned(back: &Receiver<Player<Engine>>) -> Result<Player<Engine>, RecvTimeoutError> {
    back.recv_timeout(Duration::from_nanos(800 * MS))
}

/// Without a card on Linux: this program was built without `--features card`.
#[cfg(not(any(target_os = "macos", all(target_os = "linux", feature = "card"))))]
mod card {
    use super::*;

    pub struct Card {}

    impl Card {
        pub fn open(player: Player<Engine>, _wanted: Option<&str>) -> Result<Card, Refused> {
            Err((Some(Box::new(player)), "this deck-screen was built without --features card".into()))
        }

        pub fn name(&self) -> &str {
            ""
        }

        pub fn changed(&self) -> bool {
            false
        }

        pub fn close(self) -> Receiver<Player<Engine>> {
            sync_channel(1).1
        }
    }

    pub fn rate(_wanted: Option<&str>) -> Option<u32> {
        None
    }
}

/// The rate of the card that will be used, for the first engine.
pub fn rate(wanted: Option<&str>) -> u32 {
    card::rate(wanted).unwrap_or(RATE)
}

enum Playing {
    Card(card::Card),
    Pretend(Pretend),
    /// The card took the player with it.
    Lost,
}

/// Keeps the sound going, on a thread of its own, because asking for the cards of a computer can take a while. Goes to
/// another card when the owner chooses one, or when the one that plays goes away.
pub struct Sound {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

/// Without a card that this user may use, there is nothing to ask for on Linux: ALSA would write ten lines about it, each
/// second.
fn has_card() -> bool {
    let is_card = |path: &std::path::Path| {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        name.starts_with("controlC") && std::fs::File::open(path).is_ok()
    };
    !cfg!(target_os = "linux")
        || std::fs::read_dir("/dev/snd").is_ok_and(|dir| dir.flatten().any(|entry| is_card(&entry.path())))
}

/// How often it looks for another card.
const LOOK: Duration = Duration::from_millis(250);

impl Sound {
    /// `wanted` is a part of the name of a card.
    pub fn start(player: Player<Engine>, deck: Arc<DeckHandle>, wanted: Option<String>) -> std::io::Result<Sound> {
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        let thread = thread::Builder::new().name("sound".into()).spawn(move || {
            let wanted = wanted.as_deref();
            let mut why = String::new();
            let mut playing = open(player, wanted, &mut why);
            deck.set_silent(!matches!(playing, Playing::Card(_)));
            let mut turns = 0_u32;
            while !stopped.load(Ordering::Acquire) {
                thread::park_timeout(LOOK);
                turns = turns.wrapping_add(1);
                playing = match playing {
                    Playing::Card(card) if card.changed() => match returned(&card.close()) {
                        Ok(player) => open(player, wanted, &mut why),
                        // It broke, or it holds on to the player. The deck gets a new engine with the same track.
                        Err(_) => Playing::Lost,
                    },
                    // Another try each second.
                    Playing::Pretend(pretend)
                        if turns.is_multiple_of(4) && has_card() && card::rate(wanted).is_some() =>
                    {
                        match pretend.finish() {
                            Some(player) => open(player, wanted, &mut why),
                            None => Playing::Lost,
                        }
                    }
                    Playing::Lost => {
                        let (remote, player) = crate::deck::engine(rate(wanted));
                        deck.replace(remote, clock::now());
                        open(player, wanted, &mut why)
                    }
                    same => same,
                };
                deck.set_silent(!matches!(playing, Playing::Card(_)));
            }
            // The card must be silent before the program goes.
            match playing {
                Playing::Card(card) => drop(returned(&card.close())),
                Playing::Pretend(pretend) => drop(pretend.finish()),
                Playing::Lost => {}
            }
        })?;
        Ok(Sound { stop, thread: Some(thread) })
    }
}

impl Drop for Sound {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            thread.thread().unpark();
            let _ = thread.join();
        }
    }
}

fn open(player: Player<Engine>, wanted: Option<&str>, before: &mut String) -> Playing {
    let mut say = |words: String| {
        if *before != words {
            eprintln!("{words}");
            *before = words;
        }
    };
    let player = match card::Card::open(player, wanted) {
        Ok(card) => {
            say(format!("Sound card: {}", card.name()));
            return Playing::Card(card);
        }
        Err((Some(player), why)) => {
            say(format!("No sound: {why}. The deck goes on without it."));
            *player
        }
        Err((None, why)) => {
            say(format!("No sound: {why}"));
            return Playing::Lost;
        }
    };
    match Pretend::start(player) {
        Ok(pretend) => Playing::Pretend(pretend),
        Err(_) => Playing::Lost,
    }
}
