//! Lets a web page play the real mixer: a few plain functions around [`mixer_core::Mixer`], for WebAssembly.
//!
//! One module holds one mixer. The page writes the two inputs into the memory that [`make`] gives back, calls [`render`],
//! and reads the two outputs from the same memory. Controls go by their number: their place in `Control::ALL`.

use mixer_core::{Control, Frame, Mixer, Move, SILENCE};
use std::cell::RefCell;

/// The biggest block that the page can ask for, in frames.
const BLOCK: usize = 4096;
/// How many numbers [`meters`] gives.
const LIGHTS: usize = 8;

struct Page {
    mixer: Mixer,
    /// Input A, input B, room, headphones: [`BLOCK`] frames each.
    sound: Vec<Frame>,
    lights: [f64; LIGHTS],
}

thread_local! {
    static PAGE: RefCell<Option<Page>> = const { RefCell::new(None) };
}

fn with<T: Default>(f: impl FnOnce(&mut Page) -> T) -> T {
    PAGE.with_borrow_mut(|page| page.as_mut().map(f).unwrap_or_default())
}

/// Makes a silent mixer for a sound card of this rate. Gives back where the sound goes: four pieces of [`block`] frames,
/// each frame left and then right. They are input A, input B, the room and the headphones.
#[unsafe(no_mangle)]
pub extern "C" fn make(rate: u32) -> *mut f32 {
    PAGE.with_borrow_mut(|page| {
        let page =
            page.insert(Page { mixer: Mixer::new(rate), sound: vec![SILENCE; 4 * BLOCK], lights: [0.0; LIGHTS] });
        page.sound.as_mut_ptr().cast()
    })
}

/// The biggest block, in frames.
#[unsafe(no_mangle)]
pub extern "C" fn block() -> usize {
    BLOCK
}

/// How many controls there are.
#[unsafe(no_mangle)]
pub extern "C" fn controls() -> usize {
    Control::ALL.len()
}

/// The lowest number of a control (`which` 0), the one that a new mixer starts with (1), or the highest one (2).
#[unsafe(no_mangle)]
pub extern "C" fn range(control: usize, which: u32) -> f64 {
    let (low, start, high) = Control::ALL.get(control).map_or((0.0, 0.0, 0.0), |c| c.range());
    f64::from(match which {
        0 => low,
        1 => start,
        _ => high,
    })
}

/// Moves a control, from output frame `at` on. Gives back 1 when the mixer took it, and 0 when too many are waiting.
#[unsafe(no_mangle)]
pub extern "C" fn turn(control: usize, value: f32, at: f64) -> u32 {
    let Some(&control) = Control::ALL.get(control) else { return 0 };
    with(|page| u32::from(page.mixer.turn(Move { control, value, at: at as u64 }).is_ok()))
}

/// Makes the next frames, at most [`block`] of them.
#[unsafe(no_mangle)]
pub extern "C" fn render(frames: usize) {
    with(|page| {
        let n = frames.min(BLOCK);
        let (inputs, outputs) = page.sound.split_at_mut(2 * BLOCK);
        let (a, b) = inputs.split_at(BLOCK);
        let (room, phones) = outputs.split_at_mut(BLOCK);
        page.mixer.render([&a[..n], &b[..n]], &mut room[..n], &mut phones[..n]);
    });
}

/// The lights: channel A, channel B, room, headphones, what the limiter of the room does, what the one of the headphones
/// does, the next frame, and how many frames later than its input the sound comes out.
#[unsafe(no_mangle)]
pub extern "C" fn meters() -> *const f64 {
    PAGE.with_borrow_mut(|page| {
        let Some(page) = page.as_mut() else { return std::ptr::null() };
        let m = page.mixer.meters();
        page.lights = [
            m.channels[0].into(),
            m.channels[1].into(),
            m.room.into(),
            m.phones.into(),
            m.room_held.into(),
            m.phones_held.into(),
            page.mixer.frame() as f64,
            page.mixer.delay() as f64,
        ];
        page.lights.as_ptr()
    })
}
