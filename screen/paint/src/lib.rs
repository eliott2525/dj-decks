//! Draws the screen on the processor: rectangles, shapes, words and pictures, in steps of the panel. The same call gives
//! the same pixels on a Mac, on a Raspberry Pi and in a test. The rules are in `../SPEC.md`.
//!
//! A picture is first a list of what is on it. When the list is the same as the one before, nothing is filled in again. A
//! test can read the list: [`Paint::said`] gives every word on the screen with its place.
#![forbid(unsafe_code)]

mod area;
mod mirror;
mod text;

pub use area::{Area, Colour, area};
pub use mirror::Lines;
pub use text::{ABOVE, Align, BELOW, MoreFonts, Style, fonts_of_the_computer};

use std::{hash::Hasher, ops::Range, sync::Arc};
use vello_cpu::{
    Image, ImageSource, Pixmap, RasterizerSettings, RenderContext, Resources, TargetInit,
    color::{AlphaColor, PremulRgba8, Srgb},
    kurbo::{Affine, BezPath, Cap, Join, Point, Rect, Stroke},
    peniko::{ImageQuality, ImageSampler},
};

/// The screen in steps of the panel.
pub const WIDE: f32 = 1280.0;
pub const HIGH: f32 = 720.0;

/// A picture that can be drawn: a cover, or a drawing that rarely changes.
#[derive(Clone)]
pub struct Picture {
    map: Arc<Pixmap>,
    number: u64,
}

impl std::fmt::Debug for Picture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Picture({} x {})", self.wide(), self.high())
    }
}

impl PartialEq for Picture {
    fn eq(&self, other: &Picture) -> bool {
        self.number == other.number
    }
}

impl Picture {
    /// From rows of red, green, blue and cover, without gaps. `None` when the size is wrong.
    pub fn new(wide: u16, high: u16, rgba: &[u8]) -> Option<Picture> {
        if wide == 0 || high == 0 || rgba.len() != usize::from(wide) * usize::from(high) * 4 {
            return None;
        }
        let part = |x: u8, a: u8| ((u16::from(x) * u16::from(a) + 127) / 255) as u8;
        let mut map = Pixmap::new(wide, high);
        for (to, &[r, g, b, a]) in map.data_mut().iter_mut().zip(rgba.as_chunks::<4>().0) {
            *to = PremulRgba8 { r: part(r, a), g: part(g, a), b: part(b, a), a };
        }
        map.recompute_may_have_transparency();
        Some(Picture::of(map))
    }

    fn of(map: Pixmap) -> Picture {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        Picture { map: Arc::new(map), number: NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed) }
    }

    pub fn wide(&self) -> u16 {
        self.map.width()
    }

    pub fn high(&self) -> u16 {
        self.map.height()
    }
}

/// One thing on the picture.
#[derive(Clone)]
enum Mark {
    Rect {
        at: Area,
        colour: Colour,
        snap: bool,
    },
    /// Corners in `points`. The inside is filled.
    Shape {
        points: Range<usize>,
        colour: Colour,
    },
    /// Lines through a grid of 24 steps, as an SVG path: an icon.
    Lines {
        path: Arc<BezPath>,
        at: Area,
        wide: f32,
        colour: Colour,
    },
    Words {
        line: Arc<text::Line>,
        said: usize,
    },
    Picture {
        picture: Picture,
        at: Area,
    },
    Clip(Area),
    Unclip,
}

/// Words on the picture, for a test.
#[derive(Debug, Clone, PartialEq)]
pub struct Said {
    pub text: String,
    /// The box of the line: as wide as the words, and as high as the font.
    pub at: Area,
    pub style: Style,
}

/// Mixes numbers into one, for telling two pictures apart.
#[derive(Default, Clone, Copy)]
struct Sum(u64);

impl Hasher for Sum {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        for part in bytes.chunks(8) {
            let mut eight = [0; 8];
            eight[..part.len()].copy_from_slice(part);
            self.write_u64(u64::from_le_bytes(eight));
        }
    }

    fn write_u64(&mut self, x: u64) {
        self.0 = (self.0.rotate_left(23) ^ x).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    }
}

impl Sum {
    fn floats(&mut self, all: &[f32]) {
        for x in all {
            self.write_u64(u64::from(x.to_bits()));
        }
    }

    fn area(&mut self, at: Area) {
        self.floats(&[at.x, at.y, at.w, at.h]);
    }

