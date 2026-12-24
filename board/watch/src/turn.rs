//! Two contacts that close one after the other: A and B. Which one comes first says the direction.

/// What one look at the Browse knob showed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Click {
    Still,
    /// Clockwise, when A and B are wired as in the pin drawing.
    Forward,
    Back,
    /// Both contacts moved in the same look, so nobody knows the direction. It isn't guessed.
    BadStep,
}

/// The Browse knob: one click for each whole movement of A. At rest, B may be anywhere (ALPS, 4-1), so B is only looked at
/// while A moves. A that trembles on its way closes and opens with the same B, and that is no click.
#[derive(Debug, Clone)]
pub struct Knob {
    a: Steady,
    b: Steady,
    /// What B was when A closed. `None`: A is open, or nobody knows.
    when_closed: Option<bool>,
}

impl Knob {
    /// `true` is a closed contact.
    pub fn new(a: bool, b: bool) -> Knob {
        Knob { a: Steady::new(a), b: Steady::new(b), when_closed: None }
    }

    pub fn look(&mut self, a: bool, b: bool) -> Click {
        let (a_moved, b_moved) = (self.a.look(a), self.b.look(b));
        if !a_moved {
            return Click::Still;
        }
        let b = self.b.is;
        if self.a.is {
            self.when_closed = (!b_moved).then_some(b);
            return if b_moved { Click::BadStep } else { Click::Still };
        }
        match self.when_closed.take() {
            _ if b_moved => Click::BadStep,
            Some(false) if b => Click::Forward,
            Some(true) if !b => Click::Back,
            _ => Click::Still,
        }
    }
}

/// A contact that counts only what two looks in a row agree on.
#[derive(Debug, Clone)]
struct Steady {
    is: bool,
    last: bool,
}

impl Steady {
    fn new(is: bool) -> Steady {
        Steady { is, last: is }
    }

    fn look(&mut self, now: bool) -> bool {
        let moved = now == self.last && now != self.is;
        self.last = now;
        self.is ^= moved;
        moved
    }
}
