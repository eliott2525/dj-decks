#!/usr/bin/env python3
"""Normalize key-lock listening clips to equal BS.1770 loudness (-18.0 LUFS), encode lossless
16-bit 44.1 kHz stereo FLAC (< 1 MB each), write clips.json, and summarize measurements."""

import argparse
import json
import math
import re
import struct
import subprocess
import tempfile
from pathlib import Path

TARGET_LUFS = -18.0
MAX_CLIP_BYTES = 1_000_000


def measure_ffmpeg_lufs_and_peak(path: Path) -> tuple[float, float]:
    """Return (integrated_lufs, sample_peak_dbfs) using ffmpeg ebur128 + volumedetect."""
    proc = subprocess.run(
        ["ffmpeg", "-nostats", "-i", str(path), "-filter_complex", "ebur128=peak=sample", "-f", "null", "-"],
        text=True,
        capture_output=True,
        check=True,
    )
    i_matches = re.findall(r"^\s*I:\s*(-?\d+(?:\.\d+)?)\s*LUFS", proc.stderr, re.MULTILINE)
    p_matches = re.findall(r"^\s*Peak:\s*(-?\d+(?:\.\d+)?)\s*dBFS", proc.stderr, re.MULTILINE)
    if not i_matches:
        raise RuntimeError(f"Could not read ebur128 integrated LUFS for {path}")
    lufs = float(i_matches[-1])
    peak = float(p_matches[-1]) if p_matches else -99.0
    return lufs, peak


