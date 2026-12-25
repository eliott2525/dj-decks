//! Files for the tests. All sound is calculated.
use std::fs;
use std::path::{Path, PathBuf};

/// An empty folder of its own for a test.
pub fn folder(name: &str) -> PathBuf {
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join("hostile").join(name);
    if path.exists() {
        fs::remove_dir_all(&path).expect("the old folder goes away");
    }
    fs::create_dir_all(&path).expect("a new folder");
    path
}

pub fn text(path: &Path) -> String {
    path.to_str().expect("a path in plain text").to_owned()
}

/// A kick on every beat at 125 BPM, one side, 16 bits.
pub fn kicks(rate: u32, seconds: f64) -> Vec<u8> {
    let turn = std::f64::consts::TAU;
    let mut chance = 1_u32;
    let frames = (seconds * f64::from(rate)) as u64;
    let mut bytes = Vec::with_capacity(frames as usize * 2);
    for at in 0..frames {
        let t = at as f64 / f64::from(rate);
        chance = chance.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let noise = f64::from(chance >> 16) / 32768.0 - 1.0;
        let (kick, hat) = (t % 0.48, (t + 0.24) % 0.48);
        let low = (turn * (50.0 * kick + 6.0 * (1.0 - (-kick * 30.0).exp()))).sin() * (-kick * 9.0).exp();
        let much = 0.7 * low + 0.12 * noise * (-hat * 60.0).exp();
        bytes.extend_from_slice(&((much * 32000.0) as i16).to_le_bytes());
    }
    bytes
}

/// The head of a WAV file with one side and 16 bits, for this many bytes of sound.
pub fn head(rate: u32, data: u32) -> Vec<u8> {
    let mut head = b"RIFF".to_vec();
    head.extend_from_slice(&data.wrapping_add(36).to_le_bytes());
    head.extend_from_slice(b"WAVEfmt ");
    head.extend_from_slice(&16_u32.to_le_bytes());
    head.extend_from_slice(&[1, 0, 1, 0]);
    head.extend_from_slice(&rate.to_le_bytes());
    head.extend_from_slice(&rate.wrapping_mul(2).to_le_bytes());
    head.extend_from_slice(&[2, 0, 16, 0]);
    head.extend_from_slice(b"data");
    head.extend_from_slice(&data.to_le_bytes());
    head
}

pub fn wav(seconds: f64) -> Vec<u8> {
    let data = kicks(44_100, seconds);
    [head(44_100, data.len() as u32), data].concat()
}

pub fn put(folder: &Path, name: &str, bytes: &[u8]) -> PathBuf {
    let path = folder.join(name);
    fs::create_dir_all(path.parent().expect("a folder")).expect("a new folder");
    fs::write(&path, bytes).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    path
}
