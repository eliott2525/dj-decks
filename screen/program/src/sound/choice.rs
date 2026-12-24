//! Which sound card the player takes when nobody names one. On a Raspberry Pi, Linux lists the sound of the screen first. So
//! the first card, and also the usual one, can be the wrong one: then the music goes into the screen.
use std::{fs, path::Path};

/// Every card that can be the one of the deck, in the words of ALSA, such as `CARD=Device,DEV=0`. USB cards come first. The
/// sound of a screen never does. `asound` is `/proc/asound`: reading it opens no card and disturbs nobody.
pub fn cards(asound: &Path) -> Vec<String> {
    let mut found = Vec::new();
    for (number, card) in numbered(asound, "card", "") {
        // Without a name it is going away right now, or it isn't ready yet.
        let Some(id) = fs::read_to_string(card.join("id")).ok().filter(|id| !id.trim().is_empty()) else {
            continue;
        };
        let id = id.trim();
        let usb = card.join("usbid").exists();
        for (device, way) in numbered(&card, "pcm", "p") {
            let about = fs::read_to_string(way.join("info")).unwrap_or_default();
            if !is_screen(id) && !is_screen(&about) {
                found.push((!usb, number, device, format!("CARD={id},DEV={device}")));
            }
        }
    }
    found.sort();
    found.into_iter().map(|(.., name)| name).collect()
}

fn is_screen(words: &str) -> bool {
    let words = words.to_lowercase();
    words.contains("hdmi") || words.contains("displayport")
}

/// The folders `before`NUMBER`after`, such as `card2` and `pcm0p`.
fn numbered(folder: &Path, before: &str, after: &str) -> Vec<(u32, std::path::PathBuf)> {
    let inside = fs::read_dir(folder).into_iter().flatten().flatten();
    inside
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            let number = name.strip_prefix(before)?.strip_suffix(after)?.parse().ok()?;
            Some((number, entry.path()))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    /// A folder that looks like `/proc/asound`: number, id, on USB, and its ways to play or to record.
    fn asound(name: &str, cards: &[(u32, &str, bool, &[&str])]) -> PathBuf {
        let top = std::env::temp_dir().join(format!("deck-screen-asound-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&top);
        fs::create_dir_all(&top).expect("made");
        for (number, id, usb, ways) in cards {
            let card = top.join(format!("card{number}"));
            for way in *ways {
                fs::create_dir_all(card.join(way)).expect("made");
                fs::write(card.join(way).join("info"), format!("card: {number}\nid: USB Audio\n")).expect("written");
            }
            fs::create_dir_all(&card).expect("made");
            fs::write(card.join("id"), format!("{id}\n")).expect("written");
            if *usb {
                fs::write(card.join("usbid"), "0d8c:0014\n").expect("written");
            }
            // Linux has a link with the name of each card too. It must not count twice.
            #[cfg(unix)]
            std::os::unix::fs::symlink(&card, top.join(id)).expect("linked");
        }
        fs::write(top.join("cards"), "").expect("written");
        top
    }

    #[test]
    fn a_usb_card_comes_first_and_the_screen_never() {
        let pi = [(0, "vc4hdmi0", false, &["pcm0p"][..]), (1, "vc4hdmi1", false, &["pcm0p"])];
        for (name, more, wanted) in [
            ("screens", &[][..], &[][..]),
            ("usb", &[(2, "Device", true, &["pcm0p", "pcm0c"][..])], &["CARD=Device,DEV=0"]),
            ("board", &[(2, "DAC", false, &["pcm0p"][..])], &["CARD=DAC,DEV=0"]),
            (
                "both",
                &[(2, "DAC", false, &["pcm0p"][..]), (3, "Device", true, &["pcm1p", "pcm0p"])],
                &["CARD=Device,DEV=0", "CARD=Device,DEV=1", "CARD=DAC,DEV=0"],
            ),
            (
                "ten",
                &[(10, "Ten", true, &["pcm0p"][..]), (9, "Nine", true, &["pcm0p"])],
                &["CARD=Nine,DEV=0", "CARD=Ten,DEV=0"],
            ),
            // A microphone, and a board with buttons that also counts as a card.
            ("deaf", &[(2, "Mic", true, &["pcm0c"][..]), (3, "Buttons", true, &[])], &[]),
        ] {
            let all: Vec<_> = pi.iter().chain(more).copied().collect();
            let top = asound(name, &all);
            assert_eq!(cards(&top), wanted, "{name}");
            fs::remove_dir_all(top).expect("removed");
        }
    }

    #[test]
    fn a_screen_is_also_known_by_its_way_to_play() {
        let top = asound("way", &[(0, "PCH", false, &["pcm0p", "pcm3p"])]);
        fs::write(top.join("card0/pcm3p/info"), "id: HDMI 0\nname: HDMI 0\n").expect("written");
        assert_eq!(cards(&top), ["CARD=PCH,DEV=0"]);
        fs::remove_dir_all(top).expect("removed");
    }

    #[test]
    fn a_computer_without_sound_has_none() {
        assert!(cards(Path::new("/nowhere/like/this")).is_empty());
        let top = asound("half", &[(2, "Device", true, &["pcm0p"])]);
        fs::write(top.join("card2/id"), "\n").expect("written");
        assert!(cards(&top).is_empty(), "a card without a name");
        fs::remove_dir_all(top).expect("removed");
    }
}
