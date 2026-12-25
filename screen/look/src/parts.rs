//! Pieces that stand on the waveform screen and under a list.
use crate::{Scene, icons, theme};
use deck_catalogue::{Key, Source, SourceKind};
use deck_core::Status;
use deck_paint::{ABOVE, Align, Area, BELOW, Colour, Paint, Picture, Style, area};
use decks_wave::{Column, PER_SECOND, Wave};
use std::sync::Arc;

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

/// A key as DJs write it, `8A`. Unknown is `–`.
pub fn key_text(key: Option<Key>) -> String {
    key.map_or_else(
        || "–".into(),
        |key| {
            let (number, letter) = key.wheel();
            format!("{number}{letter}")
        },
    )
}

/// The key that is heard: without key lock, the tempo moves it by this many half tones, `8A+0.4` (rule W14).
pub fn key_heard(key: Option<Key>, status: &Status) -> String {
    let text = key_text(key);
    let moved = 12.0 * (1.0 + status.tempo).log2();
    if key.is_none() || status.key_lock || !moved.is_finite() || moved.abs() < 0.05 {
        return text;
    }
    format!("{text}{}{:.1}", if moved > 0.0 { '+' } else { '−' }, moved.abs())
}

/// What is written in the little box next to the tempo: how far the slider goes.
pub fn range_text(tempo: f64) -> &'static str {
    if tempo.abs() > 0.1005 { "±16" } else { "±10" }
}

/// What the screen says when the source has nothing to choose from (rules N1 to N6): one line, and a second one that can be
/// empty. `None` when there are songs.
pub fn source_says(source: &Source, songs: usize) -> Option<(String, String)> {
    let nothing = String::new;
    match source {
        Source::None => Some(("No USB stick".into(), nothing())),
        Source::Reading { kind, songs: found, .. } if songs == 0 => {
            let found = match found {
                0 => String::new(),
                1 => "1 song".into(),
                many => format!("{} songs", thousands(*many)),
            };
            Some((format!("Reading {}", what_it_is(*kind)), found))
        }
        Source::Ready { kind, .. } if songs == 0 => {
            let words = match kind {
                SourceKind::Prepared => "No music on this stick".into(),
                SourceKind::Folder => "No music in this folder".into(),
                SourceKind::Player(_) => format!("No music on {}", what_it_is(*kind)),
            };
            Some((words, nothing()))
        }
        Source::Gone { kind, .. } => {
            let words = match kind {
                SourceKind::Prepared => "The stick was pulled out".into(),
                SourceKind::Folder => "The folder is gone".into(),
                // Also when there was none from the start: only that player knows.
                SourceKind::Player(number) => format!("No stick in player {number}"),
            };
            Some((words, nothing()))
        }
        Source::Silent { kind, .. } => {
            let words = match kind {
                SourceKind::Player(number) => format!("Player {number} doesn’t answer"),
                SourceKind::Prepared => "The stick doesn’t answer".into(),
                SourceKind::Folder => "The folder doesn’t answer".into(),
            };
            Some((words, nothing()))
        }
        Source::Unreadable { kind, why, .. } => {
            let words = match kind {
                SourceKind::Prepared => "This stick can’t be read".into(),
                SourceKind::Folder => "This folder can’t be read".into(),
                SourceKind::Player(number) => format!("The stick in player {number} can’t be read"),
            };
            Some((words, why.clone()))
        }
        Source::Reading { .. } | Source::Ready { .. } => None,
    }
}

/// `the stick`, as it stands after `Reading`.
pub fn what_it_is(kind: SourceKind) -> String {
    match kind {
        SourceKind::Prepared => "the stick".into(),
        SourceKind::Folder => "the folder".into(),
        SourceKind::Player(number) => format!("the stick in player {number}"),
    }
}

/// `5,000`
pub fn thousands(many: usize) -> String {
    let digits = many.to_string();
    let mut text = String::new();
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            text.push(',');
        }
        text.push(digit);
    }
    text
}

/// The two sizes of a piece: on the waveform screen, and in the line under a list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Size {
    Big,
    Strip,
}

/// Where words of this size stand when a line of them fills a box: how far under the middle of the box.
fn under_middle(size: f32) -> f32 {
    (ABOVE - BELOW) / 2.0 * size
}

/// The box with the number of the player.
pub fn player_box(paint: &mut Paint, at: Area, size: Size, player: u8) {
    let (label, gap, number) = match size {
        Size::Big => (17.0, 8.0, 44.0),
        Size::Strip => (14.0, 5.0, 34.0),
    };
    paint.frame(at, 2.0, theme::LINE);
    let top = at.y + (at.h - label - gap - number) / 2.0;
    paint.words(area(at.x, top, at.w, label), Align::Middle, Style::new(label, theme::QUIET), "Player");
    let number_at = area(at.x, top + label + gap, at.w, number);
    paint.words(number_at, Align::Middle, Style::new(number, theme::INK), &player.to_string());
}

