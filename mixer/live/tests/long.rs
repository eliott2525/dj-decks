//! Blocks that are longer than 128 frames: gain, filter and the amount of an effect go to their new place in steps, and all
//! else is as if the callback only passed on what it read.
#![allow(clippy::disallowed_macros)]

use mixer_core::{Channel, Control, Frame, Listen, Mixer, Move, Outputs, SILENCE};
use mixer_live::{LiveMixer, Source};

const RATE: u32 = 48_000;
const FILTER: Control = Control::Filter(Channel::A);
const SLIDER: Control = Control::Slider(Channel::A);

/// What a hand does before each block.
type Hand<'a> = &'a dyn Fn(usize) -> Vec<(Control, f32)>;

fn sound(frames: usize) -> Vec<f32> {
    let mut random = mixer_bench::signals::Random::new(3);
    (0..frames * 4).map(|_| random.signed() * 0.25).collect()
}

/// The live mixer. The card is away before the block `lost`.
fn live(block: usize, blocks: usize, hand: Hand, lost: Option<usize>) -> Vec<f32> {
    let sound = sound(block * blocks);
    let mut live = LiveMixer::new(RATE, Source::card());
    let shared = live.shared();
    let mut out = vec![0.0; sound.len()];
    for (i, (input, out)) in sound.chunks(block * 4).zip(out.chunks_mut(block * 4)).enumerate() {
        hand(i).into_iter().for_each(|(control, value)| shared.turn(control, value));
        if lost == Some(i) {
            shared.card_gone();
        }
        live.fill(input, 4, out, 4, (i * block) as u64 * 1_000_000_000 / u64::from(RATE));
    }
    out
}

/// The same from the mixer alone. `moves` says for each block what happens at which of its frames.
fn plain(
    block: usize,
    blocks: usize,
    moves: &dyn Fn(usize) -> Vec<(usize, Control, f32)>,
    lost: Option<usize>,
) -> Vec<f32> {
    let sound = sound(block * blocks);
    let (mut mixer, mut outputs, mut shut) = (Mixer::new(RATE), Outputs::new(RATE), 0_usize);
    let mut all = vec![0.0; sound.len()];
    for (i, (input, out)) in sound.chunks(block * 4).zip(all.chunks_mut(block * 4)).enumerate() {
        for (at, control, value) in moves(i) {
            mixer.turn(Move { control, value, at: (i * block + at) as u64 }).unwrap();
        }
        if lost == Some(i) {
            outputs.close();
            shut = 1_920;
        }
        let side =
            |left: usize| -> Vec<Frame> { input.as_chunks::<4>().0.iter().map(|x| [x[left], x[left + 1]]).collect() };
        let (mut room, mut phones) = (vec![SILENCE; block], vec![SILENCE; block]);
        mixer.render([&side(0), &side(2)], &mut room, &mut phones);
        outputs.write((shut == 0).then_some(Listen::Separate), &room, &phones, out, 4);
        shut = shut.saturating_sub(block);
    }
    all
}

fn at_once(hand: Hand) -> impl Fn(usize) -> Vec<(usize, Control, f32)> {
    move |i| hand(i).into_iter().map(|(control, value)| (0, control, value)).collect()
}

fn same(one: &[f32], two: &[f32], what: &str) {
    let differs = one.iter().zip(two).position(|(a, b)| a.to_bits() != b.to_bits());
    assert_eq!(differs, None, "{what}");
    assert!(one.iter().filter(|x| **x != 0.0).count() > one.len() / 4, "{what}: there was something to hear");
}

/// Everything moves in every block.
fn all_move(i: usize) -> Vec<(Control, f32)> {
    let way = (i % 40) as f32 / 40.0;
    Control::ALL.map(|c| (c, c.range().0 + (c.range().2 - c.range().0) * way)).to_vec()
}

fn open() -> Vec<(Control, f32)> {
    [SLIDER, Control::Main, Control::Phones, Control::Cue(Channel::A)].map(|c| (c, 1.0)).to_vec()
}

#[test]
fn blocks_of_up_to_128_frames_only_pass_on_what_the_hand_did() {
    for block in [1, 16, 100, 128] {
        let blocks = 24_000 / block;
        // The mixer has room for 256 moves, and these are 28 at once.
        let hand = |i: usize| if (i * block) % 100 < block { all_move(i) } else { Vec::new() };
        same(&live(block, blocks, &hand, None), &plain(block, blocks, &at_once(&hand), None), "short blocks");
    }
}

/// A slider closes as soon as it did before, and a switch never stands halfway.
#[test]
fn in_a_long_block_all_others_still_go_to_their_place_at_once() {
    let hand = |i: usize| -> Vec<(Control, f32)> {
        let steps = |c: &Control| {
            matches!(c, Control::Gain(_) | Control::Filter(_) | Control::EchoAmount | Control::ReverbAmount)
        };
        all_move(i).into_iter().filter(|(c, _)| !steps(c)).collect()
    };
    for block in [129, 512, 5_000] {
        let blocks = 96_000 / block;
        same(&live(block, blocks, &hand, None), &plain(block, blocks, &at_once(&hand), None), "long blocks");
    }
}

/// From 0 to 0.8 in four equal steps, and the last one is exactly what the hand gave. So 512 frames cost 8 ms.
#[test]
fn a_long_block_brings_the_filter_and_the_effect_there_in_steps() {
    for control in [FILTER, Control::Gain(Channel::A), Control::EchoAmount, Control::ReverbAmount] {
        let hand = |i: usize| match i {
            0 => [open(), vec![(control, 0.0), (Control::Echo(Channel::A), 1.0), (Control::Reverb(Channel::A), 1.0)]]
                .concat(),
            20 => vec![(control, 0.8)],
            _ => Vec::new(),
        };
        let steps = |i: usize| match i {
            20 => [(0, 0.2), (128, 0.4), (256, 0.6), (384, 0.8)].map(|(at, value)| (at, control, value)).to_vec(),
            _ => at_once(&hand)(i),
        };
        same(&live(512, 60, &hand, None), &plain(512, 60, &steps, None), "steps");
        let jump = plain(512, 60, &at_once(&hand), None);
        assert_ne!(live(512, 60, &hand, None), jump, "the test hears the difference");
    }
}

/// The whole way at once in the first block, and in those behind closed outputs: otherwise a control would still be on its
/// way when the card is heard again.
#[test]
fn after_the_card_was_away_every_control_is_there_at_once() {
    for block in [512, 1_024] {
        let hand = |i: usize| match i {
            0 => [open(), vec![(FILTER, -1.0)]].concat(),
            20 => vec![(FILTER, 1.0)],
            21 => vec![(FILTER, 0.5)],
            _ => Vec::new(),
        };
        same(&live(block, 60, &hand, Some(20)), &plain(block, 60, &at_once(&hand), Some(20)), "back");
        assert_ne!(
            live(block, 60, &hand, None),
            plain(block, 60, &at_once(&hand), None),
            "the test hears the difference"
        );
    }
}
