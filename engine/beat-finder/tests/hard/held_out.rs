//! The world whose single results the builders never see: songs, sampled drums, plucked strings and digital synthesizers.
//! The table in [`super::tuning`] says how the two differ.

use super::Kind;
use super::mix;
use super::plan::Genre::*;
use super::plan::*;
use super::tools::*;
use deck_core::Frame;
use std::f64::consts::{PI, TAU};

pub static WORLD: World =
    World { genres, tempo, grooves: &GROOVES, broken: &BROKEN, fills: &FILLS, order, dress, harden, kit, note, master };

fn genres(kind: Kind) -> &'static [Genre] {
    match kind {
        Kind::Easy => &[
            Disco,
            DrumAndBass,
            AfroHouse,
            Electro,
            House,
            HipHop,
            Techno,
            Dembow,
            Garage,
            Trance,
            Jungle,
            Minimal,
            Breakbeat,
            Hardcore,
            DeepHouse,
            Dubstep,
        ],
        Kind::PluckedBass => &[AfroHouse, Disco, House, Electro, Techno, DeepHouse, Dembow, Trance, Minimal],
        Kind::Cut => &[Disco, House, Garage, Techno, Jungle, AfroHouse, Electro, HipHop],
        Kind::Missing => &[House, Disco, Dubstep, Trance, AfroHouse, Jungle, Garage],
        Kind::DrumAndBass => &[Jungle, DrumAndBass, DrumAndBass, HalfTimeDrumAndBass, DrumAndBass],
        Kind::Syncopated => &[Breakbeat, Garage, HipHop, Dembow, AfroHouse, Dubstep, Electro],
        Kind::SoftIntro => &[House, Disco, Garage, AfroHouse, Trance, Techno, Minimal],
        Kind::FirstBeat => &[Disco, House, AfroHouse, Electro, DrumAndBass, DeepHouse, HipHop],
        Kind::HalfBeat => &[Disco, House, AfroHouse, Minimal, Trance, Techno, Dembow],
    }
}

fn tempo(genre: Genre) -> (f64, f64) {
    match genre {
        House => (116.0, 131.0),
        DeepHouse => (110.0, 122.0),
        Techno => (124.0, 150.0),
        Minimal => (120.0, 128.0),
        Trance => (128.0, 146.0),
        Garage => (126.0, 140.0),
        Breakbeat => (96.0, 140.0),
        Electro => (108.0, 132.0),
        DrumAndBass => (165.0, 180.0),
        HalfTimeDrumAndBass => (160.0, 176.0),
        Jungle => (150.0, 176.0),
        Dubstep => (134.0, 146.0),
        Dembow => (84.0, 106.0),
        AfroHouse => (112.0, 126.0),
        Disco => (100.0, 132.0),
        HipHop => (66.0, 100.0),
        Hardcore => (155.0, 194.0),
    }
}

/// Kick, snare, closed hat, open hat, shaker, percussion.
static GROOVES: [Groove; 32] = [
    groove(
        House,
        ["X...x...X...x...", "....x.......x...", "o.xoo.xoo.xoo.xo", "..o...o...o...o.", "", "..a..a....a..a.."],
    ),
    groove(
        House,
        ["X...X...X...X...", "....x.......x.-.", "..x...x...x...x.", "", "x-oxx-oxx-oxx-ox", "b......b..b....."],
    ),
    groove(DeepHouse, ["X...X...X...X...", "....o.......o...", "..x..-x...x..-x.", "", "", "a.a..a.a..a..b.c"]),
    groove(DeepHouse, ["X...X...X...X.o.", "....x.......x...", "..xo..xo..xo..xo", "......o.......o.", "", ""]),
    groove(Techno, ["X...X...X...X...", "", "o.o.o.o.o.o.o.o.", "..x...x...x...x.", "", ".....a.....b...."]),
    groove(Techno, ["X...X...X...X...", "............o...", "..xo..xo..xo..xo", "", "", "a..a..a..a..a.a."]),
    groove(Minimal, ["X...X...X...X...", "....o.......o..-", ".-x..-x..-x..-x.", "", "", "......b...a..b.."]),
    groove(Minimal, ["X...X...X...X...", "", "..o...x...o...x.", "", "-o-o-o-o-o-o-o-o", "..a....b..a.c..."]),
    groove(Trance, ["X...X...X...X...", "....o.......o...", "..x...x...x...x.", "..o...o...o...o.", "", ""]),
    groove(
        Trance,
        ["X...X...X...X...", "....x.......x..x", "xo.oxo.oxo.oxo.o", "..x...x...x...x.", "", "..............a."],
    ),
    groove(Garage, ["X.........o..x..", "....X.......X...", "..x.o.x...x.o.xo", "", "", "..a....b..a....."]),
    groove(Garage, ["X...X...X...X...", "....X.......X...", "x..xx..xx..xx..x", "..o...o...o...o.", "", ""]),
    groove(Breakbeat, ["X..x......x.....", "....X.......X..-", "x.x.x.x.x.x.x.x.", "", "", ""]),
    groove(
        Breakbeat,
        ["X.x.......xx....X.x....x..x.....", "....X..-.-..X...", "o.o.o.o.o.o.o.o.", "", "", "..............c."],
    ),
    groove(Electro, ["X.......x.....x.", "....X.......X...", "o.x.o.x.o.x.o.xx", "", "", "...a..a.......b."]),
    groove(Electro, ["X.....x...x...x.", "....X.......X...", "xxxxxxxxxxxxxxxx", "", "", "c..............."]),
    groove(DrumAndBass, ["X.........X.....", "....X.......X...", "..x...x...x...x.", "", "o.o.o.o.o.o.o.o.", ""]),
    groove(DrumAndBass, ["X..........x....", "....X.......X...", "x.xox.xox.xox.xo", "", "", "......a........."]),
    groove(
        DrumAndBass,
        ["X.........x.....X.....x...x.....", "....X.......X..o", "xoxoxoxoxoxoxoxo", "", "", "..b..........b.."],
    ),
    groove(
        HalfTimeDrumAndBass,
        ["X.........o.....", "........X.......", "o.x.o.x.o.x.o.x.", "", "", "....a.......a..."],
    ),
    groove(
        HalfTimeDrumAndBass,
        ["X..o............", "........X.....-.", "x...x...x...x...", "", "xoxoxoxoxoxoxoxo", ""],
    ),
    chopped(Jungle, ["X.x.......xx....", "....X..o.o..X..o", "o.x.o.x.o.x.o.x.", "", "", ""]),
    chopped(Jungle, ["X.....x...x.....", "....X..-.o..X-.-", "xox.xox.xox.xox.", "", "", "...........a...."]),
    groove(Dubstep, ["X...............", "........X.......", "..x...x...x..xx.", "", "", "a.......a..a...."]),
    groove(Dubstep, ["X.....o.........", "........X......-", "o..o..o.o..o..o.", "", "", "............b.b."]),
    groove(Dembow, ["X...X...X...X...", "...o..X....o..X.", "o.o.o.o.o.o.o.o.", "", "", "..............a."]),
    groove(
        AfroHouse,
        ["X...X...X...X...", "............o...", "..x...x...x...x.", "", "x-xox-xox-xox-xo", "a..b..a..b.a.b.."],
    ),
    groove(
        Disco,
        ["X...X...X...X...", "....X.......X...", "xoxoxoxoxoxoxoxo", "..x...x...x...x.", "", "a...b.a...b.a.b."],
    ),
    groove(Disco, ["X...X...X...X...", "....X.......X.--", "x.xox.xox.xox.xo", "......x.......x.", "", ""]),
    groove(HipHop, ["X.....x..x......", "....X.......X...", "x.x.x.x.x.x.x.x.", "", "", "..a............."]),
    groove(HipHop, ["X.......x.x.....", "....X.......X...", "x...x...x...x.x.", "", "o-o-o-o-o-o-o-o-", ""]),
    groove(Hardcore, ["X...X...X...X...", "", "..x...x...x...x.", "", "", "a.a..a.a..a.a..a"]),
];

