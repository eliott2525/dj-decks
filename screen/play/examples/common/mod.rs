//! Songs of the test material as the deck would show them.
#![allow(dead_code)]
use deck_catalogue::{Cover, Key, Song, Square};
use deck_core::{Beats, State, Status};
use deck_look::{Bars, Deck, OnDeck, Scene};
use std::{
    fs::File,
    io::{BufReader, BufWriter},
    path::{Path, PathBuf},
    sync::Arc,
};

pub type Any<T> = Result<T, Box<dyn std::error::Error>>;

/// The folder with `songs.tsv`, `music/` and `covers/`, as `screen/test/music.js` writes it.
pub struct Music(pub PathBuf);

impl Music {
    /// One of the songs that exist as a file, whole, with its beats.
    pub fn load(&self, id: usize) -> Any<OnDeck> {
        let table = std::fs::read_to_string(self.0.join("songs.tsv"))?;
        let start = format!("{id}\t");
        let line: Vec<&str> =
            table.lines().find(|l| l.starts_with(&start)).ok_or("no such song")?.split('\t').collect();
        let number = |i: usize| line[i].parse::<f64>();
        let (track, _) = deck_decode::open(&self.0.join(line[11]))
            .or_else(|_| deck_decode::open(&self.0.join("music").join(line[11])))
            .map_err(|problem| format!("{problem:?}"))?
            .wait();
        let (rate, frames) = (track.rate(), track.decoded());
        let song = Song {
            title: line[1].into(),
            artist: line[2].into(),
            album: line[3].into(),
            genre: line[4].into(),
            seconds: number(7)?,
            bpm: Some(number(5)?),
            key: Key::parse(line[6]),
            added: line[9].parse().ok(),
        };
        let beats = Beats::steady(number(5)?, number(8)?, rate, frames);
        Ok(OnDeck {
            load: id as u64 + 1,
            id: Some(id as u32),
            song,
            cover: self.cover(id).ok(),
            rate,
            frames,
            read: frames,
            bars: Some(Bars { beats: Arc::new(beats), first: Some(0) }),
            wave: Some(Arc::new(decks_wave::draw(&track))),
        })
    }

    fn cover(&self, id: usize) -> Any<Cover> {
        let mut reader =
            png::Decoder::new(BufReader::new(File::open(self.0.join(format!("covers/{id}.png")))?)).read_info()?;
        let mut bytes = vec![0; reader.output_buffer_size().ok_or("too big")?];
        let info = reader.next_frame(&mut bytes)?;
        let one = info.color_type.samples();
        let rgba: Arc<[u8]> =
            bytes.chunks(one).take((info.width * info.height) as usize).flat_map(|p| [p[0], p[1], p[2], 255]).collect();
        let square = Square { side: info.width as u16, rgba };
        Ok(Cover { big: square.clone(), small: square })
    }
}

/// This track on a paused deck, standing on a beat.
pub fn on_beat(on: &OnDeck, beat: f64) -> Scene {
    let place = on.bars.as_ref().and_then(|b| b.beats.place(beat, None)).unwrap_or(0.0);
    Scene {
        now: 1_000_000_000,
        today: 20_811,
        player: 1,
        deck: Deck {
            status: Status {
                state: State::Paused,
                position: place,
                quantize: true,
                key_lock: true,
                ..Status::default()
            },
            state: State::Paused,
            place,
            on: Some(Arc::new(on.clone())),
            jump: 4.0,
            ..Deck::default()
        },
        ..Scene::default()
    }
}

pub fn write(path: &Path, (wide, high): (usize, usize), rgba: &[u8]) -> Any<()> {
    let mut encoder = png::Encoder::new(BufWriter::new(File::create(path)?), wide as u32, high as u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    Ok(encoder.write_header()?.write_image_data(rgba)?)
}
