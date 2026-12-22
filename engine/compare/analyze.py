#!/usr/bin/env python3
"""Compare a recorded loop WAV against the original track, report loop bounds and audio changes,
and optionally export a phase-aligned, loudness-matched clip for the blind test."""

import argparse
import json
import math
import struct
import subprocess
import tempfile
from pathlib import Path

try:
    import numpy as np
except ImportError:
    np = None


def read_wav(path: Path) -> tuple[int, int, int, list[float], list[float]]:
    """Read 16/24/32-bit PCM or 32-bit IEEE float WAV without external libraries."""
    data = path.read_bytes()
    if len(data) < 12 or data[0:4] != b"RIFF" or data[8:12] != b"WAVE":
        raise ValueError(f"{path} is not a RIFF WAVE file")

    pos = 12
    fmt_tag = None
    channels = 0
    rate = 0
    bits = 0
    pcm = b""
    while pos + 8 <= len(data):
        chunk_id = data[pos : pos + 4]
        chunk_size = struct.unpack_from("<I", data, pos + 4)[0]
        body = data[pos + 8 : pos + 8 + chunk_size]
        pos += 8 + chunk_size + (chunk_size & 1)
        if chunk_id == b"fmt ":
            fmt_tag, channels, rate, _, _, bits = struct.unpack_from("<HHIIHH", body, 0)
            if fmt_tag == 0xFFFE and len(body) >= 40:
                # WAVE_FORMAT_EXTENSIBLE: subformat GUID starts at byte 24.
                sub_tag = struct.unpack_from("<H", body, 24)[0]
                fmt_tag = sub_tag
        elif chunk_id == b"data":
            pcm = body

    if fmt_tag not in (1, 3):
        raise ValueError(f"Unsupported WAV format tag {fmt_tag} in {path}")
    if channels not in (1, 2):
        raise ValueError(f"Unsupported channel count {channels} in {path}")

    bytes_per_sample = bits // 8
    frame_size = bytes_per_sample * channels
    n_frames = len(pcm) // frame_size

    if np is not None:
        if fmt_tag == 3 and bits == 32:
            raw = np.frombuffer(pcm[: n_frames * frame_size], dtype="<f4").astype(np.float64)
        elif fmt_tag == 1 and bits == 16:
            raw = np.frombuffer(pcm[: n_frames * frame_size], dtype="<i2").astype(np.float64) / 32768.0
        elif fmt_tag == 1 and bits == 32:
            raw = np.frombuffer(pcm[: n_frames * frame_size], dtype="<i4").astype(np.float64) / 2147483648.0
        elif fmt_tag == 1 and bits == 24:
            b = np.frombuffer(pcm[: n_frames * frame_size], dtype=np.uint8).reshape(-1, 3)
            vals = b[:, 0].astype(np.int32) | (b[:, 1].astype(np.int32) << 8) | (b[:, 2].astype(np.int32) << 16)
            vals = np.where(vals >= 0x800000, vals - 0x1000000, vals)
            raw = vals.astype(np.float64) / 8388608.0
        else:
            raise ValueError(f"Unsupported WAV bit depth {bits} (fmt {fmt_tag})")
        if channels == 1:
            arr_l = raw.tolist()
            arr_r = arr_l[:]
        else:
            stereo = raw.reshape(n_frames, 2)
            arr_l = stereo[:, 0].tolist()
            arr_r = stereo[:, 1].tolist()
        return rate, channels, bits, arr_l, arr_r

    left = [0.0] * n_frames
    right = [0.0] * n_frames
    if fmt_tag == 3 and bits == 32:
        vals = struct.unpack_from(f"<{n_frames * channels}f", pcm, 0)
        if channels == 1:
            left = list(vals)
            right = list(vals)
        else:
            left = list(vals[0::2])
            right = list(vals[1::2])
    elif fmt_tag == 1 and bits == 16:
        vals = struct.unpack_from(f"<{n_frames * channels}h", pcm, 0)
        scale = 1.0 / 32768.0
        if channels == 1:
            left = [v * scale for v in vals]
            right = left[:]
        else:
            left = [v * scale for v in vals[0::2]]
            right = [v * scale for v in vals[1::2]]
    elif fmt_tag == 1 and bits == 32:
        vals = struct.unpack_from(f"<{n_frames * channels}i", pcm, 0)
        scale = 1.0 / 2147483648.0
        if channels == 1:
            left = [v * scale for v in vals]
            right = left[:]
        else:
            left = [v * scale for v in vals[0::2]]
            right = [v * scale for v in vals[1::2]]
    elif fmt_tag == 1 and bits == 24:
        scale = 1.0 / 8388608.0
        idx = 0
        for i in range(n_frames):
            v0 = pcm[idx] | (pcm[idx + 1] << 8) | (pcm[idx + 2] << 16)
            if v0 >= 0x800000:
                v0 -= 0x1000000
            idx += 3
            if channels == 2:
                v1 = pcm[idx] | (pcm[idx + 1] << 8) | (pcm[idx + 2] << 16)
                if v1 >= 0x800000:
                    v1 -= 0x1000000
                idx += 3
            else:
                v1 = v0
            left[i] = v0 * scale
            right[i] = v1 * scale
    else:
        raise ValueError(f"Unsupported WAV bit depth {bits} (fmt {fmt_tag})")

    return rate, channels, bits, left, right