/// The box with the BPM that is heard. Orange, with `Master` on it, when others follow this player.
pub fn bpm_box(paint: &mut Paint, at: Area, size: Size, scene: &Scene) {
    struct Of {
        label: f32,
        label_at: (f32, f32),
        whole: f32,
        part: f32,
        /// From the right and from the bottom.
        from: (f32, f32),
        word: f32,
        /// Around the word `Master`.
        room: (f32, f32),
    }
    let of = match size {
        Size::Big => Of {
            label: 17.0,
            label_at: (10.0, 7.0),
            whole: 54.0,
            part: 34.0,
            from: (12.0, 8.0),
            word: 16.0,
            room: (9.0, 4.0),
        },
        Size::Strip => Of {
            label: 14.0,
            label_at: (7.0, 6.0),
            whole: 40.0,
            part: 25.0,
            from: (8.0, 5.0),
            word: 13.0,
            room: (6.0, 3.0),
        },
    };
    let master = scene.master();
    paint.frame(at, 2.0, if master { theme::MASTER } else { theme::LINE });
    let label = Style::new(of.label, theme::QUIET);
    paint.words(area(at.x + of.label_at.0, at.y + of.label_at.1, at.w, of.label), Align::Left, label, "BPM");
    if master {
        let style = Style::new(of.word, theme::MASTER_INK).bold();
        let wide = paint.width(style, "Master") + 2.0 * of.room.0;
        let word_at = area(at.right() - wide, at.y, wide, of.word + 2.0 * of.room.1);
        paint.rect(word_at, theme::MASTER);
        paint.words(word_at, Align::Middle, style, "Master");
    }
    let (whole, part) = bpm_text(scene.bpm());
    let big = Style::new(of.whole, if master { theme::MASTER } else { theme::INK });
    let small = Style { size: of.part, ..big };
    let x = at.right() - of.from.0 - paint.width(big, &whole) - paint.width(small, &part);
    let y = at.bottom() - of.from.1 - of.whole / 2.0 + under_middle(of.whole);
    let x = paint.text(x, y, big, &whole);
    paint.text(x, y, small, &part);
}

/// The tile at the top left: where the music comes from. Grey when nothing is there or it was pulled out (rule N3). For the
/// stick in the other player it has the number of that player in its corner, as on a CDJ.
pub fn source_tile(paint: &mut Paint, at: Area, source: &Source) {
    let (kind, there) = match source {
        Source::None => (SourceKind::Prepared, false),
        Source::Reading { kind, .. } | Source::Ready { kind, .. } => (*kind, true),
        Source::Gone { kind, .. } | Source::Silent { kind, .. } | Source::Unreadable { kind, .. } => (*kind, false),
    };
    let (icon, word) = match kind {
        SourceKind::Prepared | SourceKind::Player(_) => (&icons::USB, "USB"),
        SourceKind::Folder => (&icons::FOLDER, "Folder"),
    };
    let ink = if there { theme::INK } else { theme::FAINT };
    paint.rect(at, if there { theme::SOURCE } else { theme::RAISED_2 });
    let top = at.y + (at.h - 61.0) / 2.0;
    paint.lines(icon, area(at.x + (at.w - 36.0) / 2.0, top, 36.0, 36.0), icons::STROKE, ink);
    paint.words(area(at.x, top + 42.0, at.w, 19.0), Align::Middle, Style::new(19.0, ink), word);
    if let SourceKind::Player(number) = kind {
        let corner = area(at.x, at.y, 26.0, 30.0);
        paint.rect(corner, theme::GROUND);
        paint.words(corner, Align::Middle, Style::new(24.0, ink).bold(), &number.to_string());
    }
}

/// With less than this left, the time turns orange (rule W13).
pub const SOON: f64 = 30.0;

/// How much of the waveform is hidden where the sound of it isn't there yet (rule W18).
pub const NOT_READ: f32 = 0.75;
/// How high the low, middle and high notes stand against each other in the whole track.
const TALL: [f32; 3] = [1.25, 1.2, 0.9];
/// Below this, the loudest place doesn't fill the height: a track that is nearly silent looks silent.
const QUIETEST: f32 = 60.0;
/// So many columns are enough to say how loud one pixel is.
const LOOKS: usize = 64;

/// The whole track in one drawing. It keeps its sheet, so there is one of these for each place where it stands.
#[derive(Default)]
pub struct Whole {
    sheet: Option<Sheet>,
}

