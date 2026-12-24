//! The cover of a song for the page, read from its file each time that the page asks. One thread does this, one cover after
//! the other: a large one needs time and up to 200 MB, and a disk can be slow.
use base64::prelude::*;
use serde_json::Value;
use std::ops::RangeInclusive;
use std::path::PathBuf;

const SIDES: RangeInclusive<u64> = 16..=1024;

/// The address of a PNG, ready for the `src` of a picture. Null when none of the files has a cover that can be shown.
pub fn read(files: &[PathBuf], side: &Value) -> Result<Value, String> {
    let side = side.as_u64().filter(|side| SIDES.contains(side)).ok_or("Ask for a cover of 16 to 1024 pixels.")?;
    let square = files.iter().find_map(|file| decks_cover::read(file, &[side as usize])?.pop());
    let Some(square) = square else { return Ok(Value::Null) };

    let mut bytes = Vec::new();
    let mut png = png::Encoder::new(&mut bytes, square.side as u32, square.side as u32);
    png.set_color(png::ColorType::Rgba);
    png.set_compression(png::Compression::Fast);
    let written = png.write_header().and_then(|mut png| png.write_image_data(&square.rgba));
    written.map_err(|why| format!("The cover can't be shown: {why}."))?;
    Ok(format!("data:image/png;base64,{}", BASE64_STANDARD.encode(bytes)).into())
}
