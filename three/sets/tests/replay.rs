//! Records evenings in calculated time as the mixer program does, with everything that can happen to it, and plays them
//! again. The recorder is `card.rs` and `input.rs` of the program without their threads. `three/set.py` records real ones.

use deck_sets::dice::Dice;
use deck_sets::evening::BLOCKS;
use deck_sets::replay::life::{Report, Setup};
use deck_sets::replay::{Follow, alone};
use deck_sets::{BLOCK, PIECE, RATE};
use mixer_core::{Control, Frame};
use mixer_live::{LiveMixer, Nanos, Source, input};
use mixer_program::OUTS;
use mixer_program::desk::{Desk, STOOD_STILL};
use mixer_program::receive::Receiver;
use mixer_program::tape::{BEGINS, ENDS, GONE, LOST, flags};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

const MS: Nanos = 1_000_000;
/// The bytes of one entry in each file.
const PIECE_BYTES: usize = 32 + PIECE * 8;
const OUT_BYTES: usize = 32 + BLOCK * OUTS * 4;
const DESK_BYTES: usize = 96;

/// A folder that goes away with the test.
struct Folder(PathBuf);

impl Folder {
    fn new() -> Folder {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let name = format!("sets-replay-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed));
        let path = std::env::temp_dir().join(name);
        std::fs::create_dir_all(&path).unwrap();
        Folder(path)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// What the program would have in its files.
#[derive(Default, Clone)]
struct Tapes {
    players: [Vec<u8>; 2],
    out: Vec<u8>,
    desk: Vec<u8>,
    turns: Vec<u8>,
}

fn put(to: &mut Vec<u8>, head: [u64; 4], more: &[f32]) {
    to.extend(head.iter().flat_map(|x| x.to_le_bytes()));
    to.extend(more.iter().flat_map(|x| x.to_le_bytes()));
}

impl Tapes {
    fn write(&self, folder: &Path) {
        let [a, b] = &self.players;
        for (name, bytes) in [("a", a), ("b", b), ("out", &self.out), ("desk", &self.desk), ("turns", &self.turns)] {
            std::fs::write(folder.join(name), bytes).unwrap();
        }
    }

    fn replay(&self) -> Report {
        let folder = Folder::new();
        self.write(&folder.0);
        alone(&folder.0, Setup::default(), Follow::No).unwrap()
    }
}

/// What comes through a cable.
#[derive(Debug, Clone, Copy)]
enum Comes {
    Begins(u32),
    Piece(u64),
    /// A piece after a jump, and the card looks when its stream has begun and its sound isn't there yet.
    Half(u64),
    Ends,
}

struct Player {
    receiver: Receiver,
    connection: u64,
    /// In the order of time.
    comes: std::iter::Peekable<std::vec::IntoIter<(Nanos, Comes)>>,
    half: Option<(Nanos, u64, Vec<Frame>)>,
    dice: Dice,
    tape: Vec<u8>,
}

/// One cable for the whole evening. `often` is how often something goes wrong, from 0 to 1.
fn cable(dice: &mut Dice, seconds: f64, often: f64) -> Vec<(Nanos, Comes)> {
    let ms = MS as f64;
    let mut comes = Vec::new();
    let (mut at, mut number, mut last) = (50.0 * ms, 0, 0);
    let mut rate = None;
    let mut come = |at: f64, what| {
        last = (at as Nanos).max(last + 1000);
        comes.push((last, what));
    };
    while at < seconds * 1e9 {
        let rate_now = *rate.get_or_insert_with(|| {
            let new = if dice.chance(0.1 * often) { 44_100 } else { RATE };
            come(at, Comes::Begins(new));
            new
        });
        let most = if dice.chance(0.02 * often) { 14.0 } else { 0.4 };
        let late = dice.between(0.0, most) * ms;
        let mut what = Comes::Piece(number);
        if dice.chance(0.003 * often) {
            // The player had to leave out some pieces.
            number += (PIECE * (1 + dice.below(5))) as u64;
            what = if dice.chance(0.5) && rate_now == RATE { Comes::Half(number) } else { Comes::Piece(number) };
        }
        come(at + late, what);
        number += PIECE as u64;
        at += PIECE as f64 / f64::from(RATE) * 1e9;
        if dice.chance(0.0015 * often) {
            come(at + late, Comes::Ends);
            rate = None;
            at += dice.between(0.0, 800.0) * ms;
        }
    }
    comes
}

impl Player {
    /// The end of `Input::receive` in the program, for one piece.
    fn push(&mut self, now: Nanos, number: u64, sound: &[Frame]) {
        let lost = self.receiver.lost();
        self.receiver.piece(number, sound, now);
        if self.receiver.lost() != lost {
            put(&mut self.tape, [self.connection, LOST, 0, now], &[]);
        }
        put(&mut self.tape, [self.connection, number, PIECE as u64, now], sound.as_flattened());
    }

    /// Everything that comes until this moment.
    fn receive(&mut self, until: Nanos) {
        if let Some((now, number, sound)) = self.half.take() {
            self.push(now, number, &sound);
        }
        while let Some((now, comes)) = self.comes.next_if(|(at, _)| *at <= until) {
            match comes {
                Comes::Begins(rate) => {
                    self.connection += 1;
                    put(&mut self.tape, [self.connection, BEGINS + u64::from(rate), 0, now], &[]);
                    let _ = self.receiver.begin(rate);
                }
                Comes::Ends => {
                    put(&mut self.tape, [self.connection, ENDS, 0, now], &[]);
                    self.receiver.end();
                }
                Comes::Piece(number) | Comes::Half(number) => {
                    let mut sound = vec![[0.0; 2]; PIECE];
                    for (k, frame) in sound.iter_mut().enumerate() {
                        let wave = ((number + k as u64) as f64 * 0.03).sin() * 0.5;
                        *frame = [wave as f32, (wave * 0.7 + self.dice.between(-0.1, 0.1)) as f32];
                    }
                    if let Comes::Half(_) = comes {
                        let _ = self.receiver.begin(RATE);
                        self.half = Some((now, number, sound));
                        return;
                    }
                    self.push(now, number, &sound);
                }
            }
        }
    }
}

/// What is wrong with the card or with the whole program.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Wrong {
    Out,
    Stalls,
    Freezes,
    FreezesInside,
}

/// An evening of the mixer program.
fn evening(seed: u64, seconds: f64, often: f64) -> Tapes {
    let mut dice = Dice::new(seed);
    let mut sources = Vec::new();
    let mut players = [0, 1].map(|_| {
        let (feed, inlet) = input(RATE, BLOCKS);
        sources.push(Source::Own(Box::new(inlet)));
        Player {
            receiver: Receiver::new(feed),
            connection: 0,
            comes: cable(&mut dice, seconds, often).into_iter().peekable(),
            half: None,
            dice: Dice::new(dice.number()),
            tape: Vec::new(),
        }
    });
    let mut desk = Desk::new(LiveMixer::new(RATE, sources.try_into().unwrap()), 0);
    let shared = desk.mixer.shared();
    let mut tapes = Tapes::default();
    let mut told = vec![f32::NAN.to_bits(); Control::ALL.len()];
    let mut out = vec![0.0; BLOCK * OUTS];
    let (mut known, mut gone, mut away) = (0, 0, None::<(Wrong, Nanos)>);
    for control in Control::ALL {
        let open = matches!(control, Control::Slider(_) | Control::Main);
        shared.turn(control, if open { 0.8 } else { 0.0 });
    }
    for number in 0.. {
        let now = (number * BLOCK as u64) * 1_000_000_000 / u64::from(RATE) + dice.below(300_000) as Nanos;
        if now as f64 > seconds * 1e9 {
            break;
        }
        if dice.chance(0.001 * often) && away.is_none() {
            let wrong = *dice.one_of(&[Wrong::Out, Wrong::Stalls, Wrong::Freezes, Wrong::FreezesInside]);
            away = Some((wrong, now + (dice.between(20.0, 1500.0) * MS as f64) as Nanos));
            if wrong == Wrong::Out {
                shared.card_gone();
                gone = GONE;
            }
        }
        let mut after = now;
        match away {
            Some((Wrong::FreezesInside, until)) => (after, away) = (until, None),
            Some((_, until)) if now < until => {
                // The card asks for nothing. A program that isn't frozen receives all the time.
                if matches!(away, Some((Wrong::Out | Wrong::Stalls, _))) {
                    players.iter_mut().for_each(|player| player.receive(now));
                }
                continue;
            }
            _ => away = None,
        }
        players.iter_mut().for_each(|player| player.receive(now));
        // Between two looks the hands may turn something, or nothing.
        while dice.chance(0.02) {
            let control = *dice.one_of(&Control::ALL);
            shared.turn(control, dice.between(0.0, 1.0) as f32);
        }
        let made = desk.block(&mut out, now, known, || after);
        if let Some(woke) = desk.asks()
            && now > woke + 20 * MS
        {
            known = now;
        }
        if made.open {
            for (place, ((_, value), told)) in desk.mixer.told().zip(&mut told).enumerate() {
                if value.to_bits() != *told {
                    *told = value.to_bits();
                    put(&mut tapes.turns, [number, place as u64, 0, u64::from(*told)], &[]);
                }
            }
        }
        let [a, b] = desk.mixer.noticed();
        put(&mut tapes.desk, [number, now, 8, flags(made) | gone], &[]);
        tapes.desk.extend([a[0], a[1], b[0], b[1], 0, 0, 0, 0].iter().flat_map(|x: &u64| x.to_le_bytes()));
        put(&mut tapes.out, [number, after, BLOCK as u64, u64::from(made.open)], &out);
        if made.open {
            gone = 0;
        }
        if after > now + STOOD_STILL {
            away = Some((Wrong::Freezes, after));
        }
    }
    players.iter_mut().for_each(|player| player.receive(Nanos::MAX));
    tapes.players = players.map(|player| player.tape);
    tapes
}

/// What each number of an entry is: the place of its head in the file.
fn head(bytes: &[u8], at: usize) -> [u64; 4] {
    [0, 1, 2, 3].map(|i| u64::from_le_bytes(bytes[at + 8 * i..][..8].try_into().unwrap()))
}

#[test]
fn evenings_in_which_everything_happens_come_out_again() {
    let (mut open, mut closed, mut lost, mut stale, mut out) = (0, 0, 0, 0, 0);
    for seed in 0..15 {
        let tapes = evening(seed, 30.0, 1.0);
        let report = tapes.replay();
        assert!(report.is_right(Setup::default()), "seed {seed}: {report:#?}");
        assert_eq!((report.blocks as usize, report.cut), (tapes.desk.len() / DESK_BYTES, 0), "seed {seed}");
        open += report.open;
        closed += report.blocks - report.open;
        for entry in tapes.desk.chunks(DESK_BYTES) {
            let flags = head(entry, 0)[3];
            stale += u64::from(flags & 4 != 0);
            out += u64::from(flags & GONE != 0 && flags & 1 != 0);
        }
        for tape in &tapes.players {
            let mut at = 0;
            while at < tape.len() {
                let [_, number, count, _] = head(tape, at);
                lost += u64::from(count == 0 && number == LOST);
                at += 32 + count as usize * 8;
            }
        }
    }
    println!(
        "{open} blocks open, {closed} closed, {stale} frozen halfway, {out} after the card was out, {lost} pieces lost"
    );
    assert!(open > 100_000 && closed > 100 && stale > 10 && out > 10 && lost > 100, "too little happened");
}

/// A calm evening, where the reason of each difference is easy to see.
fn calm() -> Tapes {
    let tapes = evening(7, 6.0, 0.0);
    assert!(tapes.replay().is_right(Setup::default()));
    tapes
}

#[test]
fn one_bit_in_the_sound_of_a_player_is_found() {
    let mut tapes = calm();
    // Piece 500 of A, its frame 100, left. One connection began before it.
    let at = 32 + 500 * PIECE_BYTES;
    assert_eq!(head(&tapes.players[0], at)[1], 500 * PIECE as u64);
    tapes.players[0][at + 32 + 100 * 8 + 1] ^= 1;
    let report = tapes.replay();
    let first = report.first.expect("it isn't found");
    let came = head(&tapes.players[0], at)[3];
    // It is heard when the reserve before it was played.
    assert!(first.now > came && first.now < came + 25 * MS, "{first:#?}");
    assert_eq!(report.odd, 0);
}

#[test]
fn one_bit_in_what_the_card_got_is_found() {
    let mut tapes = calm();
    tapes.out[1000 * OUT_BYTES + 32 + (17 * OUTS + 2) * 4] ^= 1;
    let block = head(&tapes.out, 1000 * OUT_BYTES)[0];
    let report = tapes.replay();
    let first = report.first.expect("it isn't found");
    assert_eq!((first.block, first.frame, first.output, report.different, report.odd), (block, 17, 3, 1, 0));
}

/// What `three/set.py --tapes` keeps has no file `out`. It is played again, but nobody may think that it was compared.
#[test]
fn without_what_the_card_got_it_is_played_again_and_not_compared() {
    let tapes = calm();
    let folder = Folder::new();
    tapes.write(&folder.0);
    std::fs::remove_file(folder.0.join("out")).unwrap();
    let report = alone(&folder.0, Setup::default(), Follow::No).unwrap();
    let whole = tapes.replay();
    assert!(report.without_out && !whole.without_out);
    assert_eq!(Report { without_out: false, ..report }, whole);
    // The words and the end of the program say it too.
    let folder = folder.0.to_str().unwrap();
    assert_eq!(deck_sets::replay::word(&[folder.into()]), Ok(None));
}

#[test]
fn a_piece_that_is_there_twice_or_not_at_all_is_found() {
    let calm = calm();
    let at = 32 + 500 * PIECE_BYTES;
    let came = head(&calm.players[1], at)[3];
    let piece = calm.players[1][at..at + PIECE_BYTES].to_vec();
    for twice in [true, false] {
        let mut tapes = calm.clone();
        if twice {
            tapes.players[1].splice(at..at, piece.clone());
        } else {
            tapes.players[1].drain(at..at + PIECE_BYTES);
        }
        let report = tapes.replay();
        let odd = report.first_odd.expect("it isn't found");
        // In the first block after it.
        assert!(odd.now >= came && odd.now < came + 10 * MS, "twice {twice}, came at {came}: {odd:#?}");
        assert!(odd.why.contains("frames of B"), "{odd:?}");
        assert!(report.different > 0, "twice {twice}");
    }
}

#[test]
fn a_turn_that_is_one_block_late_is_found() {
    let mut tapes = calm();
    // A turn that can be heard: a slider or a gain, in the middle of the evening.
    let loud = |place: u64| matches!(Control::ALL[place as usize], Control::Slider(_) | Control::Gain(_));
    let turns = || (0..tapes.turns.len() / 32).map(|i| i * 32);
    let at = turns().find(|at| {
        let [block, place, ..] = head(&tapes.turns, *at);
        block > 500 && loud(place)
    });
    let at = at.expect("nobody turned a slider");
    let block = head(&tapes.turns, at)[0];
    // All later ones stay in their order.
    tapes.turns[at..at + 8].copy_from_slice(&(block + 1).to_le_bytes());
    let first = tapes.replay().first.expect("it isn't found");
    assert!(first.block == block || first.block == block + 1, "turned in {block}: {first:#?}");
}

#[test]
fn files_that_a_crash_has_cut_are_played_to_the_cut() {
    let mut tapes = calm();
    let blocks = tapes.desk.len() / DESK_BYTES;
    tapes.out.truncate(tapes.out.len() - 40 * OUT_BYTES - 100);
    tapes.desk.truncate(tapes.desk.len() - 10);
    let report = tapes.replay();
    assert!(report.is_right(Setup::default()), "{report:#?}");
    assert_eq!((report.blocks as usize, report.cut as usize), (blocks - 41, 40));
    // More than a second isn't what a crash does.
    tapes.out.truncate(tapes.out.len() - 400 * OUT_BYTES);
    assert!(!tapes.replay().is_right(Setup::default()));
}

/// The file of what the mixer did ends in the middle of the evening, and all others go on.
#[test]
fn a_desk_that_ends_too_early_is_found() {
    let mut tapes = calm();
    let blocks = tapes.desk.len() / DESK_BYTES;
    tapes.desk.truncate(blocks / 3 * DESK_BYTES);
    let report = tapes.replay();
    assert!(!report.is_right(Setup::default()));
    assert_eq!((report.blocks as usize, report.cut as usize), (blocks / 3, blocks - blocks / 3));
    // When the card stops asking, there are no more blocks at all, but there are pieces.
    tapes.out.truncate(blocks / 3 * OUT_BYTES);
    let report = tapes.replay();
    assert_eq!(report.cut, 0);
    assert!((3_900_000_000..4_100_000_000).contains(&report.rest), "{}", report.rest);
}

/// The files grow while they are read, each one at its own pace, and what was read is gone from the disk.
#[test]
fn files_that_grow_are_followed_and_given_back() {
    use std::io::Write;
    use std::os::unix::fs::MetadataExt;
    let tapes = evening(3, 60.0, 1.0);
    let folder = Folder::new();
    let whole = tapes.replay();
    Tapes::default().write(&folder.0);
    let path = folder.0.clone();
    let writer = std::thread::spawn(move || {
        let mut dice = Dice::new(1);
        let [a, b] = &tapes.players;
        // The turns until a block are there before the block.
        let turns_until = |desk: usize| {
            let last = desk.checked_sub(DESK_BYTES).map_or(0, |at| head(&tapes.desk, at / DESK_BYTES * DESK_BYTES)[0]);
            let count = tapes.turns.chunks(32).take_while(|turn| head(turn, 0)[0] <= last + 1).count();
            count * 32
        };
        let all = [("a", a), ("b", b), ("out", &tapes.out), ("turns", &tapes.turns), ("desk", &tapes.desk)];
        let mut files = all.map(|(name, _)| std::fs::File::options().append(true).open(path.join(name)).unwrap());
        for part in 0..100 {
            for (file, (name, bytes)) in files.iter_mut().zip(all) {
                // Not only whole entries.
                let part_of = |bytes: &[u8], part| if part == 100 { bytes.len() } else { bytes.len() / 100 * part };
                let end = |part| match name {
                    "turns" if part > 0 => turns_until(part_of(&tapes.desk, part)),
                    _ => part_of(bytes, part),
                };
                let (from, to) = (end(part), end(part + 1));
                let middle = from + dice.below(to - from + 1);
                file.write_all(&bytes[from..middle]).unwrap();
                std::thread::sleep(std::time::Duration::from_millis(1));
                file.write_all(&bytes[middle..to]).unwrap();
            }
        }
    });
    let found = deck_sets::replay::life::Life::open(&folder.0, Setup::default(), Follow::AndGive).unwrap();
    let mut life = found.expect("the files are there");
    let mut over = false;
    loop {
        use deck_sets::replay::life::Step;
        match life.step(over, &mut ()).unwrap() {
            Step::Block => (),
            Step::NotYet => {
                over = writer.is_finished();
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            Step::End => break,
        }
    }
    writer.join().unwrap();
    assert_eq!(life.report, whole);
    let out = std::fs::metadata(folder.0.join("out")).unwrap();
    println!("'out' has {} bytes, and {} of them are on the disk", out.len(), out.blocks() * 512);
    assert!(out.len() > 34 << 20 && out.blocks() * 512 < 22 << 20, "nothing was given back");
}
