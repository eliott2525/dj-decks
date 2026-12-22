/// Ring buffer recording the track position heard at each past output frame (up to `HEARD_MAX`).
pub(crate) struct HistoryRing {
    positions: Box<[f64]>,
}

impl std::fmt::Debug for HistoryRing {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HistoryRing").field("len", &self.positions.len()).finish()
    }
}

impl HistoryRing {
    pub fn new(max_heard_frames: u64) -> HistoryRing {
        let len = usize::try_from(max_heard_frames.saturating_add(1)).unwrap_or(1).max(1);
        HistoryRing { positions: vec![0.0; len].into_boxed_slice() }
    }

    pub fn set(&mut self, frame: u64, pos: f64) {
        let len = self.positions.len() as u64;
        if len == 0 {
            return;
        }
        let idx = (frame % len) as usize;
        if let Some(slot) = self.positions.get_mut(idx) {
            *slot = pos;
        }
    }

    pub fn get(&self, frame: u64) -> f64 {
        let len = self.positions.len() as u64;
        if len == 0 {
            return 0.0;
        }
        let idx = (frame % len) as usize;
        self.positions.get(idx).copied().unwrap_or(0.0)
    }

    pub fn fill_const(&mut self, from_frame: u64, count: usize, pos: f64) {
        let cap = self.positions.len();
        if cap == 0 || count == 0 {
            return;
        }
        if count >= cap {
            self.positions.fill(pos);
            return;
        }
        let start = (from_frame % cap as u64) as usize;
        let first = count.min(cap - start);
        if let Some(s) = self.positions.get_mut(start..start + first) {
            s.fill(pos);
        }
        let second = count - first;
        if second > 0
            && let Some(s) = self.positions.get_mut(..second)
        {
            s.fill(pos);
        }
    }
}
