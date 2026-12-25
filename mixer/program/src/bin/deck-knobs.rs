//! `deck-knobs` shows what the board behind the knobs of the mixer says, and measures the ends of each knob. For the first
//! evening with a real board. It needs no mixer and makes no sound. `mixer/program/README.md` says how to use it.
#![forbid(unsafe_code)]

#[cfg(target_os = "linux")]
const HELP: &str = "\
deck-knobs shows the knobs, buttons and switches of the mixer's board, live. It plays nothing.

  deck-knobs                  shows everything until Ctrl-C. The lights of the board follow your hands
  deck-knobs --marks FILE     the same, with what the mixer makes of the places after it read FILE
  deck-knobs --measure FILE   asks for one movement after the other, and writes the ends of each knob into FILE,
                              for deck-mixer --knobs --marks FILE. It never writes over a file without asking

Only one program at a time should use the board: end deck-mixer first.
";

#[cfg(not(target_os = "linux"))]
fn main() -> std::process::ExitCode {
    eprintln!("deck-knobs only runs on Linux.");
    std::process::ExitCode::from(2)
}

#[cfg(target_os = "linux")]
fn main() -> std::process::ExitCode {
    match program::run(std::env::args_os().skip(1).collect()) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("deck-knobs: {why}");
            std::process::ExitCode::from(2)
        }
    }
}

#[cfg(target_os = "linux")]
mod program {
    use super::HELP;
    use board_cable::{Kind, Port};
    use board_message::Flags;
    use board_message::mixer::{Choice, KNOBS, Key, Knob, Level, News, Orders, PLACES, Reader};
    use mixer_live::Nanos;
    use mixer_panel::{Marks, name};
    use mixer_program::knobs::{LIGHTS, Listens, follow};
    use mixer_program::measure::{Done, Measure};
    use std::collections::VecDeque;
    use std::ffi::OsString;
    use std::fmt::Write as _;
    use std::io::{BufRead, ErrorKind, IsTerminal, Write};
    use std::path::{Path, PathBuf};
    use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
    use std::time::{Duration, Instant};

    /// How many sentences stay on the screen.
    const LINES: usize = 8;

    /// Everything that the board has said.
    #[derive(Default)]
    struct View {
        reader: Reader,
        places: [Option<u16>; KNOBS],
        /// How often each button went down.
        presses: [u32; 16],
        choice: Choice,
        turns: i32,
        says: VecDeque<String>,
        measure: Option<Measure>,
        lit: Option<Nanos>,
    }

    impl View {
        fn hear(&mut self, now: Nanos, what: impl FnOnce(&mut Reader, u64, &mut dyn FnMut(News))) {
            let mut reader = std::mem::take(&mut self.reader);
            what(&mut reader, now / 1000, &mut |news| self.news(news, now));
            self.reader = reader;
        }

        fn news(&mut self, news: News, now: Nanos) {
            match news {
                News::Here { places, choice, flags, .. } => {
                    self.choice = choice;
                    let hung = if flags.has(Flags::HUNG) { ", after it hung and started again" } else { "" };
                    let pretended = if flags.has(Flags::SIMULATED) { ", but only pretended" } else { "" };
                    self.say(format!("The board is there{pretended}{hung}"));
                    for (knob, place) in Knob::ALL.into_iter().zip(places.into_iter().flatten()) {
                        self.place(knob, place, now);
                    }
                }
                News::Moved { knob, place, .. } => self.place(knob, place, now),
                News::Down { key, .. } => {
                    if let Some(count) = self.presses.get_mut(usize::from(key.number())) {
                        *count += 1;
                    }
                }
                News::Up { .. } => {}
                News::Turned { clicks, .. } => self.turns += clicks,
                News::Chosen { choice, .. } => self.choice = choice,
                News::Fault(fault) => self.say(fault.to_string()),
                News::Gone(away) => self.say(format!("The board is gone: {}", format!("{away:?}").to_lowercase())),
            }
        }

        fn place(&mut self, knob: Knob, place: u16, now: Nanos) {
            if let Some(to) = self.places.get_mut(usize::from(knob.number())) {
                *to = Some(place);
            }
            if let Some(measure) = &mut self.measure {
                measure.place(knob, place, now);
            }
        }

        fn say(&mut self, line: String) {
            self.says.push_back(line);
        }

        fn at(&self, knob: Knob) -> Option<u16> {
            self.places.get(usize::from(knob.number())).copied().flatten()
        }
    }

