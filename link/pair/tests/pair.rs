//! Two whole players in two programs, and a cable that goes at the worst moments. The songs are no music: each frame says
//! which one it is, so the test knows exactly what was heard. Everything runs on the real clock.
//!
//! `EVIDENCE=FOLDER` keeps what each test saw there, and pictures of the player without a stick.
use deck_pair::stand::{
    BEAT, Cable, Child, Cut, Made, RATE, Result, SECOND, Tree, close_for_writing, fresh, noted, story, tree, until,
    write_stick,
};
use serde_json::{Value, json};
use std::ffi::{OsStr, OsString};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::{Duration, Instant};

const PROGRAM: &str = env!("CARGO_BIN_EXE_deck-pair");
const SHORT: Made = Made { id: 1, title: "Short", first: 0, seconds: 16, beats: true };
const LONG: Made = Made { id: 2, title: "Long", first: 10_000_000, seconds: 24, beats: true };
/// Player A plays this one from its own stick, all the time.
const OWN: Made = Made { id: 3, title: "Own", first: 20_000_000, seconds: 90, beats: true };
const NEW: Made = Made { id: 4, title: "New", first: 30_000_000, seconds: 6, beats: true };
/// The library calls it by the same number as [`LONG`], and it is another file.
const FALSE: Made = Made { id: 2, title: "Long", first: 40_000_000, seconds: 24, beats: true };

const PLAIN: Made = Made { id: 5, title: "Plain", first: 50_000_000, seconds: 24, beats: false };

/// Bytes a second: five times as fast as these songs play. A real cable is faster, and then there is less to see.
const SPEED: u64 = 2_000_000;
const SOON: Duration = Duration::from_secs(15);

fn ms(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

/// What came out of a player: `(place in the song, frames)`, and how many frames were mixed before that.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Piece {
    from: u64,
    many: u64,
    mixed: u64,
}

/// The pieces of one song, one after the other. Silence between two of them is a hole, and so is a frame of another song.
fn pieces(heard: &Value, song: Made) -> Result<Vec<Piece>> {
    let mut pieces = Vec::<Piece>::new();
    let (mut mixed, mut hole) = (0, None);
    for one in heard.as_array().ok_or("nothing was heard")? {
        let (from, many) = (one[1].as_u64().unwrap_or(0), one[2].as_u64().unwrap_or(0));
        match one[0].as_str() {
            Some("song") if (song.first..song.first + song.frames()).contains(&from) => {
                if let Some(hole) = hole.filter(|_| !pieces.is_empty()) {
                    return Err(format!("{hole} in the middle of {}: {heard}", song.title).into());
                }
                pieces.push(Piece { from: from - song.first, many, mixed });
                (mixed, hole) = (0, None);
            }
            Some("mixed") => mixed += many,
            _ => hole = Some(one.clone()),
        }
    }
    Ok(pieces)
}

/// It went on without a step, except that some pieces begin exactly `back` frames earlier, once for each lap of a loop.
/// Gives the number of laps, and the first and last place.
fn goes_on(pieces: &[Piece], back: u64) -> Result<(usize, u64, u64)> {
    let (Some(first), Some(last)) = (pieces.first(), pieces.last()) else { return Err("nothing was heard".into()) };
    let mut laps = 0;
    for pair in pieces.windows(2) {
        let next = pair[0].from + pair[0].many + pair[1].mixed;
        // A loop takes 10 ms to come round, and a hand that starts it is no longer.
        if pair[1].mixed > 1000 || next != pair[1].from && next != pair[1].from + back {
            return Err(format!("from {:?} it went to {:?}", pair[0], pair[1]).into());
        }
        laps += usize::from(next != pair[1].from);
    }
    Ok((laps, first.from, last.from + last.many))
}

struct Stand {
    folder: PathBuf,
    name: String,
    stick: PathBuf,
    before: Tree,
    a: Child,
    b: Child,
    evidence: Value,
}

impl Stand {
    /// Player A has a stick with these songs, that nobody can write to, and plays [`OWN`]. Player B has none.
    fn new(name: &str, songs: &[Made]) -> Result<Stand> {
        let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("pair").join(name);
        fresh(&folder)?;
        let stick = folder.join("STICK");
        write_stick(&stick, songs)?;
        let before = tree(&stick)?;
        close_for_writing(&stick)?;
        let mut a = lender(&stick)?;
        let copies = folder.join("copies");
        let b = Child::start(
            PROGRAM.as_ref(),
            &["--number".as_ref(), "2".as_ref(), "--copies".as_ref(), copies.as_os_str()],
        )?;
        until(&mut a, SOON, "A has its list", |state| state["source"]["is"] == "ready")?;
        a.say("load Own")?;
        until(&mut a, SOON, "A has its song", |state| state["deck"]["state"] == "paused")?;
        a.say("tap play")?;
        let evidence =
            json!({ "songs": songs.iter().map(|song| json!([song.title, song.seconds])).collect::<Vec<_>>() });
        Ok(Stand { folder, name: name.into(), stick, before, a, b, evidence })
    }

    fn cable(&mut self, speed: u64) -> Result<Cable> {
        Cable::between(&mut self.a, &mut self.b, speed)
    }

