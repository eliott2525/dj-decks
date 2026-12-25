use crate::{AudioId, Grid, Key};
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

/// Who made a correction: a Mac, or a player. The number is chosen by chance when a device begins its own memory, so a
/// device that lost its memory gets another one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Device(pub u32);

/// The name of a correction. No two different ones have the same: a device remembers its largest count itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Stamp {
    /// One more than the largest count that the device has ever seen or used, for any song. So a correction always has a
    /// larger count than the ones that its maker had seen, without any clock.
    pub count: u64,
    pub by: Device,
}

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

    /// A deck can use it.
    pub fn possible(&self) -> bool {
        match self {
            What::Grid(Some(grid)) => grid.possible(),
            What::Key(Some(key)) => key.tonic < 12,
            _ => true,
        }
    }

    /// Any fixed order. It only decides when two different corrections have the same stamp, which must never happen.
    fn order(&self) -> (u8, u64, u64, u8) {
        match self {
            What::Found(_) => (0, 0, 0, 0),
            What::Grid(None) | What::Key(None) => (1, 0, 0, 0),
            What::Grid(Some(grid)) => (2, grid.bpm.to_bits(), grid.first.to_bits(), u8::from(grid.bar)),
            What::Key(Some(key)) => (2, u64::from(key.tonic), 0, u8::from(key.minor)),
        }
    }
}

/// One correction. It is never changed afterwards: a new one comes on top.
#[derive(Debug, Clone, PartialEq)]
pub struct Correction {
    pub id: AudioId,
    pub what: What,
    pub stamp: Stamp,
    /// The corrections of the same field that its maker saw, and that this one takes the place of: all [`Heads`] that it
    /// knew then. In order, each once.
    pub replaces: Vec<Stamp>,
    /// The number of the decoder of the device that made it (rule C8).
    pub decoder: u32,
}

/// A correction can take the place of this many others. More never happens in real life.
pub const MOST_REPLACED: usize = 16;

/// The corrections of one field of one song that no other one replaces, the one that counts first. There is always at
/// least one. More than one means that two devices didn't know of each other.
#[derive(Debug, Clone, PartialEq)]
pub struct Heads(Vec<Correction>);

impl Heads {
    /// The one that counts: the one with the largest stamp.
    pub fn first(&self) -> &Correction {
        &self.0[0]
    }

    pub fn all(&self) -> &[Correction] {
        &self.0
    }

    /// Two devices said different things, and neither knew of the other. The owner has to choose.
    pub fn disagree(&self) -> bool {
        self.0.iter().any(|one| one.what != self.0[0].what)
    }

    /// What a new correction of this field replaces.
    pub fn stamps(&self) -> Vec<Stamp> {
        let stamps: BTreeSet<Stamp> = self.0.iter().map(|one| one.stamp).collect();
        // The largest ones, when there are far too many.
        stamps.into_iter().rev().take(MOST_REPLACED).collect::<BTreeSet<_>>().into_iter().collect()
    }
}

/// What counts for each song and field. The order in which corrections come, and seeing one twice, change nothing.
pub fn settle<'a>(all: impl IntoIterator<Item = &'a Correction>) -> BTreeMap<(AudioId, Field), Heads> {
    let mut fields: BTreeMap<(AudioId, Field), Vec<&Correction>> = BTreeMap::new();
    for one in all {
        fields.entry((one.id, one.what.field())).or_default().push(one);
    }
    let settled = fields.into_iter().map(|(field, list)| {
        // A correction can't replace itself or a later one. Only damage could say so.
        let replaced = list.iter().flat_map(|one| one.replaces.iter().filter(|old| **old < one.stamp));
        let replaced: BTreeSet<Stamp> = replaced.copied().collect();
        let mut heads: Vec<Correction> =
            list.into_iter().filter(|one| !replaced.contains(&one.stamp)).cloned().collect();
        heads.sort_by_key(|one| Reverse((one.stamp, one.what.order(), one.replaces.clone(), one.decoder)));
        heads.dedup();
        (field, Heads(heads))
    });
    settled.collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stamp(count: u64, by: u32) -> Stamp {
        Stamp { count, by: Device(by) }
    }

    fn grid(id: u8, bpm: f64, own: Stamp, replaces: &[Stamp]) -> Correction {
        let what = What::Grid(Some(Grid { bpm, first: 0.1, bar: true }));
        Correction { id: AudioId([id; 16]), what, stamp: own, replaces: replaces.to_vec(), decoder: 1 }
    }

    #[test]
    fn the_largest_stamp_counts_in_any_order() {
        let all = [
            grid(1, 120.0, stamp(1, 1), &[]),
            grid(1, 121.0, stamp(2, 1), &[stamp(1, 1)]),
            grid(1, 122.0, stamp(2, 2), &[stamp(1, 1)]),
            grid(2, 99.0, stamp(9, 1), &[]),
        ];
        let settled = settle(&all);
        let first = &settled[&(AudioId([1; 16]), Field::Grid)];
        assert_eq!((first.first(), first.disagree()), (&all[2], true));
        assert_eq!(first.stamps(), [stamp(2, 1), stamp(2, 2)]);
        assert!(!settled[&(AudioId([2; 16]), Field::Grid)].disagree());
        assert_eq!(settle(all.iter().rev().chain(&all)), settled);
    }

    #[test]
    fn a_choice_of_the_owner_ends_the_disagreement() {
        let two = [grid(1, 120.0, stamp(1, 1), &[]), grid(1, 125.0, stamp(1, 2), &[])];
        let field = (two[0].id, Field::Grid);
        let old = &settle(&two)[&field];
        assert!(old.disagree());
        let choice = grid(1, 120.0, stamp(2, 1), &old.stamps());
        let all = [&two[0], &choice, &two[1]];
        let heads = &settle(all)[&field];
        assert_eq!((heads.all(), heads.disagree()), (&[choice][..], false));
    }

    #[test]
    fn the_same_word_twice_is_no_disagreement() {
        let two = [grid(1, 120.0, stamp(1, 1), &[]), grid(1, 120.0, stamp(1, 2), &[])];
        let heads = &settle(&two)[&(two[0].id, Field::Grid)];
        assert_eq!((heads.all().len(), heads.disagree()), (2, false));
    }

    #[test]
    fn a_key_and_a_grid_dont_replace_each_other() {
        let id = AudioId([1; 16]);
        let one = |what, count, replaces: &[Stamp]| Correction {
            id,
            what,
            stamp: stamp(count, 1),
            replaces: replaces.to_vec(),
            decoder: 1,
        };
        let key = one(What::Key(Some(Key::new(9, true))), 5, &[]);
        let forget = one(What::Found(Field::Key), 6, &[stamp(5, 1)]);
        let all = [grid(1, 120.0, stamp(1, 1), &[]), key, forget.clone()];
        let settled = settle(&all);
        assert_eq!(settled.len(), 2);
        assert_eq!(settled[&(id, Field::Key)].all(), [forget]);
    }

    #[test]
    fn wrong_stamps_never_leave_a_field_empty() {
        // One says that it replaces itself, and two have the same stamp.
        let own = stamp(3, 1);
        let all = [grid(1, 120.0, own, &[own]), grid(1, 130.0, own, &[stamp(4, 1)])];
        let settled = settle(&all);
        assert_eq!(settled[&(all[0].id, Field::Grid)].all().len(), 2);
        assert_eq!(settle(all.iter().rev()), settled);
    }
}
