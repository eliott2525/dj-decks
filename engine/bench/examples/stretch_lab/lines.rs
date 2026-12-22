//! The lines of the table: what is measured, what is good and what is bad.

/// What the lines are about, in the order of what counts most. The number is its weight in the overall view.
pub const GROUPS: [(&str, f64); 7] = [
    ("Kicks", 40.0),
    ("Bass, notes, music", 25.0),
    ("Left and right", 12.0),
    ("Level", 10.0),
    ("Normal speed", 6.0),
    ("Time and memory", 4.0),
    ("Reach and lead", 3.0),
];

pub struct Line {
    pub name: &'static str,
    pub group: usize,
    pub unit: &'static str,
    /// Up to here nobody hears it (or it costs nothing). Two candidates below it are equal.
    pub fine: f64,
    /// From here on, anybody hears it.
    pub bad: f64,
    /// Two numbers closer than this are equal.
    pub same: f64,
    /// More than this misses what we asked for. It gets a `!` in the table.
    pub target: f64,
    /// How much it counts in its group.
    pub counts: f64,
    /// The number can be above or below 0, and 0 is best. If not, lower is better.
    pub around_zero: bool,
}

const fn line(name: &'static str, group: usize, unit: &'static str, fine: f64, bad: f64, same: f64) -> Line {
    Line { name, group, unit, fine, bad, same, target: f64::INFINITY, counts: 1.0, around_zero: false }
}

const fn off(name: &'static str, group: usize, unit: &'static str, fine: f64, bad: f64, same: f64) -> Line {
    Line { around_zero: true, ..line(name, group, unit, fine, bad, same) }
}

impl Line {
    const fn target(self, target: f64) -> Self {
        Self { target, ..self }
    }

    const fn counts(self, counts: f64) -> Self {
        Self { counts, ..self }
    }

    /// The number that is compared: lower is better.
    pub fn badness(&self, value: f64) -> f64 {
        if value.is_nan() {
            f64::INFINITY
        } else if self.around_zero {
            value.abs()
        } else {
            value
        }
    }

    /// 0 when nobody hears it, 1 when anybody does.
    pub fn fault(&self, value: f64) -> f64 {
        ((self.badness(value) - self.fine) / (self.bad - self.fine)).clamp(0.0, 1.0)
    }
}

