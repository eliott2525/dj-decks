//! One run from start to end: gets everything ready, plays, and puts together what was measured.

use crate::feeder::Feeder;
use crate::grid::{Grid, Source};
use crate::keys::Keyboard;
use crate::machine::{self, Busy, Cpu, Watch, percent_of_core};
use crate::music::{Music, Ready, beats_mark};
use crate::options::{Options, To};
use crate::script::{BUILT_IN, Script};
use crate::search::Finding;
use crate::sound::{Live, Signs, deck, frames_to_nanos};
use crate::stick::{Checked, Chosen, Place};
use crate::times::{Times, micros, rounded};
use crate::wav::{MOST_FRAMES, Tape, Writer};
use crate::{beats_file, clock, nowhere, os, report};
use deck_core::{Beats, Loaded};
use deck_live::{LateKind, Nanos};
use rtrb::RingBuffer;
use serde_json::{Value, json};
use std::ffi::OsStr;
use std::fs::File;
use std::io::{Read, Write};
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::thread::JoinHandle;

/// The report lists at most this many late moments. The counts are always complete.
const MOST_EVENTS: usize = 100;
/// The hands look at least this often if there is something to do.
const TURN: Nanos = 5_000_000;
/// A card that asks for nothing for this long has stopped.
const STALLED: Nanos = 5_000_000_000;
/// A card with more errors than this since it last took sound is gone or broken. Running out of sound doesn't count.
const MOST_ERRORS: u64 = 1000;
/// A card that needs twice as long as the sound lasts, and this much more, never keeps up.
const SLOW: Nanos = 10_000_000_000;
/// A card isn't exact, so a hole that `live` didn't count needs more than this.
pub const CARD_EXACT_MS: f64 = 100.0;

/// What a run gave, for the report.
struct Facts {
    all: Times,
    sections: Vec<Times>,
    wake: Option<Times>,
    late: Value,
    missing: u64,
    xruns: u64,
    other_errors: u64,
    card: Option<String>,
    /// How the card was opened, and what it said. Null without one.
    card_details: Value,
    block: u32,
    frames: u64,
    /// In nanoseconds of processor time, for `seconds` of sound in all runs.
    cpu_ns: u64,
    seconds: f64,
    allocations: u64,
    page_faults: u64,
    deck_bytes: usize,
    broken: u64,
    silent: u64,
    hash: Option<u64>,
    priority_got: u32,
    memory_locked: bool,
    notes: Vec<String>,
    /// What makes the run a bad one, besides the counts.
    problems: Vec<String>,
    /// Why the sound isn't in its file.
    not_saved: Option<String>,
}

struct Named {
    name: String,
    /// Tells two scripts with the same name apart.
    hash: String,
    script: Arc<Script>,
}

fn read_script(name: &OsStr) -> Result<Named, String> {
    /// Far more than anybody writes, and it ends also when the file doesn't.
    const MOST_BYTES: u64 = 4_000_000;
    let shown = name.to_string_lossy();
    let built_in = BUILT_IN.iter().find(|(known, ..)| name == *known);
    let (name, text) = if let Some((name, _, text)) = built_in {
        (name.to_string(), text.to_string())
    } else {
        let mut text = Vec::new();
        let from: Result<Box<dyn Read>, _> =
            if name == "-" { Ok(Box::new(std::io::stdin())) } else { File::open(name).map(|file| Box::new(file) as _) };
        from.and_then(|from| from.take(MOST_BYTES + 1).read_to_end(&mut text)).map_err(|err| {
            format!("can't read the script '{shown}': {err}. The built-in ones are listed by 'deck-play scripts'")
        })?;
        if text.len() as u64 > MOST_BYTES {
            return Err(format!("the script '{shown}' is too long"));
        }
        let text = String::from_utf8(text).map_err(|_| format!("the script '{shown}' isn't a text file"))?;
        (Path::new(name).file_name().unwrap_or(name).to_string_lossy().into_owned(), text)
    };
    let script = Script::read(&text).map_err(|err| format!("there is a mistake in the script '{name}': {err}"))?;
    let hash = text
        .bytes()
        .fold(0xCBF2_9CE4_8422_2325_u64, |hash, byte| (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01B3));
    Ok(Named { name, hash: format!("{hash:016x}"), script: Arc::new(script) })
}