def wav_duration_sec(path: Path) -> float:
    data = path.read_bytes()
    pos = 12
    rate = channels = bits = 0
    data_len = 0
    while pos + 8 <= len(data):
        cid = data[pos : pos + 4]
        csize = struct.unpack_from("<I", data, pos + 4)[0]
        body = data[pos + 8 : pos + 8 + csize]
        pos += 8 + csize + (csize & 1)
        if cid == b"fmt " and len(body) >= 16:
            _, channels, rate, _, _, bits = struct.unpack_from("<HHIIHH", body, 0)
        elif cid == b"data":
            data_len = csize
    frame_bytes = channels * (bits // 8)
    return (data_len / frame_bytes) / rate if frame_bytes and rate else 0.0


def encode_normalized_flac(src_wav: Path, dst_flac: Path, target_lufs: float) -> tuple[float, float, int]:
    """Scale `src_wav` to `target_lufs` (respecting -0.3 dBFS peak ceiling), encode 16-bit FLAC,
    and verify exact LUFS with ffmpeg ebur128."""
    dst_flac.parent.mkdir(parents=True, exist_ok=True)
    cur_lufs, cur_peak = measure_ffmpeg_lufs_and_peak(src_wav)
    gain_db = target_lufs - cur_lufs
    if cur_peak + gain_db > -0.3:
        gain_db = -0.3 - cur_peak

    def run_encode(db: float) -> tuple[float, float]:
        subprocess.run(
            [
                "ffmpeg",
                "-y",
                "-loglevel",
                "error",
                "-i",
                str(src_wav),
                "-af",
                f"volume={db:.4f}dB",
                "-sample_fmt",
                "s16",
                "-c:a",
                "flac",
                "-compression_level",
                "8",
                str(dst_flac),
            ],
            check=True,
        )
        return measure_ffmpeg_lufs_and_peak(dst_flac)

    meas_lufs, meas_peak = run_encode(gain_db)
    err = target_lufs - meas_lufs
    if abs(err) > 0.08 and meas_peak + err <= -0.3:
        meas_lufs, meas_peak = run_encode(gain_db + err)

    size = dst_flac.stat().st_size
    if size >= MAX_CLIP_BYTES:
        raise RuntimeError(f"{dst_flac.name} is {size} bytes (limit {MAX_CLIP_BYTES})")
    return meas_lufs, meas_peak, size


def main() -> None:
    parser = argparse.ArgumentParser(description="Pack loudness-matched key-lock FLAC clips and clips.json.")
    parser.add_argument("--work-dir", type=Path, required=True, help="Output directory from key_lock_clips")
    parser.add_argument("--out-dir", type=Path, required=True, help="Target chapters/02-the-sound-engine/key-lock dir")
    parser.add_argument("--target-lufs", type=float, default=TARGET_LUFS)
    args = parser.parse_args()

    meta = json.loads((args.work_dir / "meta.json").read_text())
    wav_dir = args.work_dir / "wav"
    args.out_dir.mkdir(parents=True, exist_ok=True)

    # Remove stale FLAC files from any previous run so the folder stays clean.
    for old in args.out_dir.glob("*.flac"):
        old.unlink()

    # Choose the loudest safe target across every clip in every set so all clips share one exact LUFS without clipping.
    safe_target = args.target_lufs
    raw_stats: dict[str, tuple[float, float]] = {}
    for s in meta["sets"]:
        for c in s["clips"]:
            wpath = wav_dir / c["wav"]
            lufs, peak = measure_ffmpeg_lufs_and_peak(wpath)
            raw_stats[c["wav"]] = (lufs, peak)
            max_lufs_for_clip = lufs + (-0.4 - peak)
            safe_target = min(safe_target, max_lufs_for_clip)
    safe_target = math.floor(safe_target * 10.0) / 10.0
    print(f"Packing all clips to {safe_target:.1f} LUFS (requested {args.target_lufs:.1f} LUFS)...")

    sets_out = []
    min_lufs = 999.0
    max_lufs = -999.0
    max_bytes = 0
    total_bytes = 0
    min_dur = 999.0
    max_dur = 0.0

    for s in meta["sets"]:
        clips_out = []
        dur_sec = float(s["durationSec"])
        min_dur = min(min_dur, dur_sec)
        max_dur = max(max_dur, dur_sec)
        for c in s["clips"]:
            src_wav = wav_dir / c["wav"]
            fname = c["wav"].replace(".wav", ".flac")
            lufs, peak, size = encode_normalized_flac(src_wav, args.out_dir / fname, safe_target)
            min_lufs = min(min_lufs, lufs)
            max_lufs = max(max_lufs, lufs)
            max_bytes = max(max_bytes, size)
            total_bytes += size
            clips_out.append(
                {
                    "id": c["id"],
                    "name": c["name"],
                    "file": fname,
                    "lufs": round(lufs, 2),
                    "peakDbfs": round(peak, 2),
                    "bytes": size,
                }
            )
        sets_out.append(
            {
                "id": s["id"],
                "pieceId": s["pieceId"],
                "pieceShortTitle": s["pieceShortTitle"],
                "pieceTitle": s["pieceTitle"],
                "percent": s["percent"],
                "percentSlug": s["percentSlug"],
                "percentLabel": s["percentLabel"],
                "title": s["title"],
                "note": s["note"],
                "bpm": s["bpm"],
                "baseBpm": s["baseBpm"],
                "bars": s["bars"],
                "beats": s["beats"],
                "durationSec": round(wav_duration_sec(wav_dir / s["clips"][0]["wav"]), 3),
                "clips": clips_out,
            }
        )
        print(
            f"  {s['id']:15s}: {len(clips_out)} clips, {s['durationSec']:.2f}s, "
            f"{min(x['lufs'] for x in clips_out):.2f}..{max(x['lufs'] for x in clips_out):.2f} LUFS, "
            f"max {max(x['bytes'] for x in clips_out) / 1024:.0f} KiB"
        )

    manifest = {
        "version": 1,
        "folder": "key-lock",
        "loudnessLufs": safe_target,
        "sets": sets_out,
    }
    manifest_path = args.out_dir / "clips.json"
    manifest_path.write_text(json.dumps(manifest, indent=2) + "\n")
    print(
        f"\nWrote {manifest_path}: {len(sets_out)} sets, "
        f"{sum(len(s['clips']) for s in sets_out)} FLAC files, "
        f"{total_bytes / (1024 * 1024):.2f} MiB total, max {max_bytes / 1024:.1f} KiB/clip, "
        f"loudness {min_lufs:.2f}..{max_lufs:.2f} LUFS, duration {min_dur:.2f}..{max_dur:.2f} s"
    )

    meas_path = args.work_dir / "measurements.json"
    if meas_path.exists():
        meas = json.loads(meas_path.read_text())
        print("\nDistance to perfect (dB; lower is closer):")
        versions = [c["id"] for c in sets_out[0]["clips"] if c["id"] != "perfect"]
        hdr = f"{'piece-tempo':15s} " + " ".join(f"{v:>12s}" for v in versions)
        print(hdr)
        for row in meas["sets"]:
            vals = []
            for v in versions:
                m = row["versions"].get(v)
                vals.append(f"{m['distance_db']:12.2f}" if m else f"{'-':>12s}")
            print(f"{row['piece'] + '-' + row['slug']:15s} " + " ".join(vals))


if __name__ == "__main__":
    main()
