//! Times 600 pictures of the moving waveform, on one thread:
//!
//!     cargo run --release -p deck-play-view --example bench -- MUSIC [SCALE]
mod common;
use common::{Any, Music, on_beat};
use deck_core::{Loop, State};
use deck_look::{Finger, Input, Other, Scene};
use deck_paint::{HIGH, Paint, WIDE};
use deck_play_view::{BELOW, Body, OVER, Play};
use std::time::Instant;

fn main() -> Any<()> {
    let mut args = std::env::args().skip(1);
    let on = Music(args.next().ok_or("where is the music?")?.into()).load(17)?;
    let scale = args.next().map_or(Ok(1.0), |s| s.parse())?;
    let mut start = on_beat(&on, 100.0);
    (start.deck.state, start.deck.status.state) = (State::Playing, State::Playing);
    let mut looped = start.clone();
    let length = 16.0 * 60.0 / 136.0 * f64::from(on.rate);
    looped.deck.status.looping = Some(Loop { start: start.deck.place as u64, length });
    looped.deck.status.loop_beats = Some(16.0);
    looped.other = Some(Other { player: 2, beat: 3.2, bpm: 135.0, key: None, playing: true, master: true });
    println!("{:<40} {:>8} {:>8} {:>8}  milliseconds", "", "middle", "99%", "slowest");
    for (name, scene, zoom, window) in [
        ("33 seconds", &start, 0, false),
        ("48 seconds", &start, -1, false),
        ("8 seconds", &start, 4, false),
        ("2 seconds", &start, 8, false),
        ("33 seconds, a loop, two players", &looped, 0, false),
        ("33 seconds, in a window", &start, 0, true),
    ] {
        run(name, scene, zoom, window, scale);
    }
    Ok(())
}

fn run(name: &str, scene: &Scene, zoom: i32, window: bool, scale: f32) {
    let (mut play, mut body, mut scene) = (Play::new(), Body::new(), scene.clone());
    let mut paint = Paint::new(WIDE, if window { OVER + HIGH + BELOW } else { HIGH }, scale);
    let rate = scene.deck.on.as_ref().map_or(1, |on| on.rate);
    let mut wishes = Vec::new();
    let mut times = Vec::new();
    let mut parts = [0.0; 2];
    // The first second sets the words and the sheet, and gets to the width.
    for i in 0..660 {
        scene.now += 16_666_667;
        scene.deck.place += f64::from(rate) / 60.0;
        let from = Instant::now();
        paint.begin();
        if window {
            body.draw(&scene, &mut paint);
        }
        paint.moved(0.0, if window { OVER } else { 0.0 }, |paint| play.draw(&scene, paint, &mut wishes));
        let listed = from.elapsed().as_secs_f64();
        paint.finish();
        let all = from.elapsed().as_secs_f64();
        if i >= 60 {
            times.push(all * 1000.0);
            parts[0] += listed / 0.6;
            parts[1] += (all - listed) / 0.6;
        }
        if i == 0 {
            play.input(&scene, Input::Turn { steps: zoom, rate: 0.0 }, &mut wishes);
            play.input(&scene, Input::Touch(Finger::Down, 0.0, 0.0), &mut wishes);
        }
    }
    times.sort_by(f64::total_cmp);
    let at = |part: f64| times[((times.len() - 1) as f64 * part) as usize];
    println!(
        "{name:<40} {:>8.2} {:>8.2} {:>8.2}   the list {:.2}, the filling {:.2}",
        at(0.5),
        at(0.99),
        at(1.0),
        parts[0],
        parts[1]
    );
}
