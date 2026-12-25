use std::io::SeekFrom;
use symphonia::core::io::MediaSource;
use symphonia::core::meta::{Metadata, RawValue};

/// Bounds box traversal so crafted files cannot hang or reserve large amounts of memory.
const MAX_BOXES: usize = 4_096;
const MAX_ELST_ENTRIES: u32 = 64;
const MAX_TRIM_SAMPLES: u64 = 65_536;

/// Encoder delay and playable length found in an ISO/MP4 file.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Mp4Trim {
    /// Leading frames to drop after decoding.
    pub delay: u64,
    /// Exact number of valid frames to keep after `delay`, if known.
    pub valid_frames: Option<u64>,
    /// Trailing frames to drop if `valid_frames` is not known.
    pub padding: u64,
}

/// Edit list information extracted for one MP4 track before probing.
#[derive(Debug, Clone)]
pub(crate) struct TrackEdit {
    pub track_id: u32,
    pub media_timescale: u32,
    /// First active edit's `media_time` (>= 0), in `media_timescale` units.
    pub media_time: u64,
    /// Sum of active edits' `segment_duration` (> 0), in `movie_timescale` units.
    pub segment_duration: u64,
}

/// Edit lists collected from the `moov` box of an ISO/MP4 file.
#[derive(Debug, Clone, Default)]
pub(crate) struct Mp4Edits {
    pub movie_timescale: u32,
    pub fragmented: bool,
    pub tracks: Vec<TrackEdit>,
}

impl Mp4Edits {
    /// Computes delay and optional valid length for `track_id` at `sample_rate`.
    /// When `trim_end` is true (non-fragmented AAC), prefers `stts_frames - delay` over the coarser
    /// `elst` movie duration whenever they agree within one `mvhd` tick.
    pub(crate) fn trim_for(
        &self,
        track_id: u32,
        sample_rate: u32,
        trim_end: bool,
        stts_frames: Option<u64>,
    ) -> Option<Mp4Trim> {
        let edit = self.tracks.iter().find(|t| t.track_id == track_id)?;
        if edit.media_timescale == 0 || sample_rate == 0 {
            return None;
        }

        let delay = scale_rounded(edit.media_time, sample_rate, edit.media_timescale);
        if delay > MAX_TRIM_SAMPLES {
            return None;
        }

        let valid_frames = if trim_end && !self.fragmented {
            let stts_valid = stts_frames.map(|total| total.saturating_sub(delay));
            let elst_valid = (edit.segment_duration > 0 && self.movie_timescale > 0)
                .then(|| scale_rounded(edit.segment_duration, sample_rate, self.movie_timescale));
            match (stts_valid, elst_valid) {
                (Some(stts), Some(elst)) => {
                    let tick_frames = u64::from(sample_rate).div_ceil(u64::from(self.movie_timescale));
                    if stts.abs_diff(elst) <= tick_frames { Some(stts) } else { Some(stts.min(elst)) }
                }
                (stts, elst) => stts.or(elst),
            }
        } else {
            None
        };

        if delay == 0 && valid_frames.is_none() {
            return None;
        }

        Some(Mp4Trim { delay, valid_frames, padding: 0 })
    }
}

pub(crate) fn scale_rounded(value: u64, num: u32, den: u32) -> u64 {
    let den = u128::from(den);
    let scaled = (u128::from(value) * u128::from(num) + den / 2) / den;
    u64::try_from(scaled).unwrap_or(u64::MAX)
}

/// Reads `iTunSMPB` gapless metadata from Symphonia's metadata log, if present.
pub(crate) fn parse_itunsmpb(mut metadata: Metadata<'_>) -> Option<Mp4Trim> {
    loop {
        if let Some(rev) = metadata.current() {
            for tag in &rev.media.tags {
                if !is_itunsmpb_key(&tag.raw.key) {
                    continue;
                }
                if let RawValue::String(text) = &tag.raw.value
                    && let Some(trim) = parse_itunsmpb_value(text)
                {
                    return Some(trim);
                }
            }
        }
        if metadata.pop().is_none() {
            break;
        }
    }
    None
}

