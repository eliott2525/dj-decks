//! What the real program for the mixer's board says in an emulated Pico 2. `emulator/run-mixer.ts` makes the tape, and the
//! workflow runs this with its place in EMULATED_MIXER_TAPE. What the lights show is checked in the script itself.
use board_message::mixer::{Choice, Fault::*, Key::*, Knob, Message, News::*, Reader, *};
use board_message::{Flags, Why};
use board_mixer_watch::Display;
use board_tapes::{Line, Tape, play};

#[path = "bench/screen.rs"]
#[allow(dead_code, reason = "each test uses a part of it")]
mod screen;

/// The dots that came out of the emulated chip are those that the same orders make here.
#[test]
#[ignore = "needs a tape from emulator/run-mixer.ts"]
fn the_display_shows_what_it_must() {
    let place = std::env::var("EMULATED_MIXER_TAPE").expect("EMULATED_MIXER_TAPE is the place of the tape");
    let text = std::fs::read_to_string(format!("{place}.display")).unwrap();
    let pictures: Vec<&str> = text.split("\n\n").map(|picture| picture.trim_end()).collect();
    let choice = Choice { effect: 1, channel: 2 };
    let orders = Orders { choice, beat: 4, tempo: 1280, time: 234, ..Orders::default() };
    let [said, silent] = [Some(orders), None].map(|told| {
        let (mut display, mut screen) = (Display::default(), screen::Screen::new());
        display.next(0, told.as_ref());
        while let Some(byte) = display.next(100_000, told.as_ref()) {
            screen.take(byte);
        }
        screen.picture()
    });
    pictures.iter().for_each(|picture| println!("{picture}\n"));
    let [first, quiet, after_a_start, after_the_power, after_the_hang] = pictures[..] else {
        panic!("{} pictures", pictures.len())
    };
    assert_eq!(first, said.trim_end());
    assert_eq!(quiet, silent.trim_end());
    assert_eq!(after_a_start, silent.trim_end());
    assert!(after_the_hang == said.trim_end(), "half a byte was on its way when the main loop hung");
    // One bit too many came with strip 3, so it may be wrong until the next second. The strips behind it are right.
    let wrong: Vec<usize> = after_the_power
        .lines()
        .zip(silent.lines())
        .enumerate()
        .filter_map(|(y, (is, right))| (is != right).then_some(y / 8))
        .collect();
    assert!(!wrong.is_empty() && wrong.iter().all(|strip| *strip == 3), "wrong strips: {wrong:?}");
}

