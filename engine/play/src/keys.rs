//! Plays with the keyboard: reads keys from the terminal or from a keyboard device, and turns them into presses with the
//! same code as the window.

use crate::buttons::{Buttons, Key};
use crate::grid::Grid;
use crate::options::Options;
use crate::os::{self, KeyByKey, wait_for_keys};
use crate::report::say;
use deck_core::{Press, State};
use deck_live::{Nanos, Remote, Report};
use std::fs::File;
use std::io::{ErrorKind, Read, Write};
use std::ops::ControlFlow;

const MS: Nanos = 1_000_000;
/// Without releases: how long a tap on Cue lasts, and a nudge after its last press or repeat.
const TAP: Nanos = 50 * MS;
const NUDGE: Nanos = 200 * MS;
/// Without releases: the same key again within this time is the computer that repeats it, and no new press.
const REPEAT: Nanos = 100 * MS;
/// An Esc that nothing follows for this long is the key. Otherwise it begins the name of another key.
const ALONE: Nanos = 50 * MS;
const STATUS: Nanos = 100 * MS;
/// How long the question lasts whether another song may replace the one that plays.
const SURE: Nanos = 3000 * MS;

/// Arrows, as the letters that a terminal ends them with, moved out of the way of real letters.
const UP: char = '↑';
const DOWN: char = '↓';
const RIGHT: char = '→';
const LEFT: char = '←';

/// What happened on a keyboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Event {
    Down(char, bool),
    Up(char),
    Shift(bool),
    /// From here on we don't know what is held.
    Lost,
    Quit,
}

/// The key of the window, with or without Shift.
fn key(name: char, shift: bool) -> Option<Key> {
    Some(match (name, shift) {
        (' ', _) => Key::Space,
        ('c', _) => Key::C,
        ('q', _) => Key::Q,
        ('i', _) => Key::I,
        ('o', _) => Key::O,
        ('k', _) => Key::K,
        ('r', _) => Key::R,
        ('l', _) => Key::L,
        ('h', _) => Key::H,
        ('d', _) => Key::D,
        ('n', _) => Key::N,
        ('m', _) => Key::M,
        ('s', _) => Key::S,
        (UP, false) => Key::TempoUp,
        (UP, true) => Key::TempoUpBig,
        (DOWN, false) => Key::TempoDown,
        (DOWN, true) => Key::TempoDownBig,
        (LEFT, false) => Key::JumpBack,
        (LEFT, true) => Key::JumpHalve,
        (RIGHT, false) => Key::JumpForward,
        (RIGHT, true) => Key::JumpDouble,
        _ => return None,
    })
}

/// The keys that are held. When nobody tells us about releases, it decides itself when they come up.
struct Hands {
    buttons: Buttons,
    releases: bool,
    last: Option<(Key, Nanos)>,
    /// When a tap on Cue ends, and when a nudge does.
    cue_until: Option<Nanos>,
    nudge_until: Option<Nanos>,
}

impl Hands {
    fn new(releases: bool) -> Hands {
        let mut buttons = Buttons::new();
        // The deck starts with quantize on.
        buttons.toggle_quantize();
        Hands { buttons, releases, last: None, cue_until: None, nudge_until: None }
    }

    fn event(&mut self, event: Event, report: &Report, presses: &mut Vec<Press>) {
        match event {
            Event::Down(name, shift) => {
                let Some(key) = key(name, shift) else { return };
                if self.releases {
                    presses.extend(self.buttons.set_shift(shift));
                    presses.extend(self.buttons.down_for(key, report));
                } else {
                    self.tap(key, shift, report, presses);
                }
            }
            Event::Up(name) => presses.extend(key(name, false).and_then(|key| self.buttons.up(key))),
            Event::Shift(shift) => presses.extend(self.buttons.set_shift(shift)),
            Event::Lost => {
                presses.extend(self.buttons.focus_lost());
                self.buttons.set_shift(false);
                presses.push(self.buttons.stop_bend());
            }
            Event::Quit => {}
        }
    }

