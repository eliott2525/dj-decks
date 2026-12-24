/// The board counts its own microseconds. This finds what they are on the clock of the player: the message that waited the
/// least in the last two seconds tells how far the two are apart. Those seconds are the board's. So when the player was
/// busy, and then reads a lot of old messages at once, it still knows how old they are.
#[derive(Debug, Clone)]
pub(crate) struct Clock {
    /// The smallest distance in each quarter of a second, with the number of that quarter.
    best: [Option<(u64, i64)>; PARTS],
}

const PARTS: usize = 8;
const PART: u64 = 250_000;

impl Clock {
    /// A message with the board's time `board` was read at `now`.
    pub fn new(now: u64, board: u64) -> Clock {
        let mut clock = Clock { best: [None; PARTS] };
        clock.heard(now, board);
        clock
    }

    pub fn heard(&mut self, now: u64, board: u64) {
        let (part, apart) = (board / PART, now as i64 - board as i64);
        let place = &mut self.best[(part % PARTS as u64) as usize];
        match place {
            Some((p, best)) if *p == part => *best = apart.min(*best),
            _ => *place = Some((part, apart)),
        }
    }

    /// How far the clocks are apart, when the last message has the board's time `board`.
    pub fn apart(&self, board: u64) -> i64 {
        let oldest = (board / PART).saturating_sub(PARTS as u64 - 1);
        self.best.iter().flatten().filter(|(part, _)| *part >= oldest).map(|(_, apart)| *apart).min().unwrap_or(0)
    }
}
