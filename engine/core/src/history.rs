use crate::Loop;

/// Number of recent Exit history corrections kept in the ring (covers more than one 10 ms loop exit per 10 ms over
/// `HEARD_MAX = 1 s`, without allocating).
const EXIT_SHIFTS: usize = 128;

/// What was heard at one past output frame: track position and which lap of which loop it belonged to.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct HeardFrame {
    pub pos: f64,
    /// Loop playback session id (`0` when no loop is on or while paused).
    pub loop_id: u32,
    /// Lap number within `loop_id`.
    pub lap: u32,
}

/// A rule 29 correction for frames heard on a loop after a jump that an Exit later undid.
/// Stored alongside the history ring instead of rewriting up to a second of entries in one block.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ExitShift {
    /// Output frames `< until` (all of them while a way back still waits) that belonged to `loop_id` with
    /// `lap > target_lap` shift back to `target_lap`.
    pub until: u64,
    pub loop_id: u32,
    pub lp: Loop,
    pub target_lap: u64,
}

/// Ring buffer recording what was heard at each past output frame (up to `HEARD_MAX`).
pub(crate) struct HistoryRing {
    slots: Box<[HeardFrame]>,
    shifts: [Option<ExitShift>; EXIT_SHIFTS],
    shift_next: usize,
    has_shifts: bool,
}

impl std::fmt::Debug for HistoryRing {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HistoryRing").field("len", &self.slots.len()).field("has_shifts", &self.has_shifts).finish()
    }
}

impl HistoryRing {
    pub fn new(max_heard_frames: u64) -> HistoryRing {
        let len = usize::try_from(max_heard_frames.saturating_add(1)).unwrap_or(1).max(1);
        HistoryRing {
            slots: vec![HeardFrame::default(); len].into_boxed_slice(),
            shifts: [None; EXIT_SHIFTS],
            shift_next: 0,
            has_shifts: false,
        }
    }

    /// Reallocates for a new sample rate, freeing the old buffer first so peak memory does not hold both at once.
    pub fn reset(&mut self, max_heard_frames: u64) {
        self.slots = Box::new([]);
        let len = usize::try_from(max_heard_frames.saturating_add(1)).unwrap_or(1).max(1);
        self.slots = vec![HeardFrame::default(); len].into_boxed_slice();
        self.clear_shifts();
    }

    /// Records a rule 29 correction so later presses read frames since the jump on the lap Exit went back to.
    pub fn push_shift(&mut self, shift: ExitShift) {
        if let Some(slot) = self.shifts.get_mut(self.shift_next) {
            *slot = Some(shift);
        }
        self.shift_next = (self.shift_next + 1) % EXIT_SHIFTS;
        self.has_shifts = true;
    }

    /// Forgets the newest correction: a hand came before the way back that it was for, so there won't be one (rule 69).
    pub fn drop_last_shift(&mut self) {
        let last = (self.shift_next + EXIT_SHIFTS - 1) % EXIT_SHIFTS;
        if let Some(slot) = self.shifts.get_mut(last) {
            *slot = None;
        }
    }

    /// Drops all rule 29 history corrections (used on a new track or card change).
    pub fn clear_shifts(&mut self) {
        self.shifts = [None; EXIT_SHIFTS];
        self.shift_next = 0;
        self.has_shifts = false;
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

    /// What was heard at `frame`, as a press means it: after an Exit, on the lap that the Exit goes back to (rule 29).
    pub fn get(&self, frame: u64) -> HeardFrame {
        self.corrected(frame, self.recorded(frame))
    }

    /// Where the deck really was at `frame`, whatever an Exit made of it later.
    pub fn recorded(&self, frame: u64) -> HeardFrame {
        let len = self.slots.len() as u64;
        if len == 0 {
            return HeardFrame::default();
        }
        self.slots.get((frame % len) as usize).copied().unwrap_or_default()
    }

    /// Reads `entry`, heard at `frame`, on the lap that an Exit goes back to (rule 29).
    pub fn corrected(&self, frame: u64, mut entry: HeardFrame) -> HeardFrame {
        if self.has_shifts && entry.loop_id != 0 {
            for shift in self.shifts.iter().flatten() {
                if shift.loop_id == entry.loop_id && frame < shift.until && u64::from(entry.lap) > shift.target_lap {
                    let delta = shift.lp.behind(u64::from(entry.lap)).saturating_sub(shift.lp.behind(shift.target_lap));
                    entry.pos += delta as f64;
                    entry.loop_id = 0;
                    entry.lap = 0;
                    break;
                }
            }
        }
        entry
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exit_shifts_correct_multi_lap_history_and_clear_on_reset() {
        let mut ring = HistoryRing::new(1000);
        let lp1 = Loop { start: 1000, length: 500.4 };
        // Record frames across laps 1, 2 and 3 of loop_id 1.
        ring.set(100, HeardFrame { pos: 1490.0, loop_id: 1, lap: 1 });
        ring.set(110, HeardFrame { pos: 1010.0, loop_id: 1, lap: 2 });
        ring.set(120, HeardFrame { pos: 1020.0, loop_id: 1, lap: 3 });
        ring.set(150, HeardFrame { pos: 2050.0, loop_id: 0, lap: 0 });

        ring.push_shift(ExitShift { until: 140, loop_id: 1, lp: lp1, target_lap: 1 });

        // Frame in target_lap (lap 1) is unchanged.
        let h1 = ring.get(100);
        assert_eq!((h1.pos, h1.loop_id, h1.lap), (1490.0, 1, 1));

        // Frames in lap 2 and lap 3 shift back onto lap 1 by exact `O(lap) - O(1)`.
        let h2 = ring.get(110);
        assert_eq!(h2.pos, 1010.0 + (lp1.behind(2) - lp1.behind(1)) as f64);
        assert_eq!((h2.loop_id, h2.lap), (0, 0));

        let h3 = ring.get(120);
        assert_eq!(h3.pos, 1020.0 + (lp1.behind(3) - lp1.behind(1)) as f64);
        assert_eq!((h3.loop_id, h3.lap), (0, 0));

        // Second independent Exit on loop_id 2 coexists with loop_id 1's shift.
        let lp2 = Loop { start: 3000, length: 600.0 };
        ring.set(200, HeardFrame { pos: 3050.0, loop_id: 2, lap: 1 });
        ring.push_shift(ExitShift { until: 220, loop_id: 2, lp: lp2, target_lap: 0 });
        assert_eq!(ring.get(200).pos, 3650.0);
        assert_eq!(ring.get(110).pos, 1010.0 + (lp1.behind(2) - lp1.behind(1)) as f64);

        // `clear_shifts` and `reset` drop all corrections.
        ring.clear_shifts();
        assert_eq!(ring.get(110).pos, 1010.0);
        ring.push_shift(ExitShift { until: 220, loop_id: 2, lp: lp2, target_lap: 0 });
        ring.reset(1000);
        assert_eq!(ring.get(200).pos, 0.0);
    }
}
