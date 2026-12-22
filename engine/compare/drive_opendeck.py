#!/usr/bin/env python3
"""Drive OpenDeck (freedj-3000) headlessly on Linux (Xvfb + PulseAudio + xdotool) and record its loop."""

import argparse
import json
import os
import shutil
import signal
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path


def run_cmd(cmd: list[str], check: bool = True, **kwargs) -> subprocess.CompletedProcess:
    return subprocess.run(cmd, check=check, text=True, capture_output=True, **kwargs)


def setup_pulseaudio(rate: int) -> str:
    """Start PulseAudio with a virtual null sink at the requested rate and route ALSA default to it."""
    pulse_cfg = Path.home() / ".config" / "pulse"
    pulse_cfg.mkdir(parents=True, exist_ok=True)
    (pulse_cfg / "daemon.conf").write_text(
        f"default-sample-rate = {rate}\n"
        f"alternate-sample-rate = {rate}\n"
        "default-sample-format = s24le\n"
        "default-sample-channels = 2\n"
        "avoid-resampling = yes\n"
    )
    asoundrc = Path.home() / ".asoundrc"
    asoundrc.write_text(
        "pcm.!default {\n    type pulse\n}\nctl.!default {\n    type pulse\n}\n"
    )
    subprocess.run(["pulseaudio", "--kill"], check=False, capture_output=True)
    time.sleep(0.3)
    subprocess.run(
        ["pulseaudio", "--start", "--exit-idle-time=-1", "--log-level=error"],
        check=True,
    )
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
    elif shutil.which("scrot"):
        subprocess.run(["scrot", str(out_path)], env=env, check=False)


def send_key(wid: str | None, key: str, env: dict) -> None:
    cmd = ["xdotool", "key", "--clearmodifiers"]
    if wid:
        cmd += ["--window", wid]
    cmd.append(key)
    subprocess.run(cmd, env=env, check=False)


