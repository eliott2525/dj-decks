# Synthetic test audio files

Every file here is generated from math expressions using `ffmpeg`, with `-map_metadata -1` so no personal data enters the repository.

- Lossless 44.1 kHz stereo files are 0.15 s long (6,615 frames) with silence until `t = 0.05 s` (frame 2,205), then `0.6 * cos(2*pi*440*(t-0.05))` on the left and `-0.3 * cos(2*pi*660*(t-0.05))` on the right.
- Lossy 44.1 kHz stereo files are 0.5 s long (22,050 frames, larger than `CHUNK = 16,384`) with the same sharp start at frame 2,205.

## Exact commands

```bash
DIR=engine/decode/tests/files
EXPR="'gte(t,0.05)*0.6*cos(2*PI*440*(t-0.05))|gte(t,0.05)*-0.3*cos(2*PI*660*(t-0.05))'"

ffmpeg -y -v error -f lavfi -i "aevalsrc=$EXPR:s=44100:d=0.15" -map_metadata -1 -c:a pcm_s16le "$DIR/wav_s16.wav"
ffmpeg -y -v error -f lavfi -i "aevalsrc=$EXPR:s=44100:d=0.15" -map_metadata -1 -c:a pcm_s24le "$DIR/wav_s24.wav"
ffmpeg -y -v error -f lavfi -i "aevalsrc=$EXPR:s=44100:d=0.15" -map_metadata -1 -c:a pcm_f32le "$DIR/wav_f32.wav"
ffmpeg -y -v error -f lavfi -i "aevalsrc=$EXPR:s=44100:d=0.15" -map_metadata -1 -c:a pcm_s16be "$DIR/aiff_s16.aiff"
ffmpeg -y -v error -f lavfi -i "aevalsrc=$EXPR:s=44100:d=0.15" -map_metadata -1 -c:a flac -sample_fmt s16 "$DIR/flac_s16.flac"
ffmpeg -y -v error -f lavfi -i "aevalsrc=$EXPR:s=44100:d=0.15" -map_metadata -1 -c:a flac -sample_fmt s32 -bits_per_raw_sample 24 "$DIR/flac_s24.flac"
ffmpeg -y -v error -f lavfi -i "aevalsrc=$EXPR:s=44100:d=0.15" -map_metadata -1 -c:a alac "$DIR/alac_s16.m4a"

ffmpeg -y -v error -f lavfi -i "aevalsrc=$EXPR:s=44100:d=0.5" -map_metadata -1 -c:a libmp3lame -b:a 128k "$DIR/mp3_xing.mp3"
ffmpeg -y -v error -f lavfi -i "aevalsrc=$EXPR:s=44100:d=0.5" -map_metadata -1 -c:a libmp3lame -b:a 128k -write_xing 0 "$DIR/mp3_noxing.mp3"
ffmpeg -y -v error -f lavfi -i "aevalsrc=$EXPR:s=44100:d=0.5" -map_metadata -1 -c:a aac -b:a 128k "$DIR/aac_m4a.m4a"
ffmpeg -y -v error -f lavfi -i "aevalsrc=$EXPR:s=44100:d=0.5" -map_metadata -1 -c:a aac -b:a 128k -f adts "$DIR/aac_adts.aac"

ffmpeg -y -v error -f lavfi -i "aevalsrc='gte(t,0.05)*0.5*cos(2*PI*440*(t-0.05))':s=44100:d=0.15:c=mono" -map_metadata -1 -c:a pcm_s16le "$DIR/mono_s16.wav"
ffmpeg -y -v error -f lavfi -i "aevalsrc='gte(t,0.05)*0.5*cos(2*PI*440*(t-0.05))|gte(t,0.05)*0.25*cos(2*PI*880*(t-0.05))':s=48000:d=0.2" -map_metadata -1 -c:a flac -sample_fmt s16 "$DIR/flac_48k.flac"
ffmpeg -y -v error -f lavfi -i "aevalsrc='gte(t,0.02)*0.5*cos(2*PI*440*(t-0.02))|gte(t,0.02)*0.25*cos(2*PI*880*(t-0.02))':s=96000:d=0.1" -map_metadata -1 -c:a flac -sample_fmt s16 "$DIR/flac_96k.flac"
ffmpeg -y -v error -f lavfi -i "aevalsrc='0.5*sin(2*PI*440*t)|-0.25*sin(2*PI*440*t)|0.9*sin(2*PI*1000*t)|0.9*sin(2*PI*1200*t)|0.9*sin(2*PI*1400*t)|0.9*sin(2*PI*1600*t)':s=44100:d=0.05:c=5.1" -map_metadata -1 -c:a pcm_s16le "$DIR/surround_51.wav"
```

`two_sounds.flac` has quiet notes, a silence, and a loud start at frame 24,576. A test damages it on the way.

```bash
ffmpeg -y -f lavfi -i "aevalsrc='lt(n,18000)*0.15*sin(2*PI*300*n/44100)+gte(n,24576)*0.8*cos(2*PI*440*(n-24576)/44100)|lt(n,18000)*0.15*sin(2*PI*350*n/44100)+gte(n,24576)*-0.4*cos(2*PI*660*(n-24576)/44100)':s=44100:d=0.6" -map_metadata -1 -c:a flac -sample_fmt s16 two_sounds.flac
```
