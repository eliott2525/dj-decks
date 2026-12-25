//! Copies of the mixer that get almost the same as the real one. What differs must not be heard.
//!
//! - The **copy** gets the same sound and the same controls. Everything that the card gets must have its bits.
//! - A **twin for the room** exists for each channel whose slider is closed. From 30 ms after it has reached 0, that channel
//!   has loud other numbers in the twin, and its knobs, Cue, Blend and the volume of the headphones stand elsewhere. The room
//!   must not notice. The twin stays until the slider opens, because a leak could go through the echo and come late.
//! - When no slider is closed, a twin **for the headphones side** has only other places of Cue, Blend and Phones.
//! - A **twin for the headphones** exists while Blend is at 0. Channels without Cue have other numbers there, and everything
//!   that belongs to the room stands elsewhere. The headphones must not notice.
//!
//! All of it runs on threads of its own, some blocks behind. Three of them are the quickest way through one long set. One needs
//! less work in all, because each thread has a copy, so it is better when many sets run side by side.

use super::{Found, Wrong};
use crate::dice::Dice;
use mixer_core::{CEILING, Channel, Control, Frame, HEADROOM, Listen, Mixer, Move, Outputs, SILENCE};
use mixer_live::Nanos;
use mixer_program::OUTS;
use std::sync::Arc;
use std::sync::mpsc::{SyncSender, sync_channel};
use std::thread::JoinHandle;

/// Blocks that go to the other thread in one go, and how many such parcels may wait there.
const PARCEL: usize = 64;
const PARCELS: usize = 8;
/// After this time a control is where the hand is, in every bit (rule 5). One step more, because it only begins with one.
const RESTS_MS: u32 = 31;
/// For this long nothing is heard after the mixer was away (rule 114).
const SHUT_MS: u32 = 40;
/// The longest time that an echo or a reverb rings: about 130 s (rule 67).
const TAIL: u64 = 140;
/// After the loudest sound, the limiter lets everything through again within this time (rule 73). One step more.
const LIMITER_RESTS_MS: u64 = 2_501;

const CONTROLS: usize = Control::ALL.len();

fn place(control: Control) -> usize {
    Control::ALL.iter().position(|one| *one == control).unwrap_or_default()
}

/// Whether a slider or a knob without a middle at this place is exactly off (rule 2).
pub(super) fn is_off(value: f32) -> bool {
    f64::from(value) <= 0.01
}

/// One block as the mixer had it.
#[derive(Debug, Clone, Copy)]
pub(super) struct Head {
    pub now: Nanos,
    pub frames: usize,
    pub turns: usize,
    /// The mixer had been away, and its outputs begin from silence.
    pub again: bool,
    /// The program stood still in the middle, and the card got silence.
    pub stale: bool,
}

/// Many of them, one behind the other, without a piece of memory for each.
#[derive(Debug, Default)]
pub(super) struct Parcel {
    heads: Vec<Head>,
    turns: Vec<(Control, f32)>,
    sound: [Vec<Frame>; 2],
    out: Vec<f32>,
}

#[derive(Clone)]
enum Work {
    /// A new mixer program begins.
    Mixer,
    Blocks(Arc<Parcel>),
}

/// What one of the threads looks at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Share {
    /// The bits, the zeros, the limiters, and the room while both sliders are open.
    itself: bool,
    /// The twins for a closed slider of A and of B.
    room: [bool; 2],
    ears: bool,
}

const ALL: Share = Share { itself: true, room: [true; 2], ears: true };
const NONE: Share = Share { itself: false, room: [false; 2], ears: false };
const SHARES: [Share; 3] = [
    Share { itself: true, room: [true, false], ..NONE },
    Share { room: [false, true], ..NONE },
    Share { ears: true, ..NONE },
];