fn is_itunsmpb_key(key: &str) -> bool {
    let tail = key.rsplit(':').next().unwrap_or(key);
    tail.eq_ignore_ascii_case("iTunSMPB")
}

/// Parses an `iTunSMPB` hex string: `00000000 <delay> <padding> <valid_frames> ...`.
pub(crate) fn parse_itunsmpb_value(text: &str) -> Option<Mp4Trim> {
    let mut parts = text.split_ascii_whitespace();
    let _reserved = parts.next()?;
    let delay = u64::from_str_radix(parts.next()?, 16).ok()?;
    let padding = u64::from_str_radix(parts.next()?, 16).ok()?;
    let valid_frames = u64::from_str_radix(parts.next()?, 16).ok()?;

    if delay > MAX_TRIM_SAMPLES || padding > MAX_TRIM_SAMPLES {
        return None;
    }

    Some(Mp4Trim { delay, valid_frames: (valid_frames > 0).then_some(valid_frames), padding })
}

/// Reads edit lists from an ISO/MP4 file's `moov` box, seeking past `mdat`, then rewinds to 0.
/// `None` for other files, and for an MP4 without a `moov` box: a download that stopped.
pub(crate) fn sniff_mp4_edits(file: &mut impl MediaSource) -> Option<Mp4Edits> {
    let file_len = file.byte_len()?;
    if file_len < 12 {
        return None;
    }

    let mut head = [0u8; 12];
    if file.read_exact(&mut head).is_err() {
        let _ = file.seek(SeekFrom::Start(0));
        return None;
    }
    let _ = file.seek(SeekFrom::Start(0));

    // Standard ISO/MP4 files start with an `ftyp` box.
    if head[4..8] != *b"ftyp" {
        return None;
    }

    let mut budget = MAX_BOXES;
    let edits = scan_top_level(file, file_len, &mut budget);
    let _ = file.seek(SeekFrom::Start(0));
    edits
}

struct BoxHeader {
    kind: [u8; 4],
    payload_start: u64,
    end: u64,
}

fn read_box_header(file: &mut impl MediaSource, pos: u64, parent_end: u64) -> Option<BoxHeader> {
    if pos.checked_add(8)? > parent_end {
        return None;
    }
    file.seek(SeekFrom::Start(pos)).ok()?;
    let mut raw = [0u8; 8];
    file.read_exact(&mut raw).ok()?;

    let size32 = u32::from_be_bytes([raw[0], raw[1], raw[2], raw[3]]);
    let kind = [raw[4], raw[5], raw[6], raw[7]];

    let (size, header_len) = if size32 == 1 {
        if pos.checked_add(16)? > parent_end {
            return None;
        }
        let mut ext = [0u8; 8];
        file.read_exact(&mut ext).ok()?;
        (u64::from_be_bytes(ext), 16u64)
    } else if size32 == 0 {
        (parent_end - pos, 8u64)
    } else {
        (u64::from(size32), 8u64)
    };

    if size < header_len {
        return None;
    }
    let end = pos.checked_add(size)?;
    if end > parent_end {
        return None;
    }

    Some(BoxHeader { kind, payload_start: pos + header_len, end })
}

fn scan_top_level(file: &mut impl MediaSource, file_len: u64, budget: &mut usize) -> Option<Mp4Edits> {
    let mut pos = 0u64;
    let mut saw_moof = false;
    let mut edits: Option<Mp4Edits> = None;
    while pos < file_len && *budget > 0 {
        *budget -= 1;
        // Bytes that make no box, like an old tag at the end of the file, change nothing in what we found before.
        let Some(hdr) = read_box_header(file, pos, file_len) else {
            break;
        };
        if hdr.kind == *b"moof" {
            saw_moof = true;
            if let Some(ref mut e) = edits {
                e.fragmented = true;
                return edits;
            }
        } else if hdr.kind == *b"moov" {
            edits = parse_moov(file, hdr.payload_start, hdr.end, budget);
            if let Some(ref mut e) = edits {
                e.fragmented |= saw_moof;
                if e.fragmented {
                    return edits;
                }
            }
        }
        if hdr.end <= pos {
            break;
        }
        pos = hdr.end;
    }
    edits
}

