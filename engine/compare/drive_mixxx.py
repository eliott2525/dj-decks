#!/usr/bin/env python3
"""Drive Mixxx headlessly on Linux (Xvfb + PulseAudio + virtual MIDI or keyboard) and record its loop."""

import argparse
import json
import os
import re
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
    """Start PulseAudio with a virtual null sink at the requested sample rate and route ALSA default to it."""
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


def write_mixxx_config(
    settings_dir: Path,
    music_dir: Path,
    rec_dir: Path,
    rate: int,
    controller_section: str | None = None,
    preset_file: str | None = None,
) -> None:
    """Write minimal Mixxx settings in Mixxx's space-separated config format."""
    settings_dir.mkdir(parents=True, exist_ok=True)
    rec_dir.mkdir(parents=True, exist_ok=True)

    # Mixxx mixxx.cfg uses `Key Value` (space-separated), not `Key=Value`.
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
        "quantize 1",
        "keylock 0",
        "CueDefault 0",
        "AutoHotcueColors 0",
        "",
        "[Channel1]",
        "quantize 1",
        "keylock 0",
        "pregain 1",
        "volume 1",
        "rate 0",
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
        "BPMDetectionEnabled 1",
        "ReanalyzeWhenSettingsChange 0",
        "",
        "[Soundcard]",
        f"Samplerate {rate}",
        "",
    ]

    if controller_section and preset_file:
        cfg_lines += [
            "[Controller]",
            f"{controller_section} 1",
            "",
            "[ControllerPreset]",
            f"{controller_section} {preset_file}",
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


def install_keyboard_mapping(settings_dir: Path) -> None:
    """Write Custom.kbd.cfg in Mixxx's section + space-separated format."""
    kbd_text = "\n".join(
        [
            "[Channel1]",
            "play d",
            "cue_gotoandstop f",
            "loop_in 1",
            "loop_out 2",
            "reloop_toggle 4",
            "beatloop_4_activate q",
            "quantize u",
            "keylock k",
            "",
            "[Recording]",
            "toggle_recording r",
            "",
        ]
    )
    (settings_dir / "Custom.kbd.cfg").write_text(kbd_text)


def install_controller_files(settings_dir: Path, meta: dict, laps: int, device_filename: str | None = None) -> Path:
    ctrl_dir = settings_dir / "controllers"
    ctrl_dir.mkdir(parents=True, exist_ok=True)
    src_dir = Path(__file__).resolve().parent / "mixxx"

    js_text = (src_dir / "CompareDeck-scripts.js").read_text()
    js_text = (
        js_text.replace("__TOTAL_FRAMES__", str(meta["frames"]))
        .replace("__LOOP_START_FRAME__", f"{meta['loop_start_frame']:.6f}")
        .replace("__LOOP_END_FRAME__", f"{meta['loop_end_frame']:.6f}")
        .replace("__LAPS__", str(laps))
    )
    (ctrl_dir / "CompareDeck-scripts.js").write_text(js_text)

    xml_text = (src_dir / "CompareDeck.midi.xml").read_text()
    xml_path = ctrl_dir / (device_filename or "CompareDeck.midi.xml")
    xml_path.write_text(xml_text)
    return xml_path


def open_virtual_midi():
    """Open a virtual ALSA sequencer MIDI port when /dev/snd/seq is available."""
    try:
        import rtmidi  # type: ignore

        midi_out = rtmidi.MidiOut()
        midi_in = rtmidi.MidiIn()
        midi_out.open_virtual_port("CompareDeck")
        midi_in.open_virtual_port("CompareDeck")
        return midi_out, midi_in
    except Exception as exc:
        print(f"Virtual MIDI unavailable ({exc}); will drive Mixxx via Custom.kbd.cfg + xdotool.", flush=True)
        return None, None


def sanitize_mixxx_filename(name: str) -> str:
    return re.sub(r"[^A-Za-z0-9._-]+", "_", name).strip("_")


def find_mixxx_window(pid: int, env: dict, timeout: float = 20.0) -> str | None:
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        res = subprocess.run(
            ["xdotool", "search", "--onlyvisible", "--pid", str(pid)],
            env=env,
            text=True,
            capture_output=True,
        )
        wids = [w.strip() for w in res.stdout.splitlines() if w.strip()]
        if not wids:
            res2 = subprocess.run(
                ["xdotool", "search", "--onlyvisible", "--name", "Mixxx"],
                env=env,
                text=True,
                capture_output=True,
            )
            wids = [w.strip() for w in res2.stdout.splitlines() if w.strip()]
        if wids:
            # Prefer the largest visible window (main Mixxx deck window, not splash/dialog).
            best_wid = wids[-1]
            best_area = -1
            for w in wids:
                geom = subprocess.run(
                    ["xdotool", "getwindowgeometry", "--shell", w],
                    env=env,
                    text=True,
                    capture_output=True,
                ).stdout
                mw = re.search(r"WIDTH=(\d+)", geom)
                mh = re.search(r"HEIGHT=(\d+)", geom)
                if mw and mh:
                    area = int(mw.group(1)) * int(mh.group(1))
                    if area > best_area:
                        best_area = area
                        best_wid = w
            return best_wid
        time.sleep(0.3)
    return None


def probe_mixxx_controller_name(settings_dir: Path, track: Path, env: dict) -> str | None:
    proc = subprocess.Popen(
        [
            "mixxx",
            "--settings-path",
            str(settings_dir),
            "--safe-mode",
            "--controller-debug",
            str(track),
        ],
        env=env,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
    )
    found_name = None
    start = time.monotonic()
    assert proc.stdout is not None
    while time.monotonic() - start < 10.0:
        line = proc.stdout.readline()
        if not line:
            if proc.poll() is not None:
                break
            time.sleep(0.05)
            continue
        m = re.search(r'CompareDeck[^"\n]*', line)
        if m and ("Controller" in line or "PortMidi" in line or "MIDI" in line):
            cand = m.group(0).strip().rstrip('"\',')
            if len(cand) >= len("CompareDeck"):
                found_name = cand
                break
    proc.terminate()
    try:
        proc.wait(timeout=5)
    except subprocess.TimeoutExpired:
        proc.kill()
    return found_name


def main() -> None:
    parser = argparse.ArgumentParser(description="Drive Mixxx headlessly and record a loop.")
    parser.add_argument("--track", type=Path, required=True, help="Input track WAV")
    parser.add_argument("--meta", type=Path, required=True, help="Track metadata JSON")
    parser.add_argument("--out", type=Path, required=True, help="Output recorded WAV")
    parser.add_argument("--log", type=Path, help="Optional Mixxx log file")
    parser.add_argument("--shots", type=Path, help="Optional directory for screenshots")
    parser.add_argument("--laps", type=int, default=6, help="Number of loop laps to record")
    args = parser.parse_args()

    meta = json.loads(args.meta.read_text())
    rate = int(meta["sample_rate"])
    loop_start_sec = float(meta["loop_start_sec"])
    loop_end_sec = float(meta["loop_end_sec"])
    loop_len_sec = float(meta["loop_length_sec"])

    print(f"Setting up PulseAudio virtual sink at {rate} Hz...", flush=True)
    sink_name = setup_pulseaudio(rate)

    midi_out, midi_in = open_virtual_midi()
    use_midi = midi_out is not None

    work = Path(tempfile.mkdtemp(prefix="mixxx-compare-"))
    try:
        settings_dir = work / "settings"
        rec_dir = work / "recordings"
        music_dir = args.track.resolve().parent

        env = os.environ.copy()
        env["QT_QPA_PLATFORM"] = "xcb"
        env["LIBGL_ALWAYS_SOFTWARE"] = "1"

        if args.shots:
            args.shots.mkdir(parents=True, exist_ok=True)

        # Start a minimal window manager so Qt focus, dialogs, and xdotool work cleanly under Xvfb.
        wm = None
        if shutil.which("openbox"):
            wm = subprocess.Popen(["openbox"], env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
            time.sleep(0.5)

        # Ensure ~/Music exists in case Mixxx still prompts for a default library folder.
        (Path.home() / "Music").mkdir(parents=True, exist_ok=True)

        dev_name = None
        if use_midi:
            write_mixxx_config(settings_dir, music_dir, rec_dir, rate)
            dev_name = probe_mixxx_controller_name(settings_dir, args.track.resolve(), env)
            print(f"Discovered Mixxx MIDI device name: {dev_name!r}", flush=True)
            shutil.rmtree(settings_dir, ignore_errors=True)
            shutil.rmtree(rec_dir, ignore_errors=True)

        settings_dir.mkdir(parents=True, exist_ok=True)
        rec_dir.mkdir(parents=True, exist_ok=True)
        install_keyboard_mapping(settings_dir)

        if use_midi:
            install_controller_files(settings_dir, meta, args.laps, "CompareDeck.midi.xml")
            if dev_name:
                safe = sanitize_mixxx_filename(dev_name)
                install_controller_files(settings_dir, meta, args.laps, f"{safe}.midi.xml")
                if "/" not in dev_name:
                    install_controller_files(settings_dir, meta, args.laps, f"{dev_name}.midi.xml")

        write_mixxx_config(
            settings_dir,
            music_dir,
            rec_dir,
            rate,
            controller_section=dev_name if use_midi else None,
            preset_file=(f"{dev_name}.midi.xml" if dev_name else "CompareDeck.midi.xml") if use_midi else None,
        )

        # Start parec capture on the PulseAudio virtual sink monitor.
        pulse_wav = work / "pulse_capture.wav"
        parec = subprocess.Popen(
            [
                "parec",
                "--format=s24le",
                f"--rate={rate}",
                "--channels=2",
                "--file-format=wav",
                "-d",
                f"{sink_name}.monitor",
                str(pulse_wav),
            ],
            stdout=subprocess.DEVNULL,
            stderr=subprocess.PIPE,
        )

        cmd = [
            "mixxx",
            "--settings-path",
            str(settings_dir),
            "--safe-mode",
            "--developer",
        ]
        if use_midi:
            cmd.append("--controller-debug")
        cmd.append(str(args.track.resolve()))

        mixxx_proc = subprocess.Popen(
            cmd,
            env=env,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            text=True,
        )

        log_lines: list[str] = []
        done_event = threading.Event()
        init_seen = threading.Event()
        loaded_event = threading.Event()

        def reader():
            assert mixxx_proc.stdout is not None
            for raw in mixxx_proc.stdout:
                line = raw.rstrip()
                log_lines.append(line)
                if any(k in line for k in ("COMPARE_", "SoundDevice", "Track", "Analyser", "BPM", "Recording", "Error", "Warning")):
                    print("  [mixxx]", line, flush=True)
                if "COMPARE_INIT" in line:
                    init_seen.set()
                if "COMPARE_DONE" in line:
                    done_event.set()
                if "AnalyserQueue" in line or "Successfully loaded track" in line or "BpmDetector" in line:
                    loaded_event.set()

        t = threading.Thread(target=reader, daemon=True)
        t.start()

        if use_midi:
            deadline = time.monotonic() + 45.0
            sent_cc = False
            while time.monotonic() < deadline and not done_event.is_set():
                if mixxx_proc.poll() is not None:
                    break
                if not sent_cc and init_seen.is_set():
                    time.sleep(0.5)
                    midi_out.send_message([0xB0, 0x01, 0x7F])
                    sent_cc = True
                time.sleep(0.1)
        else:
            # Keyboard-driven mode (works with zero /dev/snd kernel modules).
            # Dismiss any first-run modal dialog (e.g. "Choose music library directory") until only the main Mixxx deck remains.
            wid = None
            deadline = time.monotonic() + 25.0
            while time.monotonic() < deadline and mixxx_proc.poll() is None:
                res = subprocess.run(
                    ["xdotool", "search", "--onlyvisible", "--pid", str(mixxx_proc.pid)],
                    env=env,
                    text=True,
                    capture_output=True,
                )
                wids = [w.strip() for w in res.stdout.splitlines() if w.strip()]
                dialog_wid = None
                main_wid = None
                for w in wids:
                    name = subprocess.run(
                        ["xdotool", "getwindowname", w],
                        env=env,
                        text=True,
                        capture_output=True,
                    ).stdout.strip()
                    if "Choose" in name or "Directory" in name or "Preferences" in name or "Sound" in name or "First" in name:
                        dialog_wid = (w, name)
                    elif "Mixxx" in name:
                        main_wid = w
                if dialog_wid:
                    dw, dname = dialog_wid
                    print(f"Dismissing Mixxx dialog: id={dw} name={dname!r}", flush=True)
                    subprocess.run(["xdotool", "windowactivate", "--sync", dw], env=env, check=False)
                    time.sleep(0.2)
                    # Press Alt+c (Choose) on the music directory dialog, else Escape.
                    if "Choose" in dname or "Directory" in dname:
                        send_key(dw, "alt+c", env)
                        time.sleep(0.3)
                        send_key(dw, "Escape", env)
                    else:
                        send_key(dw, "Escape", env)
                    time.sleep(0.8)
                    continue
                if main_wid and len(wids) == 1:
                    wid = main_wid
                    break
                time.sleep(0.4)

            print(f"Mixxx main window id: {wid!r}, alive={mixxx_proc.poll() is None}", flush=True)
            if wid:
                subprocess.run(["xdotool", "windowactivate", "--sync", wid], env=env, check=False)
                subprocess.run(["xdotool", "windowfocus", "--sync", wid], env=env, check=False)

            # Wait for track load + BPM analysis to finish.
            loaded_event.wait(timeout=12.0)
            time.sleep(4.0)

            # Check once more for any late dialog (e.g. sound hardware warning) before playing.
            res = subprocess.run(
                ["xdotool", "search", "--onlyvisible", "--pid", str(mixxx_proc.pid)],
                env=env,
                text=True,
                capture_output=True,
            )
            for w in [x.strip() for x in res.stdout.splitlines() if x.strip()]:
                name = subprocess.run(["xdotool", "getwindowname", w], env=env, text=True, capture_output=True).stdout.strip()
                if w != wid and name and name != "Mixxx":
                    print(f"Dismissing late dialog: id={w} name={name!r}", flush=True)
                    subprocess.run(["xdotool", "windowactivate", "--sync", w], env=env, check=False)
                    send_key(w, "Escape", env)
                    time.sleep(0.5)

            if args.shots:
                take_screenshot(args.shots / "01_loaded.png", env)

            if mixxx_proc.poll() is None:
                if wid:
                    subprocess.run(["xdotool", "windowactivate", "--sync", wid], env=env, check=False)

                # Start Mixxx built-in lossless WAV recording ('r' via Custom.kbd.cfg).
                print("Starting Mixxx recording ('r')...", flush=True)
                send_key(wid, "r", env)
                time.sleep(0.5)

                # Start playback on Deck 1 ('d').
                t_play = time.monotonic()
                print("Starting playback ('d')...", flush=True)
                send_key(wid, "d", env)

                # Press Loop In ('1') at beat 8 (quantize is on, so it snaps to beat 8).
                wait_in = max(0.0, loop_start_sec - (time.monotonic() - t_play))
                time.sleep(wait_in)
                print(f"Pressing Loop In ('1') at +{time.monotonic() - t_play:.3f}s (target {loop_start_sec:.3f}s)...", flush=True)
                send_key(wid, "1", env)

                # Press Loop Out ('2') at beat 12 (quantize snaps to beat 12 and starts looping).
                wait_out = max(0.0, loop_end_sec - (time.monotonic() - t_play))
                time.sleep(wait_out)
                print(f"Pressing Loop Out ('2') at +{time.monotonic() - t_play:.3f}s (target {loop_end_sec:.3f}s)...", flush=True)
                send_key(wid, "2", env)

                time.sleep(1.2)
                if args.shots:
                    take_screenshot(args.shots / "02_looping.png", env)

                remaining = max(2.0, args.laps * loop_len_sec - 1.0)
                print(f"Recording {args.laps} laps ({remaining:.2f}s more)...", flush=True)
                time.sleep(remaining)

                # Stop playback and stop Mixxx recording.
                print("Stopping playback ('d') and recording ('r')...", flush=True)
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

        parec.send_signal(signal.SIGINT)
        try:
            parec.wait(timeout=5)
        except subprocess.TimeoutExpired:
            parec.kill()

        if args.log:
            args.log.parent.mkdir(parents=True, exist_ok=True)
            args.log.write_text("\n".join(log_lines) + "\n")

        mixxx_wavs = sorted(rec_dir.glob("*.wav"))
        args.out.parent.mkdir(parents=True, exist_ok=True)
        if mixxx_wavs:
            chosen = mixxx_wavs[-1]
            shutil.copy2(chosen, args.out)
            print(f"Saved Mixxx internal WAV recording ({chosen.name}, {args.out.stat().st_size} bytes) -> {args.out}")
            if pulse_wav.exists() and pulse_wav.stat().st_size > 1000:
                shutil.copy2(pulse_wav, args.out.with_suffix(".pulse.wav"))
        elif pulse_wav.exists() and pulse_wav.stat().st_size > 1000:
            shutil.copy2(pulse_wav, args.out)
            print(f"Saved PulseAudio monitor capture ({args.out.stat().st_size} bytes) -> {args.out}")
        else:
            print("ERROR: Neither Mixxx recording nor PulseAudio capture produced audio.", file=sys.stderr)
            sys.exit(1)
    finally:
        if "wm" in locals() and wm is not None:
            wm.terminate()
        if midi_out is not None:
            try:
                midi_out.close_port()
                midi_in.close_port()
            except Exception:
                pass
        shutil.rmtree(work, ignore_errors=True)


if __name__ == "__main__":
    main()