    fn tap(&mut self, key: Key, shift: bool, report: &Report, presses: &mut Vec<Press>) {
        let now = report.now;
        let nudge = matches!(key, Key::N | Key::M);
        let before = self.last.replace((key, now));
        if !key.repeats() && !nudge && before.is_some_and(|(old, when)| old == key && now.saturating_sub(when) < REPEAT)
        {
            return;
        }
        if nudge {
            // Not both at once, because nobody can say here that the first one came up.
            presses.extend(self.buttons.up(if key == Key::N { Key::M } else { Key::N }));
            presses.extend(self.buttons.set_shift(shift));
            presses.extend(self.buttons.down_for(key, report));
            self.nudge_until = Some(now + NUDGE);
        } else if key == Key::C {
            let held = self.buttons.up(Key::C);
            // The end of a Cue that Shift holds is all that this press does.
            let only_ends = held.is_some() && self.cue_until.take().is_none();
            presses.extend(held);
            if !only_ends {
                presses.extend(self.buttons.down_for(key, report));
                self.cue_until = (!shift).then_some(now + TAP);
            }
        } else {
            presses.extend(self.buttons.down_for(key, report));
            self.buttons.up(key);
        }
    }

    /// What comes up by itself.
    fn time(&mut self, now: Nanos, presses: &mut Vec<Press>) {
        if self.cue_until.take_if(|until| *until <= now).is_some() {
            presses.extend(self.buttons.up(Key::C));
        }
        if self.nudge_until.take_if(|until| *until <= now).is_some() {
            presses.extend(self.buttons.up(Key::N));
            presses.extend(self.buttons.up(Key::M));
        }
    }
}

/// The first key in what a terminal sent: how many bytes it has, and what it means to us. `None` when more has to come.
/// `alone` says that nothing more came for a while.
fn terminal_key(bytes: &[u8], alone: bool) -> Option<(usize, Option<Event>)> {
    match bytes {
        [] => None,
        [0x1B] => alone.then_some((1, Some(Event::Quit))),
        [0x1B, 0x1B, ..] => Some((1, Some(Event::Quit))),
        [0x1B, b'[', rest @ ..] => match rest.iter().position(|byte| (0x40..=0x7E).contains(byte)) {
            Some(end) => Some((end + 3, sequence(&rest[..end], rest[end]))),
            None => (alone || rest.len() > 100).then_some((bytes.len(), None)),
        },
        [0x1B, b'O'] if !alone => None,
        [0x1B, b'O', last, ..] => Some((3, sequence(&[], *last))),
        // A key together with Alt.
        [0x1B, _, ..] => Some((2, None)),
        [0x03, ..] => Some((1, Some(Event::Quit))),
        [byte, ..] => {
            let name = char::from(*byte);
            let event = byte.is_ascii().then(|| Event::Down(name.to_ascii_lowercase(), name.is_ascii_uppercase()));
            Some((1, event))
        }
    }
}

/// `ESC [ code ; modifiers : event u`, or a letter at the end for an arrow. Most terminals leave out parts of it.
fn sequence(middle: &[u8], last: u8) -> Option<Event> {
    let mut parts = std::str::from_utf8(middle).ok()?.split(';');
    let first = |part: Option<&str>| part.and_then(|part| part.split(':').next()?.parse::<u32>().ok());
    let code = first(parts.next());
    let modifiers = parts.next();
    // 1 is the first press, 2 is a repeat and 3 is a release.
    let up = modifiers.and_then(|part| part.split(':').nth(1)) == Some("3");
    let held = first(modifiers).unwrap_or(1).saturating_sub(1);
    let (shift, control) = (held & 1 != 0, held & 4 != 0);
    let name = match last {
        b'A' => UP,
        b'B' => DOWN,
        b'C' => RIGHT,
        b'D' => LEFT,
        // The terminal isn't in front any more.
        b'O' if middle.is_empty() => return Some(Event::Lost),
        b'u' => match code? {
            // Left and right Shift.
            57441 | 57447 => return Some(Event::Shift(!up)),
            27 => return (!up).then_some(Event::Quit),
            code => char::from_u32(code)?,
        },
        _ => return None,
    };
    if control {
        return (name == 'c' && !up).then_some(Event::Quit);
    }
    Some(if up { Event::Up(name) } else { Event::Down(name, shift) })
}