    fn b(&mut self, what: &str, is: impl Fn(&Value) -> bool) -> Result<Value> {
        until(&mut self.b, SOON, what, is)
    }

    fn list(&mut self) -> Result<Value> {
        self.b("B has the list", |state| state["source"]["is"] == "ready")
    }

    /// Loads a song on a deck that is empty or stands still, and starts it.
    fn play(&mut self, song: Made) -> Result<()> {
        self.b.say(&format!("load {}", song.title))?;
        self.b("the song is on the deck", |state| state["deck"]["track"]["title"] == song.title)?;
        self.b.say("tap play")?;
        self.b("it plays", |state| state["deck"]["state"] == "playing").map(drop)
    }

    fn keep(&mut self, what: &str, value: Value) {
        self.evidence[what] = value;
    }

    /// A picture of the screen of player B.
    fn picture(&mut self, name: &str) -> Result<()> {
        if let Some(folder) = std::env::var_os("EVIDENCE") {
            fs::create_dir_all(&folder)?;
            let file = Path::new(&folder).join(format!("{}-{name}.png", self.name));
            self.b.say(&format!("picture {}", file.display()))?;
        }
        Ok(())
    }

    /// What must be true after each test: the stick is as it was, player A played on, and nothing on either player ever
    /// waited for the other one.
    fn finish(mut self) -> Result<()> {
        self.a_played_on()?;
        for (name, player) in [("a", &mut self.a), ("b", &mut self.b)] {
            let pair = player.state()?["pair"].clone();
            self.evidence[name] = pair.clone();
            for what in ["slowest_turn_ms", "slowest_sound_ms"] {
                let slowest = pair[what].as_u64().ok_or("it doesn't say how long it took")?;
                // A lost line takes a second to notice. Whoever waited for it would stand still for that long.
                assert!(slowest < 600, "{name}: {what} is {slowest}");
            }
        }
        let heard = self.b.say("heard")?;
        self.keep("heard_by_b", heard);
        assert_eq!(
            tree(&self.stick)?.iter().map(plain).collect::<Vec<_>>(),
            self.before.iter().map(plain).collect::<Vec<_>>()
        );
        if let Some(folder) = std::env::var_os("EVIDENCE") {
            fs::create_dir_all(&folder)?;
            fs::write(Path::new(&folder).join(format!("{}.json", self.name)), format!("{:#}\n", self.evidence))?;
        }
        drop((self.a, self.b));
        fresh(&self.folder)?;
        Ok(())
    }

    /// The new player A that stands in the place of the last one plays too.
    fn a_begins_again(&mut self) -> Result<()> {
        until(&mut self.a, SOON, "A has its list", |state| state["source"]["is"] == "ready")?;
        self.a.say("load Own")?;
        until(&mut self.a, SOON, "A has its song", |state| state["deck"]["state"] == "paused")?;
        self.a.say("tap play")?;
        sleep(ms(500));
        Ok(())
    }

    fn a_played_on(&mut self) -> Result<()> {
        let heard = self.a.say("heard")?;
        let (_, from, to) = goes_on(&pieces(&heard, OWN)?, 0)?;
        let now = self.a.state()?["deck"]["place"].as_f64().unwrap_or(0.0);
        assert!(
            from < 1000 && (to as f64 / f64::from(RATE) - now).abs() < 0.5,
            "A played from {from} to {to}, and is at {now}"
        );
        self.keep("a_played_frames", json!(to - from));
        Ok(())
    }
}

/// Everything but the rights, which the test itself has taken away.
fn plain(one: &(PathBuf, u64, std::time::SystemTime, u32, String)) -> (&PathBuf, u64, std::time::SystemTime, &String) {
    (&one.0, one.1, one.2, &one.4)
}

fn lender(stick: &Path) -> Result<Child> {
    let args: [&OsStr; 5] =
        ["--number".as_ref(), "1".as_ref(), "--stick".as_ref(), stick.as_os_str(), "--lends".as_ref()];
    Child::start(PROGRAM.as_ref(), &args)
}

fn says(state: &Value, words: &str) -> bool {
    let said = state["said"].as_array();
    said.is_some_and(|said| said.iter().any(|one| one["text"].as_str().is_some_and(|text| text.contains(words))))
}

/// How long it took from one note of B to another, in milliseconds.
fn between(state: &Value, from: &str, to: &str) -> Option<u64> {
    let journal = state["pair"]["journal"].as_array()?;
    let at =
        |what: &str| journal.iter().find(|one| one[1].as_str().is_some_and(|note| note.starts_with(what)))?[0].as_u64();
    at(to)?.checked_sub(at(from)?)
}

