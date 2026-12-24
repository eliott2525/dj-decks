//! The tapes in `recordings/` are what the program makes now, and the important ones say what they must.
use std::{fs, path::PathBuf};

use board_message::{Button::*, News::*, *};
use board_tapes::{Line, Tape, news_line, play, scenes};

fn folder() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../recordings")
}

fn news_of(tape: &Tape) -> Vec<(u64, News)> {
    let mut all = Vec::new();
    play(&tape.lines, &mut Reader::new(), &mut |at, n| all.push((at, n)));
    all
}

fn of(name: &str) -> Vec<News> {
    let scene = scenes().into_iter().find(|s| s.name == name).expect("a tape with this name");
    news_of(&scene.tape).into_iter().map(|(_, n)| n).collect()
}

fn buttons(news: &[News]) -> String {
    let words = news.iter().filter_map(|n| match n {
        Down { button, .. } => Some(format!("+{}", button.name())),
        Up { button, why: Why::Finger, .. } => Some(format!("-{}", button.name())),
        Up { button, why, .. } => Some(format!("-{}({why:?})", button.name())),
        _ => None,
    });
    words.collect::<Vec<_>>().join(" ")
}

#[test]
fn the_files_are_what_the_program_makes_now() {
    let again = "run `cargo run -p board-tapes --bin make-tapes`";
    let mut names = Vec::new();
    for scene in scenes() {
        let read = |end: &str| fs::read_to_string(folder().join(format!("{}.{end}", scene.name))).unwrap_or_default();
        let text = read("tape");
        assert!(text == scene.tape.write(), "{}.tape is old: {again}", scene.name);
        assert_eq!(Tape::read(&text).as_ref(), Ok(&scene.tape), "{} reads as something else", scene.name);
        assert!(text.contains("\nhands SIMULATED"), "{} must say that nobody pressed", scene.name);
        let news: String = news_of(&scene.tape).iter().map(|(at, n)| news_line(*at, n) + "\n").collect();
        assert!(read("news") == news, "{}.news is old: {again}", scene.name);
        for (_, line) in &scene.tape.lines {
            let Line::Message(bytes) = line else { continue };
            assert!(Message::read(bytes).unwrap().flags.has(Flags::SIMULATED));
        }
        names.extend([format!("{}.tape", scene.name), format!("{}.news", scene.name)]);
    }
    for file in fs::read_dir(folder()).unwrap() {
        let name = file.unwrap().file_name().into_string().unwrap();
        assert!(names.contains(&name), "{name} belongs to no scene");
    }
}

#[test]
fn a_held_cue_is_let_go_when_the_cable_comes_out() {
    let news = of("cable-out-while-cue");
    // Out, then back with Cue still down: that is no press. Only the tap after the finger let go is one.
    assert_eq!(buttons(&news), "+cue -cue(Gone) +cue -cue");
    let up = news.iter().position(|n| matches!(n, Up { why: Why::Gone, .. })).unwrap();
    assert!(matches!(news[up], Up { at: 400_000, .. }), "at the moment that Linux reports it");
    assert_eq!(news[up + 1], Gone(Away::Unplugged));
    assert_eq!(news[up + 2], Here { again: true, waiting: Buttons(1 << Cue.number()), flags: Flags(Flags::SIMULATED) });
}

#[test]
fn eight_unseen_changes_come_back_and_nine_show_an_error() {
    let eight = of("eight-unseen");
    let all = "+play +loop-in +loop-out +knob -play -loop-in -loop-out -knob";
    assert_eq!(buttons(&eight), all);
    assert!(!eight.iter().any(|n| matches!(n, Fault(_))));

    let nine = of("nine-unseen");
    assert_eq!(buttons(&nine), "+cue -cue(Missed) +play -play", "Cue is let go, no tap is done, and then it goes on");
    assert!(nine.contains(&Fault(board_message::Fault::Missed { unseen: 9 })));

    let ten = of("ten-unseen");
    assert_eq!(buttons(&ten), "");
    assert!(ten.contains(&Fault(board_message::Fault::Missed { unseen: 10 })));

    let long = of("long-silence");
    assert_eq!(buttons(&long), "+cue -cue(Gone)");
    assert!(long.contains(&Gone(Away::Silent)) && long.contains(&Fault(board_message::Fault::Missed { unseen: 9 })));
}

#[test]
fn the_other_tapes() {
    assert_eq!(buttons(&of("play-tap")), "+play -play");
    assert_eq!(buttons(&of("cue-then-play")), "+cue +play -cue -play");
    assert_eq!(buttons(&of("board-hangs")), "+cue -cue(Gone)");
    assert_eq!(buttons(&of("board-restarts")), "+cue +play -play(Gone) -cue(Gone)");
    assert_eq!(buttons(&of("clocks-go-round")), "+play -play +play -play");
    assert_eq!(buttons(&of("wheel")), "+hand -hand");
    assert_eq!(buttons(&of("wheel-lost")), "+hand -hand +play -play");
    assert!(of("wheel-lost").contains(&Fault(board_message::Fault::NoWheel)));
    let clicks = |news: &[News]| -> Vec<i32> {
        news.iter().filter_map(|n| if let Browse { clicks, .. } = n { Some(*clicks) } else { None }).collect()
    };
    let browse = clicks(&of("browse"));
    assert_eq!(browse.iter().filter(|c| **c > 0).sum::<i32>(), 17);
    assert_eq!(browse.iter().filter(|c| **c < 0).sum::<i32>(), -3);
    let tempo = |name| of(name).iter().filter(|n| matches!(n, Tempo { .. })).count();
    assert!(tempo("tempo") > 50);
    assert_eq!(tempo("board-restarts"), 1, "half a millimetre after the restart changes nothing");
    let turned: i64 = of("wheel").iter().map(|n| if let Wheel { steps, .. } = n { i64::from(*steps) } else { 0 }).sum();
    let exact = 16.384 * 150.0 - 24.0 * 150.0;
    assert!((turned as f64 - exact).abs() <= 5.0, "{turned} steps of {exact}");
}
