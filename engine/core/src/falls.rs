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

/// Sounds that were stopped and still fall (rules 5, 29, 35, 43 and 54). A blend between them goes on. They are
/// calculated block by block: a whole fall at once would make the block of the press slow.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Fall {
    pub voice: Voice,
    /// The line of the deck when the fall began; later tempo moves do not touch it (rule 43).
    pub line: Line,
    pub rise_at: u64,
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

    /// Adds `samples[0..]` starting at the current head.
    fn add_at_head(&mut self, samples: &[Frame]) {
        let cap = self.frames.len();
        if cap == 0 || samples.is_empty() {
            return;
        }
        let count = samples.len().min(cap);
        let first_part = count.min(cap - self.head);
        if let (Some(dst), Some(src)) =
            (self.frames.get_mut(self.head..self.head + first_part), samples.get(..first_part))
        {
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
        if count > self.active {
            self.active = count;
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
            self.ring.add_at_head(made);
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
            let mut gain = at(ctx.rise_start, fall.rise_at, i);
            match fall.curve {
                Curve::Blends => {}
                Curve::Stop(stop_at) => gain *= 1.0 - at(ctx.rise_stop, stop_at, i),
                Curve::Blend(weight) => gain *= weight.gain_at(ctx.frame.saturating_add(i as u64)),
            }
            if let Some(fall_start) = fall.underrun_fall {
                gain *= 1.0 - at(ctx.rise_stop, fall_start, i);
            }
            sample[0] *= gain;
            sample[1] *= gain;
        }
    }
}
