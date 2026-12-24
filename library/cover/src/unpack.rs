//! Unpacks a JPEG or a PNG, and only when it says beforehand that it is small enough.

use crate::shrink::Shrink;
use crate::{MOST_BYTES, MOST_PIXELS, Square};
use png::{BitDepth, ColorType, Transformations};
use std::io::Cursor;
use zune_jpeg::JpegDecoder;
use zune_jpeg::zune_core::colorspace::ColorSpace;
use zune_jpeg::zune_core::options::DecoderOptions;

/// Memory for unpacking one picture. With what comes from the file, it stays below 200 MB.
const MOST_MEMORY: usize = 180 << 20;
/// A JPEG can be sent in many rough versions, one after the other. Real ones have about ten. Each one costs time, and a
/// file of 16 MB has room for a million.
const MOST_SCANS: usize = 40;

pub fn squares(picture: &[u8], sides: &[usize]) -> Option<Vec<Square>> {
    if picture.len() > MOST_BYTES {
        return None;
    }
    let largest = sides.iter().copied().max()?;
    let first = match picture {
        [0xff, 0xd8, 0xff, ..] => jpeg(picture, largest)?,
        [0x89, b'P', b'N', b'G', ..] => png(picture, largest)?,
        _ => return None,
    };
    let smaller = |most: usize| {
        if most >= first.side {
            return first.clone();
        }
        let mut shrink = Shrink::new(first.side, first.side, most);
        first.rgba.chunks_exact(4 * first.side).for_each(|row| shrink.row::<4>(row));
        shrink.end()
    };
    Some(sides.iter().map(|side| smaller(*side)).collect())
}

fn fits(wide: usize, high: usize) -> bool {
    (1..=MOST_PIXELS).contains(&wide) && (1..=MOST_PIXELS).contains(&high)
}

fn jpeg(picture: &[u8], most: usize) -> Option<Square> {
    let options = DecoderOptions::new_safe()
        .set_max_width(MOST_PIXELS)
        .set_max_height(MOST_PIXELS)
        .jpeg_set_max_scans(MOST_SCANS)
        .jpeg_set_out_colorspace(ColorSpace::RGB);
    let mut decoder = JpegDecoder::new_with_options(Cursor::new(picture), options);
    decoder.decode_headers().ok()?;
    let about = decoder.info()?;
    let (wide, high) = (usize::from(about.width), usize::from(about.height));
    if !fits(wide, high) || memory(picture, wide, high)? > MOST_MEMORY {
        return None;
    }
    let pixels = decoder.decode().ok()?;
    let mut shrink = Shrink::new(wide, high, most);
    if pixels.len() != 3 * wide * high {
        return None;
    }
    pixels.chunks_exact(3 * wide).for_each(|row| shrink.row::<3>(row));
    Some(shrink.end())
}

/// How many bytes a JPEG needs while it is unpacked: 3 for each pixel, and 2 more for each number of a colour when the
/// picture comes in rough versions first. `None` when it doesn't say.
fn memory(picture: &[u8], wide: usize, high: usize) -> Option<usize> {
    let mut rest = picture.get(2..)?;
    loop {
        // Signs that fill, then the name of the piece and its length.
        let start = rest.iter().position(|byte| *byte == 0xff)?;
        rest = rest.get(start..)?;
        let name = rest.iter().position(|byte| *byte != 0xff)?;
        rest = rest.get(name..)?;
        let [kind, a, b, inside @ ..] = rest else { return None };
        let length = usize::from(u16::from_be_bytes([*a, *b]));
        match kind {
            0xc0..=0xc3 | 0xc5..=0xc7 | 0xc9..=0xcb | 0xcd..=0xcf => {
                let colours = inside.get(6..6 + 3 * usize::from(*inside.get(5)?))?.as_chunks::<3>().0;
                let size = |both: u8| (usize::from(both >> 4).max(1), usize::from(both & 15).max(1));
                let widest = colours.iter().map(|c| size(c[1]).0).max()?;
                let highest = colours.iter().map(|c| size(c[1]).1).max()?;
                // It works in blocks, so there is a little more at the edges.
                let all = (wide + 64) * (high + 64);
                let numbers: usize =
                    colours.iter().map(|c| size(c[1])).map(|(x, y)| all * x * y / (widest * highest)).sum();
                let rough = matches!(kind, 0xc2 | 0xc6 | 0xca | 0xce);
                return Some(3 * all + if rough { 2 * numbers } else { 0 });
            }
            0x01 | 0xd0..=0xd9 => rest = rest.get(1..)?,
            _ => rest = rest.get(1 + length..)?,
        }
    }
}

fn png(picture: &[u8], most: usize) -> Option<Square> {
    let mut decoder = png::Decoder::new_with_limits(Cursor::new(picture), png::Limits { bytes: MOST_MEMORY });
    // These can unpack to gigabytes, and nobody looks at them.
    decoder.set_ignore_text_chunk(true);
    decoder.set_ignore_iccp_chunk(true);
    decoder.set_transformations(Transformations::EXPAND | Transformations::STRIP_16);
    let about = decoder.read_header_info().ok()?;
    let (wide, high, in_turns) = (about.width as usize, about.height as usize, about.interlaced);
    if !fits(wide, high) {
        return None;
    }
    let mut reader = decoder.read_info().ok()?;
    let (colour, BitDepth::Eight) = reader.output_color_type() else { return None };
    let mut shrink = Shrink::new(wide, high, most);
    let mut add = |row: &[u8]| {
        match colour {
            ColorType::Grayscale => shrink.row::<1>(row),
            ColorType::GrayscaleAlpha => shrink.row::<2>(row),
            ColorType::Rgb => shrink.row::<3>(row),
            ColorType::Rgba => shrink.row::<4>(row),
            ColorType::Indexed => return None,
        }
        Some(())
    };
    if in_turns {
        // The rows don't come in order, so all of it has to be there first.
        let size = reader.output_buffer_size().filter(|size| *size <= MOST_MEMORY)?;
        let mut all = vec![0; size];
        let frame = reader.next_frame(&mut all).ok()?;
        all.chunks_exact(frame.line_size.max(1)).take(high).try_for_each(&mut add)?;
    } else {
        for _ in 0..high {
            add(reader.next_row().ok()??.data())?;
        }
    }
    Some(shrink.end())
}
