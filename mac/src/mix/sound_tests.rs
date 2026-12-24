//! `sound.rs` and `native/sound.c` as they are in the Mac app, on a CoreAudio that is made here. It shows what this program
//! does with what macOS says. It can't show whether or how soon a real Mac says it.
use super::*;
use crate::mix::sound::System;
use std::ffi::{CStr, c_char, c_void};
use std::sync::{MutexGuard, PoisonError};

const HEADPHONES: u32 = u32::from_be_bytes(*b"hdpn");
const SPEAKERS: u32 = u32::from_be_bytes(*b"ispk");
const DEVICE: u32 = 7;
const FRAMES: usize = 256;

type Listener = extern "C" fn(u32, u32, *const [u32; 3], *mut c_void) -> i32;
type Render = extern "C" fn(*mut c_void, *mut u32, *const [u64; 8], u32, u32, *mut Buffers) -> i32;

/// An `AudioBufferList` with one buffer.
#[repr(C)]
struct Buffers {
    count: u32,
    room: u32,
    channels: u32,
    bytes: u32,
    data: *mut f32,
}

/// An `AURenderCallbackStruct`.
#[repr(C)]
#[derive(Clone, Copy)]
struct Callback {
    render: Render,
    context: usize,
}

/// A Mac with one device, which has a socket for headphones and speakers.
struct Mac {
    rate: f64,
    /// What the device plays on. `None` when it doesn't say.
    source: Option<u32>,
    /// macOS takes no listener.
    deaf: bool,
    /// What the device plays on as soon as somebody wants to listen, and nobody is told.
    meanwhile: Option<u32>,
    /// Functions with their contexts, as numbers.
    listeners: Vec<(Listener, usize)>,
    callback: Option<Callback>,
    runs: bool,
    starts: u32,
}

const NEW: Mac = Mac {
    rate: 48_000.0,
    source: Some(HEADPHONES),
    deaf: false,
    meanwhile: None,
    listeners: Vec::new(),
    callback: None,
    runs: false,
    starts: 0,
};
static MAC: Mutex<Mac> = Mutex::new(NEW);
static CLOCK: AtomicU64 = AtomicU64::new(1_000_000_000);
/// CoreAudio was told to use a thread of its own.
static APART: AtomicU32 = AtomicU32::new(0);

fn mac() -> MutexGuard<'static, Mac> {
    MAC.lock().unwrap_or_else(PoisonError::into_inner)
}

#[unsafe(no_mangle)]
extern "C" fn mach_absolute_time() -> u64 {
    CLOCK.load(Ordering::SeqCst)
}

#[unsafe(no_mangle)]
extern "C" fn mach_continuous_time() -> u64 {
    CLOCK.load(Ordering::SeqCst)
}

#[unsafe(no_mangle)]
unsafe extern "C" fn mach_timebase_info(info: *mut [u32; 2]) -> i32 {
    unsafe { *info = [1, 1] };
    0
}

/// A text of CoreFoundation is the text itself here, and nobody frees it.
#[unsafe(no_mangle)]
extern "C" fn CFRelease(_: *const c_void) {}

#[unsafe(no_mangle)]
unsafe extern "C" fn CFStringGetCString(text: *const c_char, to: *mut c_char, size: i64, _: u32) -> u8 {
    let text = unsafe { CStr::from_ptr(text) }.to_bytes_with_nul();
    assert!(text.len() as i64 <= size);
    unsafe { text.as_ptr().cast::<c_char>().copy_to(to, text.len()) };
    1
}

#[unsafe(no_mangle)]
unsafe extern "C" fn AudioObjectGetPropertyData(
    _: u32,
    what: *const [u32; 3],
    _: u32,
    _: *const c_void,
    size: *mut u32,
    to: *mut u8,
) -> i32 {
    let mac = mac();
    let one = |n: u32| n.to_ne_bytes().to_vec();
    let text = |text: &'static CStr| (text.as_ptr() as usize).to_ne_bytes().to_vec();
    let answer = match &unsafe { *what }[0].to_be_bytes() {
        b"dev#" | b"dOut" => one(DEVICE),
        b"livn" => one(1),
        b"nsrt" => mac.rate.to_ne_bytes().to_vec(),
        // One buffer with two channels.
        b"slay" => [1u64, 2, 0].map(u64::to_ne_bytes).concat(),
        b"fsz#" => [15f64, 4096.0].map(f64::to_ne_bytes).concat(),
        b"fsiz" => one(FRAMES as u32),
        b"stm#" => one(DEVICE + 1),
        b"ltnc" => one(0),
        b"ssc#" => [HEADPHONES, SPEAKERS].map(u32::to_ne_bytes).concat(),
        b"tran" => one(u32::from_be_bytes(*b"bltn")),
        b"uid " => text(c"uid"),
        b"lnam" => text(c"Built-in Output"),
        b"ssrc" => mac.source.map(one).unwrap_or_default(),
        _ => Vec::new(),
    };
    if answer.is_empty() {
        return -1;
    }
    assert!(answer.len() <= unsafe { *size } as usize);
    unsafe {
        answer.as_ptr().copy_to(to, answer.len());
        *size = answer.len() as u32;
    }
    0
}