fn parse_moov(file: &mut impl MediaSource, start: u64, end: u64, budget: &mut usize) -> Option<Mp4Edits> {
    let mut edits = Mp4Edits::default();
    let mut pos = start;

    while pos < end && *budget > 0 {
        *budget -= 1;
        let Some(hdr) = read_box_header(file, pos, end) else {
            break;
        };
        match &hdr.kind {
            b"mvhd" => {
                if let Some(ts) = parse_mvhd_timescale(file, hdr.payload_start, hdr.end) {
                    edits.movie_timescale = ts;
                }
            }
            b"mvex" => edits.fragmented = true,
            b"trak" => {
                if let Some(track_edit) = parse_trak(file, hdr.payload_start, hdr.end, budget) {
                    edits.tracks.push(track_edit);
                }
            }
            _ => {}
        }
        if hdr.end <= pos {
            break;
        }
        pos = hdr.end;
    }

    Some(edits)
}

fn parse_mvhd_timescale(file: &mut impl MediaSource, start: u64, end: u64) -> Option<u32> {
    let len = end.checked_sub(start)?;
    if len < 16 {
        return None;
    }
    file.seek(SeekFrom::Start(start)).ok()?;
    let mut header = [0u8; 4];
    file.read_exact(&mut header).ok()?;
    let version = header[0];

    let skip = match version {
        0 => 8u64,
        1 => 16u64,
        _ => return None,
    };
    if len < 4 + skip + 4 {
        return None;
    }
    file.seek(SeekFrom::Start(start + 4 + skip)).ok()?;
    let mut ts = [0u8; 4];
    file.read_exact(&mut ts).ok()?;
    Some(u32::from_be_bytes(ts))
}

fn parse_trak(file: &mut impl MediaSource, start: u64, end: u64, budget: &mut usize) -> Option<TrackEdit> {
    let mut track_id = None;
    let mut media_timescale = None;
    let mut elst = None;

    let mut pos = start;
    while pos < end && *budget > 0 {
        *budget -= 1;
        let hdr = read_box_header(file, pos, end)?;
        match &hdr.kind {
            b"tkhd" => track_id = parse_tkhd_id(file, hdr.payload_start, hdr.end),
            b"edts" => elst = parse_edts(file, hdr.payload_start, hdr.end, budget),
            b"mdia" => media_timescale = parse_mdia_timescale(file, hdr.payload_start, hdr.end, budget),
            _ => {}
        }
        if hdr.end <= pos {
            break;
        }
        pos = hdr.end;
    }

    let (media_time, segment_duration) = elst?;
    Some(TrackEdit { track_id: track_id?, media_timescale: media_timescale?, media_time, segment_duration })
}

fn parse_tkhd_id(file: &mut impl MediaSource, start: u64, end: u64) -> Option<u32> {
    let len = end.checked_sub(start)?;
    if len < 16 {
        return None;
    }
    file.seek(SeekFrom::Start(start)).ok()?;
    let mut header = [0u8; 4];
    file.read_exact(&mut header).ok()?;
    let skip = match header[0] {
        0 => 8u64,
        1 => 16u64,
        _ => return None,
    };
    if len < 4 + skip + 4 {
        return None;
    }
    file.seek(SeekFrom::Start(start + 4 + skip)).ok()?;
    let mut id = [0u8; 4];
    file.read_exact(&mut id).ok()?;
    Some(u32::from_be_bytes(id))
}

