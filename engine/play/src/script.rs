//! The language of the scripts: one action per line, with its time. `README.md` says what each one does.

use deck_core::{BEATS_MAX, BEATS_MIN, BEND_MAX, Press, TEMPO_MAX};
use deck_live::Nanos;

/// The scripts that are built in: name, what it plays, and its text.
pub const BUILT_IN: [(&str, &str, &str); 6] = [
    (
        "everything",
        "each kind of playback in its own section, then all of them together",
        include_str!("../scripts/everything.txt"),
    ),
    ("plain", "Play only, for the 30 minutes", include_str!("../scripts/plain.txt")),
    ("key-lock", "key lock, with a steady tempo and with a moving one", include_str!("../scripts/key-lock.txt")),
    (
        "tiny-loops",
        "loops down to 1/32 of a beat, with and without key lock",
        include_str!("../scripts/tiny-loops.txt"),
    ),
    ("scratch", "a hand on the wheel, slow and fast, and on its edge", include_str!("../scripts/scratch.txt")),
    ("jumps", "beat jumps, with and without key lock and a loop", include_str!("../scripts/jumps.txt")),
];

/// The longest script, and the longest time to play: a day.
pub const LONGEST: f64 = 86_400.0;

/// Each section keeps 40 kB of times.
const MOST_SECTIONS: usize = 200;
/// With `nowhere`, all of them are in memory at once.
const MOST_SONGS: usize = 20;
/// A shorter script would only load tracks.
const SHORTEST: Nanos = 10_000_000;
/// A hand that 'end' interrupts lets go this long before.
const HANDS_OFF: Nanos = 20_000_000;

#[derive(Debug, Clone)]
pub enum Action {
    /// The same track again, or another one: its place in [`Script::songs`].
    Load(Option<usize>),
    Press(Press),
    /// A hand on top of the wheel.
    Scratch(Turns),
    /// A hand on the edge of the wheel.
    Edge(Turns),
}

/// A hand that goes there and back again and again.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Turns {
    pub lasts: Nanos,
    /// How far it goes, in seconds of music.
    pub width: f64,
    /// How often it goes there and back, in one second.
    pub times: f64,
}

impl Turns {
    /// Where the hand is after this time, in seconds of music. It starts and ends each way without a jerk.
    pub fn at(&self, after: Nanos) -> f64 {
        let turns = after.min(self.lasts) as f64 / 1e9 * self.times;
        self.width * 0.5 * (1.0 - (std::f64::consts::TAU * turns.fract()).cos())
    }
}

#[derive(Debug, Clone)]
pub struct Step {
    /// Since the start of the script.
    pub at: Nanos,
    pub action: Action,
}

#[derive(Debug, Clone)]
pub struct Script {
    /// In the order of time. Two at the same time are in the order of the lines.
    pub steps: Vec<Step>,
    /// The names of the sections, in the order in which they first appear.
    pub names: Vec<String>,
    /// From when on each section counts, as a place in `names`. The first one is at 0.
    changes: Vec<(Nanos, usize)>,
    /// Never 0.
    pub length: Nanos,
    /// The other songs that it loads, as somebody would name them after the options.
    pub songs: Vec<String>,
}

impl Script {
    /// No action, one section, and no end: for the keyboard.
    pub fn without_end(name: &str) -> Script {
        Script {
            steps: Vec::new(),
            names: vec![name.into()],
            changes: vec![(0, 0)],
            length: Nanos::MAX,
            songs: Vec::new(),
        }
    }

    /// The section at this time since the start, also after the script has started again.
    pub fn section_at(&self, since: Nanos) -> usize {
        let since = since % self.length;
        let next = self.changes.partition_point(|(at, _)| *at <= since);
        self.changes[next.saturating_sub(1)].1
    }

    /// Whether the script itself puts its first track on the deck at its start.
    pub fn loads_at_start(&self) -> bool {
        self.steps.iter().take_while(|step| step.at == 0).any(|step| matches!(step.action, Action::Load(None)))
    }

    /// Reads a script. The error says in which line the mistake is, and what to write instead.
    pub fn read(text: &str) -> Result<Script, String> {
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        let mut lines = Vec::new();
        for (index, line) in text.lines().enumerate() {
            let line = without_comment(line).trim();
            if !line.is_empty() {
                let (at, what) = read_line(line).map_err(|err| format!("line {}: {err}", index + 1))?;
                lines.push((at, index + 1, what));
            }
        }
        lines.sort_by_key(|(at, ..)| *at);
        put_together(lines)
    }
}

