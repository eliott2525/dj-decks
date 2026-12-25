//! What a person types, and when: a sound begins only after Enter alone, `stop` ends everything at any moment, and nobody can
//! say yes to something that they didn't do. Each of these was wrong once.

use mixer_card::card::{Card, Facts, Fault, Volumes};
use mixer_card::checks::{Bench, Id, Plan, Report, Verdict};
use mixer_card::desk::Calculated;
use mixer_card::guard::Quiet;
use mixer_card::log::Log;
use mixer_card::mistakes::{ALL, Mistake};
use mixer_card::person::{Answer, Does, Person};
use mixer_card::pretend::{PretendCard, PretendPerson, State, Table};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

/// Every check that plays something.
const PLAYS: [Id; 5] = [Id::Room, Id::Mix, Id::Phones, Id::Leak, Id::Mixer];

/// 50 ms, in frames.
const SOON: u64 = 2_400;

const BLOCK: usize = 128;
const BLOCKS: usize = 3;

/// The pretended card, and a keyboard at which somebody types `stop` at a frame. As `Terminal`, it asks nobody.
struct Keyboard {
    card: PretendCard,
    table: Table,
    at: Arc<AtomicU64>,
    stop: Arc<AtomicBool>,
}

impl Card for Keyboard {
    fn facts(&self) -> &Facts {
        self.card.facts()
    }
    fn read(&mut self, input: &mut [f32]) -> Result<usize, Fault> {
        if self.table.lock().unwrap().frame >= self.at.load(Ordering::Relaxed) {
            self.stop.store(true, Ordering::Release);
        }
        self.card.read(input)
    }
    fn write(&mut self, out: Quiet<'_>) -> Result<(), Fault> {
        self.card.write(out)
    }
    fn again(&mut self) -> Result<(), String> {
        self.card.again()
    }
    fn gaps(&self) -> u64 {
        self.card.gaps()
    }
    fn now(&self) -> u64 {
        self.card.now()
    }
    fn volumes(&self) -> Volumes {
        self.card.volumes()
    }
}

/// How somebody behaves at the questions that start a sound.
#[derive(Clone, Copy, Default)]
struct Habit {
    /// After this many such questions, `stop` is typed so many frames later.
    stops: Option<(usize, u64)>,
    /// Says `no` this many times before each Enter.
    says_no: usize,
}

struct Hands {
    inner: PretendPerson,
    table: Table,
    habit: Habit,
    at: Arc<AtomicU64>,
    does: Option<Does>,
    starts: usize,
    noes: usize,
}

impl Person for Hands {
    fn say(&mut self, _: &str) {}

    fn ask(&mut self, text: &str, does: &Does) {
        let s = self.table.lock().unwrap();
        let sounds = s.loudest > 0.0 && s.silent_for == 0;
        drop(s);
        // Only these questions belong to a sound that somebody started with Enter.
        assert_eq!(sounds, matches!(does, Does::TurnMix { .. }), "at the question: {text}");
        self.does = Some(*does);
        self.inner.ask(text, does);
    }

    fn answer(&mut self) -> Option<Answer> {
        let answer = self.inner.answer()?;
        if self.does == Some(Does::Start) {
            if self.noes < self.habit.says_no {
                self.noes += 1;
                return Some(Answer::Line("no".into()));
            }
            self.noes = 0;
            self.starts += 1;
            if let Some((n, later)) = self.habit.stops
                && n == self.starts
            {
                self.at.store(self.table.lock().unwrap().frame + later, Ordering::Relaxed);
            }
        }
        Some(answer)
    }
}

struct Run {
    report: Report,
    state: State,
    /// Questions that started a sound, and the frame at which `stop` was typed.
    starts: usize,
    stopped: u64,
}

fn run(plan: Plan, habit: Habit, mistake: Option<Mistake>, stop_at: u64, turns: bool) -> Run {
    let (card, table) = PretendCard::new(BLOCK, BLOCKS);
    let (at, stop) = (Arc::new(AtomicU64::new(stop_at)), Arc::new(AtomicBool::new(false)));
    let card = Keyboard { card, table: table.clone(), at: at.clone(), stop: stop.clone() };
    let mut inner = PretendPerson::new(table.clone(), mistake);
    (inner.looks, inner.turns) = (false, turns);
    let mut who = Hands { inner, table: table.clone(), habit, at: at.clone(), does: None, starts: 0, noes: 0 };
    let mut log = Log::new(Box::new(std::io::sink()));
    let mut desk = Calculated::new(Box::new(card), stop);
    let report = Bench::new(&mut desk, &mut who, &mut log, None).run(&plan);
    drop(desk);
    let state = table.lock().unwrap().clone();
    Run { report, state, starts: who.starts, stopped: at.load(Ordering::Relaxed) }
}

