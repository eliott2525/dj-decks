//! Runs the missing analyses on many songs at once.

use crate::{Analyser, Job, News};
use std::sync::atomic::AtomicBool;

/// Works on these songs, `threads` at once, and tells everything on the thread that called it. It returns soon after
/// `stop` becomes true, or when `tell` gives an error: then it gives that error.
pub fn run<E>(
    jobs: &[Job],
    analysers: &[&dyn Analyser],
    threads: usize,
    stop: &AtomicBool,
    tell: &mut dyn FnMut(News) -> Result<(), E>,
) -> Result<(), E> {
    let _ = (jobs, analysers, threads, stop, tell);
    todo!()
}
