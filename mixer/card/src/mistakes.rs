//! Everything that can be wrong and that we thought of, and which check finds it. `tests/mistakes.rs` compares this list with
//! what the pretended card really shows, for each mistake and each check on its own. A real card can still hide one.

use crate::checks::Id;
use crate::checks::Id::*;
use crate::person::{Monitor, Socket};
use crate::pretend::{Act, State};
use crate::{FOUR, RATE};

#[derive(Debug, Clone, Copy)]
pub struct Mistake {
    pub name: &'static str,
    /// Makes the mistake. It is called at the start, and each time that the person changed something.
    pub does: fn(&mut State),
    /// The checks that find it by measuring, also when the person doesn't look.
    pub found: &'static [Id],
    /// The check in which a person sees it who looks. Without `found`, that is the only way.
    pub seen: Option<Id>,
}

/// In the middle of a check: after the first 10 seconds, which don't count.
const LATER: u64 = 12 * RATE as u64;

fn once(s: &mut State, act: Act) {
    if s.frame == 0 {
        s.script.push((LATER, act));
    }
}

fn change(s: &mut State, how: impl Fn(Socket) -> Socket) {
    s.wires.iter_mut().for_each(|w| w.0 = how(w.0));
}

/// The plugs of two inputs are changed over, in every check.
fn inputs(s: &mut State, a: usize, b: usize) {
    for wire in &mut s.wires {
        wire.1 = if wire.1 == a {
            b
        } else if wire.1 == b {
            a
        } else {
            wire.1
        };
    }
}

fn broken(s: &mut State, input: usize) {
    s.wires.retain(|w| w.1 != input);
}

fn sides(s: &mut State, player: usize) {
    change(s, |x| match x {
        Socket::Player(p, side) if p == player => Socket::Player(p, 1 - side),
        x => x,
    });
}

fn first_cable(x: Socket) -> bool {
    matches!(x, Socket::Out(_) | Socket::Main(_) | Socket::Player(0, _))
}

const ALWAYS: &[Id] = &Id::ALL;
/// Every check that listens to the inputs.
const LISTEN: &[Id] = &[Card, Room, Mix, Phones, Leak, Mixer, PlayerA, PlayerB, PlayerGone, CardGone];
/// Every check with a cable.
const PLUGGED: &[Id] = &[Room, Mix, Phones, Leak, Mixer, PlayerA, PlayerB, PlayerGone, CardGone];
const CABLE_1: &[Id] = &[Room, Mix, Phones, Leak, Mixer, PlayerA, PlayerGone, CardGone];
const CABLE_2: &[Id] = &[Mix, Phones, Leak, Mixer, PlayerB, PlayerGone, CardGone];
const WIRE_3_4: &[Id] = &[Room, Mix, Phones, Leak, Mixer, PlayerB, PlayerGone, CardGone];
/// The headphones socket plays the same as the sockets B, so check 5 can't tell these two inputs apart.
const NOT_5: &[Id] = &[Room, Mix, Leak, Mixer, PlayerA, PlayerB, PlayerGone, CardGone];

const fn mistake(name: &'static str, found: &'static [Id], seen: Option<Id>, does: fn(&mut State)) -> Mistake {
    Mistake { name, does, found, seen }
}

