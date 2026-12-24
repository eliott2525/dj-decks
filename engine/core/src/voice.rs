use crate::key_lock::StretchPool;
use crate::loops::{BLEND_CHUNK, Fade};
use crate::place::Line;
use crate::sinc::{SincScratch, SincTable};
use crate::{Frame, SILENCE, Track};

/// The most sounds that play at once. The worst case is six: key lock switches during a jump, and goes off again.
pub(crate) const SOUNDS: usize = 8;

/// The most blends that one sound can be in at once.
const WEIGHTS: usize = 5;

/// One side of a blend, as a volume.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum BlendWeight {
    /// The new sound of the blend.
    New(Fade),
    /// The old sound of the blend.
    Old(Fade),
}

impl BlendWeight {
    #[inline]
    pub fn gain_at(self, frame: u64) -> f32 {
        match self {
            BlendWeight::New(fade) => fade.weights_at(frame)[1],
            BlendWeight::Old(fade) => fade.weights_at(frame)[0],
        }
    }

    fn end_frame(self) -> u64 {
        match self {
            BlendWeight::New(fade) | BlendWeight::Old(fade) => fade.end_frame(),
        }
    }

    /// Whether the volume is 0 after the blend, and not 1. A way back turns that round (rule 29).
    fn ends(self) -> bool {
        match self {
            BlendWeight::New(fade) => fade.back.is_some(),
            BlendWeight::Old(fade) => fade.back.is_none(),
        }
    }
}

/// The volumes of the blends that one sound is in, all multiplied.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Weights([Option<BlendWeight>; WEIGHTS]);

impl Weights {
    fn with(mut self, weight: BlendWeight) -> Weights {
        if let Some(free) = self.0.iter_mut().find(|w| w.is_none()) {
            *free = Some(weight);
        }
        self
    }

    #[inline]
    fn gain_at(&self, frame: u64) -> f32 {
        self.0.iter().flatten().fold(1.0, |gain, w| gain * w.gain_at(frame))
    }
}

/// Where a sound comes from.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Source {
    /// The track on one lap along the line of the deck, so the pitch follows the speed.
    Direct { behind: i64 },
    /// The same for a sound that falls after a hand moved it. It can be as fast as a hand, and gets the filters of one
    /// (rule 62).
    Hand { behind: i64 },
    /// The track on one lap at normal speed, along a line of its own.
    Natural { line: Line, behind: i64 },
    /// A grain machine. It plays the laps that it has in its material.
    Machine { slot: usize },
}

/// One of the sounds that play now.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Sound {
    pub source: Source,
    weights: Weights,
}

impl Sound {
    /// The first output frame at which a blend has ended this sound. `None`: it stays.
    pub fn end_frame(&self) -> Option<u64> {
        self.weights.0.iter().flatten().filter(|w| w.ends()).map(|w| w.end_frame()).min()
    }
}

/// All the sounds of the deck that play now, each with its own lap and its own volume. They add up to one sound at full
/// volume: whatever takes over, everything that was there falls by as much as the new sound rises. So a press never has
/// to know what goes on: a stop, a jump and a switch of key lock reach every sound in the same way.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Voice {
    sounds: [Option<Sound>; SOUNDS],
    /// The first output frame at which one of the blends ends. During a nudge every frame asks for it.
    next_change: Option<u64>,
}

impl Voice {
    pub fn only(source: Source) -> Voice {
        let mut voice = Voice::default();
        voice.push(source, Weights::default());
        voice
    }

    /// A sound that comes in during `fade`, or that is there at once.
    pub fn rising(source: Source, fade: Option<Fade>) -> Voice {
        let mut voice = Voice::default();
        let weights = Weights::default();
        voice.push(source, fade.map_or(weights, |fade| weights.with(BlendWeight::New(fade))));
        voice
    }

    pub fn is_empty(&self) -> bool {
        self.sounds().next().is_none()
    }