/// A comment starts at the beginning of a line or after a space. The name of a song can have the sign inside, as in
/// "day #1.wav", so after `load` a comment also needs a space after the sign.
fn without_comment(line: &str) -> &str {
    let mut words = line.split_whitespace();
    let is_load = words.next().is_some_and(|time| !time.starts_with('#')) && words.next() == Some("load");
    let mut before = ' ';
    for (at, sign) in line.char_indices() {
        let alone = || line[at + 1..].chars().next().is_none_or(char::is_whitespace);
        if sign == '#' && before.is_whitespace() && (!is_load || alone()) {
            return &line[..at];
        }
        before = sign;
    }
    line
}

enum Line {
    Section(String),
    Action(Action),
    /// Loads another song.
    Load(String),
    End,
}

/// `lines` are in the order of time, each with the number of its line.
fn put_together(lines: Vec<(Nanos, usize, Line)>) -> Result<Script, String> {
    let mut script = Script { steps: Vec::new(), names: Vec::new(), changes: Vec::new(), length: 0, songs: Vec::new() };
    let mut end: Option<Nanos> = None;
    let mut last = 0;
    // Until when the top and the edge of the wheel are in use, and by which line.
    let mut busy = [(0, 0); 2];
    for (at, number, line) in lines {
        if let Some(end) = end
            && at > end
        {
            return Err(format!("line {number}: this is after the end of the script, at {} s", end as f64 / 1e9));
        }
        let mut finished = at;
        match line {
            Line::End if end.is_some() => return Err(format!("line {number}: the script has two lines with 'end'")),
            Line::End => end = Some(at),
            Line::Section(name) => {
                if script.changes.is_empty() && at > 0 {
                    script.names.push("start".into());
                    script.changes.push((0, 0));
                }
                let place = script.names.iter().position(|known| *known == name).unwrap_or_else(|| {
                    script.names.push(name);
                    script.names.len() - 1
                });
                if script.names.len() > MOST_SECTIONS {
                    return Err(format!("line {number}: a script can have at most {MOST_SECTIONS} sections"));
                }
                script.changes.push((at, place));
            }
            Line::Load(song) => {
                let place = script.songs.iter().position(|known| *known == song).unwrap_or_else(|| {
                    script.songs.push(song);
                    script.songs.len() - 1
                });
                if script.songs.len() > MOST_SONGS {
                    return Err(format!("line {number}: a script can load at most {MOST_SONGS} other songs"));
                }
                script.steps.push(Step { at, action: Action::Load(Some(place)) });
            }
            Line::Action(action) => {
                if let Action::Scratch(turns) | Action::Edge(turns) = &action {
                    finished = at + turns.lasts;
                    let (what, busy) = match action {
                        Action::Scratch(_) => ("scratch", &mut busy[0]),
                        _ => ("edge", &mut busy[1]),
                    };
                    if at < busy.0 {
                        return Err(format!(
                            "line {number}: the '{what}' of line {} goes on until {} s, and there is only one hand",
                            busy.1,
                            busy.0 as f64 / 1e9
                        ));
                    }
                    *busy = (finished, number);
                }
                script.steps.push(Step { at, action });
            }
        }
        last = last.max(finished);
    }
    if script.changes.is_empty() {
        script.names.push("start".into());
        script.changes.push((0, 0));
    }
    script.length = end.unwrap_or(last + 1_000_000_000);
    if script.length < SHORTEST {
        return Err(format!(
            "the script ends at {} s, and it must last at least {} s. Give 'end' a later time",
            script.length as f64 / 1e9,
            SHORTEST as f64 / 1e9
        ));
    }
    // The track follows a hand for a moment after it lets go, and the next round must not begin with that.
    let hands_off = script.length.saturating_sub(HANDS_OFF);
    for step in &mut script.steps {
        if let Action::Scratch(turns) | Action::Edge(turns) = &mut step.action {
            turns.lasts = turns.lasts.min(hands_off.saturating_sub(step.at));
        }
    }
    Ok(script)
}

