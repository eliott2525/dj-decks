use crate::Colour;
use cosmic_text::{Attrs, Buffer, Family, FontSystem, Metrics, PlatformFallback, Shaping, Weight, Wrap, fontdb};
use std::{collections::HashMap, sync::Arc};
use vello_cpu::{Glyph, peniko::FontData};

const FAMILY: &str = "B612";
const REGULAR: &[u8] = include_bytes!("../fonts/B612-Regular.ttf");
const BOLD: &[u8] = include_bytes!("../fonts/B612-Bold.ttf");

/// How high the letters of B612 stand above their line, and how far they hang below it, against their size. The box of a
/// line is these two together, and words stand in the middle of a box as in a browser.
pub const ABOVE: f32 = 0.965;
pub const BELOW: f32 = 0.25;

/// How words look.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Style {
    /// The size of the letters, in steps of the panel.
    pub size: f32,
    pub bold: bool,
    pub colour: Colour,
    /// Extra room after each letter, against its size.
    pub spacing: f32,
}

impl Style {
    pub const fn new(size: f32, colour: Colour) -> Style {
        Style { size, bold: false, colour, spacing: 0.0 }
    }

    pub const fn bold(self) -> Style {
        Style { bold: true, ..self }
    }

    pub const fn colour(self, colour: Colour) -> Style {
        Style { colour, ..self }
    }

    pub const fn spacing(self, spacing: f32) -> Style {
        Style { spacing, ..self }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Align {
    #[default]
    Left,
    Middle,
    Right,
}

/// Letters of one font in a row.
pub(crate) struct Piece {
    pub font: FontData,
    pub glyphs: Vec<Glyph>,
}

/// One line of words, ready to draw at size 1.
pub(crate) struct Line {
    pub pieces: Vec<Piece>,
    /// Its width at size 1.
    pub wide: f32,
}

/// The font and the words that were set lately.
pub(crate) struct Words {
    fonts: FontSystem,
    lines: HashMap<(bool, u32), HashMap<Box<str>, Arc<Line>>>,
    kept: usize,
}

/// Letters are set at this size and drawn at any other: B612 has no other shapes for small sizes.
const SET: f32 = 64.0;
/// Lines that are kept. A screen shows fewer than a hundred. Clocks make new ones all the time.
const KEPT: usize = 4000;

/// All fonts of the computer, for the names that B612 has no letters for. Takes up to a second: call it on a thread of
/// its own, and give the result to [`Paint::add_fonts`](crate::Paint::add_fonts).
pub fn fonts_of_the_computer() -> MoreFonts {
    let mut db = own();
    db.load_system_fonts();
    MoreFonts(db)
}

/// What [`fonts_of_the_computer`] found.
pub struct MoreFonts(fontdb::Database);

fn own() -> fontdb::Database {
    let mut db = fontdb::Database::new();
    for font in [REGULAR, BOLD] {
        db.load_font_source(fontdb::Source::Binary(Arc::new(font)));
    }
    db
}

fn system(db: fontdb::Database) -> FontSystem {
    // The language decides how a Chinese sign looks when nothing else does. The same everywhere, so that pictures agree.
    FontSystem::new_with_locale_and_db_and_fallback("en-US".into(), db, PlatformFallback)
}

impl Words {
    pub fn new() -> Words {
        Words { fonts: system(own()), lines: HashMap::new(), kept: 0 }
    }

    pub fn add(&mut self, more: MoreFonts) {
        self.fonts = system(more.0);
        self.lines.clear();
        self.kept = 0;
    }

    fn buffer(&mut self, text: &str, style: Style, wide: Option<f32>) -> Buffer {
        let mut buffer = Buffer::new(&mut self.fonts, Metrics::new(SET, SET));
        buffer.set_wrap(if wide.is_some() { Wrap::WordOrGlyph } else { Wrap::None });
        buffer.set_size(wide, None);
        let weight = if style.bold { Weight::BOLD } else { Weight::NORMAL };
        let mut attrs = Attrs::new().family(Family::Name(FAMILY)).weight(weight);
        if style.spacing != 0.0 {
            attrs = attrs.letter_spacing(style.spacing);
        }
        buffer.set_text(text, &attrs, Shaping::Advanced, None);
        buffer.shape_until_scroll(&mut self.fonts, false);
        buffer
    }

    /// One line of words, whatever is in them: a new line in a name is a space.
    pub fn line(&mut self, text: &str, style: Style) -> Arc<Line> {
        let look = (style.bold, style.spacing.to_bits());
        if let Some(line) = self.lines.get(&look).and_then(|lines| lines.get(text)) {
            return line.clone();
        }
        let clean: String;
        let plain = if text.contains(char::is_control) {
            clean = text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
            &clean
        } else {
            text
        };
        let buffer = self.buffer(plain, style, None);
        let mut line = Line { pieces: Vec::new(), wide: 0.0 };
        let mut last = None;
        for run in buffer.layout_runs() {
            line.wide = line.wide.max(run.line_w / SET);
            for glyph in run.glyphs {
                if last != Some((glyph.font_id, glyph.font_weight)) {
                    let Some(font) = self.fonts.get_font(glyph.font_id, glyph.font_weight) else { continue };
                    last = Some((glyph.font_id, glyph.font_weight));
                    line.pieces.push(Piece { font: font.as_peniko(), glyphs: Vec::new() });
                }
                let x = (glyph.x + glyph.x_offset * glyph.font_size) / SET;
                let y = (glyph.y - glyph.y_offset * glyph.font_size) / SET;
                if let Some(piece) = line.pieces.last_mut() {
                    piece.glyphs.push(Glyph { id: u32::from(glyph.glyph_id), x, y });
                }
            }
        }
        if self.kept >= KEPT {
            self.lines.clear();
            self.kept = 0;
        }
        self.kept += 1;
        let line = Arc::new(line);
        self.lines.entry(look).or_default().insert(text.into(), line.clone());
        line
    }

    /// Cuts a text into at most `most` lines of this width. The last one ends in … when there was more.
    pub fn split(&mut self, text: &str, style: Style, wide: f32, most: usize) -> Vec<String> {
        let buffer = self.buffer(text, style, Some(wide / style.size * SET));
        let mut parts: Vec<String> = Vec::new();
        let mut rest = None;
        for run in buffer.layout_runs() {
            let from = run.glyphs.iter().map(|g| g.start).min().unwrap_or(0);
            let to = run.glyphs.iter().map(|g| g.end).max().unwrap_or(0);
            if parts.len() + 1 == most && rest.is_none() {
                rest = Some(run.text[from..].to_owned());
            }
            if parts.len() < most {
                parts.push(run.text[from..to].trim_end().to_owned());
            }
        }
        if let (Some(rest), Some(last)) = (rest, parts.last_mut()) {
            *last = self.cut(rest.trim_end(), style, wide);
        }
        parts
    }

    /// The text, or as much of its start as fits with … behind it.
    pub fn cut(&mut self, text: &str, style: Style, wide: f32) -> String {
        if self.line(text, style).wide * style.size <= wide + 0.01 {
            return text.to_owned();
        }
        let ends: Vec<usize> = text.char_indices().map(|(at, _)| at).collect();
        // The longest start that fits, found by halving.
        let (mut fits, mut not) = (0, ends.len());
        while fits + 1 < not {
            let middle = (fits + not) / 2;
            let part = format!("{}…", text[..ends[middle]].trim_end());
            if self.line(&part, style).wide * style.size <= wide {
                fits = middle;
            } else {
                not = middle;
            }
        }
        format!("{}…", text[..ends.get(fits).copied().unwrap_or(0)].trim_end())
    }
}