fn lost_before_loading(name: &str, how: Cut) -> Result<()> {
    let mut stand = Stand::new(name, &[SHORT, LONG, OWN])?;
    let cable = stand.cable(SPEED)?;
    stand.list()?;
    cable.cut(how);
    let cut = Instant::now();
    let state = stand.b("B says that A doesn't answer", |state| state["source"]["is"] == "silent")?;
    stand.keep("noticed_after_ms", json!(cut.elapsed().as_millis() as u64));
    assert_eq!(state["source"]["songs"], 3);
    // The list can still be read, and nothing can be loaded from it (rule N3).
    let error = stand.b.say("load Long");
    let state = stand.b.state()?;
    assert!(!noted(&state, "chosen 1") && state["deck"]["state"] == "empty", "{error:?} {state}");
    assert_eq!(state["list"]["many"], 3);
    // Nobody has pulled out a stick, as far as B can know.
    assert!(says(&state, "Player 1 doesn’t answer") && !says(&state, "pulled out"), "{state}");
    stand.picture("silent")?;
    drop(cable);

    let plugged = Instant::now();
    let _cable = stand.cable(SPEED)?;
    stand.list()?;
    stand.keep("back_after_ms", json!(plugged.elapsed().as_millis() as u64));
    stand.play(LONG)?;
    stand.b("all of it came", |state| noted(state, "end 1: whole") && noted(state, "read 1: Same"))?;
    stand.finish()
}

#[test]
fn a_cable_that_is_closed_before_loading() -> Result<()> {
    lost_before_loading("before-closed", Cut::Closed)
}

#[test]
fn a_cable_that_falls_silent_before_loading() -> Result<()> {
    lost_before_loading("before-silent", Cut::Silent)
}

/// The new song never gets its first second. What plays goes on, and stays on the deck.
fn lost_before_the_first_second(name: &str, how: Cut) -> Result<()> {
    let mut stand = Stand::new(name, &[SHORT, LONG, OWN])?;
    let cable = stand.cable(SPEED)?;
    stand.list()?;
    stand.play(SHORT)?;
    stand.b("all of it came", |state| noted(state, "end 1: whole"))?;
    cable.cut_after(200_000, how);
    stand.b.say("load Long")?;
    let state = stand.b("B says that it can't be played", |state| !state["refused"].is_null())?;
    assert!(cable.is_cut());
    assert_eq!((&state["deck"]["track"]["title"], &state["deck"]["state"]), (&json!("Short"), &json!("playing")));
    stand.keep("refused_after_ms", json!(between(&state, "chosen 2", "refused 2")));
    // The file isn't to blame, from the first moment on.
    let state = stand.b("B says why", |state| says(state, "Not loaded: "))?;
    assert!(says(&state, "Not loaded: Player 1 doesn’t answer") && !says(&state, "This file"), "{state}");
    stand.picture("refused")?;
    let state = stand.b("B knows that A is away", |state| state["source"]["is"] == "silent")?;
    assert!(says(&state, "Not loaded: Player 1 doesn’t answer"), "{state}");
    stand.b("it plays to its end", |state| state["deck"]["state"] == "paused")?;
    let heard = stand.b.say("heard")?;
    let (laps, from, to) = goes_on(&pieces(&heard, SHORT)?, 0)?;
    assert!(laps == 0 && from < 1000 && to + 1000 > SHORT.frames(), "{laps} laps, {from} to {to}");
    drop(cable);

    let _cable = stand.cable(SPEED)?;
    stand.list()?;
    stand.play(LONG)?;
    stand.b("all of it came", |state| noted(state, "end 3: whole") && noted(state, "read 3: Same"))?;
    stand.finish()
}

#[test]
fn a_cable_that_is_closed_before_the_first_second() -> Result<()> {
    lost_before_the_first_second("first-second-closed", Cut::Closed)
}

#[test]
fn a_cable_that_falls_silent_before_the_first_second() -> Result<()> {
    lost_before_the_first_second("first-second-silent", Cut::Silent)
}

/// B plays [`LONG`], and the cable goes when 10 seconds of it are there.
fn cut_in_the_middle(stand: &mut Stand, how: Cut) -> Result<Cable> {
    let cable = stand.cable(SPEED)?;
    stand.list()?;
    cable.cut_after(10 * SECOND, how);
    stand.play(LONG)?;
    let state = stand.b("B says that A doesn't answer", |state| state["source"]["is"] == "silent")?;
    stand.b("it says so over the track", |state| says(state, "Player 1 doesn’t answer"))?;
    stand.picture("a-part-of-the-song")?;
    let read = state["deck"]["read"].as_f64().unwrap_or(0.0);
    assert!(cable.is_cut() && (5.0..11.0).contains(&read) && state["deck"]["state"] == "playing", "{state}");
    stand.keep("seconds_there_after_the_cut", json!(read));
    Ok(cable)
}

/// The rest of [`LONG`] is there. B leaves the loop, if it needed one, and plays to the end. All of it was heard in one go.
fn then_to_the_end(stand: &mut Stand, looped: bool) -> Result<()> {
    let state = stand.b("the rest came", |state| noted(state, "end 1: whole") && noted(state, "read 1: Same"))?;
    stand.picture("back")?;
    assert_eq!(state["deck"]["loop"].is_null(), !looped, "{state}");
    if looped {
        stand.b.say("tap loop-out")?;
    }
    let state = until(&mut stand.b, ms(30_000), "the song is over", |state| state["deck"]["state"] == "paused")?;
    assert_eq!(state["sound"]["missing_frames"], 0, "the deck never came to a part that wasn't there");
    let heard = stand.b.say("heard")?;
    let (laps, from, to) = goes_on(&pieces(&heard, LONG)?, 4 * BEAT)?;
    assert!((laps > 0) == looped && from < 1000 && to + 1000 > LONG.frames(), "{laps} laps, {from} to {to}");
    stand.keep("laps", json!(laps));
    Ok(())
}

