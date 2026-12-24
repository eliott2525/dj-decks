//! The tests of the one promise that matters most: the room never gets a sound that came into a channel while its slider was
//! closed. The words are in `mixer/SPEC.md`, "What a leak is, and what isn't".
//!
//! A twin test plays the same thing twice, with one difference that nobody in the room may hear, and compares every bit. So
//! it doesn't ask how loud a leak is.

use crate::hands::{Scene, place};
use crate::signals::{Random, noise};
use crate::{Heard, Mix, at};
use mixer_core::{Channel, Control, Frame, Meters, Move};
use std::ops::Range;

/// What comes in while nobody may hear it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Instead {
    Silence,
    /// Noise at +18 dB, the loudest that the mixer takes.
    Loud,
    NotANumber,
    Infinite,
    Enormous,
}

impl Instead {
    pub const ALL: [Instead; 5] =
        [Instead::Silence, Instead::Loud, Instead::NotANumber, Instead::Infinite, Instead::Enormous];

    pub fn fill(self, sound: &mut [Frame], seed: u64) {
        let mut random = Random::new(seed ^ 0x1057);
        for x in sound.iter_mut().flatten() {
            let sign = if random.below(2) == 0 { 1.0 } else { -1.0 };
            *x = match self {
                Instead::Silence => 0.0,
                Instead::Loud => random.signed() * 8.0,
                Instead::NotANumber => f32::NAN,
                Instead::Infinite => sign * f32::INFINITY,
                Instead::Enormous => sign * [f32::MAX, 1e30, 1e9][random.below(3)],
            };
        }
    }
}

/// The time after which a control is exactly where the hand is (rule 5).
pub fn arrived(rate: u32) -> usize {
    (rate as usize * 30).div_ceil(1000)
}

/// The same for the three EQ knobs, which need 15 ms more.
pub fn eq_arrived(rate: u32) -> usize {
    (rate as usize * 45).div_ceil(1000)
}

/// Where every control was put last.
#[derive(Debug, Clone)]
pub struct Places([f32; Control::ALL.len()]);

impl Places {
    fn new() -> Self {
        Self(Control::ALL.map(|c| c.range().1))
    }

    fn turn(&mut self, m: Move) {
        // Something that isn't a number is ignored (rule 1).
        if !m.value.is_nan()
            && let Some(i) = Control::ALL.iter().position(|&c| c == m.control)
        {
            self.0[i] = m.value;
        }
    }

    pub fn of(&self, control: Control) -> f32 {
        Control::ALL.iter().position(|&c| c == control).map_or(0.0, |i| self.0[i])
    }

    /// The last hundredth of a slider is the end (rule 2).
    pub fn at_bottom(&self, control: Control) -> bool {
        self.of(control) <= 0.01
    }

    pub fn at_top(&self, control: Control) -> bool {
        self.of(control) >= 0.99
    }

    pub fn is_on(&self, switch: Control) -> bool {
        self.of(switch) >= 0.5
    }
}

/// The frames of the input during which `rule` surely holds. Each piece starts 30 ms after the hand got there, when the
/// control has arrived, or at frame 0 when it stood there from the beginning. It ends when the hand leaves.
pub fn pieces(moves: &[Move], rate: u32, frames: usize, rule: impl Fn(&Places) -> bool) -> Vec<Range<usize>> {
    let mut places = Places::new();
    let mut since = rule(&places).then_some(0);
    let mut found = Vec::new();
    // A move never overtakes one that was sent before it (rule 4).
    let mut now = 0;
    for &m in moves {
        now = now.max(m.at as usize);
        places.turn(m);
        match (since, rule(&places)) {
            (None, true) => since = Some(now + arrived(rate)),
            (Some(start), false) => {
                found.push(start..now.min(frames));
                since = None;
            }
            _ => {}
        }
    }
    found.extend(since.map(|start| start..frames));
    found.retain(|p| p.start < p.end);
    found
}

fn longest(pieces: Vec<Range<usize>>) -> Option<Range<usize>> {
    pieces.into_iter().max_by_key(|p| p.end - p.start)
}

