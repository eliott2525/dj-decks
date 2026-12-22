# Two clicks

Each file has 12,288 stereo frames except clicks.m4a, which has 12,000 to test end padding. The left click is at frame
2,400 and the right one at 9,600. They have opposite signs so a swap is easy
to hear. The FLAC uses short blocks to test damaged packets.

To make them again in this folder with FFmpeg 8.0.1 and Bash, run

```bash
sound() {
    ffmpeg -loglevel error -y -f lavfi \
        -i "aevalsrc=0.75*eq(n\,2400)|-0.5*eq(n\,9600):s=48000:d=${duration:-0.256}" \
        -map_metadata -1 -sample_fmt "$1" -c:a "$2" "${@:3}"
}
sound s16p libmp3lame -b:a 256k clicks.mp3
duration=0.250 sound fltp aac -b:a 256k clicks.m4a
sound fltp aac -b:a 256k clicks.aac
sound s32p alac lossless.m4a
sound s16 flac -frame_size 1024 clicks.flac
```

The tests read these files directly. They also build WAV and AIFF files in memory.