/// A keyboard that Linux gives us directly. Its codes are places on the keyboard, named as on an American one.
struct Device {
    file: File,
    /// Left and right.
    shift: [bool; 2],
    control: [bool; 2],
}

impl Device {
    fn open(path: &std::path::Path) -> Result<Device, String> {
        let shown = path.display();
        let file = File::open(path).map_err(|err| match err.kind() {
            ErrorKind::PermissionDenied => format!(
                "Linux doesn't let you read '{shown}'. The group 'input' may: 'sudo usermod -aG input $USER', then log in \
                 again"
            ),
            _ => format!("can't read the keyboard '{shown}': {err}"),
        })?;
        if !os::sends_keys(&file) {
            return Err(format!("'{shown}' isn't a keyboard. They are called /dev/input/event and a number"));
        }
        Ok(Device { file, shift: [false; 2], control: [false; 2] })
    }

    fn read(&mut self, events: &mut Vec<Event>) -> std::io::Result<()> {
        const SIZE: usize = os::EVENT_TIME + 8;
        let mut bytes = [0; SIZE * 64];
        // Linux only gives whole events.
        let count = self.file.read(&mut bytes)?;
        for [.., a, b, c, d, e, f, g, h] in bytes[..count].as_chunks::<SIZE>().0 {
            let (kind, code) = (u16::from_ne_bytes([*a, *b]), u16::from_ne_bytes([*c, *d]));
            events.extend(self.event(kind, code, i32::from_ne_bytes([*e, *f, *g, *h])));
        }
        Ok(())
    }

    fn event(&mut self, kind: u16, code: u16, value: i32) -> Option<Event> {
        // Linux had to throw events away.
        if (kind, code) == (0, 3) {
            (self.shift, self.control) = ([false; 2], [false; 2]);
            return Some(Event::Lost);
        }
        if kind != 1 {
            return None;
        }
        // 2 is a repeat.
        let down = value != 0;
        let name = match code {
            42 | 54 => {
                self.shift[usize::from(code == 54)] = down;
                return Some(Event::Shift(self.shift.contains(&true)));
            }
            29 | 97 => {
                self.control[usize::from(code == 97)] = down;
                return None;
            }
            1 => return down.then_some(Event::Quit),
            16 => 'q',
            19 => 'r',
            23 => 'i',
            24 => 'o',
            31 => 's',
            32 => 'd',
            35 => 'h',
            37 => 'k',
            38 => 'l',
            46 => 'c',
            49 => 'n',
            50 => 'm',
            57 => ' ',
            103 => UP,
            105 => LEFT,
            106 => RIGHT,
            108 => DOWN,
            _ => return None,
        };
        if down && self.control.contains(&true) {
            return (name == 'c').then_some(Event::Quit);
        }
        Some(if down { Event::Down(name, self.shift.contains(&true)) } else { Event::Up(name) })
    }
}

/// The screen and the keys of a terminal.
struct Terminal {
    /// Given back when this is dropped.
    _mode: KeyByKey,
    /// Where questions to the terminal go, also when the output is a file.
    ask: Option<File>,
    bytes: Vec<u8>,
    since: Nanos,
    releases: bool,
}

impl Terminal {
    fn open() -> Option<Terminal> {
        let mode = KeyByKey::start()?;
        let ask = File::options().write(true).open("/dev/tty").ok();
        Some(Terminal { _mode: mode, ask, bytes: Vec::new(), since: 0, releases: false })
    }

    fn send(&mut self, text: &str) {
        if let Some(ask) = &mut self.ask {
            let _ = ask.write_all(text.as_bytes());
        }
    }

