#!/usr/bin/env python3
"""Pack loudness-matched lossless FLAC blind-test clips and clips.json for chapters/02-the-sound-engine/loops/."""

import argparse
import json
import math
import re
import subprocess
import tempfile
from pathlib import Path

from analyze import k_weighted_lufs, read_wav, write_wav_16

TARGET_LUFS = -23.7
MAX_CLIP_BYTES = 1_000_000


def measure_ffmpeg_lufs(path: Path) -> float:
    """Measure integrated BS.1770 loudness with ffmpeg's ebur128 filter."""
    proc = subprocess.run(
        ["ffmpeg", "-nostats", "-i", str(path), "-filter_complex", "ebur128", "-f", "null", "-"],
        text=True,
        capture_output=True,
        check=True,
    )
    matches = re.findall(r"^\s*I:\s*(-?\d+(?:\.\d+)?)\s*LUFS", proc.stderr, re.MULTILINE)
    if not matches:
        raise RuntimeError(f"Could not read ebur128 integrated LUFS for {path}")
    return float(matches[-1])


def encode_flac(src_wav: Path, dst_flac: Path, mono: bool = False) -> None:
    dst_flac.parent.mkdir(parents=True, exist_ok=True)
    cmd = ["ffmpeg", "-y", "-loglevel", "error", "-i", str(src_wav)]
    if mono:
        cmd += ["-ac", "1"]
    cmd += ["-sample_fmt", "s16", "-c:a", "flac", "-compression_level", "8", str(dst_flac)]
    subprocess.run(cmd, check=True)


def normalize_to_flac(left: list[float], right: list[float], rate: int, dst_flac: Path, target_lufs: float = TARGET_LUFS, mono: bool = False) -> tuple[float, int]:
    """Scale stereo audio to exact target LUFS, encode lossless 16-bit FLAC, and verify with ebur128."""
    cur = k_weighted_lufs(left, right, rate)
    scale = 10.0 ** ((target_lufs - cur) / 20.0)
    peak = max(max(abs(x) for x in left), max(abs(x) for x in right), 1e-9)
    if peak * scale > 0.98:
        scale = 0.98 / peak
    sl = [x * scale for x in left]
    sr = [x * scale for x in right]

    with tempfile.NamedTemporaryFile(suffix=".wav", delete=False) as tmp:
        tmp_wav = Path(tmp.name)
    try:
        write_wav_16(tmp_wav, sl, sr, rate)
        encode_flac(tmp_wav, dst_flac, mono=mono)
        # Fine second pass using ffmpeg's exact ebur128 integrated reading so all clips agree within 0.1 LUFS.
        measured = measure_ffmpeg_lufs(dst_flac)
        err = target_lufs - measured
        if abs(err) > 0.12:
            scale2 = 10.0 ** (err / 20.0)
            if peak * scale * scale2 <= 0.98:
                sl = [x * scale2 for x in sl]
                sr = [x * scale2 for x in sr]
                write_wav_16(tmp_wav, sl, sr, rate)
                encode_flac(tmp_wav, dst_flac, mono=mono)
                measured = measure_ffmpeg_lufs(dst_flac)
    finally:
        tmp_wav.unlink(missing_ok=True)

    size = dst_flac.stat().st_size
    if size >= MAX_CLIP_BYTES:
        raise RuntimeError(f"{dst_flac} is {size} bytes (limit {MAX_CLIP_BYTES})")
    return measured, size


