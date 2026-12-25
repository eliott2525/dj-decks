//! Copies a picture onto the memory of a display: in its middle, turned if the panel hangs on its side, and with the
//! colours in the order that displays want. Plain memory, so it can be tested without one.

/// How far the picture is turned, clockwise.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Turn {
    #[default]
    None,
    Quarter,
    Half,
    ThreeQuarters,
}

impl Turn {
    pub fn from_degrees(degrees: &str) -> Option<Turn> {
        match degrees {
            "0" => Some(Turn::None),
            "90" => Some(Turn::Quarter),
            "180" => Some(Turn::Half),
            "270" => Some(Turn::ThreeQuarters),
            _ => None,
        }
    }

    /// Without an order: a panel that is higher than wide lies on its side.
    pub fn for_panel(wide: usize, high: usize) -> Turn {
        if high > wide { Turn::Quarter } else { Turn::None }
    }

    fn on_its_side(self) -> bool {
        matches!(self, Turn::Quarter | Turn::ThreeQuarters)
    }
}

/// Where a picture lies on a display.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fit {
    pub turn: Turn,
    /// The display, in pixels.
    wide: usize,
    high: usize,
    /// Pixels for one step of the picture.
    pub scale: f32,
    /// The size of the picture in steps.
    steps: (f32, f32),
}

impl Fit {
    /// As big as it can be with nothing cut off. `None` on a display without pixels.
    pub fn new((wide, high): (usize, usize), steps: (f32, f32), turn: Turn) -> Option<Fit> {
        let (across, down) = if turn.on_its_side() { (high, wide) } else { (wide, high) };
        let scale = (across as f32 / steps.0).min(down as f32 / steps.1);
        (scale > 0.0 && scale.is_finite()).then_some(Fit { turn, wide, high, scale, steps })
    }

    /// The corner of a picture of this many pixels on the display, after the turn.
    fn corner(&self, (across, down): (usize, usize)) -> (usize, usize) {
        let (w, h) = if self.turn.on_its_side() { (down, across) } else { (across, down) };
        (self.wide.saturating_sub(w) / 2, self.high.saturating_sub(h) / 2)
    }

    /// The place on the picture, in steps, that lies under this pixel of the display. It can be beside the picture.
    pub fn steps(&self, x: f64, y: f64) -> (f32, f32) {
        let (wide, high) = (self.wide as f64, self.high as f64);
        let (across, down, w, h) = match self.turn {
            Turn::None => (x, y, wide, high),
            Turn::Quarter => (y, wide - x, high, wide),
            Turn::Half => (wide - x, high - y, wide, high),
            Turn::ThreeQuarters => (high - y, x, high, wide),
        };
        let (scale, steps) = (f64::from(self.scale), (f64::from(self.steps.0), f64::from(self.steps.1)));
        (((across - w / 2.0) / scale + steps.0 / 2.0) as f32, ((down - h / 2.0) / scale + steps.1 / 2.0) as f32)
    }

    /// Fills the whole display: `edge` around the picture, and the picture. `rgba` has rows without gaps, and `out` has rows
    /// of `row` pixels, each `0xXXRRGGBB`. What doesn't fit is left out.
    pub fn copy(&self, rgba: &[u8], size: (usize, usize), out: &mut [u32], row: usize, edge: u32) {
        let (across, down) = size;
        let source = rgba.as_chunks::<4>().0;
        if across == 0 || down == 0 || row < self.wide || source.len() < across * down {
            return;
        }
        let (x0, y0) = self.corner(size);
        let (w, h) = if self.turn.on_its_side() { (down, across) } else { (across, down) };
        let (w, h) = (w.min(self.wide - x0), h.min(self.high - y0));
        for (y, line) in out.chunks_mut(row).take(self.high).enumerate() {
            let Some(line) = line.get_mut(..self.wide) else {
                return;
            };
            if y < y0 || y >= y0 + h {
                line.fill(edge);
                continue;
            }
            line[..x0].fill(edge);
            line[x0 + w..].fill(edge);
        }
        let mut lines: Vec<&mut [u32]> =
            out.chunks_mut(row).skip(y0).take(h).map(|line| &mut line[x0..x0 + w]).collect();
        if matches!(self.turn, Turn::None | Turn::Half) {
            for (y, line) in lines.iter_mut().enumerate() {
                let from = if self.turn == Turn::None { y } else { down - 1 - y } * across;
                let pixels = &source[from..from + across];
                if self.turn == Turn::None {
                    line.iter_mut().zip(pixels).for_each(|(to, from)| *to = packed(*from));
                } else {
                    line.iter_mut().zip(pixels.iter().rev()).for_each(|(to, from)| *to = packed(*from));
                }
            }
            return;
        }
        // Going down a picture row by row leaves the cache of the processor at each step, so it goes in small squares.
        const SQUARE: usize = 32;
        for top in (0..h).step_by(SQUARE) {
            for left in (0..w).step_by(SQUARE) {
                for (y, line) in lines.iter_mut().enumerate().take(h.min(top + SQUARE)).skip(top) {
                    for (x, to) in line.iter_mut().enumerate().take(w.min(left + SQUARE)).skip(left) {
                        let (from_x, from_y) =
                            if self.turn == Turn::Quarter { (y, down - 1 - x) } else { (across - 1 - y, x) };
                        *to = packed(source[from_y * across + from_x]);
                    }
                }
            }
        }
    }
}

