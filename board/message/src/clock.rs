/// The board counts its own microseconds. This finds what they are on the clock of the player: the message that waited the
/// least in the last two seconds tells how far the two are apart. Those seconds are the board's.
///
/// That distance can become smaller at once, and larger only as slowly as two clocks can drift apart. So when the player was
/// busy, and then reads a lot of old messages, it still knows how old they are.
#[derive(Debug, Clone)]
pub(crate) struct Clock {
    /// The smallest distance in each quarter of a second, with the number of that quarter.
    best: [Option<(u64, i64)>; PARTS],
    /// How far they are apart, in nanoseconds, at this time of the board.
    apart: i64,
    board: u64,
}

const PARTS: usize = 8;
const PART: u64 = 250_000;

impl Clock {
    /// A message with the board's time `board` was read at `now`.
    pub fn new(now: u64, board: u64) -> Clock {
        let mut clock = Clock { best: [None; PARTS], apart: i64::MAX / 2, board };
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
        let oldest = part.saturating_sub(PARTS as u64 - 1);
        let least = self.best.iter().flatten().filter(|(part, _)| *part >= oldest).map(|b| b.1).min().unwrap_or(apart);
        // One nanosecond in each microsecond is a thousandth. Real clocks stay far below that.
        let drift = board.saturating_sub(self.board) as i64;
        self.apart = (least * 1_000).min(self.apart + drift);
        self.board = board;
    }

    /// How many microseconds the player's clock shows more than the board's.
    pub fn apart(&self) -> i64 {
        self.apart.div_euclid(1_000)
    }
}
