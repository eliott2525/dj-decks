/// How many measurements of a track count together: 6.4 ms.
const COUNT: usize = 64;

/// One track of the tempo slider. A single measurement trembles, so the last 64 are added up.
#[derive(Debug, Clone)]
pub struct Slider {
    last: [u16; COUNT],
    next: usize,
    sum: u32,
}

impl Slider {
    /// `value` is from 0 to 4,095, and counts for all 64 at first.
    pub fn new(value: u16) -> Slider {
        let value = value.min(4095);
        Slider { last: [value; COUNT], next: 0, sum: u32::from(value) * COUNT as u32 }
    }

    pub fn look(&mut self, value: u16) {
        let value = value.min(4095);
        self.sum = self.sum + u32::from(value) - u32::from(self.last[self.next]);
        self.last[self.next] = value;
        self.next = (self.next + 1) % COUNT;
    }

    /// From 0 to 65,520.
    pub fn place(&self) -> u16 {
        (self.sum / 4) as u16
    }
}
