//! What each knob, button and switch does, without a sound.

use board_message::mixer::{Choice, Fault, KNOBS, Key, Knob, Level, News, PLACES};
use board_message::{Away, Flags, Why};
use mixer_core::{Channel, Control};
use mixer_panel::{BEATS, Marks, Micros, Panel};
use std::collections::HashMap;

const MS: Micros = 1_000;

/// A panel, its clock, and what the mixer was told last.
struct Desk {
    panel: Panel,
    now: Micros,
    told: HashMap<Control, f32>,
    count: usize,
}

impl Desk {
    fn new() -> Self {
        Self { panel: Panel::new(Marks::default()), now: 0, told: HashMap::new(), count: 0 }
    }

    /// Everything at 0, the echo on channel A.
    fn started() -> Self {
        let mut desk = Self::new();
        desk.here([0; KNOBS]);
        desk
    }

    fn news(&mut self, news: News) {
        self.panel.news(&news, self.now, &mut |control, value| {
            self.told.insert(control, value);
            self.count += 1;
        });
    }

    fn wait(&mut self, ms: u64) {
        for _ in 0..ms {
            self.now += MS;
            self.panel.tick(self.now, &mut |control, value| {
                self.told.insert(control, value);
                self.count += 1;
            });
        }
    }

    fn here(&mut self, places: [u16; KNOBS]) {
        let choice = Choice { effect: 1, channel: 1 };
        let again = self.panel.is_known();
        self.news(News::Here { again, waiting: 0, flags: Flags(0), places: Some(places), choice, at: self.now });
    }

    fn down(&mut self, key: Key) {
        self.news(News::Down { key, at: self.now });
    }

    fn press(&mut self, key: Key) {
        self.down(key);
        self.news(News::Up { key, at: self.now, why: Why::Finger });
    }

    fn moved(&mut self, knob: Knob, place: u16) {
        self.news(News::Moved { knob, place, at: self.now });
    }

    fn at(&self, control: Control) -> f32 {
        self.told[&control]
    }
}

const A: Channel = Channel::A;
const B: Channel = Channel::B;

#[test]
fn every_knob_moves_its_own_control() {
    use Control::*;
    let own = [
        (Knob::GainA, Gain(A)),
        (Knob::HighA, High(A)),
        (Knob::MidA, Mid(A)),
        (Knob::LowA, Low(A)),
        (Knob::FilterA, Filter(A)),
        (Knob::SliderA, Slider(A)),
        (Knob::GainB, Gain(B)),
        (Knob::HighB, High(B)),
        (Knob::MidB, Mid(B)),
        (Knob::LowB, Low(B)),
        (Knob::FilterB, Filter(B)),
        (Knob::SliderB, Slider(B)),
        (Knob::Main, Main),
        (Knob::Blend, Blend),
        (Knob::Phones, Phones),
        (Knob::Amount, EchoAmount),
    ];
    assert_eq!(own.map(|(knob, _)| knob), Knob::ALL);
    for (knob, control) in own {
        let mut desk = Desk::started();
        let before = desk.told.clone();
        desk.moved(knob, PLACES);
        desk.wait(60);
        for (other, value) in &desk.told {
            let moves = *other == control || (knob == Knob::Amount && *other == ReverbAmount);
            assert_eq!(*value, if moves { 1.0 } else { before[other] }, "{knob:?} and {other:?}");
        }
    }
}

#[test]
fn nothing_is_told_before_every_knob_is_known() {
    let mut desk = Desk::new();
    desk.wait(100);
    let choice = Choice::default();
    desk.news(News::Here { again: false, waiting: 0, flags: Flags(0), places: None, choice, at: 0 });
    for knob in Knob::ALL {
        assert!(!desk.panel.is_known() && desk.told.is_empty());
        desk.moved(knob, 4095);
    }
    // At the first time, everything is at once where the hand is.
    assert!(desk.panel.is_known() && !desk.panel.is_walking());
    // Everything but the two settings, which no knob moves.
    assert_eq!(desk.told.len(), Control::ALL.len() - 2);
    assert_eq!((desk.at(Control::Main), desk.at(Control::Gain(B))), (1.0, 1.0));
    // A knob that rests has nothing to say.
    let count = desk.count;
    desk.wait(1_000);
    assert_eq!(desk.count, count);
}