    /// Whether this is only direct reading that comes in during `fade`.
    pub fn is_rising_direct(&self, fade: Fade) -> bool {
        let mut sounds = self.sounds();
        let right = sounds.next().is_some_and(|sound| {
            let mut weights = sound.weights.0.iter().flatten();
            matches!(sound.source, Source::Direct { .. })
                && weights.next() == Some(&BlendWeight::New(fade))
                && weights.next().is_none()
        });
        right && sounds.next().is_none()
    }

    /// Direct reading on lap `behind`, or on both laps of a jump that goes on.
    pub fn direct(behind: i64, jump: Option<(Fade, i64)>) -> Voice {
        Voice::of_laps(|behind| Source::Direct { behind }, behind, jump)
    }

    /// The same for the sound of a hand that falls.
    pub fn of_hand(behind: i64, jump: Option<(Fade, i64)>) -> Voice {
        Voice::of_laps(|behind| Source::Hand { behind }, behind, jump)
    }

    fn of_laps(source: impl Fn(i64) -> Source, behind: i64, jump: Option<(Fade, i64)>) -> Voice {
        let Some((jump, new_behind)) = jump else {
            return Voice::only(source(behind));
        };
        let mut voice = Voice::default();
        voice.push(source(behind), Weights::default().with(BlendWeight::Old(jump)));
        voice.push(source(new_behind), Weights::default().with(BlendWeight::New(jump)));
        voice
    }

    /// Whether this sounds exactly like `Voice::direct`. An old lap can have left early, or a switch of key lock can still
    /// go on, and then it doesn't.
    pub fn is_same_as_direct(&self, behind: i64, jump: Option<(Fade, i64)>) -> bool {
        let is = |sound: &Sound, lap: i64, weight: Option<BlendWeight>| {
            let mut weights = sound.weights.0.iter().flatten();
            matches!(sound.source, Source::Direct { behind } if behind == lap)
                && weights.next().copied() == weight
                && weights.next().is_none()
        };
        let mut sounds = self.sounds();
        let right = match (jump, sounds.next(), sounds.next()) {
            (None, Some(one), None) => is(one, behind, None),
            (Some((jump, new_behind)), Some(a), Some(b)) => [(a, b), (b, a)].into_iter().any(|(old, new)| {
                is(old, behind, Some(BlendWeight::Old(jump))) && is(new, new_behind, Some(BlendWeight::New(jump)))
            }),
            _ => false,
        };
        right && sounds.next().is_none()
    }

    fn push(&mut self, source: Source, weights: Weights) {
        if let Some(free) = self.sounds.iter_mut().find(|s| s.is_none()) {
            *free = Some(Sound { source, weights });
        }
        self.find_next_change();
    }

    fn find_next_change(&mut self) {
        self.next_change = self.sounds().flat_map(|s| s.weights.0).flatten().map(BlendWeight::end_frame).min();
    }

    pub fn sounds(&self) -> impl Iterator<Item = &Sound> + Clone {
        self.sounds.iter().flatten()
    }

    /// The sounds that no blend ends.
    fn staying(&self) -> impl Iterator<Item = &Sound> {
        self.sounds().filter(|s| s.end_frame().is_none())
    }

    /// The grain machines in these sounds.
    pub fn slots(&self) -> impl Iterator<Item = usize> {
        self.sounds().filter_map(|s| if let Source::Machine { slot } = s.source { Some(slot) } else { None })
    }

    /// The grain machine that stays. One that is on its way out doesn't count.
    pub fn main_slot(&self) -> Option<usize> {
        self.staying().find_map(|s| if let Source::Machine { slot } = s.source { Some(slot) } else { None })
    }

    /// The track on lap `behind`, when that is a sound that stays.
    fn staying_on(&self, behind: i64) -> Option<Source> {
        self.staying().map(|s| s.source).find(|source| match source {
            Source::Direct { behind: lap } | Source::Natural { behind: lap, .. } => *lap == behind,
            Source::Hand { .. } | Source::Machine { .. } => false,
        })
    }

    /// Whether direct reading is all that stays.
    pub fn is_direct(&self) -> bool {
        self.staying().all(|s| matches!(s.source, Source::Direct { .. }))
    }