fn lost_while_loading(name: &str, how: Cut) -> Result<()> {
    let mut stand = Stand::new(name, &[SHORT, LONG, OWN])?;
    let cable = cut_in_the_middle(&mut stand, how)?;
    let state = stand.b("the loop is on", |state| !state["deck"]["loop"].is_null())?;
    assert_eq!(state["deck"]["loop"]["beats"], 4.0);
    stand.keep("loop", state["deck"]["loop"].clone());
    // One lap takes 2 seconds.
    sleep(ms(4500));
    stand.picture("loop")?;
    let state = stand.b.state()?;
    assert_eq!((&state["deck"]["state"], &state["sound"]["missing_frames"]), (&json!("playing"), &json!(0)));
    assert!(!noted(&state, "end 1: cut"), "it still waits for the rest");
    drop(cable);

    let plugged = Instant::now();
    let cable = stand.cable(SPEED)?;
    stand.b("the rest came", |state| noted(state, "end 1: whole"))?;
    stand.keep("rest_after_ms", json!(plugged.elapsed().as_millis() as u64));
    // Only what was missing: it doesn't begin again.
    assert!(cable.passed() < 16 * SECOND, "{} bytes", cable.passed());
    stand.keep("rest_bytes", json!(cable.passed()));
    then_to_the_end(&mut stand, true)?;
    stand.finish()
}

#[test]
fn a_cable_that_is_closed_while_loading() -> Result<()> {
    lost_while_loading("while-closed", Cut::Closed)
}

#[test]
fn a_cable_that_falls_silent_while_loading() -> Result<()> {
    lost_while_loading("while-silent", Cut::Silent)
}

/// It is back before the deck comes near the end of what is there. The player hears nothing of it.
#[test]
fn a_cable_that_comes_back_at_once() -> Result<()> {
    let mut stand = Stand::new("at-once", &[SHORT, LONG, OWN])?;
    drop(cut_in_the_middle(&mut stand, Cut::Closed)?);
    let _cable = stand.cable(SPEED)?;
    then_to_the_end(&mut stand, false)?;
    stand.finish()
}

/// Nobody knows its beats, so there is no loop. It is the same when the cable goes before the other player has found out
/// that the file is the right one. Then the deck stops at the end of what is there, and Play goes on when the rest came.
#[test]
fn without_beats_it_stops_at_the_end_of_what_is_there() -> Result<()> {
    let mut stand = Stand::new("no-beats", &[PLAIN, OWN])?;
    let cable = stand.cable(SPEED)?;
    stand.list()?;
    cable.cut_after(10 * SECOND, Cut::Closed);
    stand.play(PLAIN)?;
    let state = stand.b("it stops", |state| state["deck"]["state"] == "paused")?;
    let (read, place) = (&state["deck"]["read"], &state["deck"]["place"]);
    let (read, place) = (read.as_f64().unwrap_or(0.0), place.as_f64().unwrap_or(0.0));
    assert!((5.0..11.0).contains(&read) && (read - place).abs() < 0.1, "{place} of {read}");
    assert!(state["deck"]["loop"].is_null() && !noted(&state, "end 1: cut"));
    stand.keep("stopped_at_second", json!(place));
    drop(cable);

    let _cable = stand.cable(SPEED)?;
    stand.b("the rest came", |state| noted(state, "end 1: whole") && noted(state, "read 1: Same"))?;
    stand.b.say("tap play")?;
    stand.b("it plays", |state| state["deck"]["state"] == "playing")?;
    until(&mut stand.b, ms(30_000), "the song is over", |state| state["deck"]["state"] == "paused")?;
    let heard = stand.b.say("heard")?;
    let mut last = 0;
    for one in heard.as_array().ok_or("nothing was heard")?.iter().filter(|one| one[0] == "song") {
        let from = one[1].as_u64().unwrap_or(0).saturating_sub(PLAIN.first);
        // It fades out and in where it stopped.
        assert!(from.abs_diff(last) < 5000, "from {last} to {from}: {heard}");
        last = from + one[2].as_u64().unwrap_or(0);
    }
    assert!(last + 1000 > PLAIN.frames(), "{last}");
    stand.finish()
}

#[derive(Clone, Copy, PartialEq)]
enum After {
    Cable(Cut),
    /// Player A loses its power.
    Power,
    /// The owner takes the stick out of player A. The cable stays.
    Stick,
}

