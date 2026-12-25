//! Goes through a finished plan from its beginning to its end, and shows how everything stands at each moment.

use super::world::{Deck, World};
use super::{Failure, Plan, Step, Turn, What, Who};
use mixer_core::Channel;

/// What happens at one moment.
#[derive(Debug, Clone, Copy)]
pub enum Event<'a> {
    /// A player program begins, or ends.
    Begins(Channel),
    Ends(Channel),
    Fails(&'a Failure),
    /// Just before it is pressed.
    Press(Channel, &'a Step),
    /// Just before it is turned.
    Turn(&'a Turn),
    /// Nothing, but time goes by.
    Look,
}

impl Plan {
    /// Calls `see` at each event, and every 50 ms. The world is the one just before the event.
    pub fn follow(&self, mut see: impl FnMut(&World, Event)) {
        let mut events: Vec<(f64, u8, Event)> = Vec::new();
        for (on, lives) in Channel::ALL.into_iter().zip(&self.lives) {
            for life in lives {
                events.push((life.at, 1, Event::Begins(on)));
                events.push((life.until, 0, Event::Ends(on)));
                events.extend(life.steps.iter().map(|step| (step.at, 3, Event::Press(on, step))));
            }
        }
        events.extend(self.failures.iter().map(|f| (f.at, 2, Event::Fails(f))));
        events.extend(self.turns.iter().map(|turn| (turn.at, 4, Event::Turn(turn))));
        events.extend((0..(self.seconds * 20.0) as usize).map(|n| (n as f64 / 20.0, 5, Event::Look)));
        events.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));

        let mut world = World::default();
        let mut next = [0, 0];
        for (at, _, event) in events {
            world.go_to(at);
            see(&world, event);
            match event {
                Event::Begins(on) => {
                    let which = usize::from(on == Channel::B);
                    let song = self.lives[which][next[which]].first;
                    next[which] += 1;
                    world.decks[which] = Some(Deck::new(at, song, &self.songs[song]));
                }
                Event::Ends(on) => world.decks[usize::from(on == Channel::B)] = None,
                Event::Fails(failure) => {
                    if let What::Freeze(Who::Player(on)) = failure.what
                        && let Some(deck) = &mut world.decks[usize::from(on == Channel::B)]
                    {
                        deck.freeze(at, at + failure.lasts);
                    }
                    world.broken.push(failure.clone());
                }
                Event::Press(on, step) => world.press(at, on, step.what, &self.songs),
                Event::Turn(turn) => world.turn(turn.control, turn.value),
                Event::Look => {}
            }
        }
    }
}