fn read_line(line: &str) -> Result<(Nanos, Line), String> {
    let mut words = line.split_whitespace();
    let time = words.next().unwrap_or_default();
    let at = number(time).filter(|at| (0.0..=LONGEST).contains(at)).ok_or_else(|| {
        format!("it must start with a time in seconds, from 0 to {LONGEST}, and not with '{}'", short(time))
    })?;
    let action = words.next().ok_or("there is a time, but no action after it. For example: '2.5 play'")?;
    // The name of a song stays as it is, also with two spaces in it.
    let song = line[time.len()..].trim_start()[action.len()..].trim();
    if action == "load" && !song.is_empty() {
        return Ok((nanos(at), Line::Load(song.into())));
    }
    let rest: Vec<&str> = words.collect();
    Ok((nanos(at), read_action(action, &rest)?))
}

fn read_action(action: &str, rest: &[&str]) -> Result<Line, String> {
    let bare = |press: Press| match rest {
        [] => Ok(Line::Action(Action::Press(press))),
        [extra, ..] => Err(format!("'{action}' stands alone, without '{}'", short(extra))),
    };
    let switch = |press: fn(bool) -> Press| match rest {
        ["on"] => Ok(Line::Action(Action::Press(press(true)))),
        ["off"] => Ok(Line::Action(Action::Press(press(false)))),
        _ => Err(format!("write '{action} on' or '{action} off'")),
    };
    // One number, inside its limits.
    let one = |read: fn(&str) -> Option<f64>, fits: &dyn Fn(f64) -> bool, limits: &str| {
        match rest {
            [text] => read(text).filter(|n| fits(*n)),
            _ => None,
        }
        .ok_or_else(|| format!("'{action}' needs {limits}"))
    };
    let press = |press| Ok(Line::Action(Action::Press(press)));

    match action {
        "section" => {
            let name = rest.join(" ");
            if name.is_empty() || name.chars().count() > 60 || name.chars().any(char::is_control) {
                return Err("'section' needs a name of at most 60 letters".into());
            }
            Ok(Line::Section(name))
        }
        "end" if rest.is_empty() => Ok(Line::End),
        "end" => Err("'end' stands alone: its time is the length of the script".into()),
        "load" => Ok(Line::Action(Action::Load(None))),
        "play" => bare(Press::Play),
        "cue-down" => bare(Press::CueDown),
        "cue-up" => bare(Press::CueUp),
        "loop-in" => bare(Press::LoopIn),
        "loop-out" => bare(Press::LoopOut),
        "loop-exit" => bare(Press::LoopExit),
        "halve" => bare(Press::LoopHalve),
        "double" => bare(Press::LoopDouble),
        "quantize" => switch(Press::Quantize),
        "key-lock" => switch(Press::KeyLock),
        "slip" => switch(Press::Slip),
        "tempo" => {
            let most = TEMPO_MAX * 100.0;
            press(Press::Tempo(one(number, &|n| n.abs() <= most, "a percentage from -16 to 16")? / 100.0))
        }
        "bend" => {
            let most = BEND_MAX * 100.0;
            press(Press::Bend(one(number, &|n| n.abs() <= most, "a percentage from -16 to 16")? / 100.0))
        }
        "loop" => {
            let fits = |n: f64| (BEATS_MIN..=BEATS_MAX).contains(&n);
            press(Press::LoopBeats(one(beats, &fits, "a number of beats from 1/32 to 64")?))
        }
        "jump" => {
            let fits = |n: f64| (BEATS_MIN..=BEATS_MAX).contains(&n.abs());
            press(Press::Jump(one(beats, &fits, "a number of beats from 1/32 to 64, or from -1/32 to -64")?))
        }
        "scratch" => Ok(Line::Action(Action::Scratch(turns(action, rest)?))),
        "edge" => Ok(Line::Action(Action::Edge(turns(action, rest)?))),
        _ => Err(format!("'{}' is not an action. The list is in engine/play/README.md", short(action))),
    }
}

fn turns(action: &str, rest: &[&str]) -> Result<Turns, String> {
    let numbers: Option<Vec<f64>> = rest.iter().map(|text| number(text)).collect();
    match numbers.as_deref() {
        Some(&[seconds, width, times])
            if (0.001..=LONGEST).contains(&seconds)
                && (0.0..=60_000.0).contains(&width)
                && (0.0..=100.0).contains(&times) =>
        {
            Ok(Turns { lasts: nanos(seconds), width: width / 1000.0, times })
        }
        _ => Err(format!(
            "'{action}' needs three numbers: how long (0.001 s or more), how far (0 to 60000 ms) and how often in a \
             second (0 to 100). For example: '{action} 4 100 2'"
        )),
    }
}

