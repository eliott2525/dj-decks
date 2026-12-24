//! What each key of the keyboard does. A letter counts by what is written on the key, so it is the same key on a French and
//! on an American keyboard.
use deck_controls::Button;
use winit::keyboard::{Key, KeyCode, NamedKey, PhysicalKey};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Does {
    Button(Button),
    /// Steps of the knob, clockwise above 0.
    Turn(i32),
    /// Moves the tempo by this much.
    TempoBy(f64),
    TempoZero,
}

impl Does {
    /// It goes on while the key is held.
    pub fn repeats(self) -> bool {
        matches!(self, Does::Turn(_) | Does::TempoBy(_))
    }
}

pub fn does(key: &Key, place: PhysicalKey, shift: bool) -> Option<Does> {
    // These two by their place: a French keyboard gives other signs there without Shift.
    match place {
        PhysicalKey::Code(KeyCode::Digit4 | KeyCode::Numpad4) => return Some(Does::Button(Button::Four)),
        PhysicalKey::Code(KeyCode::Digit8 | KeyCode::Numpad8) => return Some(Does::Button(Button::Eight)),
        _ => {}
    }
    let step = if shift { 0.01 } else { 0.001 };
    let button = match key {
        Key::Named(NamedKey::Space) => Button::Play,
        Key::Named(NamedKey::ArrowLeft) => Button::JumpBack,
        Key::Named(NamedKey::ArrowRight) => Button::JumpAhead,
        Key::Named(NamedKey::ArrowUp) => return Some(Does::Turn(-1)),
        Key::Named(NamedKey::ArrowDown) => return Some(Does::Turn(1)),
        Key::Named(NamedKey::Enter) => Button::Knob,
        Key::Named(NamedKey::Escape) => Button::Waveform,
        Key::Named(NamedKey::Backspace) => Button::Back,
        Key::Character(sign) => match sign.chars().next()?.to_ascii_lowercase() {
            ' ' => Button::Play,
            // The sign that comes with Shift too.
            '-' | '_' => return Some(Does::TempoBy(-step)),
            '+' | '=' => return Some(Does::TempoBy(step)),
            'r' => return Some(Does::TempoZero),
            letter if letter.is_ascii() => button(letter)?,
            // A Greek or Russian keyboard has no such letters, so the place counts.
            _ => match place {
                PhysicalKey::Code(KeyCode::KeyR) => return Some(Does::TempoZero),
                PhysicalKey::Code(code) => button(letter_at(code)?)?,
                PhysicalKey::Unidentified(_) => return None,
            },
        },
        _ => return None,
    };
    Some(Does::Button(button))
}

fn button(letter: char) -> Option<Button> {
    Some(match letter {
        'c' => Button::Cue,
        'i' => Button::LoopIn,
        'o' => Button::LoopOut,
        'b' => Button::Browse,
        'f' => Button::Search,
        'w' => Button::Waveform,
        'k' => Button::KeyLock,
        'q' => Button::Quantize,
        's' => Button::Slip,
        'n' => Button::PushBack,
        'm' => Button::PushOn,
        _ => return None,
    })
}

fn letter_at(code: KeyCode) -> Option<char> {
    Some(match code {
        KeyCode::KeyC => 'c',
        KeyCode::KeyI => 'i',
        KeyCode::KeyO => 'o',
        KeyCode::KeyB => 'b',
        KeyCode::KeyF => 'f',
        KeyCode::KeyW => 'w',
        KeyCode::KeyK => 'k',
        KeyCode::KeyQ => 'q',
        KeyCode::KeyS => 's',
        KeyCode::KeyN => 'n',
        KeyCode::KeyM => 'm',
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sign(sign: &str, code: KeyCode, shift: bool) -> Option<Does> {
        does(&Key::Character(sign.into()), PhysicalKey::Code(code), shift)
    }

    #[test]
    fn letters_count_by_what_is_written_on_them() {
        // Q is where A is on an American keyboard.
        assert_eq!(sign("q", KeyCode::KeyA, false), Some(Does::Button(Button::Quantize)));
        assert_eq!(sign("a", KeyCode::KeyQ, false), None);
        assert_eq!(sign("M", KeyCode::Semicolon, true), Some(Does::Button(Button::PushOn)));
        assert_eq!(sign("ф", KeyCode::KeyA, false), None);
        assert_eq!(sign("ц", KeyCode::KeyW, false), Some(Does::Button(Button::Waveform)));
    }

    #[test]
    fn four_eight_and_the_tempo_on_a_french_keyboard() {
        for (written, code, button) in [
            ("'", KeyCode::Digit4, Button::Four),
            ("_", KeyCode::Digit8, Button::Eight),
            ("!", KeyCode::Digit8, Button::Eight),
        ] {
            assert_eq!(sign(written, code, false), Some(Does::Button(button)));
        }
        assert_eq!(sign("-", KeyCode::Digit6, false), Some(Does::TempoBy(-0.001)));
        assert_eq!(sign("-", KeyCode::Equal, false), Some(Does::TempoBy(-0.001)));
        assert_eq!(sign("=", KeyCode::Equal, false), Some(Does::TempoBy(0.001)));
        assert_eq!(sign("+", KeyCode::Equal, true), Some(Does::TempoBy(0.01)));
        assert_eq!(sign("_", KeyCode::Minus, true), Some(Does::TempoBy(-0.01)));
    }

    #[test]
    fn the_other_keys() {
        let named = |key| does(&Key::Named(key), PhysicalKey::Code(KeyCode::F1), false);
        assert_eq!(named(NamedKey::Space), Some(Does::Button(Button::Play)));
        assert_eq!(named(NamedKey::ArrowDown), Some(Does::Turn(1)));
        assert_eq!(named(NamedKey::Escape), Some(Does::Button(Button::Waveform)));
        assert_eq!(named(NamedKey::Tab), None);
        assert!(Does::Turn(1).repeats() && !Does::Button(Button::Back).repeats());
    }
}
