//! The four tests of "What a leak is, and what isn't" in `mixer/SPEC.md`, with every other control in turn at six places, in
//! pairs, while it moves, and at random. `MIXER_FULL=1` tries every rate and every bad input in each case.

use mixer_bench::at;
use mixer_bench::faults::{Fault, Faulty};
use mixer_bench::hands::{self, Scene, place};
use mixer_bench::leaks::{
    self, CLOSES_MS, Instead, LASTS_MS, closing, full, kinds, other, rates, restless, six_places,
};
use mixer_bench::signals::Random;
use mixer_core::{Channel, Control, Mixer, Move};

/// Counts what was compared, so that no test is empty.
#[derive(Default)]
struct Count {
    cases: usize,
    twins: usize,
    /// How many cases had a sound in the time that was compared.
    heard: usize,
}

impl Count {
    fn add(&mut self, compared: &[leaks::Compared]) {
        self.cases += 1;
        self.twins += compared.len();
        assert!(compared.iter().all(|c| c.frames > 0), "nothing was compared");
        self.heard += usize::from(compared.iter().any(|c| c.loudest > 1e-3));
    }

    /// At least this part of the cases must have had a sound to hide behind or to disturb.
    fn say(&self, name: &str, part: f32) {
        println!("{name}: {} cases, {} twins, {} with a sound", self.cases, self.twins, self.heard);
        assert!(self.heard as f32 >= part * self.cases as f32, "{name}: too often, the output was silent");
    }
}

/// The controls that may stand anywhere while the slider of `channel` is closed.
fn others(channel: Channel) -> impl Iterator<Item = Control> {
    Control::ALL.into_iter().filter(move |&c| c != Control::Slider(channel))
}

/// Test 1, with all bad inputs of this case.
fn room(scene: &Scene, channel: Channel, case: usize, count: &mut Count, name: &str) {
    room_with(scene, channel, kinds(case), count, name);
}

fn room_with(scene: &Scene, channel: Channel, kinds: Vec<Instead>, count: &mut Count, name: &str) {
    let base = scene.hear(&Mixer::new);
    let compared: Vec<_> = kinds
        .into_iter()
        .map(|kind| {
            leaks::room_twin(&Mixer::new, scene, &base, channel, kind)
                .unwrap_or_else(|fault| panic!("{name}, {channel:?}, rate {}: {fault}", scene.rate))
        })
        .collect();
    count.add(&compared);
}

fn every_control_at_six_places(channel: Channel) {
    let (mut count, mut case) = (Count::default(), 0);
    for control in others(channel) {
        for value in six_places(control) {
            case += 1;
            for rate in rates(case) {
                // Every second time, the other channel plays too.
                let scene = closing(rate, channel, case / 4 % 2 == 1, case as u64).with([at(0, control, value)]);
                room(&scene, channel, case, &mut count, &format!("{control:?} at {value}"));
            }
        }
    }
    count.say("every control at six places", 0.9);
}

#[test]
fn the_room_never_gets_a_closed_a_wherever_the_other_controls_are() {
    every_control_at_six_places(Channel::A);
}

#[test]
fn the_room_never_gets_a_closed_b_wherever_the_other_controls_are() {
    every_control_at_six_places(Channel::B);
}

#[test]
fn the_room_never_gets_a_closed_channel_while_a_control_moves() {
    let (mut count, mut case) = (Count::default(), 0);
    for channel in Channel::ALL {
        for control in others(channel) {
            case += 1;
            for rate in rates(case + case / 4) {
                let frames = LASTS_MS * rate as usize / 1000;
                let moves = restless(control, rate, 0..frames, 3, case as u64);
                let scene = closing(rate, channel, case % 2 == 0, case as u64).with(moves);
                room(&scene, channel, case, &mut count, &format!("{control:?} moves"));
            }
        }
    }
    count.say("a control moves", 0.8);
}

/// Each pair once, at places that take turns between the lowest, the middle, the highest and an odd one.
#[test]
fn the_room_never_gets_a_closed_channel_with_pairs_of_controls() {
    let (mut count, mut case) = (Count::default(), 0);
    let mut random = Random::new(7);
    for (i, one) in Control::ALL.into_iter().enumerate() {
        for two in Control::ALL.into_iter().skip(i + 1) {
            case += 1;
            let channel = Channel::ALL[case % 2];
            if one == Control::Slider(channel) || two == Control::Slider(channel) {
                continue;
            }
            let values = [one, two].map(|c| six_places(c)[random.below(6)]);
            for rate in rates(case) {
                let pair = [at(0, one, values[0]), at(0, two, values[1])];
                let scene = closing(rate, channel, case % 8 < 4, case as u64).with(pair);
                let kinds = if full() { kinds(case) } else { vec![Instead::ALL[case % 5]] };
                room_with(&scene, channel, kinds, &mut count, &format!("{one:?} and {two:?} at {values:?}"));
            }
        }
    }
    count.say("pairs", 0.8);
}