#[unsafe(no_mangle)]
unsafe extern "C" fn AudioObjectSetPropertyData(
    _: u32,
    what: *const [u32; 3],
    _: u32,
    _: *const c_void,
    size: u32,
    from: *const c_void,
) -> i32 {
    if unsafe { *what }[0] == u32::from_be_bytes(*b"rnlp") {
        assert_eq!((size, unsafe { *from.cast::<usize>() }), (8, 0));
        APART.fetch_add(1, Ordering::SeqCst);
    }
    0
}

#[unsafe(no_mangle)]
unsafe extern "C" fn AudioObjectAddPropertyListener(
    object: u32,
    what: *const [u32; 3],
    call: Listener,
    context: *mut c_void,
) -> i32 {
    assert_eq!((object, unsafe { *what }), (DEVICE, [*b"ssrc", *b"outp", [0; 4]].map(u32::from_be_bytes)));
    let mut mac = mac();
    mac.source = mac.meanwhile.take().or(mac.source);
    if mac.deaf {
        return -1;
    }
    mac.listeners.push((call, context as usize));
    0
}

#[unsafe(no_mangle)]
extern "C" fn AudioObjectRemovePropertyListener(_: u32, _: *const [u32; 3], _: Listener, context: *mut c_void) -> i32 {
    mac().listeners.retain(|(_, other)| *other != context as usize);
    0
}

#[unsafe(no_mangle)]
extern "C" fn AudioComponentFindNext(_: *const c_void, _: *const c_void) -> *const c_void {
    std::ptr::dangling()
}

#[unsafe(no_mangle)]
unsafe extern "C" fn AudioComponentInstanceNew(component: *const c_void, unit: *mut *const c_void) -> i32 {
    unsafe { *unit = component };
    0
}

#[unsafe(no_mangle)]
extern "C" fn AudioComponentInstanceDispose(_: *const c_void) -> i32 {
    mac().callback = None;
    0
}

#[unsafe(no_mangle)]
unsafe extern "C" fn AudioUnitSetProperty(
    _: *const c_void,
    what: u32,
    _: u32,
    _: u32,
    from: *const c_void,
    _: u32,
) -> i32 {
    if what == 23 {
        mac().callback = Some(unsafe { *from.cast::<Callback>() });
    }
    0
}

#[unsafe(no_mangle)]
extern "C" fn AudioUnitInitialize(_: *const c_void) -> i32 {
    0
}

#[unsafe(no_mangle)]
extern "C" fn AudioUnitUninitialize(_: *const c_void) -> i32 {
    0
}

#[unsafe(no_mangle)]
extern "C" fn AudioOutputUnitStart(_: *const c_void) -> i32 {
    let mut mac = mac();
    mac.runs = true;
    mac.starts += 1;
    0
}

#[unsafe(no_mangle)]
extern "C" fn AudioOutputUnitStop(_: *const c_void) -> i32 {
    mac().runs = false;
    0
}

fn listeners() -> Vec<(Listener, usize)> {
    mac().listeners.clone()
}

/// Tells them that the device may play on something else.
fn announce(listeners: &[(Listener, usize)]) {
    for (call, context) in listeners {
        call(DEVICE, 1, &[*b"ssrc", *b"outp", [0; 4]].map(u32::from_be_bytes), *context as *mut c_void);
    }
}

/// How long a block lasts, rounded. The rates here differ too little to matter.
const LENGTH: u64 = FRAMES as u64 * 1_000_000_000 / 48_000;

/// Asks for one block, as macOS does, and gives its loudest number.
fn block() -> f32 {
    let Callback { render, context } = {
        let mac = mac();
        assert!(mac.runs);
        mac.callback.unwrap()
    };
    // Whatever isn't written stays loud.
    let mut out = [1.0; FRAMES * 2];
    // The second is `mHostTime` and the last `mFlags`, which says that there is one.
    let time = [0, CLOCK.load(Ordering::SeqCst) + LENGTH, 0, 0, 0, 0, 0, 2];
    let mut list = Buffers { count: 1, room: 0, channels: 2, bytes: size_of_val(&out) as u32, data: out.as_mut_ptr() };
    render(context as *mut c_void, &mut 0, &time, 0, FRAMES as u32, &mut list);
    CLOCK.fetch_add(LENGTH, Ordering::SeqCst);
    loudest(&out)
}

struct Cued {
    desk: Desk,
    /// The tests share one Mac, so they take turns.
    _turn: MutexGuard<'static, ()>,
}

