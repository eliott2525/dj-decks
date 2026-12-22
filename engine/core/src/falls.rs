use crate::place::Line;
use crate::ring::RingQueue;
use crate::voice::{BlendWeight, Reader, Voice};
use crate::{Frame, Loaded, SILENCE};

/// Falls calculated block by block. More of them at once are calculated whole, into the ring.
const FALLS: usize = 8;

/// The volume that all sounds of a fall share.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Curve {
    /// Each sound is in a blend that ends it.
    Blends,
    /// The 10 ms of a stop that began at this output frame.
    Stop(u64),
    /// The sounds go as in one more blend.
    Blend(BlendWeight),
}

/// The volume of a sound that falls, besides its rises and falls. Under a hand it was changing at the moment of the stop.
/// It goes on from there, and the change itself goes to 0, so that the volume has no corner (rules 5, 61 and 68).
#[derive(Debug, Clone, Copy)]
pub(crate) struct Loudness {
    since: u64,
    from: f64,
    /// How much it changed from one output frame to the next.
    change: f64,
    /// Over how many output frames that goes to 0.
    over: f64,
}

impl Loudness {
    pub const FULL: Loudness = Loudness { since: 0, from: 1.0, change: 0.0, over: 0.0 };

    /// `over` gets shorter where the volume would pass 0 or 1: it comes to rest there.
    pub fn new(since: u64, from: f64, change: f64, over: f64) -> Loudness {
        let room = if change < 0.0 { from } else { 1.0 - from };
        let over = if change == 0.0 { 0.0 } else { over.min(2.0 * room / change.abs()).max(0.0) };
        Loudness { since, from, change, over }
    }

    pub fn is_silent(&self) -> bool {
        self.from == 0.0 && self.over == 0.0
    }

    #[inline]
    pub fn at(&self, frame: u64) -> f32 {
        if self.over == 0.0 {
            return self.from as f32;
        }
        let x = (frame.saturating_sub(self.since) as f64 / self.over).min(1.0);
        // The change is multiplied by `1 - 3 x² + 2 x³`, and this is its sum.
        let gone = x * (1.0 + x * x * (0.5 * x - 1.0));
        (self.from + self.change * self.over * gone).clamp(0.0, 1.0) as f32
    }
}

/// Sounds that were stopped and still fall (rules 5, 29, 35, 43 and 54). A blend between them goes on. They are
/// calculated block by block: a whole fall at once would make the block of the press slow.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Fall {
    pub voice: Voice,
    /// The line of the deck when the fall began; later tempo moves do not touch it (rule 43).
    pub line: Line,
    /// The blend of a touch, on top of the others: these sounds were coming or going under a hand (rule 70).
    pub fade: Option<BlendWeight>,
    /// `Loudness::FULL`, but after a stop under a hand the volume that it had there (rule 61).
    pub gain: Loudness,
    /// `None`: no start was rising.
    pub rise_at: Option<u64>,
    pub underrun_fall: Option<u64>,
    pub curve: Curve,
    /// The first output frame without sound.
    pub end: u64,
    /// It belongs to the track that is leaving, and not to the one on the deck.
    pub leaving: bool,
}

/// Ring buffer holding future frames of overlapping falls (rule 6).
struct FallRing {
    frames: Box<[Frame]>,
    head: usize,
    active: usize,
}

impl std::fmt::Debug for FallRing {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FallRing").field("len", &self.frames.len()).field("active", &self.active).finish()
    }
}

impl FallRing {
    fn new(len: usize) -> FallRing {
        let size = len.max(1);
        FallRing { frames: vec![SILENCE; size].into_boxed_slice(), head: 0, active: 0 }
    }

    /// Adds `samples`, whose first one sounds `ahead` output frames after the next one.
    fn add(&mut self, ahead: usize, samples: &[Frame]) {
        let cap = self.frames.len();
        if ahead >= cap || samples.is_empty() {
            return;
        }
        let count = samples.len().min(cap - ahead);
        let head = (self.head + ahead) % cap;
        let first_part = count.min(cap - head);
        if let (Some(dst), Some(src)) = (self.frames.get_mut(head..head + first_part), samples.get(..first_part)) {
            for (d, &[sl, sr]) in dst.iter_mut().zip(src) {
                d[0] += sl;
                d[1] += sr;
            }
        }
        let second_part = count - first_part;
        if second_part > 0
            && let (Some(dst), Some(src)) = (self.frames.get_mut(..second_part), samples.get(first_part..count))
        {
            for (d, &[sl, sr]) in dst.iter_mut().zip(src) {
                d[0] += sl;
                d[1] += sr;
            }
        }
        self.active = self.active.max(ahead + count);
    }

    /// Everything in here falls along `gone` from the next output frame on.
    fn stop(&mut self, gone: &[f32]) {
        let cap = self.frames.len();
        for i in 0..self.active {
            if let Some(frame) = self.frames.get_mut((self.head + i) % cap) {
                let gain = gone.get(i).map_or(0.0, |part| 1.0 - part);
                *frame = frame.map(|side| side * gain);
            }
        }
    }

