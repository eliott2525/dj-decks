//! Times of blocks, in memory that doesn't grow: a run of an hour can have a hundred million blocks.

use deck_live::Nanos;
use serde_json::{Value, json};

/// Steps in each doubling of the time.
const STEPS: u64 = 128;
/// Longer than 18 minutes counts as that much.
const LONGEST: Nanos = (1 << 40) - 1;
const PLACES: usize = 34 * STEPS as usize;

/// Counts times in steps that grow with the time. Below 256 ns each has its own step. Above, a step is less than 0.8% of
/// the time, and a percentile is the upper end of its step: too long by less than 0.8%, and never too short. The slowest
/// time, the count and the mean are exact.
#[derive(Debug, Clone)]
pub struct Times {
    counts: Vec<u64>,
    count: u64,
    sum: u64,
    max: Nanos,
    /// The biggest part of its own length that a block took. 1 is late.
    max_share: f64,
    /// When the slowest block came, since the start.
    max_at: Nanos,
}

fn place(time: Nanos) -> usize {
    let time = time.min(LONGEST);
    let doublings = (63 - (time | 1).leading_zeros() as u64).saturating_sub(7);
    (doublings * STEPS + (time >> doublings)) as usize
}

/// The longest time that has this place.
fn upper(place: usize) -> Nanos {
    let place = place as u64;
    let doublings = (place / STEPS).saturating_sub(1);
    ((place - doublings * STEPS + 1) << doublings) - 1
}

impl Times {
    pub fn new() -> Times {
        Times { counts: ready_zeros(PLACES), count: 0, sum: 0, max: 0, max_share: 0.0, max_at: 0 }
    }

    /// A block that took `time` and lasts `length`, `at` nanoseconds after the start. It reserves no memory.
    pub fn add(&mut self, time: Nanos, length: f64, at: Nanos) {
        if let Some(count) = self.counts.get_mut(place(time)) {
            *count += 1;
        }
        self.count += 1;
        self.sum = self.sum.saturating_add(time);
        self.max_share = self.max_share.max(time as f64 / length.max(1.0));
        if time > self.max || self.count == 1 {
            (self.max, self.max_at) = (time, at);
        }
    }

    pub fn count(&self) -> u64 {
        self.count
    }

    pub fn max(&self) -> Nanos {
        self.max
    }

    pub fn max_at(&self) -> Nanos {
        self.max_at
    }

    /// The time that this part of all blocks doesn't go over.
    pub fn percentile(&self, part: f64) -> Nanos {
        let wanted = ((self.count as f64 * part).ceil() as u64).max(1);
        let mut seen = 0;
        for (place, count) in self.counts.iter().enumerate() {
            seen += count;
            if seen >= wanted {
                return upper(place).min(self.max);
            }
        }
        self.max
    }

    pub fn json(&self) -> serde_json::Map<String, Value> {
        let mean = self.sum as f64 / self.count.max(1) as f64;
        let mut map = serde_json::Map::new();
        for (name, value) in [
            ("blocks", json!(self.count)),
            ("mean_us", json!(rounded(mean / 1000.0))),
            ("p50_us", json!(micros(self.percentile(0.5)))),
            ("p99_us", json!(micros(self.percentile(0.99)))),
            ("p999_us", json!(micros(self.percentile(0.999)))),
            ("max_us", json!(micros(self.max))),
            ("max_percent", json!(rounded(self.max_share * 100.0))),
        ] {
            map.insert(name.into(), value);
        }
        map
    }
}

/// Zeros that are really in memory. Linux gives out memory only when it is written to, and that would cost time later.
pub fn ready_zeros<T: Copy + Default>(count: usize) -> Vec<T> {
    let mut list: Vec<T> = Vec::with_capacity(count);
    // One by one and hidden from the compiler, which would otherwise ask for memory that is already zero, and never touches it.
    for _ in 0..count {
        list.push(std::hint::black_box(T::default()));
    }
    list
}

pub fn micros(time: Nanos) -> f64 {
    rounded(time as f64 / 1000.0)
}

/// Three places after the point.
pub fn rounded(number: f64) -> f64 {
    if number.is_finite() { (number * 1000.0).round() / 1000.0 } else { 0.0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_follow_each_other_and_are_fine_enough() {
        let mut before = 0;
        for time in (0..100_000).chain((17..41).flat_map(|n| [(1 << n) - 1, 1 << n, (1 << n) + 1])) {
            let place = place(time);
            assert!(place == before || place == before + 1 || time > 100_000, "{time}");
            before = place;
            let (time, upper) = (time.min(LONGEST), upper(place));
            assert!(upper >= time && (upper - time) as f64 <= time as f64 * 0.008, "{time}: {upper}");
        }
        assert!(place(Nanos::MAX) < PLACES);
    }

    #[test]
    fn percentiles_and_the_slowest() {
        let mut times = Times::new();
        assert_eq!(times.percentile(0.5), 0);
        for i in 1..=1000 {
            times.add(i * 1000, 2_000_000.0, i);
        }
        for (part, want) in [(0.5, 500_000.0), (0.99, 990_000.0), (0.999, 999_000.0)] {
            let got = times.percentile(part) as f64;
            assert!((want..=want * 1.008).contains(&got), "{part}: {got}");
        }
        let json = times.json();
        assert_eq!((json["max_us"].as_f64(), json["mean_us"].as_f64()), (Some(1000.0), Some(500.5)));
        assert_eq!((json["max_percent"].as_f64(), times.max_at()), (Some(50.0), 1000));
    }
}
