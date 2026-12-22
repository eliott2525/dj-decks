use deck_core::Frame;
use symphonia::core::audio::{Audio, ChannelLabel, Channels, GenericAudioBufferRef, Position};

/// Picks the left and right plane indices from a decoded audio buffer.
/// Mono maps both sides to plane 0. Multichannel keeps front left and front right when labelled.
pub(crate) fn stereo_planes(channels: &Channels, num_planes: usize) -> Option<(usize, usize)> {
    if num_planes == 0 {
        return None;
    }
    if num_planes == 1 {
        return Some((0, 0));
    }

    match channels {
        Channels::Positioned(positions)
            if positions.contains(Position::FRONT_LEFT) && positions.contains(Position::FRONT_RIGHT) =>
        {
            let left = positioned_index(*positions, Position::FRONT_LEFT);
            let right = positioned_index(*positions, Position::FRONT_RIGHT);
            if left < num_planes && right < num_planes { Some((left, right)) } else { Some((0, 1)) }
        }
        Channels::Custom(labels) => {
            let left = labels.iter().position(|label| *label == ChannelLabel::Positioned(Position::FRONT_LEFT));
            let right = labels.iter().position(|label| *label == ChannelLabel::Positioned(Position::FRONT_RIGHT));
            match (left, right) {
                (Some(l), Some(r)) if l < num_planes && r < num_planes => Some((l, r)),
                _ => Some((0, 1)),
            }
        }
        _ => Some((0, 1)),
    }
}

/// Canonical plane index for a single position bit within `positions`.
fn positioned_index(positions: Position, target: Position) -> usize {
    let trailing = positions.bits() & (target.bits() - 1);
    trailing.count_ones() as usize
}

/// Converts a decoded Symphonia buffer into stereo `Frame`s and appends them to `out`.
/// Integer samples are scaled by exact powers of two (2^15 for 16-bit, 2^23 for 24-bit, 2^31 for 32-bit).
/// Floating-point samples are kept without clipping so MP3 peaks above 1.0 survive.
pub(crate) fn append_stereo(buf: &GenericAudioBufferRef<'_>, out: &mut Vec<Frame>) -> bool {
    let Some((left_idx, right_idx)) = stereo_planes(buf.spec().channels(), buf.num_planes()) else {
        return false;
    };

    let frames = buf.frames();
    out.reserve(frames);

    match *buf {
        GenericAudioBufferRef::U8(b) => {
            copy_planes(b, left_idx, right_idx, out, |s| (f32::from(s) - 128.0) * (1.0 / 128.0))
        }
        GenericAudioBufferRef::S8(b) => copy_planes(b, left_idx, right_idx, out, |s| f32::from(s) * (1.0 / 128.0)),
        GenericAudioBufferRef::U16(b) => {
            copy_planes(b, left_idx, right_idx, out, |s| (f32::from(s) - 32_768.0) * (1.0 / 32_768.0))
        }
        GenericAudioBufferRef::S16(b) => copy_planes(b, left_idx, right_idx, out, |s| f32::from(s) * (1.0 / 32_768.0)),
        GenericAudioBufferRef::U24(b) => {
            copy_planes(b, left_idx, right_idx, out, |s| (s.0 as f32 - 8_388_608.0) * (1.0 / 8_388_608.0))
        }
        GenericAudioBufferRef::S24(b) => copy_planes(b, left_idx, right_idx, out, |s| s.0 as f32 * (1.0 / 8_388_608.0)),
        GenericAudioBufferRef::U32(b) => copy_planes(b, left_idx, right_idx, out, |s| {
            ((f64::from(s) - 2_147_483_648.0) * (1.0 / 2_147_483_648.0)) as f32
        }),
        GenericAudioBufferRef::S32(b) => {
            copy_planes(b, left_idx, right_idx, out, |s| s as f32 * (1.0 / 2_147_483_648.0))
        }
        GenericAudioBufferRef::F32(b) => copy_planes(b, left_idx, right_idx, out, |s| s),
        GenericAudioBufferRef::F64(b) => copy_planes(b, left_idx, right_idx, out, |s| s as f32),
    }

    true
}

fn copy_planes<S: symphonia::core::audio::sample::Sample, A: Audio<S>>(
    buf: &A,
    left_idx: usize,
    right_idx: usize,
    out: &mut Vec<Frame>,
    to_f32: impl Fn(S) -> f32,
) {
    let Some(left) = buf.plane(left_idx) else {
        return;
    };
    let Some(right) = buf.plane(right_idx) else {
        return;
    };
    for (&l, &r) in left.iter().zip(right.iter()) {
        out.push([to_f32(l), to_f32(r)]);
    }
}