    /// The first output frame at which one of the blends ends.
    pub fn next_change(&self) -> Option<u64> {
        self.next_change
    }

    /// Drops what the blends have ended by `now`, and the blends themselves. Gives the machines that are free then.
    pub fn tidy(&mut self, now: u64) -> [Option<usize>; 2] {
        let mut free = [None; 2];
        if self.next_change.is_none_or(|end| end > now) {
            return free;
        }
        for place in &mut self.sounds {
            let Some(sound) = place else {
                continue;
            };
            if sound.end_frame().is_some_and(|end| end <= now) {
                if let Source::Machine { slot } = sound.source
                    && let Some(empty) = free.iter_mut().find(|f| f.is_none())
                {
                    *empty = Some(slot);
                }
                *place = None;
                continue;
            }
            for weight in &mut sound.weights.0 {
                if weight.is_some_and(|w| w.end_frame() <= now) {
                    *weight = None;
                }
            }
        }
        self.find_next_change();
        free
    }

    /// Everything that plays falls, and `source` rises.
    pub fn cross_to(&mut self, fade: Fade, source: Source) {
        self.fall(fade);
        self.push(source, Weights::default().with(BlendWeight::New(fade)));
    }

    /// Everything that plays falls, and direct reading rises. With a jump that goes on, that is both of its laps.
    pub fn cross_to_direct(&mut self, fade: Fade, behind: i64, jump: Option<(Fade, i64)>) {
        self.fall(fade);
        let rising = Weights::default().with(BlendWeight::New(fade));
        let Some((jump, new_behind)) = jump else {
            self.push(Source::Direct { behind }, rising);
            return;
        };
        self.push(Source::Direct { behind }, rising.with(BlendWeight::Old(jump)));
        self.push(Source::Direct { behind: new_behind }, rising.with(BlendWeight::New(jump)));
    }

    fn fall(&mut self, fade: Fade) {
        for sound in self.sounds.iter_mut().flatten() {
            sound.weights = sound.weights.with(BlendWeight::Old(fade));
        }
        self.find_next_change();
    }

    /// Each sound that reads the track goes over to lap `behind`. A new natural sound reads along `line`. A machine stays:
    /// it has the jump in its material.
    pub fn jump(&mut self, fade: Fade, behind: i64, line: Line) {
        let before = self.sounds;
        for (i, sound) in before.into_iter().enumerate() {
            match sound.map(|s| s.source) {
                Some(Source::Direct { .. }) => self.replace(i, fade, Source::Direct { behind }),
                Some(Source::Natural { .. }) => self.replace(i, fade, Source::Natural { line, behind }),
                Some(Source::Hand { .. } | Source::Machine { .. }) | None => {}
            }
        }
    }

    /// The line of the natural sound that stays on lap `behind`.
    pub fn natural_line(&self, behind: i64) -> Option<Line> {
        self.staying_on(behind)
            .and_then(|source| if let Source::Natural { line, .. } = source { Some(line) } else { None })
    }

    /// The natural sounds of lap `behind` go over to `line`. All other sounds keep their volumes.
    pub fn change_line(&mut self, fade: Fade, behind: i64, line: Line) {
        let before = self.sounds;
        for (i, sound) in before.into_iter().enumerate() {
            if sound.is_some_and(|s| {
                s.end_frame().is_none() && matches!(s.source, Source::Natural { behind: lap, .. } if lap == behind)
            }) {
                self.replace(i, fade, Source::Natural { line, behind });
            }
        }
    }

    /// Sound `i` goes over to `source`, which gets the volume that it had.
    fn replace(&mut self, i: usize, fade: Fade, source: Source) {
        if let Some(Some(sound)) = self.sounds.get_mut(i) {
            let weights = sound.weights;
            sound.weights = weights.with(BlendWeight::Old(fade));
            self.push(source, weights.with(BlendWeight::New(fade)));
        }
    }

