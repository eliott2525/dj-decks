//! Renders blind-test clips from external stereo 44.1 kHz float32 song files using all three
//! key-lock engines, without key lock, and an open original-tempo reference for the same beats.
//! Writes 32-bit float WAVs (preserving peaks above 1.0 without clipping) plus alignment and
//! audio measurements.
//!
//! Run from `engine/`:
//!   cargo run --release -p deck-bench --example key_lock_song_clips -- \
//!     --songs-dir DIR --spec SPEC_JSON --out OUT_DIR

use deck_bench::measure::stretch::{Ride, distance, hollow, louder, louder_highs, loudness, play, without_key_lock};
use deck_core::{Frame, SILENCE, Stretch};
use serde_json::{Value, json};
use std::env;
use std::f64::consts::PI;
use std::fs::{self, File};
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};

const RATE: u32 = 44_100;
const RATE_F: f64 = RATE as f64;
const MIN_PREROLL_SEC: f64 = 2.0;

#[inline]
fn smooth(x: f64) -> f64 {
    0.5 - 0.5 * (PI * x.clamp(0.0, 1.0)).cos()
}

fn read_f32_stereo(path: &Path) -> io::Result<Vec<Frame>> {
    let bytes = fs::read(path)?;
    if bytes.is_empty() || !bytes.len().is_multiple_of(8) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("{} size {} is not a positive multiple of 8 bytes", path.display(), bytes.len()),
        ));
    }
    let frames = bytes.len() / 8;
    let mut out = Vec::with_capacity(frames);
    for chunk in bytes.chunks_exact(8) {
        let l = f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
        let r = f32::from_le_bytes([chunk[4], chunk[5], chunk[6], chunk[7]]);
        if !l.is_finite() || !r.is_finite() {
            return Err(io::Error::new(io::ErrorKind::InvalidData, format!("non-finite sample in {}", path.display())));
        }
        out.push([l, r]);
    }
    Ok(out)
}

/// Writes IEEE 754 32-bit float stereo WAV so peaks above 1.0 are preserved without clipping.
fn write_wav_f32(path: &Path, frames: &[Frame], rate: u32) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let data_bytes = (frames.len() * 8) as u32;
    let mut w = BufWriter::new(File::create(path)?);
    w.write_all(b"RIFF")?;
    w.write_all(&(36 + data_bytes).to_le_bytes())?;
    w.write_all(b"WAVE")?;
    w.write_all(b"fmt ")?;
    w.write_all(&16u32.to_le_bytes())?;
    w.write_all(&3u16.to_le_bytes())?; // IEEE float
    w.write_all(&2u16.to_le_bytes())?; // stereo
    w.write_all(&rate.to_le_bytes())?;
    w.write_all(&(rate * 8).to_le_bytes())?;
    w.write_all(&8u16.to_le_bytes())?;
    w.write_all(&32u16.to_le_bytes())?;
    w.write_all(b"data")?;
    w.write_all(&data_bytes.to_le_bytes())?;
    for &[l, r] in frames {
        w.write_all(&l.to_le_bytes())?;
        w.write_all(&r.to_le_bytes())?;
    }
    w.flush()
}

fn apply_edge_fades(frames: &mut [Frame]) {
    let fade_in = (0.004 * RATE_F).round() as usize;
    let fade_out = (0.010 * RATE_F).round() as usize;
    let n = frames.len();
    for (i, f) in frames.iter_mut().take(fade_in.min(n)).enumerate() {
        let g = smooth(i as f64 / fade_in as f64) as f32;
        f[0] *= g;
        f[1] *= g;
    }
    for i in 0..fade_out.min(n) {
        let g = smooth(i as f64 / fade_out as f64) as f32;
        let idx = n - 1 - i;
        frames[idx][0] *= g;
        frames[idx][1] *= g;
    }
}

fn peak_dbfs(frames: &[Frame]) -> f64 {
    let peak = frames.iter().flatten().fold(0.0_f64, |m, &x| m.max(f64::from(x.abs())));
    20.0 * peak.max(1e-12).log10()
}

