#!/usr/bin/env python3
"""Drive Mixxx 2.4 headlessly on Linux with Key Lock ON at requested tempos (+4%, -6%, +12%),
record Mixxx's built-in lossless WAV output, verify exact speed and pitch lock, and slice
aligned per-piece WAV clips for the key-lock blind listening test."""

import argparse
import json
import math
import os
import re
import shutil
import signal
import struct
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

import numpy as np


def run_cmd(cmd: list[str], check: bool = True, **kwargs) -> subprocess.CompletedProcess:
    return subprocess.run(cmd, check=check, text=True, capture_output=True, **kwargs)


def setup_pulseaudio(rate: int) -> str:
    """Start PulseAudio with a virtual null sink at `rate` Hz and route ALSA default to it."""
    asoundrc = Path.home() / ".asoundrc"
    asoundrc.write_text("pcm.!default {\n    type pulse\n}\nctl.!default {\n    type pulse\n}\n")

    subprocess.run(["pulseaudio", "--kill"], check=False, capture_output=True)
    time.sleep(0.3)
    subprocess.run(["pulseaudio", "--start", "--exit-idle-time=-1", "--log-level=error"], check=True)
    time.sleep(0.5)

    sink_name = "compare_sink"
    run_cmd(
        [
            "pactl",
            "load-module",
            "module-null-sink",
            f"sink_name={sink_name}",
            "format=s24le",
            f"rate={rate}",
            "channels=2",
            "sink_properties=device.description=CompareSink",
        ]
    )
    run_cmd(["pactl", "set-default-sink", sink_name])
    return sink_name


def take_screenshot(out_path: Path, env: dict) -> None:
    if shutil.which("import"):
        subprocess.run(["import", "-window", "root", str(out_path)], env=env, check=False)


def send_key(wid: str | None, key: str, env: dict) -> None:
    cmd = ["xdotool", "key", "--clearmodifiers"]
    if wid:
        cmd += ["--window", wid]
    cmd.append(key)
    subprocess.run(cmd, env=env, check=False)


def write_mixxx_config(
    settings_dir: Path,
    music_dir: Path,
    rec_dir: Path,
    rate: int,
    percent: float,
    rate_range_pct: int = 16,
) -> None:
    """Write Mixxx 2.4 settings with Key Lock enabled, ReplayGain/EQ off, and exact tempo slider."""
    settings_dir.mkdir(parents=True, exist_ok=True)
    rec_dir.mkdir(parents=True, exist_ok=True)

    # Mixxx's slider `[Channel1] rate` is normalized in [-1.0, +1.0] of `rateRange` (0.16 = +/-16%).
    rate_slider = percent / float(rate_range_pct)

    cfg_lines = [
        "[Config]",
        "Version 2.4.0",
        "Path /usr/share/mixxx/",
        "Skin LateNight",
        "",
        "[Library]",
        f"Directory {music_dir}",
        "RescanOnStartup 0",
        "",
        "[Keyboard]",
        "Enabled 1",
        "",
        "[ReplayGain]",
        "ReplayGainEnabled 0",
        "InitialReplayGainBoost 0",
        "InitialDefaultBoost 0",
        "ReplayGainAnalyserEnabled 0",
        "",
        "[Recording]",
        f"Directory {rec_dir}",
        "Encoding WAV",
        "CueEnabled 0",
        "FileSize 4 GB",
        "",
        "[Controls]",
        "quantize 0",
        "keylock 1",
        "KeylockEngine 1",
        f"RateRangePercent {rate_range_pct}",
        "RateDir 0",
        "RatePermLeft 1.0",
        "RatePermRight 1.0",
        "RatePermLeftSmall 0.5",
        "RatePermRightSmall 0.5",
        "CueDefault 0",
        "AutoHotcueColors 0",
        "ResetSpeedOnLoad 0",
        "SpeedAutoReset 0",
        "PitchAutoReset 0",
        "",
        "[Channel1]",
        "quantize 0",
        "keylock 1",
        "pregain 1",
        "volume 1",
        f"rateRange {rate_range_pct / 100.0:.4f}",
        f"rate {rate_slider:.6f}",
        "",
        "[Master]",
        "gain 1.0",
        "balance 0.0",
        "crossfader 0.0",
        "mono_mixdown 0",
        "",
        "[Mixer Profile]",
        "EnableEqs 0",
        "HiEQFrequency 2484",
        "LoEQFrequency 246",
        "",
        "[BPM]",
        "BPMDetectionEnabled 0",
        "ReanalyzeWhenSettingsChange 0",
        "",
        "[Soundcard]",
        f"Samplerate {rate}",
        "",
    ]
    (settings_dir / "mixxx.cfg").write_text("\n".join(cfg_lines) + "\n")

    sound_xml = f"""<?xml version="1.0" encoding="utf-8"?>
<SoundManagerConfig samplerate="{rate}" api="ALSA" audio_buffer_size="1024" sync_buffers="2" force_network_clock="0">
 <SoundDevice name="default">
  <output type="Master" index="0" channel="0" channel_count="2"/>
 </SoundDevice>
</SoundManagerConfig>
"""
    (settings_dir / "soundconfig.xml").write_text(sound_xml)

    kbd_text = "\n".join(
        [
            "[Channel1]",
            "play d",
            "cue_gotoandstop f",
            "keylock k",
            "rate_perm_up u",
            "rate_perm_down j",
            "rate_perm_up_small i",
            "rate_perm_down_small m",
            "rate_set_zero z",
            "",
            "[Recording]",
            "toggle_recording r",
            "",
        ]
    )
    (settings_dir / "Custom.kbd.cfg").write_text(kbd_text)