/// For [`Kind::Syncopated`].
static BROKEN: [Groove; 14] = [
    groove(Breakbeat, ["X..x..x...x..x..", "....X..o....X.o.", "x.x.x.x.x.x.x.x.", "", "", ""]),
    chopped(Breakbeat, ["X.xx...x..x.....", "....X..o.o..X..o", "xox.xox.xox.xox.", "", "", "..............b."]),
    groove(Garage, ["X.....x....x....", "....X.......X...", "..x..xx...x..xx.", "", "", ".a....a..b......"]),
    groove(
        Garage,
        ["X.........x..x..x..x......x.....", "....X.......X...", "x..xx.x.x..xx.xo", "", "", "..b....a..b....a"],
    ),
    groove(HipHop, ["X..x..x...x.....", "....X.......X..o", "x.x.x.x.x.x.x.x.", "", "", ""]),
    groove(
        HipHop,
        ["X.x....x........x..x......x..x..", "....X.......X...", "x.xxx.x.x.xxx.xx", "", "", "...........a...."],
    ),
    groove(Dembow, ["X.....x.X.....x.", "...X..o....X..o.", "o.o.o.o.o.o.o.o.", "", "", "..a..a....a..a.."]),
    groove(Dembow, ["X..x....X..x....", "......X.......X.", "", "", "xoxoxoxoxoxoxoxo", "...a......b..a.."]),
    groove(
        AfroHouse,
        ["X..x..x...x.x...", "............o...", "..x...x...x...x.", "", "x-xox-xox-xox-xo", "a..a..b..a.a.b.."],
    ),
    groove(AfroHouse, ["X.....x...x.....", "....o..o....o...", "", "", "xooxxooxxooxxoox", "a.b..a.b..a..b.c"]),
    groove(Dubstep, ["X.....x....x....", "........X.......", "..x..x..x..x..x.", "", "", "a.....a......b.."]),
    groove(
        Dubstep,
        ["X..x..x...........x..x..........", "........X......o", "x.x.x.x.x.x.x.x.", "", "", "..............c."],
    ),
    groove(Electro, ["X..x...x..x...x.", "....X.......X...", "xxoxxxoxxxoxxxox", "", "", "...b..b..b..b..."]),
    groove(Electro, ["X.x...x....x....", "....X.......X.x.", "o.x.o.x.o.x.o.x.", "", "", "c.....a.....a..."]),
];

static FILLS: [Fill; 6] = [
    ["================", "================", "================"],
    ["==============..", "========..x.x.xx", "========........"],
    ["============....", "================", "==========aabbcc"],
    ["========x..x..x.", "============..x.", "================"],
    ["================", "========o.o.x.xX", "================"],
    ["============....", "============....", "============c..."],
];

