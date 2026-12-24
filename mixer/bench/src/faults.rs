//! Mixers with a known fault. Each one is the real mixer with something wrong around it. A test that finds nothing in a good
//! mixer says something only when it finds the fault in one of these.

use crate::Mix;
use mixer_core::{Channel, Control, Frame, Meters, Mixer, Move, SILENCE};

/// What is wrong.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Fault {
    /// Nothing. The wrapping itself must change nothing.
    None,

    // Leaks into the room.
    /// This channel is in the room, this many dB down, whatever its slider does.
    Leak(Channel, f32),
    /// The echo of this channel takes a part of its sound, 120 dB down, before the slider. It comes back after 20 ms.
    EchoBeforeSlider(Channel),
    /// This channel is in the room 60 dB down, but only 3.9 s after it came in.
    LateLeak(Channel),
    /// The slider of this channel ends at -100 dB.
    SliderStaysOpen(Channel),
    /// A Cue button that is pressed makes the room louder by one part in a million.
    CueInRoom,
    /// The place of the blend does the same.
    BlendInRoom,
    /// The place of the headphones volume does the same.
    PhonesInRoom,

    // Leaks into the headphones.
    /// This channel is in the headphones at -120 dB, whatever its Cue button and the blend do.
    Uncued(Channel),
    /// A Cue button that is pressed makes the headphones louder by one part in a million, also at the end of the blend.
    CueAtBlendOne,

    // One of two is different.
    /// The filter of channel B turns the wrong way.
    FilterBackwards,
    /// The middle knob of channel A turns the one of channel B too.
    MiddleTurnsBoth,
    /// The right side of the room is a ten-thousandth louder.
    RightLouder,
    /// The headphones are a ten-thousandth louder than the room.
    PhonesLouder,

    // The sound itself.
    /// One bit is wrong, once in a million frames.
    OneBit,
    /// The left end of the filter comes a thousandth too early. After it was used, the room is one part in ten million
    /// louder.
    KnobLeavesTrace,
    /// The sound comes one frame late.
    OneFrameLate,
    /// The first frame of each block has another last bit.
    BlockSize,
    /// The output is never exactly 0.
    NeverSilent,
    /// The limiter lets a sound through that is 1% too loud.
    TooLoud,

    // Damage.
    /// An input that isn't a number comes out as one.
    PassesBadNumbers,
    /// After an input that made no sense, the room stays a ten-thousandth louder.
    DamageStays,
    /// A move counts 16 frames too early.
    MoveEarly,
    /// A move that isn't a number puts the control at 0.
    BadMoveCounts,
    /// A move that is out of range counts as the start place.
    FarMoveForgotten,
    /// A move that comes too late is thrown away.
    LateMoveForgotten,
    /// Moves act in the order of their moments, not in the order in which they were sent.
    MovesOvertake,
    /// A full queue takes the move and forgets it.
    FullQueueSilent,
    /// Missing frames of the input aren't counted.
    MissingNotCounted,
    /// An input that is too short goes on with its last frame.
    ShortInputHolds,
    /// Headphones that are shorter than the room also make the room shorter.
    ShortPhonesCutRoom,
    /// An empty block counts as a frame.
    EmptyBlockCounts,
    /// The lights show a number that isn't one, once.
    BadLight,

    // Memory.
    /// Reserves memory while it plays.
    ReservesInRender,
    /// Reserves memory when a control moves.
    ReservesInTurn,
    /// Holds 20 MB more.
    Heavy,
}

/// One part in a million: -120 dB.
const LITTLE: f32 = 1e-6;

/// The real mixer with a fault.
pub struct Faulty {
    mix: Mixer,
    fault: Fault,
    /// How many frames it has made.
    made: u64,
    /// Where each control was put last.
    places: [f32; Control::ALL.len()],
    /// The input of a channel, for a leak that comes later.
    line: Vec<f32>,
    /// The last frame of the room.
    before: Frame,
    /// Moves that wait for their moment outside the mixer.
    waiting: Vec<Move>,
    was_used: bool,
    was_damaged: bool,
    ballast: Vec<u8>,
}