fn quick(id: Id) -> Plan {
    Plan { checks: vec![id], alone: 5.0, pulls: 1 }
}

fn said_no(it: &Run) -> String {
    match &it.report.results[..] {
        [(_, Verdict::No { what, look })] => format!("{what}. {look}"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn stop_silences_every_sound_within_50_ms_whenever_it_is_typed() {
    let (mut longest, mut runs) = (0, 0);
    for id in PLAYS {
        let all = run(quick(id), Habit::default(), None, u64::MAX, true);
        assert!(all.report.all_yes() && all.starts > 0, "{:?}", all.report.results);
        for n in 1..=all.starts {
            // While it rises, while it is steady, and seconds later. All three for the first sound, and one for each other.
            let when = [300, 9_000, 50_000];
            for later in if n == 1 { &when[..] } else { &when[n % 3..][..1] } {
                let later = *later;
                let it = run(quick(id), Habit { stops: Some((n, later)), says_no: 0 }, None, u64::MAX, true);
                let what = format!("check {}, sound {n}, {later} frames after Enter", id.name());
                assert!(matches!(it.report.results[..], [(_, Verdict::NotDone(_))]), "{what}: {:?}", it.report.results);
                assert_eq!(it.starts, n, "{what}: another sound began");
                // What was handed over last still waits behind the other blocks of the card.
                let ends = it.state.frame - it.state.silent_for + (BLOCKS as u64 - 1) * BLOCK as u64;
                let late = ends.saturating_sub(it.stopped);
                assert!(late <= SOON, "{what}: it sounds for {late} more frames");
                (longest, runs) = (longest.max(late), runs + 1);
            }
        }
    }
    println!("{runs} stops, and the last sound {:.1} ms after one", longest as f64 / 48.0);
    assert!(longest > 1_440, "nothing was playing at any stop: {longest}");
}

#[test]
fn stop_ends_the_long_run_too() {
    let half_a_minute = 30 * 48_000;
    let it = run(Plan::long(vec![Id::Card], 2.0), Habit::default(), None, half_a_minute, true);
    assert!(matches!(it.report.results[..], [(_, Verdict::NotDone(_))]), "{:?}", it.report.results);
    assert!((half_a_minute..half_a_minute + 4_800).contains(&it.state.frame), "{}", it.state.frame);
}

#[test]
fn a_word_never_starts_a_sound_and_enter_alone_does() {
    for id in PLAYS {
        // In `Hands::ask`, every question looks whether something sounds.
        let it = run(quick(id), Habit { stops: None, says_no: 2 }, None, u64::MAX, true);
        assert!(it.report.all_yes() && it.starts > 0, "{:?}", it.report.results);
        let it = run(quick(id), Habit { stops: None, says_no: usize::MAX }, None, 60 * 48_000, true);
        assert_eq!((it.starts, it.state.loudest), (0, 0.0), "check {}", id.name());
    }
}

#[test]
fn check_6_says_no_when_nobody_turned_mix() {
    let dirty = ALL.iter().find(|m| m.name == "MIX also reaches the sockets of the room").copied();
    for mistake in [None, dirty] {
        let why = said_no(&run(quick(Id::Leak), Habit::default(), mistake, u64::MAX, false));
        assert!(why.contains("MIX doesn't stand at IN, so nobody turned it"), "{why}");
        let turned = run(quick(Id::Leak), Habit::default(), mistake, u64::MAX, true);
        assert_eq!(turned.report.all_yes(), mistake.is_none(), "{:?}", turned.report.results);
    }
}

#[test]
fn a_cable_in_main_out_is_named_before_the_card_is_blamed() {
    let main = ALL.iter().find(|m| m.name.starts_with("Cable 1 in MAIN OUT")).copied();
    let why = said_no(&run(quick(Id::Leak), Habit::default(), main, u64::MAX, true));
    assert!(why.contains("Cable 1 is in MAIN OUT"), "{why}");
}

#[test]
fn a_card_that_another_program_took_is_told_from_one_that_is_out() {
    let taken = ALL.iter().find(|m| m.name.starts_with("Another program takes")).copied();
    let why = said_no(&run(quick(Id::CardGone), Habit::default(), taken, u64::MAX, true));
    assert!(why.contains("didn't come back within a minute") && why.contains("Another program may be using"), "{why}");
}

#[test]
fn volume_controls_that_linux_puts_back_within_2_seconds_have_not_moved() {
    let slow = Mistake {
        name: "Linux needs a moment",
        does: |s| s.volumes_later = vec![(0.0, vec!["Master 40%".into()]), (2.0, vec![])],
        found: &[],
        seen: None,
    };
    let it = run(quick(Id::CardGone), Habit::default(), Some(slow), u64::MAX, true);
    assert!(it.report.all_yes(), "{:?}", it.report.results);
}