/// Every bit is the same.
pub fn same(name: &str, one: &[Frame], two: &[Frame], frames: Range<usize>) -> Result<(), String> {
    let bits = |x: Frame| x.map(f32::to_bits);
    match frames.clone().find(|&i| bits(one[i]) != bits(two[i])) {
        None => Ok(()),
        Some(i) => {
            let count = frames.clone().filter(|&i| bits(one[i]) != bits(two[i])).count();
            Err(format!(
                "{name}: {count} frames of {frames:?} differ, the first one is {i}: {:?} and {:?}",
                one[i], two[i]
            ))
        }
    }
}

/// The loudest number.
pub fn loudest(sound: &[Frame]) -> f32 {
    sound.iter().flatten().fold(0.0, |m, x| m.max(x.abs()))
}

/// What was compared, so that a caller can see that the test wasn't empty.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Compared {
    pub frames: usize,
    /// The loudest number in the output that was compared.
    pub loudest: f32,
}

impl Compared {
    fn over(sound: &[Frame], frames: Range<usize>) -> Self {
        Self { frames: frames.len(), loudest: loudest(&sound[frames]) }
    }
}

/// What a scene sounds like without a change.
pub type Base = (Heard, Meters);

/// 1. The twin test for the room. While the slider of `channel` is closed, something else comes in. The room can't tell.
pub fn room_twin<M: Mix>(
    make: &impl Fn(u32) -> M,
    scene: &Scene,
    base: &Base,
    channel: Channel,
    kind: Instead,
) -> Result<Compared, String> {
    let rule = |p: &Places| p.at_bottom(Control::Slider(channel));
    let Some(closed) = longest(pieces(&scene.moves, scene.rate, scene.frames(), rule)) else {
        return Ok(Compared::default());
    };
    room_twin_from(make, scene, base, channel, kind, closed)
}

/// The same, with the frames of the input that are changed.
///
/// It compares the output up to the frame at which the slider opens again, and not further. What comes out after that was
/// still on its way, but the limiter looks 1.5 ms ahead (rule 72), and may already make room for what comes in now.
pub fn room_twin_from<M: Mix>(
    make: &impl Fn(u32) -> M,
    scene: &Scene,
    base: &Base,
    channel: Channel,
    kind: Instead,
    closed: Range<usize>,
) -> Result<Compared, String> {
    let (heard, meters) = changed(scene, channel, kind, closed.clone()).hear(make);
    let name = format!("the room, with {kind:?} in {channel:?} from {}", closed.start);
    same(&name, &base.0.room, &heard.room, closed.clone())?;
    if closed.end == scene.frames() {
        let light = |m: &Meters| [m.room, m.room_held].map(f32::to_bits);
        if light(&meters) != light(&base.1) {
            return Err(format!("the light of the room, with {kind:?} in {channel:?}: {:?} and {meters:?}", base.1));
        }
    }
    Ok(Compared::over(&base.0.room, closed))
}

fn changed(scene: &Scene, channel: Channel, kind: Instead, frames: Range<usize>) -> Scene {
    let mut other = scene.clone();
    let sound = &mut other.sound[usize::from(channel == Channel::B)];
    kind.fill(&mut sound[frames.clone()], 99);
    // Silence in place of silence would be an empty test.
    if kind == Instead::Silence && loudest(&scene.sound[usize::from(channel == Channel::B)][frames.clone()]) == 0.0 {
        Instead::Loud.fill(&mut sound[frames], 99);
    }
    other
}

fn phones_side(control: Control) -> bool {
    matches!(control, Control::Cue(_) | Control::Blend | Control::Phones)
}

/// 2. The twin test for the headphones side. Cue, blend and the headphones volume do something else. The room can't tell.
pub fn phones_side_twin<M: Mix>(
    make: &impl Fn(u32) -> M,
    scene: &Scene,
    base: &Base,
    seed: u64,
) -> Result<Compared, String> {
    let frames = scene.frames();
    let mut random = Random::new(seed ^ 0xc0e);
    let mut other = scene.clone();
    other.moves.retain(|m| !phones_side(m.control));
    let mut more = Vec::new();
    for control in Control::ALL.into_iter().filter(|&c| phones_side(c)) {
        // Everything low, then one Cue button, then everything high. So whatever the first run does, each control differs
        // from it for a while, also for a fault that only asks whether any button is pressed. Then at random.
        let (low, _, high) = control.range();
        let rises = if control == Control::Cue(Channel::A) { frames / 4 } else { frames / 2 };
        more.extend([at(0, control, low), at(rises, control, high)]);
        for _ in 0..4 {
            more.push(at(frames * 3 / 4 + random.below(frames / 4), control, place(&mut random, control)));
        }
    }
    let (heard, _) = other.with(more).hear(make);
    same("the room, with other headphones", &base.0.room, &heard.room, 0..frames)?;
    Ok(Compared::over(&base.0.room, 0..frames))
}

