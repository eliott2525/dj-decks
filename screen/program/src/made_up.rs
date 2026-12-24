//! Made-up songs, for the bench and for tests: nothing is read, and the same number of songs is the same list each time.
use crate::music::Music;
use deck_catalogue::{Catalogue, Cover, Key, News, Playlist, Song, SongId, Source, SourceKind, Square};
use deck_core::{Beats, Frame, Track};
use deck_shelf::{Opened, Place, Step, Ticket, Told};
use decks_wave::Column;
use std::sync::{Arc, Mutex, PoisonError};

const RATE: u32 = 48_000;
/// Bars of a made-up track.
const BARS: usize = 96;

const FIRST: [&str; 24] = [
    "Amber",
    "Blue",
    "Broken",
    "Café",
    "Cold",
    "Dark",
    "Early",
    "Electric",
    "Empty",
    "Far",
    "Golden",
    "Hidden",
    "Last",
    "Long",
    "Lost",
    "Night",
    "Northern",
    "Open",
    "Paper",
    "Quiet",
    "Red",
    "Slow",
    "The Other",
    "Warm",
];
const SECOND: [&str; 24] = [
    "Arrow", "Bridge", "Circle", "Corner", "Door", "Engine", "Field", "Garden", "Harbour", "Island", "Letter", "Light",
    "Machine", "Morning", "Number", "Ocean", "Pattern", "River", "Signal", "Station", "Summer", "Tower", "Voice",
    "Window",
];
const GENRES: [&str; 5] = ["House", "Techno", "Disco", "Garage", ""];

/// Numbers that look random and are the same each time.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: usize) -> usize {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        ((self.0 >> 33) as usize) % sides.max(1)
    }
}

/// `today` is the day on which the newest was added.
pub fn songs(many: usize, today: u32) -> Vec<Song> {
    let mut dice = Dice(7);
    (0..many)
        .map(|n| {
            let mut name = |last: &str| format!("{} {}{last}", FIRST[dice.roll(24)], SECOND[dice.roll(24)]);
            let title = name(if n % 5 == 0 { " (A Long Night in the Other Room Extended Mix)" } else { "" });
            let artist = if n % 40 == 39 { String::new() } else { name(" Band") };
            let album = name("");
            Song {
                title,
                artist,
                album,
                genre: GENRES[dice.roll(5)].into(),
                seconds: 0.0,
                bpm: (n % 30 != 29).then(|| 118.0 + dice.roll(140) as f64 / 10.0),
                key: (n % 30 != 28).then(|| Key { tonic: dice.roll(12) as u8, minor: dice.roll(2) == 0 }),
                added: Some(today.saturating_sub(dice.roll(700) as u32)),
            }
        })
        .map(|mut song| {
            song.seconds = BARS as f64 * 240.0 / song.bpm.unwrap_or(120.0);
            song
        })
        .collect()
}

fn catalogue(many: usize, today: u32) -> Catalogue {
    let list = |step: usize| (0..many as SongId).step_by(step).collect();
    let playlists = vec![
        Playlist { name: "Warm up".into(), songs: list(50) },
        Playlist { name: "Saturday".into(), songs: list(23) },
        Playlist { name: "Nothing yet".into(), songs: Vec::new() },
    ];
    Catalogue::new(songs(many, today), playlists)
}

/// One bar of drums and a low tone, the same on both sides.
fn bar(beat: usize) -> Vec<Frame> {
    let tone = |frame: usize, hertz: f32| (frame as f32 / RATE as f32 * hertz * std::f32::consts::TAU).sin();
    let mut dice = Dice(3);
    (0..beat * 4)
        .map(|frame| {
            let (kick, hat) = (frame % beat, (frame + beat / 2) % beat);
            let fall = |since: usize, seconds: f32| (-(since as f32) / RATE as f32 / seconds).exp();
            let noise = dice.roll(2000) as f32 / 1000.0 - 1.0;
            let x = 0.6 * tone(kick, 55.0) * fall(kick, 0.09)
                + 0.15 * noise * fall(hat, 0.03)
                + 0.12 * tone(frame, 330.0) * fall(frame % (beat / 2), 0.2);
            [x, x]
        })
        .collect()
}

fn cover(song: SongId) -> Cover {
    let square = |side: u16| {
        let part = |n: u16| (u32::from(n) * 200 / u32::from(side)) as u8 + 30;
        let rgba =
            (0..side).flat_map(|y| (0..side).flat_map(move |x| [part(x), part(y), (song * 37 % 200) as u8, 255]));
        Square { side, rgba: rgba.collect() }
    };
    Cover { big: square(360), small: square(96) }
}

/// Songs that are all there at once, and that play a beat.
pub struct MadeUp {
    many: usize,
    songs: Arc<Catalogue>,
    told: Mutex<Vec<Told>>,
    ticket: Ticket,
}

impl MadeUp {
    pub fn new(many: usize, today: u32) -> MadeUp {
        let made = MadeUp { many, songs: Arc::new(catalogue(many, today)), told: Mutex::default(), ticket: 0 };
        made.tell(Told::News(News::Songs(made.songs.clone())));
        made.tell(Told::News(News::Source(Source::Ready { name: "Made up".into(), kind: SourceKind::Prepared })));
        made
    }

    pub fn many(&self) -> usize {
        self.many
    }

    fn tell(&self, told: Told) {
        self.told.lock().unwrap_or_else(PoisonError::into_inner).push(told);
    }
}

/// A track as the shelf would open it.
pub fn opened(id: SongId, song: Song) -> Opened {
    let bpm = song.bpm.unwrap_or(120.0);
    let beat = (f64::from(RATE) * 60.0 / bpm).round() as usize;
    let track = Track::repeating(RATE, &bar(beat), BARS);
    let beats = Beats::new((0..BARS * 4).map(|n| (n * beat) as f64));
    let wave = Some(Arc::new(decks_wave::draw(&track)));
    Opened { track, song, cover: Some(cover(id)), beats: Some(Arc::new(beats)), first: Some(0), wave }
}

impl Music for MadeUp {
    fn told(&mut self) -> Vec<Told> {
        std::mem::take(self.told.get_mut().unwrap_or_else(PoisonError::into_inner))
    }

    fn cover(&self, song: SongId) {
        self.tell(Told::News(News::Cover { song, cover: (song % 9 != 8).then(|| cover(song)) }));
    }

    fn small(&self, song: SongId) {
        let mut dice = Dice(u64::from(song));
        let mut level = || 60 + dice.roll(196) as u8;
        let columns = (0..64).map(|_| Column { peak: level(), low: level(), mid: level(), high: level() / 2 });
        self.tell(Told::News(News::Small { song, columns: Some(columns.collect()) }));
    }

    fn load(&mut self, song: SongId) -> Ticket {
        self.ticket += 1;
        let ticket = self.ticket;
        let step = match self.songs.song(song).cloned() {
            Some(found) => Step::Open(opened(song, found)),
            None => Step::Refused { why: "there is no such song".into() },
        };
        self.tell(Told::Load { ticket, step });
        self.tell(Told::Load { ticket, step: Step::End { whole: true } });
        ticket
    }

    fn open(&mut self, _: Option<Place>) {}

    fn quiet(&self) -> bool {
        self.told.lock().unwrap_or_else(PoisonError::into_inner).is_empty()
    }
}
