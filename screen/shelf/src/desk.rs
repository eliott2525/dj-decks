//! Questions that one thread answers, the newest first: the rows that were on the screen a moment ago matter less than
//! those that are there now.

use crate::shared::{guarded, thread};
use deck_catalogue::SongId;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};

/// More questions than this are never waiting. The oldest is forgotten.
const MOST: usize = 100;

#[derive(Default)]
struct State {
    waiting: Vec<SongId>,
    /// The thread is there, and it answers something now.
    runs: bool,
    works: bool,
    over: bool,
}

#[derive(Default)]
pub struct Desk {
    state: Mutex<State>,
    changed: Condvar,
}

impl Desk {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// `answer` is only used for the first question: it is the same for all.
    pub fn ask(self: &Arc<Self>, name: &str, song: SongId, answer: impl FnOnce() -> Box<dyn Fn(SongId) + Send>) {
        let mut state = self.state();
        state.waiting.retain(|other| *other != song);
        if state.waiting.len() >= MOST {
            state.waiting.remove(0);
        }
        state.waiting.push(song);
        if !state.runs && !state.over {
            let (desk, answer) = (self.clone(), answer());
            state.runs = thread(name, move || desk.work(&answer));
        }
        drop(state);
        self.changed.notify_one();
    }

    fn work(&self, answer: &dyn Fn(SongId)) {
        let mut state = self.state();
        while !state.over {
            let Some(song) = state.waiting.pop() else {
                state = self.changed.wait(state).unwrap_or_else(PoisonError::into_inner);
                continue;
            };
            state.works = true;
            drop(state);
            guarded(|| answer(song));
            state = self.state();
            state.works = false;
        }
    }

    pub fn quiet(&self) -> bool {
        let state = self.state();
        state.over || !state.works && state.waiting.is_empty()
    }

    pub fn end(&self) {
        self.state().over = true;
        self.changed.notify_all();
    }
}
