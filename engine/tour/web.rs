//! Lets a web page play the engine: a few plain functions around [`deck_core::Engine`], for WebAssembly.
//!
//! The page writes the track into memory once, then calls `render` for each block. All moments are output frames, as in
//! `engine/SPEC.md`. One module holds one deck.

use deck_core::{Beats, Deck, Engine, Frame, Hand, Loaded, Press, Stamped, State, Track, Wheel};
use std::cell::RefCell;
use std::sync::Arc;

/// The biggest block that the page can ask for.
const BLOCK: usize = 4096;

struct Page {
    deck: Engine,
    samples: Vec<f32>,
    out: Vec<Frame>,
    status: [f64; 16],
}

thread_local! {
    static PAGE: RefCell<Option<Page>> = const { RefCell::new(None) };
}

fn with<T: Default>(f: impl FnOnce(&mut Page) -> T) -> T {
    PAGE.with_borrow_mut(|page| page.as_mut().map(f).unwrap_or_default())
}

/// Makes the deck. `card` is the rate of the sound card, and `len` counts the numbers of the track, left and right.
/// Gives back where the page must write them.
#[unsafe(no_mangle)]
pub extern "C" fn make(card: u32, len: usize) -> *mut f32 {
    PAGE.with_borrow_mut(|page| {
        let page = page.insert(Page {
            deck: Engine::with_key_lock(card, Some(stretch_own::make)),
            samples: vec![0.0; len],
            out: vec![[0.0; 2]; BLOCK],
            status: [0.0; 16],
        });
        page.samples.as_mut_ptr()
    })
}

/// Puts the track on the deck. `first` is the time of any beat, in seconds.
#[unsafe(no_mangle)]
pub extern "C" fn load(rate: u32, bpm: f64, first: f64) {
    with(|page| {
        let frames: Vec<Frame> = page.samples.chunks_exact(2).map(|s| [s[0], s[1]]).collect();
        page.samples = Vec::new();
        let track = Track::from_frames(rate, &frames);
        let beats = Arc::new(Beats::steady(bpm, first, rate, frames.len() as u64));
        let _ = page.deck.press(Stamped { press: Press::Load(Loaded { track, beats }), at: 0, heard: 0 });
    });
}

/// A press. `kind` is its place in the list below. Gives back 1 when the deck took it.
#[unsafe(no_mangle)]
pub extern "C" fn press(kind: u32, value: f64, at: f64, heard: f64) -> u32 {
    let press = match kind {
        0 => Press::Play,
        1 => Press::CueDown,
        2 => Press::CueUp,
        3 => Press::Quantize(value != 0.0),
        4 => Press::LoopIn,
        5 => Press::LoopOut,
        6 => Press::LoopExit,
        7 => Press::Tempo(value),
        8 => Press::KeyLock(value != 0.0),
        _ => return 0,
    };
    with(|page| u32::from(page.deck.press(Stamped { press, at: at as u64, heard: heard as u64 }).is_ok()))
}

/// A report of the hand on the wheel (rules 55 to 60).
#[unsafe(no_mangle)]
pub extern "C" fn hand(touch: u32, at: f64, gone: f64, on: u32) -> u32 {
    with(|page| u32::from(page.deck.hand(Hand { touch: u64::from(touch), at: at as u64, gone, on: on != 0 }).is_ok()))
}

/// How the thing under the hand reports, in milliseconds.
#[unsafe(no_mangle)]
pub extern "C" fn wheel(gap: f64, smooth: f64) {
    with(|page| page.deck.set_wheel(Wheel { gap, smooth }));
}

/// Makes the next `frames` output frames and gives back where they are: left, right, left, right.
#[unsafe(no_mangle)]
pub extern "C" fn render(frames: usize) -> *const f32 {
    PAGE.with_borrow_mut(|page| {
        let Some(page) = page.as_mut() else { return std::ptr::null() };
        let frames = frames.min(BLOCK);
        page.deck.render(&mut page.out[..frames]);
        while page.deck.take_back().is_some() {}
        page.out.as_ptr().cast()
    })
}

/// Where the deck stands: frame, state, position, cue, tempo, speed, hand, key lock, start of the loop, its length,
/// marked start, missing. Below 0 means that there is none.
#[unsafe(no_mangle)]
pub extern "C" fn status() -> *const f64 {
    PAGE.with_borrow_mut(|page| {
        let Some(page) = page.as_mut() else { return std::ptr::null() };
        let s = page.deck.status();
        let state = match s.state {
            State::Empty => 0.0,
            State::Paused => 1.0,
            State::Playing => 2.0,
            State::Previewing => 3.0,
        };
        page.status = [
            s.frame as f64,
            state,
            s.position,
            s.cue as f64,
            s.tempo,
            s.speed,
            f64::from(u8::from(s.hand)),
            f64::from(u8::from(s.key_lock)),
            s.looping.map_or(-1.0, |l| l.start as f64),
            s.looping.map_or(-1.0, |l| l.length),
            s.mark.map_or(-1.0, |m| m as f64),
            s.missing as f64,
            f64::from(u8::from(s.quantize)),
            0.0,
            0.0,
            0.0,
        ];
        page.status.as_ptr()
    })
}
