#!/usr/bin/env python3
"""Generate a deterministic 124 BPM stereo test track (kick, bass, pad, hat) as 24-bit WAV."""

import argparse
import json
import math
import struct
import wave
from pathlib import Path

RATE = 44100
BPM = 124.0
BEAT_FRAMES = RATE * 60.0 / BPM
BARS = 16
BEATS = BARS * 4
TOTAL_FRAMES = int(round(BEATS * BEAT_FRAMES))
LOOP_START_BEAT = 8
LOOP_END_BEAT = 12


def make_kick() -> list[float]:
    length = int(round(0.28 * RATE))
    out = [0.0] * length
    tau = 2.0 * math.pi
    for i in range(length):
        t = i / RATE
        phase = tau * (48.0 * t + 5.5 * (1.0 - math.exp(-t * 34.0)))
        env = math.exp(-t * 11.5) * min(1.0, (0.28 - t) * 45.0)
        out[i] = math.sin(phase) * env
    return out


def make_hat() -> list[float]:
    length = int(round(0.065 * RATE))
    out = [0.0] * length
    # Fixed LCG so the track is identical on every machine and Python version.
    state = 0x12345678
    prev = 0.0
    for i in range(length):
        state = (state * 1664525 + 1013904223) & 0xFFFFFFFF
        noise = (state / 2147483648.0) - 1.0
        hp = noise - 0.85 * prev
        prev = noise
        t = i / RATE
        env = math.exp(-t * 68.0) * min(1.0, t * 800.0)
        out[i] = hp * env
    return out