fn lost_after_loading(name: &str, how: After) -> Result<()> {
    let mut stand = Stand::new(name, &[SHORT, OWN])?;
    let cable = stand.cable(SPEED)?;
    stand.list()?;
    stand.play(SHORT)?;
    stand.b("all of it came", |state| noted(state, "end 1: whole") && noted(state, "read 1: Same"))?;
    let out = stand.folder.join("OUT");
    match how {
        After::Cable(how) => cable.cut(how),
        After::Power => {
            stand.a_played_on()?;
            std::mem::replace(&mut stand.a, lender(&stand.stick)?).kill()?;
        }
        After::Stick => fs::rename(&stand.stick, &out)?,
    }
    let (is, words) = match how {
        After::Stick => ("gone", "No stick in player 1"),
        After::Cable(_) | After::Power => ("silent", "Player 1 doesn’t answer"),
    };
    let state = stand.b("B says why it is away", |state| state["source"]["is"] == is)?;
    stand.b("it says so over the track", |state| says(state, words))?;
    let place = state["deck"]["place"].as_f64().unwrap_or(99.0);
    assert!(place < 14.0, "it was gone before the end, and not after {place} seconds");
    stand.keep("gone_at_second", json!(place));
    stand.b("it plays to its end", |state| state["deck"]["state"] == "paused")?;
    let heard = stand.b.say("heard")?;
    let (laps, from, to) = goes_on(&pieces(&heard, SHORT)?, 0)?;
    assert!(laps == 0 && from < 1000 && to + 1000 > SHORT.frames(), "{laps} laps, {from} to {to}");
    if how == After::Stick {
        fs::rename(&out, &stand.stick)?;
        stand.list()?;
    }
    if how == After::Power {
        stand.a_begins_again()?;
        let _cable = stand.cable(SPEED)?;
        stand.list()?;
        return stand.finish();
    }
    stand.finish()
}

#[test]
fn a_cable_that_is_closed_after_loading() -> Result<()> {
    lost_after_loading("after-closed", After::Cable(Cut::Closed))
}

#[test]
fn a_cable_that_falls_silent_after_loading() -> Result<()> {
    lost_after_loading("after-silent", After::Cable(Cut::Silent))
}

#[test]
fn the_player_with_the_stick_loses_its_power_after_loading() -> Result<()> {
    lost_after_loading("after-power", After::Power)
}

#[test]
fn the_stick_is_taken_out_of_the_other_player_after_loading() -> Result<()> {
    lost_after_loading("after-stick", After::Stick)
}

/// Player A has no power for a while, in the middle of a song that B loads from it.
#[test]
fn the_player_with_the_stick_loses_its_power_while_loading() -> Result<()> {
    let mut stand = Stand::new("while-power", &[SHORT, LONG, OWN])?;
    let _cable = stand.cable(SPEED)?;
    stand.list()?;
    stand.play(LONG)?;
    stand.b("some of it came", |state| state["deck"]["read"].as_f64().is_some_and(|read| read > 7.0))?;
    stand.a_played_on()?;
    std::mem::replace(&mut stand.a, lender(&stand.stick)?).kill()?;
    stand.b("B says that A doesn't answer", |state| state["source"]["is"] == "silent")?;
    stand.b("the loop is on", |state| !state["deck"]["loop"].is_null())?;
    stand.a_begins_again()?;
    let _cable = stand.cable(SPEED)?;
    then_to_the_end(&mut stand, true)?;
    stand.finish()
}

/// A stick that is gone can still show its folder for a while, from the memory of the computer. Then only reading fails.
#[test]
fn a_dead_stick_that_still_shows_its_files_counts_as_gone() -> Result<()> {
    let mut stand = Stand::new("while-dead", &[SHORT, LONG, OWN])?;
    let _cable = stand.cable(SPEED)?;
    stand.list()?;
    stand.play(LONG)?;
    stand.b("some of it came", |state| state["deck"]["read"].as_f64().is_some_and(|read| read > 7.0))?;
    let music: Vec<_> =
        stand.before.iter().map(|one| stand.stick.join(&one.0)).filter(|place| is_music(place)).collect();
    let may = |mode| music.iter().try_for_each(|place| fs::set_permissions(place, fs::Permissions::from_mode(mode)));
    assert_eq!(music.len(), 3);
    may(0)?;
    let there = stand.stick.join("DECKS").is_dir();
    stand.b("B says that it is gone", |state| state["source"]["is"] == "gone")?;
    let state = stand.b("the loop is on", |state| !state["deck"]["loop"].is_null())?;
    assert!(there && !noted(&state, "end 1: cut"), "it still waits for the rest");
    sleep(ms(2500));
    may(0o444)?;
    then_to_the_end(&mut stand, true)?;
    stand.finish()
}

/// The stick is pulled out, and the first error comes before Linux takes its folder away. The songs that were read before
/// are still in the memory of the computer, so the stick looks alive.
#[test]
fn an_error_just_before_the_stick_is_gone_is_not_the_end_of_the_song() -> Result<()> {
    let mut stand = Stand::new("while-error", &[SHORT, LONG, OWN])?;
    let out = stand.folder.join("OUT");
    let place = music(&stand.before, "Long")?;
    let _cable = stand.cable(SPEED)?;
    stand.list()?;
    stand.play(LONG)?;
    stand.b("some of it came", |state| state["deck"]["read"].as_f64().is_some_and(|read| read > 7.0))?;
    fs::set_permissions(stand.stick.join(&place), fs::Permissions::from_mode(0o000))?;
    sleep(ms(500));
    fs::rename(&stand.stick, &out)?;
    fs::set_permissions(out.join(&place), fs::Permissions::from_mode(0o444))?;
    stand.b("B says that it is gone", |state| state["source"]["is"] == "gone")?;
    let state = stand.b("the loop is on", |state| !state["deck"]["loop"].is_null())?;
    assert!(!noted(&state, "end 1: cut"), "it still waits for the rest");
    fs::rename(&out, &stand.stick)?;
    then_to_the_end(&mut stand, true)?;
    stand.finish()
}

