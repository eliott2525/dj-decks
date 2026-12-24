use crate::{AudioId, Grid, Key};
use std::collections::BTreeMap;

/// Who made a correction: the Mac, or one of the players. Each has its own number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Device(pub u32);

/// The parts of a song that the owner can correct. Each one stands alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Field {
    Grid,
    Key,
}

/// What the owner said.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum What {
    /// These are the beats. `None`: this song has no steady beat.
    Grid(Option<Grid>),
    /// This is the key. `None`: this song has no key.
    Key(Option<Key>),
    /// Forget what I said about this, and use what the program finds.
    Found(Field),
}

impl What {
    pub fn field(&self) -> Field {
        match self {
            What::Grid(_) => Field::Grid,
            What::Key(_) => Field::Key,
            What::Found(field) => *field,
        }
    }
}

/// One correction. It is never changed afterwards: a new one comes on top.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Correction {
    pub id: AudioId,
    pub what: What,
    /// One more than the largest count that this device has seen, for any song. So a later correction on a device that
    /// knows the older one always wins, without any clock.
    pub count: u64,
    pub by: Device,
}

/// The count for the next correction of a device that knows all of these.
pub fn next_count<'a>(known: impl IntoIterator<Item = &'a Correction>) -> u64 {
    known.into_iter().map(|c| c.count).max().unwrap_or(0).saturating_add(1)
}

/// The correction that counts for each song and field: the one with the largest count, and with equal counts the one of
/// the device with the larger number. The order in which they come, and seeing one twice, change nothing. Two different
/// corrections must never have the same count and the same device. So a device has to remember its largest count itself:
/// what it finds on a stick can be older.
pub fn settle(all: impl IntoIterator<Item = Correction>) -> BTreeMap<(AudioId, Field), Correction> {
    let mut last: BTreeMap<(AudioId, Field), Correction> = BTreeMap::new();
    for new in all {
        let old = last.entry((new.id, new.what.field())).or_insert(new);
        if (new.count, new.by) > (old.count, old.by) {
            *old = new;
        }
    }
    last
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grid(id: u8, bpm: f64, count: u64, by: u32) -> Correction {
        let what = What::Grid(Some(Grid { bpm, first: 0.1, bar: true }));
        Correction { id: AudioId([id; 16]), what, count, by: Device(by) }
    }

    #[test]
    fn the_last_word_wins_in_any_order() {
        let all = [grid(1, 120.0, 1, 1), grid(1, 121.0, 2, 1), grid(1, 122.0, 2, 2), grid(2, 99.0, 9, 1)];
        let wanted = settle(all);
        assert_eq!(wanted[&(AudioId([1; 16]), Field::Grid)], all[2]);
        assert_eq!(wanted[&(AudioId([2; 16]), Field::Grid)], all[3]);
        let mut back = all.to_vec();
        back.reverse();
        back.extend(all);
        assert_eq!(settle(back), wanted);
        assert_eq!(next_count(&all), 10);
    }

    #[test]
    fn a_key_and_a_grid_dont_replace_each_other() {
        let id = AudioId([1; 16]);
        let key = Correction { id, what: What::Key(Some(Key::new(9, true))), count: 5, by: Device(1) };
        let forget = Correction { id, what: What::Found(Field::Key), count: 6, by: Device(1) };
        let all = settle([grid(1, 120.0, 1, 1), key, forget]);
        assert_eq!(all.len(), 2);
        assert_eq!(all[&(id, Field::Key)], forget);
    }
}