/// As the mixer takes it: nothing that isn't a number, nothing enormous.
fn tame(x: f32) -> f32 {
    if x.is_nan() { 0.0 } else { x.clamp(-8.0, 8.0) }
}

impl Faulty {
    pub fn new(rate: u32, fault: Fault) -> Self {
        let late = matches!(fault, Fault::LateLeak(_));
        let mut faulty = Self {
            mix: Mixer::new(rate),
            fault,
            made: 0,
            places: Control::ALL.map(|c| c.range().1),
            line: vec![0.0; if late { rate as usize * 39 / 10 } else { rate as usize / 50 }],
            before: SILENCE,
            waiting: Vec::new(),
            was_used: false,
            was_damaged: false,
            ballast: if fault == Fault::Heavy { vec![1; 20_000_000] } else { Vec::new() },
        };
        if let Fault::SliderStaysOpen(c) = fault {
            // It also stands there from the start.
            let _ = faulty.turn(Move { control: Control::Slider(c), value: 0.0, at: 0 });
        }
        faulty
    }

    fn place(&self, control: Control) -> f32 {
        Control::ALL.iter().position(|&c| c == control).map_or(0.0, |i| self.places[i])
    }

    fn cued(&self) -> bool {
        Channel::ALL.iter().any(|&c| self.place(Control::Cue(c)) >= 0.5)
    }

    /// Changes one frame of the output. `sound` is what came in at that frame.
    fn spoil(&mut self, sound: [Frame; 2], first: bool, room: &mut Frame, phones: &mut Frame) {
        let of = |c: Channel| sound[usize::from(c == Channel::B)].map(tame);
        let louder = |x: &mut Frame| *x = x.map(|v| v * (1.0 + LITTLE));
        match self.fault {
            Fault::Leak(c, db) => {
                let volume = 10f32.powf(db / 20.0);
                *room = [0, 1].map(|i| room[i] + of(c)[i] * volume);
            }
            Fault::EchoBeforeSlider(c) => {
                let place = self.made as usize % self.line.len();
                let late = std::mem::replace(&mut self.line[place], 0.0);
                if self.place(Control::Echo(c)) >= 0.5 {
                    self.line[place] = of(c)[0] * LITTLE;
                }
                *room = room.map(|v| v + late);
            }
            Fault::LateLeak(c) => {
                let place = self.made as usize % self.line.len();
                let late = std::mem::replace(&mut self.line[place], of(c)[0] * 1e-3);
                *room = room.map(|v| v + late);
            }
            Fault::RightLouder => room[1] *= 1.0001,
            Fault::PhonesLouder => *phones = phones.map(|v| v * 1.0001),
            Fault::CueInRoom if self.cued() => louder(room),
            Fault::BlendInRoom if self.place(Control::Blend) > 0.1 => louder(room),
            Fault::PhonesInRoom if self.place(Control::Phones) > 0.1 => louder(room),
            Fault::Uncued(c) => *phones = [0, 1].map(|i| phones[i] + of(c)[i] * LITTLE),
            Fault::CueAtBlendOne if self.cued() => louder(phones),
            Fault::OneBit if self.made % 1_000_000 == 777_777 => room[0] = f32::from_bits(room[0].to_bits() ^ 1),
            Fault::KnobLeavesTrace if self.was_used => *room = room.map(|v| v * (1.0 + 1e-7)),
            Fault::DamageStays => {
                self.was_damaged |= sound.iter().flatten().any(|v| v.is_nan() || v.abs() > 8.0);
                if self.was_damaged {
                    *room = room.map(|v| v * 1.0001);
                }
            }
            Fault::OneFrameLate => std::mem::swap(room, &mut self.before),
            Fault::BlockSize if first => *room = room.map(|v| f32::from_bits(v.to_bits() ^ 1)),
            Fault::NeverSilent => *room = room.map(|v| if v == 0.0 { 1e-30 } else { v }),
            Fault::TooLoud => *room = room.map(|v| v * 1.01),
            Fault::PassesBadNumbers if sound.iter().flatten().any(|v| !v.is_finite()) => room[0] = f32::NAN,
            _ => {}
        }
    }
}