    fn colour(&mut self, c: Colour) {
        self.write_u64(u64::from(c.rgb()) << 8 | u64::from(c.a));
    }
}

/// The painter. It is made once and draws every picture.
pub struct Paint {
    wide: f32,
    high: f32,
    scale: f32,
    words: text::Words,
    marks: Vec<Mark>,
    points: Vec<Point>,
    /// Waveforms, which stand under everything else, and their corners.
    mirrored: Vec<mirror::Mirrored>,
    corners: Vec<(f32, f32)>,
    mirror: mirror::Mirror,
    said: Vec<Said>,
    sum: Sum,
    /// Where 0, 0 is now.
    from: (f32, f32),
    /// The sum of the picture that `map` holds.
    drawn: Option<u64>,
    ctx: RenderContext,
    res: Resources,
    map: Pixmap,
}

fn paint_of(c: Colour) -> AlphaColor<Srgb> {
    AlphaColor::from_rgba8(c.r, c.g, c.b, c.a)
}

fn pixels(steps: f32, scale: f32) -> u16 {
    (steps * scale).round().clamp(1.0, 16_000.0) as u16
}

impl Paint {
    /// A picture of `wide` by `high` steps, with `scale` pixels for one step. The screen alone is [`WIDE`] by [`HIGH`].
    pub fn new(wide: f32, high: f32, scale: f32) -> Paint {
        let (w, h) = (pixels(wide, scale), pixels(high, scale));
        Paint {
            wide,
            high,
            scale,
            words: text::Words::new(),
            marks: Vec::new(),
            points: Vec::new(),
            mirrored: Vec::new(),
            corners: Vec::new(),
            mirror: mirror::Mirror::default(),
            said: Vec::new(),
            sum: Sum::default(),
            from: (0.0, 0.0),
            drawn: None,
            ctx: RenderContext::new(w, h),
            res: Resources::new(),
            map: Pixmap::new(w, h),
        }
    }

    /// Another size of the picture or of its pixels.
    pub fn resize(&mut self, wide: f32, high: f32, scale: f32) {
        if (wide, high, scale) == (self.wide, self.high, self.scale) {
            return;
        }
        (self.wide, self.high, self.scale) = (wide, high, scale);
        let (w, h) = (pixels(wide, scale), pixels(high, scale));
        self.ctx = RenderContext::new(w, h);
        self.map = Pixmap::new(w, h);
        self.drawn = None;
    }

    /// Letters for names in other alphabets.
    pub fn add_fonts(&mut self, more: MoreFonts) {
        self.words.add(more);
        self.res = Resources::new();
        self.drawn = None;
    }

    pub fn scale(&self) -> f32 {
        self.scale
    }

    /// Begins a new picture, without anything on it.
    pub fn begin(&mut self) {
        self.marks.clear();
        self.points.clear();
        self.mirrored.clear();
        self.corners.clear();
        self.said.clear();
        self.sum = Sum::default();
    }

    /// Everything that `inside` draws stands this much further to the right and down.
    pub fn moved<R>(&mut self, x: f32, y: f32, inside: impl FnOnce(&mut Paint) -> R) -> R {
        let from = self.from;
        self.from = (from.0 + x, from.1 + y);
        let result = inside(self);
        self.from = from;
        result
    }

    fn place(&self, at: Area) -> Area {
        area(at.x + self.from.0, at.y + self.from.1, at.w, at.h)
    }

    /// A filled rectangle. Its edges fall between two pixels, so they are sharp.
    pub fn rect(&mut self, at: Area, colour: Colour) {
        self.fill(at, colour, true);
    }

    /// A filled rectangle at its exact place, for things that move slowly.
    pub fn rect_smooth(&mut self, at: Area, colour: Colour) {
        self.fill(at, colour, false);
    }

    fn fill(&mut self, at: Area, colour: Colour, snap: bool) {
        if at.w <= 0.0 || at.h <= 0.0 || colour.a == 0 {
            return;
        }
        let at = self.place(at);
        self.sum.write_u64(1 + u64::from(snap));
        self.sum.area(at);
        self.sum.colour(colour);
        self.marks.push(Mark::Rect { at, colour, snap });
    }

    /// A frame along the inside of the edge.
    pub fn frame(&mut self, at: Area, wide: f32, colour: Colour) {
        self.rect(area(at.x, at.y, at.w, wide), colour);
        self.rect(area(at.x, at.bottom() - wide, at.w, wide), colour);
        self.rect(area(at.x, at.y + wide, wide, at.h - 2.0 * wide), colour);
        self.rect(area(at.right() - wide, at.y + wide, wide, at.h - 2.0 * wide), colour);
    }