/// What the copies have found. Each list has the moments of the first mistakes.
#[derive(Debug, Default)]
pub(super) struct Findings {
    pub bits: Found,
    pub leaks: Found,
    pub ears_in_room: Found,
    pub room_in_ears: Found,
    pub not_zero: Found,
    pub loud: Found,
    pub limiter: Found,
    pub loudest: f32,
    /// Frames in which each kind of twin was there: channel A, channel B, only the headphones side, the headphones.
    pub looked: [u64; 4],
    pub frames: u64,
    /// Frames that had to be exactly 0 in the room and in the headphones.
    pub zeros: [u64; 2],
    /// Frames in which the limiter of the room or of the headphones was at work.
    pub held: [u64; 2],
    pub twins: u64,
}

impl Findings {
    /// Each kind of mistake was looked for by one thread only, apart from the leaks.
    fn join(mut self, other: Findings) -> Findings {
        let found = [
            (&mut self.bits, other.bits),
            (&mut self.leaks, other.leaks),
            (&mut self.ears_in_room, other.ears_in_room),
            (&mut self.room_in_ears, other.room_in_ears),
            (&mut self.not_zero, other.not_zero),
            (&mut self.loud, other.loud),
            (&mut self.limiter, other.limiter),
        ];
        for (all, more) in found {
            all.count += more.count;
            all.first.extend(more.first);
            all.first.sort();
        }
        self.loudest = self.loudest.max(other.loudest);
        let sums = |all: &mut [u64], more: &[u64]| all.iter_mut().zip(more).for_each(|(all, more)| *all += more);
        sums(&mut self.looked, &other.looked);
        sums(&mut self.zeros, &other.zeros);
        sums(&mut self.held, &other.held);
        self.frames += other.frames;
        self.twins += other.twins;
        self
    }
}

/// The end that the judge holds.
#[derive(Debug)]
pub(super) struct Copies {
    threads: Vec<(SyncSender<Work>, JoinHandle<Findings>)>,
    now: Parcel,
}

impl Copies {
    pub fn start(rate: u32, wrong: Option<Wrong>, quick: bool) -> Copies {
        let shares: &[Share] = if quick { &SHARES } else { &[ALL] };
        let start = |share: &Share| {
            let (to, from) = sync_channel(PARCELS);
            let (share, wrong) = (*share, wrong.clone());
            let thread = std::thread::spawn(move || {
                let mut desk = Desk::new(rate, wrong.clone(), share);
                let mut findings = Findings::default();
                for work in from {
                    match work {
                        Work::Mixer => desk = Desk::new(rate, wrong.clone(), share),
                        Work::Blocks(parcel) => desk.parcel(&parcel, &mut findings),
                    }
                }
                findings
            });
            (to, thread)
        };
        Copies { threads: shares.iter().map(start).collect(), now: Parcel::default() }
    }

    fn send(&mut self, work: &Work) {
        for (to, _) in &self.threads {
            to.send(work.clone()).expect("the copies of the mixer have ended too early");
        }
    }

    fn pack(&mut self) {
        let n = self.now.out.len();
        let next = Parcel {
            heads: Vec::with_capacity(PARCEL),
            turns: Vec::new(),
            sound: [Vec::with_capacity(n / OUTS), Vec::with_capacity(n / OUTS)],
            out: Vec::with_capacity(n),
        };
        let full = std::mem::replace(&mut self.now, next);
        self.send(&Work::Blocks(Arc::new(full)));
    }

    pub fn mixer(&mut self) {
        self.pack();
        self.send(&Work::Mixer);
    }

    /// `turns` are the controls that this block found elsewhere than the one before, in the order of `Control::ALL`.
    pub fn block(&mut self, head: Head, turns: &[(Control, f32)], sound: [&[Frame]; 2], out: &[f32]) {
        self.now.heads.push(Head { turns: turns.len(), ..head });
        self.now.turns.extend_from_slice(turns);
        for (to, sound) in self.now.sound.iter_mut().zip(sound) {
            to.extend_from_slice(sound);
        }
        self.now.out.extend_from_slice(out);
        if self.now.heads.len() == PARCEL {
            self.pack();
        }
    }