fn on(role: Role, r: &mut Dice) -> Layers {
    let mut maybe = |part: f64, volume: f64| if r.chance(part) { volume } else { 0.0 };
    let all = Layers {
        kick: 1.0,
        snare: 1.0,
        hat: 1.0,
        open: 1.0,
        ride: maybe(0.15, 1.0),
        shake: 1.0,
        perc: 1.0,
        bass: 1.0,
        chords: 1.0,
        pad: maybe(0.35, 0.8),
        lead: maybe(0.4, 0.8),
        voice: maybe(0.75, 1.0),
    };
    match role {
        // A song begins with its chords, or with a few of the drums.
        Role::Intro => Layers {
            kick: maybe(0.6, 1.0),
            snare: 0.0,
            hat: maybe(0.7, 0.8),
            shake: 1.0,
            perc: maybe(0.7, 1.0),
            bass: maybe(0.3, 0.9),
            chords: maybe(0.7, 0.9),
            pad: maybe(0.3, 0.8),
            ..Layers::NONE
        },
        // A verse.
        Role::Groove => Layers { open: 0.0, ride: 0.0, lead: 0.0, chords: 0.7, pad: 0.0, ..all },
        // A bridge often keeps a few drums.
        Role::Break => Layers {
            hat: maybe(0.5, 0.7),
            shake: maybe(0.5, 0.8),
            snare: maybe(0.3, 0.6),
            bass: maybe(0.4, 0.8),
            chords: 1.0,
            pad: maybe(0.6, 1.0),
            voice: maybe(0.8, 1.0),
            ..Layers::NONE
        },
        Role::Build => Layers { kick: 1.0, snare: maybe(0.5, 0.8), hat: 1.0, perc: 1.0, chords: 1.0, ..Layers::NONE },
        Role::Drop => all,
        Role::Outro => Layers { voice: 0.0, lead: maybe(0.4, 0.8), chords: maybe(0.6, 0.8), ..all },
    }
}

fn order(r: &mut Dice, eights: usize) -> Vec<Section> {
    use Role::*;
    let orders: [&[Role]; 8] = [
        &[Groove, Drop, Break, Drop],
        &[Intro, Groove, Drop, Drop],
        &[Intro, Groove, Drop, Groove, Drop],
        &[Drop, Groove, Drop, Break, Drop, Outro],
        &[Intro, Groove, Build, Drop, Groove, Drop],
        &[Intro, Groove, Drop, Groove, Drop, Break, Drop],
        &[Groove, Build, Drop, Break, Groove, Drop, Outro],
        &[Intro, Groove, Build, Drop, Groove, Break, Build, Drop, Outro],
    ];
    stretch(r, eights, &orders, on)
}

fn dress(plan: &mut Plan, r: &mut Dice) {
    plan.levels = Layers {
        kick: 0.85,
        snare: r.between(0.35, 0.75),
        hat: r.between(0.06, 0.2),
        open: r.between(0.08, 0.22),
        ride: r.between(0.05, 0.1),
        shake: r.between(0.05, 0.16),
        perc: r.between(0.15, 0.38),
        bass: r.between(0.22, 0.5),
        chords: r.between(0.07, 0.18),
        pad: r.between(0.04, 0.12),
        lead: r.between(0.07, 0.16),
        voice: r.between(0.15, 0.36),
    };
    plan.swing = match plan.genre {
        House | DeepHouse | Garage => r.between(0.5, 0.64),
        HipHop | Breakbeat => r.between(0.5, 0.62),
        Minimal | AfroHouse => r.between(0.5, 0.56),
        _ => 0.5,
    };
    if matches!(plan.genre, Disco | HipHop | AfroHouse) {
        plan.loose_ms = r.between(0.0, 2.0);
    }
    plan.ride = r.pick(&["..x...x...x...x.", "x.xxx.xxx.xxx.xx", "x...x...x...x..."]);
    plan.bass = match plan.genre {
        Disco => Line {
            steps: r.pick(&["0.0.0.0.0.0.0.0.", "0..0..0..70.7.a.", "0...7...0..0.35."]),
            gate: r.between(0.9, 2.0),
        },
        Techno | Hardcore | Trance => Line {
            steps: r.pick(&["0.00.0.00.0.0.0.", "..00..0...00..3.", "0000000000000000"]),
            gate: r.between(0.7, 1.3),
        },
        House | DeepHouse | Minimal | AfroHouse => Line {
            steps: r.pick(&["0.....0...0..3..", "0..0...0..5..3..", "...0..0....0..7."]),
            gate: r.between(1.0, 3.5),
        },
        DrumAndBass | HalfTimeDrumAndBass | Jungle | Dubstep => Line {
            steps: r.pick(&["0..0......5.....", "0...............0.....3...5.....", "0.......7.......3......."]),
            gate: 10.0,
        },
        _ => Line {
            steps: r.pick(&["0.....0..0......", "0..3..0.......5.", "0.0......0.7...."]),
            gate: r.between(1.5, 6.0),
        },
    };
    plan.bass_timbre = Timbre {
        variant: match plan.genre {
            DrumAndBass | Dubstep | HalfTimeDrumAndBass | Jungle => r.pick(&[2, 2, 0]),
            Techno | Hardcore | Electro => 1,
            _ => r.pick(&[0, 0, 3]),
        },
        bright: r.unit(),
        decay: r.between(0.06, 0.4),
    };
    plan.chords =
        r.pick(&["x.....x...x.....", "x.......x.......", "..x.x...x..x....", "x..x.......x..x.", "....x.......x..."]);
    plan.stab = Timbre { variant: r.below(3), bright: r.unit(), decay: r.between(0.15, 0.6) };
    plan.roots = r.pick(&[&[0, 5][..], &[0, -5, -4, 1], &[0, 3, 5, -2], &[0, 0, 0, -1], &[0, 7, -3, 5]]);
    plan.pad = Timbre { variant: r.below(2), bright: r.unit(), decay: 0.0 };
    plan.lead_timbre = Timbre { variant: r.below(2), bright: r.unit(), decay: r.between(0.15, 0.6) };
    plan.voice = Timbre { variant: r.below(4), bright: r.unit(), decay: 0.0 };
    plan.pluck = Timbre { variant: r.below(3), bright: r.unit(), decay: r.times(0.03, 0.35) };
}