#[test]
fn each_press_of_cue_turns_it_round_once() {
    let mut desk = Desk::started();
    for (i, key) in [Key::CueA, Key::CueB, Key::CueB, Key::CueA].into_iter().enumerate() {
        desk.down(key);
        // The same press once more.
        desk.down(key);
        desk.news(News::Up { key, at: desk.now, why: Why::Finger });
        let on = [[1.0, 0.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]][i];
        assert_eq!([Control::Cue(A), Control::Cue(B)].map(|c| desk.at(c)), on);
        let lights = desk.panel.orders([0.0; 6], 0).on;
        assert_eq!([lights & 1, lights >> 1 & 1].map(f32::from), on);
    }
}

#[test]
fn cue_the_effect_and_the_tempo_stay_when_the_board_goes() {
    let mut desk = Desk::started();
    desk.press(Key::CueB);
    desk.press(Key::Effect);
    for _ in 0..3 {
        desk.now += 400 * MS;
        desk.press(Key::Tap);
    }
    desk.down(Key::CueA);
    let before = desk.told.clone();
    desk.news(News::Gone(Away::Unplugged));
    desk.wait(5_000);
    desk.here([0; KNOBS]);
    assert_eq!(desk.told, before);
    assert_eq!((desk.at(Control::Tempo), desk.at(Control::EchoBeats)), (150.0, 1.0));
    // The finger that was on Cue A counts no more. The next press does.
    desk.press(Key::CueA);
    assert_eq!(desk.at(Control::Cue(A)), 0.0);
    // And a mixer that starts again has everything off.
    let mut new = Desk::started();
    new.wait(1);
    let off = [Control::Cue(A), Control::Cue(B), Control::Echo(A), Control::Reverb(B)];
    assert!(off.iter().all(|c| new.at(*c) == 0.0));
}

#[test]
fn the_effect_goes_where_the_switches_stand() {
    use Control::{Echo, Reverb};
    let mut desk = Desk::started();
    let state = |desk: &Desk| [Echo(A), Echo(B), Reverb(A), Reverb(B)].map(|c| desk.at(c));
    assert_eq!(state(&desk), [0.0; 4]);
    desk.press(Key::Effect);
    for ((effect, channel), on) in [
        ((1, 1), [1.0, 0.0, 0.0, 0.0]),
        ((1, 2), [0.0, 1.0, 0.0, 0.0]),
        ((1, 3), [1.0, 1.0, 0.0, 0.0]),
        ((2, 3), [0.0, 0.0, 1.0, 1.0]),
        // Between two places of a switch, the last one counts.
        ((0, 1), [0.0, 0.0, 1.0, 0.0]),
        ((0, 0), [0.0, 0.0, 1.0, 0.0]),
    ] {
        desk.news(News::Chosen { choice: Choice { effect, channel }, at: desk.now });
        assert_eq!(state(&desk), on, "effect {effect}, channel {channel}");
        let orders = desk.panel.orders([0.0; 6], 7);
        assert_eq!((orders.blink, orders.request), (4, 7), "it blinks while it is on");
    }
    desk.press(Key::Effect);
    assert_eq!(state(&desk), [0.0; 4]);
    assert_eq!(desk.panel.orders([0.0; 6], 0).blink, 0);
}

#[test]
fn tap_counts_with_the_time_of_the_finger() {
    let mut desk = Desk::started();
    // The mixer was busy and reads all of them at once.
    desk.wait(3_000);
    for at in [1_000, 1_480, 1_960, 2_440] {
        desk.news(News::Down { key: Key::Tap, at: at * MS });
        desk.news(News::Up { key: Key::Tap, at: (at + 90) * MS, why: Why::Finger });
    }
    assert_eq!((desk.at(Control::Tempo), desk.at(Control::EchoBeats)), (125.0, 1.0));
    let orders = desk.panel.orders([0.0; 6], 0);
    assert_eq!((orders.tempo, orders.time, orders.beat), (1_250, 480, 6));
    assert_eq!(BEATS[orders.beat as usize - 1], 1.0);
}

#[test]
fn with_tap_held_time_and_beat_set_the_tempo() {
    let mut desk = Desk::started();
    desk.down(Key::Tap);
    desk.news(News::Turned { clicks: 7, at: desk.now });
    desk.press(Key::Shorter);
    assert_eq!((desk.at(Control::Tempo), desk.at(Control::EchoBeats)), (126.9, 0.5));
    desk.news(News::Up { key: Key::Tap, at: desk.now, why: Why::Finger });
    desk.press(Key::Longer);
    assert_eq!((desk.at(Control::Tempo), desk.at(Control::EchoBeats)), (126.9, 0.75));
}

