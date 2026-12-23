//! The world that the builders may look at: club music from drum machines and analog synthesizers.
//!
//! | | This world | [`super::held_out`] |
//! |---|---|---|
//! | Kicks | A falling sine with a click, as in the 909 and the 808 | Struck resonators, FM, drum skins, a rumble |
//! | Snares, claps | A tone and noise. Four quick bursts | Ringing modes and wires. A dozen hands |
//! | Bass | Saws and squares through a filter | FM, a ringing filter, a wobble, an organ |
//! | Between the kicks | Short saws, squares, toms | Plucked strings, log drums, FM slaps |
//! | Chords, pads, tunes, voice | Detuned saws, three formants | Electric piano, organ, choir, bells, a voice of grains |
//! | Arrangement | A DJ intro with drums, a break, a drop, a DJ outro | Songs: verses, hooks, odd numbers of bars |
//! | Mix | A fixed duck after each kick, a hall, soft clipping | Compressors that listen, a plate, a room, a limiter, hiss, crackle |
//!
//! The patterns, the tempo ranges, and the ways to be hard are different too.
use super::Kind;
use super::mix;
use super::plan::Genre::*;
use super::plan::*;
use super::tools::*;
use deck_core::Frame;
use std::f64::consts::TAU;

pub static WORLD: World =
    World { genres, tempo, grooves: &GROOVES, broken: &BROKEN, fills: &FILLS, order, dress, harden, kit, note, master };

fn genres(kind: Kind) -> &'static [Genre] {
    match kind {
        Kind::Easy => &[
            House,
            Techno,
            DrumAndBass,
            HipHop,
            Trance,
            Garage,
            Disco,
            Dembow,
            DeepHouse,
            Breakbeat,
            Minimal,
            Dubstep,
            Electro,
            AfroHouse,
            Hardcore,
            Jungle,
        ],
        Kind::PluckedBass => &[House, Techno, Trance, Minimal, DeepHouse, Disco, Electro, Hardcore],
        Kind::Cut => &[House, Techno, Breakbeat, Trance, HipHop, DrumAndBass, Disco, DeepHouse, Dembow],
        Kind::Missing => &[Trance, House, Techno, DrumAndBass, DeepHouse, HipHop, Disco, Dubstep],
        Kind::DrumAndBass => &[DrumAndBass, DrumAndBass, Jungle, HalfTimeDrumAndBass],
        Kind::Syncopated => &[Garage, Breakbeat, Dembow, Dubstep, HipHop, Electro, Techno],
        Kind::SoftIntro => &[DeepHouse, Trance, House, Techno, Dubstep, AfroHouse, HipHop],
        Kind::FirstBeat => &[House, Techno, Garage, Trance, HipHop, Disco, Breakbeat],
        Kind::HalfBeat => &[House, Disco, Trance, Techno, DeepHouse, Hardcore, Garage],
    }
}

fn tempo(genre: Genre) -> (f64, f64) {
    match genre {
        House => (120.0, 128.0),
        DeepHouse => (118.0, 124.0),
        Techno => (128.0, 142.0),
        Minimal => (124.0, 130.0),
        Trance => (134.0, 142.0),
        Garage => (130.0, 136.0),
        Breakbeat => (112.0, 134.0),
        Electro => (124.0, 136.0),
        DrumAndBass => (171.0, 176.0),
        HalfTimeDrumAndBass => (168.0, 174.0),
        Jungle => (158.0, 170.0),
        Dubstep => (138.0, 142.0),
        Dembow => (90.0, 100.0),
        AfroHouse => (118.0, 124.0),
        Disco => (112.0, 124.0),
        HipHop => (82.0, 102.0),
        Hardcore => (150.0, 186.0),
    }
}

