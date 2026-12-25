//! The news of the mixer's board in words.
use board_message::mixer::{Choice, Fault, KEPT, Key, News, PLACES};
use board_message::{Flags, Why};

use crate::Told;
use crate::words::{away_story, away_word, why_word};

pub(crate) fn told(at: u64, news: &News) -> Told {
    let made = match news {
        News::Down { at, .. } | News::Up { at, .. } => Some(*at),
        _ => None,
    };
    Told { at, made, line: news_line(at, news), story: story(news) }
}

/// One line for the files next to the tapes. Programs compare these, so the words stay.
pub fn news_line(at: u64, news: &News) -> String {
    let what = match news {
        News::Here { again, waiting, flags, places, choice, at } => {
            let (simulated, hung) = (flags.has(Flags::SIMULATED), flags.has(Flags::HUNG));
            let places = places.map_or("none".into(), |all| all.map(|place| place.to_string()).join(","));
            let Choice { effect, channel } = choice;
            let waiting = keys(*waiting);
            format!(
                "here again={again} waiting={waiting} simulated={simulated} hung={hung} effect={effect} channel={channel} \
                 places={places} made={at}"
            )
        }
        News::Moved { knob, place, at } => format!("moved {knob:?} {place} made={at}"),
        News::Down { key, at } => format!("down {key:?} made={at}"),
        News::Up { key, at, why } => format!("up {key:?} made={at} why={}", why_word(*why)),
        News::Turned { clicks, at } => format!("turned {clicks:+} made={at}"),
        News::Chosen { choice, at } => format!("chosen effect={} channel={} made={at}", choice.effect, choice.channel),
        News::Fault(fault) => match fault {
            Fault::Missed { unseen } => format!("fault missed unseen={unseen}"),
            Fault::Confused => "fault confused".into(),
            Fault::TooLate { key } => format!("fault too-late {key:?}"),
            Fault::NoKnobs => "fault no-knobs".into(),
            Fault::NoLights => "fault no-lights".into(),
            Fault::Unreadable(why) => format!("fault unreadable {why:?}"),
        },
        News::Gone(away) => format!("gone {}", away_word(*away)),
    };
    format!("{at} {what}")
}

/// The names of all keys whose bit is set.
fn keys(down: u16) -> String {
    let name = |n| Key::from_number(n).map_or(format!("number-{n}"), |key| format!("{key:?}"));
    let names: Vec<_> = (0..16).filter(|n| down >> n & 1 == 1).map(name).collect();
    if names.is_empty() { "none".into() } else { names.join("+") }
}

/// The same for a person, with what the mixer has to do.
pub fn story(news: &News) -> String {
    let does = |key: Key| match key {
        Key::CueA => "channel A in the headphones, on or off",
        Key::CueB => "channel B in the headphones, on or off",
        Key::Effect => "the effect, on or off",
        Key::Tap => "one beat of the tempo",
        Key::Shorter => "a shorter time for the effect",
        Key::Longer => "a longer time for the effect",
        Key::Time => "",
    };
    let part = |place: u16| format!("{:.1}% of the way", f64::from(place) * 100.0 / f64::from(PLACES));
    match news {
        News::Here { again, waiting, flags, places, choice, .. } => {
            let back = if *again { "The board is back" } else { "The board is there" };
            let hands = if flags.has(Flags::SIMULATED) { " (SIMULATED hands)" } else { "" };
            let hung = if flags.has(Flags::HUNG) { ". Its program had stopped" } else { "" };
            let wait = if *waiting == 0 { "".into() } else { format!(". Held, but not counted: {}", keys(*waiting)) };
            let knobs = if places.is_some() { "It says where all knobs stand" } else { "It can't read its knobs" };
            format!("{back}{hands}{hung}{wait}. {knobs}. {}", chosen(choice))
        }
        News::Moved { knob, place, .. } => format!("{:<11} {}", knob.name(), part(*place)),
        News::Down { key, .. } => format!("{:<11} down   {}", key.name(), does(*key)),
        News::Up { key, why, .. } => {
            let who = match why {
                Why::Finger => "",
                Why::Missed => "LET GO BY THE MIXER, its release was missed",
                Why::Gone => "LET GO BY THE MIXER, the board is gone",
            };
            format!("{:<11} up     {who}", key.name())
        }
        News::Turned { clicks, .. } => format!("TIME        {clicks:+}"),
        News::Chosen { choice, .. } => chosen(choice),
        News::Fault(fault) => {
            let more = match fault {
                Fault::Missed { unseen } => format!("   ({unseen} changes went by unseen, a message holds {KEPT})"),
                _ => String::new(),
            };
            format!("ERROR ON THE SCREEN: {fault}{more}")
        }
        News::Gone(away) => away_story(*away).into(),
    }
}

fn chosen(choice: &Choice) -> String {
    let effect = match choice.effect {
        0 => "not known".into(),
        1 => "echo".into(),
        2 => "reverb".into(),
        other => format!("number {other}"),
    };
    let channel = match choice.channel {
        0 => "not known".into(),
        1 => "A".into(),
        2 => "B".into(),
        3 => "A and B".into(),
        other => format!("number {other}"),
    };
    format!("Effect: {effect}. Channel: {channel}")
}