def write_wav_16(path: Path, left: list[float], right: list[float], rate: int) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    n = len(left)
    interleaved = [0] * (2 * n)
    for i in range(n):
        lv = max(-1.0, min(1.0, left[i]))
        rv = max(-1.0, min(1.0, right[i]))
        interleaved[2 * i] = max(-32768, min(32767, int(round(lv * 32767.0))))
        interleaved[2 * i + 1] = max(-32768, min(32767, int(round(rv * 32767.0))))
    pcm = struct.pack(f"<{2 * n}h", *interleaved)
    header = struct.pack(
        "<4sI4s4sIHHIIHH4sI",
        b"RIFF",
        36 + len(pcm),
        b"WAVE",
        b"fmt ",
        16,
        1,
        2,
        rate,
        rate * 4,
        4,
        16,
        b"data",
        len(pcm),
    )
    path.write_bytes(header + pcm)


def resample_linear(samples: list[float], src_rate: int, dst_rate: int) -> list[float]:
    if src_rate == dst_rate:
        return samples
    ratio = src_rate / dst_rate
    out_len = int(round(len(samples) / ratio))
    out = [0.0] * out_len
    n = len(samples)
    for i in range(out_len):
        p = i * ratio
        k = int(p)
        f = p - k
        if k + 1 < n:
            out[i] = samples[k] * (1.0 - f) + samples[k + 1] * f
        elif k < n:
            out[i] = samples[k]
    return out


def rms_db(samples: list[float]) -> float:
    if not samples:
        return -160.0
    mean_sq = sum(x * x for x in samples) / len(samples)
    return 10.0 * math.log10(max(mean_sq, 1e-16))


def k_weighted_lufs(left: list[float], right: list[float], rate: int = 44100) -> float:
    """Measure integrated BS.1770 K-weighted loudness (LUFS) on 400 ms blocks (100 ms hop)."""
    # Exact 44.1 kHz K-weighting biquad coefficients (matching loop_lab / BS.1770-4).
    if rate != 44100:
        left = resample_linear(left, rate, 44100)
        right = resample_linear(right, rate, 44100)
    stages = (
        (1.53084123005, -2.65097999515, 1.16907907992, -1.66365511326, 0.71259542807),
        (1.0, -2.0, 1.0, -1.98916967363, 0.98919903579),
    )

    def filter_ch(ch: list[float]) -> list[float]:
        y = list(ch)
        for b0, b1, b2, a1, a2 in stages:
            u = 0.0
            v = 0.0
            for i, x in enumerate(y):
                out = b0 * x + u
                u = b1 * x - a1 * out + v
                v = b2 * x - a2 * out
                y[i] = out
        return y

    fl = filter_ch(left)
    fr = filter_ch(right)
    block = 17640  # 400 ms at 44.1 kHz
    hop = 4410     # 100 ms at 44.1 kHz
    n = min(len(fl), len(fr))
    if n < block:
        mean_p = (sum(x * x for x in fl) + sum(x * x for x in fr)) / max(1, n)
        return -0.691 + 10.0 * math.log10(max(mean_p, 1e-16))
    powers = []
    for start in range(0, n - block + 1, hop):
        pl = sum(fl[i] * fl[i] for i in range(start, start + block)) / block
        pr = sum(fr[i] * fr[i] for i in range(start, start + block)) / block
        powers.append(pl + pr)
    mean_p = sum(powers) / len(powers)
    return -0.691 + 10.0 * math.log10(max(mean_p, 1e-16))


def biquad_highpass(samples: list[float], rate: int, cutoff_hz: float) -> list[float]:
    """Second-order Butterworth high-pass filter."""
    w0 = 2.0 * math.pi * cutoff_hz / rate
    cos_w0 = math.cos(w0)
    alpha = math.sin(w0) / math.sqrt(2.0)
    b0 = (1.0 + cos_w0) * 0.5
    b1 = -(1.0 + cos_w0)
    b2 = (1.0 + cos_w0) * 0.5
    a0 = 1.0 + alpha
    a1 = -2.0 * cos_w0
    a2 = 1.0 - alpha
    b0 /= a0
    b1 /= a0
    b2 /= a0
    a1 /= a0
    a2 /= a0

    out = [0.0] * len(samples)
    x1 = x2 = y1 = y2 = 0.0
    for i, x0 in enumerate(samples):
        y0 = b0 * x0 + b1 * x1 + b2 * x2 - a1 * y1 - a2 * y2
        out[i] = y0
        x2, x1 = x1, x0
        y2, y1 = y1, y0
    return out


