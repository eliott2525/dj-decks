//! Makes a picture of each state of the lists, from the calculated songs:
//!
//!     cargo run -p deck-browse --example list_pictures -- MUSIC OUT [NAME]
//!
//! MUSIC holds `songs.tsv` and `covers/`, made by `bun screen/test/music.js`. NAME makes only the pictures whose name
//! begins with it.
use deck_browse::Browse;
use deck_catalogue::*;
use deck_controls::Button;
use deck_core::State;
use deck_look::{Finger, Input, OnDeck, Scene, Wish};
use deck_paint::{HIGH, MoreFonts, Paint, WIDE, fonts_of_the_computer};
use decks_wave::{Column, PER_SECOND, Wave};
use std::{collections::HashMap, fs, io::BufWriter, path::PathBuf, sync::Arc};

const MS: u64 = 1_000_000;

fn read_songs(music: &std::path::Path) -> (Vec<Song>, Vec<Playlist>) {
    let text = fs::read_to_string(music.join("songs.tsv")).expect("songs.tsv");
    let names = ["New this week", "Warm-up", "Rollers", "Peak time", "Closing", "Dubs and tools", "Vinyl rips"];
    let mut playlists: Vec<Playlist> =
        names.iter().map(|name| Playlist { name: (*name).into(), songs: Vec::new() }).collect();
    let songs = text.lines().filter(|line| line.starts_with(|c: char| c.is_ascii_digit())).enumerate();
    let songs = songs
        .map(|(id, line)| {
            let part: Vec<&str> = line.split('\t').collect();
            for list in part[10].split(';').filter(|name| !name.is_empty()) {
                let list = playlists.iter_mut().find(|p| p.name == list).expect("a playlist");
                list.songs.push(id as SongId);
            }
            Song {
                title: part[1].into(),
                artist: part[2].into(),
                album: part[3].into(),
                genre: part[4].into(),
                seconds: part[7].parse().unwrap_or(0.0),
                bpm: part[5].parse().ok(),
                key: Key::parse(part[6]),
                added: part[9].parse().ok(),
            }
        })
        .collect();
    (songs, playlists)
}

/// A square of `side`, from a PNG of any bigger size.
fn square(rgba: &[u8], from: usize, side: u16) -> Square {
    let mut out = Vec::with_capacity(usize::from(side) * usize::from(side) * 4);
    let edge = |i: usize| i * from / usize::from(side);
    for y in 0..usize::from(side) {
        for x in 0..usize::from(side) {
            let (mut sum, mut many) = ([0_u32; 4], 0);
            for v in edge(y)..edge(y + 1) {
                for u in edge(x)..edge(x + 1) {
                    for (sum, part) in sum.iter_mut().zip(&rgba[(v * from + u) * 4..]) {
                        *sum += u32::from(*part);
                    }
                    many += 1;
                }
            }
            out.extend(sum.map(|x| (x / many) as u8));
        }
    }
    Square { side, rgba: out.into() }
}

fn read_covers(music: &std::path::Path) -> HashMap<SongId, Cover> {
    let mut all = HashMap::new();
    for file in fs::read_dir(music.join("covers")).expect("covers").flatten() {
        let id = file.path().file_stem().and_then(|name| name.to_str()?.parse().ok());
        let Some(id) = id else { continue };
        let mut png = png::Decoder::new(std::io::BufReader::new(fs::File::open(file.path()).expect("a cover")));
        png.set_transformations(png::Transformations::ALPHA | png::Transformations::EXPAND);
        let mut png = png.read_info().expect("a cover");
        let mut rgba = vec![0; png.output_buffer_size().expect("a size")];
        let side = png.next_frame(&mut rgba).expect("a cover").width as usize;
        all.insert(id, Cover { big: square(&rgba, side, 320), small: square(&rgba, side, 48) });
    }
    all
}