def render_track() -> tuple[list[float], list[float]]:
    left = [0.0] * TOTAL_FRAMES
    right = [0.0] * TOTAL_FRAMES
    tau = 2.0 * math.pi

    kick = make_kick()
    hat = make_hat()

    # Kicks on every beat, hats on every off-beat.
    for beat in range(BEATS):
        k_start = int(round(beat * BEAT_FRAMES))
        for i, v in enumerate(kick):
            idx = k_start + i
            if idx < TOTAL_FRAMES:
                s = v * 0.44
                left[idx] += s
                right[idx] += s

        h_start = int(round((beat + 0.5) * BEAT_FRAMES))
        for i, v in enumerate(hat):
            idx = h_start + i
            if idx < TOTAL_FRAMES:
                left[idx] += v * 0.075
                right[idx] += v * 0.095

    # Bass progression: one sustained note per bar, ringing across bar lines.
    # Bar 2 (beats 8-12) is the loop bar; bar 3 changes note so the loop join is musically real.
    bass_hz = [
        55.00, 55.00, 65.41, 73.42,
        55.00, 49.00, 65.41, 61.74,
        55.00, 55.00, 65.41, 73.42,
        49.00, 55.00, 65.41, 55.00,
    ]
    # Stereo pad chords per 2 bars (distinct chords make every bar easy to identify).
    chords = [
        (220.00, 261.63, 329.63, 392.00),  # Am7
        (174.61, 220.00, 261.63, 329.63),  # Fmaj7 (bars 2-3, includes beats 8-12)
        (196.00, 246.94, 293.66, 392.00),  # G6
        (261.63, 329.63, 392.00, 493.88),  # Cmaj7
        (220.00, 261.63, 329.63, 440.00),  # Am
        (174.61, 220.00, 261.63, 349.23),  # F
        (146.83, 220.00, 261.63, 329.63),  # Dm9
        (164.81, 246.94, 293.66, 392.00),  # Em7
    ]

    # Phase-continuous bass and pad oscillators so no step clicks exist in the source track.
    bass_phase = 0.0
    pad_phase_l = [0.0, 0.0, 0.0, 0.0]
    pad_phase_r = [0.0, 0.0, 0.0, 0.0]
    bar_frames = 4.0 * BEAT_FRAMES

    for n in range(TOTAL_FRAMES):
        bar = min(BARS - 1, int(n / bar_frames))
        beat_in_bar = (n - bar * bar_frames) / BEAT_FRAMES
        t = n / RATE

        # Smooth ducking under the kick, full sustain across bar boundaries.
        beat_frac = (n % BEAT_FRAMES) / BEAT_FRAMES
        duck = 0.45 + 0.55 * min(1.0, beat_frac / 0.22)

        f_bass = bass_hz[bar]
        # Slight upward walk on beat 3.5 so the end of the bar differs from its start.
        if beat_in_bar >= 3.5:
            f_bass *= 1.122462  # +2 semitones
        bass_phase += tau * f_bass / RATE
        b_val = (
            math.sin(bass_phase) * 0.78
            + math.sin(2.0 * bass_phase) * 0.18
            + math.sin(3.0 * bass_phase) * 0.04
        ) * 0.22 * duck

        # Gentle stereo pad with slow modulation across the whole track.
        chord = chords[bar // 2]
        pad_l = 0.0
        pad_r = 0.0
        swell = 0.75 + 0.25 * math.sin(tau * 0.18 * t + bar * 0.7)
        for idx, hz in enumerate(chord):
            detune = 1.0 + (idx - 1.5) * 0.0012
            pad_phase_l[idx] += tau * hz * detune / RATE
            pad_phase_r[idx] += tau * hz / detune / RATE
            vl = math.sin(pad_phase_l[idx]) + 0.15 * math.sin(2.0 * pad_phase_l[idx])
            vr = math.sin(pad_phase_r[idx]) + 0.15 * math.sin(2.0 * pad_phase_r[idx])
            pan = 0.35 + 0.30 * (idx / 3.0)
            pad_l += vl * (1.0 - pan)
            pad_r += vr * pan

        pad_scale = 0.055 * swell
        # Short fade-out at the very end of the track.
        tail = 1.0
        rem = TOTAL_FRAMES - 1 - n
        if rem < 2205:
            tail = rem / 2205.0

        left[n] = (left[n] + b_val + pad_l * pad_scale) * tail
        right[n] = (right[n] + b_val + pad_r * pad_scale) * tail

    # Scale peak to -6 dBFS (0.5) so no limiter or clipping triggers during overlap blends.
    peak = max(max(abs(x) for x in left), max(abs(x) for x in right), 1e-9)
    scale = 0.50 / peak
    for n in range(TOTAL_FRAMES):
        left[n] *= scale
        right[n] *= scale

    return left, right


def write_wav_24(path: Path, left: list[float], right: list[float], rate: int) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    buf = bytearray(len(left) * 6)
    pos = 0
    max_int = 8388607
    for l_val, r_val in zip(left, right):
        li = max(-8388608, min(max_int, int(round(l_val * max_int))))
        ri = max(-8388608, min(max_int, int(round(r_val * max_int))))
        if li < 0:
            li += 1 << 24
        if ri < 0:
            ri += 1 << 24
        buf[pos] = li & 0xFF
        buf[pos + 1] = (li >> 8) & 0xFF
        buf[pos + 2] = (li >> 16) & 0xFF
        buf[pos + 3] = ri & 0xFF
        buf[pos + 4] = (ri >> 8) & 0xFF
        buf[pos + 5] = (ri >> 16) & 0xFF
        pos += 6

    with wave.open(str(path), "wb") as wf:
        wf.setnchannels(2)
        wf.setsampwidth(3)
        wf.setframerate(rate)
        wf.writeframes(buf)


def main() -> None:
    parser = argparse.ArgumentParser(description="Generate the 124 BPM loop test track.")
    parser.add_argument("output", type=Path, help="Output WAV path")
    parser.add_argument("--meta", type=Path, help="Optional JSON metadata path")
    args = parser.parse_args()

    left, right = render_track()
    write_wav_24(args.output, left, right, RATE)

    loop_start_frame = LOOP_START_BEAT * BEAT_FRAMES
    loop_end_frame = LOOP_END_BEAT * BEAT_FRAMES
    meta = {
        "sample_rate": RATE,
        "channels": 2,
        "bit_depth": 24,
        "bpm": BPM,
        "first_beat_sec": 0.0,
        "bars": BARS,
        "frames": TOTAL_FRAMES,
        "duration_sec": TOTAL_FRAMES / RATE,
        "beat_frames": BEAT_FRAMES,
        "loop_start_beat": LOOP_START_BEAT,
        "loop_end_beat": LOOP_END_BEAT,
        "loop_start_frame": loop_start_frame,
        "loop_end_frame": loop_end_frame,
        "loop_length_frames": loop_end_frame - loop_start_frame,
        "loop_start_sec": loop_start_frame / RATE,
        "loop_end_sec": loop_end_frame / RATE,
        "loop_length_sec": (loop_end_frame - loop_start_frame) / RATE,
    }
    if args.meta:
        args.meta.parent.mkdir(parents=True, exist_ok=True)
        args.meta.write_text(json.dumps(meta, indent=2) + "\n")
    print(
        f"Wrote {args.output} ({TOTAL_FRAMES} frames, {TOTAL_FRAMES / RATE:.3f} s, "
        f"{RATE} Hz 24-bit stereo, {BPM} BPM, loop beats {LOOP_START_BEAT}-{LOOP_END_BEAT})"
    )


if __name__ == "__main__":
    main()