/// Kick, snare, closed hat, open hat, shaker, percussion.
static GROOVES: [Groove; 32] = [
    groove(
        House,
        ["X...X...X...X...", "....x.......x...", "x.o.x.o.x.o.x.o.", "..x...x...x...x.", "", "......a......b.."],
    ),
    groove(
        House,
        ["X...X...X...X..-", "....x.......x..-", "o-x-o-x-o-x-o-x-", "..o...o...o...o.", "xoxoxoxoxoxoxoxo", ""],
    ),
    groove(
        DeepHouse,
        [
            "X...X...X...X...",
            "....x..-....x...",
            "..x...x...x...x.",
            "..........o.....",
            "o-x-o-x-o-x-o-x-",
            "a..b..a...b.a...",
        ],
    ),
    groove(
        DeepHouse,
        ["X...X...X...X...", "....x.......x..o", "-.x--.x--.x--.x-", "..o...o...o...o.", "", "...c.....c..c..."],
    ),
    groove(Techno, ["X...X...X...X...", "", "..x...x...x...x.", "", "oxoxoxoxoxoxoxox", "...a..a....a..b."]),
    groove(
        Techno,
        ["X...X...X...X...", "....o.......o...", "xoxoxoxoxoxoxoxo", "..x...x...x...x.", "", "..........c....."],
    ),
    groove(Minimal, ["X...X...X...X...", "....o.......o...", "..x...x...x..-x.", "", "", "...a...b..a....c"]),
    groove(
        Minimal,
        [
            "X...X...X...X...",
            "............x...",
            "..o..-o..-o...o-",
            "......x.........",
            "o.o.o.o.o.o.o.o.",
            ".a....a..b......",
        ],
    ),
    groove(Trance, ["X...X...X...X...", "....x.......x...", "xoooxoooxoooxooo", "..x...x...x...x.", "", ""]),
    groove(
        Trance,
        ["X...X...X...X...", "....x.......x...", "x-o-x-o-x-o-x-o-", "..X...X...X...X.", "oxoxoxoxoxoxoxox", ""],
    ),
    groove(
        Garage,
        ["X.........X.....", "....x.......x...", "x.xox.x.x.xox.x.", "......o.......o.", "", "...a.......a..b."],
    ),
    groove(
        Garage,
        ["X...X...X...X...", "....x..-....x..-", "..xo..xo..xo..x.", "..x...x...x...x.", "", ".......a..b....."],
    ),
    groove(Breakbeat, ["X.x.......x.....", "....X.......X...", "x.x.x.x.x.x.x.x.", "..............o.", "", ""]),
    groove(
        Breakbeat,
        ["X.......x.x.....", "....X..-.-..X...", "x.x.x.x.x.x.x.x.", "......o.........", "o.o.o.o.o.o.o.o.", ""],
    ),
    groove(Electro, ["X.....x...x.....", "....X.......X...", "x.xxx.xxx.xxx.xx", "", "", "..a.......a..b.."]),
    groove(
        Electro,
        ["X.....x.x.......", "....X.......X...", "xoxoxoxoxoxoxoxo", "..............x.", "", "...........c..c."],
    ),
    groove(DrumAndBass, ["X.........x.....", "....X.......X...", "x.x.x.x.x.x.x.x.", "", "", ""]),
    groove(DrumAndBass, ["X.........x.....", "....X..-.-..X..-", "xoxoxoxoxoxoxoxo", "..............o.", "", ""]),
    groove(
        DrumAndBass,
        ["X.x.......x.....X.........xx....", "....X.......X...", "x.x.x.x.x.x.x.x.", "......o.........", "", ""],
    ),
    groove(
        HalfTimeDrumAndBass,
        ["X...............", "........X.......", "x..x..x.x..x..x.", "", "o.o.o.o.o.o.o.o.", ""],
    ),
    groove(
        HalfTimeDrumAndBass,
        ["X.....x.........", "........X......-", "x.x.x.x.x.x.x.x.", "............o...", "", "...a..a....b..b."],
    ),
    chopped(Jungle, ["X.x.......xx....", "....X..-.-..X..-", "x.x.x.x.x.x.x.x.", "", "", ""]),
    chopped(Jungle, ["X.x.......x.....", "....X..o.-o...X.", "x.x.x.x.x.x.x.x.", "..............o.", "", ""]),
    groove(Dubstep, ["X...............", "........X.......", "x..x..x.x..x..x.", "", "", "..............a."]),
    groove(Dubstep, ["X.........o.....", "........X.......", "x.x.x.x.x.x.x.x.", "......o.........", "", ""]),
    groove(Dembow, ["X...X...X...X...", "...x..x....x..x.", "x.x.x.x.x.x.x.x.", "", "", ""]),
    groove(
        AfroHouse,
        ["X...X...X...X...", "....o.......o...", "..x...x...x...x.", "", "xo-oxo-oxo-oxo-o", "a..a..b...a.b..c"],
    ),
    groove(Disco, ["X...X...X...X...", "....X.......X...", "x.o.x.o.x.o.x.o.", "..x...x...x...x.", "", ""]),
    groove(
        Disco,
        ["X...X...X...X...", "....X.......X..-", "xooxxooxxooxxoox", "..............x.", "", "..a..b..a..b..a."],
    ),
    groove(HipHop, ["X......x..x.....", "....X.......X...", "x.x.x.x.x.x.x.x.", "", "", ""]),
    groove(HipHop, ["X.x.......x.....", "....X.......X..-", "x.x.x.xxx.x.x.x.", "......o.........", "", ""]),
    groove(Hardcore, ["X...X...X...X...", "....o.......o...", "..x...x...x...x.", "..x...x...x...x.", "", ""]),
];

