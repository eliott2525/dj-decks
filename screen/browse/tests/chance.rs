//! Inputs by chance, and how long a picture of a long list takes.
mod rig;

use deck_catalogue::*;
use deck_controls::Button;
use deck_look::{Finger, Go, Input, Wish};
use rig::*;
use std::{sync::Arc, time::Instant};

/// Numbers that look random and are the same each time.
struct Dice(u64);

impl Dice {
    fn next(&mut self, below: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) % below.max(1)
    }
}

fn catalogue(dice: &mut Dice) -> Catalogue {
    let count = [0, 1, 3, 9, 11, 40, 300][dice.next(7) as usize];
    let mut all = many(count);
    for song in &mut all {
        match dice.next(12) {
            0 => song.bpm = None,
            1 => song.key = None,
            2 => song.artist.clear(),
            3 => song.title = "長い名前 🎹 ".repeat(20),
            4 => song.bpm = Some(f64::NAN),
            5 => song.seconds = f64::INFINITY,
            _ => {}
        }
    }
    let lists = (0..dice.next(4)).map(|i| Playlist {
        name: format!("List {}", i / 2),
        songs: (0..dice.next(30)).map(|_| dice.next(count as u64 + 2) as SongId).collect(),
    });
    let lists: Vec<Playlist> = lists.collect();
    Catalogue::new(all, lists)
}

fn news(dice: &mut Dice) -> News {
    let name = ["A", "B"][dice.next(2) as usize].to_string();
    let kind = [SourceKind::Prepared, SourceKind::Folder, SourceKind::Player(1)][dice.next(3) as usize];
    match dice.next(10) {
        0 => News::Source(Source::None),
        1 => News::Source(Source::Reading { name, kind, songs: dice.next(100_000) as usize }),
        2 | 3 => News::Source(Source::Ready { name, kind }),
        4 => News::Source(Source::Gone { name, kind }),
        5 => News::Source(Source::Unreadable { name, kind, why: "Nobody knows".into() }),
        6 => News::Source(Source::Silent { name, kind }),
        _ => News::Songs(Arc::new(catalogue(dice))),
    }
}

#[test]
fn nothing_breaks_it() {
    for seed in 1..=40 {
        let mut dice = Dice(seed * 0x9e37_79b9);
        let mut r = Rig::new(many(300));
        for step in 0..500 {
            let place = |dice: &mut Dice| (dice.next(1300) as f32 - 10.0, dice.next(740) as f32 - 10.0);
            match dice.next(40) {
                0..=5 => {
                    let rate = [0.0, 20.0, 60.0, 1e9, f32::NAN, f32::INFINITY][dice.next(6) as usize];
                    let steps = [1, -1, 3, -7, i32::MIN, i32::MAX, 0][dice.next(7) as usize];
                    r.input(Input::Turn { steps, rate });
                }
                6..=8 => r.knob(true),
                9..=11 => r.knob(false),
                12 => r.input(Input::Button(Button::Back, dice.next(2) == 0)),
                13..=20 => {
                    let (x, y) = place(&mut dice);
                    r.finger(Finger::Down, x, y);
                }
                21..=23 => {
                    let (x, y) = place(&mut dice);
                    r.finger(Finger::Move, x, if dice.next(20) == 0 { f32::NAN } else { y });
                }
                24..=30 => r.finger(Finger::Up, 0.0, 0.0),
                31 => r.finger(Finger::Cancel, 0.0, 0.0),
                32 => r.play(dice.next(2) == 0),
                33 => r.open(dice.next(2) == 0),
                34 => {
                    let id = dice.next(320) as SongId;
                    r.land((dice.next(3) > 0).then_some(id), many(320)[id as usize].clone());
                }
                35 => {
                    let news = news(&mut dice);
                    r.browse.tell(news);
                }
                36 => r.scene.deck.status.tempo = [0.0, 0.16, -0.16, -1.0, f64::NAN][dice.next(5) as usize],
                _ => r.wait(dice.next(500)),
            }
            r.draw();
            if step % 7 == 0 {
                r.paint.finish();
            }
            for wish in std::mem::take(&mut r.wishes) {
                if let Wish::Cover(song) = wish {
                    r.browse.tell(News::Cover { song, cover: None });
                }
            }
            if r.go == Go::Wave {
                r.go = Go::Stay;
                r.open(dice.next(2) == 0);
            }
            let (list, rows) = (r.seen().list, if r.says("Search") { 5 } else { 10 });
            assert!(list.many == 0 || list.chosen < list.many, "seed {seed}, step {step}: {list:?}");
            assert!(list.top <= list.chosen && list.chosen < list.top + rows, "seed {seed}, step {step}: {list:?}");
            assert!(list.top == 0 || list.top + rows <= list.many, "seed {seed}, step {step}: {list:?}");
        }
    }
}

