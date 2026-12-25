//! In a program of its own, because the memory of the whole program counts.

use deck_sets::evening::chaos::How;
use deck_sets::evening::word::one;
use deck_sets::faults::Fault;
use deck_sets::judge::check;

#[test]
fn memory_that_grows_is_found() {
    let wrong = |fault| one(1, 120.0, How::Calm, fault, false).verdict.wrong();
    assert_eq!(wrong(None), Vec::<&str>::new());
    assert_eq!(wrong(Some(Fault::MemoryGrows)), [check::MEMORY]);
}
