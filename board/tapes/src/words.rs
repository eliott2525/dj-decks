use board_message::{Away, Button, Fault, Flags, News, Why};

use crate::Told;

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
        News::Here { again, waiting, flags } => {
            let (simulated, wheel, hung) =
                (flags.has(Flags::SIMULATED), flags.has(Flags::WHEEL), flags.has(Flags::HUNG));
            format!("here again={again} waiting={waiting} simulated={simulated} wheel={wheel} hung={hung}")
        }
        News::Down { button, at } => format!("down {} made={at}", button.name()),
        News::Up { button, at, why } => format!("up {} made={at} why={}", button.name(), why_word(*why)),
        News::Browse { clicks, at } => format!("browse {clicks:+} made={at}"),
        News::Wheel { steps, place, at } => format!("wheel {steps:+} place={place} made={at}"),
        News::Tempo { place, at } => format!("tempo {place} made={at}"),
        News::Fault(fault) => match fault {
            Fault::Missed { unseen } => format!("fault missed unseen={unseen}"),
            Fault::Confused => "fault confused".into(),
            Fault::TooLate { button } => format!("fault too-late {}", button.name()),
            Fault::TempoTracks { apart } => format!("fault tempo-tracks apart={apart}"),
            Fault::NoWheel => "fault no-wheel".into(),
            Fault::NoLights => "fault no-lights".into(),
            Fault::Unreadable(why) => format!("fault unreadable {why:?}"),
        },
        News::Gone(away) => format!("gone {}", away_word(*away)),
    };
    format!("{at} {what}")
}

pub(crate) fn why_word(why: Why) -> &'static str {
    match why {
        Why::Finger => "finger",
        Why::Missed => "missed",
        Why::Gone => "gone",
    }
}

pub(crate) fn away_word(away: Away) -> &'static str {
    match away {
        Away::Unplugged => "unplugged",
        Away::Silent => "silent",
        Away::Restarted => "restarted",
    }
}

/// The same for a person, with what the player has to do.
pub fn story(news: &News) -> String {
    let does = |button: Button, down: bool| match (button, down) {
        (Button::Cue, true) => "with the track paused at the cue point, it plays from there",
        (Button::Cue, false) => "the track goes back to the cue point and stops",
        (Button::Play, true) => "Play or Pause",
        (Button::LoopIn, true) => "marks the start of a loop",
        (Button::LoopOut, true) => "makes the loop, or leaves it",
        (Button::Four, true) => "a loop of 4 beats, or half the loop",
        (Button::Eight, true) => "a loop of 8 beats, or twice the loop",
        (Button::Knob, true) => "opens a name, or loads the song when it comes up",
        (Button::Hand, true) => "the track follows the hand",
        (Button::Hand, false) => "the track plays on by itself",
        _ => "",
    };
    match news {
        News::Here { again, waiting, flags } => {
            let back = if *again { "The board is back" } else { "The board is there" };
            let hands = if flags.has(Flags::SIMULATED) { " (SIMULATED hands)" } else { "" };
            let wait = if waiting.is_empty() { "".into() } else { format!(". Held, but not counted: {waiting}") };
            let hung = if flags.has(Flags::HUNG) { ". Its program had stopped" } else { "" };
            format!("{back}{hands}{hung}{wait}")
        }
        News::Down { button, .. } => format!("{:<10} down   {}", button.name(), does(*button, true)),
        News::Up { button, why, .. } => {
            let who = match why {
                Why::Finger => "",
                Why::Missed => "LET GO BY THE PLAYER, its release was missed. ",
                Why::Gone => "LET GO BY THE PLAYER, the board is gone. ",
            };
            format!("{:<10} up     {who}{}", button.name(), does(*button, false))
        }
        News::Browse { clicks, .. } => format!("browse     {clicks:+}"),
        News::Wheel { steps, .. } => format!("wheel      {steps:+} steps"),
        News::Tempo { place, .. } => format!("tempo      {:.1}% of the way", f64::from(*place) / 655.2),
        News::Fault(fault) => {
            let more = match fault {
                Fault::Missed { unseen } => format!("   ({unseen} changes went by unseen, a message holds 8)"),
                _ => String::new(),
            };
            format!("ERROR ON THE SCREEN: {fault}{more}")
        }
        News::Gone(away) => away_story(*away).into(),
    }
}

pub(crate) fn away_story(away: Away) -> &'static str {
    match away {
        Away::Unplugged => "The cable is out",
        Away::Silent => "The board says nothing any more",
        Away::Restarted => "The board started again",
    }
}