pub const ALL: &[Mistake] = &[
    mistake("The card is dead", ALWAYS, None, |s| s.dead = true),
    mistake("The card was away for a moment", ALWAYS, None, |s| once(s, Act::Away(24_000))),
    mistake("The driver reports a gap", ALWAYS, None, |s| once(s, Act::Gap)),
    mistake("The card stood still for 60 ms, and nobody said so", ALWAYS, None, |s| once(s, Act::Pause(60_000_000))),
    mistake("INPUT 1 hums", LISTEN, None, |s| s.hum[0] = -70.0),
    mistake("INPUT 1 hisses", LISTEN, None, |s| s.floor[0] = -55.0),
    mistake("MONITOR on A", &[Phones, Leak, Mixer], Some(Eyes), |s| s.monitor = Monitor::A),
    mistake("MIX clearly away from its end", &[Mix], Some(Eyes), |s| s.mix = 0.0),
    mistake("MIX a little away from its end, 30 dB get through", &[Mix], Some(Eyes), |s| s.mix = s.mix.max(-30.0)),
    mistake("MIX almost at its end, 45 dB get through", &[], Some(Eyes), |s| s.mix = s.mix.max(-45.0)),
    mistake("MIX also reaches the sockets of the room", &[Leak], None, |s| s.dirty = true),
    mistake("MONO pressed", &[Mix, Leak], Some(Eyes), |s| s.mono = true),
    mistake("Left and right changed over at player A", &[PlayerA], None, |s| sides(s, 0)),
    mistake("Left and right changed over at player B", &[PlayerB], None, |s| sides(s, 1)),
    mistake("Cable 1 isn't in, or is broken", CABLE_1, None, |s| s.wires.retain(|w| !first_cable(w.0))),
    mistake("Cable 2 isn't in, or PHONES gives nothing", CABLE_2, None, |s| s.wires.retain(|w| first_cable(w.0))),
    mistake("Cable 1 in PLAYBACK OUTPUTS B in place of A", &[Room, Leak, Mixer], None, |s| {
        change(s, |x| match x {
            Socket::Out(n @ 1..=2) => Socket::Out(n + 2),
            x => x,
        });
    }),
    mistake("Cable 1 in MAIN OUT in place of PLAYBACK OUTPUTS A", &[Leak], None, |s| {
        change(s, |x| match x {
            Socket::Out(n @ 1..=2) => Socket::Main(n - 1),
            x => x,
        });
    }),
    mistake("Cable 2 in PLAYBACK OUTPUTS B in place of PHONES", &[Mix], None, |s| {
        change(s, |x| match x {
            Socket::Phones(side) => Socket::Out(3 + side),
            x => x,
        });
    }),
    mistake("INST on one input", &[Room, PlayerA], Some(Eyes), |s| s.inst[0] = true),
    mistake("INST on all four", &[Room, PlayerA, PlayerB], Some(Eyes), |s| s.inst = [true; FOUR]),
    mistake("PAD pressed on one input", &[Room], Some(Eyes), |s| s.pad[1] = 6.0),
    mistake("One GAIN knob turned up", &[Room], Some(Eyes), |s| s.gain[0] = 12.0),
    mistake("Two GAIN knobs so high that both sides are cut", &[Room, PlayerA], Some(Eyes), |s| {
        s.gain = [30.0, 30.0, 0.0, 0.0];
    }),
    mistake("All sides cut before the numbers are full", &[Room, PlayerA, PlayerB], Some(Eyes), |s| {
        (s.gain, s.cut) = ([25.0; FOUR], -3.0);
    }),
    mistake("PAD pressed on all four", &[], Some(Eyes), |s| s.pad = [6.0; FOUR]),
    mistake("+48 V on", &[], Some(Eyes), |s| s.phantom = true),
    mistake("One charger for both players", &[], Some(Eyes), |s| s.one_charger = true),
    mistake("A player whose own volume can still go up", &[], Some(PlayerA), |s| s.volume_not_highest = true),
    mistake("The wire to INPUT 1 is broken", CABLE_1, None, |s| broken(s, 1)),
    mistake("The wire to INPUT 2 is broken", CABLE_1, None, |s| broken(s, 2)),
    mistake("The wire to INPUT 3 is broken", WIRE_3_4, None, |s| broken(s, 3)),
    mistake("The wire to INPUT 4 is broken", WIRE_3_4, None, |s| broken(s, 4)),
    // Our mixer sends the same note to left and right, and checks 9 and 10 only ask which player it is.
    mistake("The plugs of INPUT 1 and 2 changed over", &[Room, Mix, Phones, Leak, PlayerA], None, |s| inputs(s, 1, 2)),
    mistake("The plugs of INPUT 3 and 4 changed over", &[Room, Mix, Phones, Leak, PlayerB], None, |s| inputs(s, 3, 4)),
    mistake("The plugs of INPUT 1 and 3 changed over", NOT_5, None, |s| inputs(s, 1, 3)),
    mistake("The plugs of INPUT 2 and 4 changed over", NOT_5, None, |s| inputs(s, 2, 4)),
    mistake("The plugs of INPUT 1 and 4 changed over", PLUGGED, None, |s| inputs(s, 1, 4)),
    mistake("The plugs of INPUT 2 and 3 changed over", PLUGGED, None, |s| inputs(s, 2, 3)),
    mistake("The card gives its inputs shifted by one", PLUGGED, None, |s| s.shifted = true),
    mistake("The card has outputs 1, 2 and 3, 4 changed over", &[Room, Mix, Phones, Leak, Mixer], None, |s| {
        s.pairs_swapped = true;
    }),
    mistake("The card comes back with two outputs", &[CardGone], None, |s| s.outs_later = 2),
    mistake("The volume controls of Linux move while the card is away", &[CardGone], None, |s| {
        s.volumes_later = vec![(0.0, vec!["Master 40%".into()])];
    }),
    mistake("Linux moves the volume controls 2 seconds after the card is back", &[CardGone], None, |s| {
        s.volumes_later = vec![(2.0, vec!["Master 40%".into()])];
    }),
    mistake("Another program takes the card while it is away", &[CardGone], None, |s| {
        s.refuses = Some("The outputs of hw:1,0 can't be opened. Another program may be using them".into());
    }),
];

impl Mistake {
    /// Its line in the table of `README.md`.
    pub fn line(&self) -> String {
        let found = self.found.iter().map(|id| id.name()).collect::<Vec<_>>().join(", ");
        let eyes = self.seen.map(|id| format!("by eye in {}", id.name()));
        let by = match (self.found.is_empty(), eyes) {
            (true, eyes) => format!("**No program.** Only {}", eyes.unwrap_or_default()),
            (false, Some(eyes)) => format!("{found}, and {eyes}"),
            (false, None) => found,
        };
        format!("| {} | {by} |", self.name)
    }
}
