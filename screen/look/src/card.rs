//! Covers, and everything about one song: next to a list, and over the waveform.
use crate::{
    icons,
    parts::{clock, key_text},
    theme,
};
use deck_catalogue::{Cover, Key, Song, Square};
use deck_paint::{Align, Area, Paint, Picture, Style, area};
use std::sync::Arc;

/// How many unpacked covers are kept, and how many pixels they may have together. A list shows 11 of them.
const KEPT: usize = 64;
const PIXELS: usize = 8_000_000;

/// Keeps the pictures of covers that were drawn lately, so that each is unpacked once.
#[derive(Default)]
pub struct Covers {
    /// The one that was drawn last stands at the end. The square is kept too: as long as it is here, nothing else can have
    /// its address.
    kept: Vec<(Square, Picture)>,
}

impl Covers {
    /// Draws a cover, or the plain one with a note (rule N7).
    pub fn draw(&mut self, paint: &mut Paint, at: Area, square: Option<&Square>) {
        match square.and_then(|s| self.picture(s)) {
            Some(picture) => paint.picture(&picture, at),
            None => plain(paint, at),
        }
    }

    fn picture(&mut self, square: &Square) -> Option<Picture> {
        let same = |(s, _): &(Square, Picture)| s.side == square.side && Arc::ptr_eq(&s.rgba, &square.rgba);
        let entry = match self.kept.iter().rposition(same) {
            Some(i) => self.kept.remove(i),
            None => (square.clone(), Picture::new(square.side, square.side, &square.rgba)?),
        };
        let picture = entry.1.clone();
        self.kept.push(entry);
        let mut pixels = 0;
        let enough = self.kept.iter().rev().take(KEPT).take_while(|(s, _)| {
            pixels += usize::from(s.side) * usize::from(s.side);
            pixels <= PIXELS
        });
        let old = self.kept.len() - enough.count().max(1);
        self.kept.drain(..old);
        Some(picture)
    }
}

/// The cover of a song that has none.
fn plain(paint: &mut Paint, at: Area) {
    paint.rect(at, theme::RAISED_2);
    let side = (at.w.min(at.h) * 0.46).max(0.0);
    let (x, y) = at.middle();
    // On a big one the lines would be as thick as a finger.
    let wide = if side > 60.0 { 1.0 } else { icons::STROKE };
    paint.lines(&icons::NOTE, area(x - side / 2.0, y - side / 2.0, side, side), wide, theme::FAINT);
}

/// How the card is laid out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layout {
    /// On the right side of a list, 420 wide. The caller draws its own key under it.
    Beside,
    /// Over the waveform: everything between the top and the numbers, as wide as the screen.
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

/// Cover, BPM, key, title, artist, and the rows Length, Genre, Album and Added (rule L9). The space around them is part of
/// `at`. The caller fills the ground.
pub fn card(paint: &mut Paint, at: Area, layout: Layout, of: CardOf, covers: &mut Covers) {
    let CardOf { song, cover, with } = of;
    let beside = layout == Layout::Beside;
    let title = Style::new(if beside { 28.0 } else { 38.0 }, theme::INK).bold();
    let high = title.size * 1.16;
    let artist = Style::new(24.0, theme::QUIET);
    let names = |paint: &mut Paint, x: f32, y: f32, w: f32| {
        // A song always has a title. An empty one still keeps its line, so nothing moves up.
        let used = paint.paragraph(area(x, y, w, 2.0 * high), high, 2, Align::Left, title, &song.title).max(high);
        paint.words(area(x, y + used + 8.0, w, 27.6), Align::Left, artist, or_dash(&song.artist));
        y + used + 8.0 + 27.6
    };
    let fits = with.zip(song.key).is_some_and(|(a, b)| b.goes_with(a));
    let bpm = song.bpm.filter(|b| b.is_finite()).map_or("–".into(), |b| format!("{b:.1}"));
    let key = key_text(song.key);
    let number = |paint: &mut Paint, x: f32, y: f32, w: f32, name: &str, value: &str, colour| {
        paint.words(area(x, y, w, 19.0), Align::Left, Style::new(19.0, theme::QUIET), name);
        paint.words(area(x, y + 26.0, w, 46.0), Align::Left, Style::new(46.0, colour), value);
    };
    let key_colour = if fits { theme::GO } else { theme::INK };
    if beside {
        let (x, y, w) = (at.x + 20.0, at.y + 18.0, (at.w - 40.0).max(0.0));
        covers.draw(paint, area(x, y, 176.0, 176.0), cover.map(|c| &c.big));
        let (left, room) = (x + 200.0, (w - 200.0).max(0.0));
        number(paint, left, y, room, "BPM", &bpm, theme::INK);
        number(paint, left, y + 104.0, room, "Key", &key, key_colour);
        let y = names(paint, x, y + 188.0, w) + 12.0;
        facts(paint, area(x, y, w, 4.0 * 29.0), song);
    } else {
        let (x, y) = (at.x + 48.0, at.y + 28.0);
        covers.draw(paint, area(x, y, 320.0, 320.0), cover.map(|c| &c.big));
        let (left, right) = (x + 360.0, at.right() - 48.0);
        let y = names(paint, left, y, (right - left).max(0.0)) + 24.0;
        number(paint, left, y, 190.0, "BPM", &bpm, theme::INK);
        number(paint, left, y + 94.0, 190.0, "Key", &key, key_colour);
        facts(paint, area(left + 230.0, y, (right - left - 230.0).max(0.0), 4.0 * 33.0), song);
    }
}

fn facts(paint: &mut Paint, at: Area, song: &Song) {
    let length = if song.seconds > 0.0 { clock(song.seconds, false) } else { "–".into() };
    let added = song.added.map_or("–".into(), day);
    let all =
        [("Length", &*length), ("Genre", or_dash(&song.genre)), ("Album", or_dash(&song.album)), ("Added", &*added)];
    for (row, (name, value)) in at.rows(all.len(), 0.0).zip(all) {
        paint.rect(area(row.x, row.y, row.w, 1.0), theme::RAISED_2);
        let named = paint.words(row, Align::Left, Style::new(19.0, theme::QUIET), name);
        let (_, rest) = row.cut_left(named.w + 16.0);
        paint.words(rest, Align::Right, Style::new(21.0, theme::INK), value);
    }
}

/// What nobody knows is a dash (rule N8).
fn or_dash(text: &str) -> &str {
    if text.trim().is_empty() { "–" } else { text }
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
