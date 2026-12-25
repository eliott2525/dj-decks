use deck_catalogue::SongId;

/// Which of the three screens is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Screen {
    #[default]
    Wave,
    Browse,
    Search,
}

/// What is open on the waveform screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Open {
    #[default]
    Nothing,
    Loops,
    Jumps,
    Grid,
    Details,
}

/// What is on the screen, for a test. Words and colours come from [`Paint::said`](deck_paint::Paint::said).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Seen {
    pub screen: Screen,
    pub open: Open,
    /// Seconds of music across the waveform, when it has stopped growing or shrinking.
    pub width: f64,
    /// Which beat of 0 to 3 has the red mark.
    pub first: Option<u32>,
    pub list: ListSeen,
    pub question: Option<QuestionSeen>,
}

/// The list, also while the waveform is on.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ListSeen {
    /// The kind, as it is written on its key: `Track`, `Artist`, ...
    pub kind: String,
    /// The name that is open, or empty.
    pub name: String,
    /// It shows names to choose from.
    pub naming: bool,
    /// How many rows the whole list has.
    pub many: usize,
    /// The row that is chosen, and the first one on the screen, counted from 0.
    pub chosen: usize,
    pub top: usize,
    /// The song in the chosen row.
    pub song: Option<SongId>,
    /// What was typed.
    pub typed: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuestionSeen {
    pub song: SongId,
    /// `Load` is chosen, not `Cancel`.
    pub load: bool,
}