def read_wav_stereo(path: Path) -> tuple[int, np.ndarray]:
    """Read 16/24/32-bit PCM or 32-bit float WAV into float64 array of shape (N, 2)."""
    data = path.read_bytes()
    if len(data) < 12 or data[:4] != b"RIFF" or data[8:12] != b"WAVE":
        raise ValueError(f"{path} is not a WAV file")
    pos = 12
    fmt_tag = channels = rate = bits = 0
    pcm = b""
    while pos + 8 <= len(data):
        cid = data[pos : pos + 4]
        csize = struct.unpack_from("<I", data, pos + 4)[0]
        body = data[pos + 8 : pos + 8 + csize]
        pos += 8 + csize + (csize & 1)
        if cid == b"fmt ":
            fmt_tag, channels, rate, _, _, bits = struct.unpack_from("<HHIIHH", body, 0)
            if fmt_tag == 0xFFFE and len(body) >= 26:
                fmt_tag = struct.unpack_from("<H", body, 24)[0]
        elif cid == b"data":
            pcm = body
    bps = bits // 8
    frame_size = bps * channels
    n = len(pcm) // frame_size
    if fmt_tag == 3 and bits == 32:
        raw = np.frombuffer(pcm[: n * frame_size], dtype="<f4").astype(np.float64)
    elif fmt_tag == 1 and bits == 16:
        raw = np.frombuffer(pcm[: n * frame_size], dtype="<i2").astype(np.float64) / 32768.0
    elif fmt_tag == 1 and bits == 24:
        b = np.frombuffer(pcm[: n * frame_size], dtype=np.uint8).reshape(-1, 3)
        vals = b[:, 0].astype(np.int32) | (b[:, 1].astype(np.int32) << 8) | (b[:, 2].astype(np.int32) << 16)
        vals = np.where(vals >= 0x800000, vals - 0x1000000, vals)
        raw = vals.astype(np.float64) / 8388608.0
    elif fmt_tag == 1 and bits == 32:
        raw = np.frombuffer(pcm[: n * frame_size], dtype="<i4").astype(np.float64) / 2147483648.0
    else:
        raise ValueError(f"Unsupported WAV format ({fmt_tag}, {bits}-bit)")
    if channels == 1:
        return rate, np.column_stack([raw, raw])
    return rate, raw.reshape(n, channels)[:, :2]