/// Whether this file is in this folder or below it, or would be. Asks for the numbers of the folders, because one folder
/// can have several names, and FAT32 doesn't care about large and small letters.
fn is_inside(file: &Path, folder: &Path) -> bool {
    let wanted = os::folder_id(folder);
    let is_it = |above: &Path| os::folder_id(above) == wanted;
    wanted.is_some() && real_folder(file).is_some_and(|real| real.ancestors().any(is_it))
}

/// The folder in which a file is, or in which opening it to write would make it. A link can lead to a file that isn't
/// there yet, so this follows links one by one. `None` when nothing can be written there.
fn real_folder(file: &Path) -> Option<PathBuf> {
    let mut file = std::path::absolute(file).ok()?;
    // Linux follows at most 40, and macOS 32.
    for _ in 0..=40 {
        let folder = file.parent()?.canonicalize().ok()?;
        match file.read_link() {
            Ok(to) => file = folder.join(to),
            Err(_) => return Some(folder),
        }
    }
    None
}

/// Checks that what we write doesn't replace what we read, and that it can be written, before anybody waits for a run.
/// Returns the file for the JSON. It stays open, because who reads a pipe stops when it closes.
fn check_outputs(options: &Options, place: Option<&Place>) -> Result<Option<File>, String> {
    let full = |path: &Path| path.canonicalize().or_else(|_| std::path::absolute(path)).ok();
    // One file can have two names.
    let same = |a: &Path, b: &Path| full(a) == full(b) || os::file_id(a).is_some_and(|id| os::file_id(b) == Some(id));
    let json = options.json.as_deref().filter(|_| !options.json_to_output());
    let mut file = None;
    let mut taken = match place {
        Some(place) => vec![place.file.clone()],
        None => vec![Path::new(&options.track).to_path_buf(), beats_file::path_for(Path::new(&options.track))],
    };
    // The text can go to a file too.
    taken.extend(["/dev/stdout", "/dev/stderr"].map(PathBuf::from).into_iter().filter(|path| path.is_file()));
    taken.extend(options.script.iter().map(|name| if name == "-" { "/dev/stdin".into() } else { name.into() }));
    for (name, path) in [("--save", options.save.as_deref()), ("--json", json)] {
        let Some(path) = path else { continue };
        if taken.iter().any(|other| same(other, path)) {
            return Err(format!("'{name}' would write over '{}', which this run also uses", path.display()));
        }
        if place.is_some_and(|place| is_inside(path, &place.folder)) {
            return Err(format!("'{name}' would write into the folder DECKS of the stick, which belongs to the Mac"));
        }
        // One of them can be in that folder.
        if place.is_some() && os::has_several_names(path) {
            return Err(format!(
                "'{name}' needs a file with one name, and '{}' has several (hard links)",
                path.display()
            ));
        }
        let pipe = os::is_pipe(path);
        if pipe && name == "--save" {
            return Err(format!("'--save' needs an ordinary file, and '{}' is a pipe", path.display()));
        }
        taken.push(path.to_path_buf());
        // Leaves what is in the file until there is something new.
        file = Some(os::open_to_write(path).map_err(|err| {
            let why = if pipe { ", so perhaps nobody reads this pipe" } else { "" };
            format!("can't write '{}': {err}{why}", path.display())
        })?);
    }
    Ok(file.filter(|_| json.is_some()))
}

/// Replaces what is in the file.
fn write_report(file: &mut File, text: &str) -> std::io::Result<()> {
    // Only an ordinary file has a length.
    if file.metadata()?.is_file() {
        file.set_len(0)?;
    }
    file.write_all(text.as_bytes())
}

