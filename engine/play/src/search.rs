//! Looks for the beats of a track that nobody has prepared, while the track already plays (`--beats find`). It is the
//! engine's own finder, without the AI model, on a thread of its own: neither the sound nor the buttons wait for it.
//!
//! The deck only gets an answer that the finder is sure of, and only for the track that the finder listened to. Rule 23a
//! of `engine/SPEC.md` says what new beats change on a deck that plays: nothing, until the next press.

use crate::grid::{Grid, Source};
use crate::os;
use crate::stick::Checked;
use crate::times::rounded;
use beat_finder::Found;
use deck_core::{Beats, Track};
use deck_live::Nanos;
use serde_json::{Value, json};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant};

/// From here on, the finder is sure. The Mac and the window have the same number.
const SURE: f64 = 0.8;
/// How often the search looks whether the whole track is decoded.
const LOOK: Duration = Duration::from_millis(10);

/// What the finder said about one track.
#[derive(Debug, Clone)]
pub struct Answer {
    kind: Kind,
    /// Also when it isn't sure.
    found: Option<Found>,
    /// How long the finder took, in milliseconds, after the whole track was decoded.
    took_ms: Option<f64>,
}

#[derive(Debug, Clone)]
enum Kind {
    Sure(Grid, Arc<Beats>),
    /// There may be a steady tempo. A wrong grid is worse than none, so the deck never gets this one.
    Unsure,
    Nothing,
    /// The thread of the search stopped with an error.
    Failed,
}

impl Answer {
    fn failed() -> Answer {
        Answer { kind: Kind::Failed, found: None, took_ms: None }
    }

    fn of(found: Option<Found>, track: &Track, took_ms: f64) -> Answer {
        let kind = match found {
            None => Kind::Nothing,
            Some(found) if found.sure >= SURE => {
                // The same numbers as the Mac puts on a stick. Without the AI model, nobody knows where the bars begin.
                let (bpm, first) = (found.bpm, found.first.max(0.0));
                let beats = Beats::steady(bpm, first, track.rate(), track.decoded());
                let grid = Grid { bpm, first, bar: false, from: Source::Player, doubts: vec!["bar"] };
                if beats.places().is_empty() { Kind::Nothing } else { Kind::Sure(grid, Arc::new(beats)) }
            }
            // Also when `sure` isn't a number.
            Some(_) => Kind::Unsure,
        };
        Answer { kind, found, took_ms: Some(took_ms) }
    }

    /// The beats for the deck, if the finder is sure.
    pub fn beats(&self) -> Option<(&Grid, &Arc<Beats>)> {
        match &self.kind {
            Kind::Sure(grid, beats) => Some((grid, beats)),
            _ => None,
        }
    }

    /// For the owner, without the last full stop.
    pub fn text(&self) -> String {
        match (&self.kind, self.found) {
            (Kind::Sure(grid, _), _) => grid.text(),
            (Kind::Unsure, Some(found)) => {
                format!("none. The player isn't sure where they are (perhaps {:.2} BPM)", found.bpm)
            }
            (Kind::Failed, _) => "none. The search for them stopped because of an error".into(),
            _ => "none. The player found no steady beat in this track".into(),
        }
    }
}

/// The search for the beats of one track. Dropping it is how another track cancels it: its answer is lost, and it lets go
/// of the old track, so that the decoder can stop too. Only when the finder is at work already, it first comes to its end.
#[derive(Debug)]
struct Search {
    track: Arc<Track>,
    stop: Arc<AtomicBool>,
    /// Whoever presses the buttons looks here, and never waits for the thread itself.
    answer: Receiver<Answer>,
}

impl Search {
    /// The track can still be decoding. The finder needs all of it, because the tempo must be right to its end.
    fn start(track: &Arc<Track>, find: impl FnOnce(&Track) -> Option<Found> + Send + 'static) -> Option<Search> {
        let stop = Arc::new(AtomicBool::new(false));
        let (heard, stopped) = (Arc::clone(track), Arc::clone(&stop));
        let (give, answer) = channel();
        let work = move || {
            os::give_way();
            while !stopped.load(Ordering::Relaxed) {
                if heard.len().is_none() {
                    std::thread::sleep(LOOK);
                    continue;
                }
                let begun = Instant::now();
                let found = find(&heard);
                // Nobody listens any more when the search was cancelled in the meantime.
                let _ = give.send(Answer::of(found, &heard, begun.elapsed().as_secs_f64() * 1000.0));
                return;
            }
        };
        std::thread::Builder::new().name("deck-find-beats".into()).spawn(work).ok()?;
        Some(Search { track: Arc::clone(track), stop, answer })
    }