/// A number that is one: not infinite, and not "nan".
pub fn number(text: &str) -> Option<f64> {
    text.parse().ok().filter(|n: &f64| n.is_finite())
}

/// A number of beats, also written as `1/32`.
fn beats(text: &str) -> Option<f64> {
    match text.split_once('/') {
        Some((top, bottom)) => Some(number(top)? / number(bottom)?).filter(|n| n.is_finite()),
        None => number(text),
    }
}

fn nanos(seconds: f64) -> Nanos {
    (seconds * 1e9).round() as Nanos
}

/// A word for a message, cut when it is long.
pub fn short(word: &str) -> String {
    let clean: String = word.chars().map(|c| if c.is_control() { '?' } else { c }).take(40).collect();
    if word.chars().count() > 40 { clean + "..." } else { clean }
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: Nanos = 1_000_000_000;

    #[test]
    fn built_in_scripts_can_be_read() {
        for (name, _, text) in BUILT_IN {
            let script = Script::read(text).unwrap_or_else(|err| panic!("{name}: {err}"));
            assert!(!script.steps.is_empty(), "{name}");
        }
        let everything = Script::read(BUILT_IN[0].2).unwrap();
        assert!((60 * S..=120 * S).contains(&everything.length));
    }

    #[test]
    fn lines_in_any_order_with_comments_and_fractions() {
        let script =
            Script::read("2 jump -1/32\n\n0 play # now\r\n2 tempo -8\n1 section two words # x\n3 end").unwrap();
        assert_eq!(script.names, ["start", "two words"]);
        assert_eq!(script.length, 3 * S);
        assert_eq!(script.steps.iter().map(|step| step.at).collect::<Vec<_>>(), [0, 2 * S, 2 * S]);
        assert!(matches!(script.steps[1].action, Action::Press(Press::Jump(n)) if n == -1.0 / 32.0));
        assert!(matches!(script.steps[2].action, Action::Press(Press::Tempo(n)) if n == -0.08));
    }

    #[test]
    fn the_end_comes_a_second_after_the_last_action_has_finished() {
        assert_eq!(Script::read("").unwrap().length, S);
        assert_eq!(Script::read("0 scratch 4 100 2\n1 play").unwrap().length, 5 * S);
    }

    #[test]
    fn sections_come_back_in_each_round() {
        let script = Script::read("0 section a\n1 section b\n2 section a\n3 end").unwrap();
        assert_eq!(script.names, ["a", "b"]);
        let at = |tenths: u64| script.section_at(tenths * S / 10);
        assert_eq!([at(0), at(9), at(10), at(20), at(30), at(40), at(3010)], [0, 0, 1, 0, 0, 1, 1]);
    }

    #[test]
    fn mistakes_name_their_line() {
        for (text, line) in [
            ("0 play\nplay", 2),
            ("nan play", 1),
            ("inf play", 1),
            ("-1 play", 1),
            ("1e30 play", 1),
            ("1", 1),
            ("0 dance", 1),
            ("0 play now", 1),
            ("0 tempo", 1),
            ("0 tempo 17", 1),
            ("0 tempo nan", 1),
            ("0 loop 1/0", 1),
            ("0 loop 1/64", 1),
            ("0 loop -4", 1),
            ("0 jump 0", 1),
            ("0 slip maybe", 1),
            ("0 scratch 1 100", 1),
            ("0 scratch 0 100 2", 1),
            ("0 scratch 2 100 2\n1 scratch 1 100 2", 2),
            ("1 end\n2 play", 2),
            ("1 end\n1 end", 2),
            ("0 section", 1),
        ] {
            let err = Script::read(text).unwrap_err();
            assert!(err.starts_with(&format!("line {line}:")), "{text:?}: {err}");
        }
        assert!(Script::read("0 end").is_err() && Script::read("0 play\n0.0099 end").is_err());
        assert!(Script::read("0 play\n0.01 end").is_ok());
        assert!(Script::read(&format!("0 {}", "x".repeat(1_000_000))).unwrap_err().len() < 200);
    }

    #[test]
    fn a_hand_goes_there_and_back() {
        let turns = Turns { lasts: 2 * S, width: 0.1, times: 2.0 };
        for (at, want) in [(0, 0.0), (S / 4, 0.1), (S / 2, 0.0), (2 * S, 0.0), (9 * S, 0.0)] {
            assert!((turns.at(at) - want).abs() < 1e-9, "{at}");
        }
    }
}
