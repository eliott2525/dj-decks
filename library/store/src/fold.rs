//! Cuts a text into words that can be compared: rule F1 of `../SPEC.md`.

use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

/// The words of a text, as the search sees them.
pub fn words(text: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    // Most names only have plain letters.
    if text.is_ascii() {
        for c in text.chars() {
            if c.is_ascii_alphanumeric() {
                word.push(c.to_ascii_lowercase());
            } else if c != '\'' {
                finish(&mut words, &mut word);
            }
        }
        finish(&mut words, &mut word);
        return words;
    }
    // `nfd` takes an accented letter apart: the letter, and then the accent as a sign of its own. macOS writes file
    // names like that too, so both ways of writing give the same.
    for c in text.chars().flat_map(char::to_lowercase).nfd() {
        match c {
            '\'' | '\u{2018}' | '\u{2019}' | '\u{02bc}' | '\u{ff07}' => {}
            // The two small marks that make another sound of a Japanese sign. They aren't accents: が isn't か.
            '\u{3099}' | '\u{309a}' => {
                if let Some(last) = words.last_mut().filter(|last| word.is_empty() && one_sign(last)) {
                    last.push(c);
                    *last = last.nfc().collect();
                }
            }
            c if is_combining_mark(c) => {}
            'ß' => word.push_str("ss"),
            'æ' => word.push_str("ae"),
            'œ' => word.push_str("oe"),
            'ø' => word.push('o'),
            'đ' => word.push('d'),
            'ł' => word.push('l'),
            'ı' => word.push('i'),
            c if is_word_alone(c) => {
                finish(&mut words, &mut word);
                words.push(c.to_string());
            }
            c if c.is_alphanumeric() => word.push(c),
            _ => finish(&mut words, &mut word),
        }
    }
    finish(&mut words, &mut word);
    words
}

fn finish(words: &mut Vec<String>, word: &mut String) {
    if word.is_ascii() {
        if !word.is_empty() {
            words.push(std::mem::take(word));
        }
    } else {
        // Puts the Korean signs together again, which `nfd` took apart.
        words.push(word.nfc().collect());
        word.clear();
    }
}

fn one_sign(word: &str) -> bool {
    let mut signs = word.chars();
    signs.next().is_some_and(is_word_alone) && signs.next().is_none()
}

/// Han, Hiragana and Katakana letters, with the sign for a long vowel. The ranges are from Unicode's `Scripts.txt`.
fn is_word_alone(c: char) -> bool {
    c.is_alphanumeric()
        && matches!(u32::from(c),
            0x3005..=0x3007 | 0x3021..=0x3029 | 0x3038..=0x303b     // Han: signs that repeat, and numbers
            | 0x3041..=0x309f | 0x30a0..=0x30ff | 0x31f0..=0x31ff   // Hiragana, Katakana
            | 0x3400..=0x4dbf | 0x4e00..=0x9fff | 0xf900..=0xfaff   // Han
            | 0xff66..=0xff9d                                       // Katakana of half the width
            | 0x1aff0..=0x1b16f                                     // old and small Kana
            | 0x20000..=0x3ffff) // more Han
}

#[cfg(test)]
mod tests {
    use super::words;

    #[test]
    fn rule_f1() {
        for (text, wanted) in [
            ("", vec![]),
            (" -- ?! ", vec![]),
            ("Don't Stop", vec!["dont", "stop"]),
            ("Don’t (Stop)", vec!["dont", "stop"]),
            ("ÉTÉ été E\u{301}te\u{301}", vec!["ete", "ete", "ete"]),
            (
                "Straße STRAẞE Æon Œuvre Øre Đak Łuk ısı İzmir ǽ",
                vec!["strasse", "strasse", "aeon", "oeuvre", "ore", "dak", "luk", "isi", "izmir", "ae"],
            ),
            ("AC/DC_2-step 4x4", vec!["ac", "dc", "2", "step", "4x4"]),
            ("夜のドライブ", vec!["夜", "の", "ド", "ラ", "イ", "ブ"]),
            // The same with the marks as signs of their own, as macOS writes file names.
            ("ト\u{3099}ライフ\u{3099}", vec!["ド", "ラ", "イ", "ブ"]),
            ("カード99号mix", vec!["カ", "ー", "ド", "99", "号", "mix"]),
            ("Ночной ПОЕЗД", vec!["ночнои", "поезд"]),
            ("한국 노래", vec!["한국", "노래"]),
        ] {
            assert_eq!(words(text), wanted, "{text}");
        }
    }

    #[test]
    fn words_of_words_are_the_same() {
        for song in crate::made_up::library(1, 3_000).songs {
            for text in [song.title, song.artist, song.album] {
                let once = words(&text);
                assert_eq!(words(&once.join(" ")), once, "{text}");
                assert!(once.iter().all(|word| !word.is_empty() && !word.contains(' ')));
            }
        }
    }
}