def biquad_bandpass(samples: list[float], rate: int, low_hz: float, high_hz: float) -> list[float]:
    hp = biquad_highpass(samples, rate, low_hz)
    # Cascade with 2nd-order Butterworth low-pass at high_hz.
    w0 = 2.0 * math.pi * high_hz / rate
    cos_w0 = math.cos(w0)
    alpha = math.sin(w0) / math.sqrt(2.0)
    b0 = (1.0 - cos_w0) * 0.5
    b1 = 1.0 - cos_w0
    b2 = (1.0 - cos_w0) * 0.5
    a0 = 1.0 + alpha
    a1 = -2.0 * cos_w0
    a2 = 1.0 - alpha
    b0 /= a0
    b1 /= a0
    b2 /= a0
    a1 /= a0
    a2 /= a0

    out = [0.0] * len(hp)
    x1 = x2 = y1 = y2 = 0.0
    for i, x0 in enumerate(hp):
        y0 = b0 * x0 + b1 * x1 + b2 * x2 - a1 * y1 - a2 * y2
        out[i] = y0
        x2, x1 = x1, x0
        y2, y1 = y1, y0
    return out


def match_window(orig_mono: list[float], seg: list[float], ds: int = 16) -> tuple[int, float]:
    """Find best track frame matching seg using coarse-to-fine normalized correlation."""
    seg_len = len(seg)
    if np is not None:
        o = np.asarray(orig_mono, dtype=np.float64)
        s = np.asarray(seg, dtype=np.float64)
        s_norm = float(np.sqrt(np.dot(s, s)))
        if s_norm < 1e-7:
            return -1, 0.0
        # Coarse search on decimated signal.
        o_ds = o[::ds]
        s_ds = s[::ds]
        m = len(s_ds)
        if len(o_ds) < m:
            return -1, 0.0
        s_ds_norm = float(np.sqrt(np.dot(s_ds, s_ds)))
        if s_ds_norm < 1e-7:
            return -1, 0.0
        # FFT cross-correlation on decimated arrays.
        n_fft = 1 << (len(o_ds) + m - 1).bit_length()
        corr = np.fft.irfft(np.fft.rfft(o_ds, n_fft) * np.conj(np.fft.rfft(s_ds, n_fft)), n_fft)[
            : len(o_ds) - m + 1
        ]
        cs = np.concatenate(([0.0], np.cumsum(o_ds * o_ds)))
        win_e = np.sqrt(np.maximum(cs[m:] - cs[:-m], 1e-12))
        scores = corr / (win_e * s_ds_norm)
        best_ds = int(np.argmax(scores))

        # Fine search around best_ds * ds.
        center = best_ds * ds
        lo = max(0, center - ds * 2)
        hi = min(len(o) - seg_len, center + ds * 2)
        best_pos = lo
        best_r = -1.0
        for p in range(lo, hi + 1):
            w = o[p : p + seg_len]
            wn = float(np.sqrt(np.dot(w, w)))
            if wn < 1e-7:
                continue
            r = float(np.dot(w, s)) / (wn * s_norm)
            if r > best_r:
                best_r = r
                best_pos = p
        return best_pos, best_r

    # Pure Python coarse-to-fine fallback.
    py_ds = 32
    s_ds = seg[::py_ds]
    o_ds = orig_mono[::py_ds]
    m = len(s_ds)
    s_ds_e = math.sqrt(sum(x * x for x in s_ds))
    if s_ds_e < 1e-7:
        return -1, 0.0
    best_ds = 0
    best_score = -1.0
    for i in range(0, len(o_ds) - m + 1, 2):
        dot = 0.0
        oe = 0.0
        for j in range(m):
            ov = o_ds[i + j]
            dot += ov * s_ds[j]
            oe += ov * ov
        if oe > 1e-12:
            r = dot / (math.sqrt(oe) * s_ds_e)
            if r > best_score:
                best_score = r
                best_ds = i

    center = best_ds * py_ds
    lo = max(0, center - py_ds * 3)
    hi = min(len(orig_mono) - seg_len, center + py_ds * 3)
    s_e = math.sqrt(sum(seg[j] * seg[j] for j in range(0, seg_len, 4)))
    best_pos = lo
    best_r = -1.0
    for p in range(lo, hi + 1, 4):
        dot = 0.0
        oe = 0.0
        for j in range(0, seg_len, 4):
            ov = orig_mono[p + j]
            dot += ov * seg[j]
            oe += ov * ov
        if oe > 1e-12:
            r = dot / (math.sqrt(oe) * s_e)
            if r > best_r:
                best_r = r
                best_pos = p
    # Exact 1-sample refinement around best_pos
    lo2 = max(0, best_pos - 4)
    hi2 = min(len(orig_mono) - seg_len, best_pos + 4)
    s_e2 = math.sqrt(sum(x * x for x in seg))
    for p in range(lo2, hi2 + 1):
        dot = sum(orig_mono[p + j] * seg[j] for j in range(seg_len))
        oe = sum(orig_mono[p + j] ** 2 for j in range(seg_len))
        if oe > 1e-12:
            r = dot / (math.sqrt(oe) * s_e2)
            if r > best_r:
                best_r = r
                best_pos = p
    return best_pos, best_r