    pub fn finish(mut self) -> Findings {
        self.pack();
        let threads = std::mem::take(&mut self.threads);
        let done = threads.into_iter().map(|(to, thread)| {
            drop(to);
            thread.join().expect("the copies of the mixer have failed")
        });
        done.reduce(Findings::join).unwrap_or_default()
    }
}

/// A mixer with its outputs, as `LiveMixer` has them behind the two players.
#[derive(Clone)]
struct Copy {
    rate: u32,
    mixer: Mixer,
    outputs: Outputs,
    shut: usize,
    wrong: Option<Wrong>,
}

impl Copy {
    fn new(rate: u32, wrong: Option<Wrong>) -> Copy {
        Copy { rate, mixer: Mixer::new(rate), outputs: Outputs::new(rate), shut: 0, wrong }
    }

    fn turn(&mut self, control: Control, value: f32) {
        // At most one move for each control and block, so there is always room.
        let _ = self.mixer.turn(Move { control, value, at: 0 });
    }

    fn block(&mut self, head: &Head, sound: [&[Frame]; 2], room: &mut Room) {
        let n = head.frames;
        if head.again {
            self.outputs.close();
            self.shut = (self.rate * SHUT_MS / 1000) as usize;
        }
        self.mixer.render(sound, &mut room.room[..n], &mut room.phones[..n]);
        let listen = (self.shut == 0).then_some(Listen::Separate);
        self.outputs.write(listen, &room.room[..n], &room.phones[..n], &mut room.out[..n * OUTS], OUTS);
        self.shut = self.shut.saturating_sub(n);
        if let Some(wrong) = &mut self.wrong {
            wrong.spoil(sound, &mut room.out[..n * OUTS]);
        }
    }
}

/// Room for what a copy makes.
struct Room {
    room: Vec<Frame>,
    phones: Vec<Frame>,
    out: Vec<f32>,
}

impl Room {
    fn fit(&mut self, frames: usize) {
        if self.room.len() < frames {
            self.room.resize(frames, SILENCE);
            self.phones.resize(frames, SILENCE);
            self.out.resize(frames * OUTS, 0.0);
        }
    }
}

/// Loud numbers that never came from a player, and some that aren't numbers.
struct Noise {
    table: Vec<Frame>,
    at: usize,
}

impl Noise {
    fn new() -> Noise {
        let mut dice = Dice::of(0, "other numbers");
        let table = (0..65_536).map(|i| match i {
            // Rare, because the mixer makes silence out of them.
            _ if i % 997 == 5 => [f32::NAN, f32::NEG_INFINITY],
            _ => {
                // Sometimes the loudest that a mixer takes.
                let loud = if i / 4096 % 4 == 3 { 8.0 } else { 1.0 };
                [dice.between(-loud, loud) as f32, dice.between(-loud, loud) as f32]
            }
        });
        Noise { table: table.collect(), at: 0 }
    }

    /// Other ones each time.
    fn next(&mut self, frames: usize) -> usize {
        // An odd step, so that it comes to every place before one comes back.
        self.at = (self.at + 7919 + frames) % (self.table.len() - frames);
        self.at
    }
}

/// How long everything that may stand elsewhere in a twin stays there, in frames.
const MOVES: u64 = 6_000;

struct Twin {
    copy: Copy,
    /// The channels that have other numbers.
    other: [bool; 2],
    /// The controls that stand elsewhere, as bits.
    free: u32,
    dice: Dice,
    next: u64,
}

fn bits(controls: impl IntoIterator<Item = Control>) -> u32 {
    controls.into_iter().fold(0, |all, control| all | 1 << place(control))
}

/// The knobs that only this channel has, without its slider and its Cue.
fn knobs(c: Channel) -> [Control; 5] {
    [Control::Gain(c), Control::Low(c), Control::Mid(c), Control::High(c), Control::Filter(c)]
}