/// Estimates onset-envelope lag in ms between `sound` and `reference` around beat positions
/// via cross-correlation of short-time (1 ms) power envelopes across [-12 ms, +12 ms].
/// Positive means `sound` arrives later than `reference`.
fn measure_beat_alignment(sound: &[Frame], reference: &[Frame], beat_frames_out: f64, beats: usize) -> (f64, f64, f64) {
    let n = sound.len().min(reference.len());
    let env = |buf: &[Frame]| -> Vec<f64> {
        let alpha = 1.0 - (-1.0 / (0.0012 * RATE_F)).exp();
        let mut lp = 0.0;
        let mut out = Vec::with_capacity(n);
        for &[l, r] in buf.iter().take(n) {
            let p = 0.5 * (f64::from(l) * f64::from(l) + f64::from(r) * f64::from(r));
            lp += alpha * (p - lp);
            out.push(lp.sqrt());
        }
        out
    };
    let e_s = env(sound);
    let e_r = env(reference);
    let max_lag = (0.012 * RATE_F).round() as isize;
    let pre = (0.015 * RATE_F).round() as isize;
    let post = (0.045 * RATE_F).round() as isize;

    let mut lags_ms = Vec::new();
    for b in 1..beats.saturating_sub(1) {
        let center = (b as f64 * beat_frames_out).round() as isize;
        let lo = center - pre;
        let hi = center + post;
        if lo - max_lag < 0 || (hi + max_lag) as usize >= n {
            continue;
        }
        let mut best_lag = 0isize;
        let mut best_corr = f64::NEG_INFINITY;
        for lag in -max_lag..=max_lag {
            let mut sum = 0.0;
            let mut ns = 0.0;
            let mut nr = 0.0;
            for i in lo..hi {
                let rs = e_s[(i + lag) as usize];
                let rr = e_r[i as usize];
                sum += rs * rr;
                ns += rs * rs;
                nr += rr * rr;
            }
            let norm = sum / (ns * nr + 1e-18).sqrt();
            if norm > best_corr {
                best_corr = norm;
                best_lag = lag;
            }
        }
        lags_ms.push(best_lag as f64 * 1000.0 / RATE_F);
    }
    if lags_ms.is_empty() {
        return (0.0, 0.0, 0.0);
    }
    lags_ms.sort_by(f64::total_cmp);
    let median = lags_ms[lags_ms.len() / 2];
    let mean = lags_ms.iter().sum::<f64>() / lags_ms.len() as f64;
    let max_abs = lags_ms.iter().fold(0.0_f64, |m, &v| m.max(v.abs()));
    (median, mean, max_abs)
}