/// A leak can come late: a fault can put the new sound into the echo, and an echo comes up to 4 s later. These scenes last
/// longer than that. Once with each effect at the same places as above, and then with all other controls anywhere.
#[test]
fn the_room_never_gets_a_closed_channel_much_later() {
    let (mut count, mut case) = (Count::default(), 0);
    let mut random = Random::new(11);
    for seconds in [0.1, 0.35, 0.7, 1.5, 2.9, 4.0] {
        for channel in Channel::ALL {
            for places in 0..2 {
                case += 1;
                let rates = if full() { rates(0) } else { vec![[48_000, 44_100, 48_000, 96_000][case % 4]] };
                for rate in rates {
                    let mut scene = leaks::long_closing(rate, channel, case % 3 == 0, seconds, case as u64);
                    if places == 1 {
                        let keep = [Control::Slider(channel), Control::Main, Control::EchoBeats, Control::Tempo];
                        let free = Control::ALL.into_iter().filter(|c| !keep.contains(c));
                        scene = scene.with(free.map(|c| at(0, c, place(&mut random, c))).collect::<Vec<_>>());
                    }
                    let name = format!("an echo of {seconds} s, places {places}");
                    let kinds = if full() { kinds(case) } else { vec![Instead::Loud] };
                    room_with(&scene, channel, kinds, &mut count, &name);
                }
            }
        }
    }
    count.say("much later", 0.6);
}

/// The scenes above find a leak that comes almost 4 s late, and the short ones don't.
#[test]
fn a_late_leak_is_found_by_the_long_scenes_only() {
    for channel in Channel::ALL {
        let make = |rate| Faulty::new(rate, Fault::LateLeak(channel));
        let leaks = |scene: Scene| leaks::room_twin(&make, &scene, &scene.hear(&make), channel, Instead::Loud).is_err();
        assert!(leaks(leaks::long_closing(48_000, channel, true, 1.0, 1)), "{channel:?}");
        assert!(!leaks(closing(48_000, channel, true, 1)), "{channel:?}");
    }
}

/// Ways to close a slider. All of them are closed for good at `CLOSES_MS`.
fn ways_to_close(channel: Channel, rate: u32, seed: u64) -> Vec<(&'static str, Vec<Move>)> {
    let ms = |x: f64| (x * f64::from(rate) / 1000.0) as usize;
    let (closed, slider) = (CLOSES_MS as f64, Control::Slider(channel));
    let mut random = Random::new(seed);
    let shake = |random: &mut Random, value: fn(&mut Random) -> f32| -> Vec<Move> {
        (CLOSES_MS..LASTS_MS).map(|t| at(ms(t as f64), slider, value(random))).collect()
    };
    vec![
        (
            "slowly",
            (0..=20).map(|i| at(ms(closed - 40.0 + 2.0 * f64::from(i)), slider, 1.0 - i as f32 / 20.0)).collect(),
        ),
        (
            "while it still opens",
            vec![at(ms(closed - 40.0), slider, 0.0), at(ms(closed - 2.0), slider, 1.0), at(ms(closed), slider, 0.0)],
        ),
        ("at an odd frame", vec![at(ms(closed) - 5, slider, 0.0)]),
        ("just below a hundredth", vec![at(ms(closed), slider, 0.01)]),
        ("far below 0", vec![at(ms(closed), slider, f32::NEG_INFINITY)]),
        ("and it shakes between 0 and 0.01", shake(&mut random, |r| 0.01 * r.unit())),
        ("and it jumps between 0 and 0.01", shake(&mut random, |r| 0.01 * r.below(2) as f32)),
        (
            "and numbers come that aren't numbers",
            [at(ms(closed), slider, 0.0)]
                .into_iter()
                .chain(shake(&mut random, |r| [f32::NAN, -f32::NAN][r.below(2)]))
                .collect(),
        ),
    ]
}

