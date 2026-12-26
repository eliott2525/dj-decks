//! What came of one life of a player, for people and for programs.

use super::sent::{Late, Sent, Why};
use crate::RATE;
use serde_json::{Value, json};

fn ms(frames: i64) -> f64 {
    frames as f64 * 1000.0 / f64::from(RATE)
}

fn seconds(frames: u64) -> f64 {
    frames as f64 / f64::from(RATE)
}

impl Sent {
    /// Why nobody can say whether it is right.
    fn open(&self) -> Option<&'static str> {
        match self.right() {
            Some(_) => None,
            None if self.came.is_none() => Some("nothing came"),
            None if self.unknown => Some("its beginning is missing"),
            None => Some("the computer was too slow"),
        }
    }

    pub fn json(&self) -> Value {
        let why = |why: Why| match why {
            Why::Hole => "hole",
            Why::Stood => "stood",
            Why::Busy => "busy",
            Why::Waited => "waited",
            Why::Loads => "loads",
        };
        let late = |what: String, late: &Late| json!([late.at, what, late.frames, why(late.why)]);
        json!({
            "who": format!("{:?}", self.channel), "life": self.life, "right": self.right(), "open": self.open(),
            "unknown": self.unknown, "gave_up": self.gave_up, "guessed": self.guessed.get(),
            "started": self.started, "planned": self.planned, "came": self.came, "arrived": self.arrived,
            "frames": self.frames, "same": self.same, "lost": self.lost,
            "earlier": self.earlier, "again": self.again.map(|again| [again.to, again.earlier]),
            "holes": self.holes, "holes_alone": self.alone, "placed": self.placed,
            "moved": self.moved.iter().map(|(step, one)| late(format!("{:?}", step.what), one)).collect::<Vec<_>>(),
            "late_hands": self.late_hands.len(),
            "late_hands_at": self.late_hands.iter().map(|one| late("hand".into(), one)).collect::<Vec<_>>(),
            "first": self.first.as_ref().map(|other| json!({ "frame": other.frame, "at": other.at })),
        })
    }
}

impl std::fmt::Display for Sent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let word = match self.right() {
            Some(true) => "yes",
            Some(false) => "NO ",
            None => "?  ",
        };
        write!(f, "{word} player {:?}, life {}: ", self.channel, self.life)?;
        if self.life == 0 {
            return writeln!(f, "{} frames came when no player of the plan can have sent them", self.frames);
        }
        let Some((_, last)) = self.came else {
            let why = if self.started { "" } else { ", and it was never started" };
            return writeln!(f, "not compared, because not one piece of it came{why}");
        };
        if self.unknown {
            return writeln!(f, "not compared, because its beginning didn't come. {} frames came", self.arrived);
        }
        let left_out: u64 = self.holes.iter().map(|(_, count)| count).sum();
        writeln!(
            f,
            "{} of {} frames are the calculated ones in every bit. Each press counts {} frames earlier. {} times it left \
             something out, {left_out} frames in all, and {} presses said better where",
            self.same,
            self.arrived,
            self.earlier,
            self.holes.len(),
            self.placed
        )?;
        if let Some(again) = self.again {
            writeln!(
                f,
                "    from its frame {} on each press counts {} frames earlier, because it has measured the delay of its card again",
                again.to, again.earlier
            )?;
        }
        if !self.alone.is_empty() {
            writeln!(
                f,
                "    {} times it left something out although no processor was seen standing still",
                self.alone.len()
            )?;
        }
        if !self.lost.is_empty() {
            let lost = self.lost.iter().map(|(_, count)| count).sum();
            writeln!(f, "    {} times something never came, {:.3} s in all", self.lost.len(), seconds(lost))?;
        }
        if self.planned.1 - last > 1.0 {
            writeln!(f, "    nothing came in the last {:.1} s that the plan has for it", self.planned.1 - last)?;
        }
        if let Some(at) = self.gave_up {
            writeln!(
                f,
                "    from {at:.3} s on nothing is said: something is different, and the computer was too slow to find out why"
            )?;
        }
        if let Some(most) = self.late_hands.iter().map(|late| late.frames).max() {
            writeln!(
                f,
                "    {} times the hand on the wheel was read late, by {:.1} ms at most, while something stood still",
                self.late_hands.len(),
                ms(most)
            )?;
        }
        for (step, late) in &self.moved {
            let why = match late.why {
                Why::Hole => "blocks were left out just then",
                Why::Stood => "a processor stood still just then",
                Why::Busy => "all processors were taken",
                Why::Waited => "the player got no processor just then",
                Why::Loads => "the other song played on until this one came from the stick",
            };
            writeln!(f, "    {:?} at {:.3} s counted {:.1} ms too late: {why}", step.what, step.at, ms(late.frames))?;
        }
        if let Some(other) = &self.first {
            writeln!(f, "    the first other one is its frame {}, which came at {:.3} s:", other.frame, other.at)?;
            writeln!(f, "    {:?} in place of {:?}", other.sent, other.calculated)?;
            let mut holes = self.holes.iter().rev().take(3);
            holes.try_for_each(|(at, count)| writeln!(f, "      before frame {at}, {count} were left out"))?;
            if let Some(step) = other.after {
                writeln!(f, "      the last press was {:?} at {:.3} s", step.what, step.at)?;
            }
        }
        Ok(())
    }
}
