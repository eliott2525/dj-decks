//! What the window remembers: the folder of music that was chosen last, and its size. In the usual place for settings, never
//! on the stick or in the folder (F4).
use deck_shelf::Place;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Settings {
    pub folder: Option<PathBuf>,
    /// In points of the display.
    pub window: Option<(f64, f64)>,
}

/// Where it is written. `None` when the computer doesn't say where settings belong.
pub fn file() -> Option<PathBuf> {
    let from = |name: &str| std::env::var_os(name).filter(|path| !path.is_empty()).map(PathBuf::from);
    if cfg!(target_os = "macos") {
        return Some(from("HOME")?.join("Library/Application Support/org.dj-decks.screen/settings.json"));
    }
    let settings = from("XDG_CONFIG_HOME").or_else(|| Some(from("HOME")?.join(".config")))?;
    Some(settings.join("deck-screen/settings.json"))
}

impl Settings {
    /// Anything that can't be read is as if it was never written.
    pub fn read(file: &Path) -> Settings {
        let text = std::fs::read_to_string(file).unwrap_or_default();
        let value: Value = serde_json::from_str(&text).unwrap_or_default();
        let size = |i: usize| value["window"][i].as_f64().filter(|x| (100.0..=20_000.0).contains(x));
        Settings { folder: value["folder"].as_str().map(PathBuf::from), window: size(0).zip(size(1)) }
    }

    /// A half written file never takes the place of a whole one.
    pub fn write(&self, file: &Path) -> std::io::Result<()> {
        let folder = file.parent().unwrap_or(Path::new("."));
        std::fs::create_dir_all(folder)?;
        let window = self.window.map(|(wide, high)| json!([wide, high]));
        // A name that isn't text can't be written here, and is asked for again.
        let text = json!({ "folder": self.folder.as_ref().and_then(|path| path.to_str()), "window": window });
        let new = file.with_extension("new");
        std::fs::write(&new, format!("{text}\n"))?;
        std::fs::rename(new, file)
    }

    /// The folder that was chosen last, when it is still there. Otherwise, any stick that is put in.
    pub fn place(&self) -> Place {
        match self.folder.as_deref().filter(|folder| folder.is_dir()) {
            Some(folder) => place_of(folder),
            None => watch(),
        }
    }
}

/// A folder that our Mac app wrote holds a folder `DECKS`. A file that was dropped stands for the folder it is in.
pub fn place_of(path: &Path) -> Place {
    let folder = if path.is_dir() { path } else { path.parent().unwrap_or(path) };
    if folder.join("DECKS").is_dir() { Place::Stick(folder.into()) } else { Place::Folder(folder.into()) }
}

/// The folders in which a stick appears.
pub fn watch() -> Place {
    if cfg!(target_os = "macos") {
        return Place::Watch(vec!["/Volumes".into()]);
    }
    let mut folders = Vec::new();
    if let Some(user) = std::env::var_os("USER") {
        folders.extend([Path::new("/media").join(&user), Path::new("/run/media").join(&user)]);
    }
    folders.extend(["/media".into(), "/mnt".into()]);
    Place::Watch(folders)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_remembered_and_damage_is_forgotten() {
        let folder = std::env::temp_dir().join(format!("deck-screen-settings-{}", std::process::id()));
        let file = folder.join("a/settings.json");
        assert_eq!(Settings::read(&file), Settings::default());
        let settings = Settings { folder: Some("/music é".into()), window: Some((1000.0, 768.5)) };
        settings.write(&file).expect("written");
        assert_eq!(Settings::read(&file), settings);
        for damage in ["", "{", "[]", "{\"folder\":3,\"window\":[1,\"x\"]}", "{\"window\":[1e300,5]}"] {
            std::fs::write(&file, damage).expect("written");
            assert_eq!(Settings::read(&file), Settings::default(), "{damage}");
        }
        // It isn't there any more, so the program looks for a stick.
        assert!(matches!(settings.place(), Place::Watch(_)));
        std::fs::create_dir(folder.join("DECKS")).expect("made");
        assert_eq!(place_of(&folder), Place::Stick(folder.clone()));
        assert_eq!(place_of(&file), Place::Folder(folder.join("a")));
        std::fs::remove_dir_all(&folder).expect("removed");
    }
}
