//! A library in a temporary folder, shared by the tests.
use super::{Catalog, Look, News, quick};
use decks_analyse::Pace;
use decks_types::AudioId;
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::SystemTime;

// Mono, 16-bit PCM. The samples are all zero. Different durations give distinct ids.
pub fn silence(frames: u32) -> Vec<u8> {
    let size = frames * 2;
    let mut wav = b"RIFF".to_vec();
    wav.extend((36 + size).to_le_bytes());
    wav.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    wav.extend(44_100_u32.to_le_bytes());
    wav.extend(88_200_u32.to_le_bytes());
    wav.extend(b"\x02\0\x10\0data");
    wav.extend(size.to_le_bytes());
    wav.resize(44 + size as usize, 0);
    wav
}

/// The first pass, without an AI model.
pub fn prepare(dir: &Path, look: Look, stop: &AtomicBool, tell: &mut dyn FnMut(Value)) -> Result<Value, String> {
    let pace = Pace { songs: &|| 2, first: &Vec::new };
    quick(dir, false, look, 2, &pace, stop, &mut |news| {
        if let News::Progress(progress) = news {
            tell(progress);
        }
    })
}

pub struct Fixture {
    pub root: PathBuf,
    pub dir: PathBuf,
    pub music: PathBuf,
    pub file: PathBuf,
}

impl Fixture {
    pub fn new() -> Self {
        let now = SystemTime::UNIX_EPOCH.elapsed().unwrap().as_nanos();
        let root = std::env::temp_dir().join(format!("decks-prep-{}-{now}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let root = root.canonicalize().unwrap();
        let dir = root.join("library");
        let music = root.join("music");
        let file = music.join("Set").join("Entry.wav");
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, silence(4410)).unwrap();
        Self { root, dir, music, file }
    }

    pub fn open(&self) -> Catalog {
        Catalog::open(&self.dir, None).unwrap()
    }

    pub fn scanned(&self) -> (Catalog, AudioId) {
        let mut catalog = self.open();
        let scan = catalog.home.scan(&self.music, false, &AtomicBool::new(false), &mut |_, _| {}).unwrap();
        (catalog, scan.new[0])
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}