pub const LINES: &[Line] = &[
    off("kick: click lands", 0, "ms", 0.3, 5.0, 0.1).target(1.0),
    off("kick: body lands", 0, "ms", 0.5, 8.0, 0.2).target(1.0),
    line("kick: click rises slower by", 0, "ms", 0.2, 4.0, 0.1),
    // The ear forgives what comes a few ms before a loud sound, and less and less of what comes earlier.
    line("kick: heard 1 to 5 ms before it", 0, "dB", -25.0, -5.0, 2.0).counts(0.7),
    line("kick: heard 5 to 20 ms before it", 0, "dB", -40.0, -15.0, 2.0).counts(0.7),
    line("kick: heard 20 to 40 ms before it", 0, "dB", -55.0, -25.0, 2.0).counts(0.7),
    off("kick: first 5 ms louder by", 0, "dB", 0.5, 6.0, 0.2),
    off("kick: first 80 ms louder by", 0, "dB", 0.8, 4.0, 0.2),
    line("kick: loudest click elsewhere", 0, "dB", -40.0, -10.0, 2.0),
    line("kick: missing or heard twice", 0, "", 0.0, 1.0, 0.0).target(0.0),
    off("in music: click lands", 0, "ms", 0.3, 5.0, 0.1).target(1.0),
    line("in music: click rises slower by", 0, "ms", 0.2, 4.0, 0.1),
    line("in music: click just before it", 0, "dB", -40.0, -10.0, 2.0),
    off("in music: click louder by", 0, "dB", 0.8, 6.0, 0.2),
    off("tempo moves: click lands", 0, "ms", 0.3, 5.0, 0.1).target(1.0),
    line("tempo moves: click rises slower by", 0, "ms", 0.2, 4.0, 0.1),
    off("tempo moves: first 5 ms louder by", 0, "dB", 0.5, 6.0, 0.2),
    line("tempo moves: missing or twice", 0, "", 0.0, 1.0, 0.0).target(0.0),
    off("loop: click lands", 0, "ms", 0.3, 5.0, 0.1).target(1.0),
    line("loop: click rises slower by", 0, "ms", 0.2, 4.0, 0.1),
    off("loop: first 5 ms louder by", 0, "dB", 0.5, 6.0, 0.2),
    line("loop: missing or twice", 0, "", 0.0, 1.0, 0.0).target(0.0),
    off("first kick: click lands", 0, "ms", 0.3, 5.0, 0.1).target(1.0),
    line("first kick: click rises slower by", 0, "ms", 0.2, 4.0, 0.1),
    off("first kick: first 5 ms louder by", 0, "dB", 0.5, 6.0, 0.2),
    line("first kick: missing", 0, "", 0.0, 1.0, 0.0).target(0.0),
    off("after minutes: click lands", 0, "ms", 0.3, 5.0, 0.1).target(1.0),
    off("pure note: out of tune by", 1, "cents", 1.0, 20.0, 0.2).target(1.0),
    line("pure note: added", 1, "dB", -70.0, -25.0, 2.0),
    // A machine can have a special way for a pure note, so these count more.
    line("held sounds: level moves by", 1, "dB", 0.4, 4.0, 0.1).counts(3.0),
    line("held sounds: added between notes", 1, "dB", -60.0, -20.0, 2.0).counts(3.0),
    line("held sounds: roughness", 1, "dB", -40.0, -15.0, 2.0).counts(3.0),
    // The kick itself has a bit of sound at these notes, which moves the number by up to 1.3 dB.
    line("notes under a kick: level moves by", 1, "dB", 1.5, 7.0, 0.3).counts(2.0),
    line("bass through kicks: level moves by", 1, "dB", 0.7, 6.0, 0.2).counts(2.0),
    line("bass through kicks: a kick turns it by", 1, "deg", 15.0, 90.0, 3.0),
    // The ear forgives more after a loud sound than before it.
    line("short chords: heard before them", 1, "dB", -45.0, -15.0, 2.0),
    line("short chords: heard after them", 1, "dB", -35.0, -12.0, 2.0),
    line("full mix: distance to perfect", 1, "dB", 0.5, 5.0, 0.3),
    line("voice alone: distance to perfect", 1, "dB", 0.5, 5.0, 0.3),
    line("tempo moves: clicks", 1, "dB", -80.0, -40.0, 2.0).target(-80.0),
    line("loop: clicks at the join", 1, "dB", -80.0, -40.0, 2.0).target(-80.0),
    line("loop: added to a note", 1, "dB", -70.0, -25.0, 2.0),
    line("loop: level at the join off by", 1, "dB", 0.3, 4.0, 0.1),
    line("same on both sides: apart", 2, "dB", -80.0, -30.0, 2.0),
    line("one side silent: heard there", 2, "dB", -60.0, -25.0, 2.0),
    line("notes under a kick: sides turn by", 2, "deg", 10.0, 60.0, 2.0),
    off("wide sound: mono sum louder by", 2, "dB", 0.3, 4.0, 0.1),
    off("pure note: louder by", 3, "dB", 0.1, 3.0, 0.05).target(0.1),
    off("noise: louder by", 3, "dB", 0.1, 3.0, 0.05).target(0.1),
    off("noise: worst band louder by", 3, "dB", 0.5, 4.0, 0.1),
    // Drums that keep their length change these two by up to 0.2 dB, and nobody hears that.
    off("full mix: louder by", 3, "dB", 0.25, 3.0, 0.1),
    off("full mix: highs louder by", 3, "dB", 0.25, 3.0, 0.1),
    line("0%: what differs from the track", 4, "dB", -80.0, -20.0, 2.0),
    line("0%: distance to the track", 4, "dB", 0.1, 3.0, 0.05),
    line("slowest grain, share of a block", 5, "%", 1.0, 12.0, 0.5).target(4.0),
    line("the same in silence", 5, "%", 1.0, 12.0, 0.5).target(4.0),
    line("the same in a fade-out", 5, "%", 1.0, 12.0, 0.5).target(4.0),
    line("memory reserved or freed, times", 5, "", 0.0, 1.0, 0.0).target(0.0),
    line("reach, each side", 6, "ms", 20.0, 100.0, 1.0).target(55.0),
    line("lead grains", 6, "", 2.0, 16.0, 0.0).target(8.0),
    line("lead, in sound", 6, "ms", 10.0, 120.0, 1.0),
    line("lead made at once, share of a block", 6, "%", 5.0, 80.0, 1.0),
];

pub fn find(name: &str) -> &'static Line {
    LINES.iter().find(|line| line.name == name).unwrap_or_else(|| panic!("no line is called {name}"))
}
