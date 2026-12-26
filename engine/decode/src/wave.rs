use std::io::{self, Read, Seek, SeekFrom};
use symphonia::core::io::MediaSource;

/// Whether a program wrote this size because it couldn't know the length: it sent its sound to another one. SoX has a
/// number of its own for a WAV, and one for an AIFF, which it makes a whole number of frames, with 8 bytes before them.
fn is_unknown(size: u32) -> bool {
    matches!(size, 0x7eff_ff00..=0x7f00_0100 | 0x7fff_f000 | u32::MAX)
}

/// Maximum chunks scanned before the sound when checking the sizes.
const MAX_CHUNKS: usize = 64;

/// Where a size field of 4 bytes is, and what stands there from now on.
type Patch = (u64, [u8; 4]);

/// A WAV or AIFF with up to two size fields that are patched on read, without copying the file. A recorder that crashed
/// leaves 0 in a WAV, a program that sends its sound to another one can't know the size, and a copy can stop halfway.
pub(crate) struct Patched<S> {
    file: S,
    len: u64,
    pos: u64,
    patches: [Option<Patch>; 2],
}

impl<S: MediaSource + 'static> Patched<S> {
    /// Inspects a WAV or AIFF, and wraps it if its sizes would keep the decoder from the sound that is there. `true` when
    /// the head of an AIFF promises more sound than that. Always rewinds the file to byte 0.
    pub(crate) fn wrap(mut file: S) -> (Box<dyn MediaSource>, bool) {
        let (patches, cut) = match find_wav_patches(&mut file) {
            [None, None] => find_aiff_patches(&mut file),
            patches => (patches, false),
        };
        let _ = file.seek(SeekFrom::Start(0));
        if patches.iter().any(Option::is_some) {
            let len = file.byte_len().unwrap_or(0);
            (Box::new(Self { file, len, pos: 0, patches }), cut)
        } else {
            (Box::new(file), false)
        }
    }
}

impl<S: MediaSource> Read for Patched<S> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let start = self.pos;
        let n = self.file.read(buf)?;
        self.pos = start + n as u64;
        let end = self.pos;

        for (patch_start, size) in self.patches.into_iter().flatten() {
            let patch_end = patch_start + 4;
            let lo = start.max(patch_start);
            let hi = end.min(patch_end);
            if lo < hi {
                let slice_lo = (lo - start) as usize;
                let slice_hi = (hi - start) as usize;
                let from = (lo - patch_start) as usize;
                buf[slice_lo..slice_hi].copy_from_slice(&size[from..from + slice_hi - slice_lo]);
            }
        }
        Ok(n)
    }
}

impl<S: MediaSource> Seek for Patched<S> {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        let next = self.file.seek(pos)?;
        self.pos = next;
        Ok(next)
    }
}

impl<S: MediaSource> MediaSource for Patched<S> {
    fn is_seekable(&self) -> bool {
        true
    }

    fn byte_len(&self) -> Option<u64> {
        Some(self.len)
    }
}

/// Goes to the sound of a file of chunks: the place of that chunk, and its size. `None` when it isn't such a file.
fn find_sound(
    file: &mut impl MediaSource,
    names: [&[u8; 4]; 2],
    forms: &[&[u8; 4]],
    number: fn([u8; 4]) -> u32,
) -> Option<Found> {
    let file_len = file.byte_len()?;
    let mut head = [0u8; 12];
    file.seek(SeekFrom::Start(0)).and_then(|_| file.read_exact(&mut head)).ok()?;
    let [[outer, size, form], ..] = head.as_chunks::<4>().0.as_chunks::<3>().0 else { return None };
    if outer != names[0] || !forms.contains(&form) {
        return None;
    }
    let mut found = Found { file_len, outer: number(*size), sound: None };
    let mut pos = 12u64;
    for _ in 0..MAX_CHUNKS {
        let mut hdr = [0u8; 8];
        if pos + 8 > file_len || file.seek(SeekFrom::Start(pos)).and_then(|_| file.read_exact(&mut hdr)).is_err() {
            break;
        }
        let size = number([hdr[4], hdr[5], hdr[6], hdr[7]]);
        if hdr[..4] == *names[1] {
            found.sound = Some((pos, size));
            break;
        }
        pos += 8 + u64::from(size) + u64::from(size & 1);
    }
    Some(found)
}

struct Found {
    file_len: u64,
    /// What the head says about the size of everything after it.
    outer: u32,
    sound: Option<(u64, u32)>,
}

/// With `u32::MAX`, Symphonia takes a size as unknown, and reads to the end of the file.
fn find_wav_patches(file: &mut impl MediaSource) -> [Option<Patch>; 2] {
    let unknown = [0xFF; 4];
    let Some(Found { file_len, outer, sound }) = find_sound(file, [b"RIFF", b"data"], &[b"WAVE"], u32::from_le_bytes)
    else {
        return [None, None];
    };
    let Some((pos, size)) = sound else { return [(outer == 0).then_some((4, unknown)), None] };
    let end = pos + 8 + u64::from(size);
    // Only patch a zero `data` size when audio bytes actually follow the chunk header.
    let no_size = (size == 0 || is_unknown(size) && end > file_len) && pos + 8 < file_len;
    // Symphonia refuses a chunk that goes past the size of the whole file, and that one is a guess too. A program that adds
    // the length of its head to the largest number writes 35.
    let too_small = no_size || outer == 0 || 8 + u64::from(outer) < end;
    [too_small.then_some((4, unknown)), no_size.then_some((pos + 4, unknown))]
}

/// Symphonia looks for more chunks after the sound before it plays, and refuses a file that ends before them.
fn find_aiff_patches(file: &mut impl MediaSource) -> ([Option<Patch>; 2], bool) {
    let found = find_sound(file, [b"FORM", b"SSND"], &[b"AIFF", b"AIFC"], u32::from_be_bytes);
    let Some(Found { file_len, outer, sound: Some((pos, size)) }) = found else { return ([None, None], false) };
    let there = file_len - pos - 8;
    let too_long = u64::from(size) > there;
    // The sound comes after 8 bytes of its chunk. A program that never came back to write the sizes leaves 0 there, or those of
    // a file without any sound. When the size of the whole file is right, there is none.
    let is_whole = (file_len..=file_len + 1).contains(&(8 + u64::from(outer)));
    let no_size = size <= 8 && there > 8 && !is_whole || too_long && is_unknown(size);
    let cut = too_long && !no_size;
    let size = if no_size { there } else { u64::from(size).min(there) };
    let whole = pos + size;
    // With 8 more bytes than there are, Symphonia looks for one more chunk.
    if !cut && !no_size && (whole..file_len).contains(&u64::from(outer)) {
        return ([None, None], false);
    }
    let patch = |at, size: u64| Some((at, u32::try_from(size).unwrap_or(u32::MAX).to_be_bytes()));
    ([patch(4, whole), patch(pos + 4, size)], cut)
}