    /// Adds active fall frames onto `out` and zeroes the consumed ring entries.
    fn mix_into(&mut self, out: &mut [Frame]) {
        if self.active == 0 || out.is_empty() {
            return;
        }
        let cap = self.frames.len();
        let take = out.len().min(self.active);
        let first_part = take.min(cap - self.head);
        if let (Some(dst), Some(src)) =
            (out.get_mut(..first_part), self.frames.get_mut(self.head..self.head + first_part))
        {
            for (d, s) in dst.iter_mut().zip(src.iter_mut()) {
                d[0] += s[0];
                d[1] += s[1];
                *s = SILENCE;
            }
        }
        let second_part = take - first_part;
        if second_part > 0
            && let (Some(dst), Some(src)) = (out.get_mut(first_part..take), self.frames.get_mut(..second_part))
        {
            for (d, s) in dst.iter_mut().zip(src.iter_mut()) {
                d[0] += s[0];
                d[1] += s[1];
                *s = SILENCE;
            }
        }
        self.head = (self.head + take) % cap;
        self.active -= take;
    }
}

/// Shared read context needed to render falls.
pub(crate) struct FallCtx<'a> {
    pub frame: u64,
    pub rise_start: &'a [f32],
    pub rise_stop: &'a [f32],
    pub track: Option<&'a Loaded>,
    pub reader: Reader<'a>,
}

impl FallCtx<'_> {
    fn release(&mut self, voice: &Voice) {
        if let Some(pool) = &mut self.reader.pool {
            voice.slots().for_each(|slot| pool.release(slot));
        }
    }
}

/// Holds active stopped sounds (rules 5 and 6) and any track waiting for its last fall to end (rule 23).
#[derive(Debug)]
pub(crate) struct Falls {
    slots: [Option<Fall>; FALLS],
    /// The track that was on the deck before, as long as one of its falls still sounds.
    leaving: Option<Loaded>,
    /// Falls that were calculated whole: they found no place in `slots`, or a second load came during the fall.
    ring: FallRing,
    scratch: Box<[Frame]>,
}

impl Falls {
    pub fn new(stop_frames: usize) -> Falls {
        Falls {
            slots: [None; FALLS],
            leaving: None,
            ring: FallRing::new(stop_frames),
            scratch: vec![SILENCE; stop_frames.max(1)].into_boxed_slice(),
        }
    }

    pub fn has_leaving(&self) -> bool {
        self.leaving.is_some()
    }

    /// Drops all active falls (rule 26), returns any leaving track, and resizes buffers for a new sample rate.
    pub fn reset(&mut self, stop_frames: usize, returned: &mut RingQueue<Loaded>) {
        self.slots = [None; FALLS];
        self.give_back_leaving(returned);
        // Free old buffers before allocating new ones so peak memory does not hold both at once.
        self.ring = FallRing { frames: Box::new([]), head: 0, active: 0 };
        self.scratch = Box::new([]);
        self.ring = FallRing::new(stop_frames);
        self.scratch = vec![SILENCE; stop_frames.max(1)].into_boxed_slice();
    }

    /// Schedules a new fall, calculating it whole into the ring if all block-by-block slots are full.
    pub fn push(&mut self, fall: Fall, ctx: &mut FallCtx<'_>) {
        match self.slots.iter_mut().find(|slot| slot.is_none()) {
            Some(slot) => *slot = Some(fall),
            None => self.finish_early(fall, ctx),
        }
    }

    /// Adds a sound that was calculated in advance. Its first frame sounds `ahead` output frames after the next one.
    pub fn add_made(&mut self, ahead: usize, made: &[Frame]) {
        self.ring.add(ahead, made);
    }

    /// What was calculated in advance stops too, along the curve `rise_stop` (rule 5).
    pub fn stop_made(&mut self, rise_stop: &[f32]) {
        self.ring.stop(rise_stop);
    }

    /// The track on the deck makes place for another. It is kept as long as one of its falls sounds: a whole fall at
    /// once would make the block of the load slow. Only one track can leave at a time, so a second load within 10 ms
    /// finishes the first one early.
    pub fn send_away(&mut self, old: Loaded, ctx: &mut FallCtx<'_>, returned: &mut RingQueue<Loaded>) {
        self.finish_those(ctx, |fall| fall.leaving);
        self.give_back_leaving(returned);
        for fall in self.slots.iter_mut().flatten() {
            fall.leaving = true;
        }
        self.leaving = Some(old);
        self.give_back_leaving(returned);
    }

    /// Finishes the falls that hold a grain machine early, so that it is free for another sound. Only a way back at the
    /// end of the track can fall for longer than a machine takes to get ready.
    pub fn free_machines(&mut self, ctx: &mut FallCtx<'_>) {
        self.finish_those(ctx, |fall| fall.voice.slots().next().is_some());
    }