/// Only this file is broken, and the stick stays. Then the song ends where it can't be read, and B doesn't try for ever.
#[test]
fn a_song_that_breaks_in_the_middle_ends_there() -> Result<()> {
    let mut stand = Stand::new("while-broken", &[SHORT, LONG, OWN])?;
    let place = stand.stick.join(music(&stand.before, "Long")?);
    let _cable = stand.cable(SPEED)?;
    stand.list()?;
    stand.play(LONG)?;
    stand.b("some of it came", |state| state["deck"]["read"].as_f64().is_some_and(|read| read > 7.0))?;
    fs::set_permissions(&place, fs::Permissions::from_mode(0o000))?;
    let broken = Instant::now();
    let state = stand.b("the song ends", |state| noted(state, "end 1: cut"))?;
    stand.keep("ended_after_ms", json!(broken.elapsed().as_millis() as u64));
    assert_eq!((&state["source"]["is"], &state["deck"]["state"]), (&json!("ready"), &json!("playing")));
    fs::set_permissions(&place, fs::Permissions::from_mode(0o444))?;
    stand.finish()
}

/// The music file of the song with this title.
fn music(tree: &Tree, title: &str) -> Result<PathBuf> {
    let is = |place: &Path| is_music(place) && place.to_string_lossy().contains(title);
    Ok(tree.iter().map(|one| &one.0).find(|place| is(place)).cloned().ok_or("it isn't there")?)
}

fn is_music(place: &Path) -> bool {
    place.extension().is_some_and(|ending| ending == "wav")
}

/// The library names a song, and its file isn't on the stick. What plays goes on, and B doesn't ask for it for ever.
#[test]
fn a_song_that_is_missing_on_the_stick_is_refused_once() -> Result<()> {
    let mut stand = Stand::new("missing", &[SHORT, LONG, OWN])?;
    let hidden = stand.folder.join("HIDDEN");
    let place = stand.stick.join(music(&stand.before, "Long")?);
    let folder = place.parent().ok_or("it is in a folder")?.to_path_buf();
    // Only the owner of the stick can do this.
    let may = |mode| fs::set_permissions(&folder, fs::Permissions::from_mode(mode));
    may(0o755)?;
    let when = fs::metadata(&folder)?.modified()?;
    fs::rename(&place, &hidden)?;

    let _cable = stand.cable(SPEED)?;
    stand.list()?;
    stand.play(SHORT)?;
    stand.b("all of it came", |state| noted(state, "end 1: whole") && noted(state, "read 1: Same"))?;
    stand.b.say("load Long")?;
    let state = stand.b("B says that it can't be played", |state| !state["refused"].is_null())?;
    assert_eq!((&state["deck"]["track"]["title"], &state["deck"]["state"]), (&json!("Short"), &json!("playing")));
    sleep(ms(500));
    let answered = |stand: &mut Stand| -> Result<u64> {
        stand.a.state()?["pair"]["answered"].as_u64().ok_or_else(|| "it doesn't count its answers".into())
    };
    let before = answered(&mut stand)?;
    sleep(ms(2000));
    let more = answered(&mut stand)? - before;
    // It looks about 3 times a second whether the stick is there.
    assert!(more < 20, "{more} questions in 2 seconds");
    stand.keep("questions_in_2_seconds", json!(more));

    fs::rename(&hidden, &place)?;
    fs::File::open(&folder)?.set_modified(when)?;
    may(0o555)?;
    stand.b("Short plays to its end", |state| state["deck"]["state"] == "paused")?;
    stand.play(LONG)?;
    stand.b("all of it came", |state| noted(state, "read 3: Same"))?;
    stand.finish()
}

/// Another folder takes the place of the stick, as when the owner puts in another one. Nobody writes to either.
fn exchange(stand: &mut Stand, next: &Path, out: &Path) -> Result<()> {
    fs::rename(&stand.stick, out)?;
    fs::rename(next, &stand.stick)?;
    stand.before = tree(&stand.stick)?;
    Ok(())
}