fn harden(kind: Kind, plan: &mut Plan, r: &mut Dice) {
    match kind {
        Kind::Easy | Kind::DrumAndBass | Kind::Syncopated => {}
        Kind::PluckedBass => {
            // A melody that moves around the "and" of the beats.
            let steps = r.pick(&[
                "..0...7...0...a.",
                "..0..70...3..70.",
                ".03..03..05..07.",
                "..0...0..30..50.0.0...0...3...0.",
                "..00...0..00...3",
                "...00.0....00.7.",
                "..7...7...7...7.",
            ]);
            let ratio = r.times(0.55, 1.9);
            let late_ms = if r.chance(0.4) { r.between(-6.0, 16.0) } else { 0.0 };
            let what = if r.chance(0.2) { What::Chord } else { What::Pluck };
            let line = Line { steps, gate: r.between(0.8, 2.5) };
            let octaves = r.pick(&[0, 1, 1, 2]);
            plan.between = vec![Between { what, line, ratio, late_ms, alone: r.chance(0.6), octaves }];
            let mut about = format!("{what:?} {steps} {ratio:.2} times the kick");
            if late_ms != 0.0 {
                about += &format!(", {late_ms:+.0} ms beside its place");
            }
            plan.levels.bass *= r.pick(&[0.0, 0.0, 0.6]);
            if r.chance(0.35) {
                plan.levels.kick *= r.between(0.5, 0.75);
                about += ", a soft kick";
            }
            plan.note(&about);
        }
        Kind::Cut => cut(plan, r),
        Kind::Missing => missing(plan, r),
        Kind::SoftIntro => soft(plan, r),
        Kind::FirstBeat => first_beat(plan, r),
        Kind::HalfBeat => {
            let (what, ratio, about) = match plan.seed % 3 {
                0 => (What::Chord, r.between(0.5, 1.4), "loud organ or piano chords"),
                1 => (What::Snare, r.between(0.25, 0.9), "snares"),
                _ => (What::OpenHat, r.between(0.12, 0.5), "loud hats"),
            };
            let steps = r.pick(&["..0...0...0...0.", "..0...0...0...0.", "..00..0...00..0.", "..0...0..00...0."]);
            let line = Line { steps, gate: r.between(0.8, 2.0) };
            plan.between = vec![Between { what, line, ratio, late_ms: 0.0, alone: true, octaves: 1 }];
            // The hats and the bass don't help either.
            if r.chance(0.5) {
                plan.levels.hat *= 0.3;
                plan.bass = Line { steps: "..0...0...3...0.", gate: 1.8 };
            }
            plan.note(&format!("{about} halfway between the beats, {ratio:.2} times the kick"));
        }
    }
}

fn cut(plan: &mut Plan, r: &mut Dice) {
    let beats = plan.beats() as f64;
    // Anywhere: a person who shortens a song listens to the words, and not to the bars.
    let mut place = |from: f64, to: f64| r.between(from, to) * beats;
    let (at, second) = (place(0.17, 0.5), place(0.6, 0.8));
    // Halves would still fit a grid at double speed when the tempo is slow.
    let far = |part: f64| plan.bpm > 95.0 || (part - 0.5).abs() > 0.12;
    match plan.seed % 7 {
        0..3 => {
            let part = loop {
                let some = [1.0 / 3.0, 2.0 / 3.0, 0.5, r.between(0.13, 0.87), r.between(0.13, 0.87)];
                let part = r.pick(&some);
                if far(part) {
                    break part;
                }
            };
            let long = part + r.pick(&[0, 2, 8, 15, 31]) as f64;
            let edit = if r.chance(0.5) { Edit::Repeat(at, at + long) } else { Edit::Remove(at, at + long) };
            plan.edits = vec![edit];
            let mut about = format!("one edit of {long:.2} beats at beat {at:.1}");
            if r.chance(0.35) {
                plan.edits.push(Edit::Remove(second, second + 1.0 + r.between(0.15, 0.35)));
                about += &format!(", and a second one at beat {second:.1}");
            }
            plan.note(&about);
        }
        3 | 4 => {
            let long = f64::from(r.pick(&[1, 2, 3, 6, 9, 10]));
            // On a beat, or a little before each one, as people cut.
            let at = at.round() - r.pick(&[0.0, 0.0, 0.05, 0.5]);
            let again = r.chance(0.5);
            plan.edits = vec![if again { Edit::Repeat(at, at + long) } else { Edit::Remove(at, at + long) }];
            let word = if again { "again" } else { "gone" };
            plan.note(&format!("{long} whole beats {word} at beat {at:.1}, so the bars move"));
        }
        5 => {
            // Another tempo at the start, or in the middle.
            let borders = plan.borders();
            let (from, to) = if r.chance(0.5) {
                (0, borders[1])
            } else {
                (borders[borders.len() / 2], borders[borders.len() / 2 + 1])
            };
            let some = [r.between(0.88, 0.98), r.between(1.02, 1.12), 0.75, 1.25];
            let times = r.pick(&some);
            plan.change = Some(Change { from, to, times, ramp: r.pick(&[0, 16]) });
            plan.note(&format!("{:.1} from beat {from} to {to}", plan.bpm * times));
        }
        _ => {
            let (much, waves) = (r.between(0.004, 0.012), r.between(0.8, 2.0));
            plan.drift = Some(Drift { much, waves });
            plan.note(&format!("a record player that swings by {:.2}%", much * 100.0));
        }
    }
}