#[test]
fn the_lights_show_what_the_mixer_does() {
    let desk = Desk::started();
    let orders = desk.panel.orders([1.0, 0.5, 2.0, 9.0, 0.5, 0.1], 0);
    assert_eq!(orders.levels, [120, 108, 132, 132].map(Level));
    assert_eq!((orders.held, orders.on, orders.beat, orders.time, orders.tempo), (12, 0, 4, 250, 1_200));
    assert_eq!(orders.choice, Choice { effect: 1, channel: 1 });
}

/// After a gap, what gets quieter is there in the time of a hand, and what gets louder needs a second from end to end.
#[test]
fn a_knob_that_moved_unseen_walks_unless_it_gets_quieter() {
    let mut desk = Desk::started();
    let mut places = [2048; KNOBS];
    desk.here(places);
    desk.wait(2_000);
    let half = desk.told.clone();
    desk.news(News::Gone(Away::Silent));
    desk.wait(300);
    assert_eq!(desk.told, half, "while the board is gone, everything stays");
    while desk.panel.says().is_some() {}
    for (knob, place) in [(Knob::SliderA, 0), (Knob::SliderB, 4095), (Knob::FilterA, 0), (Knob::LowA, 0)] {
        places[knob.number() as usize] = place;
    }
    desk.here(places);
    let says = desk.panel.says().unwrap().to_string();
    assert_eq!(says, "The knobs are there: Filter A and slider B go to where their knobs stand");
    desk.wait(26);
    assert_eq!((desk.at(Control::Slider(A)), desk.at(Control::Low(A))), (0.0, -1.0));
    // Half of the way of a slider that closes at 5%, and 26 ms of a walk.
    assert!((desk.at(Control::Slider(B)) - 0.500).abs() < 0.002);
    assert!((desk.at(Control::Filter(A)) + 0.052).abs() < 0.002);
    desk.wait(470);
    assert!(desk.panel.is_walking() && desk.at(Control::Slider(B)) < 1.0);
    desk.wait(35);
    assert!(!desk.panel.is_walking());
    assert_eq!((desk.at(Control::Slider(B)), desk.at(Control::Filter(A))), (1.0, -1.0));
}

/// The cable comes out again while the slider is still on its way up. Then nobody knows whether a hand closes it, so it gets no
/// louder.
#[test]
fn a_walk_stops_when_the_board_goes_again() {
    for gone in [News::Gone(Away::Unplugged), News::Fault(Fault::NoKnobs)] {
        let mut desk = Desk::started();
        desk.news(News::Gone(Away::Unplugged));
        let mut places = [0; KNOBS];
        places[Knob::SliderA.number() as usize] = 4095;
        places[Knob::Blend.number() as usize] = 4095;
        desk.here(places);
        desk.wait(300);
        desk.news(gone);
        desk.wait(2_000);
        for control in [Control::Slider(A), Control::Blend] {
            assert!((desk.at(control) - 0.3).abs() < 1e-6, "{gone:?}: {}", desk.at(control));
        }
        // It was closed meanwhile.
        desk.here([0; KNOBS]);
        desk.wait(50);
        assert_eq!(desk.at(Control::Slider(A)), 0.0);
    }
}

/// The converter was silent for a moment, and the board names only the knobs that moved meanwhile.
#[test]
fn a_walk_goes_on_when_the_converter_answers_again() {
    let mut desk = Desk::started();
    desk.news(News::Gone(Away::Unplugged));
    let mut places = [0; KNOBS];
    places[Knob::SliderA.number() as usize] = 4095;
    desk.here(places);
    desk.wait(300);
    desk.news(News::Fault(Fault::NoKnobs));
    desk.wait(500);
    while desk.panel.says().is_some() {}
    desk.moved(Knob::GainB, 9);
    let says = desk.panel.says().unwrap().to_string();
    assert_eq!(says, "The knobs and sliders answer again: slider A goes to where its knob stands");
    desk.wait(100);
    assert!((desk.at(Control::Slider(A)) - 0.4).abs() < 1e-6);
    desk.wait(610);
    assert_eq!(desk.at(Control::Slider(A)), 1.0);
}