/// Plays with a script, or with the keyboard. `Ok` says if nothing was late, missing or broken.
pub fn play(options: &Options, keys: bool) -> Result<bool, String> {
    let named = match &options.script {
        Some(name) => read_script(name)?,
        None => Named { name: "keys".into(), hash: String::new(), script: Arc::new(Script::without_end("keys")) },
    };
    let seconds = options.seconds.or((!keys).then_some(named.script.length as f64 / 1e9));
    let total = seconds.map_or(u64::MAX, |seconds| ((seconds * f64::from(options.rate)).round() as u64).max(1));
    if options.to == To::Nowhere {
        nowhere::blocks(total, options.block)?;
    }
    if options.save.is_some() && !keys && total > MOST_FRAMES {
        return Err("so much sound doesn't fit into one WAV file. Use fewer --seconds with --save".into());
    }
    #[cfg(all(feature = "card", target_os = "linux"))]
    let card = match options.to {
        To::Card => Some(crate::card::find(options.card.as_deref(), options.rate, options.block)?),
        _ => None,
    };
    #[cfg(not(all(feature = "card", target_os = "linux")))]
    let card = None;

    let chosen = match &options.stick {
        Some(top) => Some(Chosen::find(top, &options.track.to_string_lossy())?),
        None => None,
    };
    let place = chosen.as_ref().map(|chosen| chosen.place.clone());
    let file = place.as_ref().map_or(options.track.as_os_str(), |place| place.file.as_os_str());
    let mut music = match Music::open(file, options.to == To::Nowhere) {
        Ok(music) => music,
        Err(err) => return Err(if let Some(chosen) = chosen { chosen.cant_play(&err) } else { err }),
    };
    // The beats wait until we know that the file is the one that they belong to.
    let mut checked = chosen.map(Chosen::check);
    let Ready { loaded, mut grid, unusable, mark: mut beats } = music.with_beats(options, checked.as_ref())?;
    let of_library = |grid: &Grid| matches!(grid.from, Source::Owner | Source::Program);
    if unusable.as_ref().is_some_and(of_library)
        && let Some(checked) = &mut checked
    {
        checked.unusable();
    }
    let mut json_file = check_outputs(options, place.as_ref())?;
    if let (Some(place), Some(checked)) = (&place, &checked) {
        // Only on the screen: a report never says which song it was.
        report::say(options.json_to_output(), &checked.text(&place.title, grid.as_ref(), unusable.is_some()));
    }
    let mut finding = options.find.map(|not_before| {
        let known = grid.is_some() || unusable.is_some();
        Finding::new((not_before * 1e9).round() as Nanos, &loaded.track, known, checked.as_ref())
    });
    if let Some(finding) = &finding {
        report::say(options.json_to_output(), &format!("Search: {}.\n", finding.plan()));
    }
    let mut keyboard = None;
    if keys {
        let grid = grid.clone().filter(|_| checked.is_some() || finding.is_some());
        keyboard = Some(Keyboard::open(options, grid, finding.as_ref().is_some_and(Finding::is_searching))?);
    }
    let writer = options.save.as_deref().map(|path| Writer::create(path, options.rate)).transpose()?;

    let track_seconds = |music: &Music| music.track.expected_len().unwrap_or(0) as f64 / f64::from(music.track.rate());
    if named.name == "plain" && track_seconds(&music) < total as f64 / f64::from(options.rate) {
        report::say(true, "Note: the track is shorter than the time to play. After its end, there is only silence.\n");
    }

    // Before anything is measured, because on the pretend clock looking takes no time.
    let coming = match &mut finding {
        Some(finding) if options.to == To::Nowhere => {
            finding.wait(&music.track, nowhere::last_press(total, options.block, options.rate))
        }
        _ => None,
    };
    let signs = Arc::new(Signs::default());
    let watch = Watch::start(Arc::clone(&signs));
    let busy = Busy::start(options.busy);
    let cpu = Cpu::start();
    let mut facts = if options.to == To::Nowhere {
        play_nowhere(options, &named.script, loaded, coming, total, writer, &signs)
    } else {
        play_live(options, &named.script, loaded, finding.as_mut(), total, writer, &signs, card, keyboard.as_mut())
    }?;
    let process_ns = cpu.used_ns();
    drop(busy);
    // The terminal is as before from here on.
    drop(keyboard);
    let (temperature, clock_mhz) = watch.finish();

    let decode = music.first_sound_ms.map(|first| {
        let whole = music.decoded();
        if let Some((_, outcome)) = &whole {
            if outcome.damaged > 0 {
                facts.notes.push(format!("The file is damaged: {} frames of it are silent.", outcome.damaged));
            }
            if outcome.cut {
                facts.notes.push("The file stops before its own end.".into());
            }
        }
        json!({"first_sound_ms": rounded(first), "whole_ms": whole.map(|(millis, _)| rounded(millis))})
    });
    if let Some(finding) = &finding {
        facts.notes.extend(finding.note());
        if let Some(found) = finding.grid() {
            beats = beats_mark(Some(found));
            grid = Some(found.clone());
        }
    }
    if grid.is_none() {
        // For a song of a stick, the reason was told before it played.
        let why = if checked.is_some() { "The deck had no beats" } else { "This track has no known beats" };
        facts.notes.push(format!("{why}, so loops of beats and beat jumps did nothing. Give --bpm and --first."));
    }

    let memory = json!({
        "track_mb": rounded(music.track.decoded() as f64 * 8.0 / 1e6),
        "deck_mb": rounded(facts.deck_bytes as f64 / 1e6),
        "peak_mb": machine::memory_mb("VmHWM"),
        "end_mb": machine::memory_mb("VmRSS"),
        "allocations": facts.allocations,
        "page_faults": facts.page_faults,
    });
    let machine = machine::describe();
    let deadline = f64::from(facts.block) * 1e6 / f64::from(options.rate);
    let mut time = facts.all.json();
    time.insert("deadline_us".into(), json!(rounded(deadline)));
    time.insert("max_at".into(), json!(rounded(facts.all.max_at() as f64 / 1e9)));
    let slowest_in = &named.script.names[named.script.section_at(facts.all.max_at())];
    time.insert("max_in".into(), if facts.all.count() > 0 { json!(slowest_in) } else { Value::Null });
    let sections: Vec<Value> = named
        .script
        .names
        .iter()
        .zip(&facts.sections)
        .filter(|(_, times)| times.count() > 0)
        .map(|(name, times)| {
            let mut section = times.json();
            section.insert("name".into(), json!(name));
            section.into()
        })
        .collect();
    let wake = facts.wake.filter(|wake| wake.count() > 0).map(|wake| {
        let all = wake.json();
        json!({"p50_us": all["p50_us"], "p99_us": all["p99_us"], "max_us": all["max_us"]})
    });

    let report = json!({
        "tool": "deck-play", "format": 1,
        "to": options.to.name(),
        "real_time": options.to != To::Nowhere,
        "sound_card": facts.card,
        "card": facts.card_details,
        "version": env!("DECK_VERSION"),
        "build": {
            "rust": env!("DECK_RUST"),
            "target": env!("DECK_TARGET"),
            "cpu_features": env!("DECK_FEATURES").split(',').filter(|name| !name.is_empty()).collect::<Vec<_>>(),
            "profile": env!("DECK_PROFILE"),
        },
        "machine": machine,
        "rate": options.rate, "block": facts.block,
        "script": named.name, "script_hash": named.hash,
        "runs": options.runs, "busy": options.busy,
        "asked_seconds": seconds,
        "seconds": rounded(facts.frames as f64 / f64::from(options.rate)),
        "track": {
            "seconds": rounded(track_seconds(&music)),
            "rate": music.track.rate(),
            "made_up": music.made_up,
            "mark": checked.as_ref().map_or_else(|| music.mark(&options.track), |checked| checked.mark.clone()),
            "beats": beats,
            "grid": grid.as_ref().map(Grid::json),
        },
        "stick": checked.as_ref().map(Checked::json),
        "search": finding.as_ref().map(Finding::json),
        "priority": {"asked": options.priority, "got": facts.priority_got, "memory_locked": facts.memory_locked},
        "late": facts.late,
        "missing_frames": facts.missing,
        "card_errors": {"xruns": facts.xruns, "other": facts.other_errors},
        "time": time,
        "wake": wake,
        "sections": sections,
        "memory": memory,
        "cpu": {
            "sound_percent": percent_of_core(facts.cpu_ns, facts.seconds),
            "process_percent": percent_of_core(process_ns, facts.seconds),
        },
        "decode": decode,
        "temperature": temperature,
        "clock_mhz": clock_mhz,
        "throttled": machine::throttled(),
        "sound": {
            "frames": facts.frames,
            "hash": facts.hash.map(|hash| format!("{hash:016x}")),
            "broken": facts.broken,
        },
    });

    if facts.block != options.block {
        facts.notes.push(format!("The card made blocks of {} frames, and not of {}.", facts.block, options.block));
    }
    let silent = facts.silent as f64 / f64::from(options.rate);
    if silent >= 5.0 && !keys {
        facts.notes.push(format!("The last {silent:.1} s were silent. Is the track shorter than the script?"));
    }
    facts.problems.extend(report::problems(&report));
    report::say(options.json_to_output(), &report::text(&report, &facts.notes, &facts.problems));
    let mut failed: Vec<String> = facts.not_saved.into_iter().collect();
    if let Some(path) = &options.json {
        let text = format!("{report:#}\n");
        let written = match &mut json_file {
            Some(file) => write_report(file, &text),
            None => report::print(&text),
        };
        failed.extend(written.err().map(|err| format!("the JSON couldn't be written to '{}': {err}", path.display())));
    }
    if failed.is_empty() { Ok(facts.problems.is_empty()) } else { Err(failed.join(". And ")) }
}