    /// Asks the terminal whether it can tell about releases, which some do (the "kitty keyboard protocol"). The second
    /// question is one that every terminal answers, so we know when the first got no answer.
    fn ask_for_releases(&mut self) {
        self.send("\x1b[?u\x1b[c");
        let until = os::now() + 500 * MS;
        let answers = |bytes: &[u8], last: u8| {
            let mut starts = bytes.windows(3).enumerate().filter(|(_, start)| start == b"\x1b[?");
            starts.any(|(at, _)| bytes[at + 3..].iter().find(|byte| byte.is_ascii_alphabetic()) == Some(&last))
        };
        while self.ask.is_some() && os::now() < until && !answers(&self.bytes, b'c') {
            if wait_for_keys(true, None, 20).0 && self.read().is_err() {
                break;
            }
        }
        self.releases = answers(&self.bytes, b'u');
        if self.releases {
            // 11: tell about releases, for every key. Then: tell when the terminal isn't in front any more.
            self.send("\x1b[>11u\x1b[?1004h");
        }
    }

    fn read(&mut self) -> std::io::Result<()> {
        let mut piece = [0; 1024];
        match std::io::stdin().read(&mut piece)? {
            0 => Err(ErrorKind::UnexpectedEof.into()),
            count => {
                self.bytes.extend_from_slice(&piece[..count]);
                self.since = os::now();
                Ok(())
            }
        }
    }

    fn events(&mut self, now: Nanos, events: &mut Vec<Event>) {
        let alone = now.saturating_sub(self.since) > ALONE;
        let mut done = 0;
        while let Some((bytes, event)) = terminal_key(&self.bytes[done..], alone) {
            done += bytes;
            events.extend(event);
        }
        self.bytes.drain(..done);
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        if self.releases {
            self.send("\x1b[?1004l\x1b[<u");
        }
    }
}

/// Whether somebody hears the song on the deck. Not before its first sound, and not while it waits.
fn is_heard(state: State) -> bool {
    !matches!(state, State::Empty | State::Paused)
}

/// The keys that choose another song. While one plays, only the second press counts, because it ends what everybody hears.
#[derive(Debug, Default)]
struct Choice {
    /// The song after the one that was chosen last, or before it. Pressed once, and when.
    asked: Option<(isize, Nanos)>,
    /// When the last of these keys came, to know a key that the computer repeats.
    last: Option<(isize, Nanos)>,
    sure: Option<isize>,
}

impl Choice {
    /// Takes a key, and says whether it needs the same one again.
    fn key(&mut self, name: char, playing: bool, now: Nanos) -> bool {
        let by = match name {
            ',' => -1,
            '.' => 1,
            _ => return false,
        };
        let repeats = |(before, when): (isize, Nanos)| before == by && now.saturating_sub(when) < REPEAT;
        if self.last.replace((by, now)).is_some_and(repeats) {
            return false;
        }
        let again = self.asked.take().is_some_and(|(before, when)| before == by && now.saturating_sub(when) < SURE);
        if playing && !again {
            self.asked = Some((by, now));
            return true;
        }
        self.sure = Some(by);
        false
    }
}

pub struct Keyboard {
    /// Counts the bars on the screen.
    grid: Option<Grid>,
    /// The beats can still come.
    searching: bool,
    choice: Choice,
    terminal: Option<Terminal>,
    device: Option<Device>,
    hands: Hands,
    /// The text goes to the error output.
    to_errors: bool,
    /// Whether somebody sees the line that changes all the time.
    screen: bool,
    shown: Nanos,
    events: Vec<Event>,
    presses: Vec<Press>,
}