    /// An Exit goes back to lap `behind` during the blend `first`, which left it (rule 29): the second blend multiplies
    /// the first one. Gives `false`, and changes nothing, when that would leave another lap: a machine can have the jump
    /// in its material, and an old lap that runs out of decoded file is gone early.
    pub fn turn_back(&mut self, first: Fade, back: (u64, usize), behind: i64) -> bool {
        let second = Fade { back: Some(back), ..first };
        let mut turned = *self;
        for weight in turned.sounds.iter_mut().flatten().flat_map(|s| &mut s.weights.0).flatten() {
            match weight {
                BlendWeight::New(fade) | BlendWeight::Old(fade) if *fade == first => *fade = second,
                _ => {}
            }
        }
        let comes_back = |s: &Sound| match s.source {
            Source::Direct { behind: lap } | Source::Natural { behind: lap, .. } => lap == behind,
            Source::Hand { .. } => false,
            Source::Machine { .. } => {
                s.weights.0.iter().flatten().any(|w| matches!(w, BlendWeight::Old(fade) if *fade == second))
            }
        };
        let right = turned.staying().next().is_some() && turned.staying().all(comes_back);
        if right {
            turned.find_next_change();
            *self = turned;
        }
        right
    }

    /// A track that never left 0% is the same read directly and at normal speed. This names it the other way.
    pub fn rename(&mut self, name: impl Fn(i64) -> Source) {
        for sound in self.sounds.iter_mut().flatten() {
            if let Source::Direct { behind } | Source::Natural { behind, .. } = sound.source {
                sound.source = name(behind);
            }
        }
    }

    /// Takes out the sounds that a blend ends.
    pub fn take_ending(&mut self) -> Voice {
        let mut ending = Voice::default();
        for (place, other) in self.sounds.iter_mut().zip(&mut ending.sounds) {
            if place.is_some_and(|s| s.end_frame().is_some()) {
                *other = place.take();
            }
        }
        self.find_next_change();
        ending.find_next_change();
        ending
    }

    /// The sound at place `i`.
    pub fn get(&self, i: usize) -> Option<Sound> {
        self.sounds.get(i).copied().flatten()
    }

    /// Sound `i` is about to read past the decoded part, and leaves before. What takes its place is the lap `behind` that
    /// already plays, or else a natural sound along `line`.
    pub fn leave_early(&mut self, i: usize, fade: Fade, behind: i64, line: Line) {
        let staying = if self.get(i).is_some_and(|s| s.end_frame().is_none()) { None } else { self.staying_on(behind) };
        self.replace(i, fade, staying.unwrap_or(Source::Natural { line, behind }));
    }
}

/// What the deck needs to turn a [`Voice`] into sound.
pub(crate) struct Reader<'a> {
    pub rate: u32,
    pub start_frames: u64,
    pub sinc: &'a SincTable,
    pub read_scratch: &'a mut SincScratch,
    pub blend_scratch: &'a mut [Frame],
    pub pool: Option<&'a mut StretchPool>,
}