/// The Mac has exported again while the stick was out: one song went, one is new, and [`LONG`] is the same file as before.
#[test]
fn the_cable_comes_back_after_another_export() -> Result<()> {
    let mut stand = Stand::new("another-export", &[SHORT, LONG, OWN])?;
    // The Mac works on its own copy of the stick, before anything is shared.
    let (next, out) = (stand.folder.join("NEXT"), stand.folder.join("OUT"));
    copy(&stand.stick, &next)?;
    write_stick(&next, &[LONG, NEW, OWN])?;
    close_for_writing(&next)?;

    let cable = cut_in_the_middle(&mut stand, Cut::Silent)?;
    stand.b("the loop is on", |state| !state["deck"]["loop"].is_null())?;
    let old = stand.before.clone();
    exchange(&mut stand, &next, &out)?;
    drop(cable);
    let _cable = stand.cable(SPEED)?;
    let state = stand.b("the rest came", |state| noted(state, "end 1: whole") && noted(state, "read 1: Same"))?;
    assert!(noted(&state, "moved 1") && state["source"]["songs"] == 3, "{state}");
    let lists = fs::read_dir(stand.folder.join("copies"))?.count();
    assert_eq!(lists, 1, "only the list that is shown stays");
    then_to_the_end(&mut stand, true)?;
    assert!(stand.b.say("load Short").is_err(), "it isn't on the new export");
    stand.play(NEW)?;
    stand.b("all of it came", |state| noted(state, "read 2: Same"))?;
    assert_eq!(tree(&out)?.iter().map(plain).collect::<Vec<_>>(), old.iter().map(plain).collect::<Vec<_>>());
    stand.finish()
}

/// The same stick was written again, and the song with this number is another file now, with the same length. The half
/// that B has gets nothing of it.
#[test]
fn a_new_export_with_another_file_never_gives_the_rest_of_a_song() -> Result<()> {
    let mut stand = Stand::new("changed-song", &[SHORT, LONG, OWN])?;
    let (next, out) = (stand.folder.join("NEXT"), stand.folder.join("OUT"));
    copy(&stand.stick, &next)?;
    // The export keeps a file that is there already. So the old one goes first.
    fs::remove_file(next.join(music(&stand.before, "Long")?))?;
    write_stick(&next, &[SHORT, FALSE, OWN])?;
    let (old, new) = (
        fs::read(stand.stick.join(music(&stand.before, "Long")?))?,
        fs::read(next.join(music(&tree(&next)?, "Long")?))?,
    );
    assert!(old.len() == new.len() && old != new, "the same length, and other bytes");
    close_for_writing(&next)?;

    let cable = cut_in_the_middle(&mut stand, Cut::Closed)?;
    exchange(&mut stand, &next, &out)?;
    drop(cable);
    let _cable = stand.cable(SPEED)?;
    let state = stand.b("B has the new list", |state| state["source"]["is"] == "ready")?;
    let there = state["deck"]["read"].clone();
    stand.b("the loop is on", |state| !state["deck"]["loop"].is_null())?;
    sleep(ms(2500));
    let state = stand.b.state()?;
    assert_eq!((&state["deck"]["read"], &state["deck"]["state"]), (&there, &json!("playing")));
    assert!(!noted(&state, "end 1: whole") && !noted(&state, "moved 1"));

    // Chosen again, it is the new file.
    stand.b.say("load Long")?;
    stand.b("all of the new one came", |state| noted(state, "end 2: whole") && noted(state, "read 2: Same"))?;
    stand.b.say("tap play")?;
    sleep(ms(1000));
    let heard = stand.b.say("heard")?;
    let (laps, from, to) = goes_on(&pieces(&heard, FALSE)?, 0)?;
    assert!(laps == 0 && from < 1000 && to > from, "{laps} laps, {from} to {to}");
    stand.finish()
}

fn copy(from: &Path, to: &Path) -> Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let (path, name) = {
            let entry = entry?;
            (entry.path(), entry.file_name())
        };
        if path.is_dir() {
            copy(&path, &to.join(name))?;
        } else {
            // Not `fs::copy`, which takes the rights along.
            fs::write(to.join(name), fs::read(&path)?)?;
        }
    }
    Ok(())
}

/// Another stick is in player A when the cable comes back. It has a song with the same number, which is another file.
#[test]
fn another_stick_never_gives_the_rest_of_a_song() -> Result<()> {
    let mut stand = Stand::new("another-stick", &[SHORT, LONG, OWN])?;
    let (other, out) = (stand.folder.join("OTHER"), stand.folder.join("OUT"));
    write_stick(&other, &[FALSE, NEW, OWN])?;
    close_for_writing(&other)?;

    let cable = cut_in_the_middle(&mut stand, Cut::Closed)?;
    exchange(&mut stand, &other, &out)?;
    drop(cable);
    let _cable = stand.cable(SPEED)?;
    let state = stand.b("B has the other list", |state| state["source"]["is"] == "ready")?;
    let there = state["deck"]["read"].clone();
    stand.b("the loop is on", |state| !state["deck"]["loop"].is_null())?;
    sleep(ms(3000));
    let state = stand.b.state()?;
    assert_eq!((&state["deck"]["read"], &state["deck"]["state"]), (&there, &json!("playing")));
    assert!(!noted(&state, "end 1: whole") && !noted(&state, "moved 1"));
    stand.picture("other-stick")?;

    // And the right one again.
    exchange(&mut stand, &out, &other)?;
    then_to_the_end(&mut stand, true)?;
    stand.finish()
}

