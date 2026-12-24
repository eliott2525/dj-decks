//! What encoders, decoders and tag editors do to the start of a track, and to its id. It needs `ffmpeg`, and uses
//! `mid3v2`, `eyeD3`, `kid3-cli`, `metaflac` and `AtomicParsley` when they are there.
//!
//! ```text
//! cargo run --release -p library-prepare --example formats -- FOLDER [tracks 6] [first seed 0]
//! ```

mod common;

use common::{decode, ffmpeg, frames, made_up, run, write_wav};
use deck_core::Frame;
use library_prepare::identify;
use std::path::{Path, PathBuf};

/// The ways to pack a track.
const KINDS: [(&str, &str, &str); 14] = [
    ("MP3, constant 320", "cbr320.mp3", "-c:a libmp3lame -b:a 320k"),
    ("MP3, constant 128", "cbr128.mp3", "-c:a libmp3lame -b:a 128k"),
    ("MP3, variable V0", "v0.mp3", "-c:a libmp3lame -q:a 0"),
    ("MP3, variable V4", "v4.mp3", "-c:a libmp3lame -q:a 4"),
    ("MP3, constant 320, no LAME header", "cbr320-bare.mp3", "-c:a libmp3lame -b:a 320k -write_xing 0"),
    ("MP3, variable V0, no LAME header", "v0-bare.mp3", "-c:a libmp3lame -q:a 0 -write_xing 0"),
    ("MP3, other encoder (Shine)", "shine.mp3", "-c:a libshine -b:a 192k"),
    ("AAC in M4A", "aac.m4a", "-c:a aac -b:a 256k"),
    ("AAC in M4A, for the web", "aac-fast.m4a", "-c:a aac -b:a 256k -movflags +faststart"),
    ("AAC alone (ADTS)", "aac.aac", "-c:a aac -b:a 256k -f adts"),
    ("ALAC in M4A", "alac.m4a", "-c:a alac -sample_fmt s16p"),
    ("FLAC", "flac.flac", "-c:a flac -sample_fmt s16"),
    ("AIFF", "aiff.aiff", "-c:a pcm_s16be"),
    ("WAV, 24 bits", "24.wav", "-c:a pcm_s24le"),
];

/// How many frames later the sound of `new` comes than in `old`, from `at` on. It compares half a second of both, at
/// all distances up to 4,000 frames. The second number is how alike they are there, 1 at most.
fn later(old: &[Frame], new: &[Frame], at: usize) -> (i64, f64) {
    let (length, far) = (22_050, 4_000_i64);
    let get =
        |from: &[Frame], n: i64| usize::try_from(n).ok().and_then(|n| from.get(n)).map_or(0.0, |f| f64::from(f[0]));
    let alike = |shift: i64| {
        let (mut both, mut a2, mut b2) = (0.0, 1e-12, 1e-12);
        for n in at as i64..(at + length) as i64 {
            let (a, b) = (get(old, n), get(new, n + shift));
            (both, a2, b2) = (both + a * b, a2 + a * a, b2 + b * b);
        }
        both / (a2 * b2).sqrt()
    };
    (-far..=far).map(|shift| (shift, alike(shift))).max_by(|a, b| a.1.total_cmp(&b.1)).unwrap()
}

/// What `ffmpeg` hears in a file.
fn by_ffmpeg(file: &Path) -> Vec<Frame> {
    let raw = file.with_extension("raw");
    if !ffmpeg(file, "-f f32le -c:a pcm_f32le -ac 2", &raw) {
        return Vec::new();
    }
    let bytes = std::fs::read(&raw).unwrap();
    std::fs::remove_file(raw).unwrap();
    let numbers: Vec<f32> = bytes.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect();
    numbers.as_chunks::<2>().0.to_vec()
}

