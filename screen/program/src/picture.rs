//! Writes a picture as a PNG.
use std::{fs::File, io::BufWriter, path::Path};

/// `rgba` has 4 bytes for each pixel, as [`deck_paint::Paint::pixels`] gives them. Nothing on it can be looked through.
pub fn write(path: &Path, (wide, high): (usize, usize), rgba: &[u8]) -> Result<(), String> {
    let said = |err: String| format!("can't write '{}': {err}", path.display());
    let rgb: Vec<u8> = rgba.as_chunks::<4>().0.iter().flat_map(|&[r, g, b, _]| [r, g, b]).collect();
    let file = File::create(path).map_err(|err| said(err.to_string()))?;
    let mut encoder = png::Encoder::new(BufWriter::new(file), wide as u32, high as u32);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_source_srgb(png::SrgbRenderingIntent::Perceptual);
    encoder.set_compression(png::Compression::Fast);
    let mut writer = encoder.write_header().map_err(|err| said(err.to_string()))?;
    writer.write_image_data(&rgb).and_then(|()| writer.finish()).map_err(|err| said(err.to_string()))
}