    fn finish_those(&mut self, ctx: &mut FallCtx<'_>, which: impl Fn(&Fall) -> bool) {
        for i in 0..FALLS {
            if let Some(fall) = self.slots.get_mut(i).and_then(|slot| slot.take_if(|fall| which(fall))) {
                self.finish_early(fall, ctx);
            }
        }
    }

    /// Adds every fall to `out`, whose first frame is `ctx.frame`.
    pub fn add_to(&mut self, out: &mut [Frame], ctx: &mut FallCtx<'_>, returned: &mut RingQueue<Loaded>) {
        self.ring.mix_into(out);
        for i in 0..FALLS {
            let Some(fall) = self.slots.get(i).copied().flatten() else {
                continue;
            };
            let rest = usize::try_from(fall.end.saturating_sub(ctx.frame)).unwrap_or(usize::MAX);
            let n = rest.min(out.len()).min(self.scratch.len());
            self.make_fall(fall, n, ctx);
            if let Some(made) = self.scratch.get(..n) {
                for (sum, one) in out.iter_mut().zip(made) {
                    sum[0] += one[0];
                    sum[1] += one[1];
                }
            }
            if n == rest
                && let Some(slot) = self.slots.get_mut(i)
            {
                *slot = None;
                ctx.release(&fall.voice);
            }
        }
        self.give_back_leaving(returned);
    }

    /// Gives the leaving track back once none of its falls sounds.
    fn give_back_leaving(&mut self, returned: &mut RingQueue<Loaded>) {
        if !self.slots.iter().flatten().any(|fall| fall.leaving)
            && let Some(old) = self.leaving.take()
        {
            // Rule 23 guaranteed a free slot when the Load was accepted.
            let _ = returned.push(old);
        }
    }

    /// Calculates the whole rest of a fall now, into the ring.
    fn finish_early(&mut self, fall: Fall, ctx: &mut FallCtx<'_>) {
        let rest = usize::try_from(fall.end.saturating_sub(ctx.frame)).unwrap_or(usize::MAX).min(self.scratch.len());
        self.make_fall(fall, rest, ctx);
        if let Some(made) = self.scratch.get(..rest) {
            self.ring.add(0, made);
        }
        ctx.release(&fall.voice);
    }

    /// Makes the next `n` frames of a fall in `self.scratch`. `n` is never more than a whole fall.
    fn make_fall(&mut self, fall: Fall, n: usize, ctx: &mut FallCtx<'_>) {
        let track = if fall.leaving { self.leaving.as_ref() } else { ctx.track };
        let (Some(loaded), Some(buf)) = (track, self.scratch.get_mut(..n)) else {
            return;
        };
        ctx.reader.read(&loaded.track, &fall.voice, &fall.line, ctx.frame, buf);

        let at = |curve: &[f32], since: u64, i: usize| {
            let from = usize::try_from(ctx.frame.saturating_sub(since)).unwrap_or(usize::MAX);
            curve.get(from.saturating_add(i)).copied().unwrap_or(1.0)
        };
        for (i, sample) in buf.iter_mut().enumerate() {
            let frame = ctx.frame.saturating_add(i as u64);
            let mut gain = fall.gain.at(frame);
            if let Some(rise_at) = fall.rise_at {
                gain *= at(ctx.rise_start, rise_at, i);
            }
            match fall.curve {
                Curve::Blends => {}
                Curve::Stop(stop_at) => gain *= 1.0 - at(ctx.rise_stop, stop_at, i),
                Curve::Blend(weight) => gain *= weight.gain_at(frame),
            }
            if let Some(fade) = fall.fade {
                gain *= fade.gain_at(frame);
            }
            if let Some(fall_start) = fall.underrun_fall {
                gain *= 1.0 - at(ctx.rise_stop, fall_start, i);
            }
            sample[0] *= gain;
            sample[1] *= gain;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_volume_that_changes_goes_on_and_comes_to_rest() {
        assert_eq!(Loudness::FULL.at(123), 1.0);
        for (from, change, end) in
            [(0.5, 0.0, 0.5), (0.5, -0.01, 0.0), (0.5, 0.01, 1.0), (0.5, 0.001, 0.74), (0.0, -0.01, 0.0)]
        {
            let loud = Loudness::new(100, from, change, 480.0);
            let all: Vec<f64> = (100..700).map(|n| f64::from(loud.at(n))).collect();
            assert!((all[0] - from).abs() < 1e-6 && (all[599] - end).abs() < 1e-6, "{loud:?} ends at {}", all[599]);
            if from > 0.0 {
                assert!((all[1] - all[0] - change).abs() < 1e-5, "{loud:?}");
            }
            // No corner: the change itself changes slowly.
            let corner = all.windows(3).map(|w| (w[0] - 2.0 * w[1] + w[2]).abs()).fold(0.0, f64::max);
            assert!(corner < 3e-4, "{loud:?} {corner}");
        }
    }
}
