//! Only one program can analyse, or write a stick, at the same moment (rule M4).

use crate::{Home, Problem};
use std::fs::{File, OpenOptions, TryLockError};
use std::path::Path;
use std::sync::Arc;

/// Holds the right to analyse or to write a stick. Dropping it gives it back. The system does that too when the program
/// dies.
#[derive(Debug)]
pub struct Busy(Arc<Lock>);

#[derive(Debug)]
pub(crate) struct Lock(File);

/// Closing the file isn't enough: a program that this one starts at the same moment has it open too, for a moment.
impl Drop for Lock {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

impl Home {
    /// Takes the right to analyse or to write a stick, or says at once that another program has it. The same [`Home`]
    /// can take it twice: [`Home::prepare`] takes it itself, also when the caller already has it.
    pub fn busy(&self) -> Result<Busy, Problem> {
        let mut held = self.busy.borrow_mut();
        if let Some(file) = held.upgrade() {
            return Ok(Busy(file));
        }
        let busy = take(&self.folder)?;
        *held = Arc::downgrade(&busy.0);
        Ok(busy)
    }
}

/// The same without a library, for going back to a backup.
pub(crate) fn take(folder: &Path) -> Result<Busy, Problem> {
    let file = lock_file(&folder.join("busy.lock"))?;
    match file.try_lock() {
        Ok(()) => Ok(Busy(Arc::new(Lock(file)))),
        Err(TryLockError::WouldBlock) => {
            Err(Problem("Another program is analysing or writing a stick now. Wait until it is finished.".into()))
        }
        Err(TryLockError::Error(err)) => Err(Problem(format!("The library can't be locked: {err}."))),
    }
}

/// The file is never deleted: two programs could then hold two different ones.
pub(crate) fn lock_file(path: &Path) -> Result<File, Problem> {
    let file = OpenOptions::new().create(true).truncate(false).write(true).open(path);
    file.map_err(|err| Problem(format!("{} can't be written: {err}.", path.display())))
}
