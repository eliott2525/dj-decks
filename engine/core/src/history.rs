/// What was heard at one past output frame: track position and which lap of which loop it belonged to.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct HeardFrame {
    pub pos: f64,
    /// Loop playback session id (`0` when no loop is on or while paused).
    pub loop_id: u32,
    /// Lap number within `loop_id`.
    pub lap: u32,
}

/// Ring buffer recording what was heard at each past output frame (up to `HEARD_MAX`).
pub(crate) struct HistoryRing {
    slots: Box<[HeardFrame]>,
}

impl std::fmt::Debug for HistoryRing {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HistoryRing").field("len", &self.slots.len()).finish()
    }
}

impl HistoryRing {
    pub fn new(max_heard_frames: u64) -> HistoryRing {
        let len = usize::try_from(max_heard_frames.saturating_add(1)).unwrap_or(1).max(1);
        HistoryRing { slots: vec![HeardFrame::default(); len].into_boxed_slice() }
    }

    /// Reallocates for a new sample rate, freeing the old buffer first so peak memory does not hold both at once.
    pub fn reset(&mut self, max_heard_frames: u64) {
        self.slots = Box::new([]);
        let len = usize::try_from(max_heard_frames.saturating_add(1)).unwrap_or(1).max(1);
        self.slots = vec![HeardFrame::default(); len].into_boxed_slice();
    }

    pub fn set(&mut self, frame: u64, entry: HeardFrame) {
        let len = self.slots.len() as u64;
        if len == 0 {
            return;
        }
        let idx = (frame % len) as usize;
        if let Some(slot) = self.slots.get_mut(idx) {
            *slot = entry;
        }
    }

    pub fn get(&self, frame: u64) -> HeardFrame {
        let len = self.slots.len() as u64;
        if len == 0 {
            return HeardFrame::default();
        }
        let idx = (frame % len) as usize;
        self.slots.get(idx).copied().unwrap_or_default()
    }

    pub fn fill_const(&mut self, from_frame: u64, count: usize, pos: f64) {
        let entry = HeardFrame { pos, loop_id: 0, lap: 0 };
        let cap = self.slots.len();
        if cap == 0 || count == 0 {
            return;
        }
        if count >= cap {
            self.slots.fill(entry);
            return;
        }
        let start = (from_frame % cap as u64) as usize;
        let first = count.min(cap - start);
        if let Some(s) = self.slots.get_mut(start..start + first) {
            s.fill(entry);
        }
        let second = count - first;
        if second > 0
            && let Some(s) = self.slots.get_mut(..second)
        {
            s.fill(entry);
        }
    }
}
