use crate::Nanos;
use crate::clock::MAX_CARD_DELAY_NS;
use deck_core::frames_in;

const ONE_SECOND_NS: u64 = 1_000_000_000;
const ONE_MS_NS: f64 = 1_000_000.0;

/// Maintains the fixed press delay of rule 2 of `engine/SPEC.md`:
/// card delay + usual biggest block + 1 ms.
///
/// The block part grows when two bigger blocks arrive within a second and never shrinks until `set_rate`.
/// The card delay is taken again only when off by more than 1 ms for a whole second.
/// A new delay is held as `target` until no press is waiting, then adopted as `active`.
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
            return;
        }

        if !self.has_valid_card_delay && trusted_reading {
            self.has_valid_card_delay = true;
            self.card_delay_ns = est_clamped;
            self.delay_off = None;
            self.recompute_target();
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
    }

    fn recompute_target(&mut self) {
        let card_frames = (self.card_delay_ns * f64::from(self.rate) / 1e9).round().max(0.0) as u64;
        let one_ms = frames_in(1.0, self.rate);
        self.target_delay_frames = card_frames.saturating_add(self.usual_block_frames).saturating_add(one_ms);
    }
}