/// The waveform of the whole track, drawn once.
struct Sheet {
    /// What it was drawn from. It is held, so that another waveform can't get the same address.
    wave: Arc<Wave>,
    seconds: f64,
    size: (u16, u16),
    picture: Option<Picture>,
}

impl Whole {
    /// `Size::Big` has the minutes under it.
    pub fn draw(&mut self, paint: &mut Paint, at: Area, size: Size, scene: &Scene) {
        let top = at.y + 16.0;
        let low = at.bottom() - if size == Size::Big { 24.0 } else { 7.0 };
        let room = area(at.x, top, at.w, (low - top).max(1.0));
        let base = |from: f32, to: f32| area(from, low + 2.0, to - from, 4.0);
        let Some(on) = scene.deck.on.as_ref() else {
            self.sheet = None;
            paint.rect(base(at.x, at.right()), theme::LINE);
            return;
        };
        let rate = f64::from(on.rate.max(1));
        // A file that doesn't say how long it is grows while it is read.
        let seconds = if on.rate == 0 { 0.0 } else { on.frames.max(on.read) as f64 / rate };
        let x = |place: f64| {
            let part = if seconds > 0.0 { (place / rate / seconds).clamp(0.0, 1.0) } else { 0.0 };
            at.x + part as f32 * at.w
        };
        if let Some(picture) = on.wave.as_ref().and_then(|wave| self.sheet(paint, wave, seconds, room)) {
            paint.picture(&picture, room);
        }
        let status = &scene.deck.status;
        let now = x(scene.deck.place);
        paint.clip(at, |paint| {
            let loop_at = loop_shown(scene);
            if let Some(zone) = loop_at {
                let from = x(zone.start);
                let wide = (x(zone.end) - from).max(5.0);
                paint.rect(area(from, top, wide, room.h), theme::LOOP.cover(if zone.on { 0.55 } else { 0.3 }));
                paint.shape([(from - 7.0, at.y + 2.0), (from + 7.0, at.y + 2.0), (from, at.y + 13.0)], theme::LOOP);
            }
            // What wasn't read yet has a waveform when somebody prepared it. It is dark, and the line ends with the sound
            // (rule W18).
            let ends = on.ends().map_or(at.right(), |ends| x(ends as f64));
            paint.rect_smooth(area(at.x, top, now - at.x, room.h), theme::GROUND.cover(0.6));
            paint.rect_smooth(base(at.x, now), theme::FAINT);
            paint.rect_smooth(base(now, ends.max(now)), theme::INK);
            if ends < at.right() {
                let from = ends.max(now);
                paint.rect_smooth(area(from, top, at.right() - from, room.h), theme::GROUND.cover(NOT_READ));
                paint.rect_smooth(area(ends - 1.0, top, 2.0, low + 6.0 - top), theme::INK);
            }
            let cue = x(status.cue as f64);
            paint.shape([(cue - 8.0, at.y + 2.0), (cue + 8.0, at.y + 2.0), (cue, at.y + 14.0)], theme::CUE);
            if size == Size::Big {
                minutes(paint, at, low, seconds / (1.0 + status.tempo).max(0.01));
            }
            if let Some(ghost) = status.ghost {
                paint.rect_smooth(area(x(ghost) - 1.0, top, 2.0, room.h), theme::QUIET);
            }
            paint.rect_smooth(area(now - 2.0, top - 6.0, 4.0, room.h + 12.0), theme::HEAD);
        });
    }

    /// The sheet for this waveform. It is drawn again only when something that it shows has changed.
    fn sheet(&mut self, paint: &Paint, wave: &Arc<Wave>, seconds: f64, room: Area) -> Option<Picture> {
        let size = paint.pixels_of(room);
        let same = |s: &Sheet| Arc::ptr_eq(&s.wave, wave) && s.seconds == seconds && s.size == size;
        if !self.sheet.as_ref().is_some_and(same) {
            let picture = loud(&wave.columns, seconds, size);
            self.sheet = Some(Sheet { wave: wave.clone(), seconds, size, picture });
        }
        self.sheet.as_ref()?.picture.clone()
    }
}

/// Minutes that are left at a place, under the whole track. `seconds` is what all of it takes at this tempo, as the time
/// that is left counts too (rule W13). In a long file not each of them has room.
fn minutes(paint: &mut Paint, at: Area, low: f32, seconds: f64) {
    if !(seconds > 0.0 && seconds.is_finite()) {
        return;
    }
    let wide = |minutes: u32| f64::from(minutes) * 60.0 / seconds * f64::from(at.w);
    // In a file of many days, or one that says so, none has.
    let steps = [1, 2, 5, 10, 15, 30, 60, 120, 300, 600, 1200];
    let Some(step) = steps.into_iter().find(|m| wide(*m) >= 64.0) else { return };
    let style = Style::new(15.0, theme::QUIET);
    for i in 1..=(seconds / 60.0 / f64::from(step)) as u32 {
        let minutes = i * step;
        let x = at.right() - wide(minutes) as f32;
        // At the very start there is nothing to say.
        if x <= at.x {
            break;
        }
        paint.rect_smooth(area(x, low + 8.0, 2.0, 11.0), theme::QUIET);
        paint.words(area(x + 6.0, low + 7.5, 64.0, 15.0), Align::Left, style, &format!("-{minutes}:00"));
    }
}