/// Some waveform that differs from song to song.
fn columns(id: SongId, many: usize) -> Vec<Column> {
    (0..many)
        .map(|i| {
            let part = i as f64 / many as f64;
            let loud = if (part * 7.0 + f64::from(id % 7)).fract() < 0.75 { 1.0 } else { 0.35 };
            let noise = f64::from((id.wrapping_add(i as u32)).wrapping_mul(2_654_435_761) >> 24) / 255.0;
            let of = |most: f64| (most * loud * (0.85 + 0.15 * noise)) as u8;
            Column { peak: of(250.0), low: of(200.0), mid: of(110.0), high: of(70.0) }
        })
        .collect()
}

struct Stand {
    browse: Browse,
    paint: Paint,
    scene: Scene,
    covers: HashMap<SongId, Cover>,
    out: PathBuf,
    only: String,
}

impl Stand {
    fn new(covers: &HashMap<SongId, Cover>, out: &std::path::Path, only: &str) -> Stand {
        let scene = Scene { now: 10_000 * MS, today: 20_811, player: 1, ..Scene::default() };
        let mut scene = scene;
        scene.deck.status.key_lock = true;
        scene.deck.status.quantize = true;
        Stand {
            browse: Browse::new(),
            paint: Paint::new(WIDE, HIGH, 1.0),
            scene,
            covers: covers.clone(),
            out: out.into(),
            only: only.into(),
        }
    }

    fn fonts(&mut self, more: MoreFonts) {
        self.paint.add_fonts(more);
    }

    fn ready(&mut self, songs: Vec<Song>, playlists: Vec<Playlist>) {
        let source = Source::Ready { name: "TEST".into(), kind: SourceKind::Prepared };
        self.browse.tell(News::Source(source));
        self.browse.tell(News::Songs(Arc::new(Catalogue::new(songs, playlists))));
    }

    /// Puts a song on the deck, paused on this beat.
    fn deck(&mut self, id: SongId, song: &Song, first: f64, beat: f64) {
        let rate = 44_100;
        let frames = (song.seconds * f64::from(rate)) as u64;
        let wave = Wave { rate, frames, columns: columns(id, (song.seconds * f64::from(PER_SECOND)) as usize) };
        self.scene.deck.on = Some(Arc::new(OnDeck {
            load: 1,
            id: Some(id),
            song: song.clone(),
            cover: self.covers.get(&id).cloned(),
            rate,
            frames,
            read: frames,
            bars: None,
            wave: Some(Arc::new(wave)),
        }));
        self.scene.deck.place = (first + beat * 60.0 / song.bpm.unwrap_or(120.0)) * f64::from(rate);
        self.scene.deck.state = State::Paused;
    }

    /// Lets time pass, with pictures and answers.
    fn wait(&mut self, ms: u64) {
        let end = self.scene.now + ms * MS;
        while self.scene.now < end {
            self.scene.now = (self.scene.now + 16 * MS).min(end);
            let mut wishes = Vec::new();
            self.browse.tick(&self.scene, &mut wishes);
            self.paint.begin();
            self.browse.draw(&self.scene, &mut self.paint, &mut wishes);
            for wish in wishes {
                match wish {
                    Wish::Cover(song) => {
                        self.browse.tell(News::Cover { song, cover: self.covers.get(&song).cloned() });
                    }
                    Wish::Small(song) => {
                        self.browse.tell(News::Small { song, columns: Some(columns(song, 64).into()) });
                    }
                    _ => {}
                }
            }
        }
    }

    fn input(&mut self, input: Input) {
        self.browse.input(&self.scene, input, &mut Vec::new());
        self.wait(16);
    }

    fn turn(&mut self, steps: i32) {
        for _ in 0..steps.abs() {
            self.input(Input::Turn { steps: steps.signum(), rate: 0.0 });
        }
    }

    fn push(&mut self) {
        self.input(Input::Button(Button::Knob, true));
        self.wait(60);
        self.input(Input::Button(Button::Knob, false));
    }