#[test]
fn the_room_never_gets_a_channel_however_its_slider_was_closed() {
    let (mut count, mut case) = (Count::default(), 0);
    for rate in [44_100, 48_000, 96_000, 192_000] {
        for channel in Channel::ALL {
            for (name, moves) in ways_to_close(channel, rate, 5) {
                case += 1;
                let scene = leaks::open(rate, channel, case % 3 == 0, case as u64).with(moves);
                room(&scene, channel, case, &mut count, &format!("closed {name}"));
            }
        }
    }
    count.say("ways to close", 1.0);
}

/// The first mixer turned 0 into -0 when another sound came in, in the headphones. Nobody can hear it, but it is a bit. These
/// are the smallest examples.
#[test]
fn not_even_the_sign_of_a_zero_changes() {
    let (rate, frames) = (48_000, 4800);
    let open = [Control::Slider(Channel::A), Control::Slider(Channel::B), Control::Main, Control::Phones];
    let mut faults = Vec::new();
    for channel in Channel::ALL {
        let mut sound = [vec![[0.0; 2]; frames], vec![[0.0; 2]; frames]];
        sound[usize::from(channel == Channel::B)][3000] = [-0.5; 2];
        let mut scene = Scene { rate, moves: open.map(|c| at(0, c, 1.0)).to_vec(), sound, blocks: vec![64] };
        let base = scene.hear(&Mixer::new);
        faults.extend(leaks::uncued_twin(&Mixer::new, &scene, &base, channel, Instead::Silence).err());
        scene.moves.push(at(0, Control::Slider(channel), 0.0));
        let base = scene.hear(&Mixer::new);
        faults.extend(leaks::room_twin(&Mixer::new, &scene, &base, channel, Instead::Silence).err());
        scene.moves.push(at(0, Control::Blend, 1.0));
        let base = scene.hear(&Mixer::new);
        faults.extend(leaks::cue_twin(&Mixer::new, &scene, &base, 1).err());
    }
    assert!(faults.is_empty(), "{}", faults.join("\n"));
}

/// Both sliders close, one after the other. Then neither input reaches the room, and the tail of both still rings.
#[test]
fn both_sliders_closed_and_the_tail_of_both_rings() {
    let mut count = Count::default();
    for rate in [44_100, 48_000, 96_000, 192_000] {
        let second = at(45 * rate as usize / 1000, Control::Slider(Channel::B), 0.0);
        let echo = [at(0, Control::Echo(Channel::B), 1.0), at(0, Control::Reverb(Channel::B), 1.0)];
        let scene = closing(rate, Channel::A, true, 3).with(echo).with([second]);
        for channel in Channel::ALL {
            room(&scene, channel, 0, &mut count, "both closed");
        }
    }
    count.say("both closed", 1.0);
}

/// The time that is compared isn't silent: the echo and the reverb of what came in before are both there. And the twin test
/// hears the slider itself. It fails when it starts before the slider has arrived.
#[test]
fn a_tail_rings_while_the_slider_is_closed() {
    for rate in [44_100, 48_000, 96_000, 192_000] {
        for channel in Channel::ALL {
            let closed = CLOSES_MS * rate as usize / 1000 + leaks::arrived(rate);
            let tail = |more: &[Move]| {
                let scene = closing(rate, channel, false, 1).with(more.iter().copied());
                leaks::loudest(&scene.hear(&Mixer::new).0.room[closed + Mixer::new(rate).delay()..])
            };
            let (no_echo, no_reverb) = (at(0, Control::EchoAmount, 0.0), at(0, Control::ReverbAmount, 0.0));
            assert!(tail(&[no_echo]) > 0.01, "the reverb rings");
            assert!(tail(&[no_reverb]) > 0.01, "the echo rings");
            assert_eq!(tail(&[no_echo, no_reverb]), 0.0, "without both, nothing is left");

            let scene = closing(rate, channel, false, 1);
            let early = CLOSES_MS * rate as usize / 1000 + rate as usize / 200..scene.frames();
            let base = scene.hear(&Mixer::new);
            let twin = leaks::room_twin_from(&Mixer::new, &scene, &base, channel, Instead::Silence, early);
            assert!(twin.is_err(), "5 ms after the move, the slider is still on its way");
        }
    }
}

