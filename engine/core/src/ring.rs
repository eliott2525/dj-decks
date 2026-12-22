use crate::Press;

/// A press waiting in the deck's queue with its resolved execution frame.
#[derive(Debug)]
pub(crate) struct QueuedPress {
    pub press: Press,
    pub at: u64,
    pub heard: u64,
}

/// Fixed-capacity ring queue that never allocates or drops after creation.
#[derive(Debug)]
pub(crate) struct RingQueue<T> {
    slots: Box<[Option<T>]>,
    head: usize,
    len: usize,
}

impl<T> RingQueue<T> {
    pub fn with_capacity(cap: usize) -> RingQueue<T> {
        let mut slots = Vec::with_capacity(cap);
        for _ in 0..cap {
            slots.push(None);
        }
        RingQueue { slots: slots.into_boxed_slice(), head: 0, len: 0 }
    }

    pub fn capacity(&self) -> usize {
        self.slots.len()
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_full(&self) -> bool {
        self.len >= self.slots.len()
    }

    pub fn push(&mut self, item: T) -> Result<(), T> {
        let cap = self.slots.len();
        if cap == 0 || self.len >= cap {
            return Err(item);
        }
        let idx = (self.head + self.len) % cap;
        if let Some(slot) = self.slots.get_mut(idx) {
            *slot = Some(item);
            self.len += 1;
            Ok(())
        } else {
            Err(item)
        }
    }

    pub fn peek(&self) -> Option<&T> {
        if self.len == 0 {
            return None;
        }
        self.slots.get(self.head).and_then(Option::as_ref)
    }

    /// What waits, the first one first.
    pub fn iter(&self) -> impl Iterator<Item = &T> {
        (0..self.len).filter_map(|i| self.slots.get((self.head + i) % self.slots.len()).and_then(Option::as_ref))
    }

    pub fn pop(&mut self) -> Option<T> {
        let cap = self.slots.len();
        if cap == 0 || self.len == 0 {
            return None;
        }
        let item = self.slots.get_mut(self.head).and_then(Option::take);
        if item.is_some() {
            self.head = (self.head + 1) % cap;
            self.len -= 1;
        }
        item
    }
}
