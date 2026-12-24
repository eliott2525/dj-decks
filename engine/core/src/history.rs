use crate::laps::Laps;

/// Number of recent Exit history corrections kept in the ring (covers more than one 10 ms loop exit per 10 ms over
/// `HEARD_MAX = 1 s`, without allocating).
const EXIT_SHIFTS: usize = 128;

/// The same for beat jumps and returns of slip. Nobody presses this often in the time that a sound needs to be heard.
const JUMP_SHIFTS: usize = 128;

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
    /// How those laps are counted, and how long the loop is.
    pub laps: Laps,
    pub length: f64,
    pub target_lap: u64,
}

/// A beat jump, or a return of slip (rule 73): for later presses, what was heard from `from` until `until` was already on
/// the new side.
#[derive(Debug, Clone, Copy)]
struct JumpShift {
    from: u64,
    until: u64,
    to: NewSide,
}

#[derive(Debug, Clone, Copy)]
enum NewSide {
    /// So many track frames further. The ghost can go another way than the deck (rule 89).
    Further { deck: i64, ghost: i64 },
    /// Where the ghost was.
    Ghost,
}

/// Ring buffer recording what was heard at each past output frame (up to `HEARD_MAX`).
pub(crate) struct HistoryRing {
    slots: Box<[HeardFrame]>,
    /// Where the ghost of slip was. What is older than the ghost has no meaning.
    ghosts: Box<[f64]>,
    shifts: [Option<ExitShift>; EXIT_SHIFTS],
    shift_next: usize,
    has_shifts: bool,
    jumps: [Option<JumpShift>; JUMP_SHIFTS],
    jump_next: usize,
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
            ghosts: vec![0.0; len].into_boxed_slice(),
            shifts: [None; EXIT_SHIFTS],
            shift_next: 0,
            has_shifts: false,
            jumps: [None; JUMP_SHIFTS],
            jump_next: 0,
        }
    }

    /// Reallocates for a new sample rate, freeing the old buffer first so peak memory does not hold both at once.
    pub fn reset(&mut self, max_heard_frames: u64) {
        self.slots = Box::new([]);
        self.ghosts = Box::new([]);
        let len = usize::try_from(max_heard_frames.saturating_add(1)).unwrap_or(1).max(1);
        self.slots = vec![HeardFrame::default(); len].into_boxed_slice();
        self.ghosts = vec![0.0; len].into_boxed_slice();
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
        self.jumps = [None; JUMP_SHIFTS];
        self.jump_next = 0;
    }

    /// Records a beat jump. What was heard from `from` on counts as if the deck and the ghost had already jumped then.
    pub fn push_jump(&mut self, from: u64, until: u64, deck: i64, ghost: i64) {
        self.push_new_side(JumpShift { from, until, to: NewSide::Further { deck, ghost } });
    }

    /// Records a return of slip. What was heard from `from` on counts as heard where the ghost was then.
    pub fn push_return(&mut self, from: u64, until: u64) {
        self.push_new_side(JumpShift { from, until, to: NewSide::Ghost });
    }

    fn push_new_side(&mut self, shift: JumpShift) {
        if shift.from >= shift.until {
            return;
        }
        if let Some(slot) = self.jumps.get_mut(self.jump_next) {
            *slot = Some(shift);
        }
        self.jump_next = (self.jump_next + 1) % JUMP_SHIFTS;
    }

    /// The place `pos` that was heard at `frame`, with the jumps that already count then (rule 73).
    fn jumped(&self, frame: u64, pos: f64) -> f64 {
        self.jumped_since(0, frame, pos)
    }

    /// The same for the starting point `point` of a start at `start`: a jump from before it has nothing to do with it.
    pub fn starting_point(&self, start: u64, frame: u64, point: f64) -> f64 {
        self.jumped_since(start, frame, point)
    }

    /// Counts the jumps that took effect after `start`.
    fn jumped_since(&self, start: u64, frame: u64, pos: f64) -> f64 {
        let (mut place, mut further, mut ghost_further) = (pos, 0, 0);
        // The oldest one is the next to be written over.
        let (newer, older) = self.jumps.split_at_checked(self.jump_next).unwrap_or((&self.jumps, &[]));
        for jump in older.iter().chain(newer).flatten() {
            if jump.until <= start || !(jump.from..jump.until).contains(&frame) {
                continue;
            }
            match jump.to {
                NewSide::Further { deck, ghost } => {
                    further += deck;
                    ghost_further += ghost;
                }
                NewSide::Ghost => (place, further) = (self.ghost_at(frame), ghost_further),
            }
        }
        place + further as f64
    }

    /// Where the ghost was at `frame`, whatever a jump made of it later.
    fn ghost_at(&self, frame: u64) -> f64 {
        let len = (self.ghosts.len() as u64).max(1);
        self.ghosts.get((frame % len) as usize).copied().unwrap_or(0.0)
    }

    pub fn set_ghost(&mut self, frame: u64, place: f64) {
        let len = (self.ghosts.len() as u64).max(1);
        if let Some(slot) = self.ghosts.get_mut((frame % len) as usize) {
            *slot = place;
        }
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

    /// Writes down `count` output frames from `frame` on. `heard` fills a piece of them, which begins at the frame it gets.
    pub fn set_run(&mut self, mut frame: u64, mut count: usize, heard: impl Fn(u64, &mut [HeardFrame])) {
        let len = self.slots.len();
        // Each turn writes at least one frame.
        while count > 0 && len > 0 {
            let start = (frame % len as u64) as usize;
            let now = count.min(len - start);
            if let Some(slots) = self.slots.get_mut(start..start + now) {
                heard(frame, slots);
            }
            (frame, count) = (frame.saturating_add(now as u64), count - now);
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
                    let delta = {
                        let behind = |lap: u64| shift.laps.behind_at(shift.length, lap);
                        behind(u64::from(entry.lap)).saturating_sub(behind(shift.target_lap))
                    };
                    entry.pos += delta as f64;
                    entry.loop_id = 0;
                    entry.lap = 0;
                    break;
                }
            }
        }
        entry.pos = self.jumped(frame, entry.pos);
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
    use crate::Loop;

    #[test]
    fn exit_shifts_correct_multi_lap_history_and_clear_on_reset() {
        let mut ring = HistoryRing::new(1000);
        let lp1 = Loop { start: 1000, length: 500.4 };
        // Record frames across laps 1, 2 and 3 of loop_id 1.
        ring.set(100, HeardFrame { pos: 1490.0, loop_id: 1, lap: 1 });
        ring.set(110, HeardFrame { pos: 1010.0, loop_id: 1, lap: 2 });
        ring.set(120, HeardFrame { pos: 1020.0, loop_id: 1, lap: 3 });
        ring.set(150, HeardFrame { pos: 2050.0, loop_id: 0, lap: 0 });

        ring.push_shift(ExitShift { until: 140, loop_id: 1, laps: Laps::default(), length: lp1.length, target_lap: 1 });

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
        ring.set(200, HeardFrame { pos: 3050.0, loop_id: 2, lap: 1 });
        ring.push_shift(ExitShift { until: 220, loop_id: 2, laps: Laps::default(), length: 600.0, target_lap: 0 });
        assert_eq!(ring.get(200).pos, 3650.0);
        assert_eq!(ring.get(110).pos, 1010.0 + (lp1.behind(2) - lp1.behind(1)) as f64);

        // `clear_shifts` and `reset` drop all corrections.
        ring.clear_shifts();
        assert_eq!(ring.get(110).pos, 1010.0);
        ring.push_shift(ExitShift { until: 220, loop_id: 2, laps: Laps::default(), length: 600.0, target_lap: 0 });
        ring.reset(1000);
        assert_eq!(ring.get(200).pos, 0.0);
    }

    /// Rule 73: a jump, a return and another jump count in their order, each for what was heard before it.
    #[test]
    fn jumps_and_a_return_count_in_their_order() {
        let mut ring = HistoryRing::new(1000);
        for frame in 0..500 {
            ring.set(frame, HeardFrame { pos: frame as f64, loop_id: 0, lap: 0 });
            ring.set_ghost(frame, 10_000.0 + frame as f64);
        }
        ring.push_jump(100, 200, 50, 70);
        assert_eq!([99, 100, 199, 200].map(|frame| ring.get(frame).pos), [99.0, 150.0, 249.0, 200.0]);
        ring.push_return(150, 300);
        assert_eq!([149, 150, 250, 300].map(|frame| ring.get(frame).pos), [199.0, 10_220.0, 10_250.0, 300.0]);
        ring.push_jump(0, 400, -1, 1000);
        assert_eq!([149, 150, 250, 300].map(|frame| ring.get(frame).pos), [198.0, 10_219.0, 10_249.0, 299.0]);
        // A start at 200 came after the first jump, so only the return and the last jump count for its starting point.
        assert_eq!([120, 160].map(|frame| ring.starting_point(200, frame, 5.0)), [4.0, 10_159.0]);
        // Also when the list has begun again at its start.
        for _ in 0..JUMP_SHIFTS {
            ring.push_jump(450, 460, 1, 0);
        }
        ring.push_return(450, 461);
        assert_eq!([450, 460].map(|frame| ring.get(frame).pos), [10_450.0, 10_460.0]);
    }
}
