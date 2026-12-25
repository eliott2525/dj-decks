//! A pretended board that drives the engine without a screen: a wheel that says anything, and the board next to a window.
use board_message::{Button, SIZE};
use board_tapes::{Line, Stage};
use deck_board::{Feel, Top};
use deck_core::{Beats, Engine, SILENCE, State, Track};
use deck_live::Player;
use deck_screen::{
    board::Link,
    clock::{MS, Nanos},
    deck::{self, DeckHandle},
    events::Hands,
    sound::RATE,
};
use std::sync::Arc;

/// A deck with a track of 60 seconds, of silence, on a clock of its own.
struct Deck {
    deck: Arc<DeckHandle>,
    card: Card,
    now: Nanos,
}

/// A sound card that counts, and whose sound leaves this long after it was asked for.
struct Card {
    player: Player<Engine>,
    next: Nanos,
    delay: Nanos,
}

impl Card {
    fn until(&mut self, now: Nanos) {
        let mut out = [SILENCE; 256];
        while self.next <= now {
            let at = self.next;
            self.player.fill(&mut out, Some(at + self.delay), || at);
            self.next += 256 * 1_000_000_000 / u64::from(RATE);
        }
    }
}

impl Deck {
    fn new(delay: Nanos) -> Deck {
        let (remote, player) = deck::engine(RATE);
        let now = 1000 * MS;
        let deck = Arc::new(DeckHandle::new(remote, now));
        let (mut writer, track) = Track::new(RATE, None);
        for _ in 0..60 {
            writer.push(&vec![[0.0; 2]; RATE as usize]).unwrap();
        }
        writer.finish();
        let frames = 60 * u64::from(RATE);
        let beats = Beats::new((0..120).map(|beat| f64::from(beat) * f64::from(RATE) / 2.0));
        let on = deck_face::OnDeck { rate: RATE, frames, read: frames, ..Default::default() };
        deck.load(track, Some(Arc::new(beats)), on, now);
        let mut deck = Deck { deck, card: Card { player, next: now, delay }, now };
        deck.go(100);
        deck
    }

    fn go(&mut self, ms: u64) {
        for _ in 0..ms {
            self.now += MS;
            self.deck.tick(self.now);
            self.card.until(self.now);
        }
    }

    fn state(&self) -> State {
        self.deck.deck(self.now).0.state
    }
}

/// The wheel jumps to any place at any time, under a hand, in a loop and at the edges of the track.
#[test]
fn a_wheel_that_says_anything() {
    for feel in ["", "steps 1\nturn 60\nedge 60\nstill 0\ngap 50\nsmooth 0", "gap 0.5\nsmooth 0"] {
        let mut deck = Deck::new(5 * MS);
        let mut link = Link::new(deck.deck.clone(), Feel::read(feel).unwrap());
        let mut stage = Stage::new(5);
        stage.wheel(true, 0);
        link.opened(deck.now);
        let (mut seed, mut jump) = (0x9e37_79b9_7f4a_7c15_u64, 0_u32);
        for ms in 0..12_000_u64 {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            if ms > 200 && ms % 97 == 0 {
                let keys = [
                    Button::Play,
                    Button::Hand,
                    Button::Hand,
                    Button::Cue,
                    Button::Four,
                    Button::Eight,
                    Button::LoopOut,
                ];
                stage.press(keys[(seed % 7) as usize], stage.now(), 20_000 + seed % 60_000);
            }
            if ms > 200 && seed % 5 == 0 {
                jump = jump.wrapping_add((seed >> 32) as u32 >> (seed % 32));
            }
            stage.run(stage.now() + 1000);
            deck.now += MS;
            for (_, line) in stage.take_lines() {
                if let Line::Message(mut bytes) = line {
                    let wheel = u32::from_le_bytes(bytes[28..32].try_into().unwrap()).wrapping_add(jump);
                    bytes[28..32].copy_from_slice(&wheel.to_le_bytes());
                    link.message(deck.now, &bytes[..SIZE]);
                }
            }
            link.quiet(deck.now);
            deck.deck.tick(deck.now);
            deck.card.until(deck.now);
            let place = deck.deck.deck(deck.now).0.place;
            assert!((0.0..=60.0 * f64::from(RATE)).contains(&place), "{feel:?}: frame {place} after {ms} ms");
        }
        // The board goes, and the deck is an ordinary deck again.
        link.closed(deck.now);
        deck.go(500);
        assert!(!deck.deck.deck(deck.now).0.status.hand && deck.state() != State::Previewing, "{feel:?}");
    }
}

/// The engine takes cards whose sound leaves up to half a second later. A backspin over the start ends there all the same.
#[test]
fn a_backspin_on_a_slow_card() {
    for delay in [5, 200, 360, 480] {
        let mut deck = Deck::new(delay * MS);
        let mut link = Link::new(deck.deck.clone(), Feel::default());
        let mut stage = Stage::new(5);
        stage.wheel(true, 0);
        link.opened(deck.now);
        let t = |ms: u64| ms * 1000;
        stage.press(Button::Play, t(300), t(50));
        stage.contact(Button::Hand, true, t(1300), 0);
        stage.spin(-64_000, t(1400));
        stage.contact(Button::Hand, false, t(1500), 0);
        for step in 0..100 {
            stage.spin(-640 * (100 - step), t(1500 + 20 * step as u64));
        }
        stage.spin(0, t(3500));
        let mut silent = 0;
        for ms in 0..5000 {
            deck.go(1);
            stage.run(t(ms));
            for (_, line) in stage.take_lines() {
                if let Line::Message(bytes) = line {
                    link.message(deck.now, &bytes);
                }
            }
            link.quiet(deck.now);
            silent += u32::from(ms > 1500 && deck.deck.deck(deck.now).0.place == 0.0);
        }
        assert!(silent < 100 && deck.state() == State::Playing, "a card of {delay} ms: {silent} ms of silence");
    }
}

/// The window loses the keyboard while a hand holds the wheel of the board. What the board holds stays down.
#[test]
fn another_window_takes_the_keyboard() {
    let mut deck = Deck::new(5 * MS);
    let (mut window, mut board) = (Hands::new(deck.deck.clone(), true), Hands::new(deck.deck.clone(), false));
    for down in [true, false] {
        board.button(deck_controls::Button::Play, down, deck.now);
    }
    deck.go(1000);
    deck.deck.wheel(0.0, Top::Down, deck.now);
    deck.go(100);
    window.let_go(deck.now);
    deck.go(100);
    assert!(deck.deck.deck(deck.now).0.status.hand, "the hand on the wheel of the board stays");
    deck.deck.wheel(0.0, Top::Up, deck.now);
    deck.go(200);
    assert!(!deck.deck.deck(deck.now).0.status.hand && deck.state() == State::Playing);
}