fn parse_mdia_timescale(file: &mut impl MediaSource, start: u64, end: u64, budget: &mut usize) -> Option<u32> {
    let mut pos = start;
    while pos < end && *budget > 0 {
        *budget -= 1;
        let hdr = read_box_header(file, pos, end)?;
        if hdr.kind == *b"mdhd" {
            return parse_mvhd_timescale(file, hdr.payload_start, hdr.end);
        }
        if hdr.end <= pos {
            break;
        }
        pos = hdr.end;
    }
    None
}

fn parse_edts(file: &mut impl MediaSource, start: u64, end: u64, budget: &mut usize) -> Option<(u64, u64)> {
    let mut pos = start;
    while pos < end && *budget > 0 {
        *budget -= 1;
        let hdr = read_box_header(file, pos, end)?;
        if hdr.kind == *b"elst" {
            return parse_elst(file, hdr.payload_start, hdr.end);
        }
        if hdr.end <= pos {
            break;
        }
        pos = hdr.end;
    }
    None
}

fn parse_elst(file: &mut impl MediaSource, start: u64, end: u64) -> Option<(u64, u64)> {
    let len = end.checked_sub(start)?;
    if len < 8 {
        return None;
    }
    file.seek(SeekFrom::Start(start)).ok()?;
    let mut hdr = [0u8; 8];
    file.read_exact(&mut hdr).ok()?;
    let version = hdr[0];
    let entry_count = u32::from_be_bytes([hdr[4], hdr[5], hdr[6], hdr[7]]).min(MAX_ELST_ENTRIES);

    let entry_size = match version {
        0 => 12u64,
        1 => 20u64,
        _ => return None,
    };

    let mut active_edit = None;
    let mut active_count = 0u32;
    let mut remaining = len - 8;

    for _ in 0..entry_count {
        if remaining < entry_size {
            break;
        }
        remaining -= entry_size;

        let (seg_dur, media_time, rate_int, rate_frac) = if version == 0 {
            let mut buf = [0u8; 12];
            file.read_exact(&mut buf).ok()?;
            let sd = u64::from(u32::from_be_bytes([buf[0], buf[1], buf[2], buf[3]]));
            let mt = i64::from(i32::from_be_bytes([buf[4], buf[5], buf[6], buf[7]]));
            let r_int = i16::from_be_bytes([buf[8], buf[9]]);
            let r_frac = i16::from_be_bytes([buf[10], buf[11]]);
            (sd, mt, r_int, r_frac)
        } else {
            let mut buf = [0u8; 20];
            file.read_exact(&mut buf).ok()?;
            let sd = u64::from_be_bytes([buf[0], buf[1], buf[2], buf[3], buf[4], buf[5], buf[6], buf[7]]);
            let mt = i64::from_be_bytes([buf[8], buf[9], buf[10], buf[11], buf[12], buf[13], buf[14], buf[15]]);
            let r_int = i16::from_be_bytes([buf[16], buf[17]]);
            let r_frac = i16::from_be_bytes([buf[18], buf[19]]);
            (sd, mt, r_int, r_frac)
        };

        if rate_int != 1 || rate_frac != 0 {
            continue;
        }

        // Ignore empty edits (media_time == -1). If there is more than one active cut, ignore the
        // edit list and play the full audio stream instead of cutting off the end.
        if media_time >= 0 {
            active_count += 1;
            if active_count > 1 {
                return None;
            }
            active_edit = Some((media_time as u64, seg_dur));
        }
    }

    active_edit
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_itunsmpb_hex_fields() {
        let trim = parse_itunsmpb_value(" 00000000 00000840 000001C0 0000000000046500 00000000 00000000").unwrap();
        assert_eq!(trim.delay, 2112);
        assert_eq!(trim.padding, 448);
        assert_eq!(trim.valid_frames, Some(288_000));
    }

    #[test]
    fn rejects_wild_itunsmpb_values() {
        assert!(parse_itunsmpb_value("00000000 00FFFFFF 00000000 00001000").is_none());
        assert!(parse_itunsmpb_value("not hex").is_none());
    }
}
