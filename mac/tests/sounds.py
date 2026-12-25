"""Sound for the tests of the export, all calculated, and what `deck-play` has to make of it.

  sounds.py make FOLDER          writes the music
  sounds.py play EXPORT WORK     finds the corrected track there and plays it. DECK_PLAY says where `deck-play` is"""
import array
import hashlib
import json
import os
from pathlib import Path
import struct
import subprocess
import sys

RATE = 48000
SECONDS = 12
# Mixes the numbers of the frames, so that they sound like noise and no program finds a beat in them.
MIX = 0x9e3779
BACK = pow(MIX, -1, 1 << 24)


def chunk(name, content):
    return name + struct.pack('<I', len(content)) + content


def wav(title, frames, extra=b''):
    """32-bit floats, so that every frame arrives bit for bit."""
    info = b'INFO' + chunk(b'INAM', title.encode().ljust(16))
    parts = [chunk(b'fmt ', struct.pack('<HHIIHH', 3, 2, RATE, RATE * 8, 8, 32)), chunk(b'LIST', info)]
    if extra:
        parts.append(chunk(b'junk', extra))
    return chunk(b'RIFF', b'WAVE' + b''.join(parts) + chunk(b'data', frames.tobytes()))


def numbered():
    """Each frame says which one it is."""
    out = array.array('f')
    for n in range(SECONDS * RATE):
        mixed = n * MIX & 0xffffff
        out.extend(((mixed & 0xfff) / 8192 + 1 / 16, -(mixed >> 12) / 8192 - 1 / 16))
    return out


def number(left, right):
    low, high = (left - 1 / 16) * 8192, (-right - 1 / 16) * 8192
    whole = low.is_integer() and high.is_integer() and 0 <= low < 4096 and 0 <= high < 4096
    n = (int(high) << 12 | int(low)) * BACK & 0xffffff if whole else SECONDS * RATE
    return n if n < SECONDS * RATE else None


def everything(folder):
    return {str(p.relative_to(folder)): hashlib.sha256(p.read_bytes()).hexdigest()
            for p in sorted(folder.rglob('*')) if p.is_file()}


def deck_play(*words, codes=(0,)):
    done = subprocess.run([os.environ['DECK_PLAY'], *map(str, words)], capture_output=True, text=True, timeout=120)
    assert done.returncode in codes, (words, done.returncode, done.stdout, done.stderr)
    return done.stdout + done.stderr


def play(folder, root):
    """Finds and plays the corrected track, with a loop of 4 beats. Its beginning has to be on the owner's grid."""
    listed = deck_play('find', folder, 'numbered')
    assert 'Numbered' in listed and '120.00' in listed and 'Quiet' not in listed, listed
    script, sound, report = root / 'script.txt', root / 'sound.wav', root / 'report.json'
    script.write_text('0 key-lock off\n0.1 play\n1.62 loop 4\n6 end\n')
    # 1 only says that a block was late, and that says something about this computer.
    text = deck_play('run', '--runs', 1, '--script', script, '--save', sound, '--json', report,
                     '--stick', folder, 'numbered', codes=(0, 1))
    told = json.loads(report.read_text())
    owner = {'bpm': 120, 'first': .501, 'bar': True, 'from': 'owner', 'doubts': []}
    assert told['track']['grid'] == owner, told['track']
    assert told['stick']['file'] == 'whole' and told['missing_frames'] == 0 and 'your correction' in text, text
    data = sound.read_bytes()
    frames = array.array('f', data[data.index(b'data') + 8:])
    heard = [n for n in map(number, frames[::2], frames[1::2]) if n is not None]
    # Where two places are blended, a number can come out by accident. A real one has its next one behind it.
    heard = [a for a, b in zip(heard, heard[1:]) if b == a + 1]
    back = [(a, b) for a, b in zip(heard, heard[1:]) if b < a]
    assert back, 'the loop never went back'
    beat, blend = RATE // 2, RATE // 100
    for last, to in back:
        # The blend of 10 ms ends at the jump. Its last frame has so little of the old lap that it can arrive whole,
        # so the end of the lap also has to fit: that shows a loop that is one frame off.
        start = to + 1 if (to + 1 - round(.501 * RATE)) % beat == 0 else to
        assert (start - round(.501 * RATE)) % beat == 0 and last == start + 4 * beat - blend - 1, back
    print(f'deck-play looped 4 beats from frame {start}, on the corrected grid, {len(back)} times')


def make(folder, large=0):
    """`large` is how many bytes one file has besides its sound, so that a copy of it can be interrupted."""
    silence = array.array('f', bytes(4 * RATE * 8))
    (folder / 'numbered.wav').write_bytes(wav('Numbered', numbered()))
    (folder / 'quiet.wav').write_bytes(wav('Quiet', silence))
    (folder / 'gone.wav').write_bytes(wav('Gone', silence[:3 * RATE * 2]))
    (folder / 'large.wav').write_bytes(wav('Large', silence[:2 * RATE * 2], bytes(large)))


if __name__ == '__main__':
    if sys.argv[1] == 'make':
        make(Path(sys.argv[2]))
    else:
        play(Path(sys.argv[2]), Path(sys.argv[3]))