    /// The answer, if it is there. Never the one for another track than the one that is on the deck.
    fn answer_for(&self, on_deck: &Track, wait: bool) -> Option<Answer> {
        if !self.track.same(on_deck) {
            return None;
        }
        if wait {
            return Some(self.answer.recv().unwrap_or_else(|_| Answer::failed()));
        }
        match self.answer.try_recv() {
            Ok(answer) => Some(answer),
            Err(TryRecvError::Empty) => None,
            // The thread is gone without a word.
            Err(TryRecvError::Disconnected) => Some(Answer::failed()),
        }
    }
}

impl Drop for Search {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

#[derive(Debug)]
enum Stage {
    /// It isn't known yet whether somebody knows more.
    Waiting,
    /// Somebody has said already where the beats are.
    Known,
    /// Nobody has, and there is a reason not to look for them: what the owner or the Mac said counts more.
    LeftOut,
    Searching(Search),
    Over(Answer),
}

/// What `--beats find` does in one run.
#[derive(Debug)]
pub struct Finding {
    stage: Stage,
    /// The deck gets no answer before this time since the start.
    not_before: Nanos,
    /// When the deck got the beats, since the start.
    came: Option<Nanos>,
}

impl Finding {
    /// It begins with [`Finding::begin`].
    pub fn later(not_before: Nanos) -> Finding {
        Finding { stage: Stage::Waiting, not_before, came: None }
    }

    /// Starts to look, if nobody knows more. `known` when the track has beats, also those that the deck can't use.
    pub fn begin(&mut self, track: &Arc<Track>, known: bool, checked: Option<&Checked>) {
        self.stage = if known {
            Stage::Known
        } else if checked.is_some_and(|checked| !checked.is_unprepared()) {
            Stage::LeftOut
        } else {
            match Search::start(track, beat_finder::find) {
                Some(search) => Stage::Searching(search),
                None => Stage::Over(Answer::failed()),
            }
        };
    }

    /// Whether beats can still come.
    pub fn is_searching(&self) -> bool {
        matches!(self.stage, Stage::Waiting | Stage::Searching(_))
    }

    /// The answer, once, as soon as it is there. `since` is the time since the start. Whoever gets it gives its beats to
    /// the deck at that moment.
    pub fn turn(&mut self, on_deck: &Track, since: Nanos) -> Option<&Answer> {
        if since < self.not_before {
            return None;
        }
        self.take(on_deck, since, false)
    }

    /// Waits for the answer. For a pretend clock, on which looking takes no time: the deck gets the beats exactly at the
    /// time that the options say. `last` is the last moment at which a press still reaches the deck.
    pub fn wait(&mut self, on_deck: &Track, last: Nanos) -> Option<(Nanos, Arc<Beats>)> {
        let at = self.not_before;
        let beats = self.take(on_deck, at, true)?.beats().map(|(_, beats)| Arc::clone(beats));
        if at > last {
            self.came = None;
        }
        self.came.zip(beats)
    }

    fn take(&mut self, on_deck: &Track, since: Nanos, wait: bool) -> Option<&Answer> {
        let Stage::Searching(search) = &self.stage else { return None };
        let answer = search.answer_for(on_deck, wait)?;
        self.came = answer.beats().map(|_| since);
        self.stage = Stage::Over(answer);
        self.answer()
    }

    fn answer(&self) -> Option<&Answer> {
        match &self.stage {
            Stage::Over(answer) => Some(answer),
            _ => None,
        }
    }

    /// The beats that the deck got from here.
    pub fn grid(&self) -> Option<&Grid> {
        self.came.and(self.answer()?.beats()).map(|(grid, _)| grid)
    }

    /// When the deck really got them, since the start. That can be later than the answer, and never, when another song was
    /// on the deck.
    pub fn came_at(&mut self, when: Option<Nanos>) {
        if self.answer().is_some_and(|answer| answer.beats().is_some()) {
            self.came = when;
        }
    }

    /// Before it plays. Without the last full stop.
    pub fn plan(&self) -> &'static str {
        match self.stage {
            Stage::Waiting => "it begins when the whole file was compared with the library, if nobody knows the beats",
            Stage::Known => "nothing to look for, because somebody has already said where the beats are",
            Stage::LeftOut => "left out, because somebody may have said something about these beats already",
            Stage::Searching(_) => "the player looks for the beats itself, while the track plays",
            Stage::Over(_) => "it couldn't start",
        }
    }