def render_our_4beat_loop(
    left: list[float],
    right: list[float],
    rate: int,
    meta: dict,
    laps: int,
    blend_ms: float | None,
    curve: str,
) -> tuple[list[float], list[float]]:
    """Render our exact 4-beat loop (beats 8-12) with 40 ms quintic (core::blend_at), 10 ms cosine, or straight."""
    s0 = int(round(meta["loop_start_frame"]))
    loop_len = float(meta["loop_length_frames"])

    total = int(math.floor(laps * loop_len + 0.5))
    if blend_ms is None:
        # No jump, from the same beat on. The browser starts the clip again at its end, so that one place gets our blend.
        # Without it, the clip that must sound perfect would hold a cut.
        frames = int(math.floor(40.0 * rate / 1000.0))
        out = []
        for side in (left, right):
            clip = list(side[s0 : s0 + total])
            for i in range(frames):
                t = i / frames
                w = t * t * t * (10.0 + t * (6.0 * t - 15.0))
                at = total - frames + i
                clip[at] = (1.0 - w) * clip[at] + w * side[s0 - frames + i]
            out.append(clip)
        return out[0], out[1]

    b_frames = int(math.floor(blend_ms * rate / 1000.0))
    out_l: list[float] = []
    out_r: list[float] = []

    for lap in range(laps):
        o_prev = int(math.floor(lap * loop_len + 0.5))
        o_next = int(math.floor((lap + 1) * loop_len + 0.5))
        step_len = o_next - o_prev
        for k in range(step_len):
            out_l.append(left[s0 + k])
            out_r.append(right[s0 + k])
        # Apply blend ending right at the jump into the next lap (also wraps end of last lap into lap 0).
        if b_frames > 0:
            for i in range(b_frames):
                idx = len(out_l) - b_frames + i
                old_pos = s0 + step_len - b_frames + i
                new_pos = s0 - b_frames + i
                t = i / b_frames
                if curve == "cosine":
                    w = 0.5 - 0.5 * math.cos(math.pi * t)
                else:
                    # Exact quintic curve of core::blend_at (engine/core/src/fade.rs).
                    w = t * t * t * (10.0 + t * (6.0 * t - 15.0))
                out_l[idx] = (1.0 - w) * left[old_pos] + w * left[new_pos]
                out_r[idx] = (1.0 - w) * right[old_pos] + w * right[new_pos]

    return out_l, out_r


def convert_external_clip(src: Path, dst_flac: Path, target_lufs: float = TARGET_LUFS) -> tuple[float, int]:
    """Read an external FLAC or WAV clip (Mixxx / OpenDeck), match exact LUFS, and write lossless FLAC."""
    with tempfile.NamedTemporaryFile(suffix=".wav", delete=False) as tmp:
        tmp_wav = Path(tmp.name)
    try:
        subprocess.run(
            ["ffmpeg", "-y", "-loglevel", "error", "-i", str(src), "-ar", "44100", "-ac", "2", "-c:a", "pcm_s24le", str(tmp_wav)],
            check=True,
        )
        rate, _, _, l, r = read_wav(tmp_wav)
    finally:
        tmp_wav.unlink(missing_ok=True)
    return normalize_to_flac(l, r, rate, dst_flac, target_lufs=target_lufs, mono=False)


