use crate::loops::{ActiveBlend, BLEND_CHUNK, Fade};
use crate::place::Line;
use crate::ring::RingQueue;
use crate::sinc::{SincScratch, SincTable};
use crate::{Frame, Loaded, SILENCE};

/// Falls calculated block by block. More of them at once are calculated whole, into the ring.
const FALLS: usize = 8;

/// One side of a blend, as a volume for a sound that falls.
#[derive(Debug, Clone, Copy)]
pub(crate) enum BlendWeight {
    /// The new sound of the blend.
    New(Fade),
    /// The old sound of the blend.
    Old(Fade),
}

impl BlendWeight {
    #[inline]
    fn gain_at(self, frame: u64) -> f32 {
        match self {
            BlendWeight::New(fade) => fade.weights_at(frame)[1],
            BlendWeight::Old(fade) => fade.weights_at(frame)[0],
        }
    }
}

/// The volumes that one sound has on top of its rise and its stop, all multiplied. There are at most four: two when key
/// lock goes from one way of reading to another during a jump, one when it is switched off meanwhile, and one when the
/// track ends in a blend.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Weights([Option<BlendWeight>; 4]);

impl Weights {
    pub fn with(mut self, weight: BlendWeight) -> Weights {
        if let Some(free) = self.0.iter_mut().find(|w| w.is_none()) {
            *free = Some(weight);
        }
        self
    }

    #[inline]
    pub fn gain_at(&self, frame: u64) -> f32 {
        self.0.iter().flatten().fold(1.0, |gain, w| gain * w.gain_at(frame))
    }
}