/// How loud each place of the track is, one pixel wide for each. The loudest one fills the height, and what wasn't read
/// yet is empty (rule W7).
fn loud(columns: &[Column], seconds: f64, (wide, high): (u16, u16)) -> Option<Picture> {
    let all = seconds * f64::from(PER_SECOND);
    if columns.is_empty() || all.is_nan() || all <= 0.0 {
        return None;
    }
    let per = all / f64::from(wide);
    let heights: Vec<[f32; 3]> = (0..wide)
        .map(|x| {
            let from = (f64::from(x) * per) as usize;
            let to = ((f64::from(x) + 1.0) * per).ceil() as usize;
            let some = columns.get(from.min(columns.len())..to.min(columns.len())).unwrap_or(&[]);
            let (mut sum, mut many) = ([0.0_f32; 3], 0.0_f32);
            for c in some.iter().step_by((some.len() / LOOKS).max(1)) {
                for (sum, x) in sum.iter_mut().zip([c.low, c.mid, c.high]) {
                    *sum += f32::from(x) * f32::from(x);
                }
                many += 1.0;
            }
            std::array::from_fn(|i| (sum[i] / many.max(1.0)).sqrt() * TALL[i])
        })
        .collect();
    let most = heights.iter().flatten().fold(QUIETEST, |a, b| a.max(*b));
    let mut rgba = vec![0_u8; usize::from(wide) * usize::from(high) * 4];
    for (x, heights) in heights.iter().enumerate() {
        for (height, colour) in heights.iter().zip([theme::LOW, theme::MID, theme::HIGH]) {
            let mut left = height / most * f32::from(high);
            for y in (0..usize::from(high)).rev() {
                if left <= 0.0 {
                    break;
                }
                let i = (y * usize::from(wide) + x) * 4;
                if let Some(pixel) = rgba.get_mut(i..i + 4) {
                    cover(pixel, colour, left.min(1.0));
                }
                left -= 1.0;
            }
        }
    }
    Picture::new(wide, high, &rgba)
}

/// Puts a colour that covers a part of one pixel over what is there.
fn cover(pixel: &mut [u8], colour: Colour, part: f32) {
    let under = f32::from(pixel[3]) / 255.0 * (1.0 - part);
    let all = part + under;
    for (old, new) in pixel.iter_mut().zip([colour.r, colour.g, colour.b]) {
        *old = ((f32::from(new) * part + f32::from(*old) * under) / all + 0.5) as u8;
    }
    pixel[3] = (all * 255.0 + 0.5) as u8;
}

/// What a loop covers, in track frames.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Zone {
    pub start: f64,
    pub end: f64,
    /// It runs. Otherwise only Loop in was pressed, and this is what Loop out would make now (rule W6).
    pub on: bool,
    /// How long it is, when that is a number of beats.
    pub beats: Option<f64>,
}

/// The loop that is on, or the one that Loop out would make now.
pub fn loop_shown(scene: &Scene) -> Option<Zone> {
    let status = &scene.deck.status;
    let on = scene.deck.on.as_ref()?;
    if let Some(looping) = status.looping {
        let (start, end) = (looping.start as f64, looping.end());
        return (end > start).then_some(Zone { start, end, on: true, beats: status.loop_beats });
    }
    let mark = status.mark? as f64;
    let end = (on.frames > 0).then_some(on.frames);
    let place = scene.deck.place;
    let counted = on.bars.as_ref().filter(|_| status.quantize).and_then(|bars| {
        // As the engine does it: the whole number of beats that ends nearest to now, at least one, and no more than fit.
        let from = bars.beats.number(mark, end)?;
        let mut beats = (bars.beats.number(place, end)? - from - 0.5 - 1e-6).ceil().max(1.0);
        if let Some(end) = end {
            beats = beats.min((bars.beats.number(end as f64, Some(end))? - from + 1e-3).floor());
        }
        let to = bars.beats.place(from + beats, end)?;
        (beats >= 1.0).then_some(Zone { start: mark, end: to, on: false, beats: Some(beats) })
    });
    let plain = Zone { start: mark, end: place.max(mark), on: false, beats: None };
    let zone = counted.unwrap_or(plain);
    (zone.start.is_finite() && zone.end.is_finite()).then_some(zone)
}
