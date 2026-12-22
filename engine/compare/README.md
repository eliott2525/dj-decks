# Comparing loops against Mixxx and OpenDeck

Scripts and settings that drive Mixxx and OpenDeck (freedj-3000) without a person or a sound card on GitHub's Ubuntu machines, measure what each program did to the sound, and pack loudness-matched lossless FLAC clips for the blind test in `chapters/02-the-sound-engine/loops.html`.

Both Mixxx and OpenDeck are GPL and our repo is MIT. These scripts only run them as programs for testing, using their public user documentation and keyboard/MIDI controls. No code from either project enters this repo.

## Files

| File | Job |
|---|---|
| `make_track.py` | Calculates a 31 s, 124 BPM, 44.1 kHz 24-bit stereo WAV (kick, bass, pad, hat) and `track.json` with exact beat positions. Target loop is beats 8 to 12 (1 bar, 85,354.84 frames). |
| `drive_mixxx.py` | Runs Mixxx 2.4 under `xvfb-run` + `openbox` + PulseAudio null sink (44.1 kHz), disables ReplayGain and EQ, turns Quantize on and Key Lock off, records Mixxx's built-in lossless WAV output, and exits. Uses virtual MIDI when `/dev/snd/seq` exists and falls back to `Custom.kbd.cfg` + `xdotool` on VMs without `/dev/snd`. |
| `mixxx/` | Custom Mixxx virtual MIDI mapping (`CompareDeck.midi.xml` and `CompareDeck-scripts.js`) for Linux machines with `/dev/snd/seq`. |
| `drive_opendeck.py` | Runs OpenDeck (`38a68a0`) under `xvfb-run` + `openbox` + PulseAudio null sink (44.1 kHz, resampling disabled), turns Master Tempo (key lock) off (`k`), cues back to 0 (`Return`), plays (`Space`), presses Loop In (`1`) at beat 8 and Loop Out (`2`) at beat 12, records `parec`, and exits (`q`). |
| `analyze.py` | Aligns a recording against `track.wav`, checks sample rate, gain, channel swap, straight-play residual, exact loop start/end/length per lap, blend width, and high-frequency excess (>3 kHz) at each jump. Exports a 3-lap phase-aligned FLAC clip matched to -23.70 LUFS (BS.1770 K-weighted). |
| `pack_clips.py` | Packs `loop_lab` WAVs, our 40 ms winner and 10 ms drawing blends on the 124 BPM track, Mixxx and OpenDeck recordings, and hidden "No jump" checks into lossless FLAC clips (< 1 MB each) and `clips.json`, verifying loudness with `ffmpeg ebur128`. |

## Running on GitHub Actions

Push to any branch named `compare/**` (or trigger `.github/workflows/compare.yml` manually). Download the `compare-mixxx` and `compare-opendeck` artifacts with `gh run download`.

## What we measured (GitHub Ubuntu 24.04, run 50985522662)

Both programs played the same 124.0 BPM 44.1 kHz stereo WAV with quantize on, key lock off, normal speed (0.00%), no effects, and unity gain, looping beats 8 to 12 (target start frame 170,709.7, target length 85,354.84 frames = 1,935.48 ms).

| Measurement | Mixxx 2.4.0 | OpenDeck (`38a68a0`) |
|---|---|---|
| Output rate | 44,100 Hz (native, no rate conversion) | 44,100 Hz (native, no rate conversion) |
| Capture source | Mixxx internal 16-bit WAV recorder | PulseAudio null sink (`parec`, 24-bit WAV) |
| Gain | -0.000 dB (L=1.00000, R=1.00000) | -0.003 dB (L=0.99971, R=0.99953) |
| Straight-play residual | -77.7 dB (16-bit quantization floor) | -35.0 dB (-66.9 dB on bass/pad, -26.4 dB on hi-hat) |
| Measured loop start | Frame 170,487.5 (-5.04 ms vs beat 8) | Frame 170,505.0 (-4.64 ms vs beat 8) |
| Measured loop length | 85,354.83 frames (spread 1.00 frame; -0.0001 ms) | 85,355.00 frames (spread 0.00 frames; +0.0037 ms) |
| Blend width at jump | 0.51 ms mean (varies per lap: 0, 40, 27, 1, 40, 27 frames) | 0.00 ms (0-sample hard cut at every lap) |
| Peak >3 kHz excess at jump | +6.62 dB on lap 4 (1-frame blend), 0.00 dB on 27/40-frame laps | +7.66 dB on every lap |
| Normalized blind-test clip | 5.806 s, -23.70 LUFS, 229.4 KiB FLAC | 5.806 s, -23.70 LUFS, 227.1 KiB FLAC |

Notes on what the measurements prove:

- Mixxx carries the fractional loop length across laps (alternating 85,354 and 85,355 frames) so it does not drift. Its blend length changes at every lap depending on where the loop end lands in the audio buffer, dropping to 1 frame (0.02 ms) on lap 4 and adding a +6.62 dB click above 3 kHz.
- OpenDeck rounds loop length to whole frames (85,355 frames every lap) and cuts with 0 frames of blend, adding a +7.66 dB click above 3 kHz at every lap. When Loop Out arrived slightly late on the first lap, OpenDeck jumped back to the loop start instead of keeping phase.
- Both beat detectors placed beat 8 about 5 ms before the exact mathematical onset (Mixxx -5.04 ms, OpenDeck -4.64 ms). When packing the blind-test clip, `analyze.py` shifts the clip start by that grid offset so A/B/C/D switching stays phase-locked to the exact same kick across all engines.