fn event(script: &Script, at: Nanos, kind: LateKind, blocks: u64, took: Nanos) -> Value {
    let kind = match kind {
        LateKind::TookTooLong => "took_too_long",
        LateKind::ReadyTooLate => "ready_too_late",
        LateKind::LeftOut => "left_out",
    };
    json!({
        "at": rounded(at as f64 / 1e9), "in": script.names[script.section_at(at)],
        "kind": kind, "blocks": blocks, "took_us": micros(took),
    })
}

pub const STOPPED: &str =
    "the thread that makes the sound stopped with an error, which is a mistake in the engine or in this tool";

fn play_nowhere(
    options: &Options,
    script: &Arc<Script>,
    loaded: Loaded,
    coming: Option<(Nanos, Arc<Beats>)>,
    total: u64,
    writer: Option<Writer>,
    signs: &Arc<Signs>,
) -> Result<Facts, String> {
    let memory_locked = options.priority > 0 && os::lock_memory();
    let plan = nowhere::Plan {
        loaded,
        coming,
        script: Arc::clone(script),
        rate: options.rate,
        block: options.block,
        total,
        runs: options.runs,
        priority: options.priority,
        signs: Arc::clone(signs),
    };
    let thread = spawn_sound(move || nowhere::play(&plan, writer))?;
    let played = thread.join().map_err(|_| STOPPED)??;

    let events: Vec<Value> = played
        .late
        .iter()
        .take(MOST_EVENTS)
        .map(|(at, took)| event(script, *at, LateKind::TookTooLong, 1, *took))
        .collect();
    let blocks = played.late.len();
    let mut problems = Vec::new();
    if !played.same {
        problems.push("the runs didn't all make the same sound".into());
    }
    Ok(Facts {
        late: json!({
            "blocks": blocks, "took_too_long": blocks, "ready_too_late": 0, "left_out": 0, "once": played.late_once,
            "once_max_us": micros(played.slowest), "stood_still_ms": 0.0,
            "presses": played.late_presses, "hands": played.late_hands, "events": events,
        }),
        all: played.all,
        sections: played.sections,
        wake: None,
        missing: played.missing,
        xruns: 0,
        other_errors: 0,
        card: None,
        card_details: Value::Null,
        block: options.block,
        frames: total,
        cpu_ns: played.cpu_ns,
        seconds: total as f64 / f64::from(options.rate) * f64::from(options.runs),
        allocations: played.allocations,
        page_faults: played.page_faults,
        deck_bytes: played.deck_bytes,
        broken: played.broken,
        silent: played.silent,
        hash: Some(played.hash),
        priority_got: played.priority_got,
        memory_locked,
        notes: Vec::new(),
        problems,
        not_saved: played.not_saved,
    })
}