impl Twin {
    fn new(copy: &Copy, other: [bool; 2], free: u32, seed: u64) -> Twin {
        let mut twin = Twin { copy: copy.clone(), other, free, dice: Dice::of(seed, "twin"), next: 0 };
        // First to where a wrong way would be the loudest.
        for control in Control::ALL {
            if free & 1 << place(control) != 0 {
                let up = matches!(control, Control::Gain(_) | Control::Low(_) | Control::Mid(_) | Control::High(_));
                let up = up || control.range().0 == 0.0;
                twin.copy.turn(control, if up { control.range().2 } else { 0.0 });
            }
        }
        twin.next = copy.mixer.frame() + 4 * MOVES;
        twin
    }

    fn block(
        &mut self,
        head: &Head,
        turns: &[(Control, f32)],
        sound: [&[Frame]; 2],
        noise: &mut Noise,
        room: &mut Room,
    ) {
        for (control, value) in turns {
            if self.free & 1 << place(*control) == 0 {
                self.copy.turn(*control, *value);
            }
        }
        if self.copy.mixer.frame() >= self.next {
            self.next += MOVES;
            let control = *self.dice.one_of(&Control::ALL);
            if self.free & 1 << place(control) != 0 {
                let (low, middle, high) = control.range();
                let anywhere = self.dice.between(f64::from(low), f64::from(high)) as f32;
                self.copy.turn(control, *self.dice.one_of(&[low, middle, high, high, anywhere, anywhere]));
            }
        }
        let [a, b] = [noise.next(head.frames), noise.next(head.frames)];
        let other = [&noise.table[a..a + head.frames], &noise.table[b..b + head.frames]];
        let sound = std::array::from_fn(|c| if self.other[c] { other[c] } else { sound[c] });
        self.copy.block(head, sound, room);
    }
}

/// Where a control stands, and since which frame.
#[derive(Clone, Copy)]
struct Stands {
    value: f32,
    since: u64,
}

struct Desk {
    rate: u32,
    share: Share,
    copy: Copy,
    stands: [Stands; CONTROLS],
    for_room: [Option<Twin>; 2],
    for_side: Option<Twin>,
    for_ears: Option<Twin>,
    noise: Noise,
    rooms: [Room; 2],
    /// The last frame in which sound could go into an echo or a reverb.
    wet: Option<u64>,
    /// Since when each limiter had nothing to do.
    under: [u64; 2],
    seed: u64,
}

impl Desk {
    fn new(rate: u32, wrong: Option<Wrong>, share: Share) -> Desk {
        let room = || Room { room: Vec::new(), phones: Vec::new(), out: Vec::new() };
        Desk {
            rate,
            share,
            copy: Copy::new(rate, wrong),
            stands: Control::ALL.map(|c| Stands { value: c.range().1, since: 0 }),
            for_room: [None, None],
            for_side: None,
            for_ears: None,
            noise: Noise::new(),
            rooms: [room(), room()],
            wet: None,
            under: [0; 2],
            seed: 0,
        }
    }

    /// Off for so long that its volume is exactly 0, and `more` frames longer.
    fn is_shut(&self, control: Control, more: u64) -> bool {
        let stands = self.stands[place(control)];
        let off = if control.is_switch() { stands.value < 0.5 } else { is_off(stands.value) };
        // At the start everything is off, and nothing had to move.
        let rests = u64::from(self.rate * RESTS_MS / 1000) + more;
        off && (stands.since == 0 || self.copy.mixer.frame() >= stands.since + rests)
    }

    fn parcel(&mut self, parcel: &Parcel, found: &mut Findings) {
        let (mut turns, mut sound, mut out) = (parcel.turns.as_slice(), 0, 0);
        for head in &parcel.heads {
            let (these, rest) = turns.split_at(head.turns);
            turns = rest;
            let end = sound + head.frames;
            let [a, b] = &parcel.sound;
            let out_end = out + head.frames * OUTS;
            self.block(head, these, [&a[sound..end], &b[sound..end]], &parcel.out[out..out_end], found);
            (sound, out) = (end, out_end);
        }
    }