#[test]
fn a_picture_of_50_000_songs_is_quick() {
    let names = ["Amber", "Late", "The Blind", "Harbour", "Velvet", "Copper"];
    let mut all = many(50_000);
    for (i, song) in all.iter_mut().enumerate() {
        song.title = format!("{} Signal {} (Extended Late Night Mix)", names[i % names.len()], i * 7919 % 50_000);
        song.artist = format!("Somebody {}", i * 104_729 % 9000);
    }
    let mut r = Rig::new(all);
    r.tap_word("Preview");
    // Sorted by title, by BPM and by key, and then the search. All of them have more rows than the knob turns.
    for (name, x) in [("Title", 0.0), ("BPM", 740.0), ("Key", 830.0), ("Search", 0.0)] {
        let start = Instant::now();
        if name == "Search" {
            r.open(true);
            r.tap_word("A");
        } else if x > 0.0 {
            r.input(Input::Touch(Finger::Down, x, 114.0));
            r.input(Input::Touch(Finger::Up, x, 114.0));
        }
        let opened = start.elapsed();
        assert!(r.seen().list.many > 1000, "{name}");
        let (mut steps, mut pictures) = (Vec::new(), Vec::new());
        for _ in 0..200 {
            let before = r.seen().list.chosen;
            let start = Instant::now();
            r.browse.input(&r.scene, Input::Turn { steps: 1, rate: 0.0 }, &mut r.wishes);
            steps.push(start.elapsed());
            assert_eq!(r.seen().list.chosen, before + 1);
            r.scene.now += 16 * MS;
            for wish in std::mem::take(&mut r.wishes) {
                r.browse.tell(match wish {
                    Wish::Cover(song) => News::Cover { song, cover: Some(cover(song)) },
                    Wish::Small(song) => News::Small { song, columns: Some(wave(song)) },
                    _ => continue,
                });
            }
            let start = Instant::now();
            r.draw();
            assert!(r.paint.finish(), "each picture is another one");
            pictures.push(start.elapsed());
        }
        steps.sort();
        pictures.sort();
        println!(
            "{name}: opened in {opened:?}. A step: middle {:?}, 95 of 100 {:?}, longest {:?}. A whole picture: middle {:?}, 95 of 100 {:?}, longest {:?}",
            steps[100], steps[190], steps[199], pictures[100], pictures[190], pictures[199]
        );
        // Far above what it takes, because other work can run on the same computer.
        assert!(steps[100].as_millis() < 3 && pictures[100].as_millis() < 6);
    }
}

fn cover(song: SongId) -> Cover {
    let square = |side: u16| {
        let bytes = (0..usize::from(side).pow(2) * 4).map(|i| if i % 4 == 3 { 255 } else { (i as u32 ^ song) as u8 });
        Square { side, rgba: bytes.collect() }
    };
    Cover { big: square(320), small: square(48) }
}

fn wave(song: SongId) -> Arc<[decks_wave::Column]> {
    let column = |i: u32| {
        let peak = 80 + (song.wrapping_add(i).wrapping_mul(2_654_435_761) >> 25) as u8;
        decks_wave::Column { peak, low: peak, mid: peak / 2, high: peak / 4 }
    };
    // As many as the shelf sends.
    (0..64).map(column).collect()
}