/// For [`Kind::Syncopated`].
static BROKEN: [Groove; 14] = [
    groove(
        Garage,
        ["X.........x.....", "....X.......X...", "..xo.xx...xo.xx.", "......x.........", "", "...a...b...a..b."],
    ),
    groove(
        Garage,
        ["X..x......x..x..X.....x...x.....", "....X.......X...", "x.xxx.x.x.xxx.x.", "..............o.", "", ""],
    ),
    groove(Breakbeat, ["X.x...x..xx.....", "....X..o.o..X..o", "x.x.x.x.x.x.x.x.", "..............x.", "", ""]),
    chopped(Breakbeat, ["X.x....x..x..x..", "....X..-.x..X...", "x.x.x.x.x.x.x.x.", "", "", ""]),
    groove(Dembow, ["X.......X.......", "...X..X....X..X.", "x.x.x.x.x.x.x.x.", "", "", "......a.......a."]),
    groove(Dembow, ["X...X...X...X...", "...X..X....X..X.", "", "", "xoxoxoxoxoxoxoxo", "...a..a....a..b."]),
    groove(Dubstep, ["X..x.......x..x.", "........X.......", "x..x..x...x..x..", "", "", "..............a."]),
    groove(
        Dubstep,
        ["X.....x...........x...x...x.....", "........X.......", "x.x.x.xxx.x.x.x.", "", "", "....a.......b..."],
    ),
    groove(HipHop, ["X..x...x..x....x", "....X.......X...", "x.x.x.x.x.x.x.x.", "", "", ""]),
    groove(
        HipHop,
        ["X......x.x......X.x....x.xx.....", "....X.......X...", "xxxxx.xxxxx.x.xx", "..............o.", "", ""],
    ),
    groove(Electro, ["X..x..x...x..x..", "....X.......X...", "x.xxx.xxx.xxx.xx", "", "", "..a..a....a..b.."]),
    groove(Electro, ["X.....x..x....x.", "....X.......X..o", "xoxoxoxoxoxoxoxo", "", "", "a..a..a...b..b.."]),
    groove(Techno, ["X..x..x...x..x..", "............o...", "..x...x...x...x.", "", "oxoxoxoxoxoxoxox", ""]),
    groove(
        Techno,
        ["X.....x...x..x..", "....x.......x...", "x.x.x.x.x.x.x.x.", "......o.........", "", "...a.....a...b.."],
    ),
];

static FILLS: [Fill; 6] = [
    ["================", "============x.xx", "================"],
    ["============....", "============xxxx", "================"],
    ["========X.....X.", "============x.x.", "================"],
    ["============X..X", "================", "========a.a.b.bc"],
    ["================", "==========x..x.x", "................"],
    ["================", "================", "============aabc"],
];

fn on(role: Role, r: &mut Dice) -> Layers {
    let mut maybe = |part: f64, volume: f64| if r.chance(part) { volume } else { 0.0 };
    let full = Layers {
        kick: 1.0,
        snare: 1.0,
        hat: 1.0,
        open: 1.0,
        ride: maybe(0.3, 1.0),
        shake: 1.0,
        perc: 1.0,
        bass: 1.0,
        chords: maybe(0.75, 1.0),
        pad: maybe(0.6, 0.8),
        lead: maybe(0.65, 1.0),
        voice: maybe(0.3, 1.0),
    };
    match role {
        // DJs mix with the drums of the intro and the outro.
        Role::Intro => Layers {
            kick: 1.0,
            snare: maybe(0.5, 0.8),
            hat: 0.9,
            shake: maybe(0.5, 1.0),
            perc: maybe(0.6, 1.0),
            pad: maybe(0.3, 0.5),
            ..Layers::NONE
        },
        Role::Outro => Layers { kick: 1.0, snare: 1.0, hat: 0.9, perc: 0.8, bass: maybe(0.4, 0.9), ..Layers::NONE },
        Role::Groove => Layers { lead: 0.0, voice: maybe(0.3, 1.0), ride: 0.0, ..full },
        Role::Break => Layers {
            hat: maybe(0.4, 0.5),
            pad: 1.0,
            chords: maybe(0.6, 0.9),
            lead: maybe(0.6, 0.9),
            voice: maybe(0.5, 1.0),
            ..Layers::NONE
        },
        Role::Build => Layers {
            kick: maybe(0.6, 0.9),
            snare: 0.9,
            hat: 0.7,
            pad: 0.9,
            chords: 0.8,
            lead: maybe(0.6, 0.8),
            ..Layers::NONE
        },
        Role::Drop => full,
    }
}

fn order(r: &mut Dice, eights: usize) -> Vec<Section> {
    use Role::*;
    let orders: [&[Role]; 7] = [
        &[Intro, Drop, Break, Drop],
        &[Intro, Groove, Break, Drop, Outro],
        &[Intro, Drop, Break, Build, Drop, Outro],
        &[Intro, Groove, Drop, Break, Build, Drop, Outro],
        &[Intro, Groove, Break, Build, Drop, Groove, Outro],
        &[Intro, Groove, Drop, Break, Build, Drop, Groove, Outro],
        &[Intro, Groove, Break, Drop, Groove, Break, Build, Drop, Outro],
    ];
    let mut sections = stretch(r, eights, &orders, on);
    for s in &mut sections {
        s.roll = s.role == Build && r.chance(0.7);
    }
    sections
}