/// Writes other tags with each program that is there, and says what changed.
fn retag(folder: &Path, file: &Path) {
    let cover = folder.join("cover.jpg");
    if !cover.exists() {
        run(
            "ffmpeg",
            &["-y", "-v", "error", "-f", "lavfi", "-i", "testsrc=s=600x600", "-frames:v", "1", cover.to_str().unwrap()],
        );
    }
    let (old_id, old) = (identify(file).unwrap().id, frames(&decode(file)));
    let ending = file.extension().unwrap().to_str().unwrap().to_string();
    let copy = folder.join(format!("retagged.{ending}"));
    let (from, to, cover) = (file.to_str().unwrap(), copy.to_str().unwrap(), cover.to_str().unwrap());
    let tags = "-map 0:a -c copy -metadata title=New -metadata artist=Someone";
    let (mp3, m4a, flac) = (ending == "mp3", ending == "m4a", ending == "flac");
    let kid3 = format!("set picture:\"{cover}\" \"front\"");
    // The name, whether it works on this kind of file, and the program. It changes the copy, or makes it.
    let ways: [(&str, bool, &str, Vec<&str>); 8] = [
        (
            "ffmpeg, title",
            true,
            "ffmpeg",
            [vec!["-y", "-v", "error", "-i", from], tags.split(' ').collect(), vec![to]].concat(),
        ),
        (
            "ffmpeg, title and picture",
            mp3 || m4a || flac,
            "ffmpeg",
            [
                vec!["-y", "-v", "error", "-i", from, "-i", cover, "-map", "0:a", "-map", "1"],
                "-c copy -metadata title=New -disposition:v attached_pic".split(' ').collect(),
                vec![to],
            ]
            .concat(),
        ),
        ("Mutagen (mid3v2)", mp3, "mid3v2", vec!["-t", "New", "-a", "Someone", "-p", cover, to]),
        ("eyeD3", mp3, "eyeD3", vec!["-t", "New", "-a", "Someone", to]),
        ("TagLib (kid3)", true, "kid3-cli", vec!["-c", "set title New", "-c", "set artist Someone", "-c", &kid3, to]),
        ("metaflac", flac, "metaflac", vec!["--set-tag=TITLE=New", "--import-picture-from", cover, to]),
        ("metaflac, no spare room", flac, "metaflac", vec!["--dont-use-padding", "--set-tag=TITLE=New", to]),
        ("AtomicParsley", m4a, "AtomicParsley", vec![to, "--title", "New", "--artwork", cover, "--overWrite"]),
    ];
    for (name, fits, program, args) in ways {
        if !fits {
            continue;
        }
        std::fs::copy(file, &copy).unwrap();
        if !run(program, &args) {
            continue;
        }
        let now = identify(&copy).unwrap();
        let new = frames(&decode(&copy));
        let (shift, alike) = later(&old, &new, 30_000);
        println!(
            "| {} | {name} | {} | {shift} | {} | {alike:.4} | {} |",
            file.file_name().unwrap().to_str().unwrap(),
            if now.id == old_id { "same" } else { "**another**" },
            new.len() as i64 - old.len() as i64,
            if now.title == "New" { "yes" } else { "no" },
        );
        // This would be the worst case: the grid of the owner on other sound, and nobody notices.
        assert!(now.id != old_id || shift == 0, "the same id, but the sound has moved");
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let number = |n: usize, other: u64| args.get(n).and_then(|text| text.parse().ok()).unwrap_or(other);
    let folder = PathBuf::from(args.first().expect("say in which folder"));
    std::fs::create_dir_all(&folder).unwrap();
    let (tracks, first) = (number(1, 6), number(2, 0));

    println!(
        "| Track | Kind | Our decoder, frames later | ffmpeg, frames later | Frames more, ours | ffmpeg | Alike |"
    );
    println!("|---|---|---|---|---|---|---|");
    // For each kind: how far the beat finder's grid moves, in ms, and in tempo.
    let mut moved: Vec<Vec<(f64, f64)>> = vec![Vec::new(); KINDS.len()];
    for seed in first..first + tracks {
        let random = made_up::Recipe::random(seed);
        let recipe = made_up::Recipe { seconds: 150.0, volume: random.volume.max(0.3), intro: 0, ..random };
        let track = made_up::make(&recipe);
        let kick = (track.beats[4] * f64::from(recipe.rate)) as usize;
        let (plain, old) = (folder.join("plain.wav"), frames(&track.track));
        write_wav(&plain, recipe.rate, &old);
        let wanted = beat_finder::find(&decode(&plain));
        for (n, (name, file, settings)) in KINDS.iter().enumerate() {
            // MP3 and our AAC encoder settings go up to 48,000 Hz.
            let lossy = file.ends_with("mp3") || file.starts_with("aac");
            if recipe.rate > 48_000 && lossy {
                continue;
            }
            let file = folder.join(file);
            if !ffmpeg(&plain, &format!("-map_metadata -1 {settings}"), &file) {
                continue;
            }
            let track = decode(&file);
            let (ours, theirs) = (frames(&track), by_ffmpeg(&file));
            let ((a, alike), (b, _)) = (later(&old, &ours, kick - 2000), later(&old, &theirs, kick - 2000));
            let more = |new: &[Frame]| new.len() as i64 - old.len() as i64;
            println!(
                "| {seed}, {} Hz | {name} | {a} | {b} | {} | {} | {alike:.4} |",
                recipe.rate,
                more(&ours),
                more(&theirs)
            );
            match (wanted, beat_finder::find(&track)) {
                (Some(old), Some(new)) => {
                    let gap = 60.0 / old.bpm;
                    let off = (new.first - old.first + gap / 2.0).rem_euclid(gap) - gap / 2.0;
                    moved[n].push((1000.0 * off, new.bpm - old.bpm));
                }
                (None, None) => {}
                (old, new) => println!("| {seed} | {name}: beats {old:?} became {new:?} |||||"),
            }
        }
    }
    println!("\nThe grid of the beat finder, next to the one for the WAV:\n");
    println!(
        "| Kind | Tracks | Middle, ms later | Smallest | Largest | Largest change of the tempo, BPM |\n|---|---|---|---|---|---|"
    );
    for (moved, (name, ..)) in moved.iter_mut().zip(KINDS).filter(|(moved, _)| !moved.is_empty()) {
        moved.sort_by(|a, b| a.0.total_cmp(&b.0));
        let tempo = moved.iter().map(|m| m.1.abs()).fold(0.0, f64::max);
        let [low, middle, high] = [0, moved.len() / 2, moved.len() - 1].map(|n| moved[n].0);
        println!("| {name} | {} | {middle:.2} | {low:.2} | {high:.2} | {tempo:.4} |", moved.len());
    }

    println!("\nNew tags, on the last track with 44,100 or 48,000 Hz:\n");
    println!(
        "| File | Program | Id | Frames later | Frames more | Alike | We read the new title |\n|---|---|---|---|---|---|---|"
    );
    for (_, file, _) in KINDS {
        let file = folder.join(file);
        if file.exists() {
            retag(&folder, &file);
        }
    }
    retag(&folder, &folder.join("plain.wav"));
}