/// The owner takes the stick out of player A while B is loading from it, and puts it back.
#[test]
fn the_stick_goes_out_of_the_other_player_while_loading_and_comes_back() -> Result<()> {
    let mut stand = Stand::new("while-stick", &[SHORT, LONG, OWN])?;
    let out = stand.folder.join("OUT");
    let _cable = stand.cable(SPEED)?;
    stand.list()?;
    stand.play(LONG)?;
    stand.b("some of it came", |state| state["deck"]["read"].as_f64().is_some_and(|read| read > 7.0))?;
    fs::rename(&stand.stick, &out)?;
    stand.b("B says that it is gone", |state| state["source"]["is"] == "gone")?;
    stand.b("the loop is on", |state| !state["deck"]["loop"].is_null())?;
    sleep(ms(2500));
    fs::rename(&out, &stand.stick)?;
    then_to_the_end(&mut stand, true)?;
    stand.finish()
}

/// The other way: each player has its own stick, and there is no cable.
#[test]
fn a_stick_for_each_player() -> Result<()> {
    let mut stand = Stand::new("own-stick", &[SHORT, LONG, OWN])?;
    let own = stand.folder.join("OWN");
    copy(&stand.stick, &own)?;
    let args: [OsString; 4] = ["--number".into(), "2".into(), "--stick".into(), own.clone().into()];
    stand.b = Child::start(PROGRAM.as_ref(), &args)?;
    stand.list()?;
    let out = stand.folder.join("OUT");
    let begun = Instant::now();
    stand.play(SHORT)?;
    stand.keep("load_and_play_ms", json!(begun.elapsed().as_millis() as u64));
    // The stick of A goes, and B doesn't notice.
    fs::rename(&stand.stick, &out)?;
    sleep(ms(2000));
    assert_eq!(stand.b.state()?["source"]["is"], "ready");
    fs::rename(&out, &stand.stick)?;
    // Its own one goes, after all of the song was read.
    fs::rename(&own, &out)?;
    stand.b("B says that it is gone", |state| state["source"]["is"] == "gone")?;
    stand.b("it plays to its end", |state| state["deck"]["state"] == "paused")?;
    let heard = stand.b.say("heard")?;
    let (laps, from, to) = goes_on(&pieces(&heard, SHORT)?, 0)?;
    assert!(laps == 0 && from < 1000 && to + 1000 > SHORT.frames(), "{laps} laps, {from} to {to}");
    stand.b.say("load Long").ok();
    assert_eq!(stand.b.state()?["deck"]["track"]["title"], "Short");
    stand.finish()
}

/// Numbers, and no test of speed: these machines are shared.
#[test]
fn how_long_it_takes_at_the_speed_of_a_cable() -> Result<()> {
    // 100 and 1000 megabits a second, without what the network itself needs.
    for (name, speed) in [("speed-100", 11_700_000), ("speed-1000", 117_000_000), ("speed-free", 0)] {
        let mut stand = Stand::new(name, &[SHORT, LONG, OWN])?;
        let _cable = stand.cable(speed)?;
        stand.list()?;
        stand.b.say("load Long")?;
        let state = stand.b("all of it came", |state| noted(state, "read 1: Same") && noted(state, "end 1: whole"))?;
        let (open, read) = (between(&state, "chosen 1", "open 1"), between(&state, "chosen 1", "read 1"));
        println!(
            "{name}: a song of {} MB can play after {open:?} ms, and is here after {read:?} ms",
            LONG.frames() * 8 / 1_000_000
        );
        stand.keep("can_play_after_ms", json!(open));
        stand.keep("all_here_after_ms", json!(read));
        stand.finish()?;
    }
    Ok(())
}

/// A stick with 50,000 songs: how long until the list is on the other player, and how much room it takes.
#[test]
fn how_long_a_large_list_takes() -> Result<()> {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("pair").join("large");
    fresh(&folder)?;
    let stick = folder.join("STICK");
    fs::create_dir_all(&stick)?;
    let library = decks_store::made_up::library(5, 50_000);
    decks_store::publish(&decks_store::Ready::test_folder(&stick)?, &library)?;
    let before = tree(&stick)?;
    close_for_writing(&stick)?;
    for (name, speed) in [("100 megabits", 11_700_000), ("1000 megabits", 117_000_000)] {
        let (mut a, copies) = (lender(&stick)?, folder.join(name));
        let args: [&OsStr; 4] = ["--number".as_ref(), "2".as_ref(), "--copies".as_ref(), copies.as_os_str()];
        let mut b = Child::start(PROGRAM.as_ref(), &args)?;
        until(&mut a, ms(60_000), "A has its list", |state| state["source"]["is"] == "ready")?;
        let begun = Instant::now();
        let cable = Cable::between(&mut a, &mut b, speed)?;
        let state = until(&mut b, ms(60_000), "B has the list", |state| state["source"]["is"] == "ready")?;
        assert_eq!(state["source"]["songs"], 50_000);
        println!("{name}: 50,000 songs after {} ms, {} bytes", begun.elapsed().as_millis(), cable.passed());
    }
    assert_eq!(tree(&stick)?.iter().map(plain).collect::<Vec<_>>(), before.iter().map(plain).collect::<Vec<_>>());
    fresh(&folder)?;
    Ok(())
}

/// `deck-pair try`, as the README says.
#[test]
fn the_command_to_try_it() -> Result<()> {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("pair").join("try");
    fresh(&folder)?;
    fs::remove_dir(&folder)?;
    story(PROGRAM.as_ref(), &folder)?;
    Ok(fresh(&folder)?)
}
