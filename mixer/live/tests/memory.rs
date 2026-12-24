//! Nothing is reserved or freed while it plays, also when a player or the card goes and comes back: rule 1 of
//! `engine/SPEC.md`. And all of it together takes less than 20 MB.
#![allow(clippy::disallowed_macros)]

use deck_bench::guard::{forbid, peak};
use mixer_core::{Channel, Control, Frame};
use mixer_live::{Blocks, LiveMixer, Source, Watch, input};

#[test]
fn nothing_is_reserved_while_it_plays() {
    let blocks = Blocks::default();
    let make = || {
        let [(a, one), (b, two)] = [input(48_000, blocks), input(48_000, blocks)];
        (LiveMixer::new(48_000, [one, two].map(|x| Source::Own(Box::new(x)))), [a, b])
    };
    let ((mut mixer, mut feeds), bytes) = peak(make);
    println!("{:.2} MB", bytes as f64 / 1e6);
    assert!(bytes < 20_000_000);

    let shared = mixer.shared();
    let (piece, mut out, mut watch): ([Frame; 128], _, _) = ([[0.25; 2]; 128], [0.0; 512], Watch::default());
    let mut stops = 0;
    for k in 1..4_000_u64 {
        let now = k * 128 * 1_000_000 / 48;
        forbid(|| {
            let [a, b] = &mut feeds;
            match k {
                1 | 1_200 => a.start(48_000).unwrap(),
                2 => b.start(48_000).unwrap(),
                1_000 => a.stop(),
                2_000 => shared.card_gone(),
                _ => (),
            }
            a.push(&piece, now);
            b.push(&piece, now);
            shared.turn(Control::Slider(Channel::A), (k % 50) as f32 / 50.0);
            shared.trim(1, (k % 40) as f32 / 10.0);
            if !(2_000..2_500).contains(&k) {
                mixer.fill(&[], 0, &mut out, 4, now + 1_000);
            }
            stops = shared.look(&mut watch, now).players[0].stops;
        });
    }
    assert_eq!(stops, 1, "it went once");
}