    fn block(
        &mut self,
        head: &Head,
        turns: &[(Control, f32)],
        sound: [&[Frame]; 2],
        out: &[f32],
        found: &mut Findings,
    ) {
        let frame = self.copy.mixer.frame();
        for (control, value) in turns {
            // The first block tells every control, and most of them are where a new mixer has them.
            let stands = &mut self.stands[place(*control)];
            if stands.value.to_bits() != value.to_bits() {
                *stands = Stands { value: *value, since: frame.max(1) };
            }
        }
        self.choose_twins(found);

        let [mine, others] = &mut self.rooms;
        mine.fit(head.frames);
        others.fit(head.frames);
        let n = head.frames;
        for (control, value) in turns {
            self.copy.turn(*control, *value);
        }
        self.copy.block(head, sound, mine);
        let mine = &mine.out[..n * OUTS];
        if self.share.itself {
            Desk::look_at_card(head, mine, out, found);
        }

        // The twins. They are compared with the copy, so that a fault after the mixer isn't called a leak: it is found above.
        // What leaks inside the mixer is in the copy too.
        let side = |out: &[f32], from: usize| -> Option<usize> {
            (0..n).find(|i| (0..2).any(|k| out[i * OUTS + from + k].to_bits() != mine[i * OUTS + from + k].to_bits()))
        };
        for (c, twin) in self.for_room.iter_mut().enumerate() {
            if let Some(twin) = twin {
                twin.block(head, turns, sound, &mut self.noise, others);
                found.looked[c] += n as u64;
                if let Some(at) = side(&others.out, 0) {
                    let apart = others.out[at * OUTS] - mine[at * OUTS];
                    found.leaks.add(head.now, || format!("channel {:?}, frame {at}, {apart:e}", Channel::ALL[c]));
                }
            }
        }
        if let Some(twin) = &mut self.for_side {
            twin.block(head, turns, sound, &mut self.noise, others);
            found.looked[2] += n as u64;
            if let Some(at) = side(&others.out, 0) {
                found.ears_in_room.add(head.now, || format!("frame {at}"));
            }
        }
        if let Some(twin) = &mut self.for_ears {
            twin.block(head, turns, sound, &mut self.noise, others);
            found.looked[3] += n as u64;
            if let Some(at) = side(&others.out, 2) {
                found.room_in_ears.add(head.now, || format!("frame {at}"));
            }
        }
        if self.share.itself {
            self.look_at_zeros(head, out, found);
            self.look_at_limiters(head, found);
        }
    }

    /// What the card got, against what the copy has made.
    fn look_at_card(head: &Head, mine: &[f32], out: &[f32], found: &mut Findings) {
        found.frames += head.frames as u64;
        let first = if head.stale {
            out.iter().position(|x| *x != 0.0)
        } else {
            out.iter().zip(mine).position(|(x, y)| x.to_bits() != y.to_bits())
        };
        if let Some(at) = first {
            let what = || format!("output {} frame {}: {} in place of {}", at % OUTS + 1, at / OUTS, out[at], mine[at]);
            found.bits.add(head.now, what);
        }
        let peak = out.iter().fold(0.0_f32, |peak, x| if x.is_finite() { peak.max(x.abs()) } else { f32::INFINITY });
        found.loudest = found.loudest.max(peak);
        if peak > CEILING {
            found.loud.add(head.now, || format!("{peak}"));
        }
    }