/// 3. The silent test. Both sliders are closed from the start, so the room is exactly 0.
pub fn silent<M: Mix>(make: &impl Fn(u32) -> M, scene: &Scene) -> Result<(), String> {
    let closed = |p: &Places| Channel::ALL.iter().all(|&c| p.at_bottom(Control::Slider(c)));
    let frames = scene.frames();
    assert_eq!(pieces(&scene.moves, scene.rate, frames, closed), vec![0..frames], "both sliders stay closed");
    let (heard, meters) = scene.hear(make);
    if let Some(i) = heard.room.iter().position(|x| *x != [0.0, 0.0]) {
        return Err(format!("the room isn't silent, frame {i}: {:?}", heard.room[i]));
    }
    if meters.room != 0.0 {
        return Err(format!("the light of the room shows {}", meters.room));
    }
    Ok(())
}

/// 4. The other way round. While the blend is at 0 and `channel` isn't cued, something else comes in. The headphones can't
///    tell.
pub fn uncued_twin<M: Mix>(
    make: &impl Fn(u32) -> M,
    scene: &Scene,
    base: &Base,
    channel: Channel,
    kind: Instead,
) -> Result<Compared, String> {
    let rule = |p: &Places| p.at_bottom(Control::Blend) && !p.is_on(Control::Cue(channel));
    let Some(piece) = longest(pieces(&scene.moves, scene.rate, scene.frames(), rule)) else {
        return Ok(Compared::default());
    };
    let (heard, _) = changed(scene, channel, kind, piece.clone()).hear(make);
    let name = format!("the headphones, with {kind:?} in {channel:?}, which isn't cued, from {}", piece.start);
    same(&name, &base.0.phones, &heard.phones, piece.clone())?;
    Ok(Compared::over(&base.0.phones, piece))
}

/// 5. While the blend is at 1, the Cue buttons do something else. The headphones can't tell.
pub fn cue_twin<M: Mix>(make: &impl Fn(u32) -> M, scene: &Scene, base: &Base, seed: u64) -> Result<Compared, String> {
    let rule = |p: &Places| p.at_top(Control::Blend);
    let Some(piece) = longest(pieces(&scene.moves, scene.rate, scene.frames(), rule)) else {
        return Ok(Compared::default());
    };
    let inside = |m: &Move| piece.contains(&(m.at as usize)) && matches!(m.control, Control::Cue(_));
    let mut random = Random::new(seed ^ 0xb1e);
    let mut other = scene.clone();
    other.moves.retain(|m| !inside(m));
    let mut more = Vec::new();
    let mut places = Places::new();
    scene.moves.iter().filter(|m| m.at as usize <= piece.start).for_each(|&m| places.turn(m));
    for (i, channel) in Channel::ALL.into_iter().enumerate() {
        // First one button changes, a quarter later the other one too. Both at once would hide a fault that only asks
        // whether any button is pressed. In the second half they are pressed at random.
        let changed = f32::from(u8::from(!places.is_on(Control::Cue(channel))));
        more.push(at(piece.start + i * piece.len() / 4, Control::Cue(channel), changed));
        for _ in 0..3 {
            let moment = piece.start + piece.len() / 2 + random.below(piece.len().div_ceil(2));
            more.push(at(moment, Control::Cue(channel), random.below(2) as f32));
        }
    }
    let (heard, _) = other.with(more).hear(make);
    let name = format!("the headphones, with other Cue buttons from {} and the blend at 1", piece.start);
    same(&name, &base.0.phones, &heard.phones, piece.clone())?;
    Ok(Compared::over(&base.0.phones, piece))
}

/// The six places where every control is tried: lowest, start, highest, and three odd ones.
pub fn six_places(control: Control) -> [f32; 6] {
    let (low, start, high) = control.range();
    let way = high - low;
    [low, start, high, low + way * 0.013, low + way * 0.37, low + way * 0.8317]
}