    /// The thread of the cable and the one that draws look at the same view.
    #[derive(Clone, Default)]
    struct Eyes(Arc<Mutex<View>>);

    impl Eyes {
        fn view(&self) -> MutexGuard<'_, View> {
            self.0.lock().unwrap_or_else(PoisonError::into_inner)
        }
    }

    impl Listens for Eyes {
        fn opened(&mut self, now: Nanos) {
            self.view().hear(now, |reader, at, mut news| reader.opened(at, &mut news));
        }

        fn closed(&mut self, now: Nanos) {
            self.view().hear(now, |reader, at, mut news| reader.closed(at, &mut news));
        }

        fn message(&mut self, now: Nanos, bytes: &[u8]) {
            self.view().hear(now, |reader, at, mut news| reader.take(at, bytes, &mut news));
        }

        fn quiet(&mut self, now: Nanos) {
            self.view().hear(now, |reader, at, mut news| reader.quiet(at, &mut news));
        }

        fn may_wait(&self) -> u16 {
            10
        }

        /// The light of a button is on while it is down, and each column follows a knob: so all of them can be seen.
        fn orders(&mut self, now: Nanos) -> Option<Orders> {
            let mut view = self.view();
            if view.lit.is_some_and(|lit| now.saturating_sub(lit) < LIGHTS) {
                return None;
            }
            view.lit = Some(now);
            let level = |knob| Level((u32::from(view.at(knob).unwrap_or(0)) * 144 / u32::from(PLACES)) as u8);
            let levels = [Knob::SliderA, Knob::SliderB, Knob::Main, Knob::Main].map(level);
            let held = view.at(Knob::Amount).map_or(0, |place| (place / 128) as u8);
            let request = view.reader.ask(now / 1000);
            let (on, choice, time) = (view.reader.held(), view.choice, view.turns.unsigned_abs() as u16);
            Some(Orders { request, on, levels, held, choice, beat: 4, tempo: 1200, time, ..Orders::default() })
        }

        fn says(&mut self) -> Option<String> {
            None
        }
    }

    /// The whole screen as text.
    fn draw(view: &View, marks: &Marks) -> String {
        let mut out = String::new();
        let there = if view.reader.is_here() { "The board is there." } else { "No board." };
        let blind = view.reader.is_here() && !view.reader.flags().has(Flags::WHEEL);
        let _ =
            writeln!(out, "{there}{}\n", if blind { " Its converter doesn't answer: the places are old." } else { "" });
        for (left, right) in Knob::ALL.into_iter().take(6).zip(Knob::ALL.into_iter().skip(6)) {
            let _ = writeln!(out, "{}   {}", knob(view, marks, left), knob(view, marks, right));
        }
        for one in Knob::ALL.into_iter().skip(12) {
            let _ = writeln!(out, "{}", knob(view, marks, one));
        }
        out.push('\n');
        // TIME only turns.
        for (key, count) in Key::ALL.into_iter().zip(view.presses).filter(|(key, _)| *key != Key::Time) {
            let down = view.reader.held() >> key.number() & 1 == 1;
            let _ = write!(
                out,
                "{}{}{} {count}   ",
                if down { "[" } else { " " },
                key.name(),
                if down { "]" } else { " " }
            );
        }
        let place = |place: u8| if place == 0 { "unknown".to_owned() } else { place.to_string() };
        let Choice { effect, channel } = view.choice;
        let _ = writeln!(
            out,
            "\n TIME {:+}   effect switch {}   channel switch {}",
            view.turns,
            place(effect),
            place(channel)
        );
        let counts = view.reader.counts();
        let trip = view.reader.round_trip().map_or("?".into(), |us| format!("{:.1} ms", f64::from(us) / 1000.0));
        let _ = writeln!(
            out,
            "\nMessages {}, lost {}, presses that a later message told {}, gaps {}, too late {}, contacts without a press {}, \
             gone {}. There and back: {trip}\n",
            counts.messages,
            counts.messages_lost,
            counts.recovered,
            counts.missed,
            counts.too_late,
            counts.ignored,
            counts.gone
        );
        for line in &view.says {
            let _ = writeln!(out, "{line}");
        }
        out
    }

    /// One knob: its name, its place, a bar, and what the mixer makes of it.
    fn knob(view: &View, marks: &Marks, knob: Knob) -> String {
        const BAR: usize = 20;
        let Some(place) = view.at(knob) else { return format!("{:<13}    ?  {:BAR$}        ", knob.name(), "") };
        let full = usize::from(place) * BAR / usize::from(PLACES);
        let bar: String = (0..BAR).map(|i| if i < full { '#' } else { '.' }).collect();
        format!("{:<13} {place:>4}  {bar} {:>+6.1}%", knob.name(), marks.value(knob, place) * 100.0)
    }

    fn write_down(path: &Path, text: &str, over: bool) -> std::io::Result<()> {
        if !over {
            return std::fs::File::create_new(path)?.write_all(text.as_bytes());
        }
        // The old one stays whole until the new one is.
        let mut new = path.as_os_str().to_owned();
        new.push(".new");
        std::fs::write(&new, text)?;
        std::fs::rename(&new, path)
    }

    /// The next line that a person types. Nothing when there won't be any more.
    fn typed() -> Option<String> {
        let mut line = String::new();
        let read = std::io::stdin().lock().read_line(&mut line);
        read.ok().filter(|count| *count > 0).map(|_| line.trim().to_lowercase())
    }

    fn may_write_over(path: &Path) -> bool {
        println!("{} is there already. Write over it? Type yes, or anything else to stop.", path.display());
        typed().as_deref() == Some("yes")
    }

    pub fn run(args: Vec<OsString>) -> Result<(), String> {
        let mut args = args.into_iter();
        let (mut marks, mut file) = (Marks::default(), None::<PathBuf>);
        match (args.next(), args.next(), args.next()) {
            (None, ..) => {}
            (Some(what), Some(path), None) if what == "--marks" => {
                let path = PathBuf::from(path);
                let text =
                    std::fs::read_to_string(&path).map_err(|err| format!("can't read '{}': {err}", path.display()))?;
                marks = Marks::read(&text).map_err(|why| format!("'{}', {why}", path.display()))?;
            }
            (Some(what), Some(path), None) if what == "--measure" => file = Some(path.into()),
            (Some(what), None, None) if what == "--help" || what == "-h" => {
                println!("{HELP}");
                return Ok(());
            }
            _ => return Err(format!("this isn't how it works.\n\n{HELP}")),
        }
        let over = file.as_deref().is_some_and(Path::exists);
        if let Some(path) = file.as_deref().filter(|_| over)
            && !may_write_over(path)
        {
            return Ok(());
        }
        let eyes = Eyes::default();
        eyes.view().measure = file.is_some().then(Measure::new);
        let (start, theirs, says) = (Instant::now(), eyes.clone(), eyes.clone());
        let clock = move || start.elapsed().as_nanos() as Nanos;
        std::thread::spawn(move || {
            follow(theirs, clock, || Port::find(Kind::Knobs), |line| says.view().say(line.into()))
        });
        match file {
            None => show(&eyes, &marks),
            Some(path) => measure(&eyes, clock, &path, over),
        }
    }

    /// Everything, ten times a second. Without a terminal, once a second and one below the other.
    fn show(eyes: &Eyes, marks: &Marks) -> Result<(), String> {
        let terminal = std::io::stdout().is_terminal();
        loop {
            let text = {
                let mut view = eyes.view();
                let old = view.says.len().saturating_sub(LINES);
                view.says.drain(..old);
                draw(&view, marks)
            };
            let mut out = std::io::stdout().lock();
            // To the top, and each line is cleared behind its new text: so nothing flickers.
            let text = if terminal { format!("\x1b[H{}\x1b[J", text.replace('\n', "\x1b[K\n")) } else { text };
            if out.write_all(text.as_bytes()).and_then(|()| out.flush()).is_err() {
                return Ok(());
            }
            drop(out);
            std::thread::sleep(Duration::from_millis(if terminal { 100 } else { 1000 }));
        }
    }

    fn measure(eyes: &Eyes, clock: impl Fn() -> Nanos, path: &Path, over: bool) -> Result<(), String> {
        println!("Do what is asked, let go, and press Enter. Or type: again, skip, quit.\n");
        let tell = |view: &mut View| view.says.drain(..).for_each(|line| println!("  {line}."));
        loop {
            // The board has to be there, and to see its knobs.
            loop {
                let mut view = eyes.view();
                tell(&mut view);
                if view.reader.is_here() && view.measure.as_ref().is_some_and(Measure::is_ready) {
                    break;
                }
                drop(view);
                std::thread::sleep(Duration::from_millis(50));
            }
            let Some(sentence) = eyes.view().measure.as_ref().and_then(Measure::sentence) else { break };
            println!("{sentence}");
            let word = typed().ok_or("nobody answers any more, so nothing was written")?;
            let mut view = eyes.view();
            if !view.reader.is_here() || !view.reader.flags().has(Flags::WHEEL) {
                tell(&mut view);
                println!("  The board can't see the knob now, so that didn't count.");
                continue;
            }
            tell(&mut view);
            let Some(measure) = &mut view.measure else { break };
            let knob = measure.asks().map_or("", |(knob, _)| name(knob));
            match word.as_str() {
                "" => match measure.done(clock()) {
                    Done::Next => {}
                    Done::Knob(remarks) if remarks.is_empty() => println!("  {knob} is good.\n"),
                    Done::Knob(remarks) => println!("  {}\n", remarks.join("\n  ")),
                    Done::Moves(why) => println!("  {why}\n"),
                    Done::Again(why) => println!("  {why}\n  Once more, or type skip.\n"),
                },
                "again" => measure.again(),
                "skip" => {
                    measure.skip();
                    println!("  {knob} wasn't measured. The mixer will take it for a perfect one.\n");
                }
                "quit" => {
                    println!("Nothing was written.");
                    return Ok(());
                }
                other => println!("  '{other}' isn't one of the words."),
            }
        }
        let text = eyes.view().measure.as_ref().map(Measure::text).unwrap_or_default();
        let written = match write_down(path, &text, over) {
            // Somebody made it meanwhile.
            Err(err) if err.kind() == ErrorKind::AlreadyExists && may_write_over(path) => write_down(path, &text, true),
            other => other,
        };
        if let Err(err) = written {
            println!("{text}");
            return Err(format!("can't write '{}': {err}. The numbers are above", path.display()));
        }
        println!("{} is written. Now: deck-mixer --at FOLDER --knobs --marks {}", path.display(), path.display());
        Ok(())
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use board_message::Change;
        use board_message::mixer::{KEPT, Message};

        #[test]
        fn the_screen_shows_what_the_board_says() {
            let mut eyes = Eyes::default();
            assert!(draw(&eyes.view(), &Marks::default()).starts_with("No board."));
            let mut message = Message {
                flags: Flags(Flags::WHEEL),
                boot: 1,
                number: 0,
                reply: 0,
                time: 0,
                total: 0,
                down: 0,
                turns: 0,
                places: [0; KNOBS],
                ignored: 0,
                choice: Choice { effect: 2, channel: 0 },
                last: [None; KEPT],
            };
            eyes.opened(0);
            for i in 0..8 {
                (message.time, message.number) = (i * 10_000, message.number + 1);
                eyes.message(u64::from(i) * 10_000_000 + 1000, &message.write());
            }
            message.places[usize::from(Knob::HighA.number())] = PLACES;
            (message.time, message.number, message.total, message.down) = (81_000, 12, 1, 2);
            message.last[0] = Some(Change { number: Key::CueB.number(), down: true, age: Some(0) });
            eyes.message(81_001_000, &message.write());
            let text = draw(&eyes.view(), &Marks::default());
            for part in [
                "The board is there.\n",
                "High A        4095  #################### +100.0%",
                "Gain A           0  .................... -100.0%",
                "[Cue B] 1",
                "effect switch 2   channel switch unknown",
                "lost 3,",
            ] {
                assert!(text.contains(part), "{part:?} isn't in\n{text}");
            }
            let orders = eyes.orders(82_000_000).unwrap();
            assert_eq!(orders.on, 1 << Key::CueB.number());
            assert!(eyes.orders(83_000_000).is_none(), "a hundred times a second is enough");
        }

        #[test]
        fn a_file_is_never_lost_by_accident() {
            let path = std::env::temp_dir().join(format!("deck-knobs-{}", std::process::id()));
            let _ = std::fs::remove_file(&path);
            write_down(&path, "one", false).unwrap();
            assert_eq!(write_down(&path, "two", false).unwrap_err().kind(), ErrorKind::AlreadyExists);
            assert_eq!(std::fs::read_to_string(&path).unwrap(), "one");
            write_down(&path, "two", true).unwrap();
            assert_eq!(std::fs::read_to_string(&path).unwrap(), "two");
            std::fs::remove_file(&path).unwrap();
        }
    }
}