fn dress(plan: &mut Plan, r: &mut Dice) {
    plan.levels = Layers {
        kick: 0.9,
        snare: r.between(0.4, 0.65),
        hat: r.between(0.1, 0.22),
        open: r.between(0.12, 0.25),
        ride: r.between(0.06, 0.12),
        shake: r.between(0.05, 0.12),
        perc: r.between(0.12, 0.3),
        bass: r.between(0.25, 0.45),
        chords: r.between(0.08, 0.16),
        pad: r.between(0.05, 0.1),
        lead: r.between(0.08, 0.18),
        voice: r.between(0.15, 0.3),
    };
    plan.swing = match plan.genre {
        House | Minimal => r.pick(&[0.5, 0.5, 0.54, 0.57]),
        DeepHouse | Garage => r.between(0.54, 0.62),
        HipHop => r.pick(&[0.5, 0.56, 0.6]),
        _ => 0.5,
    };
    if plan.genre == Disco {
        plan.loose_ms = r.between(0.5, 2.0);
    }
    plan.ride = r.pick(&["x...x...x...x...", "x.x.x.x.x.x.x.x."]);
    plan.bass = match plan.genre {
        Trance => Line { steps: r.pick(&["..0...0...0...0.", ".000.000.000.000", "..00..00..00..00"]), gate: 1.6 },
        Techno | Minimal | Hardcore => Line {
            steps: r.pick(&["..0...0...0...0.", "0..0..0..0..0.0.", ".0.0.00..0.0.030", "0.......0......."]),
            gate: r.between(1.0, 3.0),
        },
        House | DeepHouse | Disco | AfroHouse => Line {
            steps: r.pick(&["0..0..3...5...3.", "..0...0..0.7..5.", "0.....0.3.....7.", "0..7..0...a.7..."]),
            gate: r.between(1.5, 4.0),
        },
        DrumAndBass | HalfTimeDrumAndBass | Jungle | Dubstep => Line {
            steps: r.pick(&["0.........3.....", "0.....0...5.....", "0...............5.......3......."]),
            gate: 12.0,
        },
        _ => Line {
            steps: r.pick(&["0..0..0...3.5...", "0......0..0.....", "0..0......7..5.."]),
            gate: r.between(2.0, 5.0),
        },
    };
    plan.bass_timbre = Timbre {
        variant: match plan.genre {
            DrumAndBass | HalfTimeDrumAndBass | Jungle | Dubstep => 2,
            _ => r.pick(&[0, 0, 1, 3]),
        },
        bright: r.unit(),
        decay: r.between(0.08, 0.3),
    };
    plan.chords =
        r.pick(&["..x..x....x..x..", "x..x..x.........", "..x...x...x...x.", "x...............", "...x......x....."]);
    plan.stab = Timbre { variant: r.below(2), bright: r.unit(), decay: r.between(0.12, 0.35) };
    plan.roots = r.pick(&[&[0, 0, -4, -2][..], &[0, -4, 3, -2], &[0, 5, -2, 3], &[0], &[0, 0, 3, -2]]);
    plan.pad = Timbre { variant: 0, bright: r.unit(), decay: 0.0 };
    plan.lead_timbre = Timbre { variant: r.below(2), bright: r.unit(), decay: r.between(0.1, 0.4) };
    plan.voice = Timbre { variant: r.below(3), bright: r.unit(), decay: 0.0 };
    plan.pluck = Timbre { variant: r.below(3), bright: r.unit(), decay: r.times(0.04, 0.25) };
}

fn harden(kind: Kind, plan: &mut Plan, r: &mut Dice) {
    match kind {
        Kind::Easy | Kind::DrumAndBass | Kind::Syncopated => {}
        Kind::PluckedBass => {
            let steps = r.pick(&[
                "..0...0...0...0.",
                "..0...0...3...5.",
                "..00..00..00..03",
                ".00..00..00..70.",
                ".000.000.000.030",
                "..0..00...0..07.",
                "...0...0...0...0",
            ]);
            let ratio = r.times(0.5, 2.0);
            let late_ms = if r.chance(0.3) { r.between(-10.0, 12.0) } else { 0.0 };
            let line = Line { steps, gate: r.pick(&[0.6, 1.0, 1.8]) };
            plan.between = vec![Between { what: What::Pluck, line, ratio, late_ms, alone: r.chance(0.4), octaves: 1 }];
            // The pluck is the bass line, or it plays above a deep one.
            let mut about = format!("plucks {steps} {ratio:.2} times the kick");
            if late_ms != 0.0 {
                about += &format!(", {late_ms:+.0} ms beside its place");
            }
            if r.chance(0.6) {
                plan.levels.bass = 0.0;
            }
            if r.chance(0.3) {
                // A deep note lies under each kick, and the kick is softer.
                plan.bass = Line { steps: "0...0...0...0...", gate: 3.5 };
                plan.levels.bass = 0.5;
                plan.levels.kick *= 0.6;
                about += ", a soft kick over a bass";
            }
            plan.note(&about);
        }
        Kind::Cut => cut(plan, r),
        Kind::Missing => missing(plan, r),
        Kind::SoftIntro => soft(plan, r),
        Kind::FirstBeat => first_beat(plan, r),
        Kind::HalfBeat => {
            let straight = "..0...0...0...0.";
            let (what, ratio, about) = match r.below(3) {
                0 => (What::OpenHat, r.between(0.15, 0.45), "loud open hats"),
                1 => (What::Chord, r.between(0.4, 1.2), "loud chords"),
                _ => (What::Snare, r.between(0.35, 0.8), "claps"),
            };
            let line = Line { steps: if r.chance(0.7) { straight } else { "..0...0...0..00." }, gate: 1.5 };
            plan.between = vec![Between { what, line, ratio, late_ms: 0.0, alone: r.chance(0.5), octaves: 1 }];
            if r.chance(0.35) {
                plan.levels.snare = 0.0;
            }
            plan.note(&format!("{about} halfway between the beats, {ratio:.2} times the kick"));
        }
    }
}