    /// Fills the inside of these corners.
    pub fn shape(&mut self, corners: impl IntoIterator<Item = (f32, f32)>, colour: Colour) {
        let from = self.points.len();
        self.sum.write_u64(3);
        self.sum.colour(colour);
        for (x, y) in corners {
            let (x, y) = (x + self.from.0, y + self.from.1);
            self.sum.floats(&[x, y]);
            self.points.push(Point::new(f64::from(x), f64::from(y)));
        }
        let points = from..self.points.len();
        if points.len() < 3 {
            self.points.truncate(from);
            return;
        }
        self.marks.push(Mark::Shape { points, colour });
    }

    /// A waveform: a rectangle of `ground`, and in it what lies between lines and their mirror images around its middle, each
    /// over the ones before. It is much faster than shapes. **It stands under everything else on the picture**, also under
    /// what was drawn before it: so nothing else may cover this place.
    pub fn mirrored(&mut self, at: Area, ground: Colour, inside: impl FnOnce(&mut Lines)) {
        let from = self.corners.len();
        let mut lines = Lines { corners: &mut self.corners, lines: Vec::new(), from: self.from.0 };
        inside(&mut lines);
        let lines = lines.lines;
        let at = self.place(at);
        self.sum.write_u64(9);
        self.sum.area(at);
        self.sum.colour(ground);
        for (range, colour) in &lines {
            self.sum.write_u64(range.len() as u64);
            self.sum.colour(*colour);
        }
        for (x, y) in &self.corners[from..] {
            self.sum.write_u64(u64::from(x.to_bits()) << 32 | u64::from(y.to_bits()));
        }
        self.mirrored.push(mirror::Mirrored { at, ground, lines });
    }

    /// An icon: lines of `wide` steps in a drawing of 24 by 24 steps that fills `at`.
    pub fn lines(&mut self, icon: &Icon, at: Area, wide: f32, colour: Colour) {
        let at = self.place(at);
        self.sum.write_u64(4);
        self.sum.write_u64(Arc::as_ptr(&icon.0) as u64);
        self.sum.area(at);
        self.sum.floats(&[wide]);
        self.sum.colour(colour);
        self.marks.push(Mark::Lines { path: icon.0.clone(), at, wide, colour });
    }

    /// A picture, stretched to this place.
    pub fn picture(&mut self, picture: &Picture, at: Area) {
        let at = self.place(at);
        self.sum.write_u64(5);
        self.sum.write_u64(picture.number);
        self.sum.area(at);
        self.marks.push(Mark::Picture { picture: picture.clone(), at });
    }

    /// Everything that `inside` draws stops at the edge of `at`.
    pub fn clip<R>(&mut self, at: Area, inside: impl FnOnce(&mut Paint) -> R) -> R {
        let at = self.place(at);
        self.sum.write_u64(6);
        self.sum.area(at);
        self.marks.push(Mark::Clip(at));
        let result = inside(self);
        self.sum.write_u64(7);
        self.marks.push(Mark::Unclip);
        result
    }

    /// How wide these words are in one line.
    pub fn width(&mut self, style: Style, text: &str) -> f32 {
        self.words.line(text, style).wide * style.size
    }

    /// Words from `x` on, standing on the line `y`. Gives back where they end.
    pub fn text(&mut self, x: f32, y: f32, style: Style, text: &str) -> f32 {
        let line = self.words.line(text, style);
        let wide = line.wide * style.size;
        if text.is_empty() {
            return x;
        }
        let place = self.place(area(x, y, 0.0, 0.0));
        self.sum.write_u64(8);
        self.sum.write(text.as_bytes());
        self.sum.floats(&[place.x, place.y, style.size, style.spacing]);
        self.sum.write_u64(u64::from(style.bold));
        self.sum.colour(style.colour);
        let at = area(place.x, place.y - ABOVE * style.size, wide, (ABOVE + BELOW) * style.size);
        self.marks.push(Mark::Words { line, said: self.said.len() });
        self.said.push(Said { text: text.to_owned(), at, style });
        x + wide
    }

