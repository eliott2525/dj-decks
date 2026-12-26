//! Times the drawing: how long one picture takes, from asking the deck where it is until all pixels are where a display
//! wants them. The songs are made up, and the engine really plays.
use crate::{
    clock::{Nanos, SECOND},
    deck::{self, DeckHandle},
    made_up::MadeUp,
    options::Options,
    show::{Hand, Setup, Show},
    sound::{RATE, Steps},
    turned::{Fit, Turn},
};
use deck_controls::{Act, Button};
use deck_face::{Finger, Input, OnDeck, theme};
use std::{sync::Arc, time::Instant};

/// Pictures in each part.
const PICTURES: usize = 600;
/// A display with 60 pictures a second leaves 16.7 ms, and something else must fit in there too.
const LIMIT: f64 = 12.0;
const START: Nanos = SECOND;

struct Bench {
    show: Show,
    deck: Arc<DeckHandle>,
    card: Steps,
    now: Nanos,
    fit: Fit,
    display: Vec<u32>,
    wide: usize,
    /// The slowest picture of all parts, in ms.
    slowest: f64,
}

impl Bench {
    fn picture(&mut self) -> f64 {
        self.now += SECOND / 60;
        self.card.until(self.now);
        let since = Instant::now();
        if self.show.picture(self.now) {
            let paint = self.show.paint();
            self.fit.copy(paint.pixels(), paint.size(), &mut self.display, self.wide, theme::ROOM.rgb());
        }
        since.elapsed().as_secs_f64() * 1000.0
    }

    fn input(&mut self, input: Input) {
        self.show.hand(Hand::Input(input), self.now);
    }

    fn tap(&mut self, button: Button) {
        for down in [true, false] {
            self.input(Input::Button(button, down));
            for _ in 0..6 {
                self.picture();
            }
        }
    }

    /// Times pictures, while `each` does something before some of them.
    fn time(&mut self, name: &str, mut each: impl FnMut(&mut Bench, usize)) {
        let mut times: Vec<f64> = (0..PICTURES)
            .map(|n| {
                each(self, n);
                self.picture()
            })
            .collect();
        times.sort_by(f64::total_cmp);
        let mean = times.iter().sum::<f64>() / PICTURES as f64;
        let slowest = times[PICTURES - 1];
        self.slowest = self.slowest.max(slowest);
        println!("{name:<34} {mean:>8.2} {:>8.2} {slowest:>8.2}", times[PICTURES * 99 / 100]);
    }
}

pub fn run(options: &Options) -> Result<(), String> {
    let today = 20_000;
    let setup = Setup { body: options.body, scale: options.scale, player: 1, today, can_open: false };
    let (remote, player) = deck::engine(RATE);
    let deck = Arc::new(DeckHandle::new(remote, START));
    let since = Instant::now();
    let music = MadeUp::new(options.songs.unwrap_or(5000), today);
    println!("{} songs, sorted in {:.0} ms", music.many(), since.elapsed().as_secs_f64() * 1000.0);
    let show = Show::new(setup, Box::new(music), deck.clone());
    let (wide, high) = show.paint().size();
    let fit = |turn| Fit::new(if turn == Turn::None { (wide, high) } else { (high, wide) }, setup.size(), turn);
    let straight = fit(Turn::None).ok_or("the picture has no size")?;
    let turned = fit(Turn::Quarter).ok_or("the picture has no size")?;
    let mut bench = Bench {
        show,
        deck,
        card: Steps::new(player, START),
        now: START,
        fit: straight,
        display: vec![0; wide * high],
        wide,
        slowest: 0.0,
    };
    println!("{PICTURES} pictures of {wide} x {high}, in ms\n");
    println!("{:<34} {:>8} {:>8} {:>8}", "", "mean", "99%", "slowest");
    for _ in 0..10 {
        bench.picture();
    }
    // The first song of the first list.
    bench.tap(Button::Browse);
    for _ in 0..20 {
        bench.picture();
    }
    bench.tap(Button::Knob);
    for _ in 0..20 {
        bench.picture();
    }
    if bench.deck.deck(bench.now).0.on.is_none() {
        return Err("no track came on the deck, so there is nothing to time".into());
    }
    bench.deck.act(Act::Down(Button::Play), bench.now);
    bench.deck.act(Act::Up(Button::Play), bench.now);
    bench.time("Waveform, plays", |_, _| {});
    bench.time("Waveform, closer and further", |bench, n| {
        if n % 20 == 0 {
            bench.input(Input::Turn { steps: if n / 200 % 2 == 0 { 1 } else { -1 }, rate: 0.0 });
        }
    });
    let deck = bench.deck.clone();
    // The part that was read ends in the picture, and grows (rule W18).
    let all = deck.deck(bench.now).0.on;
    bench.time("Waveform, while it is loaded", |bench, n| {
        if let Some(on) = &all {
            let place = bench.deck.deck(bench.now).0.place.max(0.0) as u64;
            let read = (place + (4 * PICTURES + n) as u64 * u64::from(on.rate) / 400).min(on.frames);
            bench.deck.show(on.load, Arc::new(OnDeck { read, ..OnDeck::clone(on) }));
        }
    });
    if let Some(on) = all {
        deck.show(on.load, on);
    }
    deck.act(Act::LoopSize(4.0), bench.now);
    bench.time("Waveform, in a loop", |_, _| {});
    deck.act(Act::LoopSize(4.0), bench.now);
    bench.fit = turned;
    bench.wide = high;
    bench.time("Waveform, for a panel on its side", |_, _| {});
    bench.fit = straight;
    bench.wide = wide;
    bench.tap(Button::Browse);
    bench.time("List, the knob turns fast", |bench, n| {
        bench.input(Input::Turn { steps: if n < PICTURES / 2 { 1 } else { -1 }, rate: 60.0 });
    });
    bench.time("List, a finger pulls it", |bench, n| match n % 60 {
        0 => bench.input(Input::Touch(Finger::Down, 500.0, 600.0)),
        59 => bench.input(Input::Touch(Finger::Up, 500.0, 100.0)),
        n => bench.input(Input::Touch(Finger::Move, 500.0, 600.0 - n as f32 * 8.0)),
    });
    bench.tap(Button::Search);
    bench.time("Search, letter after letter", |bench, n| {
        // Along the keys, so that some lead to a song.
        let (x, y) = (300.0 + (n / 10 % 9) as f32 * 90.0, 400.0 + (n / 90 % 4) as f32 * 80.0);
        match n % 10 {
            0 => bench.input(Input::Touch(Finger::Down, x, y)),
            5 => bench.input(Input::Touch(Finger::Up, x, y)),
            _ => {}
        }
    });
    let slowest = bench.slowest;
    println!();
    if bench.show.panics > 0 {
        return Err(format!("the drawing broke {} times", bench.show.panics));
    }
    if slowest >= LIMIT {
        return Err(format!("the slowest picture took {slowest:.2} ms, and {LIMIT} ms is the limit"));
    }
    println!("The slowest picture took {slowest:.2} ms. The limit is {LIMIT} ms.");
    Ok(())
}
