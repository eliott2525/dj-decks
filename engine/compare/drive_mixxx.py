#!/usr/bin/env python3
"""Drive Mixxx headlessly on Linux (Xvfb + PulseAudio + virtual MIDI) and record its loop."""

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
    # Route ALSA default device to PulseAudio so PortAudio/ALSA finds a working output without hardware.
    asoundrc = Path.home() / ".asoundrc"
    asoundrc.write_text(
        "pcm.!default {\n    type pulse\n}\nctl.!default {\n    type pulse\n}\n"
    )

    subprocess.run(["pulseaudio", "--kill"], check=False, capture_output=True)
    time.sleep(0.3)
    subprocess.run(
        [
            "pulseaudio",
            "--start",
            "--exit-idle-time=-1",
            "--log-level=error",
        ],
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


def write_mixxx_config(
    settings_dir: Path,
    music_dir: Path,
    rec_dir: Path,
    rate: int,
    controller_section: str | None = None,
    preset_file: str | None = None,
) -> None:
    """Write minimal Mixxx settings so it starts with no dialogs, ReplayGain off, WAV recording, ALSA default."""
    settings_dir.mkdir(parents=True, exist_ok=True)
    rec_dir.mkdir(parents=True, exist_ok=True)

    cfg_lines = [
        "[Config]",
        "Version=2.4.0",
        "",
        "[Library]",
        f"Directory={music_dir}",
        "RescanOnStartup=0",
        "",
        "[ReplayGain]",
        "ReplayGainEnabled=0",
        "InitialReplayGainBoost=0",
        "InitialDefaultBoost=0",
        "ReplayGainAnalyserEnabled=0",
        "",
        "[Recording]",
        f"Directory={rec_dir}",
        "Encoding=WAV",
        "CueEnabled=0",
        "FileSize=4 GB",
        "",
        "[Controls]",
        "quantize=1",
        "keylock=0",
        "CueDefault=0",
        "AutoHotcueColors=0",
        "",
        "[Master]",
        "gain=1.0",
        "balance=0.0",
        "mono_mixdown=0",
        "",
        "[Mixer Profile]",
        "EnableEqs=0",
        "HiEQFrequency=2484",
        "LoEQFrequency=246",
        "",
        "[BPM]",
        "BPMDetectionEnabled=1",
        "ReanalyzeWhenSettingsChange=0",
        "",
        "[Soundcard]",
        "Samplerate=" + str(rate),
        "",
    ]

    if controller_section and preset_file:
        cfg_lines += [
            "[Controller]",
            f"{controller_section}=1",
            "",
            "[ControllerPreset]",
            f"{controller_section}={preset_file}",
            "",
        ]

    (settings_dir / "mixxx.cfg").write_text("\n".join(cfg_lines) + "\n")

    # Configure ALSA default output at the track's sample rate.
    sound_xml = f"""<?xml version="1.0" encoding="utf-8"?>
<SoundManagerConfig samplerate="{rate}" api="ALSA" audio_buffer_size="1024" sync_buffers="2" force_network_clock="0">
 <SoundDevice name="default">
  <output type="Master" index="0" channel="0" channel_count="2"/>
 </SoundDevice>
</SoundManagerConfig>
"""
    (settings_dir / "soundconfig.xml").write_text(sound_xml)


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
    """Open a virtual ALSA sequencer MIDI port so Mixxx sees a live controller."""
    try:
        import rtmidi  # type: ignore

        midi_out = rtmidi.MidiOut()
        midi_in = rtmidi.MidiIn()
        midi_out.open_virtual_port("CompareDeck")
        midi_in.open_virtual_port("CompareDeck")
        return midi_out, midi_in
    except Exception as exc:
        print(f"Virtual MIDI unavailable: {exc}", file=sys.stderr)
        return None, None


def sanitize_mixxx_filename(name: str) -> str:
    """Match Mixxx's filename sanitization for auto-matched controller mappings."""
    return re.sub(r"[^A-Za-z0-9._-]+", "_", name).strip("_")


def probe_mixxx_controller_name(settings_dir: Path, track: Path, env: dict) -> str | None:
    """Run Mixxx briefly with --controller-debug to see the exact PortMidi device name."""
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
    lines: list[str] = []
    start = time.monotonic()
    assert proc.stdout is not None
    while time.monotonic() - start < 10.0:
        line = proc.stdout.readline()
        if not line:
            if proc.poll() is not None:
                break
            time.sleep(0.05)
            continue
        lines.append(line.rstrip())
        # Mixxx logs lines like: PortMidi: Found input device "CompareDeck:CompareDeck 128:0"
        m = re.search(r'CompareDeck[^"\n]*', line)
        if m and ("Controller" in line or "PortMidi" in line or "MIDI" in line or "Scanning" in line):
            cand = m.group(0).strip().rstrip('"\',')
            if len(cand) >= len("CompareDeck"):
                found_name = cand
                break
    proc.terminate()
    try:
        proc.wait(timeout=5)
    except subprocess.TimeoutExpired:
        proc.kill()
    print("Probe Mixxx controller lines:")
    for ln in lines:
        if any(k in ln for k in ("MIDI", "Controller", "PortMidi", "CompareDeck", "Sound", "ALSA", "Audio", "Error", "Warning")):
            print("  ", ln)
    return found_name


def main() -> None:
    parser = argparse.ArgumentParser(description="Drive Mixxx headlessly and record a loop.")
    parser.add_argument("--track", type=Path, required=True, help="Input track WAV")
    parser.add_argument("--meta", type=Path, required=True, help="Track metadata JSON")
    parser.add_argument("--out", type=Path, required=True, help="Output recorded WAV")
    parser.add_argument("--log", type=Path, help="Optional Mixxx log file")
    parser.add_argument("--laps", type=int, default=6, help="Number of loop laps to record")
    args = parser.parse_args()

    meta = json.loads(args.meta.read_text())
    rate = int(meta["sample_rate"])

    print(f"Setting up PulseAudio virtual sink at {rate} Hz...")
    sink_name = setup_pulseaudio(rate)

    midi_out, midi_in = open_virtual_midi()
    if midi_out is None:
        print("ERROR: Cannot open virtual MIDI port (/dev/snd/seq missing or python3-rtmidi failed).", file=sys.stderr)
        sys.exit(2)

    work = Path(tempfile.mkdtemp(prefix="mixxx-compare-"))
    try:
        settings_dir = work / "settings"
        rec_dir = work / "recordings"
        music_dir = args.track.resolve().parent

        env = os.environ.copy()
        env["QT_QPA_PLATFORM"] = "xcb"
        env["LIBGL_ALWAYS_SOFTWARE"] = "1"

        # Step 1: discover exact Mixxx PortMidi device name.
        write_mixxx_config(settings_dir, music_dir, rec_dir, rate)
        dev_name = probe_mixxx_controller_name(settings_dir, args.track.resolve(), env)
        print(f"Discovered Mixxx MIDI device name: {dev_name!r}")

        # Clean settings dir for the real recording run.
        shutil.rmtree(settings_dir, ignore_errors=True)
        shutil.rmtree(rec_dir, ignore_errors=True)
        settings_dir.mkdir(parents=True)
        rec_dir.mkdir(parents=True)

        # Install mapping under both default name and exact PortMidi device name (Mixxx auto-loads exact match).
        install_controller_files(settings_dir, meta, args.laps, "CompareDeck.midi.xml")
        if dev_name:
            safe = sanitize_mixxx_filename(dev_name)
            install_controller_files(settings_dir, meta, args.laps, f"{safe}.midi.xml")
            # Also copy with exact raw name if valid filename characters only.
            if "/" not in dev_name:
                install_controller_files(settings_dir, meta, args.laps, f"{dev_name}.midi.xml")

        write_mixxx_config(
            settings_dir,
            music_dir,
            rec_dir,
            rate,
            controller_section=dev_name,
            preset_file=f"{dev_name}.midi.xml" if dev_name else "CompareDeck.midi.xml",
        )

        # Start parec backup capture on the PulseAudio virtual sink monitor.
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

        # Launch Mixxx with the track loaded directly into Deck 1.
        mixxx_proc = subprocess.Popen(
            [
                "mixxx",
                "--settings-path",
                str(settings_dir),
                "--safe-mode",
                "--controller-debug",
                str(args.track.resolve()),
            ],
            env=env,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            text=True,
        )

        log_lines: list[str] = []
        done_event = threading.Event()
        init_seen = threading.Event()

        def reader():
            assert mixxx_proc.stdout is not None
            for raw in mixxx_proc.stdout:
                line = raw.rstrip()
                log_lines.append(line)
                if "COMPARE_" in line:
                    print("  [mixxx]", line, flush=True)
                if "COMPARE_INIT" in line:
                    init_seen.set()
                if "COMPARE_DONE" in line:
                    done_event.set()

        t = threading.Thread(target=reader, daemon=True)
        t.start()

        # Also send CC 1 after a few seconds in case init ran before track loaded or needs trigger.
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

        if not done_event.is_set():
            print("WARNING: Mixxx did not report COMPARE_DONE before timeout.", file=sys.stderr)

        time.sleep(0.4)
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

        # Prefer Mixxx's own built-in lossless WAV recording; fall back to PulseAudio monitor capture.
        mixxx_wavs = sorted(rec_dir.glob("*.wav"))
        args.out.parent.mkdir(parents=True, exist_ok=True)
        if mixxx_wavs:
            chosen = mixxx_wavs[-1]
            shutil.copy2(chosen, args.out)
            print(f"Saved Mixxx internal WAV recording ({chosen.name}, {args.out.stat().st_size} bytes) -> {args.out}")
            # Also save PulseAudio capture alongside if available for cross-checking.
            if pulse_wav.exists() and pulse_wav.stat().st_size > 1000:
                shutil.copy2(pulse_wav, args.out.with_suffix(".pulse.wav"))
        elif pulse_wav.exists() and pulse_wav.stat().st_size > 1000:
            shutil.copy2(pulse_wav, args.out)
            print(f"Mixxx internal recording not found; saved PulseAudio monitor capture ({args.out.stat().st_size} bytes) -> {args.out}")
        else:
            print("ERROR: Neither Mixxx recording nor PulseAudio capture produced audio.", file=sys.stderr)
            sys.exit(1)
    finally:
        try:
            midi_out.close_port()
            midi_in.close_port()
        except Exception:
            pass
        shutil.rmtree(work, ignore_errors=True)


if __name__ == "__main__":
    main()