def refine_offset(orig_mono: list[float], rec_mono: list[float], rec_start: int, length: int, approx_track: int) -> tuple[float, float]:
    """Refine track_frame offset to sub-sample accuracy via parabolic peak interpolation."""
    lo = max(0, approx_track - 16)
    hi = min(len(orig_mono) - length, approx_track + 16)
    seg = rec_mono[rec_start : rec_start + length]
    if np is not None:
        o = np.asarray(orig_mono, dtype=np.float64)
        s = np.asarray(seg, dtype=np.float64)
        sn = float(np.sqrt(np.dot(s, s)))
        if sn < 1e-7:
            return float(approx_track), 0.0
        vals = []
        for p in range(lo, hi + 1):
            w = o[p : p + length]
            wn = float(np.sqrt(np.dot(w, w)))
            vals.append(float(np.dot(w, s)) / (wn * sn) if wn > 1e-7 else -1.0)
    else:
        sn = math.sqrt(sum(x * x for x in seg))
        if sn < 1e-7:
            return float(approx_track), 0.0
        vals = []
        for p in range(lo, hi + 1):
            dot = sum(orig_mono[p + j] * seg[j] for j in range(length))
            wn = math.sqrt(sum(orig_mono[p + j] ** 2 for j in range(length)))
            vals.append(dot / (wn * sn) if wn > 1e-7 else -1.0)

    best_idx = max(range(len(vals)), key=lambda i: vals[i])
    best_r = vals[best_idx]
    best_p = float(lo + best_idx)
    if 0 < best_idx < len(vals) - 1:
        y0, y1, y2 = vals[best_idx - 1], vals[best_idx], vals[best_idx + 1]
        denom = y0 - 2.0 * y1 + y2
        if abs(denom) > 1e-12:
            delta = 0.5 * (y0 - y2) / denom
            if abs(delta) <= 1.0:
                best_p += delta
    return best_p, best_r


