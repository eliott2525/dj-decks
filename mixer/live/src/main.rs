//! `cargo run --release -p mixer-live` runs the mixer with two pretend players and a pretend sound card, and prints what each
//! of them did. Nothing is played: the players send numbers, and the numbers that come out are compared. It ends with 1 when
//! a line at the end says NO.
//!
//! - `--card`: both players are plugged into the mixer's own card, as on the first table.
#![allow(clippy::disallowed_macros)]

use mixer_core::{Channel, Control, Frame};
use mixer_live::pretend::{Player, Scene, Wires, delay, output, play};
use mixer_live::{Card, State, View};
use std::process::ExitCode;

const OUTS: usize = 4;

/// Numbers that look random, below `level`. `seed` says which ones.
fn numbers(seed: u64, level: f32) -> impl Fn(u64) -> Frame {
    move |i| {
        let mut z = (i ^ (seed << 40)).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        [z >> 40, (z >> 16) & 0xff_ffff].map(|x| (x as f32 / 8_388_608.0 - 1.0) * level)
    }
}

fn db(x: f32) -> String {
    if x <= 0.0 { "-".into() } else { format!("{:.0}", 20.0 * x.log10()) }
}

/// The largest number of a block on two outputs that follow each other.
fn peak(out: &[f32], first: usize) -> f32 {
    out.as_chunks::<OUTS>().0.iter().flat_map(|f| f.iter().skip(first - 1).take(2)).fold(0.0, |m, x| m.max(x.abs()))
}

fn line(seconds: f64, view: &View, out: &[f32]) -> String {
    let levels = view
        .levels
        .map_or("     ?     ?     ?     ?".into(), |l| l.iter().map(|x| format!("{:>6}", db(*x))).collect::<String>());
    let player = |i: usize| {
        let p = view.players[i];
        let more = match p.state {
            State::Playing if !p.on_card() => format!("{:>4.0}/{} {:>+5.0}", p.reserve, p.line, p.ppm),
            _ => String::new(),
        };
        format!("{:<9} {more:<14}", p.state)
    };
    format!(
        "{seconds:>5.1}  {:<8} {} {}{levels}  {:>5} {:>6}",
        view.card,
        player(0),
        player(1),
        db(peak(out, 1)),
        db(peak(out, 3))
    )
}

fn scene(wires: Wires, a_is_there: &[(f64, f64)], away: &[(f64, f64)], hands: &[(f64, Control, f32)]) -> Scene {
    let a = Player::new(80.0, numbers(1, 0.25)).there(a_is_there).pieces(128, 24);
    let b = Player::new(-60.0, numbers(2, 0.125)).pieces(240, 48);
    Scene::new(wires, [a, b], 24.0).away(away).hands(hands)
}

fn main() -> ExitCode {
    let wires = if std::env::args().any(|a| a == "--card") { Wires::Card } else { Wires::Own };
    println!("Two pretend players and a pretend sound card. No real device, and nothing is played.");
    match wires {
        Wires::Own => println!("Each player has a clock of its own: A is 80 millionths fast, B 60 millionths slow."),
        Wires::Card => println!("Both players are plugged into the mixer's own card. One clock counts for everything."),
    }

    // A comes late, goes away and comes back. Later the card itself goes away and comes back.
    let a_is_there = [(3.0, 9.0), (15.0, f64::INFINITY)];
    let away = [(17.0, 20.0)];
    let mix = [
        (0.0, Control::Slider(Channel::A), 1.0),
        (0.0, Control::Slider(Channel::B), 1.0),
        (0.0, Control::Cue(Channel::B), 1.0),
        (0.0, Control::Phones, 1.0),
        (0.0, Control::Main, 1.0),
    ];
    println!(
        "Both sliders are up, and Cue is on for B. Levels are in dB. The reserves are in frames, now and wanted.\n"
    );
    println!(
        " time  card     A                        B                          in 1  in 2  in 3  in 4   room phones"
    );
    let (mut next, mut said) = (1.0, Vec::<String>::new());
    let real = play(&scene(wires, &a_is_there, &away, &mix), |seconds, view, out| {
        let says = view.says();
        let coming = view.players.iter().any(|p| matches!(p.state, State::Filling | State::Late));
        if says != said && !coming {
            for line in says.iter().filter(|line| !said.contains(line)) {
                println!("       {seconds:.2} s: {line}");
            }
            said = says;
        }
        if seconds >= next {
            println!("{}", line(seconds, view, out));
            next += 1.0;
        }
    });

    // The same evening in which A never comes. The headphones have only B, so nothing in them may tell the two apart.
    let alone = play(&scene(wires, &[], &away, &mix), |_, _, _| ());
    let differ = |outs: [usize; 2]| {
        outs.iter()
            .map(|&o| output(&real, OUTS, o).iter().zip(output(&alone, OUTS, o)).filter(|(a, b)| **a != *b).count())
            .sum::<usize>()
    };
    let (headphones, room) = (differ([3, 4]), differ([1, 2]));
    let heard = output(&alone, OUTS, 3).iter().filter(|x| **x != 0.0).count();
    // Everything plays, and nothing is open. This time nobody says that the card goes: it only stops asking, and that is
    // noticed after 200 ms. Until then nothing is judged.
    let mut hidden = scene(wires, &a_is_there, &away, &[(0.0, Control::Main, 1.0), (0.0, Control::Phones, 1.0)]);
    hidden.told = false;
    let (mut wrong, mut playing) = (0, 0);
    let closed = play(&hidden, |seconds, view, _| {
        let lost =
            view.card == Card::Gone && view.levels.is_none() && view.players.iter().all(|p| p.state == State::Unknown);
        wrong += usize::from(match seconds {
            17.0..17.25 => false,
            17.25..20.0 => !lost,
            _ => view.card != Card::Running || view.levels.is_none(),
        });
        playing += usize::from(view.levels.is_some_and(|l| l.iter().all(|x| *x > 0.05)));
    });
    let loud = closed.iter().filter(|x| **x != 0.0).count();

    let mut good = true;
    let mut check = |what: String, right: bool| {
        println!("{:<4} {what}", if right { "yes" } else { "NO" });
        good &= right;
    };
    println!();
    let all = real.len() / 2;
    check(format!("B can be heard in the headphones: {heard} numbers"), heard > all / 3);
    check(
        format!(
            "B is the same in the headphones, whether A comes and goes or not: {headphones} of {all} numbers differ"
        ),
        headphones == 0,
    );
    check(format!("and the test can see A at all: {room} numbers of the room differ"), room > all / 4);
    check(format!("both players come in on all four inputs, in {playing} blocks"), playing > 3_000);
    check(format!("with both sliders closed and no Cue, {loud} of {} numbers aren't 0", closed.len()), loud == 0);
    check("a lost card is never mistaken for a lost player, also when nobody says that it is gone".into(), wrong == 0);

    println!("\nFrom the player to the moment for which the card gets the sound, without the way out of the card:");
    println!("  piece  block   one card for all   a clock of its own");
    for (piece, block) in [(64, 64), (128, 128), (256, 128), (256, 256)] {
        let ms = |wires| {
            let frames = delay(wires, piece, block);
            format!("{frames} frames, {:.1} ms", frames as f64 / 48.0)
        };
        println!("  {piece:>5}  {block:>5}   {:<18} {}", ms(Wires::Card), ms(Wires::Own));
    }
    if good { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}
