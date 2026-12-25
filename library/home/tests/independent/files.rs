//! Rules I2 and I3: two files with one song, and two songs that may be the same music.

use crate::common::{Folder, Short, info, song, wav};
use decks_analyse::{Identity, identify};
use std::fs;

const NAMES: [&str; 4] = ["Nächte 夜", "Zorvane's Élan", "Ночь", "Tekk"];

fn who(folder: &Folder, name: &str, bytes: &[u8]) -> Result<Identity, String> {
    let file = folder.join(name);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(&file, bytes).unwrap();
    identify(&file)
}

fn tagged(number: i16, rate: u32, frames: usize, title: &str, artist: &str) -> Vec<u8> {
    wav(rate, &vec![number; 2 * frames], &info([title, artist, "", ""]), &[])
}

/// Rule I3.
#[test]
fn look_alikes_have_the_same_names_and_length() {
    let folder = Folder::new("alike");
    let rate = 8_000;
    let files = [
        ("a", tagged(1, rate, 40_000, "Zor", "Vane")),
        ("b", tagged(2, rate, 40_000, "Zor", "Vane")),
        ("a little longer", tagged(3, rate, 55_000, "Zor", "Vane")),
        ("too long", tagged(4, rate, 57_000, "Zor", "Vane")),
        ("another title", tagged(5, rate, 40_000, "Zor 2", "Vane")),
        ("another artist", tagged(6, rate, 40_000, "Zor", "Vanel")),
    ];
    let ids: Vec<_> =
        files.iter().map(|(name, bytes)| who(&folder, &format!("music/{name}.wav"), bytes).unwrap().id).collect();
    let mut master = folder.master();
    master.look(&folder.music()).unwrap();
    let alike = |master: &decks_home::Home, i: usize| crate::common::sorted(master.look_alikes(ids[i]).unwrap());
    let some = |all: &[usize]| crate::common::sorted(all.iter().map(|&i| ids[i]));
    assert_eq!(alike(&master, 0), some(&[1, 2]));
    assert_eq!(alike(&master, 2), some(&[0, 1, 3]));
    assert_eq!(alike(&master, 4), []);
    assert_eq!(alike(&master, 5), []);
    // Nothing is copied by the program.
    master.correct(ids[0], decks_types::What::Key(None)).unwrap();
    let library = master.library();
    assert_eq!(library.corrections.len(), 1);
    assert_eq!(library.shown(&[]).iter().filter(|shown| shown.key_by_owner).count(), 1);
    // The new file replaces the old one: the old one is still found.
    fs::remove_file(folder.music().join("a.wav")).unwrap();
    master.look(&folder.music()).unwrap();
    assert_eq!(alike(&master, 1), some(&[0, 2]));
}

/// Rule I2, also when both files come at the same time and look different from outside.
#[test]
fn two_files_with_the_same_sound_are_one_song() {
    let folder = Folder::new("twice");
    let samples = [9; 900];
    fs::write(folder.music().join("a.wav"), wav(44_100, &samples, &info(NAMES), &[])).unwrap();
    fs::write(folder.music().join("b.wav"), wav(44_100, &samples, &[], &[])).unwrap();
    fs::write(folder.music().join("c.wav"), song(3)).unwrap();
    let mut master = folder.master();
    assert_eq!(master.look(&folder.music()).unwrap().new.len(), 2);
    let beats = crate::common::Fake::good("beats", 1);
    crate::common::prepare(&mut master, &[&beats], 8);
    assert_eq!(beats.ran(), [3, 9]);
    assert_eq!(master.library().songs.len(), 2);
    // One of the two may go.
    for (go, stay) in [("a.wav", "b.wav"), ("b.wav", "a.wav")] {
        fs::rename(folder.music().join(go), folder.join("away")).unwrap();
        let scan = master.look(&folder.music()).unwrap();
        assert_eq!((scan.new.len(), scan.gone.len()), (0, 0));
        let files = master.pack(None).unwrap().files;
        assert!(files.contains(&folder.music().join(stay)) && files.len() == 2, "{files:?}");
        fs::rename(folder.join("away"), folder.music().join(go)).unwrap();
        master.look(&folder.music()).unwrap();
    }
}