def main() -> None:
    parser = argparse.ArgumentParser(description="Pack blind-test FLAC clips and clips.json.")
    parser.add_argument("--lab-dir", type=Path, required=True, help="Directory with WAVs from loop_lab")
    parser.add_argument("--track-wav", type=Path, required=True, help="124 BPM track WAV from make_track.py")
    parser.add_argument("--track-meta", type=Path, required=True, help="124 BPM track JSON from make_track.py")
    parser.add_argument("--mixxx-clip", type=Path, help="Optional Mixxx loop clip (.flac or .wav)")
    parser.add_argument("--opendeck-clip", type=Path, help="Optional OpenDeck loop clip (.flac or .wav)")
    parser.add_argument("--out-dir", type=Path, required=True, help="Output directory (e.g. chapters/02-the-sound-engine/loops)")
    args = parser.parse_args()

    args.out_dir.mkdir(parents=True, exist_ok=True)
    meta = json.loads(args.track_meta.read_text())
    rate, _, _, t_l, t_r = read_wav(args.track_wav)

    pieces = []

    # 1. Head-to-head 4-beat loop piece comparing our engine blends + Mixxx + OpenDeck + No jump.
    bar_clips = []
    for cid, label, blend_ms, curve in [
        ("winner", "Our engine (40 ms blend)", 40.0, "quintic"),
        ("drawing", "Chapter 2 drawing (10 ms blend)", 10.0, "cosine"),
        ("straight", "No jump (check)", None, "none"),
    ]:
        fname = f"track124-laps-{cid}.flac"
        cl, cr = render_our_4beat_loop(t_l, t_r, rate, meta, laps=3, blend_ms=blend_ms, curve=curve)
        lufs, size = normalize_to_flac(cl, cr, rate, args.out_dir / fname, target_lufs=TARGET_LUFS, mono=False)
        bar_clips.append({"id": cid, "name": label, "file": fname, "lufs": round(lufs, 2), "bytes": size})
        print(f"  {fname}: {lufs:.2f} LUFS, {size / 1024:.1f} KiB")

    if args.mixxx_clip and args.mixxx_clip.exists():
        fname = "track124-laps-mixxx.flac"
        lufs, size = convert_external_clip(args.mixxx_clip, args.out_dir / fname, target_lufs=TARGET_LUFS)
        bar_clips.append({"id": "mixxx", "name": "Mixxx 2.4", "file": fname, "lufs": round(lufs, 2), "bytes": size})
        print(f"  {fname}: {lufs:.2f} LUFS, {size / 1024:.1f} KiB")

    if args.opendeck_clip and args.opendeck_clip.exists():
        fname = "track124-laps-opendeck.flac"
        lufs, size = convert_external_clip(args.opendeck_clip, args.out_dir / fname, target_lufs=TARGET_LUFS)
        bar_clips.append({"id": "opendeck", "name": "OpenDeck", "file": fname, "lufs": round(lufs, 2), "bytes": size})
        print(f"  {fname}: {lufs:.2f} LUFS, {size / 1024:.1f} KiB")

    pieces.append(
        {
            "id": "track124-laps",
            "group": "laps",
            "shortTitle": "124 BPM track (4 beats)",
            "title": "124 BPM kick, bass and pad (4-beat loop)",
            "note": "Later laps on the beat. Compares our blends, other players and a hidden no-jump clip.",
            "bpm": 124,
            "loopBeats": 4,
            "joinAtFraction": 0.0,
            "clips": bar_clips,
        }
    )

    # 2. Calculated pieces from loop_lab, separated into Later laps and First jump (60 ms late).
    lab_specs = [
        ("drawing", "Drawing track", "Chapter 2 drawing track (1-beat loop)", 124.0),
        ("mix", "Full mix", "Full mix: kick, bass, pad and voice (1-beat loop)", 120.0),
        ("bass", "55 Hz bass", "Low bass note (1-beat loop)", 120.0),
        ("pad", "Pad chord", "Sustained pad chord (1-beat loop)", 120.0),
    ]
    variants = [
        ("winner", "Our engine (40 ms blend)"),
        ("drawing", "Chapter 2 drawing (10 ms blend)"),
        ("straight", "No jump (check)"),
    ]

    for key, short_title, full_title, bpm in lab_specs:
        beat_sec = 60.0 / bpm
        total_sec = 6.0 * beat_sec + 0.20  # 6 beats + 0.1 s side on each end (loop_lab SIDE=4410)
        for group, case, note_text, join_sec in [
            ("laps", "lap", "Later laps on the beat, with a hidden no-jump clip.", 0.10 + beat_sec),
            ("first", "late", "Only the first jump is 60 ms late. Listen for that first jump.", 0.10 + beat_sec + 0.06),
        ]:
            clips = []
            for vid, vname in variants:
                src = args.lab_dir / f"{key}-{case}-{vid}.wav"
                if not src.exists():
                    raise FileNotFoundError(f"Missing loop_lab clip: {src}")
                fname = f"{key}-{case}-{vid}.flac"
                # loop_lab WAVs are already matched to -23.7 LUFS in stereo; keep stereo FLAC so every clip
                # has the exact same -23.70 LUFS in ebur128 and identical playback gain across browsers.
                encode_flac(src, args.out_dir / fname, mono=False)
                lufs = measure_ffmpeg_lufs(args.out_dir / fname)
                size = (args.out_dir / fname).stat().st_size
                if size >= MAX_CLIP_BYTES:
                    raise RuntimeError(f"{fname} exceeds 1 MB ({size} bytes)")
                clips.append({"id": vid, "name": vname, "file": fname, "lufs": round(lufs, 2), "bytes": size})
                print(f"  {fname}: {lufs:.2f} LUFS, {size / 1024:.1f} KiB")

            join_marks = []
            for lap in range(1, 7):
                delay = 0.06 if (group == "first" and lap == 1) else 0.0
                at = (0.10 + lap * beat_sec + delay) / total_sec
                if at < 0.995:
                    join_marks.append({"at": round(at, 4), "primary": group == "laps" or lap == 1})

            pieces.append(
                {
                    "id": f"{key}-{case}",
                    "group": group,
                    "shortTitle": short_title,
                    "title": full_title,
                    "note": note_text,
                    "bpm": bpm,
                    "loopBeats": 6,
                    "joinMarks": join_marks,
                    "clips": clips,
                }
            )

    manifest = {
        "version": 1,
        "folder": "loops",
        "loudnessLufs": TARGET_LUFS,
        "pieces": pieces,
    }
    manifest_path = args.out_dir / "clips.json"
    manifest_path.write_text(json.dumps(manifest, indent=2) + "\n")
    print(f"Wrote {manifest_path} with {len(pieces)} pieces.")


if __name__ == "__main__":
    main()