/// A hand that moves this control all the time, once every `every` milliseconds.
pub fn restless(control: Control, rate: u32, frames: Range<usize>, every: usize, seed: u64) -> Vec<Move> {
    let mut random = Random::new(seed);
    let (low, _, high) = control.range();
    let mut value = low;
    let mut moves = Vec::new();
    for moment in frames.step_by(rate as usize * every / 1000) {
        // Mostly small steps, sometimes a jump.
        value = if random.below(6) == 0 {
            place(&mut random, control)
        } else {
            (value + (high - low) * 0.1 * random.signed()).clamp(low, high)
        };
        moves.push(at(moment, control, value));
    }
    moves
}

/// The other channel.
pub fn other(channel: Channel) -> Channel {
    if channel == Channel::A { Channel::B } else { Channel::A }
}

/// When the slider of [`closing`] closes, and how long the scene lasts, in milliseconds.
pub const CLOSES_MS: usize = 60;
pub const LASTS_MS: usize = 130;

/// `channel` plays loud into an echo and a reverb, and stays open. `both` says whether the other channel plays too.
pub fn open(rate: u32, channel: Channel, both: bool, seed: u64) -> Scene {
    let frames = LASTS_MS * rate as usize / 1000;
    let mut moves = vec![
        at(0, Control::Slider(channel), 1.0),
        at(0, Control::Main, 1.0),
        at(0, Control::Phones, 1.0),
        at(0, Control::Blend, 0.5),
        at(0, Control::Cue(channel), 1.0),
        at(0, Control::Echo(channel), 1.0),
        at(0, Control::Reverb(channel), 1.0),
        at(0, Control::EchoAmount, 0.5),
        at(0, Control::ReverbAmount, 0.5),
        // 62.5 ms at 120 BPM. So the echo of what came in just before the end is heard after the slider has closed.
        at(0, Control::EchoBeats, 0.125),
    ];
    let mut sound = [noise(seed, 0.7, frames), noise(seed + 1, 0.7, frames)];
    if both {
        moves.push(at(0, Control::Slider(other(channel)), 0.8));
    } else {
        // Next to silence, the smallest leak has bits of its own.
        sound[usize::from(channel == Channel::A)].fill([0.0; 2]);
    }
    Scene { rate, moves, sound, blocks: vec![256] }
}

/// The same, and the slider closes while the tail rings.
pub fn closing(rate: u32, channel: Channel, both: bool, seed: u64) -> Scene {
    let moment = CLOSES_MS * rate as usize / 1000;
    open(rate, channel, both, seed).with([at(moment, Control::Slider(channel), 0.0)])
}

/// How long a scene of [`long_closing`] lasts, in seconds. The longest echo is 4 s. So what comes in after the slider has
/// closed has the time to come back from any place in the echo's memory.
pub const LONG: f64 = 4.6;

/// [`closing`], long enough for a leak that comes late. The time of the echo is `seconds`.
pub fn long_closing(rate: u32, channel: Channel, both: bool, seconds: f64, seed: u64) -> Scene {
    let frames = (LONG * f64::from(rate)) as usize;
    let mut scene = closing(rate, channel, both, seed);
    for (i, sound) in scene.sound.iter_mut().enumerate() {
        let silent = !both && i != usize::from(channel == Channel::B);
        *sound = if silent { vec![[0.0; 2]; frames] } else { noise(seed + i as u64, 0.7, frames) };
    }
    // As many beats of the slowest tempo that fits.
    let beats = [0.25, 1.0, 4.0].into_iter().find(|b| 60.0 * b / seconds <= 250.0).unwrap_or(4.0);
    scene.with([at(0, Control::EchoBeats, beats as f32), at(0, Control::Tempo, (60.0 * beats / seconds) as f32)])
}

/// `MIXER_FULL=1` in the environment: every combination at every rate, in place of taking turns. For GitHub's computers.
pub fn full() -> bool {
    std::env::var("MIXER_FULL").is_ok_and(|x| x == "1")
}

/// The rates to try in the case with this number: one after the other, or all.
pub fn rates(case: usize) -> Vec<u32> {
    let all = [44_100, 48_000, 96_000, 192_000];
    if full() { all.to_vec() } else { vec![all[case % all.len()]] }
}

/// The bad inputs to try in the case with this number: loud noise always, and one of the others or all.
pub fn kinds(case: usize) -> Vec<Instead> {
    if full() { Instead::ALL.to_vec() } else { vec![Instead::Loud, Instead::ALL[[0, 2, 3, 4][case % 4]]] }
}
