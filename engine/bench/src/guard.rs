//! Counts memory. Every program and test that uses the bench gets this counter in place of the usual one.

/// Runs `work` and panics if it reserved or freed memory **on this thread**, with how many times it did.
/// Other threads may do as they like. It can be used inside itself.
///
/// It counts while `work` runs and panics afterwards, because panicking inside the memory allocator isn't allowed.
/// With the environment variable `DECK_ABORT=1`, the program stops at the exact place instead, for a debugger.
pub fn forbid<T>(work: impl FnOnce() -> T) -> T {
    todo!()
}

/// Runs `work` and returns the most memory this thread held at once because of it, in bytes, on top of what it held
/// before. Memory that `work` returns or keeps counts.
pub fn peak<T>(work: impl FnOnce() -> T) -> (T, usize) {
    todo!()
}