fn missing(plan: &mut Plan, r: &mut Dice) {
    // A part of the song, and never more than a minute of it.
    let most = (60.0 / (240.0 / plan.bpm)) as usize;
    let bars = r.pick(&[8, 12, 16, 20, 32]).min(most / 4 * 4);
    let middle = r.pick(&[1, plan.sections.len() / 2, plan.sections.len() - 1]);
    let song = Layers { chords: 1.0, voice: 1.0, bass: r.pick(&[0.0, 0.8]), ..Layers::NONE };
    match plan.seed % 5 {
        0 => {
            plan.sections[middle] = Section::new(Role::Break, bars, song);
            plan.note(&format!("{} beats of a song without drums", 4 * bars));
        }
        1 => {
            // Two breakdowns.
            let end = plan.sections.len();
            let pad = Layers { pad: 1.2, lead: 1.0, ..Layers::NONE };
            plan.sections[1] = Section::new(Role::Break, 8, pad);
            plan.sections[end - 2] = Section::new(Role::Break, bars, pad);
            plan.note(&format!("two parts without drums, 32 and {} beats", 4 * bars));
        }
        2 => {
            let middle = middle.min(plan.sections.len() - 1);
            plan.sections.insert(middle, Section::new(Role::Break, r.pick(&[1, 2, 6]), Layers::NONE));
            plan.sections[middle].role = Role::Break;
            plan.note(&format!("{} beats of silence", 4 * plan.sections[middle].bars));
        }
        3 => {
            // The drums end, and the song goes on to its end.
            let from = plan.sections.len() / 2;
            for s in &mut plan.sections[from..] {
                s.on = Layers { voice: 1.0, chords: 1.0, ..s.on.no_drums() };
            }
            plan.note("no drums at all in the second half");
        }
        _ => {
            let voice = Layers { voice: 1.4, ..Layers::NONE };
            plan.sections[0] = Section::new(Role::Break, 8, voice);
            plan.sections[middle] = Section::new(Role::Break, bars, voice);
            plan.note(&format!("only a voice for 32 beats at the start, and for {} later", 4 * bars));
        }
    }
}

fn soft(plan: &mut Plan, r: &mut Dice) {
    match plan.seed % 4 {
        0 => {
            plan.sections[0].on = Layers { chords: 1.0, voice: 1.0, pad: 0.7, ..Layers::NONE };
            plan.sections[1].on = Layers { hat: 0.7, bass: 1.0, chords: 1.0, voice: 1.0, ..Layers::NONE };
            let beats = 4 * (plan.sections[0].bars + plan.sections[1].bars);
            plan.note(&format!("a song that has no kick for {beats} beats"));
        }
        1 => {
            // Louder over a third of the track.
            let third = (plan.sections.len() / 3).max(1);
            for (i, s) in plan.sections[..=third].iter_mut().enumerate() {
                let parts = third as f64 + 1.0;
                s.rise = (0.03 + i as f64 / parts, 0.03 + (i + 1) as f64 / parts);
                s.on.kick = 1.0;
                s.on.chords = 1.0;
            }
            plan.note("a slow fade in");
        }
        2 => {
            for s in &mut plan.sections {
                if s.role != Role::Drop {
                    s.dull = (r.between(150.0, 500.0), r.between(150.0, 900.0));
                }
            }
            plan.note("dull drums outside the hooks");
        }
        _ => {
            plan.levels.kick *= r.between(0.3, 0.5);
            plan.levels.snare *= 0.5;
            plan.levels.chords *= 2.0;
            plan.levels.voice *= 1.5;
            for s in &mut plan.sections {
                s.on.voice = 1.0;
                s.on.chords = 1.0;
            }
            plan.note("soft drums behind a song");
        }
    }
}

fn first_beat(plan: &mut Plan, r: &mut Dice) {
    match plan.seed % 5 {
        0 => {
            (plan.trim, plan.pickup) = (0.0, r.pick(&[1, 1, 2, 3]));
            plan.push = r.pick(&[0, 2]);
            plan.note(&format!("{} beats before the first bar", plan.pickup));
        }
        1 => {
            for s in &mut plan.sections {
                if r.chance(0.6) {
                    s.bars = s.bars + r.pick(&[1, 3]) - 2;
                }
            }
            plan.note("sections with an odd number of bars");
        }
        2 => {
            plan.push = r.pick(&[1, 2, 4]);
            plan.bass_turn = 4 - plan.push.div_ceil(4);
            plan.note(&format!(
                "chords that change {} sixteenths early, and a bass that starts a beat early",
                plan.push
            ));
        }
        3 => {
            // Two bars of the song are too short.
            let end = plan.sections.len();
            for i in [end / 3, 2 * end / 3] {
                plan.sections[i].last = 2;
            }
            plan.note("two bars of 2 beats");
        }
        _ => {
            plan.no_one = true;
            plan.note("no kick on the first beat of the bar");
        }
    }
}

fn kit(r: &mut Dice, genre: Genre, rate: f64) -> Kit {
    let hands = matches!(genre, House | DeepHouse | Disco | Minimal | Garage) && r.chance(0.6);
    let snare = if hands { claps(r, rate) } else { snare(r, rate) };
    let ghost = snare.iter().map(|x| 0.8 * x).collect();
    let perc = [r.between(150.0, 240.0), r.between(260.0, 480.0), r.between(700.0, 1600.0)];
    let (short, long) = (r.between(0.01, 0.04), r.between(0.05, 0.18));
    Kit {
        kick: kick(r, genre, rate),
        snare,
        ghost,
        hat: cymbal(r, rate, short, 8200.0),
        open: cymbal(r, rate, long, 7000.0),
        ride: cymbal(r, rate, 0.3, 4200.0),
        shake: beads(r, rate),
        perc: perc.map(|hz| wood(r, rate, hz)),
        crash: cymbal(r, rate, 0.9, 2800.0),
    }
}