/// Measures pre-beat energy (1 to 5 ms before each beat relative to 40 ms after each beat, in dB)
/// and returns the delta vs `reference` so pre-ringing added by a stretcher shows clearly.
fn measure_pre_beat_db(sound: &[Frame], beat_frames_out: f64, beats: usize) -> f64 {
    let n = sound.len();
    let mut vals = Vec::new();
    for b in 1..beats.saturating_sub(1) {
        let c = (b as f64 * beat_frames_out).round() as usize;
        let pre_lo = c.saturating_sub((0.005 * RATE_F).round() as usize);
        let pre_hi = c.saturating_sub((0.001 * RATE_F).round() as usize);
        let post_hi = (c + (0.040 * RATE_F).round() as usize).min(n);
        if pre_hi <= pre_lo || post_hi <= c {
            continue;
        }
        let energy = |lo: usize, hi: usize| -> f64 {
            sound[lo..hi].iter().map(|&[l, r]| f64::from(l).powi(2) + f64::from(r).powi(2)).sum::<f64>()
                / (hi - lo) as f64
        };
        let pre_e = energy(pre_lo, pre_hi);
        let post_e = energy(c, post_hi).max(1e-14);
        vals.push(10.0 * (pre_e / post_e).max(1e-14).log10());
    }
    if vals.is_empty() {
        return -140.0;
    }
    vals.sort_by(f64::total_cmp);
    vals[vals.len() / 2]
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

fn round3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

fn main() -> io::Result<()> {
    let mut songs_dir: Option<PathBuf> = None;
    let mut spec_path: Option<PathBuf> = None;
    let mut out_dir: Option<PathBuf> = None;

    let mut args = env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--songs-dir" => songs_dir = Some(PathBuf::from(args.next().expect("--songs-dir needs a path"))),
            "--spec" => spec_path = Some(PathBuf::from(args.next().expect("--spec needs a path"))),
            "--out" => out_dir = Some(PathBuf::from(args.next().expect("--out needs a path"))),
            other => {
                eprintln!(
                    "unknown option {other}. Usage: key_lock_song_clips --songs-dir DIR --spec SPEC_JSON --out OUT_DIR"
                );
                std::process::exit(2);
            }
        }
    }

    let songs_dir = songs_dir.expect("--songs-dir is required");
    let spec_path = spec_path.expect("--spec is required");
    let out_dir = out_dir.expect("--out is required");
    let wav_dir = out_dir.join("wav");
    fs::create_dir_all(&wav_dir)?;

    let spec_val: Value = serde_json::from_str(&fs::read_to_string(&spec_path)?)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    let songs = spec_val
        .as_array()
        .or_else(|| spec_val.get("songs").and_then(Value::as_array))
        .expect("spec JSON must be an array or have a 'songs' array");

    type MakeStretch = fn(u32) -> Box<dyn Stretch>;
    let machines: [(&str, &str, MakeStretch); 3] = [
        ("own", "Our engine", stretch_own::make),
        ("bungee", "Bungee", stretch_bungee::make),
        ("signalsmith", "Signalsmith", stretch_signalsmith::make),
    ];

    let mut meta_songs = Vec::new();
    let mut all_measures = Vec::new();

    for entry in songs {
        let id = entry["id"].as_str().expect("song.id");
        let file = entry["file"].as_str().expect("song.file");
        let title = entry["title"].as_str().unwrap_or(id);
        let artist = entry["artist"].as_str().unwrap_or("");
        let listen = entry["listen"].as_str().unwrap_or("");
        let first = entry["first"].as_f64().expect("song.first");
        let beat = entry["beat"].as_f64().expect("song.beat");
        let start_beat = entry["start_beat"].as_u64().expect("song.start_beat") as usize;
        let beats = entry["beats"].as_u64().expect("song.beats") as usize;
        let percent = entry["percent"].as_f64().expect("song.percent");

        let song = read_f32_stereo(&songs_dir.join(file))?;
        let start_frame = first + start_beat as f64 * beat;
        let end_frame = start_frame + beats as f64 * beat;
        assert!(
            start_frame >= MIN_PREROLL_SEC * RATE_F,
            "{id}: start_frame {start_frame:.0} gives less than {MIN_PREROLL_SEC}s pre-roll"
        );
        assert!(
            end_frame <= song.len() as f64,
            "{id}: end_frame {end_frame:.0} exceeds song length {} frames",
            song.len()
        );

        let speed = 1.0 + percent / 100.0;
        let beat_frames_out = beat / speed;
        let clip_frames = (beats as f64 * beat_frames_out).round() as usize;
        let ref_frames = (beats as f64 * beat).round() as usize;
        let start_idx = start_frame.round() as usize;

        let ride = Ride::steady(start_frame, percent);
        let ref_slice: Vec<Frame> =
            (0..ref_frames).map(|i| song.get(start_idx + i).copied().unwrap_or(SILENCE)).collect();
        let no_kl = without_key_lock(&song, &ride, clip_frames);

        let mut versions: Vec<(&str, &str, Vec<Frame>)> = Vec::with_capacity(4);
        for (vid, vname, make_fn) in machines {
            let mut m = make_fn(RATE);
            let out = play(m.as_mut(), &song, &ride, clip_frames);
            versions.push((vid, vname, out));
        }
        versions.push(("no-key-lock", "No key lock", no_kl.clone()));

        let ref_pre_beat = measure_pre_beat_db(&no_kl, beat_frames_out, beats);
        let mut meas_map = serde_json::Map::new();
        meas_map.insert(
            "original".to_string(),
            json!({
                "raw_lufs": round2(loudness(&ref_slice, RATE)),
                "peak_dbfs": round2(peak_dbfs(&ref_slice)),
                "duration_sec": round3(ref_slice.len() as f64 / RATE_F),
            }),
        );

        // Pairwise spectral distance between the three key-lock engines.
        let dist_own_bungee = round2(distance(&versions[0].2, &versions[1].2, RATE));
        let dist_own_ss = round2(distance(&versions[0].2, &versions[2].2, RATE));
        let dist_bungee_ss = round2(distance(&versions[1].2, &versions[2].2, RATE));

        let mut clips_meta = Vec::new();
        for (vid, vname, mut audio) in versions {
            let (med_lag, mean_lag, max_lag) = measure_beat_alignment(&audio, &no_kl, beat_frames_out, beats);
            let pre_beat = measure_pre_beat_db(&audio, beat_frames_out, beats);
            let m = json!({
                "raw_lufs": round2(loudness(&audio, RATE)),
                "peak_dbfs": round2(peak_dbfs(&audio)),
                "level_vs_original_db": round2(louder(&audio, &ref_slice)),
                "highs_vs_original_db": round2(louder_highs(&audio, &ref_slice, RATE)),
                "mono_sum_vs_original_db": round2(hollow(&audio, &ref_slice, RATE)),
                "distance_vs_no_key_lock_db": round2(distance(&audio, &no_kl, RATE)),
                "beat_lag_median_ms": round2(med_lag),
                "beat_lag_mean_ms": round2(mean_lag),
                "beat_lag_max_abs_ms": round2(max_lag),
                "pre_beat_1_5ms_db": round2(pre_beat),
                "pre_beat_excess_db": round2(pre_beat - ref_pre_beat),
            });
            meas_map.insert(vid.to_string(), m);

            apply_edge_fades(&mut audio);
            let fname = format!("{id}-{vid}.wav");
            write_wav_f32(&wav_dir.join(&fname), &audio, RATE)?;
            clips_meta.push(json!({
                "id": vid,
                "name": vname,
                "wav": fname,
            }));
        }

        let mut ref_out = ref_slice;
        apply_edge_fades(&mut ref_out);
        let ref_fname = format!("{id}-original.wav");
        write_wav_f32(&wav_dir.join(&ref_fname), &ref_out, RATE)?;

        let base_bpm = 60.0 * RATE_F / beat;
        let pct_label = if percent >= 0.0 { format!("+{}%", percent as i32) } else { format!("{}%", percent as i32) };

        meta_songs.push(json!({
            "id": id,
            "title": title,
            "artist": artist,
            "listen": listen,
            "percent": percent,
            "percentLabel": pct_label,
            "baseBpm": round2(base_bpm),
            "bpm": round2(base_bpm * speed),
            "startBeat": start_beat,
            "beats": beats,
            "durationSec": round3(clip_frames as f64 / RATE_F),
            "reference": {
                "id": "original",
                "name": "The song itself, at its own tempo",
                "wav": ref_fname,
                "durationSec": round3(ref_out.len() as f64 / RATE_F),
            },
            "clips": clips_meta,
        }));

        all_measures.push(json!({
            "id": id,
            "percent": percent,
            "start_beat": start_beat,
            "beats": beats,
            "start_sec": round2(start_frame / RATE_F),
            "duration_sec": round3(clip_frames as f64 / RATE_F),
            "pairwise_distance_db": {
                "own_vs_bungee": dist_own_bungee,
                "own_vs_signalsmith": dist_own_ss,
                "bungee_vs_signalsmith": dist_bungee_ss,
            },
            "versions": meas_map,
        }));

        println!(
            "  Rendered {id} ({pct_label}, {beats} beats, {:.2}s, pre-roll {:.2}s)",
            clip_frames as f64 / RATE_F,
            start_frame / RATE_F
        );
    }

    fs::write(
        out_dir.join("meta.json"),
        serde_json::to_string_pretty(&json!({ "songs": meta_songs })).unwrap() + "\n",
    )?;
    fs::write(
        out_dir.join("measurements.json"),
        serde_json::to_string_pretty(&json!({ "rate": RATE, "songs": all_measures })).unwrap() + "\n",
    )?;
    println!("Done: {} songs written to {}", meta_songs.len(), out_dir.display());
    Ok(())
}
