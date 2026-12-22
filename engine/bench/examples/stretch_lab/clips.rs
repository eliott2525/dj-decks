//! Sounds for a blind test. Each piece at each tempo is played by every candidate and without key lock, equally loud,
//! under the letters A, B, C and so on. The letters are mixed anew each time, and `answers.txt` says who is who.

use crate::tasks::Tracks;
use crate::{Player, Way};
use deck_bench::measure::stretch::{Piece, Ride, play, without_key_lock};
use deck_bench::run::save;
use deck_core::Frame;
use std::f64::consts::PI;
use std::io;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

const PERCENTS: [f64; 3] = [-6.0, 3.0, 8.0];
const RATE: u32 = 48_000;
const SECONDS: f64 = 8.0;

/// Pieces to listen to: ours, and the first tracks of the folder `DECK_TRACKS`, 12 seconds from their middle. The files
/// are called after a number, so no title gets out.
fn pieces() -> Vec<(String, u32, Vec<Frame>)> {
    let tracks = Tracks::new(RATE);
    let mut pieces: Vec<(String, u32, Vec<Frame>)> =
        [("mix", Piece::Mix), ("kicks-bass-chord", Piece::KicksInMusic), ("voice", Piece::Voice)]
            .into_iter()
            .map(|(name, piece)| (name.to_string(), RATE, tracks.of(piece).clone()))
            .collect();
    let Some(folder) = std::env::var_os("DECK_TRACKS") else { return pieces };
    let Ok(entries) = std::fs::read_dir(folder) else { return pieces };
    let mut files: Vec<_> = entries.flatten().map(|entry| entry.path()).filter(|path| path.is_file()).collect();
    files.sort();
    let opened = files.iter().filter_map(|file| deck_decode::open(file).ok());
    for (i, decoding) in opened.take(4).enumerate() {
        let (track, _) = decoding.wait();
        let mut part = vec![[0.0; 2]; 12 * track.rate() as usize];
        track.read((track.decoded() / 2) as i64, &mut part);
        pieces.push((format!("track{}", i + 1), track.rate(), part));
    }
    pieces
}

/// How loud a sound is for the ear, in dB (ITU-R BS.1770, without the gate: the clips have no long silence).
fn loudness(sound: &[Frame], rate: u32) -> f64 {
    let turn = |hz: f64| (PI * hz / f64::from(rate)).tan();
    // High sounds count a bit more, and very low ones hardly at all. The numbers give the filters of the standard at
    // 48 kHz, and the same ones at other rates.
    let (k, q, high) = (turn(1681.974450955533), 0.7071752369554196, 10.0_f64.powf(3.999843853973347 / 20.0));
    let (middle, under) = (high.powf(0.4996667741545416), 1.0 + k / q + k * k);
    let shelf = [
        (high + middle * k / q + k * k) / under,
        2.0 * (k * k - high) / under,
        (high - middle * k / q + k * k) / under,
        2.0 * (k * k - 1.0) / under,
        (1.0 - k / q + k * k) / under,
    ];
    let (k, q) = (turn(38.13547087602444), 0.5003270373238773);
    let under = 1.0 + k / q + k * k;
    let low = [1.0, -2.0, 1.0, 2.0 * (k * k - 1.0) / under, (1.0 - k / q + k * k) / under];
    let mut sum = 0.0;
    for side in 0..2 {
        let mut memory = [[0.0; 2]; 2];
        for frame in sound {
            let mut x = f64::from(frame[side]);
            for ([b0, b1, b2, a1, a2], memory) in [shelf, low].into_iter().zip(&mut memory) {
                let y = b0 * x + memory[0];
                *memory = [b1 * x - a1 * y + memory[1], b2 * x - a2 * y];
                x = y;
            }
            sum += x * x;
        }
    }
    -0.691 + 10.0 * (sum / sound.len() as f64).max(1e-12).log10()
}

/// Puts a list in an order that nobody can guess.
fn mix_up<T>(list: &mut [T], seed: &mut u64) {
    for i in (1..list.len()).rev() {
        *seed ^= *seed << 13;
        *seed ^= *seed >> 7;
        *seed ^= *seed << 17;
        list.swap(i, (*seed % (i as u64 + 1)) as usize);
    }
}

pub fn write(players: &[Player], folder: &Path) -> io::Result<usize> {
    std::fs::create_dir_all(folder)?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(1, |now| now.as_nanos() as u64);
    let mut seed = now | 1;
    let mut answers = String::from("Write down your own answers before you read this.\n\n");
    let mut count = 0;
    for (name, rate, track) in pieces() {
        let frames = (SECONDS * f64::from(rate)) as usize;
        let mut group = vec![(format!("{name}_original"), track[..frames].to_vec())];
        for percent in PERCENTS {
            let ride = Ride::steady(0.0, percent);
            let mut sounds: Vec<(&str, Vec<Frame>)> = players
                .iter()
                .filter(|player| player.candidate || matches!(player.way, Way::Record))
                .map(|player| {
                    let sound = match player.way {
                        Way::Machine(make) => play(make(rate).as_mut(), &track, &ride, frames),
                        _ => without_key_lock(&track, &ride, frames),
                    };
                    (player.name, sound)
                })
                .collect();
            mix_up(&mut sounds, &mut seed);
            for (letter, (player, sound)) in ('A'..='Z').zip(sounds) {
                let file = format!("{name}_{percent:+}_{letter}");
                answers.push_str(&format!("{file}: {player}\n"));
                group.push((file, sound));
            }
        }
        // One loudness for the whole group: as loud as its loudest peak allows, and never over full volume.
        let made: Vec<(f64, f64)> = group
            .iter()
            .map(|(_, sound)| {
                let peak = sound.iter().flatten().fold(0.0_f64, |peak, side| peak.max(f64::from(side.abs())));
                (loudness(sound, rate), 20.0 * peak.max(1e-9).log10())
            })
            .collect();
        let wanted = made.iter().map(|(loud, peak)| loud - peak - 0.5).fold(-14.0, f64::min);
        for ((file, sound), (loud, _)) in group.iter().zip(&made) {
            let volume = 10.0_f64.powf((wanted - loud) / 20.0);
            let sound: Vec<Frame> =
                sound.iter().map(|frame| frame.map(|side| (f64::from(side) * volume) as f32)).collect();
            save(&sound, rate, &folder.join(format!("{file}.wav")))?;
            count += 1;
        }
    }
    std::fs::write(folder.join("answers.txt"), answers)?;
    Ok(count)
}
