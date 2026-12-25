//! Finds the one card that this program is for, by its USB number.

use std::fs;
use std::path::Path;

/// The Behringer UMC404HD: the maker and the device.
pub const USB: &str = "1397:0509";

/// A sound card as Linux lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub number: u32,
    /// The short name of Linux.
    pub id: String,
    /// Empty when it isn't on USB.
    pub usb: String,
}

/// Every sound card. `root` is `/proc/asound`, except in a test.
pub fn cards(root: &Path) -> Vec<Found> {
    let read = |path: &Path| fs::read_to_string(path).unwrap_or_default().trim().to_string();
    let mut all: Vec<Found> = fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let number = entry.file_name().to_str()?.strip_prefix("card")?.parse().ok()?;
            let path = entry.path();
            Some(Found { number, id: read(&path.join("id")), usb: read(&path.join("usbid")).to_lowercase() })
        })
        .collect();
    all.sort_by_key(|c| c.number);
    all
}

/// The only card with this USB number, or a sentence that says why there is none to use.
pub fn the_one(root: &Path, usb: &str) -> Result<Found, String> {
    let all = cards(root);
    let mut ours: Vec<&Found> = all.iter().filter(|c| c.usb == usb).collect();
    match (ours.pop(), ours.len()) {
        (Some(one), 0) => Ok(one.clone()),
        (Some(_), more) => Err(format!(
            "There are {} cards with the USB number {usb}, and this program can't know which one is on the table. Pull the \
             others out.",
            more + 1
        )),
        (None, _) => {
            let others: Vec<String> = all.iter().map(|c| format!("{} ({})", c.id, c.usb)).collect();
            let others = if others.is_empty() { "none at all".into() } else { others.join(", ") };
            Err(format!(
                "Linux shows no card with the USB number {usb} (Behringer UMC404HD). It shows: {others}. Look at the card's \
                 supply and its USB cable. No other card is ever used in its place."
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str, cards: &[(&str, &str, &str)]) -> std::path::PathBuf {
        let root = std::env::temp_dir().join(format!("card-check-{name}-{}", std::process::id()));
        for (folder, id, usb) in cards {
            fs::create_dir_all(root.join(folder)).unwrap();
            fs::write(root.join(folder).join("id"), format!("{id}\n")).unwrap();
            if !usb.is_empty() {
                fs::write(root.join(folder).join("usbid"), format!("{usb}\n")).unwrap();
            }
        }
        root
    }

    #[test]
    fn it_takes_exactly_one_card_and_never_another() {
        let hdmi = ("card0", "vc4hdmi", "");
        let small = ("card1", "CODEC", "08bb:2902");
        // A brother with two outputs, from the same maker.
        let brother = ("card2", "U192k", "1397:0508");
        let cases = [
            ("one", vec![hdmi, small, brother, ("card3", "U192k_1", USB)], Ok(3)),
            ("none", vec![hdmi, small, brother], Err("U192k (1397:0508)")),
            ("two", vec![("card0", "U192k", USB), hdmi, ("card7", "U192k_1", USB)], Err("There are 2 cards")),
            ("nothing", vec![], Err("none at all")),
        ];
        for (name, cards, expected) in cases {
            let root = folder(name, &cards);
            match (the_one(&root, USB), expected) {
                (Ok(found), Ok(number)) => assert_eq!((found.number, found.usb.as_str()), (number, USB)),
                (Err(why), Err(part)) => assert!(why.contains(part), "{why}"),
                (got, _) => panic!("{name}: {got:?}"),
            }
            let _ = fs::remove_dir_all(root);
        }
    }
}
