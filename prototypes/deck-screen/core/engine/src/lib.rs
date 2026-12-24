//! Lets a web page play the real engine: a few plain functions around [`deck_core::Engine`], for WebAssembly.
//!
//! The page hands over a track piece by piece, as the decoder of a real player would, and then asks for blocks of sound.
//! All moments are output frames, as in `engine/SPEC.md`. One module holds one deck.

use deck_core::{
    Beats, Deck, Engine, Frame, Hand, Loaded, Nudge, Press, Stamped, State, Track, TrackWriter, Wheel,
};
use std::cell::RefCell;
use std::sync::Arc;

/// The biggest block and the biggest piece of a track that the page can hand over, in frames.
const BLOCK: usize = 1 << 16;
/// How many numbers `status` gives.
const STATUS: usize = 20;

struct Page {
    deck: Engine,
    writer: Option<TrackWriter>,
    buffer: Vec<Frame>,
    status: [f64; STATUS],
}

thread_local! {
    static PAGE: RefCell<Option<Page>> = const { RefCell::new(None) };
}

fn with<T: Default>(f: impl FnOnce(&mut Page) -> T) -> T {
    PAGE.with_borrow_mut(|page| page.as_mut().map(f).unwrap_or_default())
}

/// Makes the deck, with key lock on. `card` is the rate of the sound card. Gives back the buffer: the page writes the
/// pieces of a track there, and `render` leaves the sound there.
#[unsafe(no_mangle)]
pub extern "C" fn make(card: u32) -> *mut f32 {
    PAGE.with_borrow_mut(|page| {
        let page = page.insert(Page {
            deck: Engine::with_key_lock_state(card, Some(stretch_own::make), true),
            writer: None,
            buffer: vec![[0.0; 2]; BLOCK],
            status: [0.0; STATUS],
        });
        page.buffer.as_mut_ptr().cast()
    })
}

/// Puts an empty track on the deck. Its sound follows with `push`. `first` is the time of any beat, in seconds.
/// Gives back 1 when the deck took it.
#[unsafe(no_mangle)]
pub extern "C" fn load(rate: u32, frames: f64, bpm: f64, first: f64, at: f64, heard: f64) -> u32 {
    with(|page| {
        let (writer, track) = Track::new(rate, Some(frames as u64));
        let beats = Arc::new(Beats::steady(bpm, first, rate, frames as u64));
        let press = Press::Load(Loaded { track, beats });
        let taken = page.deck.press(Stamped { press, at: at as u64, heard: heard as u64 }).is_ok();
        if taken {
            page.writer = Some(writer);
        }
        u32::from(taken)
    })
}

/// Adds `frames` frames from the buffer to the end of the track.
#[unsafe(no_mangle)]
pub extern "C" fn push(frames: usize) {
    with(|page| {
        if let Some(writer) = page.writer.as_mut() {
            let _ = writer.push(&page.buffer[..frames.min(BLOCK)]);
        }
    });
}

/// The track has no more frames.
#[unsafe(no_mangle)]
pub extern "C" fn finish() {
    with(|page| {
        if let Some(writer) = page.writer.take() {
            writer.finish();
        }
    });
}

/// New beats for the track that is on the deck (rule 23a).
#[unsafe(no_mangle)]
pub extern "C" fn beats(rate: u32, frames: f64, bpm: f64, first: f64, at: f64, heard: f64) -> u32 {
    with(|page| {
        let press = Press::Beats(Arc::new(Beats::steady(bpm, first, rate, frames as u64)));
        u32::from(page.deck.press(Stamped { press, at: at as u64, heard: heard as u64 }).is_ok())
    })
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
        9 => Press::LoopBeats(value),
        10 => Press::LoopHalve,
        11 => Press::LoopDouble,
        12 => Press::Jump(value),
        13 => Press::Bend(value),
        14 => Press::Slip(value != 0.0),
        _ => return 0,
    };
    with(|page| u32::from(page.deck.press(Stamped { press, at: at as u64, heard: heard as u64 }).is_ok()))
}

/// A report of the hand on the top of the wheel (rules 55 to 60).
#[unsafe(no_mangle)]
pub extern "C" fn hand(touch: u32, at: f64, gone: f64, on: u32) -> u32 {
    with(|page| u32::from(page.deck.hand(Hand { touch: u64::from(touch), at: at as u64, gone, on: on != 0 }).is_ok()))
}

/// A report of the edge of the wheel (rules 84 to 86).
#[unsafe(no_mangle)]
pub extern "C" fn nudge(at: f64, gone: f64) -> u32 {
    with(|page| u32::from(page.deck.nudge(Nudge { at: at as u64, gone }).is_ok()))
}

/// How the thing under the hand reports, in milliseconds.
#[unsafe(no_mangle)]
pub extern "C" fn wheel(gap: f64, smooth: f64) {
    with(|page| page.deck.set_wheel(Wheel { gap, smooth }));
}

/// Makes the next `frames` output frames, at the start of the buffer: left, right, left, right.
#[unsafe(no_mangle)]
pub extern "C" fn render(frames: usize) {
    with(|page| {
        page.deck.render(&mut page.buffer[..frames.min(BLOCK)]);
        while page.deck.take_back().is_some() {}
    });
}

/// Where the deck stands. Below 0 means that there is none, except for the place, the tempo and the speed.
#[unsafe(no_mangle)]
pub extern "C" fn status() -> *const f64 {
    PAGE.with_borrow_mut(|page| {
        let Some(page) = page.as_mut() else { return std::ptr::null() };
        let s = page.deck.status();
        let yes = |b: bool| f64::from(u8::from(b));
        page.status = [
            s.frame as f64,
            match s.state {
                State::Empty => 0.0,
                State::Paused => 1.0,
                State::Playing => 2.0,
                State::Previewing => 3.0,
            },
            page.deck.real_position(),
            s.cue as f64,
            s.tempo,
            s.speed,
            yes(s.hand),
            yes(s.key_lock),
            s.looping.map_or(-1.0, |l| l.start as f64),
            s.looping.map_or(-1.0, |l| l.length),
            s.loop_beats.unwrap_or(-1.0),
            s.mark.map_or(-1.0, |m| m as f64),
            s.missing as f64,
            yes(s.quantize),
            yes(s.slip),
            s.ghost.unwrap_or(-1.0),
            s.track as f64,
            0.0,
            0.0,
            0.0,
        ];
        page.status.as_ptr()
    })
}