impl Keyboard {
    /// With `grid`, the line on the screen counts bars and beats. `searching` when it can still come.
    pub fn open(options: &Options, grid: Option<Grid>, searching: bool) -> Result<Keyboard, String> {
        use std::io::IsTerminal;
        let device = options.keyboard.as_deref().map(Device::open).transpose()?;
        // Before the terminal changes, so that it always gets its old ways back.
        os::catch_signals();
        let mut terminal = Terminal::open();
        if terminal.is_none() && device.is_none() {
            return Err("'keys' needs a terminal to read the keys from, or '--keyboard /dev/input/eventN'".into());
        }
        if device.is_none()
            && let Some(terminal) = &mut terminal
        {
            terminal.ask_for_releases();
        }
        let releases = device.is_some() || terminal.as_ref().is_some_and(|terminal| terminal.releases);
        let to_errors = options.json_to_output();
        say(
            to_errors,
            if releases {
                "Releases: known. C holds Cue, and N and M nudge, for as long as they are held.\n"
            } else {
                "Releases: not known in this terminal. C is a short tap, Shift+C holds Cue until the next C, and N and M \
                 nudge for 0.2 seconds after the last press or repeat.\n"
            },
        );
        say(
            to_errors,
            "Space play   C cue   I O loop   L auto loop   H D half, double   arrows tempo, jump   Shift bigger\n\
             N M nudge   Q quantize   K key lock   R tempo 0   S slip   Esc ends it\n",
        );
        if options.stick.is_some() {
            say(to_errors, ", .   the song before, the next one. While a song plays, press it twice\n");
        }
        let screen = if to_errors { std::io::stderr().is_terminal() } else { std::io::stdout().is_terminal() };
        Ok(Keyboard {
            grid,
            searching,
            choice: Choice::default(),
            terminal,
            device,
            hands: Hands::new(releases),
            to_errors,
            screen,
            shown: 0,
            events: Vec::new(),
            presses: Vec::new(),
        })
    }

    /// What is known about the song on the deck now. `searching` when its beats can still come. The words stay on the screen
    /// above the other line.
    pub fn tell(&mut self, grid: Option<Grid>, searching: bool, words: &str) {
        self.grid = grid;
        self.searching = searching;
        self.say(words);
    }

    fn say(&self, words: &str) {
        if !words.is_empty() {
            let start = if self.screen { "\r\x1b[K" } else { "" };
            say(self.to_errors, &format!("{start}{words}"));
        }
    }

    /// The other song that the owner wants, once: so many places after the one that was chosen last.
    pub fn chosen(&mut self) -> Option<isize> {
        self.choice.sure.take()
    }

    /// Waits for keys, at most for `room`, and presses them. `Break` ends it, sometimes with a word about why.
    pub fn turn(&mut self, remote: &mut Remote, track_rate: u32, room: Nanos) -> ControlFlow<Option<String>> {
        let millis = (room / MS).max(1) as u32;
        let file = self.device.as_ref().map(|device| &device.file);
        let (typed, pressed) = wait_for_keys(self.terminal.is_some(), file, millis);
        let mut gone = None;
        if let Some(terminal) = &mut self.terminal {
            if typed && terminal.read().is_err() {
                gone = Some("The terminal is gone, so it stopped.");
            }
            terminal.events(os::now(), &mut self.events);
            // The same keys also come from the device. Here they only end it.
            if self.device.is_some() {
                self.events.retain(|event| *event == Event::Quit);
            }
        }
        if pressed && self.device.as_mut().is_some_and(|device| device.read(&mut self.events).is_err()) {
            gone = Some("The keyboard is gone, so it stopped.");
        }
        if os::told_to_stop() {
            gone.get_or_insert("The system or another program stopped it.");
        }

        let report = remote.report(os::now());
        self.hands.time(report.now, &mut self.presses);
        let quit = self.events.contains(&Event::Quit);
        let mut again = false;
        for event in self.events.drain(..) {
            if let Event::Down(name, _) = event {
                again |= self.choice.key(name, is_heard(report.heard.state), report.now);
            }
            self.hands.event(event, &report, &mut self.presses);
        }
        if again {
            self.say("A song plays. Press the same key again to replace it.\n");
        }
        for press in self.presses.drain(..) {
            remote.press(press, report.now);
        }
        if quit || gone.is_some() {
            if self.screen {
                say(self.to_errors, "\n");
            }
            return ControlFlow::Break(gone.map(String::from));
        }
        if self.screen && report.now.saturating_sub(self.shown) >= STATUS {
            self.shown = report.now;
            say(self.to_errors, &format!("\r{}\x1b[K", self.line(&report, track_rate)));
        }
        ControlFlow::Continue(())
    }

