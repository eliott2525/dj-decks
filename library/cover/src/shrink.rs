//! Makes a picture smaller while its rows come in, so that a large one never has to be in memory twice. Each new pixel is
//! the average of all that lies under it, also of the parts of pixels at its edges. So no line is lost, and there are no
//! stairs.

use crate::Square;

/// Takes the rows of a picture, from the top, and makes one square of its middle.
pub struct Shrink {
    /// The part that is used: `cut` pixels wide and high, from here on.
    left: usize,
    top: usize,
    cut: usize,
    side: usize,
    /// The next row of the picture.
    row: usize,
    /// The new row that is being added up, and how high it is so far. Colours count as much as they cover.
    sum: Vec<[f32; 4]>,
    rgba: Vec<u8>,
}

impl Shrink {
    pub fn new(wide: usize, high: usize, most: usize) -> Shrink {
        let cut = wide.min(high);
        let side = cut.min(most).max(1);
        Shrink {
            left: (wide - cut) / 2,
            top: (high - cut) / 2,
            cut,
            side,
            row: 0,
            sum: vec![[0.0; 4]; side],
            rgba: Vec::with_capacity(4 * side * side),
        }
    }

    /// One row of the whole picture, with `CHANNELS` bytes for each pixel: 1 or 2 for grey, 3 or 4 for colours. An even
    /// number has how much it covers at the end.
    pub fn row<const CHANNELS: usize>(&mut self, pixels: &[u8]) {
        let row = self.row;
        self.row += 1;
        let Some(y) = row.checked_sub(self.top).filter(|y| *y < self.cut) else { return };
        let (cut, side) = (self.cut, self.side);
        let pixels = pixels.as_chunks::<CHANNELS>().0.get(self.left..self.left + cut).unwrap_or_default();
        // How many new pixels lie over one old one.
        let scale = side as f32 / cut as f32;

        // A row of the picture lies on one or two new rows, because nothing gets larger.
        for new in y * side / cut..=((y + 1) * side - 1) / cut {
            let high = overlap(y, new, cut, side);
            for (x, pixel) in pixels.iter().enumerate() {
                let [r, g, b, a] = four(pixel);
                let first = x * side / cut;
                let last = ((x + 1) * side - 1) / cut;
                for at in first..=last {
                    let wide = if first == last { scale } else { overlap(x, at, cut, side) };
                    let part = high * wide;
                    if let Some(sum) = self.sum.get_mut(at) {
                        let covers = part * a / 255.0;
                        sum[0] += covers * r;
                        sum[1] += covers * g;
                        sum[2] += covers * b;
                        sum[3] += part * a;
                    }
                }
            }
            if (y + 1) * side >= (new + 1) * cut {
                self.finish();
            }
        }
    }

    fn finish(&mut self) {
        for sum in &mut self.sum {
            let [r, g, b, a] = std::mem::take(sum);
            let whole = |x: f32| (x + 0.5).clamp(0.0, 255.0) as u8;
            let colour = |x: f32| if a > 0.0 { whole(x * 255.0 / a) } else { 0 };
            self.rgba.extend([colour(r), colour(g), colour(b), whole(a)]);
        }
    }

    /// Rows that never came are empty.
    pub fn end(mut self) -> Square {
        self.rgba.resize(4 * self.side * self.side, 0);
        Square { side: self.side, rgba: self.rgba }
    }
}

/// How much of the new pixel `new` the old pixel `old` covers, when `cut` old ones become `side` new ones.
fn overlap(old: usize, new: usize, cut: usize, side: usize) -> f32 {
    let from = (old * side).max(new * cut);
    let to = ((old + 1) * side).min((new + 1) * cut);
    to.saturating_sub(from) as f32 / cut as f32
}

fn four<const CHANNELS: usize>(pixel: &[u8; CHANNELS]) -> [f32; 4] {
    let at = |n: usize| f32::from(pixel.get(n).copied().unwrap_or(255));
    match CHANNELS {
        1 => [at(0), at(0), at(0), 255.0],
        2 => [at(0), at(0), at(0), at(1)],
        3 => [at(0), at(1), at(2), 255.0],
        _ => [at(0), at(1), at(2), at(3)],
    }
}