impl Cued {
    /// The room is silent. Deck B plays behind a closed fader, with Cue on, and the owner hears it in the headphones.
    fn new(change: impl FnOnce(&mut Mac)) -> Self {
        static TURN: Mutex<()> = Mutex::new(());
        let turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
        let mut new = NEW;
        change(&mut new);
        *mac() = new;
        let mut t = Self { desk: Desk::new(Box::new(System)), _turn: turn };
        t.ask("mixOpen", json!({}));
        let (song, sound) = sound("b", 8.0, noise(2));
        let wish = t.desk.wish(1, Some(&song)).unwrap();
        assert_eq!(t.desk.load(1, wish, Ok((song, sound))), Ok(true));
        t.ask("mixTurn", json!({"control": "phones", "deck": 0, "value": 1.0}));
        t.ask("mixTurn", json!({"control": "cue", "deck": 1, "value": 1.0}));
        t.run(5);
        t.ask("mixPress", json!({"deck": 1, "press": "play"}));
        t.run(20);
        t.ask("mixListen", json!({"to": "phones"}));
        t.run(20);
        assert!(t.run(20).iter().all(|n| *n > 0.1), "the headphones mix is heard");
        t
    }

    fn ask(&mut self, op: &str, args: Value) {
        self.desk.request(op, &args, CLOCK.load(Ordering::SeqCst)).unwrap();
    }

    fn run(&mut self, blocks: usize) -> Vec<f32> {
        let one = |_| {
            let heard = block();
            self.desk.tick();
            heard
        };
        (0..blocks).map(one).collect()
    }

    /// The device was opened again, and only the room is on it. The room works.
    fn has_the_room(&mut self, starts: u32) {
        assert_eq!((self.desk.shared.listen(), mac().starts), (Listen::Room, starts));
        assert!(self.desk.state()["note"]["text"].as_str().unwrap().contains("room again"));
        assert_eq!(loudest(&self.run(20)), 0.0);
        self.ask("mixTurn", json!({"control": "fader", "deck": 1, "value": 1.0}));
        self.run(20);
        assert!(self.run(20).iter().all(|n| *n > 0.1));
        self.ask("mixTurn", json!({"control": "fader", "deck": 1, "value": 0.0}));
        self.run(20);
    }
}

#[test]
fn an_announced_change_is_silent_from_the_next_block_on() {
    let mut t = Cued::new(|_| ());
    assert_eq!(APART.load(Ordering::SeqCst), 1, "the news doesn't wait for the window");
    mac().source = Some(SPEAKERS);
    announce(&listeners());
    assert_eq!(loudest(&t.run(200)), 0.0);
    t.has_the_room(2);
}

#[test]
fn news_without_a_change_and_old_news_leave_the_sound_alone() {
    let mut t = Cued::new(|_| ());
    let first = listeners();
    announce(&first);
    assert!(t.run(200).iter().all(|n| *n > 0.1));
    assert_eq!((t.desk.shared.listen(), mac().starts), (Listen::Phones, 1));

    mac().source = Some(SPEAKERS);
    announce(&first);
    t.run(200);
    t.has_the_room(2);
    // They are headphones all the same, says the owner. The news from before comes late, for the output that is closed and
    // for the one that plays.
    t.ask("mixListen", json!({"to": "phones"}));
    t.run(20);
    let second = listeners();
    assert!(second.len() == 1 && first[0].1 != second[0].1);
    announce(&first);
    announce(&second);
    assert!(t.run(200).iter().all(|n| *n > 0.1));
    assert_eq!((t.desk.shared.listen(), mac().starts), (Listen::Phones, 2));
}

#[test]
fn a_change_while_the_output_opens_is_not_missed() {
    let mut t = Cued::new(|_| ());
    // At another rate it must open again. It is still the same output, so it would go on with the headphones mix.
    {
        let mut mac = mac();
        mac.rate = 44_100.0;
        mac.meanwhile = Some(SPEAKERS);
    }
    while mac().starts == 1 {
        t.run(1);
    }
    assert_eq!(mac().source, Some(SPEAKERS));
    assert_eq!(loudest(&t.run(200)), 0.0);
    t.has_the_room(3);
}

#[test]
fn a_source_that_nobody_can_read_counts_as_another_one() {
    for before in [Some(HEADPHONES), None] {
        let mut t = Cued::new(|mac| mac.source = before);
        mac().source = None;
        announce(&listeners());
        assert_eq!(loudest(&t.run(200)), 0.0, "{before:?}");
        t.has_the_room(2);
    }
}

/// The limit of what this program can do. It is also the proof that the news is what makes the other tests silent.
#[test]
fn a_change_that_is_not_announced_is_heard_until_the_next_look() {
    let mut t = Cued::new(|mac| mac.deaf = true);
    mac().source = Some(SPEAKERS);
    let heard = t.run(200).iter().filter(|n| **n > 0.0).count() as u64 * LENGTH / 1_000_000;
    assert!((1..=510).contains(&heard), "{heard} ms of the headphones mix after the change");
    t.has_the_room(2);
}