/// A sound that was stopped and still falls (rules 5, 29, 35 and 43). It is calculated block by block: a whole fall at
/// once would make the block of the press slow.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Fall {
    /// Trajectory frozen when the fall began; later tempo moves do not touch it (rule 43).
    pub line: Line,
    pub behind: u64,
    /// A loop or exit blend that had begun before the stop goes on during the fall (rule 35).
    pub blend: Option<ActiveBlend>,
    pub weights: Weights,
    pub rise_at: u64,
    pub underrun_fall: Option<u64>,
    /// Where the 10 ms of a stop began. `None` when the weights alone end the sound.
    pub stop_at: Option<u64>,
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
    pub rate: u32,
    pub start_frames: u64,
    pub rise_start: &'a [f32],
    pub rise_stop: &'a [f32],
    pub track: Option<&'a Loaded>,
    pub sinc: &'a SincTable,
    pub read_scratch: &'a mut SincScratch,
    pub blend_scratch: &'a mut [Frame],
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

    pub fn leaving_track(&self) -> Option<&Loaded> {
        self.leaving.as_ref()
    }

    /// Mixes pre-rendered frames (such as an early-finished stretched fall) into the fall ring at the current head.
    pub fn add_to_ring(&mut self, samples: &[Frame]) {
        self.ring.add_at_head(samples);
    }

    /// Drops all active falls (rule 26), returns any leaving track, and resizes buffers for a new sample rate.
    pub fn reset(&mut self, stop_frames: usize, returned: &mut RingQueue<Loaded>) {
        self.slots = [None; FALLS];
        self.give_back_leaving(false, returned);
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
    /// finishes the first one early. `keep_leaving` is true when a stretched fall still uses the new leaving track.
    pub fn send_away(
        &mut self,
        old: Loaded,
        keep_leaving: bool,
        ctx: &mut FallCtx<'_>,
        returned: &mut RingQueue<Loaded>,
    ) {
        for i in 0..FALLS {
            if let Some(fall) = self.slots.get(i).copied().flatten().filter(|fall| fall.leaving) {
                self.finish_early(fall, ctx);
                if let Some(slot) = self.slots.get_mut(i) {
                    *slot = None;
                }
            }
        }
        self.give_back_leaving(false, returned);
        for fall in self.slots.iter_mut().flatten() {
            fall.leaving = true;
        }
        self.leaving = Some(old);
        self.give_back_leaving(keep_leaving, returned);
    }

    /// Adds every fall to `out`, whose first frame is `ctx.frame`.
    pub fn add_to(
        &mut self,
        out: &mut [Frame],
        keep_leaving: bool,
        ctx: &mut FallCtx<'_>,
        returned: &mut RingQueue<Loaded>,
    ) {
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
            }
        }
        self.give_back_leaving(keep_leaving, returned);
    }

    /// Gives the leaving track back once none of its falls (direct or stretched) sounds.
    pub fn give_back_leaving(&mut self, keep_leaving: bool, returned: &mut RingQueue<Loaded>) {
        if !keep_leaving
            && !self.slots.iter().flatten().any(|fall| fall.leaving)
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
    }

    /// Makes the next `n` frames of a fall in `self.scratch`. `n` is never more than a whole fall.
    fn make_fall(&mut self, fall: Fall, n: usize, ctx: &mut FallCtx<'_>) {
        let track = if fall.leaving { self.leaving.as_ref() } else { ctx.track };
        let (Some(loaded), Some(buf)) = (track, self.scratch.get_mut(..n)) else {
            return;
        };
        if let Some(b) = fall.blend
            && ctx.frame < b.end_frame()
        {
            let blend_rem = usize::try_from(b.end_frame().saturating_sub(ctx.frame)).unwrap_or(usize::MAX).min(n);
            let mut done = 0usize;
            let max_chunk = ctx.blend_scratch.len().clamp(1, BLEND_CHUNK);
            // Bounded by `blend_rem <= n <= stop_frames`.
            while done < blend_rem {
                let chunk = (blend_rem - done).min(max_chunk);
                let frame_chunk = ctx.frame.saturating_add(done as u64);
                if let (Some(dst), Some(new_buf)) =
                    (buf.get_mut(done..done + chunk), ctx.blend_scratch.get_mut(..chunk))
                {
                    ctx.sinc.read_line(
                        &loaded.track,
                        &fall.line,
                        b.old_behind,
                        frame_chunk,
                        ctx.start_frames,
                        ctx.rate,
                        dst,
                        ctx.read_scratch,
                    );
                    ctx.sinc.read_line(
                        &loaded.track,
                        &fall.line,
                        b.new_behind,
                        frame_chunk,
                        ctx.start_frames,
                        ctx.rate,
                        new_buf,
                        ctx.read_scratch,
                    );
                    for (i, (old, new)) in dst.iter_mut().zip(new_buf.iter()).enumerate() {
                        let [g_old, g_new] = b.fade.weights_at(frame_chunk.saturating_add(i as u64));
                        old[0] = old[0] * g_old + new[0] * g_new;
                        old[1] = old[1] * g_old + new[1] * g_new;
                    }
                }
                done += chunk;
            }
            if blend_rem < n
                && let Some(tail) = buf.get_mut(blend_rem..n)
            {
                ctx.sinc.read_line(
                    &loaded.track,
                    &fall.line,
                    b.dest_behind(),
                    ctx.frame.saturating_add(blend_rem as u64),
                    ctx.start_frames,
                    ctx.rate,
                    tail,
                    ctx.read_scratch,
                );
            }
        } else {
            ctx.sinc.read_line(
                &loaded.track,
                &fall.line,
                fall.behind,
                ctx.frame,
                ctx.start_frames,
                ctx.rate,
                buf,
                ctx.read_scratch,
            );
        }

        let at = |curve: &[f32], since: u64, i: usize| {
            let from = usize::try_from(ctx.frame.saturating_sub(since)).unwrap_or(usize::MAX);
            curve.get(from.saturating_add(i)).copied().unwrap_or(1.0)
        };
        for (i, sample) in buf.iter_mut().enumerate() {
            let mut gain = at(ctx.rise_start, fall.rise_at, i);
            if let Some(stop_at) = fall.stop_at {
                gain *= 1.0 - at(ctx.rise_stop, stop_at, i);
            }
            gain *= fall.weights.gain_at(ctx.frame.saturating_add(i as u64));
            if let Some(fall_start) = fall.underrun_fall {
                gain *= 1.0 - at(ctx.rise_stop, fall_start, i);
            }
            sample[0] *= gain;
            sample[1] *= gain;
        }
    }
}