fn spawn_sound<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Result<JoinHandle<T>, String> {
    let thread = std::thread::Builder::new().name("deck-sound".into());
    thread.spawn(work).map_err(|err| format!("can't start a thread for the sound: {err}"))
}

#[cfg(all(feature = "card", target_os = "linux"))]
type Card = crate::card::Card;
/// There is none.
#[cfg(not(all(feature = "card", target_os = "linux")))]
type Card = std::convert::Infallible;

/// The thread that makes the sound.
enum Line {
    Clock(JoinHandle<Live>),
    #[cfg(all(feature = "card", target_os = "linux"))]
    Card(crate::card::Playing),
}

impl Line {
    fn is_over(&self) -> bool {
        match self {
            Line::Clock(thread) => thread.is_finished(),
            #[cfg(all(feature = "card", target_os = "linux"))]
            Line::Card(_) => false,
        }
    }

    /// The sound, and what the card said: when, and its words.
    fn finish(self) -> Result<(Live, Vec<(Nanos, String)>), String> {
        match self {
            Line::Clock(thread) => thread.join().map(|live| (live, Vec::new())).map_err(|_| STOPPED.into()),
            #[cfg(all(feature = "card", target_os = "linux"))]
            Line::Card(playing) => playing.finish(),
        }
    }
}