/// Test 2: every control in turn, while the headphones side does something else.
#[test]
fn the_headphones_side_never_changes_the_room() {
    let (mut count, mut case) = (Count::default(), 0);
    for control in Control::ALL {
        for value in six_places(control) {
            case += 1;
            for rate in rates(case) {
                let channel = Channel::ALL[case / 4 % 2];
                // Half of the time with a slider that closes, half of the time all open.
                let scene = if case % 2 == 0 { closing } else { leaks::open };
                let scene = scene(rate, channel, case % 3 > 0, case as u64).with([at(0, control, value)]);
                let base = scene.hear(&Mixer::new);
                let twin = leaks::phones_side_twin(&Mixer::new, &scene, &base, case as u64);
                count.add(&[twin.unwrap_or_else(|f| panic!("{control:?} at {value}, rate {rate}: {f}"))]);
            }
        }
    }
    count.say("headphones side", 0.9);
}

/// Both channels play, both are cued and in both effects, and both sliders stay closed.
fn never_open(rate: u32, seed: u64) -> Scene {
    let mut scene = leaks::open(rate, Channel::A, true, seed);
    scene.moves.retain(|m| !matches!(m.control, Control::Slider(_)));
    scene.with([Control::Cue, Control::Echo, Control::Reverb].map(|c| at(0, c(Channel::B), 1.0)))
}

/// Test 3.
#[test]
fn the_room_is_silent_when_no_slider_was_ever_open() {
    let mut case = 0;
    let mut try_one = |more: &dyn Fn(u32) -> Vec<Move>, name: &str| {
        case += 1;
        for rate in rates(case) {
            let mut scene = never_open(rate, case as u64).with(more(rate));
            Instead::ALL[case % 5].fill(&mut scene.sound[case % 2], case as u64);
            leaks::silent(&Mixer::new, &scene).unwrap_or_else(|f| panic!("{name}, rate {rate}: {f}"));
        }
    };
    let slider = |c: &Control| matches!(c, Control::Slider(_));
    for control in Control::ALL.into_iter().filter(|c| !slider(c)) {
        for value in six_places(control) {
            try_one(&|_| vec![at(0, control, value)], &format!("{control:?} at {value}"));
        }
        try_one(
            &|rate| restless(control, rate, 0..LASTS_MS * rate as usize / 1000, 3, 1),
            &format!("{control:?} moves"),
        );
    }
    // Sliders that shake, and everything else at random places, all moving.
    for seed in 0..20 {
        let moves = |rate: u32| -> Vec<Move> {
            let mut random = Random::new(seed);
            let frames = LASTS_MS * rate as usize / 1000;
            (0..600)
                .map(|_| {
                    let control = Control::ALL[random.below(Control::ALL.len())];
                    let value = if slider(&control) { 0.01 * random.unit() } else { place(&mut random, control) };
                    at(random.below(frames), control, value)
                })
                .collect()
        };
        try_one(&moves, &format!("everything moves, seed {seed}"));
    }
    println!("silent: {case} cases");
}

/// Both play and everything is open, with these places for the headphones side.
fn listening(rate: u32, cued: Channel, blend: f32, seed: u64) -> Scene {
    let both = Channel::ALL.map(|c| at(0, Control::Slider(c), 0.9));
    let cue = [at(0, Control::Cue(cued), 1.0), at(0, Control::Cue(other(cued)), 0.0), at(0, Control::Blend, blend)];
    leaks::open(rate, cued, true, seed).with(both).with(cue)
}

/// Runs `twin` with every control but `not` at six places, and while it moves.
fn headphones(name: &str, not: &[Control], twin: impl Fn(u32, usize, &dyn Fn(Scene) -> Scene) -> leaks::Compared) {
    let (mut count, mut case) = (Count::default(), 0);
    for control in Control::ALL.into_iter().filter(|c| !not.contains(c)) {
        for value in six_places(control).map(Some).into_iter().chain([None]) {
            case += 1;
            for rate in rates(case) {
                let more = |scene: Scene| match value {
                    Some(value) => scene.with([at(0, control, value)]),
                    None => {
                        let frames = scene.frames();
                        scene.with(restless(control, rate, 0..frames, 3, case as u64))
                    }
                };
                count.add(&[twin(rate, case, &more)]);
            }
        }
    }
    count.say(name, 0.9);
}

/// Test 4, with the blend at 0.
#[test]
fn a_channel_that_is_not_cued_never_changes_the_headphones() {
    for channel in Channel::ALL {
        let not = [Control::Cue(channel), Control::Blend];
        headphones("not cued", &not, |rate, case, more| {
            let scene = more(listening(rate, other(channel), [0.0, 0.01][case % 2], case as u64));
            let base = scene.hear(&Mixer::new);
            leaks::uncued_twin(&Mixer::new, &scene, &base, channel, Instead::ALL[case % 5])
                .unwrap_or_else(|f| panic!("case {case}, {channel:?}, rate {rate}: {f}"))
        });
    }
}

