use std::io::{self, Read, Seek, SeekFrom};
use symphonia::core::io::MediaSource;

/// SoX writes this size when it sends a WAV to another program and can't know the length.
const SOX_UNKNOWN: u32 = 0x7fff_f000;

/// Maximum WAV chunks scanned before `data` when checking for crashed-recorder zero sizes.
const MAX_CHUNKS: usize = 64;

/// A file with up to two 4-byte WAV size fields patched to `u32::MAX` on read.
/// Used for WAV files left with size 0 by a crashed recorder, without copying the file.
pub(crate) struct PatchedWav<S> {
    file: S,
    len: u64,
    pos: u64,
    patches: [Option<u64>; 2],
}

impl<S: MediaSource + 'static> PatchedWav<S> {
    /// Inspects a `RIFF....WAVE` file and wraps it if `RIFF` size is 0 or `data` size is 0 with audio after it.
    /// Always rewinds the file to byte 0.
    pub(crate) fn wrap_if_zero_sized(mut file: S) -> Box<dyn MediaSource> {
        let patches = find_zero_size_patches(&mut file);
        let _ = file.seek(SeekFrom::Start(0));
        if patches.iter().any(Option::is_some) {
            let len = file.byte_len().unwrap_or(0);
            Box::new(Self { file, len, pos: 0, patches })
        } else {
            Box::new(file)
        }
    }
}

impl<S: MediaSource> Read for PatchedWav<S> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let start = self.pos;
        let n = self.file.read(buf)?;
        self.pos = start + n as u64;
        let end = self.pos;

        for patch_start in self.patches.into_iter().flatten() {
            let patch_end = patch_start + 4;
            let lo = start.max(patch_start);
            let hi = end.min(patch_end);
            if lo < hi {
                let slice_lo = (lo - start) as usize;
                let slice_hi = (hi - start) as usize;
                buf[slice_lo..slice_hi].fill(0xFF);
            }
        }
        Ok(n)
    }
}

impl<S: MediaSource> Seek for PatchedWav<S> {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        let next = self.file.seek(pos)?;
        self.pos = next;
        Ok(next)
    }
}

impl<S: MediaSource> MediaSource for PatchedWav<S> {
    fn is_seekable(&self) -> bool {
        true
    }

    fn byte_len(&self) -> Option<u64> {
        Some(self.len)
    }
}

fn find_zero_size_patches(file: &mut impl MediaSource) -> [Option<u64>; 2] {
    let Some(file_len) = file.byte_len() else {
        return [None, None];
    };
    if file_len < 20 {
        return [None, None];
    }

    let mut head = [0u8; 12];
    if file.seek(SeekFrom::Start(0)).is_err() || file.read_exact(&mut head).is_err() {
        return [None, None];
    }
    if head[0..4] != *b"RIFF" || head[8..12] != *b"WAVE" {
        return [None, None];
    }

    let riff_len = u32::from_le_bytes([head[4], head[5], head[6], head[7]]);
    let mut riff_patch = (riff_len == 0).then_some(4u64);

    let mut data_patch = None;
    let mut pos = 12u64;
    for _ in 0..MAX_CHUNKS {
        if pos.saturating_add(8) > file_len {
            break;
        }
        if file.seek(SeekFrom::Start(pos)).is_err() {
            break;
        }
        let mut hdr = [0u8; 8];
        if file.read_exact(&mut hdr).is_err() {
            break;
        }
        let chunk_len = u32::from_le_bytes([hdr[4], hdr[5], hdr[6], hdr[7]]);
        if hdr[0..4] == *b"data" {
            // Only patch a zero `data` size when audio bytes actually follow the chunk header.
            let unknown = chunk_len == 0 || (chunk_len == SOX_UNKNOWN && pos + 8 + u64::from(chunk_len) > file_len);
            if unknown && pos + 8 < file_len {
                data_patch = Some(pos + 4);
                // The size of the whole file is a guess too.
                riff_patch = Some(4);
            }
            break;
        }
        let padded = u64::from(chunk_len) + u64::from(chunk_len & 1);
        let Some(next) = pos.checked_add(8).and_then(|p| p.checked_add(padded)) else {
            break;
        };
        if next <= pos || next > file_len {
            break;
        }
        pos = next;
    }

    [riff_patch, data_patch]
}
