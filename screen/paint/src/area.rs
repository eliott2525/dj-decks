/// A rectangle, in steps of the panel: the screen is 1280 wide and 720 high, whatever its real size.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Area {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// Short for [`Area`] from its corner and its size.
pub const fn area(x: f32, y: f32, w: f32, h: f32) -> Area {
    Area { x, y, w, h }
}

impl Area {
    /// The right edge.
    pub fn right(self) -> f32 {
        self.x + self.w
    }

    /// The bottom edge.
    pub fn bottom(self) -> f32 {
        self.y + self.h
    }

    pub fn middle(self) -> (f32, f32) {
        (self.x + self.w / 2.0, self.y + self.h / 2.0)
    }

    pub fn has(self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }

    /// Bigger by this much on the left and right, and on the top and bottom. Smaller when it is below 0.
    pub fn grow(self, sides: f32, ends: f32) -> Area {
        area(self.x - sides, self.y - ends, (self.w + 2.0 * sides).max(0.0), (self.h + 2.0 * ends).max(0.0))
    }

    /// Cuts a piece of this width off the left side, and gives the piece and the rest.
    pub fn cut_left(self, w: f32) -> (Area, Area) {
        let w = w.clamp(0.0, self.w);
        (area(self.x, self.y, w, self.h), area(self.x + w, self.y, self.w - w, self.h))
    }

    pub fn cut_right(self, w: f32) -> (Area, Area) {
        let w = w.clamp(0.0, self.w);
        (area(self.right() - w, self.y, w, self.h), area(self.x, self.y, self.w - w, self.h))
    }

    pub fn cut_top(self, h: f32) -> (Area, Area) {
        let h = h.clamp(0.0, self.h);
        (area(self.x, self.y, self.w, h), area(self.x, self.y + h, self.w, self.h - h))
    }

    pub fn cut_bottom(self, h: f32) -> (Area, Area) {
        let h = h.clamp(0.0, self.h);
        (area(self.x, self.bottom() - h, self.w, h), area(self.x, self.y, self.w, self.h - h))
    }

    /// Splits it into `many` columns of the same width, with `gap` between them.
    pub fn columns(self, many: usize, gap: f32) -> impl Iterator<Item = Area> {
        let w = (self.w - gap * many.saturating_sub(1) as f32) / many.max(1) as f32;
        (0..many).map(move |i| area(self.x + i as f32 * (w + gap), self.y, w, self.h))
    }

    /// Splits it into `many` rows of the same height, with `gap` between them.
    pub fn rows(self, many: usize, gap: f32) -> impl Iterator<Item = Area> {
        let h = (self.h - gap * many.saturating_sub(1) as f32) / many.max(1) as f32;
        (0..many).map(move |i| area(self.x, self.y + i as f32 * (h + gap), self.w, h))
    }
}

/// Red, green, blue and how much covers what is under it. 255 covers it all.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Colour {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Colour {
    /// From `0xRRGGBB`.
    pub const fn hex(rgb: u32) -> Colour {
        Colour { r: (rgb >> 16) as u8, g: (rgb >> 8) as u8, b: rgb as u8, a: 255 }
    }

    /// The same colour, covering this part of what is under it, from 0 to 1.
    pub const fn cover(self, part: f32) -> Colour {
        let a = part * self.a as f32 + 0.5;
        Colour {
            a: if a <= 0.0 {
                0
            } else if a >= 255.0 {
                255
            } else {
                a as u8
            },
            ..self
        }
    }

    /// `0xRRGGBB`, without how much it covers.
    pub const fn rgb(self) -> u32 {
        (self.r as u32) << 16 | (self.g as u32) << 8 | self.b as u32
    }
}