def find_jump_frame(
    orig_mono: list[float],
    rec_mono: list[float],
    rec_lo: int,
    rec_hi: int,
    old_offset: int,
    new_offset: int,
    gain: float,
) -> dict:
    """Locate the exact recording frame of a loop jump and measure blend width and clicks."""
    # old_offset = rec_idx - track_idx for old lap; new_offset = rec_idx - track_idx for new lap.
    n = len(orig_mono)
    err_old = []
    err_new = []
    for t in range(rec_lo, rec_hi):
        to = t - old_offset
        tn = t - new_offset
        vo = gain * orig_mono[to] if 0 <= to < n else 0.0
        vn = gain * orig_mono[tn] if 0 <= tn < n else 0.0
        rv = rec_mono[t]
        err_old.append(abs(rv - vo))
        err_new.append(abs(rv - vn))

    # Smooth error with a 2 ms boxcar to locate crossover.
    w = max(1, int(round(0.002 * 44100)))
    best_idx = 0
    best_cost = float("inf")
    # Prefix sums of err_old^2 and err_new^2.
    po = [0.0] * (len(err_old) + 1)
    pn = [0.0] * (len(err_new) + 1)
    for i in range(len(err_old)):
        po[i + 1] = po[i] + err_old[i] * err_old[i]
        pn[i + 1] = pn[i] + err_new[i] * err_new[i]
    for i in range(len(err_old)):
        cost = po[i] + (pn[-1] - pn[i])
        if cost < best_cost:
            best_cost = cost
            best_idx = i

    jump_rec = rec_lo + best_idx

    # Estimate blend span using energy-normalized distance to old vs new laps:
    # a frame is inside a blend only when BOTH err_old and err_new exceed both the local noise floor
    # AND 12% of the local difference |new - old|. A 0-sample hard cut scores 0 frames.
    diff_on = []
    for idx in range(len(err_old)):
        t = rec_lo + idx
        to = t - old_offset
        tn = t - new_offset
        vo = gain * orig_mono[to] if 0 <= to < n else 0.0
        vn = gain * orig_mono[tn] if 0 <= tn < n else 0.0
        diff_on.append(abs(vn - vo))

    margin = min(441, len(err_old) // 6)
    floor_old = math.sqrt(sum(e * e for e in err_old[:margin]) / max(1, margin))
    floor_new = math.sqrt(sum(e * e for e in err_new[-margin:]) / max(1, margin))
    floor = max(floor_old, floor_new) * 3.0 + 1e-4

    def is_blended(center: int) -> bool:
        a = max(0, center - 8)
        b = min(len(err_old), center + 9)
        eo = math.sqrt(sum(x * x for x in err_old[a:b]) / max(1, b - a))
        en = math.sqrt(sum(x * x for x in err_new[a:b]) / max(1, b - a))
        dn = math.sqrt(sum(x * x for x in diff_on[a:b]) / max(1, b - a))
        need = max(floor, 0.12 * dn)
        return eo > need and en > need

    blend_start = jump_rec
    i = best_idx
    while i > 0 and is_blended(i):
        i -= 1
    blend_start = rec_lo + i

    blend_end = jump_rec
    i = best_idx
    while i < len(err_old) - 1 and is_blended(i):
        i += 1
    blend_end = rec_lo + i

    blend_frames = max(0, blend_end - blend_start)
    if blend_frames <= 20:
        # Sub-0.5 ms check: count exact samples right around best_idx that sit strictly between old and new.
        mixed = 0
        for k in range(max(0, best_idx - 12), min(len(err_old), best_idx + 12)):
            need = max(floor, 0.15 * diff_on[k])
            if err_old[k] > need and err_new[k] > need:
                mixed += 1
        blend_frames = mixed

    return {
        "jump_rec_frame": jump_rec,
        "blend_start_rec_frame": blend_start,
        "blend_end_rec_frame": blend_end,
        "blend_frames": blend_frames,
        "loop_end_track_frame": jump_rec - old_offset,
        "loop_start_track_frame": jump_rec - new_offset,
    }


def analyze(
    track_path: Path,
    rec_path: Path,
    meta: dict | None,
    name: str,
    out_clip: Path | None,
    clip_laps: int,
    target_rms_db: float,
) -> dict:
    o_rate, o_ch, o_bits, o_l, o_r = read_wav(track_path)
    r_rate, r_ch, r_bits, r_l, r_r = read_wav(rec_path)

    rate_converted = r_rate != o_rate
    # Work at the track's native rate for frame-accurate comparison.
    if rate_converted:
        r_l_cmp = resample_linear(r_l, r_rate, o_rate)
        r_r_cmp = resample_linear(r_r, r_rate, o_rate)
    else:
        r_l_cmp = r_l
        r_r_cmp = r_r

    orig_mono = [(a + b) * 0.5 for a, b in zip(o_l, o_r)]
    rec_mono = [(a + b) * 0.5 for a, b in zip(r_l_cmp, r_r_cmp)]

    win = int(round(0.280 * o_rate))  # 280 ms spans kick + bass + pad so every beat is unique
    hop = int(round(0.050 * o_rate))  # 50 ms hop
    trace = []
    last_offset: int | None = None
    for t in range(0, len(rec_mono) - win, hop):
        seg = rec_mono[t : t + win]
        if rms_db(seg) < -55.0:
            last_offset = None
            continue
        # Fast path: stay locked to the current run's offset unless correlation drops.
        matched = False
        if last_offset is not None:
            pred = t - last_offset
            if 0 <= pred <= len(orig_mono) - win:
                if np is not None:
                    w = np.asarray(orig_mono[pred : pred + win], dtype=np.float64)
                    s = np.asarray(seg, dtype=np.float64)
                    denom = float(np.sqrt(np.dot(w, w) * np.dot(s, s)))
                    r = float(np.dot(w, s)) / denom if denom > 1e-12 else 0.0
                else:
                    dot = sum(orig_mono[pred + j] * seg[j] for j in range(0, win, 4))
                    ew = sum(orig_mono[pred + j] ** 2 for j in range(0, win, 4))
                    es = sum(seg[j] ** 2 for j in range(0, win, 4))
                    r = dot / math.sqrt(ew * es) if ew * es > 1e-12 else 0.0
                if r >= 0.96:
                    trace.append((t, pred, r, last_offset))
                    matched = True
        if not matched:
            pos, r = match_window(orig_mono, seg)
            if r >= 0.92:
                last_offset = t - pos
                trace.append((t, pos, r, last_offset))
            else:
                last_offset = None

    if not trace:
        return {
            "name": name,
            "ok": False,
            "error": "No audio in recording matched the original track (correlation < 0.85).",
            "track_rate": o_rate,
            "recording_rate": r_rate,
            "recording_channels": r_ch,
            "recording_bits": r_bits,
            "recording_duration_sec": len(r_l) / r_rate,
            "recording_rms_db": rms_db([(a + b) * 0.5 for a, b in zip(r_l, r_r)]),
        }

    # Segment trace into continuous constant-offset runs (straight play + each lap).
    runs: list[list[tuple[int, int, float, int]]] = [[trace[0]]]
    for pt in trace[1:]:
        prev_offset = runs[-1][-1][3]
        if abs(pt[3] - prev_offset) <= int(0.020 * o_rate):
            runs[-1].append(pt)
        else:
            runs.append([pt])

    # Keep runs with at least 4 points (~160 ms) to ignore transient mid-jump windows.
    valid_runs = [run for run in runs if len(run) >= 4]

    # Refine each run's exact offset (rec_frame - track_frame) using a clean interior 0.5 s slice.
    refined_runs = []
    for run in valid_runs:
        t0 = run[1][0]
        t1 = run[-2][0]
        mid_t = (t0 + t1) // 2
        slice_len = min(int(0.45 * o_rate), max(win, (t1 - t0) // 2))
        rec_s = max(t0, mid_t - slice_len // 2)
        approx_track = rec_s - run[len(run) // 2][3]
        if approx_track < 0 or approx_track + slice_len > len(orig_mono):
            continue
        exact_track, r = refine_offset(orig_mono, rec_mono, rec_s, slice_len, approx_track)
        offset = rec_s - exact_track
        refined_runs.append(
            {
                "rec_start": run[0][0],
                "rec_end": run[-1][0] + win,
                "offset": offset,
                "offset_int": int(round(offset)),
                "correlation": r,
            }
        )

    # Measure gain, stereo balance, and null residual on a clean steady interior run
    # (prefer the middle run so any startup/cue transition is excluded).
    probe_run = refined_runs[len(refined_runs) // 2] if len(refined_runs) >= 3 else refined_runs[0]
    off0 = probe_run["offset_int"]
    clean_a = probe_run["rec_start"] + int(0.15 * o_rate)
    clean_b = min(probe_run["rec_end"] - int(0.15 * o_rate), clean_a + int(1.5 * o_rate))
    clean_a = max(clean_a, max(0, off0))
    clean_b = min(clean_b, min(len(rec_mono), len(orig_mono) + off0))

    gain_l = gain_r = gain_mono = 1.0
    residual_db = -160.0
    channels_swapped = False
    if clean_b > clean_a + 1000:
        sl_o = o_l[clean_a - off0 : clean_b - off0]
        sr_o = o_r[clean_a - off0 : clean_b - off0]
        sl_r = r_l_cmp[clean_a:clean_b]
        sr_r = r_r_cmp[clean_a:clean_b]
        dot_ll = sum(a * b for a, b in zip(sl_o, sl_r))
        dot_rr = sum(a * b for a, b in zip(sr_o, sr_r))
        dot_lr = sum(a * b for a, b in zip(sl_o, sr_r))
        dot_rl = sum(a * b for a, b in zip(sr_o, sl_r))
        e_l = sum(a * a for a in sl_o)
        e_r = sum(a * a for a in sr_o)
        channels_swapped = (dot_lr + dot_rl) > (dot_ll + dot_rr) * 1.05
        gain_l = dot_ll / max(e_l, 1e-12)
        gain_r = dot_rr / max(e_r, 1e-12)
        gain_mono = 0.5 * (gain_l + gain_r)
        res_l = [r - gain_l * o for r, o in zip(sl_r, sl_o)]
        res_r = [r - gain_r * o for r, o in zip(sr_r, sr_o)]
        sig_db = rms_db(sl_o + sr_o)
        residual_db = rms_db(res_l + res_r) - sig_db

    # Detect backward jumps (loop wraps): offset increases by loop_length_frames!
    jumps = []
    for i in range(len(refined_runs) - 1):
        a = refined_runs[i]
        b = refined_runs[i + 1]
        delta = b["offset"] - a["offset"]
        if delta > int(0.20 * o_rate):
            # Backward jump in track (loop wrap).
            win_lo = max(0, min(a["rec_end"], b["rec_start"]) - int(0.35 * o_rate))
            win_hi = min(len(rec_mono), max(a["rec_end"], b["rec_start"]) + int(0.35 * o_rate))
            info = find_jump_frame(
                orig_mono, rec_mono, win_lo, win_hi, a["offset_int"], b["offset_int"], gain_mono
            )
            jrec = info["jump_rec_frame"]
            # Measure >3 kHz and 300-3000 Hz residual in +-25 ms around jump against steady-state track.
            hw = int(0.025 * o_rate)
            seg_lo = max(0, jrec - hw * 2)
            seg_hi = min(len(rec_mono), jrec + hw * 2)
            seg_rec = [x / max(abs(gain_mono), 1e-6) for x in rec_mono[seg_lo:seg_hi]]
            hp_rec = biquad_highpass(seg_rec, o_rate, 3000.0)
            mid_rec = biquad_bandpass(seg_rec, o_rate, 300.0, 3000.0)
            # Compare against the same track region around loop_start without a jump.
            ls_int = info["loop_start_track_frame"]
            t_lo = max(0, ls_int - (jrec - seg_lo))
            t_hi = min(len(orig_mono), t_lo + len(seg_rec))
            ref_seg = orig_mono[t_lo:t_hi]
            hp_ref = biquad_highpass(ref_seg, o_rate, 3000.0)
            # Peak >3 kHz inside +-10 ms of jump (excluding filter warmup).
            mid_i = jrec - seg_lo
            zone_a = max(0, mid_i - int(0.015 * o_rate))
            zone_b = min(len(hp_rec), mid_i + int(0.015 * o_rate))
            hp_peak_db = 20.0 * math.log10(max(max(abs(x) for x in hp_rec[zone_a:zone_b]), 1e-8))
            hp_ref_peak_db = 20.0 * math.log10(
                max(max(abs(x) for x in hp_ref[zone_a : min(zone_b, len(hp_ref))]), 1e-8)
            )
            mid_rms_db = rms_db(mid_rec[zone_a:zone_b])

            jumps.append(
                {
                    "lap": len(jumps) + 1,
                    "jump_rec_frame": jrec,
                    "jump_rec_sec": jrec / o_rate,
                    "loop_length_frames": delta,
                    "loop_length_ms": delta / o_rate * 1000.0,
                    "loop_start_track_frame": info["loop_start_track_frame"],
                    "loop_start_sec": info["loop_start_track_frame"] / o_rate,
                    "loop_end_track_frame": info["loop_end_track_frame"],
                    "loop_end_sec": info["loop_end_track_frame"] / o_rate,
                    "blend_frames": info["blend_frames"],
                    "blend_ms": info["blend_frames"] / o_rate * 1000.0,
                    "hp_3khz_peak_db": hp_peak_db,
                    "hp_3khz_ref_peak_db": hp_ref_peak_db,
                    "hp_3khz_excess_db": hp_peak_db - hp_ref_peak_db,
                    "mid_300_3000_rms_db": mid_rms_db,
                }
            )

    # Filter out non-loop cue resets (negative start or far from steady lap length) for summary & clip export.
    valid_jumps = [j for j in jumps if j["loop_start_track_frame"] >= 0]
    steady_jumps = valid_jumps
    if len(valid_jumps) >= 3:
        sorted_lens = sorted(j["loop_length_frames"] for j in valid_jumps)
        med_len = sorted_lens[len(sorted_lens) // 2]
        cand = [j for j in valid_jumps if abs(j["loop_length_frames"] - med_len) <= max(200.0, 0.05 * med_len)]
        if len(cand) >= 2:
            steady_jumps = cand

    report = {
        "name": name,
        "ok": len(steady_jumps) >= 2,
        "track_rate": o_rate,
        "recording_rate": r_rate,
        "rate_converted": rate_converted,
        "recording_channels": r_ch,
        "recording_bits": r_bits,
        "recording_duration_sec": len(r_l) / r_rate,
        "gain_left": gain_l,
        "gain_right": gain_r,
        "gain_db": 20.0 * math.log10(max(abs(gain_mono), 1e-9)),
        "channels_swapped": channels_swapped,
        "straight_residual_db": residual_db,
        "runs_found": len(refined_runs),
        "jumps_found": len(steady_jumps),
        "jumps": steady_jumps,
    }

    if steady_jumps:
        lengths = [j["loop_length_frames"] for j in steady_jumps]
        starts = [j["loop_start_track_frame"] for j in steady_jumps]
        ends = [j["loop_end_track_frame"] for j in steady_jumps]
        blends = [j["blend_ms"] for j in steady_jumps]
        report["summary"] = {
            "mean_loop_start_frame": sum(starts) / len(starts),
            "mean_loop_end_frame": sum(ends) / len(ends),
            "mean_loop_length_frames": sum(lengths) / len(lengths),
            "loop_length_spread_frames": max(lengths) - min(lengths),
            "mean_blend_ms": sum(blends) / len(blends),
            "max_hp_3khz_excess_db": max(j["hp_3khz_excess_db"] for j in steady_jumps),
        }
        if meta:
            report["summary"]["target_start_frame"] = meta["loop_start_frame"]
            report["summary"]["target_end_frame"] = meta["loop_end_frame"]
            report["summary"]["target_length_frames"] = meta["loop_length_frames"]
            report["summary"]["start_error_ms"] = (
                (report["summary"]["mean_loop_start_frame"] - meta["loop_start_frame"]) / o_rate * 1000.0
            )
            report["summary"]["length_error_ms"] = (
                (report["summary"]["mean_loop_length_frames"] - meta["loop_length_frames"]) / o_rate * 1000.0
            )

    # Export loudness-matched, phase-aligned clip starting right at the target loop start beat
    # across `clip_laps` steady laps, so every engine starts on the exact same sample of beat 8.
    if out_clip and len(steady_jumps) >= clip_laps:
        mean_len = report["summary"]["mean_loop_length_frames"]
        # Align clip start to target loop_start_frame if metadata is provided (compensates for
        # small beat-grid offset like -4.6 ms so switching A/B/C/D stays sample-locked to the kick!).
        j0 = steady_jumps[0]
        rec_start = j0["jump_rec_frame"]
        if meta:
            grid_shift = int(round(meta["loop_start_frame"] - j0["loop_start_track_frame"]))
            if abs(grid_shift) < int(0.050 * o_rate):
                rec_start = max(0, rec_start + grid_shift)
        total_clip_frames = int(round(clip_laps * (meta["loop_length_frames"] if meta else mean_len)))
        end_rec = min(len(r_l_cmp), rec_start + total_clip_frames)

        clip_l = r_l_cmp[rec_start:end_rec]
        clip_r = r_r_cmp[rec_start:end_rec]
        cur_lufs = k_weighted_lufs(clip_l, clip_r, o_rate)
        scale = 10.0 ** ((target_rms_db - cur_lufs) / 20.0)
        # Check peak safety.
        peak = max(max(abs(x) for x in clip_l), max(abs(x) for x in clip_r), 1e-9)
        if peak * scale > 0.98:
            scale = 0.98 / peak
        clip_l = [x * scale for x in clip_l]
        clip_r = [x * scale for x in clip_r]
        final_lufs = k_weighted_lufs(clip_l, clip_r, o_rate)

        out_clip.parent.mkdir(parents=True, exist_ok=True)
        if out_clip.suffix.lower() == ".flac":
            with tempfile.NamedTemporaryFile(suffix=".wav", delete=False) as tmp:
                tmp_path = Path(tmp.name)
            try:
                write_wav_16(tmp_path, clip_l, clip_r, o_rate)
                subprocess.run(
                    [
                        "ffmpeg",
                        "-y",
                        "-loglevel",
                        "error",
                        "-i",
                        str(tmp_path),
                        "-c:a",
                        "flac",
                        "-compression_level",
                        "8",
                        str(out_clip),
                    ],
                    check=True,
                )
            finally:
                tmp_path.unlink(missing_ok=True)
        else:
            write_wav_16(out_clip, clip_l, clip_r, o_rate)

        report["clip"] = {
            "path": str(out_clip),
            "frames": len(clip_l),
            "duration_sec": len(clip_l) / o_rate,
            "lufs": final_lufs,
            "rms_db": rms_db(clip_l + clip_r),
            "bytes": out_clip.stat().st_size,
        }

    return report


def main() -> None:
    parser = argparse.ArgumentParser(description="Analyze a recorded loop WAV against the original track.")
    parser.add_argument("--track", type=Path, required=True, help="Original track WAV")
    parser.add_argument("--recording", type=Path, required=True, help="Recorded WAV from engine")
    parser.add_argument("--meta", type=Path, help="Optional JSON metadata from make_track.py")
    parser.add_argument("--name", default="unknown", help="Program name for report")
    parser.add_argument("--out-clip", type=Path, help="Optional normalized clip output (.flac or .wav)")
    parser.add_argument("--clip-laps", type=int, default=3, help="Number of laps to include in clip")
    parser.add_argument("--target-lufs", "--target-rms-db", dest="target_lufs", type=float, default=-23.7, help="Target BS.1770 K-weighted loudness in LUFS for clip")
    parser.add_argument("--json", type=Path, help="Optional path to write full JSON report")
    args = parser.parse_args()

    meta = json.loads(args.meta.read_text()) if args.meta and args.meta.exists() else None
    report = analyze(args.track, args.recording, meta, args.name, args.out_clip, args.clip_laps, args.target_lufs)

    if args.json:
        args.json.parent.mkdir(parents=True, exist_ok=True)
        args.json.write_text(json.dumps(report, indent=2) + "\n")

    print(f"=== {report['name']} ===")
    print(
        f"Rate: track {report['track_rate']} Hz -> rec {report['recording_rate']} Hz "
        f"({'CONVERTED' if report.get('rate_converted') else 'native'}), "
        f"{report.get('recording_channels')} ch, {report.get('recording_bits')}-bit, "
        f"{report.get('recording_duration_sec', 0):.2f} s"
    )
    if not report["ok"]:
        print(f"STATUS: FAILED ({report.get('error', 'too few loop jumps')})")
        return

    print(
        f"Gain: {report['gain_db']:+.3f} dB (L={report['gain_left']:.5f}, R={report['gain_right']:.5f}), "
        f"swapped={report['channels_swapped']}, straight residual={report['straight_residual_db']:.1f} dB"
    )
    s = report["summary"]
    print(
        f"Jumps: {report['jumps_found']} | mean start={s['mean_loop_start_frame']:.1f} "
        f"({s['mean_loop_start_frame']/report['track_rate']:.4f} s) | "
        f"mean length={s['mean_loop_length_frames']:.2f} frames "
        f"({s['mean_loop_length_frames']/report['track_rate']*1000:.2f} ms, "
        f"spread={s['loop_length_spread_frames']:.2f} frames)"
    )
    if "start_error_ms" in s:
        print(f"vs target: start error={s['start_error_ms']:+.2f} ms, length error={s['length_error_ms']:+.2f} ms")
    print(
        f"Blend width: mean {s['mean_blend_ms']:.2f} ms | "
        f"max >3 kHz excess at jump: {s['max_hp_3khz_excess_db']:+.1f} dB"
    )
    if "clip" in report:
        c = report["clip"]
        print(
            f"Clip: {c['path']} ({c['duration_sec']:.3f} s, {c['lufs']:.2f} LUFS, "
            f"{c['bytes'] / 1024:.1f} KiB)"
        )


if __name__ == "__main__":
    main()
