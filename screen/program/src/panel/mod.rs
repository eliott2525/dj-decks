//! Fills a panel without a desktop, on Linux: one thread draws and turns the pages of the display, another one takes the
//! touch and the keys and gives the presses to the deck at once.
use crate::{
    board::{self, usb::Usb},
    clock,
    deck::{self, DeckHandle},
    drawing::{self, Order, Watch},
    events::Hands,
    music,
    options::Options,
    settings::{self, Settings},
    show::Setup,
    sound::{self, Sound},
    turned::{Fit, Turn},
};
use deck_paint::fonts_of_the_computer;
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::channel,
    },
    thread,
    time::{Duration, Instant},
};

mod input;
mod kms;

/// Somebody or the system wants the program to end.
static STOP: AtomicBool = AtomicBool::new(false);

/// How often it looks for a screen.
const LOOK: Duration = Duration::from_secs(1);

extern "C" fn stop(_: libc::c_int) {
    STOP.store(true, Ordering::Relaxed);
}

/// The panel. With `--wait` it is looked for until it is there, or until the program must end, and then there is none.
fn open(options: &Options) -> Result<Option<kms::Display>, String> {
    let mut said = String::new();
    while !STOP.load(Ordering::Relaxed) {
        match kms::Display::open(options.display.as_deref()) {
            Ok(display) => return Ok(Some(display)),
            Err(dark) if options.wait && dark.can_come => {
                if said != dark.why {
                    eprintln!("No screen: {}. The deck looks again every second.", dark.why);
                    said = dark.why;
                }
            }
            Err(dark) => return Err(dark.why),
        }
        let next = Instant::now() + LOOK;
        while !STOP.load(Ordering::Relaxed) && Instant::now() < next {
            thread::sleep(Duration::from_millis(50));
        }
    }
    Ok(None)
}

pub fn run(options: &Options) -> Result<(), String> {
    let feel = board::feel(options.feel.as_deref())?;
    // SAFETY: the handler only writes to an atomic number, which a signal may do at any moment.
    #[allow(unsafe_code)]
    unsafe {
        for signal in [libc::SIGINT, libc::SIGTERM, libc::SIGHUP] {
            libc::signal(signal, stop as extern "C" fn(libc::c_int) as libc::sighandler_t);
        }
    }
    let Some(display) = open(options)? else {
        return Ok(());
    };
    let (wide, high) = display.size();
    let turn = options.turn.unwrap_or_else(|| Turn::for_panel(wide, high));
    let mut setup = Setup {
        body: false,
        scale: 1.0,
        player: 1,
        today: options.today.unwrap_or_else(clock::today),
        can_open: false,
    };
    let fit = Fit::new((wide, high), setup.size(), turn).ok_or("the panel has no size")?;
    setup.scale = fit.scale;
    println!("{}, {wide} x {high}, {:?}", display.name(), turn);

    let failed = |err| format!("can't start a thread: {err}");
    let card = options.card.clone().unwrap_or_else(|| sound::AUTO.into());
    let (remote, player) = deck::engine(sound::rate(Some(&card)));
    let deck = Arc::new(DeckHandle::new(remote, clock::now()));
    let _watch = Watch::start(deck.clone()).map_err(failed)?;
    let _sound = Sound::start(player, deck.clone(), Some(card)).map_err(failed)?;

    let settings = settings::file().as_deref().map(Settings::read).unwrap_or_default();
    let (orders, taken) = channel();
    let (pages, mut present) = display.start(fit);
    let shown = pages.shown.clone();
    let music = music::from(options, || Some(settings.place()));
    let put = move |show: &mut crate::show::Show, changed| present.put(show.paint(), changed);
    let drawing = drawing::start(setup, deck.clone(), music, taken, Box::new(pages), put).map_err(failed)?;
    let later = orders.clone();
    let _ = thread::Builder::new().name("fonts".into()).spawn(move || {
        let _ = later.send(Order::Fonts(fonts_of_the_computer()));
    });

    let hands = Hands::new(deck.clone(), false);
    let to = orders.clone();
    let reader = thread::Builder::new().name("input".into()).spawn(move || {
        clock::be_exact();
        input::run(hands, fit, (wide, high), &to, &STOP);
    });
    let reader = reader.map_err(failed)?;
    let buttons = Usb::start(deck.clone(), feel, orders.clone()).map_err(failed)?;

    let since = Instant::now();
    let mut result = Ok(());
    while !STOP.load(Ordering::Relaxed) && !drawing.is_finished() {
        thread::sleep(Duration::from_millis(50));
        if let Some((seconds, picture)) = &options.close
            && since.elapsed().as_secs_f64() >= *seconds
        {
            result = drawing::report(&orders, &deck, picture.clone(), since.elapsed(), shown.load(Ordering::Relaxed));
            break;
        }
    }
    STOP.store(true, Ordering::Relaxed);
    let _ = reader.join();
    drop(buttons);
    let _ = orders.send(Order::Stop);
    // The drawing gives the panel back as it was.
    if drawing.join().is_err() {
        return Err("the drawing broke".into());
    }
    result
}