/// A place for an edit: where a section starts, where a bar starts, or anywhere.
fn edit_place(plan: &Plan, r: &mut Dice, from: f64, to: f64) -> f64 {
    let beats = plan.beats() as f64;
    let bar = ((r.between(from, to) * beats - plan.pickup as f64) / 4.0).round() * 4.0 + plan.pickup as f64;
    match r.below(3) {
        0 => {
            let borders = plan.borders();
            let near = |b: &&usize| (from * beats..to * beats).contains(&(**b as f64));
            let fit: Vec<usize> = borders.iter().filter(near).copied().collect();
            if fit.is_empty() { bar } else { r.pick(&fit) as f64 }
        }
        1 => bar,
        _ => bar + r.between(0.0, 4.0),
    }
}

fn cut(plan: &mut Plan, r: &mut Dice) {
    match plan.seed % 6 {
        0..3 => {
            // An edit by hand that isn't exact: a part of a beat is missing, or there twice.
            let some = [0.25, 0.5, 0.75, r.between(0.12, 0.88), r.between(0.12, 0.88)];
            let part = r.pick(&some);
            // At a slow tempo, a grid at double speed would still fit after about half a beat.
            let part = if plan.bpm < 95.0 && (part - 0.5).abs() < 0.12 { 0.25 } else { part };
            let long = part + r.pick(&[0, 0, 1, 3, 4, 7, 16]) as f64;
            let at = edit_place(plan, r, 0.2, 0.75);
            let again = r.chance(0.35);
            plan.edits = vec![if again { Edit::Repeat(at, at + long) } else { Edit::Remove(at, at + long) }];
            let word = if again { "again" } else { "gone" };
            plan.note(&format!("{long:.2} beats {word} at beat {at:.1}"));
        }
        3 => {
            let long = f64::from(r.pick(&[1, 2, 2, 3, 5, 6, 7]));
            let at = edit_place(plan, r, 0.2, 0.75);
            let again = r.chance(0.4);
            plan.edits = vec![if again { Edit::Repeat(at, at + long) } else { Edit::Remove(at, at + long) }];
            let word = if again { "again" } else { "gone" };
            plan.note(&format!("{long} whole beats {word} at beat {at:.1}, so the bars move"));
        }
        4 => {
            // Two tracks glued together, or a slower last part.
            let borders = plan.borders();
            let at = borders[r.between(1.0, borders.len() as f64 - 1.0) as usize];
            let some = [r.between(0.92, 0.985), r.between(1.015, 1.08), 0.8, 1.2];
            let times = r.pick(&some);
            plan.change = Some(Change { from: at, to: usize::MAX, times, ramp: r.pick(&[0, 0, 32]) });
            plan.note(&format!("{:.1} from beat {at}", plan.bpm * times));
        }
        _ => {
            let much = r.between(0.003, 0.01) * r.pick(&[-1.0, 1.0]);
            plan.drift = Some(Drift { much, waves: 0.0 });
            plan.note(&format!("a record player that changes by {:.2}%", much * 100.0));
        }
    }
}

fn missing(plan: &mut Plan, r: &mut Dice) {
    let bars = r.pick(&[8, 16, 16, 24, 32]);
    // Never so long that it is most of the track.
    let bars = bars.min((60.0 / (240.0 / plan.bpm) / 8.0).ceil() as usize * 8);
    let middle = (plan.sections.len() / 2).max(1);
    let long = Layers { pad: 1.0, chords: r.pick(&[0.0, 0.8]), lead: r.pick(&[0.0, 0.9]), ..Layers::NONE };
    match plan.seed % 4 {
        0 => {
            plan.sections[middle] = Section::new(Role::Break, bars, long);
            plan.note(&format!("{} beats without drums", 4 * bars));
        }
        1 => {
            plan.sections[middle] = Section::new(Role::Break, bars, Layers { voice: 1.3, ..Layers::NONE });
            plan.note(&format!("{} beats with only a voice", 4 * bars));
        }
        2 => {
            // Everything stops, also the echoes.
            let silent = r.pick(&[2, 4, 8]);
            plan.sections.insert(middle, Section::new(Role::Break, silent, Layers::NONE));
            plan.sections.insert(middle, Section::new(Role::Break, 8, long));
            plan.note(&format!("{} beats of silence after a break", 4 * silent));
        }
        _ => {
            let end = plan.sections.len();
            for s in &mut plan.sections[end.div_ceil(2)..] {
                s.on = Layers { kick: 0.0, snare: 0.0, pad: 1.0, ..s.on };
                s.roll = false;
            }
            plan.note("no kicks in the second half");
        }
    }
}