/// Test 4, with the blend at 1.
#[test]
fn cue_never_changes_the_headphones_when_the_blend_is_at_the_room() {
    let not = [Control::Cue(Channel::A), Control::Cue(Channel::B), Control::Blend];
    headphones("blend at 1", &not, |rate, case, more| {
        let scene = more(listening(rate, Channel::ALL[case % 2], [1.0, 0.99][case / 2 % 2], case as u64));
        let base = scene.hear(&Mixer::new);
        leaks::cue_twin(&Mixer::new, &scene, &base, case as u64)
            .unwrap_or_else(|f| panic!("case {case}, rate {rate}: {f}"))
    });
}

/// All leak tests with random hands. `random.rs` does the same and more. Here it only has to be there.
#[test]
fn random_places_and_moves_leak_nothing() {
    for seed in 1000..1010 {
        let scene = hands::scene(seed);
        let base = scene.hear(&Mixer::new);
        for channel in Channel::ALL {
            for kind in kinds(seed as usize) {
                leaks::room_twin(&Mixer::new, &scene, &base, channel, kind).unwrap();
                leaks::uncued_twin(&Mixer::new, &scene, &base, channel, kind).unwrap();
            }
        }
        leaks::phones_side_twin(&Mixer::new, &scene, &base, seed).unwrap();
        leaks::cue_twin(&Mixer::new, &scene, &base, seed).unwrap();
    }
}

/// Which of the five twin and silent tests find this fault, at this rate.
fn found(fault: Fault, rate: u32) -> [bool; 5] {
    let make = |rate| Faulty::new(rate, fault);
    let twin = |channel| {
        [false, true].into_iter().any(|both| {
            let scene = closing(rate, channel, both, 1);
            let base = scene.hear(&make);
            leaks::room_twin(&make, &scene, &base, channel, Instead::Loud).is_err()
        })
    };
    let phones_side = {
        let scene = leaks::open(rate, Channel::A, true, 1);
        leaks::phones_side_twin(&make, &scene, &scene.hear(&make), 1).is_err()
    };
    let uncued = Channel::ALL.into_iter().any(|channel| {
        let scene = listening(rate, other(channel), 0.0, 1);
        leaks::uncued_twin(&make, &scene, &scene.hear(&make), channel, Instead::Loud).is_err()
    });
    let cue = {
        let scene = listening(rate, Channel::A, 1.0, 1);
        leaks::cue_twin(&make, &scene, &scene.hear(&make), 1).is_err()
    };
    let room = Channel::ALL.into_iter().any(twin);
    [room, phones_side, leaks::silent(&make, &never_open(rate, 1)).is_err(), uncued, cue]
}

#[test]
fn each_test_finds_its_planted_leak() {
    use Channel::{A, B};
    let (yes, no) = (true, false);
    // The room twin, the headphones side, the silent test, the channel that isn't cued, Cue with the blend at 1.
    let faults = [
        (Fault::None, [no; 5]),
        (Fault::Leak(A, -120.0), [yes, no, yes, no, no]),
        (Fault::Leak(B, -120.0), [yes, no, yes, no, no]),
        (Fault::Leak(B, -300.0), [no, no, yes, no, no]),
        (Fault::EchoBeforeSlider(A), [yes, no, yes, no, no]),
        (Fault::EchoBeforeSlider(B), [yes, no, yes, no, no]),
        (Fault::SliderStaysOpen(A), [yes, no, yes, no, no]),
        (Fault::SliderStaysOpen(B), [yes, no, yes, no, no]),
        (Fault::CueInRoom, [no, yes, no, no, no]),
        (Fault::BlendInRoom, [no, yes, no, no, no]),
        (Fault::PhonesInRoom, [no, yes, no, no, no]),
        (Fault::NeverSilent, [no, no, yes, no, no]),
        (Fault::Uncued(A), [no, no, no, yes, no]),
        (Fault::Uncued(B), [no, no, no, yes, no]),
        (Fault::CueAtBlendOne, [no, no, no, no, yes]),
    ];
    for rate in [44_100, 96_000] {
        for (fault, tests) in faults {
            assert_eq!(found(fault, rate), tests, "{fault:?} at {rate}");
        }
    }
}
