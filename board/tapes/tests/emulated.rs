//! What the real program for the board says in an emulated Pico 2. `emulator/run.ts` makes the tape, and the workflow runs
//! this with its place in EMULATED_TAPE.
use board_message::{Button::*, Fault::*, News::*, *};
use board_tapes::{Tape, play};

#[test]
#[ignore = "needs a tape from emulator/run.ts"]
fn the_real_program_says_what_it_must() {
    let tape = std::env::var("EMULATED_TAPE").expect("EMULATED_TAPE is the place of the tape");
    let tape = Tape::read(&std::fs::read_to_string(tape).unwrap()).unwrap();
    let (mut news, mut boots) = (Vec::new(), Vec::new());
    play(&tape.lines, &mut Reader::new(), &mut |at, n| news.push((at, n)));
    for (_, line) in &tape.lines {
        if let board_tapes::Line::Message(bytes) = line {
            boots.push(Message::read(bytes).unwrap().boot);
        }
    }
    boots.dedup();
    assert!(boots.len() == 2 && boots[0] != boots[1], "each start has its own number: {boots:?}");

    let steps: i32 = news.iter().map(|(_, n)| if let Wheel { steps, .. } = n { *steps } else { 0 }).sum();
    assert_eq!(steps, 800);
    let last = news.iter().rev().find_map(|(_, n)| if let Tempo { place, .. } = n { Some(*place) } else { None });
    assert_eq!(last, Some(3_000 * 16));

    // When each thing was made, on the player's clock. The cable and the contacts may cost it 1 ms.
    let made = |at: u64, ms: u64| assert!(at.abs_diff(ms * 1_000) <= 1_000, "{at} is not {ms} ms: {news:#?}");
    let other = |n: &News| !matches!(n, Wheel { .. } | Tempo { .. } | Fault(NoLights));
    let rest: Vec<News> = news.iter().map(|(_, n)| *n).filter(other).collect();
    // The pretended player sends its last order before the board starts again. 500 ms after that start the board says so.
    let deaf: Vec<u64> = news.iter().filter(|(_, n)| *n == Fault(NoLights)).map(|(at, _)| *at).collect();
    assert!(matches!(deaf[..], [at] if (1_190_000..=1_260_000).contains(&at)), "{deaf:?}");
    let [
        Here { again: false, waiting: Buttons(0), flags: first },
        Down { button: Play, at: a },
        Up { button: Play, at: b, why: Why::Finger },
        Down { button: Cue, at: c },
        Browse { clicks: 1, .. },
        Down { button: Hand, at: d },
        Up { button: Hand, at: e, why: Why::Finger },
        Fault(Missed { unseen: 9 }),
        Up { button: Cue, why: Why::Missed, .. },
        Down { button: Play, at: f },
        Up { button: Play, at: g, why: Why::Finger },
        Down { button: Cue, at: h },
        Up { button: Cue, at: i, why: Why::Gone },
        Gone(_),
        ref back @ ..,
    ] = rest[..]
    else {
        panic!("{rest:#?}")
    };
    assert!(first.has(Flags::WHEEL) && !first.has(Flags::HUNG));
    for (at, ms) in [(a, 100), (b, 160), (c, 200), (d, 300), (e, 360), (f, 520), (g, 560), (h, 600)] {
        made(at, ms);
    }
    // The board starts again 100 ms after its program hung. The emulator counts that time twice as fast, as the older chip
    // RP2040 did, so here it is 50 ms after 650.
    assert!((690_000..=740_000).contains(&i), "Cue is let go when the board starts again: {i}");
    // The rest may begin with one more Gone, for the cable.
    let from = back.iter().position(|n| matches!(n, Here { .. })).unwrap_or_else(|| panic!("{rest:#?}"));
    let [
        Here { again: true, waiting, flags },
        Down { button: Cue, at: j },
        Up { button: Cue, at: k, why: Why::Finger },
    ] = back[from..]
    else {
        panic!("{rest:#?}")
    };
    assert!(waiting.has(Cue) && flags.has(Flags::HUNG), "it says that it hung, and Cue waits for the finger");
    made(j, 1_100);
    made(k, 1_200);
}