fn soft(plan: &mut Plan, r: &mut Dice) {
    let long = Layers { pad: 1.0, lead: r.pick(&[0.0, 0.8]), voice: r.pick(&[0.0, 1.0]), ..Layers::NONE };
    match plan.seed % 4 {
        0 => {
            plan.sections[0].on = long;
            plan.note(&format!("{} beats before the drums", 4 * plan.sections[0].bars));
        }
        1 => {
            plan.sections[0].rise = (0.04, 0.5);
            plan.sections[0].on = Layers { pad: 1.0, ..plan.sections[0].on };
            plan.sections[1].rise = (0.5, 1.0);
            plan.note("drums that get louder slowly");
        }
        2 => {
            let hz = r.between(90.0, 200.0);
            plan.sections[0].dull = (hz, 4.0 * hz);
            plan.sections[1].dull = (4.0 * hz, 9000.0);
            plan.note(&format!("drums behind a filter that opens from {hz:.0} Hz"));
        }
        _ => {
            for part in [&mut plan.levels.kick, &mut plan.levels.snare] {
                *part *= 0.4;
            }
            plan.levels.pad *= 2.0;
            for s in &mut plan.sections {
                s.on.pad = 1.0;
                s.on.voice = 1.0;
            }
            plan.note("soft drums under pads and a voice");
        }
    }
}

fn first_beat(plan: &mut Plan, r: &mut Dice) {
    let end = plan.sections.len();
    match plan.seed % 4 {
        0 => {
            (plan.trim, plan.pickup) = (0.0, r.pick(&[1, 2, 3]));
            plan.note(&format!("{} beats before the first bar", plan.pickup));
        }
        1 => {
            // One bar that is too short.
            let i = r.between(0.0, end as f64 - 1.0) as usize;
            plan.sections[i].last = r.pick(&[1, 2, 2, 3]);
            let at = plan.borders()[i + 1];
            plan.note(&format!("a bar of {} beats before beat {at}", plan.sections[i].last));
        }
        2 => {
            plan.bass_turn = r.pick(&[1, 2, 3]);
            plan.bass =
                Line { steps: r.pick(&["0...............", "0..0..0.........", "0.0.0.3........."]), gate: 6.0 };
            plan.levels.bass *= 1.3;
            plan.note(&format!("a bass that starts on beat {}", plan.bass_turn + 1));
        }
        _ => {
            (plan.trim, plan.pickup, plan.lead) = (r.between(0.6, 3.9), 0, 0.0);
            plan.note("a start in the middle of a bar");
        }
    }
}

fn kit(r: &mut Dice, genre: Genre, rate: f64) -> Kit {
    let snare = match genre {
        House | DeepHouse | Techno | Minimal | Trance | AfroHouse => clap(r, rate),
        Disco | Garage if r.chance(0.5) => layer(snare(r, rate), &clap(r, rate), 0.6),
        _ => snare(r, rate),
    };
    let ghost = snare.iter().map(|x| 0.9 * x).collect();
    let (short, long) = (r.between(0.012, 0.03), r.between(0.06, 0.14));
    let perc = [r.between(180.0, 260.0), r.between(300.0, 420.0), r.between(500.0, 900.0)];
    Kit {
        kick: kick(r, genre, rate),
        snare,
        ghost,
        hat: hat(r, rate, short, 7000.0),
        open: hat(r, rate, long, 6000.0),
        ride: hat(r, rate, 0.2, 5000.0),
        shake: full(shaker(r, rate)),
        perc: perc.map(|hz| conga(r, rate, hz)),
        crash: hat(r, rate, 0.7, 3500.0),
    }
}

