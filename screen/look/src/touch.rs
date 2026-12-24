use deck_paint::Area;

/// The keys on the glass. They are put here while a picture is drawn, so a finger always presses what it sees.
#[derive(Debug, Clone)]
pub struct Keys<T> {
    all: Vec<(Area, T)>,
}

impl<T> Default for Keys<T> {
    fn default() -> Keys<T> {
        Keys { all: Vec::new() }
    }
}

impl<T: Copy> Keys<T> {
    /// A new picture begins.
    pub fn clear(&mut self) {
        self.all.clear();
    }

    /// A key at this place. It can be bigger than what is drawn. The last one that was added is on top.
    pub fn add(&mut self, at: Area, key: T) {
        self.all.push((at, key));
    }

    pub fn at(&self, x: f32, y: f32) -> Option<T> {
        self.all.iter().rev().find(|(at, _)| at.has(x, y)).map(|(_, key)| *key)
    }
}