    /// One line of words in a box: in the middle of its height, as in a browser, and cut with … when they are too wide.
    /// Gives back the box of the words.
    pub fn words(&mut self, at: Area, align: Align, style: Style, text: &str) -> Area {
        let cut;
        let text = if self.width(style, text) > at.w + 0.5 {
            cut = self.words.cut(text, style, at.w);
            &cut
        } else {
            text
        };
        let wide = self.width(style, text);
        let x = match align {
            Align::Left => at.x,
            Align::Middle => at.x + (at.w - wide) / 2.0,
            Align::Right => at.right() - wide,
        };
        let top = at.y + (at.h - (ABOVE + BELOW) * style.size) / 2.0;
        self.text(x, top + ABOVE * style.size, style, text);
        area(x, top, wide, (ABOVE + BELOW) * style.size)
    }

    /// Words over at most `most` lines, each `high` steps high, from the top of `at`. Gives back how high they are together.
    pub fn paragraph(&mut self, at: Area, high: f32, most: usize, align: Align, style: Style, text: &str) -> f32 {
        let lines = self.words.split(text, style, at.w, most);
        for (i, line) in lines.iter().enumerate() {
            self.words(area(at.x, at.y + i as f32 * high, at.w, high), align, style, line);
        }
        lines.len() as f32 * high
    }

    /// Every word on the picture so far, in the order it was drawn. Words that something covers later are here too.
    pub fn said(&self) -> &[Said] {
        &self.said
    }

    /// The colour of the topmost filled rectangle at a place, for a test.
    pub fn colour_at(&self, x: f32, y: f32) -> Option<Colour> {
        let marks = self.marks.iter().rev().find_map(|mark| match mark {
            Mark::Rect { at, colour, .. } if at.has(x, y) => Some(*colour),
            _ => None,
        });
        marks.or_else(|| self.mirrored.iter().rev().find(|m| m.at.has(x, y)).map(|m| m.ground))
    }

    /// Fills the picture in, when anything on it has changed since the last one. Says whether it has.
    pub fn finish(&mut self) -> bool {
        if self.drawn == Some(self.sum.0) {
            return false;
        }
        self.drawn = Some(self.sum.0);
        let scale = self.scale;
        play(&mut self.ctx, &mut self.res, &self.marks, &self.points, &self.said, scale);
        self.ctx.flush();
        if self.mirrored.is_empty() {
            self.ctx.render(&mut self.map, &mut self.res);
            return true;
        }
        let wide = usize::from(self.map.width());
        // The four parts of a pixel lie next to each other in memory, so they are bytes as well.
        let (pixels, _) = self.map.data_as_u8_slice_mut().as_chunks_mut::<4>();
        pixels.fill([0; 4]);
        for what in &self.mirrored {
            self.mirror.draw(what, &self.corners, scale, pixels, wide);
        }
        let over = RasterizerSettings { target_init: TargetInit::SrcOver, ..Default::default() };
        self.ctx.render_with(&mut self.map, &mut self.res, over);
        true
    }

    /// The picture that [`Paint::finish`] made: rows of red, green, blue and cover, without gaps, from the top.
    pub fn pixels(&self) -> &[u8] {
        self.map.data_as_u8_slice()
    }

    /// How many pixels a picture needs to stand at this place without being stretched.
    pub fn pixels_of(&self, at: Area) -> (u16, u16) {
        let at = self.place(at);
        let size = |from: f32, to: f32| {
            let k = f64::from(self.scale);
            ((f64::from(to) * k).round() - (f64::from(from) * k).round()).clamp(1.0, 16_000.0) as u16
        };
        (size(at.x, at.right()), size(at.y, at.bottom()))
    }

    /// The size of the picture in pixels.
    pub fn size(&self) -> (usize, usize) {
        (usize::from(self.map.width()), usize::from(self.map.height()))
    }

    /// Draws something once and keeps it as a picture, for what rarely changes. `inside` draws from 0, 0 to `wide`, `high`.
    /// It is as sharp as the rest when it is drawn back at the same size.
    pub fn sheet(&mut self, wide: f32, high: f32, inside: impl FnOnce(&mut Paint)) -> Picture {
        let keep = (std::mem::take(&mut self.marks), std::mem::take(&mut self.points), std::mem::take(&mut self.said));
        let (mirrored, corners) = (self.mirrored.len(), self.corners.len());
        let (sum, from) = (self.sum, std::mem::take(&mut self.from));
        inside(self);
        let (w, h) = (pixels(wide, self.scale), pixels(high, self.scale));
        let mut ctx = RenderContext::new(w, h);
        let mut map = Pixmap::new(w, h);
        play(&mut ctx, &mut self.res, &self.marks, &self.points, &self.said, self.scale);
        ctx.flush();
        ctx.render(&mut map, &mut self.res);
        map.recompute_may_have_transparency();
        (self.marks, self.points, self.said) = keep;
        // A waveform has no place in a sheet.
        self.mirrored.truncate(mirrored);
        self.corners.truncate(corners);
        (self.sum, self.from) = (sum, from);
        Picture::of(map)
    }
}

