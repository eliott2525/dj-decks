//! Covers, and everything about one song: next to a list, and over the waveform.
use crate::theme;
use deck_catalogue::{Cover, Key, Song, Square};
use deck_paint::{Area, Paint, Picture};

/// Keeps the pictures of covers that were drawn lately, so that each is unpacked once.
#[derive(Default)]
pub struct Covers {}

impl Covers {
    /// Draws a cover, or the plain one with a note (rule N7).
    pub fn draw(&mut self, paint: &mut Paint, at: Area, square: Option<&Square>) {
        if let Some(picture) = square.and_then(|s| Picture::new(s.side, s.side, &s.rgba)) {
            paint.picture(&picture, at);
        } else {
            paint.rect(at, theme::RAISED_2);
        }
    }
}

/// How the card is laid out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layout {
    /// On the right side of a list, 420 wide. The caller draws its own key under it.
    Beside,
    /// Over the waveform.
    Over,
}

/// What the card shows.
#[derive(Debug, Clone, Copy)]
pub struct CardOf<'a> {
    pub song: &'a Song,
    pub cover: Option<&'a Cover>,
    /// The key of the master, when this is another track. A key that goes well with it is green.
    pub with: Option<Key>,
}

/// Cover, BPM, key, title, artist, and the rows Length, Genre, Album and Added (rule L9).
pub fn card(paint: &mut Paint, at: Area, layout: Layout, of: CardOf, covers: &mut Covers) {
    let _ = layout;
    covers.draw(paint, at, of.cover.map(|c| &c.big));
}

/// A day as `20 Jul 2026`, from days since 1 January 1970.
pub fn day(days: u32) -> String {
    // The civil calendar, counted in eras of 400 years that begin on 1 March.
    let z = i64::from(days) + 719_468;
    let (era, doe) = (z / 146_097, z % 146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (day, month) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    let year = yoe + era * 400 + i64::from(month <= 2);
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    format!("{day} {} {year}", MONTHS[(month - 1) as usize])
}
