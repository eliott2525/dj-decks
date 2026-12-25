//! One knob or slider on its way from the hand to the mixer.

use crate::Micros;

/// A slider moves no faster than from end to end in this time. So whatever arrives late or all at once makes no click, and a
/// hand that cuts a track isn't held back.
pub const SLIDER_MS: f64 = 10.0;

/// The same for every knob. The mixer is measured with this hand (`mixer/SPEC.md`, "Clicks"), and nobody turns one faster. With
/// 10 ms, Gain that closed while the cable was out for a moment was 4 dB over the limit when High was up.
pub const HAND_MS: f64 = 50.0;

/// After the board was away, a control that would get louder walks to the hand. From end to end it needs this time.
pub const WALK_MS: f64 = 1_000.0;

/// Closer to the hand than this part of the way, nothing walks: a knob that nobody touched trembles by less.
const TREMBLE: f64 = 0.01;

/// More time than this never counts for one step: for a hand, and for a walk. A program that stood still goes on from where
/// it was, without a jump.
pub const LONGEST_STEP: Micros = 5_000;
const LONGEST_WALK: Micros = 20_000;

/// Which way is louder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    /// Lower is quieter.
    Loudness,
    /// Neither way is always the quieter one.
    Other,
}

#[derive(Debug, Clone)]
pub(crate) struct Hand {
    low: f64,
    high: f64,
    kind: Kind,
    /// From end to end in so many ms, and no faster.
    fastest: f64,
    /// Where the board last saw the real knob. Nothing until it has said it.
    seen: Option<f64>,
    /// Where the control goes. It is the same place, except after [`Hand::hold`].
    at: Option<f64>,
    /// How far from the hand the control still is, on its walk back. 0 when it isn't on one.
    behind: f64,
    now: f64,
    /// A script has put the control where it is, and nobody has moved the knob since.
    aside: bool,
}

impl Hand {
    pub(crate) fn new((low, start, high): (f32, f32, f32), kind: Kind, fastest: f64) -> Self {
        Self {
            low: low.into(),
            high: high.into(),
            kind,
            fastest,
            seen: None,
            at: None,
            behind: 0.0,
            now: start.into(),
            aside: false,
        }
    }

    pub(crate) fn is_known(&self) -> bool {
        self.at.is_some()
    }

    pub(crate) fn now(&self) -> f64 {
        self.now
    }

    /// The control is there already, because somebody else had it. Where the knob stands isn't known yet.
    pub(crate) fn starts(&mut self, at: f64) {
        self.now = at.clamp(self.low, self.high);
        (self.at, self.behind) = (Some(self.now), 0.0);
    }

    /// A script has put the control here. It stays until somebody moves the knob.
    pub(crate) fn put_aside(&mut self, to: f64) {
        self.now = to.clamp(self.low, self.high);
        // Where the knob is, also when a walk to it was stopped.
        (self.at, self.behind, self.aside) = (self.seen.or(self.at), 0.0, true);
    }

    /// The hand moved the knob. On a walk, the control moves by as much as the hand, and goes on walking. When a script had it,
    /// the control can be far away from the knob, so it goes there as after a cable that was out.
    pub(crate) fn moved(&mut self, to: f64) {
        if std::mem::replace(&mut self.aside, false) {
            self.found(to);
            return;
        }
        self.seen = Some(to);
        if self.at.replace(to).is_none() {
            self.jump();
        }
    }

    /// The board was away, and the knob stands here now. Nobody heard it move there. Whether it walks.
    pub(crate) fn found(&mut self, at: f64) -> bool {
        let tremble = TREMBLE * (self.high - self.low);
        if self.aside && self.seen.is_some_and(|seen| (at - seen).abs() <= tremble) {
            // Nobody moved the knob, so the script still had the last word.
            return false;
        }
        self.aside = false;
        self.moved(at);
        let quieter = self.kind == Kind::Loudness && at <= self.now;
        let near = (at - self.now).abs() <= tremble;
        self.behind = if quieter || near { 0.0 } else { self.now - at };
        self.behind != 0.0
    }

    /// Nobody sees the knob any more. A walk stops where it is, because the hand may have closed the slider meanwhile, and
    /// then nothing may get louder by itself. What a hand did before still arrives.
    pub(crate) fn hold(&mut self) {
        self.at = self.at.map(|at| at + self.behind);
        self.behind = 0.0;
    }

    /// The board sees the knobs again, and this one stands where it stood. Whether a walk that was stopped goes on. Nothing does
    /// after a script.
    pub(crate) fn seen_again(&mut self) -> bool {
        self.seen.filter(|seen| self.at != Some(*seen)).is_some_and(|seen| self.found(seen))
    }

    /// Whether the control isn't where the hand is, and goes there.
    pub(crate) fn is_walking(&self) -> bool {
        !self.aside && self.at.is_some_and(|at| at != self.now)
    }

    /// Stands where the hand is, at once. Only for when nobody hears it.
    pub(crate) fn jump(&mut self) {
        (self.behind, self.aside) = (0.0, false);
        self.now = self.at.unwrap_or(self.now);
    }

    /// So much time went by since the last step.
    pub(crate) fn step(&mut self, since: Micros) {
        let Some(at) = self.at.filter(|_| !self.aside) else { return };
        let part = |longest: Micros, ms: f64| (self.high - self.low) * since.min(longest) as f64 / 1_000.0 / ms;
        let (walk, hand) = (part(LONGEST_WALK, WALK_MS), part(LONGEST_STEP, self.fastest));
        self.behind -= self.behind.clamp(-walk, walk);
        let to = (at + self.behind).clamp(self.low, self.high);
        // What the end of the way cuts off is not walked any more.
        self.behind = if self.behind == 0.0 { 0.0 } else { to - at };
        let left = to - self.now;
        self.now = if left.abs() <= hand { to } else { self.now + left.clamp(-hand, hand) };
    }
}