fn packed([r, g, b, _]: [u8; 4]) -> u32 {
    u32::from_be_bytes([0, r, g, b])
}

#[cfg(test)]
mod tests {
    use super::*;

    const TURNS: [Turn; 4] = [Turn::None, Turn::Quarter, Turn::Half, Turn::ThreeQuarters];

    /// A picture in which each pixel says its place.
    fn picture(wide: usize, high: usize) -> Vec<u8> {
        (0..high).flat_map(|y| (0..wide).flat_map(move |x| [x as u8, y as u8, 7, 255])).collect()
    }

    fn copied(turn: Turn, (wide, high): (usize, usize), size: (usize, usize)) -> Vec<u32> {
        let fit = Fit::new((wide, high), (size.0 as f32, size.1 as f32), turn).expect("fits");
        let mut out = vec![9; (wide + 3) * high];
        fit.copy(&picture(size.0, size.1), size, &mut out, wide + 3, 0xabcdef);
        // Nothing beside the display is touched.
        assert!(out.chunks(wide + 3).all(|line| line[wide..] == [9; 3]));
        out.chunks(wide + 3).flat_map(|line| line[..wide].to_vec()).collect()
    }

    #[test]
    fn each_turn_puts_the_corners_where_they_belong() {
        let at = |x: u32, y: u32| x << 16 | y << 8 | 7;
        // 4 wide and 3 high.
        let size = (4, 3);
        assert_eq!(copied(Turn::None, (4, 3), size)[..5], [at(0, 0), at(1, 0), at(2, 0), at(3, 0), at(0, 1)]);
        assert_eq!(copied(Turn::Half, (4, 3), size)[..5], [at(3, 2), at(2, 2), at(1, 2), at(0, 2), at(3, 1)]);
        // Clockwise: the bottom left corner comes to the top left.
        assert_eq!(copied(Turn::Quarter, (3, 4), size)[..4], [at(0, 2), at(0, 1), at(0, 0), at(1, 2)]);
        assert_eq!(copied(Turn::ThreeQuarters, (3, 4), size)[..4], [at(3, 0), at(3, 1), at(3, 2), at(2, 0)]);
    }

    #[test]
    fn a_touch_finds_the_pixel_that_was_drawn_there() {
        for turn in TURNS {
            for (display, size) in [((128, 72), (128, 72)), ((72, 128), (128, 72)), ((200, 90), (128, 72))] {
                let steps = (128.0, 72.0);
                let fit = Fit::new(display, steps, turn).expect("fits");
                let pixels = ((steps.0 * fit.scale).round() as usize, (steps.1 * fit.scale).round() as usize);
                let mut out = vec![0; display.0 * display.1];
                fit.copy(&picture(pixels.0, pixels.1), pixels, &mut out, display.0, u32::MAX);
                let mut seen = 0;
                for (i, colour) in out.iter().enumerate().filter(|(_, colour)| **colour != u32::MAX) {
                    let (x, y) = ((i % display.0) as f64 + 0.5, (i / display.0) as f64 + 0.5);
                    let (x, y) = fit.steps(x, y);
                    let drawn = ((colour >> 16) as f32 + 0.5, (colour >> 8 & 255) as f32 + 0.5);
                    let off = ((x * fit.scale - drawn.0).abs(), (y * fit.scale - drawn.1).abs());
                    assert!(off.0 <= 1.0 && off.1 <= 1.0, "{turn:?} {display:?} {size:?}: {off:?}");
                    seen += 1;
                }
                assert_eq!(seen, pixels.0 * pixels.1);
            }
        }
    }

    #[test]
    fn any_size_is_survived() {
        for turn in TURNS {
            assert_eq!(Fit::new((0, 5), (10.0, 5.0), turn), None);
            let fit = Fit::new((7, 5), (10.0, 5.0), turn).expect("fits");
            let mut out = vec![0; 35];
            // Too few pixels, a picture that is bigger than the display, and too little memory.
            fit.copy(&[], (3, 3), &mut out, 7, 1);
            fit.copy(&picture(50, 60), (50, 60), &mut out, 7, 1);
            fit.copy(&picture(3, 3), (3, 3), &mut out[..20], 7, 1);
            fit.copy(&picture(3, 3), (3, 3), &mut out, 2, 1);
        }
    }
}