#[test]
#[ignore = "needs a tape from emulator/run-mixer.ts"]
fn the_real_program_says_what_it_must() {
    let tape = std::env::var("EMULATED_MIXER_TAPE").expect("EMULATED_MIXER_TAPE is the place of the tape");
    let tape = Tape::read(&std::fs::read_to_string(tape).unwrap()).unwrap();
    assert!(tape.is_mixer());
    let messages: Vec<(u64, Message)> = tape
        .lines
        .iter()
        .filter_map(|(at, line)| if let Line::Message(bytes) = line { Some((*at, bytes)) } else { None })
        .map(|(at, bytes)| (at, Message::read(bytes).unwrap()))
        .collect();
    let mut boots: Vec<u16> = messages.iter().map(|(_, m)| m.boot).collect();
    boots.dedup();
    assert!(
        boots.len() == 3 && boots[0] != boots[1] && boots[1] != boots[2],
        "each start has its own number: {boots:?}"
    );
    // Each message has the next number. Only the pretended mixer that hears nothing from 560 to 640 ms misses some.
    let mut missed = 0;
    for two in messages.windows(2) {
        let [(_, before), (at, now)] = two else { continue };
        if now.boot == before.boot && now.number != before.number.wrapping_add(1) {
            assert!((640_000..652_000).contains(at), "{} and then {} at {at}", before.number, now.number);
            missed += 1;
        }
    }
    assert_eq!(missed, 1);
    // While nothing happens, it speaks every 10 ms and not more often.
    let calm: Vec<u64> = messages.iter().map(|(at, _)| *at).filter(|at| (1_000_000..1_190_000).contains(at)).collect();
    assert!(calm.len() >= 18 && calm.windows(2).all(|two| (9_000..=11_000).contains(&(two[1] - two[0]))), "{calm:?}");
    // A request comes back in the next message.
    for (request, ms) in [(1, 180), (2, 191), (3, 780), (4, 2_100), (5, 2_300)] {
        let back = messages.iter().find(|(_, m)| m.reply == request).unwrap().0;
        assert!((ms * 1_000..ms * 1_000 + 3_000).contains(&back), "request {request} came back at {back}");
    }

    let mut news: Vec<(u64, News)> = Vec::new();
    play(&tape.lines, &mut Reader::new(), &mut |at, n| news.push((at, n)));
    // When each thing was made, on the mixer's clock. The cable and the contacts may cost it 1 ms.
    let made = |at: u64, ms: u64| assert!(at.abs_diff(ms * 1_000) <= 1_000, "{at} is not {ms} ms: {news:#?}");

    // Slider A: to the top in 20 ms, to the bottom in 20 ms. It stops 47 codes before one end and 48 before the other.
    let moves =
        |knob: Knob| -> Vec<(u64, u16)> {
            news.iter()
                .filter_map(|(at, n)| {
                    if let Moved { knob: k, place, .. } = n { (*k == knob).then_some((*at, *place)) } else { None }
                })
                .collect()
        };
    let slider = moves(Knob::SliderA);
    let first = |place: u16| slider.iter().find(|(_, p)| *p == place).unwrap_or_else(|| panic!("{slider:?}")).0;
    let (top, bottom) = (first(PLACES), first(0));
    assert!((230_000..234_000).contains(&top) && (280_000..284_000).contains(&bottom), "{top} {bottom}");
    assert!(slider.len() > 30, "a fast slider is told every millisecond: {}", slider.len());
    assert_eq!(slider.last().unwrap().1, 0);
    // The other knobs go straight to their place.
    for (knob, code) in [(Knob::GainA, 1000), (Knob::LowB, 3000), (Knob::Blend, 500)] {
        let place = (u32::from(code - 61u16) * 4095 + 1986) / 3973;
        let last = moves(knob).last().unwrap().1;
        assert!(u32::from(last).abs_diff(place) <= 1, "{knob:?}: {last} and not {place}");
    }
    // Nothing else moves, also while the converters are away. When they are back, at 500 ms, each knob is told once more, at
    // the place where it stood (K3).
    let mut stood = [2048; KNOBS];
    let mut again = Vec::new();
    for (at, one) in &news {
        let Moved { knob, place, .. } = one else { continue };
        let stood = &mut stood[usize::from(knob.number())];
        if (500_000..530_000).contains(at) {
            assert!(place.abs_diff(*stood) <= 1, "{knob:?} went from {stood} to {place} while nobody saw it");
            again.push(*knob);
        } else {
            assert!([Knob::SliderA, Knob::GainA, Knob::LowB, Knob::Blend].contains(knob), "{knob:?} moved at {at}");
            *stood = *place;
        }
    }
    assert_eq!(again, Knob::ALL);

    let rest: Vec<(u64, News)> =
        news.iter().filter(|(_, n)| !matches!(n, Moved { .. } | Fault(NoLights))).copied().collect();
    let [
        (
            _,
            Here {
                again: false,
                waiting: 0,
                flags: begin,
                places: Some(places),
                choice: Choice { effect: 1, channel: 2 },
                ..
            },
        ),
        (_, Down { key: CueA, at: a }),
        (_, Up { key: CueA, at: b, why: Why::Finger }),
        (_, Turned { clicks: 1, at: c }),
        (_, Turned { clicks: -1, at: d }),
        (_, Turned { clicks: -1, at: e }),
        (_, Chosen { choice: Choice { effect: 2, channel: 2 }, at: f }),
        (g, Fault(NoKnobs)),
        (_, Down { key: CueB, at: h }),
        (_, Fault(Missed { unseen: 7 })),
        (_, Up { key: CueB, why: Why::Missed, .. }),
        (_, Down { key: Tap, at: i }),
        (_, Up { key: Tap, at: j, why: Why::Finger }),
        (_, Down { key: CueA, at: k }),
        (_, Up { key: CueA, at: l, why: Why::Gone }),
        (_, Gone(_)),
        ref back @ ..,
    ] = rest[..]
    else {
        panic!("{rest:#?}")
    };
    assert!(begin.has(Flags::WHEEL) && !begin.has(Flags::HUNG));
    assert!(places.iter().all(|place| place.abs_diff(2048) <= 1), "{places:?}");
    for (at, ms) in
        [(a, 100), (b, 160), (c, 338), (d, 362), (e, 382), (f, 430), (g, 452), (h, 540), (i, 660), (j, 700), (k, 800)]
    {
        made(at, ms);
    }
    // The board starts again 100 ms after its program hung. The emulator counts that time twice as fast, as the older chip
    // RP2040 did, so here it is 50 ms after 850.
    assert!((890_000..=940_000).contains(&l), "Cue is let go when the board starts again: {l}");
    // The rest may begin with one more Gone, for the cable.
    let from = back.iter().position(|(_, n)| matches!(n, Here { .. })).unwrap_or_else(|| panic!("{rest:#?}"));
    let [
        (
            _,
            Here {
                again: true, waiting, flags, places: Some(places), choice: Choice { effect: 2, channel: 2 }, ..
            },
        ),
        (_, Down { key: CueA, at: m }),
        (_, Up { key: CueA, at: n, why: Why::Finger }),
        ref last @ ..,
    ] = back[from..]
    else {
        panic!("{rest:#?}")
    };
    assert!(
        waiting == 1 << CueA.number() && flags.has(Flags::HUNG),
        "it says that it hung, and Cue waits for the finger"
    );
    assert_eq!(places[usize::from(Knob::SliderA.number())], 0, "it knows at once where everything stands");
    made(m, 1_300);
    made(n, 1_400);
    // Then the main loop hangs at 2,105 ms, while the looks go on.
    let gone = |(at, n): &(u64, News)| matches!(n, Gone(_)) && (2_140_000..2_190_000).contains(at);
    let back =
        |(_, n): &(u64, News)| matches!(n, Here { again: true, waiting: 0, flags, .. } if flags.has(Flags::HUNG));
    assert!(last.iter().any(gone) && last.iter().any(back), "{last:#?}");
}