def main() -> None:
    parser = argparse.ArgumentParser(description="Drive OpenDeck headlessly and record a loop.")
    parser.add_argument("--bin", type=Path, required=True, help="Path to opendeck binary")
    parser.add_argument("--track", type=Path, required=True, help="Input track WAV")
    parser.add_argument("--meta", type=Path, required=True, help="Track metadata JSON")
    parser.add_argument("--out", type=Path, required=True, help="Output recorded WAV")
    parser.add_argument("--log", type=Path, help="Optional OpenDeck log file")
    parser.add_argument("--shots", type=Path, help="Optional directory to save screenshots")
    parser.add_argument("--laps", type=int, default=6, help="Number of loop laps to record")
    args = parser.parse_args()

    meta = json.loads(args.meta.read_text())
    rate = int(meta["sample_rate"])
    loop_start_sec = float(meta["loop_start_sec"])
    loop_end_sec = float(meta["loop_end_sec"])
    loop_len_sec = float(meta["loop_length_sec"])

    print(f"Setting up PulseAudio virtual sink at {rate} Hz...")
    sink_name = setup_pulseaudio(rate)

    work = Path(tempfile.mkdtemp(prefix="opendeck-compare-"))
    try:
        env = os.environ.copy()
        env["RUST_LOG"] = "info,wgpu=warn,naga=warn"
        # Use isolated config/cache home so every run starts from OpenDeck's clean defaults.
        env["XDG_CONFIG_HOME"] = str(work / "config")
        env["XDG_DATA_HOME"] = str(work / "data")
        env["XDG_CACHE_HOME"] = str(work / "cache")
        # Software Vulkan (lavapipe) for headless rendering on CI machines without a GPU.
        lvp = Path("/usr/share/vulkan/icd.d/lvp_icd.x86_64.json")
        if lvp.exists():
            env["VK_ICD_FILENAMES"] = str(lvp)
            env["VK_DRIVER_FILES"] = str(lvp)
        env["LIBGL_ALWAYS_SOFTWARE"] = "1"
        env["WGPU_POWER_PREFERENCE"] = "low"

        if args.shots:
            args.shots.mkdir(parents=True, exist_ok=True)

        wm = None
        if shutil.which("openbox"):
            wm = subprocess.Popen(["openbox"], env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
            time.sleep(0.5)

        # Start recording PulseAudio virtual sink monitor before starting OpenDeck.
        rec_wav = work / "opendeck_capture.wav"
        parec = subprocess.Popen(
            [
                "parec",
                "--format=s24le",
                f"--rate={rate}",
                "--channels=2",
                "--file-format=wav",
                "-d",
                f"{sink_name}.monitor",
                str(rec_wav),
            ],
            stdout=subprocess.DEVNULL,
            stderr=subprocess.PIPE,
        )

        proc = subprocess.Popen(
            [str(args.bin.resolve()), str(args.track.resolve())],
            env=env,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            text=True,
        )

        log_lines: list[str] = []
        ready_event = threading.Event()

        def reader():
            assert proc.stdout is not None
            for raw in proc.stdout:
                line = raw.rstrip()
                log_lines.append(line)
                print("  [opendeck]", line, flush=True)
                if any(k in line.lower() for k in ("grid", "bpm", "analys", "decoded", "ready")):
                    ready_event.set()

        t = threading.Thread(target=reader, daemon=True)
        t.start()

        # Wait for the OpenDeck window to appear and track analysis to finish.
        wid = None
        for _ in range(40):
            if proc.poll() is not None:
                break
            res = subprocess.run(
                ["xdotool", "search", "--onlyvisible", "--name", "OpenDeck|FreeDJ|CDJ|opendeck"],
                env=env,
                text=True,
                capture_output=True,
            )
            wids = [w.strip() for w in res.stdout.splitlines() if w.strip()]
            if not wids:
                res2 = subprocess.run(
                    ["xdotool", "search", "--onlyvisible", "--pid", str(proc.pid)],
                    env=env,
                    text=True,
                    capture_output=True,
                )
                wids = [w.strip() for w in res2.stdout.splitlines() if w.strip()]
            if wids:
                wid = wids[-1]
                break
            time.sleep(0.25)

        print(f"OpenDeck window id: {wid!r}, proc alive={proc.poll() is None}", flush=True)
        if wid:
            subprocess.run(["xdotool", "windowactivate", "--sync", wid], env=env, check=False)
            subprocess.run(["xdotool", "windowfocus", "--sync", wid], env=env, check=False)

        # Give analysis a moment to finish before driving the deck.
        ready_event.wait(timeout=6.0)
        time.sleep(1.5)

        if proc.poll() is not None:
            print(f"ERROR: OpenDeck exited early with code {proc.returncode}", file=sys.stderr)
        else:
            # OpenDeck starts playing automatically with Master Tempo (key lock) ON and Quantize ON.
            # Turn Master Tempo OFF ('k'), then CUE ('Return') to return to 00:00.000 paused.
            print("Turning Master Tempo OFF ('k') and resetting to cue ('Return')...", flush=True)
            send_key(wid, "k", env)
            time.sleep(0.3)
            send_key(wid, "Return", env)
            time.sleep(0.8)

            if args.shots:
                take_screenshot(args.shots / "01_loaded.png", env)

            # Start clean playback from 00:00.000.
            t_play = time.monotonic()
            print("Pressing Space (Play)...", flush=True)
            send_key(wid, "space", env)

            # Wait until beat 8 (loop start) and press '1' (LOOP IN).
            # Quantize is on by default; pressing right at beat 8 snaps to beat 8.
            wait_in = max(0.0, loop_start_sec - (time.monotonic() - t_play))
            time.sleep(wait_in)
            print(f"Pressing '1' (Loop In) at +{time.monotonic() - t_play:.3f}s (target {loop_start_sec:.3f}s)...", flush=True)
            send_key(wid, "1", env)

            # Wait until beat 12 (loop end) and press '2' (LOOP OUT).
            wait_out = max(0.0, loop_end_sec - (time.monotonic() - t_play))
            time.sleep(wait_out)
            print(f"Pressing '2' (Loop Out) at +{time.monotonic() - t_play:.3f}s (target {loop_end_sec:.3f}s)...", flush=True)
            send_key(wid, "2", env)

            time.sleep(1.2)
            if args.shots:
                take_screenshot(args.shots / "02_looping.png", env)

            # Let the loop run for the requested number of laps.
            remaining = max(2.0, args.laps * loop_len_sec - 1.0)
            print(f"Recording {args.laps} laps ({remaining:.2f}s more)...", flush=True)
            time.sleep(remaining)

            print("Pressing 'q' (Quit)...", flush=True)
            send_key(wid, "q", env)
            time.sleep(0.8)

        if proc.poll() is None:
            proc.terminate()
            try:
                proc.wait(timeout=5)
            except subprocess.TimeoutExpired:
                proc.kill()
        t.join(timeout=2)

        parec.send_signal(signal.SIGINT)
        try:
            parec.wait(timeout=5)
        except subprocess.TimeoutExpired:
            parec.kill()

        if args.log:
            args.log.parent.mkdir(parents=True, exist_ok=True)
            args.log.write_text("\n".join(log_lines) + "\n")

        args.out.parent.mkdir(parents=True, exist_ok=True)
        if rec_wav.exists() and rec_wav.stat().st_size > 1000:
            shutil.copy2(rec_wav, args.out)
            print(f"Saved OpenDeck PulseAudio capture ({args.out.stat().st_size} bytes) -> {args.out}")
        else:
            print("ERROR: OpenDeck PulseAudio capture is empty.", file=sys.stderr)
            sys.exit(1)
    finally:
        if "wm" in locals() and wm is not None:
            wm.terminate()
        shutil.rmtree(work, ignore_errors=True)


if __name__ == "__main__":
    main()