/// A drawing of lines in 24 by 24 steps.
#[derive(Clone)]
pub struct Icon(Arc<BezPath>);

impl Icon {
    /// From the path of an SVG. `None` when it isn't one.
    pub fn new(path: &str) -> Option<Icon> {
        BezPath::from_svg(path).ok().map(|path| Icon(Arc::new(path)))
    }
}

/// Puts the list on the canvas of vello, in pixels.
fn play(ctx: &mut RenderContext, res: &mut Resources, marks: &[Mark], points: &[Point], said: &[Said], scale: f32) {
    let k = f64::from(scale);
    let rect = |at: Area| {
        let edge = |x: f32| f64::from(x) * k;
        Rect::new(edge(at.x), edge(at.y), edge(at.right()), edge(at.bottom()))
    };
    let sharp = |at: Area| {
        let r = rect(at);
        let (x0, y0) = (r.x0.round(), r.y0.round());
        // Never nothing: a thin line stays one pixel.
        Rect::new(x0, y0, r.x1.round().max(x0 + 1.0), r.y1.round().max(y0 + 1.0))
    };
    ctx.reset();
    for mark in marks {
        match mark {
            Mark::Rect { at, colour, snap } => {
                ctx.set_paint(paint_of(*colour));
                ctx.fill_rect(&if *snap { sharp(*at) } else { rect(*at) });
            }
            Mark::Shape { points: range, colour } => {
                let mut path = BezPath::new();
                for (i, p) in points[range.clone()].iter().enumerate() {
                    let p = Point::new(p.x * k, p.y * k);
                    if i == 0 { path.move_to(p) } else { path.line_to(p) }
                }
                path.close_path();
                ctx.set_paint(paint_of(*colour));
                ctx.fill_path(&path);
            }
            Mark::Lines { path, at, wide, colour } => {
                ctx.set_paint(paint_of(*colour));
                ctx.set_stroke(Stroke::new(f64::from(*wide)).with_caps(Cap::Round).with_join(Join::Round));
                let r = rect(*at);
                ctx.set_transform(Affine::translate((r.x0, r.y0)) * Affine::scale(r.width() / 24.0));
                ctx.stroke_path(path);
                ctx.set_transform(Affine::IDENTITY);
            }
            Mark::Words { line, said: which } => {
                let Said { at, style, .. } = &said[*which];
                ctx.set_paint(paint_of(style.colour));
                let size = style.size * scale;
                let y = f64::from(at.y + ABOVE * style.size) * k;
                ctx.set_transform(Affine::translate((f64::from(at.x) * k, y)));
                for piece in &line.pieces {
                    let glyphs =
                        piece.glyphs.iter().map(|g| vello_cpu::Glyph { id: g.id, x: g.x * size, y: g.y * size });
                    let run = ctx.glyph_run(res, &piece.font).font_size(size).hint(false).atlas_cache(true);
                    let _ = run.fill_glyphs(glyphs);
                }
                ctx.set_transform(Affine::IDENTITY);
            }
            Mark::Picture { picture, at } => {
                let r = sharp(*at);
                let (w, h) = (f64::from(picture.wide()), f64::from(picture.high()));
                let same = r.width() == w && r.height() == h;
                let quality = if same { ImageQuality::Low } else { ImageQuality::Medium };
                ctx.set_paint(Image {
                    image: ImageSource::Pixmap(picture.map.clone()),
                    sampler: ImageSampler { quality, ..Default::default() },
                });
                ctx.set_transform(
                    Affine::translate((r.x0, r.y0)) * Affine::scale_non_uniform(r.width() / w, r.height() / h),
                );
                ctx.fill_rect(&Rect::new(0.0, 0.0, w, h));
                ctx.set_transform(Affine::IDENTITY);
            }
            Mark::Clip(at) => ctx.push_clip_rect(&sharp(*at)),
            Mark::Unclip => ctx.pop_clip(),
        }
    }
}