    /// After it has played, if there is something to say.
    pub fn note(&self) -> Option<String> {
        let answer = match &self.stage {
            Stage::Known | Stage::LeftOut => return None,
            Stage::Waiting | Stage::Searching(_) => {
                return Some("The run was over before the player had found the beats, or another song took the place of this one.".into());
            }
            Stage::Over(answer) => answer,
        };
        Some(match (answer.beats(), self.came) {
            (Some((grid, _)), Some(came)) => format!(
                "The beats came {} s after the start: {}. Before that, loops of beats and beat jumps did nothing.",
                rounded(came as f64 / 1e9),
                grid.text()
            ),
            (Some(_), None) => "The run was over before the beats came, or another song was on the deck then.".into(),
            _ => format!("Beats: {}.", answer.text()),
        })
    }

    pub fn json(&self) -> Value {
        let name = match &self.stage {
            Stage::Known => "known",
            Stage::LeftOut => "left_out",
            Stage::Waiting | Stage::Searching(_) => "not_finished",
            Stage::Over(answer) => match answer.kind {
                Kind::Sure(..) => "sure",
                Kind::Unsure => "unsure",
                Kind::Nothing => "nothing",
                Kind::Failed => "failed",
            },
        };
        let seconds = |time: Nanos| rounded(time as f64 / 1e9);
        let found = self.answer().and_then(|answer| answer.found);
        json!({
            "answer": name,
            "not_before": seconds(self.not_before),
            "took_ms": self.answer().and_then(|answer| answer.took_ms).map(rounded),
            "came_at": self.came.map(seconds),
            "found": found.map(|found| json!({"bpm": found.bpm, "first": found.first, "sure": rounded(found.sure)})),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sound::{deck, frames_to_nanos};
    use beat_finder::Bar;
    use deck_bench::tracks::kicks;
    use deck_core::{Engine, Loaded, Press, SILENCE, State, Status};
    use deck_live::{Player, Remote};
    use std::sync::mpsc;

    const RATE: u32 = 48_000;
    const BLOCK: usize = 256;

    /// 40 seconds with a kick on each beat.
    fn track(bpm: f64, first: f64) -> Arc<Track> {
        let beat = f64::from(RATE) * 60.0 / bpm;
        let at: Vec<f64> = (0..200).map(|number| first * f64::from(RATE) + f64::from(number) * beat).collect();
        Track::from_frames(RATE, &kicks(RATE, 40 * RATE as usize, &at))
    }

    fn found(sure: f64) -> Option<Found> {
        Some(Found { bpm: 125.0, first: 0.3, sure, bar: Bar::Unknown })
    }

    fn finding(search: Option<Search>) -> Finding {
        Finding { stage: Stage::Searching(search.unwrap()), not_before: 0, came: None }
    }

    /// Waits until this is so. Nothing here takes that long.
    #[track_caller]
    fn soon(mut done: impl FnMut() -> bool) {
        let begun = Instant::now();
        while !done() {
            assert!(begun.elapsed() < Duration::from_secs(60), "it never happens");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn is_finished(finding: &Finding) -> bool {
        // The thread has let go of its half.
        matches!(&finding.stage, Stage::Searching(search) if Arc::strong_count(&search.stop) == 1)
    }

    /// The real deck, on a pretend clock.
    struct Rig {
        remote: Remote,
        player: Player<Engine>,
        now: Nanos,
        on_deck: Option<Arc<Track>>,
    }

    impl Rig {
        fn new() -> Rig {
            let (remote, player, _) = deck(RATE);
            let mut rig = Rig { remote, player, now: 1_000_000_000, on_deck: None };
            rig.play_on(0.1);
            rig.press(Press::Quantize(true));
            rig
        }

        fn press(&mut self, press: Press) {
            self.remote.press(press, self.now);
        }

        fn play_on(&mut self, seconds: f64) {
            for _ in 0..(seconds * f64::from(RATE) / BLOCK as f64).ceil() as usize {
                let now = self.now;
                let next = now + frames_to_nanos(BLOCK as u64, RATE);
                self.player.fill(&mut [SILENCE; BLOCK], Some(next), || now);
                self.now = next;
            }
        }

        fn load(&mut self, track: &Arc<Track>) {
            self.press(Press::Load(Loaded { track: Arc::clone(track), beats: Arc::default() }));
            self.on_deck = Some(Arc::clone(track));
            self.play_on(0.2);
            self.press(Press::Play);
            self.play_on(3.0);
        }

        /// As the loop of a run in real time does it. Says whether the deck got beats.
        fn turn(&mut self, finding: &mut Finding) -> bool {
            let answer = finding.turn(self.on_deck.as_ref().unwrap(), self.now);
            let beats = answer.and_then(Answer::beats).map(|(_, beats)| Arc::clone(beats));
            let any = beats.is_some();
            beats.into_iter().for_each(|beats| self.press(Press::Beats(beats)));
            any
        }

        fn status(&mut self) -> Status {
            self.play_on(0.1);
            self.remote.report(self.now).status
        }
    }

    #[test]
    fn an_answer_for_the_old_track_never_reaches_the_next_one() {
        let (old, new) = (track(125.0, 0.3), track(100.0, 0.1));
        let mut rig = Rig::new();
        rig.load(&old);
        // The finder of the old track is slow: it ends after the next one is on the deck.
        let (go, wait) = mpsc::channel::<()>();
        let mut late = finding(Search::start(&old, move |track| {
            let _ = wait.recv();
            beat_finder::find(track)
        }));
        assert!(!rig.turn(&mut late), "there is no answer yet");
        rig.press(Press::CueDown);
        rig.press(Press::CueUp);
        rig.load(&new);
        go.send(()).unwrap();
        soon(|| is_finished(&late));
        for _ in 0..3 {
            assert!(!rig.turn(&mut late), "the new track got the beats of the old one");
        }
        rig.press(Press::LoopBeats(4.0));
        let status = rig.status();
        assert_eq!((status.state, status.looping), (State::Playing, None), "nobody knows the beats of the new track");

        // It was a good answer, but not for this track.
        assert!(late.turn(&old, 0).unwrap().beats().is_some());
        // The new track gets its own, and a loop begins on them.
        let mut own = finding(Search::start(&new, beat_finder::find));
        soon(|| rig.turn(&mut own));
        rig.press(Press::LoopBeats(4.0));
        let start = rig.status().looping.expect("a loop").start as f64 / f64::from(RATE);
        let beat = (start - 0.1) / 0.6;
        assert!((beat - beat.round()).abs() * 0.6 < 0.005, "the loop begins at {start} s");
    }

    #[test]
    fn a_cancelled_search_lets_go_of_a_track_that_is_still_decoded() {
        let (mut writer, track) = Track::new(RATE, None);
        writer.push(&[[0.1; 2]; 1_000]).unwrap();
        let mut search = finding(Search::start(&track, |_| panic!("it isn't decoded")));
        std::thread::sleep(3 * LOOK);
        assert!(search.turn(&track, 0).is_none(), "it can't know anything yet");
        drop(track);
        assert!(writer.wanted(), "the search still needs it");
        drop(search);
        // Then the decoder stops too.
        soon(|| !writer.wanted());
    }

    #[test]
    fn a_cancelled_finder_at_work_ends_without_an_answer_and_frees_its_track() {
        let track = track(125.0, 0.3);
        let gone = Arc::downgrade(&track);
        let ((go, wait), (tell, begun)) = (mpsc::channel::<()>(), mpsc::channel());
        let search = finding(Search::start(&track, move |_| {
            tell.send(()).unwrap();
            let _ = wait.recv();
            found(1.0)
        }));
        begun.recv().unwrap();
        drop((search, track));
        assert!(gone.upgrade().is_some(), "the finder still reads it");
        go.send(()).unwrap();
        soon(|| gone.upgrade().is_none());
    }

    #[test]
    fn only_a_sure_answer_reaches_the_deck() {
        let track = track(125.0, 0.3);
        let answer = |found: Option<Found>| {
            let mut finding = finding(Search::start(&track, move |_| found));
            let beats = finding.wait(&track, 0);
            assert_eq!(finding.grid().is_some(), beats.is_some());
            (beats.is_some(), finding.json()["answer"].clone(), finding.note().unwrap())
        };
        for sure in [0.8, 1.0] {
            assert_eq!(answer(found(sure)).1, "sure");
        }
        for sure in [0.0, 0.799, f64::NAN] {
            let (came, name, note) = answer(found(sure));
            assert!(!came && name == "unsure" && note.contains("isn't sure"), "{sure}: {note}");
        }
        assert_eq!((answer(None).0, answer(None).1), (false, json!("nothing")));
        // The deck can't use these.
        assert_eq!(answer(Some(Found { bpm: f64::NAN, ..found(1.0).unwrap() })).1, "nothing");
    }

    #[test]
    fn a_finder_that_stops_with_an_error_is_told() {
        let track = track(125.0, 0.3);
        let mut finding = finding(Search::start(&track, |_| panic!("this message is part of the test")));
        assert!(finding.wait(&track, 1).is_none());
        assert_eq!(finding.json()["answer"], "failed");
        assert!(finding.note().unwrap().contains("because of an error"));
    }

    #[test]
    fn an_answer_waits_for_its_time() {
        let track = track(125.0, 0.3);
        let mut finding = finding(Search::start(&track, |_| found(1.0)));
        finding.not_before = 5;
        soon(|| is_finished(&finding));
        assert!(finding.turn(&track, 4).is_none() && finding.is_searching());
        assert!(finding.turn(&track, 7).is_some() && finding.turn(&track, 8).is_none());
        assert_eq!((finding.came, finding.grid().map(|grid| grid.bpm)), (Some(7), Some(125.0)));
    }
}