impl Reader<'_> {
    /// Makes all sounds of `voice` from output frame `frame0` on, added up, without the volume of a start or a stop.
    /// `line` is the line of the deck.
    pub fn read(&mut self, track: &Track, voice: &Voice, line: &Line, frame0: u64, dst: &mut [Frame]) {
        let mut sounds = voice.sounds();
        let Some(first) = sounds.next() else {
            dst.fill(SILENCE);
            return;
        };
        if voice.next_change().is_none() {
            self.read_source(track, first.source, line, frame0, dst);
            return;
        }
        let mut buf = [SILENCE; BLEND_CHUNK];
        for (i, out) in dst.chunks_mut(BLEND_CHUNK).enumerate() {
            let from = frame0.saturating_add((i * BLEND_CHUNK) as u64);
            self.read_source(track, first.source, line, from, out);
            for (n, sample) in out.iter_mut().enumerate() {
                let gain = first.weights.gain_at(from.saturating_add(n as u64));
                *sample = sample.map(|side| side * gain);
            }
            for sound in sounds.clone() {
                let Some(one) = buf.get_mut(..out.len()) else {
                    continue;
                };
                self.read_source(track, sound.source, line, from, one);
                for (n, (sum, sample)) in out.iter_mut().zip(one).enumerate() {
                    let gain = sound.weights.gain_at(from.saturating_add(n as u64));
                    sum[0] += sample[0] * gain;
                    sum[1] += sample[1] * gain;
                }
            }
        }
    }

    fn read_source(&mut self, track: &Track, source: Source, deck: &Line, frame0: u64, dst: &mut [Frame]) {
        let (line, behind) = match source {
            Source::Direct { behind } => (deck, behind),
            Source::Hand { behind } => {
                self.sinc.read_fall(track, deck, behind, frame0, self.start_frames, self.rate, dst, self.read_scratch);
                return;
            }
            Source::Natural { ref line, behind } => (line, behind),
            Source::Machine { slot } => {
                match self.pool.as_mut().and_then(|pool| pool.slots.get_mut(slot)) {
                    Some(machine) => machine.render_frames(
                        frame0,
                        track,
                        deck,
                        self.rate,
                        self.sinc,
                        self.read_scratch,
                        self.blend_scratch,
                        dst,
                    ),
                    None => dst.fill(SILENCE),
                }
                return;
            }
        };
        self.sinc.read_line(track, line, behind, frame0, self.start_frames, self.rate, dst, self.read_scratch);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NEW: i64 = 7;

    fn line() -> Line {
        Line::steady_one(0, 0.0)
    }

    fn total(voice: &Voice, frame: u64) -> f32 {
        voice.sounds().map(|s| s.weights.gain_at(frame)).sum()
    }

    fn natural(behind: i64) -> Source {
        Source::Natural { line: line(), behind }
    }

    /// Whatever takes over, and at whatever moment of another blend: all volumes together are 1.
    #[test]
    fn the_volumes_always_add_up_to_one() {
        for key_lock_at in (0..100).step_by(7) {
            for back_at in (10..50).step_by(9) {
                let jump = Fade::new(10, 40);
                let mut voice = Voice::only(natural(0));
                for frame in 0..200 {
                    if frame == 10 {
                        voice.jump(jump, NEW, line());
                    }
                    if frame == key_lock_at {
                        voice.cross_to(Fade::new(frame, 25), Source::Machine { slot: 0 });
                    }
                    if frame == key_lock_at + 12 {
                        voice.cross_to_direct(Fade::new(frame, 25), 0, None);
                    }
                    if frame == back_at {
                        voice.turn_back(jump, (back_at, 40), 0);
                    }
                    voice.tidy(frame);
                    let ends = voice.sounds().flat_map(|s| s.weights.0).flatten().map(BlendWeight::end_frame);
                    assert_eq!(voice.next_change(), ends.min(), "{key_lock_at} {back_at} at {frame}");
                    assert!(voice.next_change().is_none_or(|end| end > frame));
                    let sum = total(&voice, frame);
                    assert!((sum - 1.0).abs() < 1e-5, "{key_lock_at} {back_at}: {sum} at {frame}");
                }
                assert_eq!(voice.sounds().count(), 1);
            }
        }
    }

    /// An Exit during the jump leaves only the lap that was heard. When a machine that has the jump in its material would
    /// stay too, nothing changes, and the deck has to blend anew.
    #[test]
    fn an_exit_turns_back_only_when_no_other_lap_stays() {
        let jump = Fade::new(0, 40);
        let mut voice = Voice::only(natural(0));
        voice.jump(jump, NEW, line());
        let mut with_machine = voice;
        with_machine.cross_to(Fade::new(5, 25), Source::Machine { slot: 1 });

        assert!(voice.turn_back(jump, (20, 40), 0));
        voice.tidy(60);
        let left: Vec<Source> = voice.sounds().map(|s| s.source).collect();
        assert!(matches!(left[..], [Source::Natural { behind: 0, .. }]), "{left:?}");

        assert!(!with_machine.turn_back(jump, (20, 40), 0));
        with_machine.tidy(60);
        assert_eq!(with_machine.main_slot(), Some(1));
    }
}