/// What a hand did just before the cable came out isn't lost.
#[test]
fn the_last_move_before_the_board_goes_still_arrives() {
    let mut desk = Desk::started();
    desk.here([4095; KNOBS]);
    desk.wait(2_000);
    desk.moved(Knob::SliderB, 0);
    desk.wait(5);
    desk.news(News::Gone(Away::Unplugged));
    desk.wait(50);
    assert_eq!(desk.at(Control::Slider(B)), 0.0);
}

#[test]
fn a_knob_that_only_trembled_while_the_board_was_away_is_not_named() {
    let mut desk = Desk::started();
    desk.here([2000; KNOBS]);
    desk.wait(2_000);
    desk.news(News::Gone(Away::Silent));
    while desk.panel.says().is_some() {}
    desk.here([2004; KNOBS]);
    assert_eq!(desk.panel.says().unwrap().to_string(), "The knobs are there");
}

/// Four of the six places of the effect switch have no effect yet.
#[test]
fn a_place_without_an_effect_turns_it_off() {
    let mut desk = Desk::started();
    desk.press(Key::Effect);
    assert_eq!(desk.at(Control::Echo(A)), 1.0);
    for effect in 3..=6 {
        desk.news(News::Chosen { choice: Choice { effect, channel: 1 }, at: desk.now });
        desk.press(Key::Effect);
        desk.press(Key::Longer);
        desk.news(News::Turned { clicks: 5, at: desk.now });
        let orders = desk.panel.orders([0.0; 6], 0);
        assert_eq!((orders.on, orders.blink, orders.beat, orders.time, orders.choice.effect), (0, 0, 0, 0, effect));
        assert_eq!((desk.at(Control::Echo(A)), desk.at(Control::Reverb(A))), (0.0, 0.0));
    }
    // Nothing starts by itself, and the time of the echo is still there.
    desk.news(News::Chosen { choice: Choice { effect: 1, channel: 1 }, at: desk.now });
    assert_eq!((desk.at(Control::Echo(A)), desk.at(Control::EchoBeats)), (0.0, 0.5));
}

/// The way of a walk depends on the time, and not on how often somebody calls.
#[test]
fn a_walk_is_the_same_at_every_rhythm() {
    for every in [1, 3, 5, 10] {
        let mut desk = Desk::started();
        desk.news(News::Gone(Away::Silent));
        let mut places = [0; KNOBS];
        places[Knob::Main.number() as usize] = 4095;
        desk.here(places);
        for _ in 0..600 / every {
            desk.now += every * MS;
            desk.panel.tick(desk.now, &mut |c, v| _ = desk.told.insert(c, v));
        }
        assert!((desk.at(Control::Main) - 0.6).abs() < 1e-6, "every {every} ms: {}", desk.at(Control::Main));
    }
}

#[test]
fn a_hand_takes_over_from_a_walk_without_a_jump() {
    let mut desk = Desk::started();
    desk.news(News::Gone(Away::Silent));
    let mut places = [0; KNOBS];
    places[Knob::SliderA.number() as usize] = 4095;
    desk.here(places);
    let slider = Control::Slider(A);
    desk.wait(300);
    let mut last = desk.at(slider);
    // The hand pulls it down to 0 in 400 ms. The volume goes down with it, from where it is, and is closed no later than the
    // slider.
    for i in 1..=400_u32 {
        desk.moved(Knob::SliderA, (4095 - 4095 * i / 400) as u16);
        desk.wait(1);
        let now = desk.at(slider);
        assert!(now <= last && last - now < 0.004, "{i}: {last} to {now}");
        last = now;
    }
    assert_eq!(last, 0.0);
    // From then on the hand has it, and there is nothing left to walk.
    desk.moved(Knob::SliderA, 1_000);
    desk.wait(20);
    assert!((f64::from(desk.at(slider)) - Marks::default().value(Knob::SliderA, 1_000)).abs() < 1e-6);
}

#[test]
fn knobs_that_moved_while_the_converter_was_silent_walk_too() {
    let mut desk = Desk::started();
    desk.news(News::Fault(Fault::NoKnobs));
    desk.wait(500);
    desk.moved(Knob::Main, 4095);
    desk.moved(Knob::Phones, 2048);
    desk.wait(100);
    assert!((desk.at(Control::Main) - 0.1).abs() < 1e-6);
    let says: Vec<String> = std::iter::from_fn(|| desk.panel.says()).map(|say| say.to_string()).collect();
    let back =
        "The knobs and sliders answer again: the main volume and the headphones volume go to where their knobs stand";
    assert_eq!(says, ["The knobs are there", "The knobs and sliders don't answer", back]);
    // The next move is a hand again.
    desk.moved(Knob::SliderA, 4095);
    desk.wait(50);
    assert_eq!(desk.at(Control::Slider(A)), 1.0);
}

