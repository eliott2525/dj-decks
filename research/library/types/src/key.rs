use std::fmt;

/// A musical key: 12 notes, major or minor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Key {
    /// 0 is C, 1 is C sharp, up to 11 for B.
    pub tonic: u8,
    pub minor: bool,
}

const NAMES: [&str; 12] = ["C", "Db", "D", "Eb", "E", "F", "Gb", "G", "Ab", "A", "Bb", "B"];

impl Key {
    pub fn new(tonic: u8, minor: bool) -> Key {
        Key { tonic: tonic % 12, minor }
    }

    /// All 24, C major first, then C minor.
    pub fn all() -> impl Iterator<Item = Key> {
        (0..24).map(|i| Key { tonic: i / 2, minor: i % 2 == 1 })
    }

    /// The number on the wheel that DJs use, from 1 to 12. The letter is A for minor and B for major. 8A is A minor.
    pub fn wheel(self) -> (u8, char) {
        // The major key with the same notes, then steps of a fifth from there. C major is 8B.
        let major = if self.minor { self.tonic + 3 } else { self.tonic };
        ((major * 7 + 7) % 12 + 1, if self.minor { 'A' } else { 'B' })
    }

    /// Reads "8A", "Am", "A minor", "F# maj", "Gb" and the like.
    pub fn parse(text: &str) -> Option<Key> {
        let text = text.trim();
        let letter = text.chars().last()?;
        if let Ok(number) = text[..text.len() - letter.len_utf8()].parse::<u8>() {
            let letter = letter.to_ascii_uppercase();
            return Key::all().find(|key| key.wheel() == (number, letter));
        }
        let mut signs = text.chars();
        let note = match signs.next()?.to_ascii_uppercase() {
            'C' => 0,
            'D' => 2,
            'E' => 4,
            'F' => 5,
            'G' => 7,
            'A' => 9,
            'B' => 11,
            _ => return None,
        };
        let rest = signs.as_str();
        let (shift, rest) = match rest.chars().next() {
            Some('#' | '♯') => (1, rest.trim_start_matches(['#', '♯'])),
            Some('b' | '♭') => (11, rest.trim_start_matches(['b', '♭'])),
            _ => (0, rest),
        };
        let minor = match rest.trim().to_lowercase().as_str() {
            "" | "maj" | "major" => false,
            "m" | "min" | "minor" => true,
            _ => return None,
        };
        Some(Key::new(note + shift, minor))
    }

    /// Goes well together, as DJs count it: the same key, one step on the wheel, or the same number with the other
    /// letter.
    pub fn goes_with(self, other: Key) -> bool {
        let ((a, x), (b, y)) = (self.wheel(), other.wheel());
        let apart = (a + 12 - b) % 12;
        if x == y { matches!(apart, 0 | 1 | 11) } else { apart == 0 }
    }
}

/// "Am" and "Db".
impl fmt::Display for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}{}", NAMES[usize::from(self.tonic % 12)], if self.minor { "m" } else { "" })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wheel_is_the_one_djs_know() {
        for (name, wheel) in [("Am", "8A"), ("C", "8B"), ("G", "9B"), ("Em", "9A"), ("F", "7B"), ("Dm", "7A")] {
            assert_eq!(Key::parse(name), Key::parse(wheel), "{name} is {wheel}");
        }
        for (name, wheel) in
            [("Abm", (1, 'A')), ("B", (1, 'B')), ("Dbm", (12, 'A')), ("E", (12, 'B')), ("Gbm", (11, 'A'))]
        {
            assert_eq!(Key::parse(name).unwrap().wheel(), wheel, "{name}");
        }
    }

    #[test]
    fn each_key_can_be_written_and_read_again() {
        for key in Key::all() {
            let (number, letter) = key.wheel();
            assert_eq!(Key::parse(&key.to_string()), Some(key));
            assert_eq!(Key::parse(&format!("{number}{letter}")), Some(key));
        }
        assert_eq!(Key::parse("F# minor"), Key::parse("Gbm"));
        for (name, same) in [("F♯", "F#"), ("G♭", "Gb"), ("C♯m", "C#m"), ("B♭ minor", "Bbm")] {
            assert!(Key::parse(name).is_some_and(|key| Some(key) == Key::parse(same)), "{name}");
        }
        assert_eq!(Key::parse("a min"), Some(Key { tonic: 9, minor: true }));
        for wrong in ["", "H", "13A", "0B", "8C", "8♯", "Amx", "é", "♯"] {
            assert_eq!(Key::parse(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn each_key_goes_with_four() {
        for key in Key::all() {
            assert_eq!(Key::all().filter(|other| key.goes_with(*other)).count(), 4);
            assert!(Key::all().all(|other| key.goes_with(other) == other.goes_with(key)));
        }
    }
}