def write_wav_24(path: Path, audio: np.ndarray, rate: int) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    clipped = np.clip(audio, -1.0, 1.0)
    ints = np.round(clipped * 8388607.0).astype(np.int32)
    ints = np.where(ints < 0, ints + (1 << 24), ints)
    flat = ints.reshape(-1)
    raw = np.empty((flat.size, 3), dtype=np.uint8)
    raw[:, 0] = flat & 0xFF
    raw[:, 1] = (flat >> 8) & 0xFF
    raw[:, 2] = (flat >> 16) & 0xFF
    pcm = raw.tobytes()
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
        rate * 6,
        6,
        24,
        b"data",
        len(pcm),
    )
    path.write_bytes(header + pcm)


def make_ping_template(rate: int) -> np.ndarray:
    n = int(round(0.012 * rate))
    t = np.arange(n, dtype=np.float64) / rate
    smooth_in = 0.5 - 0.5 * np.cos(np.pi * np.clip(t / 0.0003, 0.0, 1.0))
    return 0.65 * smooth_in * np.exp(-t / 0.002) * np.sin(2.0 * np.pi * 2500.0 * t)


def find_ping(
    mono: np.ndarray, tpl: np.ndarray, rate: int, search_start: int, search_end: int, first: bool = False
) -> tuple[int, float]:
    """Find sync ping onset inside [search_start, search_end) using phase-invariant quadrature matched filter."""
    lo = max(0, search_start)
    hi = min(len(mono), search_end)
    if hi - lo <= len(tpl) + 16:
        raise RuntimeError(f"Search window [{lo}, {hi}) too small for ping")
    seg = mono[lo:hi]
    corr = np.correlate(seg, tpl, mode="valid")
    n = len(tpl)
    t = np.arange(n, dtype=np.float64) / float(rate)
    smooth_in = 0.5 - 0.5 * np.cos(np.pi * np.clip(t / 0.0003, 0.0, 1.0))
    tpl_q = 0.65 * smooth_in * np.exp(-t / 0.002) * np.cos(2.0 * np.pi * 2500.0 * t)
    corr_q = np.correlate(seg, tpl_q, mode="valid")
    env = np.hypot(corr, corr_q)
    if first:
        peak = float(np.max(env))
        above = np.flatnonzero(env >= 0.45 * peak)
        if len(above) > 0:
            i0 = int(above[0])
            i1 = min(len(env), i0 + int(0.05 * rate))
            best = i0 + int(np.argmax(env[i0:i1]))
            return lo + best, float(env[best])
    best = int(np.argmax(env))
    return lo + best, float(env[best])


def estimate_tone_hz(mono: np.ndarray, rate: int, start: int, length: int, nominal: float = 440.0) -> float:
    """Estimate dominant frequency near `nominal` Hz from two halves of a steady tone slice."""
    lo = max(0, start + int(0.18 * rate))
    hi = min(len(mono), start + length - int(0.18 * rate))
    seg = mono[lo:hi]
    half = len(seg) // 2
    if half < 1024:
        return 0.0
    w = 0.5 - 0.5 * np.cos(2.0 * np.pi * np.arange(half) / half)
    t = np.arange(half) / rate
    e = np.exp(-2j * np.pi * nominal * t)
    p0 = np.angle(np.sum(seg[:half] * w * e))
    p1 = np.angle(np.sum(seg[half : 2 * half] * w * e))
    dp = (p1 - p0) - 2.0 * np.pi * nominal * half / rate
    dp = (dp + np.pi) % (2.0 * np.pi) - np.pi
    return float(nominal + dp * rate / (2.0 * np.pi * half))