    /// A touch on these words, or on the key of a list with this name.
    fn touch(&mut self, words: &str) {
        let kinds = ["Track", "Artist", "BPM", "Key", "Playlist", "Matching", "History", "Added"];
        let said = self.paint.said().iter().find(|said| said.text == words);
        let (x, y) = match kinds.iter().position(|kind| *kind == words) {
            Some(i) => (45.0, 123.0 + 67.0 * i as f32),
            None if words == "Sort" => (740.0, 114.0),
            None => said.unwrap_or_else(|| panic!("nothing says {words}")).at.middle(),
        };
        self.input(Input::Touch(Finger::Down, x, y));
        self.wait(60);
        self.input(Input::Touch(Finger::Up, x, y));
    }

    fn open(&mut self, search: bool) {
        self.browse.leave();
        self.browse.open(&self.scene, search);
        self.wait(400);
    }

    fn picture(&mut self, name: &str) {
        self.wait(32);
        if !name.starts_with(&self.only) {
            return;
        }
        self.paint.finish();
        let (w, h) = self.paint.size();
        let file = fs::File::create(self.out.join(format!("{name}.png"))).expect("a file");
        let mut png = png::Encoder::new(BufWriter::new(file), w as u32, h as u32);
        png.set_color(png::ColorType::Rgba);
        let mut png = png.write_header().expect("a picture");
        png.write_image_data(self.paint.pixels()).expect("a picture");
        println!("{name}");
    }
}

fn main() {
    let mut words = std::env::args().skip(1);
    let music = PathBuf::from(words.next().expect("where the music is"));
    let out = PathBuf::from(words.next().expect("where the pictures go"));
    let only = words.next().unwrap_or_default();
    fs::create_dir_all(&out).expect("a folder");
    let (songs, playlists) = read_songs(&music);
    let covers = read_covers(&music);
    let stand = || Stand::new(&covers, &out, &only);
    as_the_prototype(stand(), &songs, &playlists);
    something_missing(&stand, &songs, &playlists);
    strange_names(stand(), &songs);
}

/// The states of the reference pictures, made in the same way.
fn as_the_prototype(mut s: Stand, songs: &[Song], playlists: &[Playlist]) {
    s.ready(songs.to_vec(), playlists.to_vec());
    s.deck(17, &songs[17], 0.0519, 126.0);
    s.open(false);
    s.picture("browse");
    s.turn(4);
    s.picture("browse-moved");
    s.touch("Preview");
    s.picture("browse-preview");
    s.touch("Info");
    s.picture("browse-preview-wide");
    s.touch("Preview");
    s.picture("browse-wide");
    s.touch("Amber Fever");
    s.picture("here");
    s.touch("Info");
    for kind in ["Artist", "BPM", "Key", "Playlist", "Matching", "History", "Added"] {
        s.touch(kind);
        s.picture(&format!("list-{}", kind.to_lowercase()));
    }
    s.touch("Playlist");
    s.turn(1);
    s.wait(400);
    s.push();
    s.picture("list-playlist-open");
    s.touch("Sort");
    s.picture("sorted");
    s.touch("Sort");
    s.picture("sorted-down");
    s.open(true);
    s.picture("search-empty");
    for letter in ["L", "A", "T", "E"] {
        s.touch(letter);
    }
    s.picture("search");
    s.open(false);
    s.touch("Track");
    s.input(Input::Turn { steps: 3, rate: 60.0 });
    s.picture("letter");
    s.wait(1000);
    s.scene.deck.state = State::Playing;
    s.push();
    s.picture("too-short");
    s.wait(1500);
    s.input(Input::Button(Button::Knob, true));
    s.wait(200);
    s.picture("held");
    s.wait(200);
    s.picture("question-far");
    s.input(Input::Button(Button::Knob, false));
    s.open(false);
    s.touch("Artist");
    s.touch("Track");
    s.input(Input::Turn { steps: -5000, rate: 0.0 });
    s.turn(5);
    s.wait(400);
    s.input(Input::Button(Button::Knob, true));
    s.wait(400);
    s.input(Input::Button(Button::Knob, false));
    s.picture("question");
}

