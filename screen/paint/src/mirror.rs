//! Fills what lies between a line and its mirror image: a waveform. A line with thousands of corners is slow as a shape,
//! and this knows that the line goes from left to right and never back. How much of each pixel is covered is exact.
use crate::{Area, Colour};
use std::ops::Range;

/// One waveform: its place, what is behind it, and the lines over each other.
pub(crate) struct Mirrored {
    pub at: Area,
    pub ground: Colour,
    /// Corners in `Paint::lines`: from left to right, and how far above and below the middle.
    pub lines: Vec<(Range<usize>, Colour)>,
}

/// The lines of one waveform, while it is being drawn.
pub struct Lines<'a> {
    pub(crate) corners: &'a mut Vec<(f32, f32)>,
    pub(crate) lines: Vec<(Range<usize>, Colour)>,
    pub(crate) from: f32,
}

impl Lines<'_> {
    /// Fills between a line and its mirror image. Corners are `x` and how far the line is from the middle. They come from
    /// left to right.
    pub fn fill(&mut self, line: impl IntoIterator<Item = (f32, f32)>, colour: Colour) {
        let from = self.corners.len();
        self.corners.extend(line.into_iter().map(|(x, high)| (x + self.from, high)));
        self.lines.push((from..self.corners.len(), colour));
    }
}

/// Kept, so that a picture asks for no new memory.
#[derive(Default)]
pub(crate) struct Mirror {
    /// The upper half, column after column, from the middle on.
    half: Vec<[u8; 4]>,
    pieces: Vec<Piece>,
}

/// A straight piece of the line inside one pixel: how wide it is, and its lower and higher end.
#[derive(Clone, Copy)]
struct Piece {
    wide: f32,
    low: f32,
    high: f32,
}

impl Piece {
    /// How much of this piece lies above `y`, against one pixel of width.
    fn above(self, y: f32) -> f32 {
        if y <= self.low {
            self.wide * ((self.low + self.high) / 2.0 - y)
        } else if y >= self.high {
            0.0
        } else {
            self.wide * (self.high - y) * (self.high - y) / (2.0 * (self.high - self.low))
        }
    }
}

fn mix(under: &mut [u8; 4], colour: [u8; 3], part: f32) {
    let part = (part * 256.0 + 0.5) as u32;
    for (under, over) in under.iter_mut().zip(colour) {
        *under = ((u32::from(over) * part + u32::from(*under) * 256_u32.saturating_sub(part)) >> 8) as u8;
    }
}

impl Mirror {
    /// Draws it into rows of pixels, `wide` in each. `scale` is pixels for one step.
    pub fn draw(&mut self, what: &Mirrored, corners: &[(f32, f32)], scale: f32, pixels: &mut [[u8; 4]], wide: usize) {
        let all_high = pixels.len() / wide.max(1);
        let edge = |x: f32, most: usize| ((x * scale).round().max(0.0) as usize).min(most);
        let (left, right) = (edge(what.at.x, wide), edge(what.at.right(), wide));
        let (top, bottom) = (edge(what.at.y, all_high), edge(what.at.bottom(), all_high));
        if right <= left || bottom <= top {
            return;
        }
        // With an odd number of rows, both halves share the one in the middle.
        let high = (bottom - top).div_ceil(2);
        let Colour { r, g, b, .. } = what.ground;
        self.half.clear();
        self.half.resize((right - left) * high, [r, g, b, 255]);
        for (range, colour) in &what.lines {
            self.line(corners.get(range.clone()).unwrap_or(&[]), *colour, scale, left as f32, high);
        }
        // From columns to rows, in small squares that the memory next to the processor can hold.
        const BLOCK: usize = 16;
        for rows in (0..high).step_by(BLOCK) {
            for columns in (0..right - left).step_by(BLOCK) {
                for y in rows..(rows + BLOCK).min(high) {
                    for x in columns..(columns + BLOCK).min(right - left) {
                        let pixel = self.half[x * high + y];
                        pixels[(top + high - 1 - y) * wide + left + x] = pixel;
                        pixels[(bottom - high + y) * wide + left + x] = pixel;
                    }
                }
            }
        }
    }

    fn line(&mut self, corners: &[(f32, f32)], colour: Colour, scale: f32, left: f32, high: usize) {
        let most = high as f32;
        let paint = [colour.r, colour.g, colour.b];
        let cover = f32::from(colour.a) / 255.0;
        // A corner that makes no sense is on the middle.
        let corner = |i: usize| {
            let (x, y) = corners[i];
            let y = y * scale;
            (x * scale - left, if y.is_nan() { 0.0 } else { y.clamp(0.0, most) })
        };
        let Some(last) = corners.len().checked_sub(1).filter(|last| *last > 0) else { return };
        let columns = (self.half.len() / high) as f32;
        let (from, to) = (corner(0).0.max(0.0), corner(last).0.min(columns));
        if from.is_nan() || to.is_nan() || to <= from {
            return;
        }
        let mut next = 0;
        for column in from.floor() as usize..to.ceil() as usize {
            let (a, b) = ((column as f32).max(from), (column as f32 + 1.0).min(to));
            self.pieces.clear();
            while next < last {
                let ((x0, y0), (x1, y1)) = (corner(next), corner(next + 1));
                let (start, end) = (x0.max(a), x1.min(b));
                if end > start {
                    let at = |x: f32| y0 + (y1 - y0) * ((x - x0) / (x1 - x0));
                    let (p, q) = (at(start), at(end));
                    self.pieces.push(Piece { wide: end - start, low: p.min(q), high: p.max(q) });
                }
                if x1 > b {
                    break;
                }
                next += 1;
            }
            let (mut low, mut top, mut all) = (most, 0.0_f32, 0.0);
            for piece in &self.pieces {
                (low, top, all) = (low.min(piece.low), top.max(piece.high), all + piece.wide);
            }
            let Some(pixels) = self.half.get_mut(column * high..(column + 1) * high) else { return };
            let (whole, some) = ((low.max(0.0) as usize).min(high), (top.ceil() as usize).min(high));
            let part = (all * cover).min(1.0);
            if part > 0.998 {
                pixels[..whole].fill([colour.r, colour.g, colour.b, 255]);
            } else {
                pixels[..whole].iter_mut().for_each(|pixel| mix(pixel, paint, part));
            }
            let above = |y: usize| self.pieces.iter().map(|piece| piece.above(y as f32)).sum::<f32>();
            let mut under = above(whole);
            for (y, pixel) in pixels.iter_mut().enumerate().take(some).skip(whole) {
                let over = above(y + 1);
                mix(pixel, paint, ((under - over) * cover).clamp(0.0, 1.0));
                under = over;
            }
        }
    }
}