impl Mix for Faulty {
    fn rate(&self) -> u32 {
        self.mix.rate()
    }

    fn delay(&self) -> usize {
        self.mix.delay()
    }

    fn turn(&mut self, mut m: Move) -> Result<(), Move> {
        let sent = m;
        let (low, start, high) = m.control.range();
        match self.fault {
            // 0.0131 on the slider is a volume of about -100 dB.
            Fault::SliderStaysOpen(c) if m.control == Control::Slider(c) => m.value = m.value.max(0.0131),
            Fault::FilterBackwards if m.control == Control::Filter(Channel::B) => m.value = -m.value,
            Fault::MiddleTurnsBoth if m.control == Control::Mid(Channel::A) => {
                let _ = self.mix.turn(Move { control: Control::Mid(Channel::B), ..m });
            }
            Fault::MoveEarly => m.at = m.at.saturating_sub(16),
            Fault::BadMoveCounts if m.value.is_nan() => m.value = 0.0,
            Fault::FarMoveForgotten if m.value < low || m.value > high => m.value = start,
            Fault::LateMoveForgotten if m.at < self.made => return Ok(()),
            Fault::MovesOvertake => {
                self.waiting.push(m);
                return Ok(());
            }
            Fault::ReservesInTurn => self.ballast = vec![1; 16],
            _ => {}
        }
        if let Err(back) = self.mix.turn(m) {
            return if self.fault == Fault::FullQueueSilent {
                Ok(())
            } else {
                Err(Move { value: sent.value, at: sent.at, ..back })
            };
        }
        self.was_used |= matches!(m.control, Control::Filter(_)) && m.value.abs() > 0.1;
        if let Some(i) = Control::ALL.iter().position(|&c| c == m.control) {
            self.places[i] = m.value;
        }
        Ok(())
    }

    fn render(&mut self, sound: [&[Frame]; 2], room: &mut [Frame], phones: &mut [Frame]) {
        // Those whose moment comes in this block go in first.
        let end = self.made + room.len() as u64;
        let (now, later) = std::mem::take(&mut self.waiting).into_iter().partition(|m| m.at < end);
        self.waiting = later;
        let mut now: Vec<Move> = now;
        now.sort_by_key(|m| m.at);
        for m in now {
            let _ = self.mix.turn(m);
        }

        let frames = room.len();
        match self.fault {
            Fault::ShortInputHolds => {
                let long = sound.map(|s| {
                    let last = s.last().copied().unwrap_or(SILENCE);
                    let mut s = s.to_vec();
                    s.resize(frames, last);
                    s
                });
                self.mix.render([&long[0], &long[1]], room, phones);
            }
            Fault::ShortPhonesCutRoom => {
                let short = frames.min(phones.len());
                self.mix.render(sound, &mut room[..short], phones);
            }
            Fault::EmptyBlockCounts if frames == 0 => self.mix.render(sound, &mut [SILENCE], &mut [SILENCE]),
            _ => self.mix.render(sound, room, phones),
        }
        if self.fault == Fault::ReservesInRender {
            self.ballast = vec![1; 16];
        }
        let mut nobody = SILENCE;
        for (i, x) in room.iter_mut().enumerate() {
            let now = sound.map(|s| s.get(i).copied().unwrap_or(SILENCE));
            self.spoil(now, i == 0, x, phones.get_mut(i).unwrap_or(&mut nobody));
            self.made += 1;
        }
    }

    fn meters(&self) -> Meters {
        let mut meters = self.mix.meters();
        match self.fault {
            Fault::MissingNotCounted => meters.missing = 0,
            Fault::BadLight if self.made > 5000 => meters.phones = f32::NAN,
            _ => {}
        }
        meters
    }
}