fn kick(r: &mut Dice, genre: Genre, rate: f64) -> Sound {
    let family = match genre {
        Techno | Hardcore => r.pick(&["rumble", "fm", "fm"]),
        HipHop | Dembow | Dubstep => r.pick(&["boom", "skin", "struck"]),
        Disco | Breakbeat | Jungle | DrumAndBass | HalfTimeDrumAndBass => r.pick(&["skin", "skin", "struck"]),
        DeepHouse | Minimal | AfroHouse => r.pick(&["round", "struck", "boom"]),
        _ => r.pick(&["struck", "fm", "round", "skin"]),
    };
    let low = r.between(43.0, 62.0);
    let tick = r.between(1800.0, 4200.0);
    let click = r.between(0.05, 0.25);
    let mut filter = Filter::default();
    full(match family {
        // A short push into something that rings, and that gets lower while it does.
        "struck" => {
            let (push, much) = (r.between(0.001, 0.003), r.between(1.0, 3.0));
            sound(rate, 0.45, |t| {
                filter.set(low * (1.0 + much * (-t / 0.018).exp()), 9.0, rate);
                let x = if t < push { (PI * t / push).sin() } else { 0.0 };
                let click = click * 0.05 * (TAU * tick * t).sin() * (-t / 0.002).exp();
                filter.band(x) + click
            })
        }
        "fm" | "rumble" => {
            let (much, long) = (r.between(2.0, 6.0), r.between(0.09, 0.2));
            let mut dust = Filter::new(90.0, 2.0, rate);
            let rumble = if family == "rumble" { r.between(0.3, 0.6) } else { 0.0 };
            sound(rate, 0.6, |t| {
                let bend = much * (-t / 0.02).exp() * (TAU * 1.5 * low * t).sin();
                let body = (TAU * low * t + bend).sin() * (-t / long).exp();
                let late = ((t - 0.05) / 0.05).clamp(0.0, 1.0) * (-t / 0.15).exp();
                (1.5 * body).tanh() + rumble * late * 4.0 * dust.low(r.noise())
            })
        }
        // It holds its volume, and then it stops.
        "boom" => {
            let hold = r.between(0.15, 0.4);
            let mut turn = 0.0;
            sound(rate, hold + 0.15, |t| {
                let volume = ((hold + 0.14 - t) / 0.14).clamp(0.0, 1.0).powi(2);
                turn += low * 0.9 * (1.0 + 1.6 * (-t / 0.025).exp()) / rate;
                let x = (TAU * turn).sin();
                let click = click * (TAU * tick * t).sin() * (-t / 0.0015).exp();
                (x + 0.12 * x * x * x + click) * volume * (t / 0.0008).min(1.0)
            })
        }
        // A drum skin: its tones don't fit together, and the beater is a thump.
        "skin" => {
            let long = r.between(0.05, 0.12);
            filter.set(1800.0, 0.8, rate);
            let modes = [(1.0, 1.0, 1.0), (1.59, 0.5, 0.5), (2.14, 0.3, 0.35), (2.65, 0.2, 0.25)];
            sound(rate, 0.4, |t| {
                let skin = |(times, volume, part): (f64, f64, f64)| {
                    let turns = 1.25 * low * times * (t + 0.006 * (1.0 - (-t / 0.012).exp()));
                    volume * (TAU * turns).sin() * (-t / (long * part)).exp()
                };
                let beater = 3.0 * click * filter.low(r.noise()) * (-t / 0.005).exp();
                (modes.into_iter().map(skin).sum::<f64>() + beater) * (t / 0.0006).min(1.0)
            })
        }
        _ => {
            let rise = r.between(0.003, 0.0075);
            sound(rate, 0.5, |t| {
                let volume = if t < rise { 0.5 - 0.5 * (PI * t / rise).cos() } else { 1.0 };
                let turns = low * (t + 0.012 * (1.0 - (-t / 0.03).exp()));
                (TAU * turns).sin() * volume * (-t / 0.13).exp()
            })
        }
    })
}

/// A skin that rings, and wires below it that answer a little later.
fn snare(r: &mut Dice, rate: f64) -> Sound {
    let (hz, long) = (r.between(175.0, 260.0), r.between(0.04, 0.13));
    let mut wires =
        [Filter::new(r.between(1800.0, 3000.0), 1.0, rate), Filter::new(r.between(4500.0, 7000.0), 0.9, rate)];
    full(sound(rate, 0.05 + 4.0 * long, |t| {
        let skin: f64 = [(1.0, 0.05), (1.48, 0.03), (2.3, 0.018)]
            .into_iter()
            .map(|(times, long)| (TAU * hz * times * t).sin() * (-t / long).exp())
            .sum();
        let noise = r.noise();
        let wires = wires[0].band(noise) + wires[1].band(noise);
        0.4 * skin * (t / 0.0003).min(1.0) + wires * (0.4 + 0.6 * (t / 0.004).min(1.0)) * (-t / long).exp()
    }))
}

/// A dozen people who clap nearly together. The first one is on the beat.
fn claps(r: &mut Dice, rate: f64) -> Sound {
    let mut all = Vec::new();
    for hand in 0..12 {
        let at = if hand < 3 { 0.0 } else { r.unit().powi(2) * 0.022 };
        let mut filter = Filter::new(r.between(900.0, 2400.0), 2.5, rate);
        let long = r.between(0.008, 0.05);
        let one = sound(rate, 0.25, |t| {
            let t = t - at;
            if t < 0.0 { 0.0 } else { filter.band(r.noise()) * (-t / long).exp() }
        });
        all = layer(all, &one, r.between(0.5, 1.0));
    }
    full(all)
}