/// A sine whose pitch falls quickly, with a click at its start.
fn kick(r: &mut Dice, genre: Genre, rate: f64) -> Sound {
    let family = match genre {
        Techno | Hardcore => r.pick(&["909", "dirty", "dirty"]),
        HipHop | Electro | Dubstep | Dembow => r.pick(&["808", "short", "909"]),
        DeepHouse | Minimal | AfroHouse => r.pick(&["soft", "909", "short"]),
        DrumAndBass | HalfTimeDrumAndBass | Jungle | Breakbeat | Disco => r.pick(&["short", "short", "909"]),
        _ => r.pick(&["909", "909", "808", "soft"]),
    };
    // Low pitch, high pitch, how fast it falls, how long it sounds, click, attack in seconds, how distorted.
    let [low, high, fall, long, click, attack, drive] = match family {
        "909" => [r.between(46.0, 58.0), r.between(180.0, 360.0), 0.03, 0.15, r.between(0.1, 0.3), 0.0005, 1.3],
        "808" => [r.between(40.0, 50.0), r.between(90.0, 150.0), 0.04, r.between(0.25, 0.45), 0.05, 0.001, 1.2],
        "short" => [r.between(60.0, 78.0), r.between(160.0, 300.0), 0.014, 0.065, 0.3, 0.0003, 1.0],
        "dirty" => [r.between(44.0, 54.0), r.between(200.0, 400.0), 0.035, 0.18, 0.2, 0.0004, r.between(3.0, 8.0)],
        _ => [r.between(46.0, 56.0), r.between(75.0, 110.0), 0.05, 0.16, 0.0, r.between(0.003, 0.007), 1.0],
    };
    let mut filter = Filter::new(4500.0, 0.7, rate);
    let seconds = (4.0 * long).min(0.9);
    full(sound(rate, seconds, |t| {
        let turns = low * t + (high - low) * fall * (1.0 - (-t / fall).exp());
        let noise = filter.low(r.noise()) * click * 2.0 * (-t / 0.004).exp();
        let body = (TAU * turns).sin() * (-t / long).exp();
        (drive * (body + noise) * (t / attack).min(1.0)).tanh()
    }))
}

fn snare(r: &mut Dice, rate: f64) -> Sound {
    let (hz, long, tone) = (r.between(170.0, 230.0), r.between(0.05, 0.1), r.between(0.4, 0.8));
    let mut filter = Filter::new(r.between(1200.0, 2500.0), 0.7, rate);
    full(sound(rate, 5.0 * long, |t| {
        let body = (TAU * hz * t).sin() + 0.5 * (TAU * 1.8 * hz * t).sin();
        let noise = filter.high(r.noise()) * (-t / long).exp();
        (tone * body * (-t / 0.035).exp() + noise) * (t / 0.0004).min(1.0)
    }))
}

/// Three quick bursts of noise and a longer one, as in a drum machine.
fn clap(r: &mut Dice, rate: f64) -> Sound {
    let (gap, long) = (r.between(0.008, 0.012), r.between(0.05, 0.11));
    let mut filter = Filter::new(r.between(1000.0, 1500.0), 1.5, rate);
    full(sound(rate, 0.03 + 4.0 * long, |t| {
        let burst = (t / gap).floor().min(3.0);
        let since = t - burst * gap;
        let volume = if burst < 3.0 { (-since / 0.004).exp() } else { (-since / long).exp() };
        filter.band(r.noise()) * volume * (t / 0.0003).min(1.0)
    }))
}

fn hat(r: &mut Dice, rate: f64, long: f64, above: f64) -> Sound {
    // Six squares that don't fit together sound like metal.
    let mut metal = [205.3, 304.4, 369.6, 522.7, 540.0, 800.0].map(|hz| Wave::new(hz * 8.0, rate, 0.0));
    let mut filter = Filter::new(above, 0.8, rate);
    full(sound(rate, (5.0 * long).min(2.2), |t| {
        let sum = metal.iter_mut().map(|w| w.square(0.5)).sum::<f64>() / 6.0;
        filter.high(sum + 0.7 * r.noise()) * (-t / long).exp()
    }))
}

fn shaker(r: &mut Dice, rate: f64) -> Sound {
    let mut filter = Filter::new(6500.0, 1.2, rate);
    sound(rate, 0.09, |t| filter.band(r.noise()) * (t / 0.02).min(1.0) * (-t / 0.025).exp())
}

fn conga(r: &mut Dice, rate: f64, hz: f64) -> Sound {
    let long = r.between(0.04, 0.1);
    full(sound(rate, 5.0 * long, |t| {
        let turns = hz * (t + 0.004 * (1.0 - (-t / 0.02).exp()));
        ((TAU * turns).sin() + 0.2 * r.noise() * (-t / 0.004).exp()) * (-t / long).exp()
    }))
}