def record_one_tempo(
    reel_wav: Path,
    reel_meta: dict,
    percent: float,
    out_wav: Path,
    log_path: Path,
    shots_dir: Path | None,
    use_kbd_steps: bool = False,
    rate_sign: float = 1.0,
    rate_range_pct: int = 16,
) -> Path:
    rate = int(reel_meta["sample_rate"])
    dur_sec = float(reel_meta["duration_sec"])
    speed = 1.0 + percent / 100.0
    play_sec = dur_sec / speed

    work = Path(tempfile.mkdtemp(prefix=f"mixxx-kl-{int(round(percent))}-"))
    try:
        settings_dir = work / "settings"
        rec_dir = work / "recordings"
        music_dir = reel_wav.resolve().parent

        env = os.environ.copy()
        env["QT_QPA_PLATFORM"] = "xcb"
        env["LIBGL_ALWAYS_SOFTWARE"] = "1"

        if shots_dir:
            shots_dir.mkdir(parents=True, exist_ok=True)

        wm = None
        if shutil.which("openbox"):
            wm = subprocess.Popen(["openbox"], env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
            time.sleep(0.4)

        (Path.home() / "Music").mkdir(parents=True, exist_ok=True)
        write_mixxx_config(
            settings_dir,
            music_dir,
            rec_dir,
            rate,
            percent=0.0 if use_kbd_steps else percent * rate_sign,
            rate_range_pct=rate_range_pct,
        )

        cmd = [
            "mixxx",
            "--settings-path",
            str(settings_dir),
            "--safe-mode",
            "--developer",
            str(reel_wav.resolve()),
        ]
        mixxx_proc = subprocess.Popen(cmd, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)

        log_lines: list[str] = []
        audio_ready = threading.Event()
        track_loaded = threading.Event()

        def reader():
            assert mixxx_proc.stdout is not None
            for raw in mixxx_proc.stdout:
                line = raw.rstrip()
                log_lines.append(line)
                if any(k in line for k in ("SoundDevice", "Track", "Recording", "Keylock", "Error", "Warning")):
                    print("  [mixxx]", line, flush=True)
                if "SoundDevicePortAudio::open()" in line:
                    audio_ready.set()
                if "slotTrackLoaded" in line or "Loaded track" in line or "mixxx_reel.wav" in line:
                    track_loaded.set()

        t = threading.Thread(target=reader, daemon=True)
        t.start()

        wid = None
        deadline = time.monotonic() + 30.0
        while time.monotonic() < deadline and mixxx_proc.poll() is None:
            res = subprocess.run(
                ["xdotool", "search", "--onlyvisible", "--pid", str(mixxx_proc.pid)],
                env=env,
                text=True,
                capture_output=True,
            )
            wids = [w.strip() for w in res.stdout.splitlines() if w.strip()]
            for w in wids:
                name = subprocess.run(
                    ["xdotool", "getwindowname", w], env=env, text=True, capture_output=True
                ).stdout.strip()
                if any(k in name for k in ("Choose", "Directory", "Preferences", "Sound", "First")):
                    subprocess.run(["xdotool", "windowactivate", "--sync", w], env=env, check=False)
                    time.sleep(0.2)
                    send_key(w, "Escape", env)
                    time.sleep(0.5)
                elif name == "Mixxx":
                    wid = w
            if audio_ready.is_set() and wid:
                break
            time.sleep(0.3)

        time.sleep(2.0)
        if wid:
            subprocess.run(["xdotool", "windowactivate", "--sync", wid], env=env, check=False)
            subprocess.run(["xdotool", "windowfocus", "--sync", wid], env=env, check=False)

        if use_kbd_steps:
            # Reset to 0% first, then step by 1% per keypress (`u` = +1%, `j` = -1%).
            send_key(wid, "z", env)
            time.sleep(0.2)
            steps = int(round(abs(percent)))
            key = "u" if percent > 0 else "j"
            for _ in range(steps):
                send_key(wid, key, env)
                time.sleep(0.12)
            time.sleep(0.3)

        if shots_dir:
            take_screenshot(shots_dir / f"loaded_{int(round(percent)):+d}.png", env)

        # Cue to 0.000s, start Mixxx internal WAV recording, then play straight through the entire reel.
        send_key(wid, "f", env)
        time.sleep(0.4)
        send_key(wid, "r", env)
        time.sleep(0.5)
        send_key(wid, "d", env)

        time.sleep(1.5)
        if shots_dir:
            take_screenshot(shots_dir / f"playing_{int(round(percent)):+d}.png", env)

        remaining = max(4.0, play_sec + 5.0)
        print(f"Recording Mixxx at {percent:+.1f}% ({remaining:.1f}s)...", flush=True)
        time.sleep(remaining)

        send_key(wid, "d", env)
        time.sleep(0.3)
        send_key(wid, "r", env)
        time.sleep(0.8)

        mixxx_proc.terminate()
        try:
            mixxx_proc.wait(timeout=8)
        except subprocess.TimeoutExpired:
            mixxx_proc.kill()
        t.join(timeout=2)

        log_path.parent.mkdir(parents=True, exist_ok=True)
        log_path.write_text("\n".join(log_lines) + "\n")
        saved_cfg = settings_dir / "mixxx.cfg"
        if saved_cfg.exists():
            shutil.copy2(saved_cfg, log_path.with_suffix(".cfg"))

        wavs = sorted(rec_dir.glob("*.wav"))
        if not wavs:
            raise RuntimeError("Mixxx produced no WAV recording")
        out_wav.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(wavs[-1], out_wav)
        print(f"Saved {out_wav} ({out_wav.stat().st_size} bytes)", flush=True)
        return out_wav
    finally:
        if "wm" in locals() and wm is not None:
            wm.terminate()
        shutil.rmtree(work, ignore_errors=True)


def verify_and_slice(rec_wav: Path, reel_meta: dict, percent: float, slices_dir: Path) -> dict:
    """Verify exact speed + keylock pitch from the recording, then slice aligned 4-bar clips."""
    rate, audio = read_wav_stereo(rec_wav)
    expected_rate = int(reel_meta["sample_rate"])
    if rate != expected_rate:
        raise RuntimeError(f"Mixxx recorded at {rate} Hz, expected {expected_rate} Hz")

    mono = 0.5 * (audio[:, 0] + audio[:, 1])
    tpl = make_ping_template(rate)
    speed = 1.0 + percent / 100.0

    # Find the FIRST ping in the initial 4 seconds (cal_ping comes before the 440 Hz tone and piece 1's ping).
    cal_src = int(reel_meta["cal_ping_frame"])
    end_src = int(reel_meta["end_ping_frame"])
    cal_rec, cal_peak = find_ping(mono, tpl, rate, 0, min(len(mono), int(4.0 * rate)), first=True)
    if cal_peak < 1.0:
        raise RuntimeError(f"Calibration ping too weak ({cal_peak:.3f})")

    # Search around the expected end ping (wide enough to catch 0.5% error, narrow enough to avoid music hits).
    exp_span = (end_src - cal_src) / speed
    end_rec, end_peak = find_ping(
        mono,
        tpl,
        rate,
        int(cal_rec + exp_span - 0.8 * rate),
        int(cal_rec + exp_span + 0.8 * rate),
    )
    measured_span = end_rec - cal_rec
    measured_speed = (end_src - cal_src) / float(measured_span)
    measured_pct = (measured_speed - 1.0) * 100.0

    # Measure 440 Hz reference tone pitch to prove key lock was active.
    tone_off = int(round((int(reel_meta["tone_440_start_frame"]) - cal_src) / measured_speed))
    tone_len = int(round(int(reel_meta["tone_440_len_frames"]) / measured_speed))
    tone_hz = estimate_tone_hz(mono, rate, cal_rec + tone_off, tone_len, 440.0)
    tone_cents = 1200.0 * math.log2(tone_hz / 440.0) if tone_hz > 100.0 else 999.0

    print(
        f"Verify {percent:+.1f}%: measured speed={measured_pct:+.3f}% "
        f"(cal@{cal_rec}, end@{end_rec}, span_err={measured_span - exp_span:+.1f} frames), "
        f"440 Hz tone={tone_hz:.2f} Hz ({tone_cents:+.1f} cents)",
        flush=True,
    )

    ok_speed = abs(measured_pct - percent) < 0.15
    ok_pitch = abs(tone_cents) < 15.0

    slug = f"p{int(round(percent))}" if percent >= 0 else f"m{int(round(-percent))}"
    sliced = []
    if ok_speed and ok_pitch:
        slices_dir.mkdir(parents=True, exist_ok=True)
        for p in reel_meta["pieces"]:
            p_ping_src = int(p["ping_frame"])
            p_clip_src = int(p["clip_start_frame"])
            exp_p_ping = cal_rec + int(round((p_ping_src - cal_src) / measured_speed))
            p_ping_rec, _ = find_ping(
                mono,
                tpl,
                rate,
                exp_p_ping - int(0.15 * rate),
                exp_p_ping + int(0.15 * rate),
            )
            clip_start = p_ping_rec + int(round((p_clip_src - p_ping_src) / measured_speed))
            clip_sec = (float(p["clip_bars"]) * float(p["bar_sec"])) / speed
            clip_frames = int(round(clip_sec * rate))
            seg = audio[clip_start : clip_start + clip_frames]
            if len(seg) < clip_frames:
                pad = np.zeros((clip_frames - len(seg), 2), dtype=np.float64)
                seg = np.vstack([seg, pad])
            out_path = slices_dir / f"{p['id']}-{slug}-mixxx.wav"
            write_wav_24(out_path, seg, rate)
            sliced.append(
                {
                    "id": p["id"],
                    "file": out_path.name,
                    "ping_err_frames": p_ping_rec - exp_p_ping,
                    "frames": clip_frames,
                }
            )

    return {
        "target_percent": percent,
        "measured_percent": round(measured_pct, 4),
        "tone_440_hz": round(tone_hz, 3),
        "tone_cents": round(tone_cents, 2),
        "ok_speed": ok_speed,
        "ok_pitch": ok_pitch,
        "sliced": sliced,
    }


def main() -> None:
    parser = argparse.ArgumentParser(description="Drive Mixxx 2.4 headlessly with key lock on.")
    parser.add_argument("--reel", type=Path, required=True, help="Input mixxx_reel.wav")
    parser.add_argument("--meta", type=Path, required=True, help="Input mixxx_reel.json")
    parser.add_argument("--out-dir", type=Path, required=True, help="Output directory")
    parser.add_argument("--percents", nargs="+", type=float, default=[4.0, -6.0, 12.0])
    args = parser.parse_args()

    reel_meta = json.loads(args.meta.read_text())
    rate = int(reel_meta["sample_rate"])
    setup_pulseaudio(rate)

    slices_dir = args.out_dir / "slices"
    shots_dir = args.out_dir / "shots"
    reports = []

    for pct in args.percents:
        slug = f"p{int(round(pct))}" if pct >= 0 else f"m{int(round(-pct))}"
        raw_wav = args.out_dir / f"raw_{slug}.wav"
        log_file = args.out_dir / f"mixxx_{slug}.log"

        # Use deterministic 1% keyboard steps (`rate_perm_up`/`down`), proven to land within 0.001% in Mixxx 2.4.
        record_one_tempo(args.reel, reel_meta, pct, raw_wav, log_file, shots_dir, use_kbd_steps=True)
        rep = verify_and_slice(raw_wav, reel_meta, pct, slices_dir)
        reports.append(rep)

    (args.out_dir / "report.json").write_text(json.dumps({"results": reports}, indent=2) + "\n")
    all_ok = all(r["ok_speed"] and r["ok_pitch"] for r in reports)
    print(json.dumps({"all_ok": all_ok, "results": reports}, indent=2), flush=True)
    if not all_ok:
        sys.exit(1)


if __name__ == "__main__":
    main()