/// Many tones that don't fit together, each with its own length, and very little noise.
fn cymbal(r: &mut Dice, rate: f64, long: f64, above: f64) -> Sound {
    let mut tones: Vec<(Ring, f64)> = (0..10)
        .map(|_| (Ring::new(r.times(above * 0.6, 15_000.0), rate, r.unit()), long * r.between(0.4, 1.3)))
        .collect();
    let mut filter = Filter::new(above, 0.7, rate);
    full(sound(rate, (5.0 * long).min(2.5), |t| {
        let ring = tones.iter_mut().map(|(w, long)| w.next() * (-t / *long).exp()).sum::<f64>();
        filter.high(0.25 * ring + 0.5 * r.noise() * (-t / (0.6 * long)).exp())
    }))
}

/// Beads that hit the shell one after the other.
fn beads(r: &mut Dice, rate: f64) -> Sound {
    let mut filter = Filter::new(r.between(4500.0, 7500.0), 3.0, rate);
    full(sound(rate, 0.08, |t| {
        let many = (PI * t / 0.08).sin();
        filter.band(if r.chance(0.12 * many) { r.noise() } else { 0.0 })
    }))
}

fn wood(r: &mut Dice, rate: f64, hz: f64) -> Sound {
    let mut body = [Filter::new(hz, 14.0, rate), Filter::new(hz * r.between(1.5, 2.7), 10.0, rate)];
    full(sound(rate, 0.3, |t| {
        let push = if t < 0.0012 { 1.0 - t / 0.0012 } else { 0.0 };
        body[0].band(push) + 0.6 * body[1].band(push)
    }))
}

fn note(tone: Tone, timbre: Timbre, hz: f64, seconds: f64, rate: f64, r: &mut Dice) -> Sound {
    let Timbre { variant, bright, decay } = timbre;
    let mut filter = Filter::default();
    let mut count = 0;
    let mut each = move || {
        count += 1;
        count % 16 == 1
    };
    let mut wave = Wave::new(hz, rate, 0.0);
    let sine = |times: f64, t: f64| (TAU * hz * times * t).sin();
    match tone {
        Tone::Bass => full(sound(rate, seconds, |t| {
            let start = (t / 0.004).min(1.0);
            match variant {
                0 => (TAU * hz * t + (0.5 + 3.0 * bright) * (-t / decay).exp() * sine(2.0, t)).sin() * start,
                // An acid line.
                1 => {
                    if each() {
                        filter.set(120.0 + (400.0 + 2200.0 * bright) * (-t / decay).exp(), 5.0, rate);
                    }
                    (1.2 * filter.low(wave.saw())).tanh() * start
                }
                // A filter that opens and closes.
                2 => {
                    if each() {
                        let open = 0.5 - 0.5 * (TAU * (2.0 + 6.0 * bright) * t).cos();
                        filter.set(90.0 + 900.0 * open * open, 2.0, rate);
                    }
                    (filter.low(wave.square(0.45)) + 0.7 * sine(1.0, t)) * start
                }
                _ => (sine(1.0, t) + 0.6 * sine(2.0, t) + 0.3 * sine(3.0, t)) * start,
            }
        })),
        Tone::Pluck => full(match variant {
            // A string: a bit of noise that goes round, and gets duller each time.
            0 => {
                let long = (rate / hz).max(2.0) as usize;
                let mut string: Vec<f64> = (0..long).map(|_| r.noise()).collect();
                let soft = 0.5 + 0.4 * bright;
                for _ in 0..2 {
                    for i in 1..long {
                        string[i] = soft * string[i] + (1.0 - soft) * string[i - 1];
                    }
                }
                let keep = (-1.0 / (hz * (2.0 * decay))).exp();
                let mut at = 0;
                sound(rate, seconds, |_| {
                    let next = (at + 1) % long;
                    let x = string[at];
                    string[at] = keep * 0.5 * (x + string[next]);
                    at = next;
                    x
                })
            }
            // A log drum: a round tone that slides down, and barks.
            1 => {
                let slide = r.between(0.15, 0.5);
                sound(rate, seconds, |t| {
                    let turns = hz * (t + slide * 0.03 * (1.0 - (-t / 0.03).exp()));
                    let bark = 1.0 + 3.0 * bright * (-t / 0.02).exp();
                    (bark * (TAU * turns).sin()).tanh() * (-t / (1.5 * decay)).exp() * (t / 0.0015).min(1.0)
                })
            }
            _ => sound(rate, seconds, |t| {
                let slap = (2.0 + 6.0 * bright) * (-t / (0.3 * decay)).exp();
                (TAU * hz * t + slap * sine(3.0, t)).sin() * (-t / decay).exp() * (t / 0.0004).min(1.0)
            }),
        }),
        Tone::Stab => full(sound(rate, seconds, |t| match variant {
            // An electric piano.
            0 => {
                let bell = 0.6 * bright * (-t / 0.08).exp() * sine(14.0, t);
                (TAU * hz * t + (0.8 + bright) * (-t / 0.2).exp() * sine(1.0, t) + bell).sin()
                    * (-t / decay).exp()
                    * (t / 0.0015).min(1.0)
            }
            1 => {
                let pipes = [(0.5, 0.6), (1.0, 1.0), (1.5, 0.5), (2.0, 0.6), (3.0, 0.3), (4.0, 0.25 * bright)];
                let key = 0.3 * (-t / 0.004).exp() * sine(9.0, t);
                (pipes.iter().map(|(times, v)| v * sine(*times, t)).sum::<f64>() + key) * (t / 0.003).min(1.0)
            }
            // Brass needs time to open.
            _ => {
                if each() {
                    filter.set(300.0 + (800.0 + 2500.0 * bright) * (t / 0.04).min(1.0), 0.9, rate);
                }
                filter.low(wave.saw()) * (t / 0.012).min(1.0) * (-t / (2.0 * decay)).exp()
            }
        })),
        Tone::Pad => {
            // Many voices, or strings with breath.
            let start = r.between(0.2, 0.8);
            let mut voices: Vec<(Ring, f64)> = (1..=4)
                .flat_map(|n| [0.996, 1.003].map(|x| (f64::from(n) * x, 1.0 / f64::from(n))))
                .map(|(times, v)| (Ring::new(hz * times, rate, r.unit()), v))
                .collect();
            filter.set(hz * 3.0, 2.0, rate);
            let air = if variant == 0 { 0.05 } else { 0.4 * bright };
            full(sound(rate, seconds, |t| {
                let volume = (t / start).min(1.0) * ((seconds - t) / 0.3).min(1.0);
                let sum = voices.iter_mut().map(|(w, v)| *v * w.next()).sum::<f64>();
                (sum + air * filter.band(r.noise()) * 4.0) * volume
            }))
        }
        Tone::Lead => full(sound(rate, seconds + 0.3, |t| {
            if variant == 0 {
                (TAU * hz * t + (1.0 + 2.0 * bright) * (-t / 0.15).exp() * sine(3.5, t)).sin() * (-t / decay).exp()
            } else {
                // A flute.
                let end = ((seconds + 0.05 - t) / 0.05).clamp(0.0, 1.0);
                (sine(1.0, t) + 0.25 * sine(2.0, t) + 0.1 * r.noise()) * (t / 0.03).min(1.0) * end
            }
        })),
        Tone::Voice => {
            // Each push of the throat starts three short tones, the ones of a vowel.
            let vowel =
                [[800.0, 1150.0, 2900.0], [350.0, 2000.0, 2800.0], [500.0, 850.0, 2700.0], [600.0, 1700.0, 2450.0]];
            let vowel = vowel[variant];
            let mut out = vec![0.0; (seconds * rate) as usize];
            let mut t = 0.0;
            let rise = r.between(0.02, 0.09);
            while t < seconds {
                let volume = (t / rise).min(1.0) * ((seconds - t) / 0.08).clamp(0.0, 1.0);
                let grain = sound(rate, 0.012, |s| {
                    let tones = [(1.0, 0.004), (0.5, 0.003), (0.25, 0.002)];
                    let voice =
                        vowel.iter().zip(tones).map(|(f, (v, long))| v * (TAU * f * s).sin() * (-s / long).exp());
                    voice.sum::<f64>() + 0.05 * r.noise()
                });
                add_one(&mut out, &grain, (t * rate) as usize, volume);
                let bend = 1.0 + 0.015 * (TAU * 5.8 * t).sin() - 0.06 * (-t / 0.05).exp();
                t += 1.0 / (hz * bend * r.between(0.995, 1.005));
            }
            full(out)
        }
    }
}