fn note(tone: Tone, timbre: Timbre, hz: f64, seconds: f64, rate: f64, r: &mut Dice) -> Sound {
    let Timbre { variant, bright, decay } = timbre;
    let mut filter = Filter::default();
    let mut count = 0;
    // The filter moves only sometimes, because it takes long to calculate.
    let mut each = move || {
        count += 1;
        count % 16 == 1
    };
    let mut waves = [0.997, 1.0, 1.004].map(|x| Wave::new(hz * x, rate, r.unit()));
    match tone {
        Tone::Bass => full(sound(rate, seconds, |t| {
            let open = match variant {
                2 => 250.0 + 900.0 * bright,
                _ => 90.0 + (500.0 + 2000.0 * bright) * (-t / decay).exp(),
            };
            if each() {
                filter.set(open, 1.2, rate);
            }
            let x = match variant {
                0 => waves[0].saw(),
                1 => waves[0].square(0.5),
                2 => waves.iter_mut().map(Wave::saw).sum::<f64>() / 2.0,
                // Only the lowest sound.
                _ => 1.5 * (TAU * hz * t).sin(),
            };
            let low = if variant == 3 { x } else { filter.low(x) + 0.4 * (TAU * hz * t).sin() };
            low * (t / 0.003).min(1.0)
        })),
        Tone::Pluck => full(sound(rate, seconds, |t| {
            if variant == 2 {
                let turns = hz * t + 0.6 * (1.0 - (-t / 0.012).exp());
                return (TAU * turns).sin() * (-t / decay).exp() * (t / 0.0005).min(1.0);
            }
            if each() {
                filter.set(hz * (1.5 + (6.0 + 20.0 * bright) * (-t / (0.5 * decay)).exp()), 1.4, rate);
            }
            let x = if variant == 0 { waves[0].saw() } else { waves[0].square(0.35) };
            filter.low(x) * (-t / decay).exp() * (t / 0.0008).min(1.0)
        })),
        Tone::Stab => full(sound(rate, seconds, |t| {
            if each() {
                filter.set(400.0 + (1500.0 + 4000.0 * bright) * (-t / (0.6 * decay)).exp(), 1.0, rate);
            }
            let x = if variant == 0 {
                waves.iter_mut().map(Wave::saw).sum::<f64>() / 3.0
            } else {
                0.6 * waves[0].square(0.4) + 0.4 * waves[2].saw()
            };
            filter.low(x) * (-t / decay).exp() * (t / 0.002).min(1.0)
        })),
        Tone::Pad => {
            filter.set(500.0 + 1200.0 * bright, 0.7, rate);
            full(sound(rate, seconds, |t| {
                let volume = (t / 0.35).min(1.0) * ((seconds - t) / 0.25).min(1.0);
                filter.low(waves.iter_mut().map(Wave::saw).sum::<f64>() / 3.0) * volume
            }))
        }
        Tone::Lead => full(sound(rate, seconds + 0.05, |t| {
            if each() {
                filter.set(1500.0 + 4000.0 * bright, 0.8, rate);
            }
            let x =
                if variant == 0 { waves[0].square(0.5) } else { waves.iter_mut().map(Wave::saw).sum::<f64>() / 2.0 };
            filter.low(x) * (0.3 + 0.7 * (-t / decay).exp()) * (t / 0.004).min(1.0)
        })),
        Tone::Voice => {
            // A buzz through the three loudest places of a vowel.
            let vowel = [[700.0, 1200.0, 2600.0], [400.0, 1900.0, 2600.0], [450.0, 800.0, 2500.0]][variant];
            let mut mouth = vowel.map(|f| Filter::new(f * r.between(0.95, 1.05), 9.0, rate));
            let rise = r.between(0.03, 0.08);
            full(sound(rate, seconds, |t| {
                waves[1].tune(hz * (1.0 + 0.012 * (TAU * 5.3 * t).sin() * (t / 0.3).min(1.0)), rate);
                let x = waves[1].saw() + 0.08 * r.noise();
                let volume = (t / rise).min(1.0) * ((seconds - t) / 0.06).clamp(0.0, 1.0);
                mouth.iter_mut().zip([1.0, 0.6, 0.35]).map(|(f, v)| v * f.band(x)).sum::<f64>() * volume
            }))
        }
    }
}

fn master(buses: Buses, rate: f64, r: &mut Dice) -> Vec<Frame> {
    let Buses { kick, mut drums, mut music, air, send, kicks } = buses;
    if r.chance(0.8) {
        let (much, seconds) = (r.between(0.3, 0.9), r.between(0.12, 0.3));
        mix::duck(&mut music, &kicks, much, seconds, rate);
    }
    for (((to, kick), music), air) in drums.iter_mut().zip(&kick).zip(&music).zip(&air) {
        *to = [0, 1].map(|s| to[s] + kick + music[s] + air[s]);
    }
    drop((kick, music, air));
    let (back, volume) = (r.between(0.7, 0.88) as f32, r.between(0.15, 0.6) as f32);
    mix::hall(&mut drums, &send, back, volume, rate);
    drop(send);
    // A loud master: the peaks are rounded off.
    let drive = r.pick(&[0.6, 1.0, 1.0, 1.6, 2.5]);
    let input = drive / loud(&drums, rate);
    let output = r.pick(&[0.98, 0.95, 0.9, 0.7, 0.4]) / drive.tanh().max(0.75);
    let hiss = r.pick(&[0.0, 0.0002, 0.001]);
    mix::dirt(&mut drums, hiss / input, 0.0, rate, r);
    for frame in &mut drums {
        *frame = frame.map(|x| ((x * input).tanh() * output).clamp(-1.0, 1.0));
    }
    drums
}