#[test]
fn when_nobody_hears_it_everything_is_there_at_once() {
    let mut desk = Desk::started();
    desk.news(News::Gone(Away::Silent));
    desk.here([4095; KNOBS]);
    desk.panel.silent();
    assert!(!desk.panel.is_walking());
    desk.told.clear();
    desk.panel.tick(desk.now, &mut |c, v| _ = desk.told.insert(c, v));
    assert_eq!(desk.told.len(), Control::ALL.len() - 2, "the mixer is told everything again");
    assert_eq!((desk.at(Control::Main), desk.at(Control::Low(B))), (1.0, 1.0));
}

/// A script has the last word until somebody moves the knob. Then the control goes there from where the script left it.
#[test]
fn a_knob_takes_its_control_back_from_a_script_slowly() {
    let mut desk = Desk::started();
    desk.here([4095; KNOBS]);
    desk.wait(2_000);
    let slider = Control::Slider(A);
    desk.panel.put_aside(slider, 0.0);
    desk.wait(100);
    desk.here([4090; KNOBS]);
    desk.wait(100);
    assert!(!desk.panel.is_walking());
    // While the converter is silent, nobody sees the hand. Then only the knob that moved takes its control back.
    desk.news(News::Fault(Fault::NoKnobs));
    desk.wait(100);
    desk.moved(Knob::GainB, 4000);
    desk.wait(100);
    assert_eq!(desk.at(slider), 1.0, "nothing was told since the script");
    desk.moved(Knob::SliderA, 4000);
    desk.wait(300);
    assert!((desk.at(slider) - 0.3).abs() < 1e-6, "{}", desk.at(slider));
    // Another script takes it from the walk, and then the hand closes it.
    desk.panel.put_aside(slider, 0.8);
    desk.wait(300);
    desk.moved(Knob::SliderA, 0);
    desk.wait(10);
    assert_eq!(desk.at(slider), 0.0);
}

/// News that make no sense, in any order, at any time.
#[test]
fn random_news_never_give_a_number_outside_its_range() {
    let mut random = mixer_bench::signals::Random::new(7);
    let mut below = |n: u64| random.below(n as usize) as u64;
    for _ in 0..200 {
        let mut panel = Panel::new(Marks::default());
        let mut now = below(1 << 40);
        for _ in 0..500 {
            now = if below(50) == 0 { below(u64::MAX >> 1) } else { now + below(4_000) };
            let at = if below(4) == 0 { below(1 << 41) } else { now };
            let choice = Choice { effect: below(16) as u8, channel: below(16) as u8 };
            let key = Key::ALL[below(7) as usize];
            let news = match below(12) {
                0 => News::Here {
                    again: below(2) == 0,
                    waiting: below(1 << 16) as u16,
                    flags: Flags(below(256) as u8),
                    places: (below(3) > 0).then(|| [0; KNOBS].map(|_| below(1 << 16) as u16)),
                    choice,
                    at,
                },
                1..=4 => News::Moved { knob: Knob::ALL[below(16) as usize], place: below(1 << 16) as u16, at },
                5 | 6 => News::Down { key, at },
                7 => News::Up { key, at, why: Why::Missed },
                8 => News::Turned { clicks: (below(1 << 33) as i64 - (1 << 32)) as i32 >> below(32), at },
                9 => News::Chosen { choice, at },
                10 => News::Fault([Fault::NoKnobs, Fault::Confused, Fault::Missed { unseen: 9 }][below(3) as usize]),
                _ => News::Gone(Away::Restarted),
            };
            let mut check = |control: Control, value: f32| {
                let (low, _, high) = control.range();
                assert!((low..=high).contains(&value), "{control:?} got {value} after {news:?}");
            };
            if below(8) == 0 {
                // Any number at all, also one that isn't a number.
                let control = Control::ALL[below(Control::ALL.len() as u64) as usize];
                panel.put_aside(control, f32::from_bits(below(1 << 32) as u32));
            }
            panel.news(&news, now, &mut check);
            panel.tick(now + below(20_000), &mut check);
            if below(40) == 0 {
                panel.silent();
            }
            panel.orders([0.0; 6].map(|_| f32::from_bits(below(1 << 32) as u32)), 0);
            let _ = panel.says().map(|say| say.to_string());
        }
    }
}