    fn line(&self, report: &Report, track_rate: u32) -> String {
        let status = &report.status;
        let seconds = report.heard.position / f64::from(track_rate.max(1));
        let state = match report.heard.state {
            State::Playing => "playing",
            State::Previewing => "cue    ",
            _ => "paused ",
        };
        let count = match &self.grid {
            Some(grid) => format!("  {}", grid.count(seconds)),
            None if self.searching => "  looking for the beats".into(),
            None => String::new(),
        };
        let mut line = format!(
            "{state} {}:{:04.1}{count}  {:+.1}%  jump {}",
            (seconds / 60.0) as u64,
            // Down, so that it never shows 60.0.
            (seconds % 60.0 * 10.0).floor() / 10.0,
            status.tempo * 100.0,
            beats(self.hands.buttons.jump_size()),
        );
        let _ = match (status.looping, status.loop_beats) {
            (Some(_), Some(size)) => std::fmt::Write::write_fmt(&mut line, format_args!("  LOOP {}", beats(size))),
            (Some(_), None) => std::fmt::Write::write_fmt(&mut line, format_args!("  LOOP")),
            _ => {
                let size = beats(self.hands.buttons.loop_size());
                std::fmt::Write::write_fmt(&mut line, format_args!("  loop {size}"))
            }
        };
        for (on, name) in [(status.quantize, "  quantize"), (status.key_lock, "  key lock"), (status.slip, "  slip")] {
            if on {
                line += name;
            }
        }
        if report.late_blocks > 0 {
            line += &format!("  LATE {}", report.late_blocks);
        }
        line
    }
}

