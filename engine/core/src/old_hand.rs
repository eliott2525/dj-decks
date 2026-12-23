//! The sound of a hand that has left (rules 81 and 91 of `engine/SPEC.md`). The deck is somewhere else already, and this sound
//! falls along the path of its own hand. It is calculated block by block: a whole fall at once would make the block of the
//! release slow.

use crate::engine::TrackSnap;
use crate::falls::{FallCtx, FallRing};
use crate::loops::Fade;
use crate::path::Path;
use crate::scratch::{Aims, Edge, HAND_CHUNK, HandMode, Moved, OwnSpeed};
use crate::voice::Voice;
use crate::{SILENCE, Track};

/// A hand at the moment when it leaves.
#[derive(Debug, Clone, Copy)]
pub(crate) struct HandThatLeft {
    pub hm: HandMode,
    /// What still went away since the touch (rule 70).
    pub voice: Voice,
    /// The blend in which its sound falls.
    pub fade: Fade,
    /// What the decoder had ready.
    pub snap: TrackSnap,
}

#[derive(Debug, Clone, Copy)]
struct Falling {
    hand: HandThatLeft,
    /// The first output frame without it.
    end: u64,
    /// The deck stopped at this output frame. Everything that is in the ring by then stops with this sound.
    stopped: Option<u64>,
    /// It belongs to the track that is leaving.
    leaving: bool,
}

/// Room for one such sound.
#[derive(Debug)]
pub(crate) struct OldHand {
    path: Path,
    own: OwnSpeed,
    falling: Option<Falling>,
}

impl OldHand {
    /// All memory is reserved here.
    pub fn new(rate: u32, touch_frames: u64) -> OldHand {
        OldHand { path: Path::new(rate), own: OwnSpeed::new(touch_frames), falling: None }
    }

    pub fn begin(&mut self, path: &Path, own: &OwnSpeed, hand: HandThatLeft) {
        self.path.move_like(path);
        self.own.copy(own);
        self.falling = Some(Falling { hand, end: hand.fade.end_frame(), stopped: None, leaving: false });
    }

    pub fn sounds(&self) -> bool {
        self.falling.is_some()
    }

    pub fn is_leaving(&self) -> bool {
        self.falling.as_ref().is_some_and(|falling| falling.leaving)
    }

    pub fn leave(&mut self) {
        if let Some(falling) = &mut self.falling {
            falling.leaving = true;
        }
    }

    pub fn has_machine(&self) -> bool {
        self.falling.as_ref().is_some_and(|falling| falling.hand.voice.slots().next().is_some())
    }

    pub fn ends_by(&mut self, end: u64) {
        if let Some(falling) = &mut self.falling {
            falling.end = falling.end.min(end);
        }
    }

    /// The deck stops at `now`, and `len` output frames later all is silent.
    pub fn stop(&mut self, now: u64, len: u64) {
        if let Some(falling) = &mut self.falling {
            (falling.stopped, falling.end) = (Some(now), now.saturating_add(len));
        }
    }

    /// How many frames it still has from `frame` on.
    pub fn rest(&self, frame: u64) -> usize {
        let end = self.falling.as_ref().map_or(0, |falling| falling.end);
        usize::try_from(end.saturating_sub(frame)).unwrap_or(usize::MAX)
    }

    /// Adds the next `n` frames of it to `ring`.
    pub fn add_to(&mut self, ring: &mut FallRing, n: usize, track: &Track, ctx: &mut FallCtx<'_>) {
        let rest = self.rest(ctx.frame);
        let Some(falling) = &mut self.falling else {
            return;
        };
        let (n, end) = (n.min(rest), falling.hand.fade.end_frame());
        let sounding = usize::try_from(end.saturating_sub(ctx.frame)).unwrap_or(usize::MAX).min(n);
        let mut done = 0;
        // Each turn takes at least one frame.
        for _ in 0..sounding {
            if done >= sounding {
                break;
            }
            done += falling.hand.add_chunk(&mut self.path, &mut self.own, ring, done..sounding, track, ctx);
        }
        if let Some(at) = falling.stopped {
            let since = usize::try_from(ctx.frame.saturating_sub(at)).unwrap_or(usize::MAX);
            ring.stop(0..n, since, ctx.rise_stop);
        }
        if n == rest {
            ctx.release(&falling.hand.voice);
            self.falling = None;
        }
    }
}

impl HandThatLeft {
    /// Adds the first frames of `which`, counted from `ctx.frame`, and gives how many. No blend ends inside of them.
    fn add_chunk(
        &mut self,
        path: &mut Path,
        own: &mut OwnSpeed,
        ring: &mut FallRing,
        which: std::ops::Range<usize>,
        track: &Track,
        ctx: &mut FallCtx<'_>,
    ) -> usize {
        let (from, file_rate, card_rate) =
            (ctx.frame.saturating_add(which.start as u64), track.rate(), ctx.reader.rate);
        let hm = &mut self.hm;
        hm.head.finish_blend_if_done(from);
        if hm.fade_out.is_some_and(|fade_out| from >= fade_out.fade.end_frame()) {
            hm.fade_out = None;
            ctx.release(&std::mem::take(&mut self.voice));
        }
        let ends = [hm.head.blend.map(|b| b.end_frame()), hm.fade_out.map(|fade_out| fade_out.fade.end_frame())];
        let left =
            ends.into_iter().flatten().map(|end| usize::try_from(end.saturating_sub(from)).unwrap_or(usize::MAX));
        let count = left.fold(which.len().min(HAND_CHUNK), usize::min).max(1);

        let edge = Edge::new(file_rate, card_rate);
        let mut aims = Aims::NOWHERE;
        for i in 0..count {
            let frame = from.saturating_add(i as u64);
            // The deck's own speed stays at 0, as under the hand.
            hm.settle(own, frame, None, 0, file_rate, card_rate);
            let moved = Moved::by(path.next_alone(), own, frame);
            let raw = hm.raw_place_exact(frame, moved, file_rate, card_rate);
            hm.aim(&mut aims, i, frame, (raw, moved), (self.snap, edge), ctx.rise_start);
        }
        let mut buf = [SILENCE; HAND_CHUNK];
        if let Some(made) = buf.get_mut(..count) {
            let before = hm.fade_out.map(|fade_out| (fade_out, &self.voice));
            aims.read(&mut ctx.reader, track, hm.head.blend, before, from, made);
            for (i, sample) in made.iter_mut().enumerate() {
                let gain = self.fade.weights_at(from.saturating_add(i as u64))[0];
                *sample = sample.map(|side| side * gain);
            }
            ring.add(which.start, made);
        }
        count
    }
}