fn master(buses: Buses, rate: f64, r: &mut Dice) -> Vec<Frame> {
    let Buses { kick, mut drums, mut music, air, send, .. } = buses;
    // A compressor on the music listens to the kick.
    if r.chance(0.7) {
        let set = mix::Squeeze {
            fast: r.between(0.001, 0.006),
            slow: r.between(0.06, 0.25),
            above: r.between(0.08, 0.3) as f32,
            ratio: r.pick(&[2.0, 4.0, 10.0]),
        };
        mix::squeeze(&mut music, |i, _| kick[i], set, rate);
    }
    // The drums stand in a small room.
    for (to, kick) in drums.iter_mut().zip(&kick) {
        *to = to.map(|x| x + kick);
    }
    drop(kick);
    if r.chance(0.7) {
        mix::room(&mut drums, r.between(0.05, 0.22) as f32, rate);
    }
    for ((to, music), air) in drums.iter_mut().zip(&music).zip(&air) {
        *to = [0, 1].map(|s| to[s] + music[s] + air[s]);
    }
    drop((music, air));
    if r.chance(0.7) {
        mix::plate(&mut drums, &send, r.between(0.75, 0.93) as f32, r.between(0.1, 0.4) as f32, rate);
    } else {
        mix::echo(&mut drums, &send, r.between(0.18, 0.42), 0.45, r.between(0.15, 0.4) as f32, rate);
    }
    drop(send);
    mix::tilt(&mut drums, r.between(0.6, 1.6) as f32, rate);
    let level = loud(&drums, rate);
    if r.chance(0.8) {
        // The whole mix moves together.
        let set = mix::Squeeze {
            fast: r.between(0.005, 0.03),
            slow: r.between(0.08, 0.3),
            above: level * r.between(0.25, 0.6) as f32,
            ratio: r.pick(&[1.5, 2.0, 4.0]),
        };
        mix::squeeze(&mut drums, |_, f| 0.5 * (f[0] + f[1]), set, rate);
    }
    let top = r.pick(&[0.99, 0.97, 0.89, 0.8, 0.5]);
    let push = top * r.pick(&[0.7, 1.0, 1.4, 2.0]) / loud(&drums, rate);
    drums.iter_mut().for_each(|f| *f = f.map(|x| x * push));
    let crackles = if r.chance(0.2) { r.between(2.0, 15.0) } else { 0.0 };
    mix::dirt(&mut drums, r.pick(&[0.0, 0.0006, 0.003]), crackles, rate, r);
    mix::limit(&mut drums, top, r.between(0.03, 0.2), rate);
    drums
}