    /// Before the turns of a block are made: which twins it needs.
    fn choose_twins(&mut self, found: &mut Findings) {
        use Control::{
            Blend, Cue, Echo, EchoAmount, EchoBeats, Main, Phones, Reverb, ReverbAmount, ReverbLength, Slider,
        };
        let ears = bits([Cue(Channel::A), Cue(Channel::B), Blend, Phones]);
        let mut none = true;
        for (i, c) in Channel::ALL.into_iter().enumerate() {
            if self.is_shut(Slider(c), 0) {
                none = false;
                if self.for_room[i].is_none() && self.share.room[i] {
                    let free = ears | bits(knobs(c)) | bits([Echo(c), Reverb(c)]);
                    self.for_room[i] = Some(Twin::new(&self.copy, [i == 0, i == 1], free, self.seed));
                    (self.seed, found.twins) = (self.seed + 1, found.twins + 1);
                }
            } else {
                self.for_room[i] = None;
            }
        }
        if !none || !self.share.itself {
            self.for_side = None;
        } else if self.for_side.is_none() {
            self.for_side = Some(Twin::new(&self.copy, [false; 2], ears, self.seed));
            (self.seed, found.twins) = (self.seed + 1, found.twins + 1);
        }

        if !self.share.ears || !self.is_shut(Blend, 0) {
            self.for_ears = None;
            return;
        }
        let other = Channel::ALL.map(|c| self.is_shut(Cue(c), 0));
        // One that gets its Cue needs its own sound again, and its EQ has to have heard it before.
        if self.for_ears.as_ref().is_none_or(|twin| twin.other != other) {
            let mut free = bits([Main, EchoAmount, EchoBeats, ReverbAmount, ReverbLength, Control::Tempo]);
            for (c, other) in Channel::ALL.into_iter().zip(other) {
                free |= bits([Slider(c), Echo(c), Reverb(c)]) | if other { bits(knobs(c)) } else { 0 };
            }
            self.for_ears = Some(Twin::new(&self.copy, other, free, self.seed));
            (self.seed, found.twins) = (self.seed + 1, found.twins + 1);
        }
    }

    /// Closed is closed (rule 116), and an effect that rings is the only thing that may still be heard (rule 67).
    fn look_at_zeros(&mut self, head: &Head, out: &[f32], found: &mut Findings) {
        let (n, frame) = (head.frames as u64, self.copy.mixer.frame());
        // What was inside the limiter has to come out too. All of it must be true since before this block began.
        let more = n + self.copy.mixer.delay() as u64 + 16;
        let goes_in = |c| {
            let sent = !self.is_shut(Control::Echo(c), 0) || !self.is_shut(Control::Reverb(c), 0);
            sent && !self.is_shut(Control::Slider(c), 0)
        };
        if Channel::ALL.into_iter().any(goes_in) {
            self.wet = Some(frame);
        }
        let shut = |control| self.is_shut(control, more);
        let dry = self.wet.is_none_or(|wet| frame > wet + TAIL * u64::from(self.rate) + more)
            || shut(Control::EchoAmount) && shut(Control::ReverbAmount);
        let sliders = Channel::ALL.into_iter().all(|c| shut(Control::Slider(c)));
        let cues = Channel::ALL.into_iter().all(|c| shut(Control::Cue(c)));
        let room = shut(Control::Main) || sliders && dry;
        let phones = shut(Control::Phones) || cues && (shut(Control::Blend) || sliders && dry);
        for (i, silent) in [room, phones].into_iter().enumerate() {
            if silent {
                found.zeros[i] += n;
                let loud = out.as_chunks::<OUTS>().0.iter().position(|x| x[2 * i] != 0.0 || x[2 * i + 1] != 0.0);
                if let Some(at) = loud {
                    let name = ["the room", "the headphones"][i];
                    found.not_zero.add(head.now, || format!("{name}, frame {at}"));
                }
            }
        }
    }

    fn look_at_limiters(&mut self, head: &Head, found: &mut Findings) {
        let (meters, frame) = (self.copy.mixer.meters(), self.copy.mixer.frame());
        let both = [(meters.room, meters.room_held), (meters.phones, meters.phones_held)];
        for (i, (light, held)) in both.into_iter().enumerate() {
            if held < 1.0 {
                found.held[i] += head.frames as u64;
            }
            // The light falls by less than a hundredth in a block, so it still shows what the limiter has just seen.
            if light * HEADROOM > CEILING * 0.99 {
                self.under[i] = frame;
            } else if held < 1.0 && frame > self.under[i] + LIMITER_RESTS_MS * u64::from(self.rate) / 1000 {
                found.limiter.add(head.now, || format!("{held} left, and the light is at {light}"));
            }
        }
    }
}
