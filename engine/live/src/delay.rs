use crate::Nanos;
use crate::clock::MAX_CARD_DELAY_NS;
use deck_core::frames_in;

const ONE_SECOND_NS: u64 = 1_000_000_000;
const ONE_MS_NS: f64 = 1_000_000.0;

/// Fixed-capacity history of delay changes so a press made between two changes gets the delay in force when it was made.
const MAX_DELAY_CHANGES: usize = 16;

#[derive(Debug, Clone, Copy)]
struct DelayChange {
    since: Nanos,
    delay_frames: u64,
}

impl DelayChange {
    const ZERO: Self = Self { since: 0, delay_frames: 0 };
}

/// Maintains the fixed press delay of rule 2 of `engine/SPEC.md`:
/// card delay + usual biggest block + 1 ms.
///
/// The block part grows when two bigger blocks arrive within a second and never shrinks until `set_rate`.
/// The card delay is taken again only when off by more than 1 ms for a whole second.
/// Each delay change is stamped with the time it happened so presses pick the delay in force when they were made.
#[derive(Debug)]
pub(crate) struct DelayTracker {
    rate: u32,
    initialized: bool,
    has_valid_card_delay: bool,
    card_delay_ns: f64,
    usual_block_frames: u64,
    pending_bigger: Option<(u64, Nanos)>,
    delay_off: Option<(Nanos, bool)>,
    target_delay_frames: u64,
    active_delay_frames: u64,
    history: [DelayChange; MAX_DELAY_CHANGES],
    history_len: usize,
}

impl DelayTracker {
    pub(crate) fn new(rate: u32) -> Self {
        Self {
            rate: rate.max(1),
            initialized: false,
            has_valid_card_delay: false,
            card_delay_ns: 0.0,
            usual_block_frames: 0,
            pending_bigger: None,
            delay_off: None,
            target_delay_frames: 0,
            active_delay_frames: 0,
            history: [DelayChange::ZERO; MAX_DELAY_CHANGES],
            history_len: 0,
        }
    }

    pub(crate) fn active_delay_frames(&self) -> u64 {
        self.active_delay_frames
    }

    pub(crate) fn active_delay_secs(&self) -> f64 {
        if !self.initialized {
            return 0.0;
        }
        self.active_delay_frames as f64 / f64::from(self.rate)
    }

    /// Makes the latest target delay active. Call only when no press is waiting.
    pub(crate) fn adopt_target(&mut self) {
        self.active_delay_frames = self.target_delay_frames;
    }

    /// Sets the active delay explicitly (for a press that adopted the historical delay in force when it was made).
    pub(crate) fn set_active(&mut self, delay_frames: u64) {
        self.active_delay_frames = delay_frames;
    }

    /// Returns the delay that was in force at wall-clock moment `when`.
    pub(crate) fn delay_at(&self, when: Nanos) -> u64 {
        if self.history_len == 0 {
            return self.target_delay_frames;
        }
        for idx in (0..self.history_len).rev() {
            if let Some(entry) = self.history.get(idx)
                && entry.since <= when
            {
                return entry.delay_frames;
            }
        }
        self.history.first().map_or(self.target_delay_frames, |e| e.delay_frames)
    }

    pub(crate) fn update(
        &mut self,
        now: Nanos,
        block_len: u64,
        est_delay_ns: f64,
        raw_delay_ns: Option<f64>,
        trusted_reading: bool,
        off_start_now: Nanos,
    ) {
        let est_clamped = est_delay_ns.clamp(0.0, MAX_CARD_DELAY_NS as f64);

        if !self.initialized {
            self.initialized = true;
            self.has_valid_card_delay = trusted_reading;
            self.card_delay_ns = est_clamped;
            self.usual_block_frames = block_len;
            self.recompute_target();
            self.active_delay_frames = self.target_delay_frames;
            self.record_change(0, self.target_delay_frames);
            return;
        }

        let prev_target = self.target_delay_frames;

        if !self.has_valid_card_delay && trusted_reading {
            self.has_valid_card_delay = true;
            self.card_delay_ns = est_clamped;
            self.delay_off = None;
            self.recompute_target();
            // Replace the fallback initial delay so the first valid card reading becomes the baseline.
            if let Some(first) = self.history.first_mut() {
                first.delay_frames = self.target_delay_frames;
            }
        }

        if block_len > self.usual_block_frames {
            match self.pending_bigger {
                Some((prev_len, prev_time)) if now >= prev_time && now - prev_time <= ONE_SECOND_NS => {
                    let grown = prev_len.min(block_len);
                    self.usual_block_frames = grown;
                    self.pending_bigger = if prev_len > grown {
                        Some((prev_len, prev_time))
                    } else if block_len > grown {
                        Some((block_len, now))
                    } else {
                        None
                    };
                    self.recompute_target();
                }
                _ => {
                    self.pending_bigger = Some((block_len, now));
                }
            }
        }

        if trusted_reading {
            let check_delay = raw_delay_ns.unwrap_or(est_clamped).clamp(0.0, MAX_CARD_DELAY_NS as f64);
            let diff = check_delay - self.card_delay_ns;
            if diff.abs() > ONE_MS_NS {
                let is_larger = diff > 0.0;
                match self.delay_off {
                    Some((since, prev_larger)) if prev_larger == is_larger => {
                        if now.saturating_sub(since) >= ONE_SECOND_NS {
                            self.card_delay_ns = est_clamped;
                            self.delay_off = None;
                            self.recompute_target();
                        }
                    }
                    _ => {
                        let since = off_start_now.min(now);
                        if now.saturating_sub(since) >= ONE_SECOND_NS {
                            self.card_delay_ns = est_clamped;
                            self.delay_off = None;
                            self.recompute_target();
                        } else {
                            self.delay_off = Some((since, is_larger));
                        }
                    }
                }
            } else {
                self.delay_off = None;
            }
        }

        if self.target_delay_frames != prev_target {
            self.record_change(now, self.target_delay_frames);
        }
    }

    fn record_change(&mut self, since: Nanos, delay_frames: u64) {
        if let Some(last) = self.history_len.checked_sub(1).and_then(|i| self.history.get_mut(i))
            && last.since == since
        {
            last.delay_frames = delay_frames;
            return;
        }
        let change = DelayChange { since, delay_frames };
        if self.history_len < MAX_DELAY_CHANGES {
            if let Some(slot) = self.history.get_mut(self.history_len) {
                *slot = change;
                self.history_len += 1;
            }
        } else {
            self.history.copy_within(1.., 0);
            if let Some(slot) = self.history.get_mut(MAX_DELAY_CHANGES - 1) {
                *slot = change;
            }
        }
    }

    fn recompute_target(&mut self) {
        let card_frames = (self.card_delay_ns * f64::from(self.rate) / 1e9).round().max(0.0) as u64;
        let one_ms = frames_in(1.0, self.rate);
        self.target_delay_frames = card_frames.saturating_add(self.usual_block_frames).saturating_add(one_ms);
    }
}