/// Rules N1 to N8.
fn something_missing(stand: &dyn Fn() -> Stand, songs: &[Song], playlists: &[Playlist]) {
    let name = || "TEST".to_string();
    let kind = SourceKind::Prepared;
    let mut s = stand();
    s.open(false);
    s.picture("no-stick");
    s.scene.can_open = true;
    s.picture("no-stick-window");
    s.open(true);
    s.picture("no-stick-search");
    s.open(false);
    s.browse.tell(News::Source(Source::Reading { name: name(), kind, songs: 0 }));
    s.picture("reading-0");
    s.browse.tell(News::Source(Source::Reading { name: name(), kind, songs: 1234 }));
    s.picture("reading-counting");
    s.browse.tell(News::Songs(Arc::new(Catalogue::new(songs[..1234].to_vec(), Vec::new()))));
    s.picture("reading-some");
    s.browse.tell(News::Songs(Arc::new(Catalogue::new(songs.to_vec(), playlists.to_vec()))));
    s.browse.tell(News::Source(Source::Ready { name: name(), kind }));
    s.turn(3);
    s.browse.tell(News::Source(Source::Gone { name: name(), kind }));
    s.picture("gone");
    s.touch("Preview");
    s.picture("gone-preview");
    let kind = SourceKind::Player(1);
    s.browse.tell(News::Source(Source::Ready { name: name(), kind }));
    s.browse.tell(News::Songs(Arc::new(Catalogue::new(songs.to_vec(), playlists.to_vec()))));
    s.browse.tell(News::Source(Source::Silent { name: name(), kind }));
    s.picture("silent");

    for (picture, source) in [
        ("unreadable", Source::Unreadable { name: name(), kind, why: "Its file system is unknown".into() }),
        ("empty-stick", Source::Ready { name: name(), kind }),
        ("empty-folder", Source::Ready { name: name(), kind: SourceKind::Folder }),
    ] {
        let mut s = stand();
        s.browse.tell(News::Source(source));
        s.open(false);
        s.picture(picture);
    }
    let mut s = stand();
    s.ready(songs[..3].to_vec(), Vec::new());
    s.open(false);
    s.picture("three-songs");
    for kind in ["Playlist", "Matching", "History"] {
        s.touch(kind);
        s.picture(&format!("nothing-{}", kind.to_lowercase()));
    }
}

/// Rules N7 to N10.
fn strange_names(mut s: Stand, songs: &[Song]) {
    let song = |title: &str, artist: &str| Song {
        title: title.into(),
        artist: artist.into(),
        seconds: 200.0,
        bpm: Some(128.0),
        key: Key::parse("8A"),
        ..Song::default()
    };
    let long = "A name that goes on and on, with a remix of a remix of an edit (Somebody’s Extended Late Night Mix) ";
    let strange = vec![
        song("Áéîõü ß Ærø", "Ñandú"),
        song("さくらの夜 (東京 Mix)", "山田太郎"),
        song("ليلة في المدينة", "فرقة النور"),
        song("🔥 Fire 🎹 Keys 🕺", "👩‍🎤"),
        song(&long.repeat(5), &long.repeat(4)),
        Song { title: "no tags at all.mp3".into(), ..Song::default() },
        song("No artist here", ""),
        song("Привет, Москва", "Группа"),
        Song { bpm: None, ..song("No BPM", "Someone") },
        Song { key: None, seconds: 0.0, ..song("No key and no length", "Someone") },
        song("A line\nbreak and a\ttab", "Some\u{0}one"),
    ];
    s.fonts(fonts_of_the_computer());
    s.ready(strange, vec![Playlist { name: long.into(), songs: vec![4, 5] }]);
    s.deck(17, &songs[17], 0.05, 126.0);
    s.open(false);
    for i in 0..11 {
        s.picture(&format!("strange-{i}"));
        s.turn(1);
    }
    s.touch("Preview");
    s.picture("strange-preview");
    s.touch("Artist");
    s.picture("strange-artist");
    s.touch("Playlist");
    s.picture("strange-playlist");
    s.push();
    s.picture("strange-playlist-open");
    s.scene.deck.state = State::Playing;
    s.touch("Preview");
    s.wait(400);
    s.input(Input::Button(Button::Knob, true));
    s.wait(400);
    s.picture("strange-question");
}