/// 4 or 1/8.
fn beats(size: f64) -> String {
    if size > 0.0 && size < 1.0 { format!("1/{}", (1.0 / size).round()) } else { format!("{size}") }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// All keys of what a terminal sent.
    fn typed(mut bytes: &[u8]) -> Vec<Event> {
        let mut events = Vec::new();
        while let Some((count, event)) = terminal_key(bytes, true) {
            events.extend(event);
            bytes = &bytes[count..];
        }
        events
    }

    /// The presses, as text.
    fn press(hands: &mut Hands, event: Event, ms: Nanos) -> String {
        let mut presses = Vec::new();
        let report = Report { now: ms * MS, ..Report::default() };
        hands.time(report.now, &mut presses);
        hands.event(event, &report, &mut presses);
        format!("{presses:?}")
    }

    #[test]
    fn another_song_is_only_asked_about_twice_while_one_is_heard() {
        for (state, asks) in
            [(State::Empty, false), (State::Paused, false), (State::Playing, true), (State::Previewing, true)]
        {
            let mut choice = Choice::default();
            assert_eq!(choice.key('.', is_heard(state), 5000 * MS), asks, "{state:?}");
            assert_eq!(choice.sure, (!asks).then_some(1), "{state:?}");
        }
    }

    #[test]
    fn terminals_name_keys_in_two_ways() {
        assert_eq!(typed(b" cC"), [Event::Down(' ', false), Event::Down('c', false), Event::Down('c', true)]);
        assert_eq!(
            typed(b"\x1b[A\x1b[1;2D\x1bOB"),
            [Event::Down(UP, false), Event::Down(LEFT, true), Event::Down(DOWN, false)]
        );
        assert_eq!(
            typed(b"\x1b[99u\x1b[99;1:2u\x1b[99;1:3u\x1b[110:78;2:1u"),
            [Event::Down('c', false), Event::Down('c', false), Event::Up('c'), Event::Down('n', true)]
        );
        assert_eq!(
            typed(b"\x1b[57441;2u\x1b[57441;1:3u\x1b[1;1:3A"),
            [Event::Shift(true), Event::Shift(false), Event::Up(UP)]
        );
        for end in [&b"\x03"[..], b"\x1b", b"\x1b[27u", b"\x1b[99;5u"] {
            assert_eq!(typed(end), [Event::Quit], "{end:?}");
        }
        // Answers to our questions, Alt, and what no terminal should send.
        assert_eq!(typed(b"\x1b[?0u\x1b[?62;4c\x1bx\xFF\x1b[;;;u\x1b[99999999999u\x1b[1;"), []);
        assert_eq!((terminal_key(b"\x1b", false), terminal_key(b"\x1b[1;2", false)), (None, None));
    }

    #[test]
    fn without_releases_cue_and_nudges_end_by_themselves() {
        let mut hands = Hands::new(false);
        let nothing = Event::Up('x');
        assert_eq!(press(&mut hands, Event::Down('c', false), 1000), "[CueDown]");
        assert_eq!(press(&mut hands, nothing, 1049), "[]");
        assert_eq!(press(&mut hands, nothing, 1050), "[CueUp]");
        // Held with Shift until the next one.
        assert_eq!(press(&mut hands, Event::Down('c', true), 2000), "[CueDown]");
        assert_eq!(press(&mut hands, nothing, 9000), "[]");
        assert_eq!(press(&mut hands, Event::Down('c', false), 9500), "[CueUp]");
        assert_eq!(press(&mut hands, nothing, 9900), "[]");
        // Each repeat makes a nudge longer. The other key takes over.
        assert_eq!(press(&mut hands, Event::Down('m', false), 10_000), "[Bend(0.02)]");
        assert_eq!(press(&mut hands, Event::Down('m', false), 10_150), "[]");
        assert_eq!(press(&mut hands, nothing, 10_300), "[]");
        assert!(press(&mut hands, Event::Down('n', true), 10_310).contains("Bend(-0.04)]"));
        assert_eq!(press(&mut hands, nothing, 10_510), "[Bend(0.0)]");
        // A computer that repeats Space doesn't press it again.
        assert_eq!(press(&mut hands, Event::Down(' ', false), 11_000), "[Play]");
        assert_eq!(press(&mut hands, Event::Down(' ', false), 11_030), "[]");
        assert_eq!(press(&mut hands, Event::Down(' ', false), 11_500), "[Play]");
    }

    #[test]
    fn with_releases_keys_last_as_long_as_they_are_held() {
        let mut hands = Hands::new(true);
        assert_eq!(press(&mut hands, Event::Down('c', false), 0), "[CueDown]");
        assert_eq!(press(&mut hands, Event::Down('c', false), 500), "[]");
        assert_eq!(press(&mut hands, Event::Up('c'), 900), "[CueUp]");
        assert_eq!(press(&mut hands, Event::Down('n', false), 1000), "[Bend(-0.02)]");
        assert_eq!(press(&mut hands, Event::Shift(true), 1100), "[Bend(-0.04)]");
        assert_eq!(press(&mut hands, Event::Down('c', true), 1200), "[CueDown]");
        assert_eq!(press(&mut hands, Event::Lost, 1300), "[CueUp, Bend(0.0)]");
        assert_eq!(press(&mut hands, Event::Up('n'), 1400), "[]");
        // Quantize starts on, so the first press switches it off.
        assert_eq!(press(&mut hands, Event::Down('q', false), 1500), "[Quantize(false)]");
    }

    #[test]
    fn codes_of_a_keyboard() {
        let mut device = Device { file: File::open("/dev/null").unwrap(), shift: [false; 2], control: [false; 2] };
        assert_eq!(device.event(1, 42, 1), Some(Event::Shift(true)));
        assert_eq!(device.event(1, 103, 2), Some(Event::Down(UP, true)));
        assert_eq!(device.event(1, 42, 0), Some(Event::Shift(false)));
        assert_eq!(device.event(1, 46, 0), Some(Event::Up('c')));
        assert_eq!(device.event(1, 29, 1), None);
        assert_eq!(device.event(1, 46, 1), Some(Event::Quit));
        assert_eq!(device.event(0, 3, 0), Some(Event::Lost));
        assert_eq!(device.event(1, 46, 1), Some(Event::Down('c', false)));
        assert_eq!((device.event(4, 4, 46), device.event(0, 0, 0)), (None, None));
    }
}
