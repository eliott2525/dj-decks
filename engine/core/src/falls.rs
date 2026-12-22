use crate::loops::{ActiveBlend, BLEND_CHUNK};
use crate::place::Line;
use crate::ring::RingQueue;
use crate::sinc::{SincScratch, SincTable};
use crate::{Frame, Loaded, SILENCE, blend_at};

/// Falls calculated block by block. More of them at once are calculated whole, into the ring.
const FALLS: usize = 8;

/// Optional blend weight multiplier when a sound stops mid-transition between key lock reading modes.
#[derive(Debug, Clone, Copy)]
pub(crate) enum BlendWeight {
    /// Multiplies by `blend_at(frame - start, len)[1]` (the rising side of a transition).
    FadeIn { start: u64, len: usize },
    /// Multiplies by `blend_at(frame - start, len)[0]` (the falling side of a transition).
    FadeOut { start: u64, len: usize },
}

impl BlendWeight {
    #[inline]
    pub fn gain_at(self, frame: u64) -> f32 {
        match self {
            BlendWeight::FadeIn { start, len } => {
                if len == 0 {
                    return 1.0;
                }
                let i = usize::try_from(frame.saturating_sub(start)).unwrap_or(usize::MAX);
                blend_at(i, len)[1]
            }
            BlendWeight::FadeOut { start, len } => {
                if len == 0 {
                    return 0.0;
                }
                let i = usize::try_from(frame.saturating_sub(start)).unwrap_or(usize::MAX);
                blend_at(i, len)[0]
            }
        }
    }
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

/// A sound that was stopped and still falls (rules 5, 29, 35 and 43). It is calculated block by block: a whole fall at
/// once would make the block of the press slow.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Fall {
    /// Trajectory frozen when the fall began; later tempo moves do not touch it (rule 43).
    pub line: Line,
    pub behind: u64,
    /// A loop or exit blend that had begun before the stop goes on during the fall (rule 35).
    pub blend: Option<ActiveBlend>,
    /// Extra blend curve when stopped mid-transition between key lock modes (keeps the stop click-free).
    pub weight: Option<BlendWeight>,
    /// The blend of a touch, on top of `weight`: this voice was coming or going under a hand (rule 70).
    pub fade: Option<BlendWeight>,
    /// `Loudness::FULL`, but after a stop under a hand the volume that it had there.
    pub gain: Loudness,
    /// It was under a hand, so it can be as fast as a hand, and its filter is chosen in the same way.
    pub hand: bool,
    /// When `Some((start_frame, len))`, the voice falls with `blend_at(frame - start_frame, len)[0]` instead of the
    /// 10 ms stop curve (rule 29 when a way back lands past the end of the track).
    pub blend_fall: Option<(u64, usize)>,
    pub rise_at: Option<u64>,
    pub underrun_fall: Option<u64>,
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
                    ctx.sinc.read_fall(
                        fall.hand,
                        &loaded.track,
                        &fall.line,
                        b.old_behind,
                        frame_chunk,
                        ctx.start_frames,
                        ctx.rate,
                        dst,
                        ctx.read_scratch,
                    );
                    ctx.sinc.read_fall(
                        fall.hand,
                        &loaded.track,
                        &fall.line,
                        b.new_behind,
                        frame_chunk,
                        ctx.start_frames,
                        ctx.rate,
                        new_buf,
                        ctx.read_scratch,
                    );
                    let idx0 = usize::try_from(frame_chunk.saturating_sub(b.start_frame)).unwrap_or(usize::MAX);
                    for (i, (old, new)) in dst.iter_mut().zip(new_buf.iter()).enumerate() {
                        let [g_old, g_new] = blend_at(idx0.saturating_add(i), b.len);
                        old[0] = old[0] * g_old + new[0] * g_new;
                        old[1] = old[1] * g_old + new[1] * g_new;
                    }
                }
                done += chunk;
            }
            if blend_rem < n
                && let Some(tail) = buf.get_mut(blend_rem..n)
            {
                ctx.sinc.read_fall(
                    fall.hand,
                    &loaded.track,
                    &fall.line,
                    b.new_behind,
                    ctx.frame.saturating_add(blend_rem as u64),
                    ctx.start_frames,
                    ctx.rate,
                    tail,
                    ctx.read_scratch,
                );
            }
        } else {
            ctx.sinc.read_fall(
                fall.hand,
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
            let mut gain = fall.gain.at(ctx.frame.saturating_add(i as u64));
            if let Some(rise_at) = fall.rise_at {
                gain *= at(ctx.rise_start, rise_at, i);
            }
            if let Some(stop_at) = fall.stop_at {
                gain *= 1.0 - at(ctx.rise_stop, stop_at, i);
            }
            if let Some((bf_start, bf_len)) = fall.blend_fall {
                let f = ctx.frame.saturating_add(i as u64);
                if f >= bf_start {
                    let idx = usize::try_from(f - bf_start).unwrap_or(usize::MAX);
                    gain *= blend_at(idx, bf_len)[0];
                }
            }
            if let Some(fall_start) = fall.underrun_fall {
                gain *= 1.0 - at(ctx.rise_stop, fall_start, i);
            }
            for w in [fall.weight, fall.fade].into_iter().flatten() {
                gain *= w.gain_at(ctx.frame.saturating_add(i as u64));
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
