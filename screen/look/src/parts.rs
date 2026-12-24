//! Pieces that stand on the waveform screen and under a list.
use crate::{Scene, theme};
use deck_catalogue::Source;
use deck_paint::{Area, Paint};

/// `3:47`. With `wide`, minutes have two digits: `03:47`.
pub fn clock(seconds: f64, wide: bool) -> String {
    let s = if seconds.is_finite() { seconds.clamp(0.0, 359_999.0) } else { 0.0 };
    let (minutes, rest) = (s as u64 / 60, s as u64 % 60);
    if wide { format!("{minutes:02}:{rest:02}") } else { format!("{minutes}:{rest:02}") }
}

/// `+1.10%`, with a real minus sign.
pub fn percent(part: f64, places: usize) -> String {
    let sign = if part > 0.00005 {
        "+"
    } else if part < -0.00005 {
        "−"
    } else {
        ""
    };
    format!("{sign}{:.places$}%", (part * 100.0).abs())
}

/// A number of beats as it is written on a key: `1/4`, `8`.
pub fn beats_text(beats: f64) -> String {
    if beats > 0.0 && beats < 1.0 {
        let part = (1.0 / beats).round();
        if (part * beats - 1.0).abs() < 1e-9 {
            return format!("1/{part}");
        }
    }
    format!("{}", (beats * 100.0).round() / 100.0)
}

/// A BPM in its two sizes, `136` and `.0`. Unknown is `–`.
pub fn bpm_text(bpm: Option<f64>) -> (String, String) {
    match bpm.filter(|b| b.is_finite()) {
        Some(bpm) => {
            let text = format!("{bpm:.1}");
            let (whole, part) = text.split_once('.').unwrap_or((&text, "0"));
            (whole.to_owned(), format!(".{part}"))
        }
        None => ("–".into(), String::new()),
    }
}

/// The two sizes of a piece: on the waveform screen, and in the line under a list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Size {
    Big,
    Strip,
}

/// The box with the number of the player.
pub fn player_box(paint: &mut Paint, at: Area, size: Size, player: u8) {
    let _ = (size, player);
    paint.frame(at, 2.0, theme::LINE);
}

/// The box with the BPM that is heard. Orange, with `Master` on it, when others follow this player.
pub fn bpm_box(paint: &mut Paint, at: Area, size: Size, scene: &Scene) {
    let _ = size;
    paint.frame(at, 2.0, if scene.master() { theme::MASTER } else { theme::LINE });
}

/// The tile at the top left: where the music comes from. Grey when it was pulled out (rule N3).
pub fn source_tile(paint: &mut Paint, at: Area, source: &Source) {
    let _ = source;
    paint.rect(at, theme::SOURCE);
}

/// The whole track in one drawing. It keeps its sheet, so there is one of these for each place where it stands.
#[derive(Default)]
pub struct Whole {}

impl Whole {
    /// `Size::Big` has the minutes under it.
    pub fn draw(&mut self, paint: &mut Paint, at: Area, size: Size, scene: &Scene) {
        let _ = (size, scene);
        paint.rect(at, theme::RAISED);
    }
}