#[allow(clippy::too_many_arguments, reason = "It is called once, with everything that a run needs")]
fn play_live(
    options: &Options,
    script: &Arc<Script>,
    loaded: Loaded,
    mut finding: Option<&mut Finding>,
    total: u64,
    writer: Option<Writer>,
    signs: &Arc<Signs>,
    card: Option<Card>,
    mut keyboard: Option<&mut Keyboard>,
) -> Result<Facts, String> {
    let (rate, block) = (options.rate, options.block);
    let (mut remote, player, deck_bytes) = deck(rate);
    let (tape, saving) = match writer {
        Some(writer) => {
            // Two seconds of room for a slow disk.
            let (to, from) = RingBuffer::new(rate as usize * 2);
            (Some(to), Some(Tape::start(writer, from)))
        }
        None => (None, None),
    };
    let track = Arc::clone(&loaded.track);
    let track_rate = track.rate();
    let live = Live::new(player, Arc::clone(script), Arc::clone(signs), rate, total, tape, options.priority);
    let memory_locked = options.priority > 0 && os::lock_memory();

    #[cfg(all(feature = "card", target_os = "linux"))]
    let errors = Arc::new(crate::card::Errors::default());
    #[cfg(all(feature = "card", target_os = "linux"))]
    let errors_now = || errors.other.load(Ordering::Relaxed);
    #[cfg(not(all(feature = "card", target_os = "linux")))]
    let errors_now = || 0;
    // The clock gets a moment to start its thread. A card starts when it is ready.
    let start = os::now() + if card.is_some() { 0 } else { 50_000_000 };
    let mut feeder = Feeder::new(Arc::clone(script), loaded, start);
    feeder.feed(&mut remote, start);
    let line = match &card {
        #[cfg(all(feature = "card", target_os = "linux"))]
        Some(card) => Line::Card(card.play(live, start, &errors)?),
        #[cfg(not(all(feature = "card", target_os = "linux")))]
        Some(never) => match *never {},
        None => Line::Clock(spawn_sound(move || clock::play(live, start, rate, block, total))?),
    };

    // The hands come right after the sound, so that they press in time also when the computer is busy.
    if options.priority > 1 && keyboard.is_none() {
        os::ask_priority(options.priority - 1);
    }
    let mut events = Vec::new();
    let mut late = Vec::new();
    let mut counts = [0_u64; 3];
    let mut notes = Vec::new();
    let mut stalled = 0;
    let mut progress = (0, os::now());
    let mut errors_before = 0;
    // Without a number of seconds, only the keyboard ends it.
    let most_time =
        if total == u64::MAX { Nanos::MAX } else { (frames_to_nanos(total, rate) * 2).saturating_add(SLOW) };
    loop {
        let now = os::now();
        feeder.feed(&mut remote, now);
        if let Some(finding) = &mut finding
            && now >= start
            // After the end, nothing reaches the deck any more.
            && !signs.done.load(Ordering::Acquire)
            && let Some(answer) = finding.turn(&track, now - start)
        {
            if let Some((_, beats)) = answer.beats() {
                feeder.beats_at(now, Arc::clone(beats));
                feeder.feed(&mut remote, now);
            }
            if let Some(keyboard) = &mut keyboard {
                keyboard.searched(answer.beats().map(|(grid, _)| grid.clone()), &answer.text());
            }
        }
        // Also gives what had no room in the queue until now.
        remote.report(now);
        remote.take_late_events(&mut events);
        for found in events.drain(..) {
            let place = match found.kind {
                LateKind::TookTooLong => 0,
                LateKind::ReadyTooLate => 1,
                LateKind::LeftOut => 2,
            };
            counts[place] += found.count;
            if late.len() < MOST_EVENTS {
                late.push(event(script, found.when.saturating_sub(start), found.kind, found.count, found.took_ns));
            }
        }
        if signs.done.load(Ordering::Acquire) || line.is_over() {
            break;
        }
        let blocks = signs.blocks.load(Ordering::Relaxed);
        if blocks != progress.0 {
            progress = (blocks, now);
            errors_before = errors_now();
        } else if now.saturating_sub(progress.1) > STALLED {
            stalled = 1;
            notes.push("The card stopped asking for sound.".into());
            signs.done.store(true, Ordering::Release);
            break;
        }
        // Its thread asks again and again without a pause, before all other programs. So it must end soon.
        if errors_now() - errors_before > MOST_ERRORS {
            stalled = 1;
            notes.push("The card only gave errors, so the run stopped early.".into());
            signs.done.store(true, Ordering::Release);
            break;
        }
        if now.saturating_sub(start) > most_time {
            stalled = 1;
            notes.push("The card played far too slowly, so the run stopped early.".into());
            signs.done.store(true, Ordering::Release);
            break;
        }
        match &mut keyboard {
            Some(keyboard) => {
                if let ControlFlow::Break(why) = keyboard.turn(&mut remote, track_rate, TURN) {
                    notes.extend(why);
                    signs.done.store(true, Ordering::Release);
                }
            }
            None => os::sleep_until(feeder.due().min(now + TURN)),
        }
    }
    os::ask_priority(0);

    #[cfg(all(feature = "card", target_os = "linux"))]
    let refused = match &line {
        Line::Card(playing) => playing.refused.clone(),
        Line::Clock(_) => None,
    };
    #[cfg(not(all(feature = "card", target_os = "linux")))]
    let refused: Option<String> = None;
    let (live, said) = line.finish()?;
    if let Some(why) = &refused {
        notes.push(format!("The card didn't take blocks of {block}: {why}."));
    }
    // The first ones say what began it.
    for (at, what) in said.iter().take(3) {
        notes.push(format!("The card said at {} s: {what}", rounded(*at as f64 / 1e9)));
    }
    remote.take_late_events(&mut events);
    for found in events.drain(..) {
        counts[match found.kind {
            LateKind::TookTooLong => 0,
            LateKind::ReadyTooLate => 1,
            LateKind::LeftOut => 2,
        }] += found.count;
    }
    let report = remote.report(os::now());
    let mut problems = Vec::new();
    let mut not_saved = None;
    match saving.map(Tape::finish) {
        Some(Err(err)) => not_saved = Some(err),
        Some(Ok(_)) if live.not_saved > 0 => {
            let frames = live.not_saved;
            problems.push(format!("the disk was too slow, so {frames} frames are missing in the saved sound"));
        }
        Some(Ok(saved)) if saved < live.frames => {
            notes.push("The saved sound stops early, because a WAV file can't be longer.".into());
        }
        _ => {}
    }
    // What the ring for late moments had no room for counts as left out.
    let left_out = report.late_blocks.saturating_sub(counts[0] + counts[1]);
    let seen = match signs.block.load(Ordering::Relaxed) {
        0 => block,
        seen => seen,
    };
    let still = live.holes.saturating_sub(left_out * u64::from(seen)) as f64 * 1000.0 / f64::from(rate);
    #[cfg(all(feature = "card", target_os = "linux"))]
    let (xruns, other) = (errors.xruns.load(Ordering::Relaxed), errors.other.load(Ordering::Relaxed));
    #[cfg(not(all(feature = "card", target_os = "linux")))]
    let (xruns, other) = (0, 0);
    #[cfg(all(feature = "card", target_os = "linux"))]
    let (name, card_details) = match card {
        Some(card) => {
            let said: Vec<Value> =
                said.iter().map(|(at, what)| json!({"at": rounded(*at as f64 / 1e9), "what": what})).collect();
            let details = json!({
                "format": card.format.to_string(), "channels": card.channels(), "refused": refused, "said": said,
            });
            (Some(card.name), details)
        }
        None => (None, Value::Null),
    };
    #[cfg(not(all(feature = "card", target_os = "linux")))]
    let (name, card_details) = (None, Value::Null);

    Ok(Facts {
        late: json!({
            "blocks": report.late_blocks, "took_too_long": counts[0], "ready_too_late": counts[1],
            "left_out": counts[2], "once": 0, "once_max_us": micros(live.all.max()),
            "stood_still_ms": if options.to == To::Card && still <= CARD_EXACT_MS { 0.0 } else { rounded(still) },
            "presses": report.late_presses, "hands": report.late_hands, "events": late,
        }),
        missing: report.status.missing,
        xruns,
        other_errors: other + stalled,
        card: name,
        card_details,
        block: seen,
        frames: live.frames,
        seconds: live.frames as f64 / f64::from(rate),
        cpu_ns: live.sound.cpu_ns,
        allocations: live.sound.allocations,
        page_faults: live.sound.page_faults,
        deck_bytes,
        broken: live.sound.broken,
        silent: live.sound.silent,
        hash: None,
        priority_got: live.priority.1,
        memory_locked,
        all: live.all,
        sections: live.sections,
        wake: Some(live.wake),
        notes,
        problems,
        not_saved,
    })
}
