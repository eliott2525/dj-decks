//! The window's side of the two decks and the mixer. One thread owns it, so presses stay in their order.
use super::output::{Card, Device, Opened, Outputs, Place, Seen};
use super::rig::{RATES, Shared, Stage, rig};
use super::watch::Lates;
use crate::library::Song;
use deck_core::{Beats, Loaded, MAX_FRAMES, Press, State, TEMPO_MAX, Track};
use deck_decode::Decoding;
use deck_live::{Nanos, Remote, Report};
use decks_types::Grid;
use mixer_core::{Channel, Control, Listen};
use serde_json::{Value, json};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

/// The card is looked at this often. After the last sound it stays open for as long.
const LOOK: Nanos = 500_000_000;

/// The same, while the headphones mix goes out. When macOS doesn't tell that something else plays it now, everybody hears
/// it until the next look. The thread comes by after 100 ms at the latest, so that is 150 ms.
const SOON_AGAIN: Nanos = 50_000_000;

/// Longer than the fall of the sound before a card stops, without the blocks around it.
const FALL: u64 = 15_000_000;

/// No card gets longer than this to let the sound fall.
const FALL_MOST: u64 = 250_000_000;

/// A Play for a song that still opens counts for so long. Later, nobody expects any more that it starts by itself.
const EAGER: Nanos = 1_000_000_000;

/// The longest jump of the engine, and the shortest one, in beats.
const FAR: f64 = deck_core::BEATS_MAX;
const NEAR: f64 = deck_core::BEATS_MIN;

pub const NAMES: [&str; 2] = ["A", "B"];

/// The number of a wish that a newer one has replaced. No other wish has it.
pub const REPLACED: u64 = 0;

/// The number of the player for a song of the list, after the two decks.
pub const LIST: usize = 2;

/// The songs that need a correction from the Prepare view: for each deck the one that it has, and the one that it waits
/// for.
#[derive(Default)]
pub struct Songs {
    pub on: [Option<String>; 2],
    pub coming: [Option<String>; 2],
}

/// The presses on their way to one deck, with a number for each.
struct Presses {
    remote: Remote,
    /// How many went there. [`Shared::done`] says how many of them have taken effect.
    sent: u64,
    /// The number of the last one that can start the deck. Until it has taken effect, the deck may still do so.
    start: u64,
}

/// A song of the list in the headphones.
struct Listed {
    id: String,
    /// The rate of its file.
    rate: f64,
    /// Where it begins, in seconds.
    start: f64,
}

impl Presses {
    fn press(&mut self, press: Press, when: Nanos) {
        self.sent += 1;
        self.remote.press(press, when);
    }

    fn report(&mut self, now: Nanos) -> Report {
        self.remote.report(now)
    }

    /// Whether it plays, or was asked to and may still start. `done` was read before.
    fn busy(&mut self, done: u64, now: Nanos) -> bool {
        done < self.start || sounds(&self.remote.report(now))
    }
}

struct Deck {
    remote: Presses,
    on: Option<(Song, Decoding)>,
    /// How many tracks were put on this deck, as the engine counts them.
    loads: u64,
    /// The newest wish to load. An older one that is ready later is forgotten.
    wish: u64,
    /// Its song, while the file opens, with the beats as they were saved last.
    opening: Option<(String, Option<Grid>)>,
    /// The loads that the library still looks up, in the order of the hand. It finds them in the same order. Each one ends
    /// when somebody has answered it.
    coming: Vec<Weak<()>>,
    /// When Play was pressed for the song that opens.
    eager: Option<Nanos>,
    /// The wish that brought the song, and whether its file has changed while it was read.
    from: u64,
    changed: bool,
    /// Where a new track or the last click on the overview goes, in frames, and the number of its last press.
    sought: (u64, f64),
    cue: bool,
    bend: bool,
}

impl Deck {
    /// Whether another song is on its way to this deck.
    fn next(&mut self) -> bool {
        self.coming.retain(|load| load.strong_count() > 0);
        self.opening.is_some() || !self.coming.is_empty()
    }
}

pub struct Desk {
    decks: [Deck; 2],
    /// The way to the player for a song of the list, what it plays, and how many tracks it has got.
    list: Presses,
    listed: Option<Listed>,
    lists: u64,
    /// The listen that the library looks up.
    asked: Weak<()>,
    /// The newest wish to listen. An older one that is ready later is forgotten.
    listens: Arc<AtomicU64>,
    stage: Arc<Stage>,
    shared: Arc<Shared>,
    lates: Lates,
    outputs: Box<dyn Outputs>,
    card: Option<(Opened, Box<dyn Card>)>,
    /// The deck whose Echo was switched on last.
    echoed: usize,
    /// Goes up when an output opens, and after a sleep. What the owner says about an output counts for this number only.
    opened: u64,
    /// The device that the owner chose. `None` is the one that the system uses when an output opens.
    chosen: Option<String>,
    /// The output of the system at the last look.
    system: Option<String>,
    /// An output was lost, or didn't open. No other one opens before the owner has chosen it.
    waits: bool,
    /// The owner said that only headphones play this output. It ends with everything that may have changed that.
    alone: bool,
    /// The Mix view is open. Without it, the card stops as soon as the decks are silent.
    open: bool,
    /// Since when both decks are silent outside the Mix view.
    quiet: Option<Nanos>,
    looked: Nanos,
    trouble: Option<String>,
    /// Something that the owner must know, with a number so that it is shown once.
    note: (u64, String),
    /// Whether a deck can be heard on the way to the mixer. The preview of the Prepare view waits for it.
    sounding: Arc<AtomicBool>,
    songs: Arc<Mutex<Songs>>,
}

fn sounds(report: &Report) -> bool {
    matches!(report.status.state, State::Playing | State::Previewing) || report.status.hand
}

/// Splits a way of any length into jumps that the engine takes. Whole jumps of 64 beats come first: they don't add up to an
/// error. `None` for a way too short to go.
pub fn jumps(beats: f64) -> Option<Vec<f64>> {
    let far = beats.abs();
    if !far.is_finite() || far < NEAR {
        return None;
    }
    let mut all = vec![FAR; (far / FAR) as usize];
    let rest = far % FAR;
    if rest >= NEAR {
        all.push(rest);
    } else if rest > 0.0 {
        // Too short alone, so the last long one is cut in two.
        all.pop();
        all.extend([FAR / 2.0, FAR / 2.0 + rest]);
    }
    Some(all.into_iter().map(|n| n.copysign(beats)).collect())
}

/// The mixer takes no other tempo. Twice as fast or half as fast still repeats on the beat.
fn in_range(mut bpm: f64) -> f64 {
    let (least, _, most) = Control::Tempo.range();
    while bpm > f64::from(most) {
        bpm /= 2.0;
    }
    while bpm > 0.0 && bpm < f64::from(least) {
        bpm *= 2.0;
    }
    bpm
}

/// The length to count beats in: the real one, or more than the file says while it isn't known.
fn frames(song: &Song, sound: &Decoding) -> u64 {
    let track = &sound.track;
    let guess = || track.expected_len().unwrap_or(0).max((song.seconds * f64::from(track.rate())) as u64);
    track.len().unwrap_or_else(|| (guess() + 60 * u64::from(track.rate())).min(MAX_FRAMES))
}

fn beats(grid: Option<Grid>, song: &Song, sound: &Decoding) -> Arc<Beats> {
    let steady = |g: Grid| Beats::steady(g.bpm, g.first, sound.track.rate(), frames(song, sound));
    Arc::new(grid.map(steady).unwrap_or_default())
}

/// Two devices can have the same name. Then each one gets a number, which stays while both are there.
fn tell_apart(list: &mut [Device]) {
    let names: Vec<(String, String)> = list.iter().map(|device| (device.name.clone(), device.id.clone())).collect();
    for device in list {
        let twins = || names.iter().filter(|(name, _)| *name == device.name);
        if twins().count() > 1 {
            let before = twins().filter(|(_, id)| *id < device.id).count();
            device.name = format!("{} ({})", device.name, before + 1);
        }
    }
}

fn playing(at: usize) -> String {
    format!("Deck {} is playing. Pause it before loading another track.", NAMES[at])
}

fn number(args: &Value, name: &str) -> Result<f64, String> {
    args[name].as_f64().filter(|n| n.is_finite()).ok_or_else(|| "Give a number.".into())
}

fn control(name: &str, deck: Channel) -> Option<Control> {
    Some(match name {
        "gain" => Control::Gain(deck),
        "low" => Control::Low(deck),
        "mid" => Control::Mid(deck),
        "high" => Control::High(deck),
        "fader" => Control::Slider(deck),
        "cue" => Control::Cue(deck),
        "filter" => Control::Filter(deck),
        "echo" => Control::Echo(deck),
        "reverb" => Control::Reverb(deck),
        "echoAmount" => Control::EchoAmount,
        "echoBeats" => Control::EchoBeats,
        "reverbAmount" => Control::ReverbAmount,
        "reverbLength" => Control::ReverbLength,
        "blend" => Control::Blend,
        "phones" => Control::Phones,
        "main" => Control::Main,
        _ => return None,
    })
}

impl Desk {
    pub fn new(outputs: Box<dyn Outputs>) -> Self {
        let ([a, b, list], lates, rig) = rig(48_000);
        let shared = rig.shared();
        // Deck A can be heard as soon as it plays, and deck B waits behind its closed fader.
        shared.turn(Control::Slider(Channel::A), 1.0);
        shared.turn(Control::Main, 1.0);
        shared.turn(Control::Phones, 0.8);
        // In the middle, an effect is as loud as the track. At 0, its button would do nothing.
        shared.turn(Control::EchoAmount, 0.5);
        shared.turn(Control::ReverbAmount, 0.5);
        let now = outputs.now();
        let deck = |remote: Remote| {
            let mut remote = Presses { remote, sent: 0, start: 0 };
            remote.press(Press::Quantize(true), now);
            Deck {
                remote,
                on: None,
                loads: 0,
                wish: 0,
                opening: None,
                coming: Vec::new(),
                eager: None,
                from: 0,
                changed: false,
                sought: (0, 0.0),
                cue: false,
                bend: false,
            }
        };
        Self {
            decks: [deck(a), deck(b)],
            list: Presses { remote: list, sent: 0, start: 0 },
            listed: None,
            lists: 0,
            asked: Weak::new(),
            listens: Arc::default(),
            stage: Stage::new(rig),
            shared,
            lates,
            outputs,
            card: None,
            echoed: 0,
            opened: 0,
            chosen: None,
            system: None,
            waits: false,
            alone: false,
            open: false,
            quiet: None,
            looked: 0,
            trouble: None,
            note: (0, String::new()),
            sounding: Arc::default(),
            songs: Arc::default(),
        }
    }

    pub fn sounding(&self) -> Arc<AtomicBool> {
        self.sounding.clone()
    }

    pub fn songs(&self) -> Arc<Mutex<Songs>> {
        self.songs.clone()
    }

    fn tell(&mut self, text: String) {
        self.note = (self.note.0 + 1, text);
    }

    /// Back to the room alone, as every output begins.
    fn room(&mut self) {
        self.hush();
        self.shared.set_listen(Listen::Room);
        self.alone = false;
    }

    /// Stops the card without a click.
    fn stop(&mut self) -> bool {
        if self.card.is_some() {
            self.stage.hush();
            // The fall begins with the next block, and the last block of it must leave too.
            let fall = FALL + 2 * self.shared.times.length();
            self.outputs.rest(Duration::from_nanos(fall.min(FALL_MOST)));
        }
        self.card.take().is_some()
    }

    fn devices(&self) -> Vec<Device> {
        let mut list = self.outputs.devices();
        tell_apart(&mut list);
        list
    }

    /// Opens the output with this id, or the one of the system. It begins with the room alone. When it turns out to be
    /// something else than what was asked for, not one number of the sound reaches it.
    fn open(&mut self, id: Option<&str>, channels: Option<usize>) -> Result<(), String> {
        // Two cards never run at the same time.
        self.stop();
        // Before anything opens: the first blocks come before we know which device it is.
        self.room();
        let opened = self.outputs.open(id, &self.stage);
        self.looked = self.outputs.now();
        let (mut opened, card) = opened?;
        let device = &mut opened.device;
        if id.is_some_and(|id| id != device.id) || channels.is_some_and(|n| n != device.channels) {
            return Err(format!("{} isn't what it was before.", device.name));
        }
        if let Some(same) = self.devices().into_iter().find(|other| other.id == device.id) {
            device.name = same.name;
        }
        self.system = self.outputs.system().map(|device| device.id);
        self.card = Some((opened, card));
        self.opened += 1;
        (self.waits, self.trouble) = (false, None);
        self.shared.sound();
        Ok(())
    }

    /// Opens the same device again and nothing else, with what was `heard` on it. Only the headphones mix on a shared output
    /// doesn't come back: it needs the hand of the owner, every time. Says whether it was taken away.
    fn again(&mut self, device: &Device, heard: Listen) -> Result<bool, String> {
        self.open(Some(&device.id), Some(device.channels))?;
        if !heard.shares() {
            self.shared.set_listen(heard);
        }
        Ok(heard.shares())
    }

    /// The output is gone, or its sound may come out somewhere else. The decks pause, and nothing opens before the owner has
    /// chosen an output. The sound ends here and doesn't fall: every moment more could be heard by the wrong people.
    fn lose(&mut self, name: &str, why: Option<String>) {
        self.card = None;
        self.room();
        self.silence();
        let why = why.unwrap_or_else(|| format!("{name} was disconnected or changed."));
        self.tell(format!("{why} Both decks are paused. Choose where the sound goes."));
        (self.waits, self.trouble) = (true, Some(why));
    }

    /// What a look at the card has found.
    fn check(&mut self) {
        let Some((opened, card)) = &mut self.card else { return };
        let device = opened.device.clone();
        match card.look() {
            Seen::Fine => self.follow(&device),
            Seen::Lost => self.lose(&device.name, None),
            Seen::Again => match self.again(&device, self.shared.listen()) {
                Ok(true) => {
                    self.tell(format!("{} was opened again. You hear the room again, without Cue.", device.name));
                }
                Ok(false) => {}
                Err(why) => self.lose(&device.name, Some(why)),
            },
        }
    }

    /// The system can take another output at any time, for example when headphones connect. The sound of a mix stays where it
    /// is, and the owner hears of the other one.
    fn follow(&mut self, plays: &Device) {
        let system = self.outputs.system();
        let id = system.as_ref().map(|device| device.id.clone());
        if id == self.system {
            return;
        }
        self.system = id;
        if let Some(system) = system.filter(|system| self.chosen.is_none() && system.id != plays.id) {
            self.chosen = Some(plays.id.clone());
            self.tell(format!("Your Mac plays through {} now. Decks stays on {}.", system.name, plays.name));
        }
    }

    /// Without an output, the decks pause. Otherwise they would start by themselves when one comes back.
    fn silence(&mut self) {
        let now = self.outputs.now();
        self.release();
        // What was pressed on the dead output comes first. Otherwise the pause here would undo a pause, and be a start.
        self.stage.settle(now);
        for deck in &mut self.decks {
            if deck.remote.report(now).status.state == State::Playing {
                deck.remote.press(Press::Play, now);
            }
        }
        self.stage.settle(now);
        self.look();
    }

    /// Lets go of everything that only counts while it is held. A song of the list too: nobody would end it.
    pub fn release(&mut self) {
        self.hush();
        let now = self.outputs.now();
        for deck in &mut self.decks {
            deck.eager = None;
            if std::mem::take(&mut deck.cue) {
                deck.remote.press(Press::CueUp, now);
            }
            if std::mem::take(&mut deck.bend) {
                deck.remote.press(Press::Bend(0.0), now);
            }
        }
    }

    /// Whether a deck is playing, or was asked to and may still start.
    fn busy(&mut self, at: usize) -> bool {
        let now = self.outputs.now();
        let done = self.shared.done(at);
        self.decks[at].remote.busy(done, now)
    }

    fn look(&mut self) -> bool {
        let busy = [self.busy(0), self.busy(1)];
        self.follow_beat(busy);
        self.lates.look(busy.iter().filter(|busy| **busy).count());
        let list = self.listed.is_some() && self.list.busy(self.shared.done(LIST), self.outputs.now());
        if !list && self.listed.is_some() {
            // At its end, the headphones go back to their mix.
            self.hush();
        }
        let now = self.outputs.now();
        let soon = self.decks.iter().any(|deck| deck.eager.is_some_and(|when| now.saturating_sub(when) < EAGER));
        let sounding = list || soon || busy.contains(&true);
        self.sounding.store(sounding, Ordering::Release);
        sounding
    }

    /// The echo repeats in time with the deck that goes into it: one whose Echo is on, and that plays or is about to. Of
    /// two, the one whose Echo was switched on last. When its song has no beats, the other deck counts if it plays.
    /// Without such a deck the time stays, so what still rings out stays in time.
    fn follow_beat(&mut self, busy: [bool; 2]) {
        let on = Channel::ALL.map(|deck| self.shared.value(Control::Echo(deck)) > 0.0);
        if !on.iter().zip(busy).any(|(on, busy)| *on && busy) {
            return;
        }
        let mut order = [self.echoed, 1 - self.echoed];
        order.sort_by_key(|at| !on[*at]);
        let now = self.outputs.now();
        let bpm = order.into_iter().filter(|at| busy[*at]).find_map(|at| {
            let deck = &mut self.decks[at];
            let grid = deck.on.as_ref()?.0.grid?;
            Some(grid.bpm * (1.0 + deck.remote.report(now).status.tempo))
        });
        if let Some(bpm) = bpm {
            self.shared.turn(Control::Tempo, in_range(bpm) as f32);
        }
    }

    /// After a sleep the rig has already gone back to the room. What was said about the output counts no more either.
    fn woke(&mut self) {
        if !self.shared.slept() {
            return;
        }
        self.opened += 1;
        if self.alone {
            self.room();
            self.tell("This computer slept. You hear the room, without Cue.".into());
        }
        self.shared.awake();
        // The release can have been lost while the computer slept.
        self.release();
    }

    /// A few times each second while a card runs. Says whether it wants to be called again.
    pub fn tick(&mut self) -> bool {
        let sounding = self.look();
        let now = self.outputs.now();
        self.woke();
        if self.open || sounding && self.card.is_some() {
            self.quiet = None;
        } else if self.card.is_none() || now.saturating_sub(*self.quiet.get_or_insert(now)) >= LOOK {
            self.close();
            return false;
        }
        let rest = if self.shared.listen() == Listen::Room { LOOK } else { SOON_AGAIN };
        if now.saturating_sub(self.looked) >= rest {
            self.looked = now;
            self.check();
        }
        // While it waits for a choice, only the page can end that.
        self.card.is_some()
    }

    /// Stops the card and the decks. A press that still waits must not start a deck when Mix opens again.
    fn close(&mut self) {
        self.quiet = None;
        if self.stop() {
            self.silence();
        }
    }

    /// Whether a new track may come onto this deck.
    fn free(&mut self, at: usize) -> Result<(), String> {
        if self.card.is_none() {
            return Err(self.missing());
        }
        if self.busy(at) {
            return Err(playing(at));
        }
        Ok(())
    }

    fn missing(&self) -> String {
        self.trouble.clone().unwrap_or_else(|| "Open Mix to connect the sound output.".into())
    }

    /// The owner wants another track on a deck, and the library looks it up. That can take a while, when it is busy. `load`
    /// ends when this has an answer. A song that isn't open yet has lost its place to this one, also when this one fails.
    pub fn coming(&mut self, at: usize, load: Weak<()>) {
        let deck = &mut self.decks[at];
        deck.coming.push(load);
        deck.wish += 1;
        deck.opening = None;
        // A Play before it was for the song before.
        deck.eager = None;
    }

    /// The library has looked for the track that the owner wants on a deck, and `song` is what it found. The number belongs
    /// to this wish. It is [`REPLACED`] when another load was asked for after this one.
    pub fn wish(&mut self, at: usize, song: Option<&Song>) -> Result<u64, String> {
        let deck = &mut self.decks[at];
        deck.coming.retain(|load| load.strong_count() > 0);
        let announced = !deck.coming.is_empty();
        if announced {
            deck.coming.remove(0);
        }
        let replaced = !deck.coming.is_empty();
        self.free(at)?;
        if replaced {
            return Ok(REPLACED);
        }
        let deck = &mut self.decks[at];
        deck.opening = song.map(|song| (song.id.clone(), song.grid));
        // There is nothing to play, or this one was never announced, and the Play was for the one before.
        if song.is_none() || !announced {
            deck.eager = None;
        }
        deck.wish += 1;
        Ok(deck.wish)
    }

    /// The file is open. `false` when a newer wish has replaced this one.
    pub fn load(&mut self, at: usize, wish: u64, ready: Result<(Song, Decoding), String>) -> Result<bool, String> {
        if self.decks[at].wish != wish {
            return Ok(false);
        }
        // Also when it doesn't open. The song before can play again then.
        let (opening, eager) = (self.decks[at].opening.take(), self.decks[at].eager.take());
        let (mut song, sound) = ready?;
        if self.busy(at) {
            return Err(playing(at));
        }
        let now = self.outputs.now();
        let deck = &mut self.decks[at];
        if let Some((_, grid)) = opening {
            song.grid = grid;
        }
        let grid = beats(song.grid, &song, &sound);
        deck.remote.press(Press::Load(Loaded { track: sound.track.clone(), beats: grid }), now);
        // The first beat becomes the cue point, as the Prepare view shows it.
        let mut place = 0.0;
        if let Some((way, first)) = song.grid.and_then(|g| Some((jumps(g.first * g.bpm / 60.0)?, g.first))) {
            for jump in way {
                deck.remote.press(Press::Jump(jump), now);
            }
            deck.remote.press(Press::CueDown, now);
            deck.remote.press(Press::CueUp, now);
            place = first * f64::from(sound.track.rate());
        }
        deck.loads += 1;
        // Until then, the report is about the track before.
        deck.sought = (deck.remote.sent, place);
        (deck.from, deck.changed) = (wish, false);
        if eager.is_some_and(|when| now.saturating_sub(when) < EAGER) {
            deck.remote.press(Press::Play, now);
            deck.remote.start = deck.remote.sent;
        }
        self.songs.lock().unwrap().on[at] = Some(song.id.clone());
        deck.on = Some((song, sound));
        // The owner left the Mix view while the file opened. It is on the deck when they come back.
        if self.card.is_none() {
            self.stage.settle(now);
            self.look();
        }
        Ok(true)
    }

    /// The file of the song that came with this wish isn't the one any more that the library has checked. Something else
    /// can be in the part that was read after the change.
    pub fn changed(&mut self, at: usize, wish: u64) {
        let deck = &mut self.decks[at];
        if deck.from == wish
            && let Some((song, _)) = &deck.on
        {
            deck.changed = true;
            let text =
                format!("The file of {} changed while deck {} was reading it. Load it again.", song.title, NAMES[at]);
            self.tell(text);
        }
    }

    /// Why a song of the list can't be in the headphones now, if so. They need a way of their own: on every other one, the
    /// room could be connected too.
    fn no_way(&self) -> Result<(), String> {
        let device = &self.card.as_ref().ok_or_else(|| self.missing())?.0.device;
        if self.shared.listen() == Listen::Separate {
            return Ok(());
        }
        Err(match refusal(Listen::Separate, device) {
            None => "A deck is playing. Pause it, or choose Separate outputs, with your headphones on 3 and 4.".into(),
            Some(_) => format!(
                "A deck is playing. Pause it to listen to this song. {} has no outputs 3 and 4 for your headphones.",
                device.name
            ),
        })
    }

    /// The owner wants to listen to a song of the list, and the library looks it up. What they heard before ends here.
    pub fn asked(&mut self, listen: Weak<()>) {
        self.hush();
        self.asked = listen;
    }

    /// Whether this listen still counts. Another one, and all that ends a listen, takes its place.
    pub fn waits(&self, listen: &Arc<()>) -> bool {
        self.asked.ptr_eq(&Arc::downgrade(listen))
    }

    /// The newest wish to listen, for whoever opens the file.
    pub fn listens(&self) -> Arc<AtomicU64> {
        self.listens.clone()
    }

    /// The owner wants to listen to a song of the list. What they heard before ends here. The number belongs to this wish.
    pub fn listen(&mut self) -> Result<u64, String> {
        self.woke();
        // The plug may have moved since the last look.
        self.check();
        self.hush();
        self.no_way()?;
        Ok(self.listens.load(Ordering::Acquire))
    }

    /// The file is open. Plays it from `start`, in seconds, beside the mixer. `false` when a newer wish has replaced this
    /// one, or the owner has ended it.
    pub fn hear(&mut self, wish: u64, start: f64, ready: Result<(Song, Decoding), String>) -> Result<bool, String> {
        self.woke();
        if self.listens.load(Ordering::Acquire) != wish {
            return Ok(false);
        }
        let (song, sound) = ready?;
        self.no_way()?;
        let rate = f64::from(sound.track.rate());
        if sound.track.len().is_some_and(|len| start * rate >= len as f64) {
            return Err("Choose a place in the track.".into());
        }
        // Count in seconds, and on a long way in minutes: the engine takes no more than 64 presses at once.
        let bpm = if start > 32.0 * FAR { 1.0 } else { 60.0 };
        let steps = Some(Grid { bpm, first: 0.0, bar: false });
        let now = self.outputs.now();
        self.rest_list(now);
        self.list.press(Press::Load(Loaded { track: sound.track.clone(), beats: beats(steps, &song, &sound) }), now);
        self.lists += 1;
        for jump in jumps(start * bpm / 60.0).unwrap_or_default() {
            self.list.press(Press::Jump(jump), now);
        }
        self.list.press(Press::Play, now);
        self.list.start = self.list.sent;
        self.listed = Some(Listed { id: song.id, rate, start });
        self.shared.set_song(true);
        self.look();
        Ok(true)
    }

    /// Pauses the player of the list, whatever it does. Play would start one that has just ended. After it, a new track can
    /// start at once: a press of Play for a track that comes onto a playing one doesn't count (rule 22 of the engine).
    fn rest_list(&mut self, now: Nanos) {
        self.list.press(Press::CueDown, now);
        self.list.press(Press::CueUp, now);
    }

    /// Ends the listening, also one whose file still opens.
    fn hush(&mut self) {
        self.listens.fetch_add(1, Ordering::AcqRel);
        self.asked = Weak::new();
        self.shared.set_song(false);
        if self.listed.take().is_some() {
            let now = self.outputs.now();
            self.rest_list(now);
            // The song leaves memory.
            let nothing = Loaded { track: Track::from_frames(48_000, &[]), beats: Arc::default() };
            self.list.press(Press::Load(nothing), now);
            self.lists += 1;
        }
    }

    /// The beats of a song were corrected in the library. The sound, the place, the cue point and the loop stay. A song
    /// that is still being opened gets them when it is ready.
    pub fn regrid(&mut self, id: &str, grid: Option<Grid>) {
        let now = self.outputs.now();
        for deck in &mut self.decks {
            if let Some((_, saved)) = deck.opening.as_mut().filter(|(opening, _)| opening == id) {
                *saved = grid;
            }
            if let Some((song, sound)) = deck.on.as_mut().filter(|(song, _)| song.id == id && song.grid != grid) {
                song.grid = grid;
                deck.remote.press(Press::Beats(beats(grid, song, sound)), now);
            }
        }
        self.look();
    }

    pub fn request(&mut self, op: &str, args: &Value, when: Nanos) -> Result<Value, String> {
        match op {
            "mixOpen" => {
                self.open = true;
                if self.card.is_none()
                    && !self.waits
                    && let Err(why) = self.open(self.chosen.clone().as_deref(), None)
                {
                    (self.waits, self.trouble) = (true, Some(why));
                }
                Ok(self.state())
            }
            "mixRest" => {
                self.open = false;
                self.release();
                self.tick();
                Ok(Value::Null)
            }
            "mixClose" => {
                self.open = false;
                self.close();
                Ok(Value::Null)
            }
            "mixState" => Ok(self.state()),
            "mixOutputs" => {
                let list = self.devices();
                Ok(list.iter().map(device).collect())
            }
            "mixOutput" => {
                self.choose(args["id"].as_str().filter(|id| !id.is_empty()))?;
                Ok(self.state())
            }
            "mixListen" => {
                self.woke();
                let to = Listen::ALL.into_iter().find(|to| args["to"] == name(*to)).ok_or("Choose what to hear.")?;
                // The plug may have moved since the last look, while the owner read the question.
                if to != Listen::Room {
                    self.check();
                }
                let device = &self.card.as_ref().ok_or_else(|| self.missing())?.0.device;
                if let Some(why) = refusal(to, device) {
                    return Err(why);
                }
                if to.shares() && !self.alone {
                    // The answer can come late, when another output plays or the same one was opened again.
                    if args["alone"] != self.opened {
                        return Err("First say that only your headphones play this output.".into());
                    }
                    self.alone = true;
                }
                if to != Listen::Separate {
                    self.hush();
                }
                self.shared.set_listen(to);
                Ok(Value::Null)
            }
            "mixTurn" => {
                let deck = if args["deck"] == 1 { Channel::B } else { Channel::A };
                let control = control(args["control"].as_str().unwrap_or_default(), deck).ok_or("Unknown control.")?;
                let (least, _, most) = control.range();
                let mut value = (number(args, "value")? as f32).clamp(least, most);
                if control.is_switch() {
                    value = value.round();
                }
                if let Control::Echo(deck) = control
                    && value > self.shared.value(control)
                {
                    self.echoed = usize::from(deck == Channel::B);
                }
                self.shared.turn(control, value);
                self.look();
                Ok(Value::Null)
            }
            "mixHush" => {
                self.hush();
                self.look();
                Ok(Value::Null)
            }
            "mixPress" => {
                let at = args["deck"].as_u64().filter(|n| *n < 2).ok_or("Choose a deck.")? as usize;
                // What was late before it belongs to the time before it.
                self.look();
                self.press(at, args, when)?;
                Ok(Value::Null)
            }
            _ => Err("Unknown request.".into()),
        }
    }

    /// The owner chooses an output, or the one of the system. When it doesn't open, the one that played goes on.
    fn choose(&mut self, id: Option<&str>) -> Result<(), String> {
        // One that was pulled out just now doesn't go on when the new one doesn't open.
        let (note, ran) = (self.note.clone(), self.card.is_some());
        self.check();
        let lost = self.trouble.clone().filter(|_| ran && self.card.is_none());
        let before = self.card.as_ref().map(|(opened, _)| opened.device.clone());
        let heard = self.shared.listen();
        let new = id.map(String::from).or_else(|| self.outputs.system().map(|device| device.id));
        let there = new.is_some() && new == before.as_ref().map(|device| device.id.clone());
        if !there && let Err(mut why) = self.open(id, None) {
            match before.map(|before| (self.again(&before, heard), before)) {
                Some((Ok(false), _)) => {}
                Some((Ok(true), _)) => why.push_str(" You hear the room again, without Cue."),
                Some((Err(worse), before)) => self.lose(&before.name, Some(worse)),
                None => (self.waits, self.trouble) = (true, Some(why.clone())),
            }
            return Err(why);
        }
        self.chosen = id.map(String::from);
        if !there {
            // What the look had to say was about the output before.
            self.note = note;
            if let Some(why) = lost {
                self.tell(format!("{why} Both decks are paused."));
            }
        }
        Ok(())
    }

    fn press(&mut self, at: usize, args: &Value, when: Nanos) -> Result<(), String> {
        let name = args["press"].as_str().unwrap_or_default();
        let missing = self.card.is_none().then(|| self.missing());
        let now = self.outputs.now();
        let done = self.shared.done(at);
        let deck = &mut self.decks[at];
        // These two only end something. They always count.
        match name {
            "cueUp" => {
                if std::mem::take(&mut deck.cue) {
                    deck.remote.press(Press::CueUp, when);
                }
                return Ok(());
            }
            "bend" if number(args, "value")? == 0.0 => {
                if std::mem::take(&mut deck.bend) {
                    deck.remote.press(Press::Bend(0.0), when);
                }
                return Ok(());
            }
            _ => {}
        }
        if let Some(why) = missing {
            return Err(why);
        }
        // While the next song opens, a hand on Play means that one, and never the song that is still there. A deck that plays
        // gets no other song, and must always stop.
        if deck.next() && !deck.remote.busy(done, now) {
            match name {
                "play" => {
                    // The second one takes the first one back, as long as that one counts.
                    let counts = deck.eager.is_some_and(|first| when.saturating_sub(first) < EAGER);
                    deck.eager = if counts { None } else { Some(when) };
                    return Ok(());
                }
                "cueDown" => return Err(format!("Deck {} is still opening the next song.", NAMES[at])),
                _ => {}
            }
        }
        let (song, sound) = deck.on.as_ref().ok_or_else(|| format!("Deck {} has no track.", NAMES[at]))?;
        let playing = sounds(&deck.remote.report(now));
        let press = match name {
            "play" => Press::Play,
            "cueDown" => {
                deck.cue = true;
                Press::CueDown
            }
            "bend" => {
                deck.bend = true;
                Press::Bend(number(args, "value")?)
            }
            "tempo" => Press::Tempo(number(args, "value")?.clamp(-TEMPO_MAX, TEMPO_MAX)),
            "keyLock" => Press::KeyLock(args["value"] == true),
            "quantize" => Press::Quantize(args["value"] == true),
            "loopExit" => Press::LoopExit,
            "loop" | "loopHalve" | "loopDouble" | "jump" if song.grid.is_none() => {
                return Err(format!("Deck {} has no beat grid. Set its first beat in Prepare.", NAMES[at]));
            }
            "loop" => Press::LoopBeats(number(args, "value")?),
            "loopHalve" => Press::LoopHalve,
            "loopDouble" => Press::LoopDouble,
            "jump" => Press::Jump(number(args, "value")?),
            "seek" => {
                let to = number(args, "value")?;
                let status = deck.remote.report(now).status;
                let end = frames(song, sound).min(sound.track.expected_len().unwrap_or(MAX_FRAMES)) as f64;
                let rate = f64::from(sound.track.rate());
                // Two clicks in a row: the second one starts where the first one goes, and not where it began.
                let from = if done < deck.sought.0 { deck.sought.1 } else { status.position };
                let way = seek(song.grid, from / rate, to, end / rate, playing);
                let Some(way) = way else { return Ok(()) };
                let target = from + way * rate;
                if playing && target + rate > sound.track.decoded() as f64 && sound.track.len().is_none() {
                    return Err("This part of the track is still loading.".into());
                }
                let mut send = |press| deck.remote.press(press, when);
                // A loop would come along.
                send(Press::LoopExit);
                // Without a grid, count in seconds for a moment. On a long way, count in 64 beats: the engine takes no
                // more than 64 presses at once. All of it happens at the same frame.
                let mut bpm = song.grid.map_or(60.0, |g| g.bpm);
                let far = (way * bpm / 60.0).abs() > 32.0 * FAR;
                if far {
                    // Below 1, the engine knows no beats.
                    bpm = (bpm / FAR).max(1.0);
                }
                let other = far || song.grid.is_none();
                if other {
                    let steps = Grid { bpm, first: 0.0, bar: false };
                    send(Press::Beats(beats(Some(steps), song, sound)));
                }
                for jump in jumps(way * bpm / 60.0).unwrap_or_default() {
                    send(Press::Jump(jump));
                }
                if other {
                    send(Press::Beats(beats(song.grid, song, sound)));
                }
                deck.sought = (deck.remote.sent, target);
                return Ok(());
            }
            _ => return Err("Unknown button.".into()),
        };
        let starts = matches!(press, Press::Play | Press::CueDown);
        deck.remote.press(press, when);
        if starts {
            deck.remote.start = deck.remote.sent;
        }
        self.look();
        Ok(())
    }

    /// Everything that the page shows. Times are in seconds.
    pub fn state(&mut self) -> Value {
        self.look();
        let now = self.outputs.now();
        let times = &self.shared.times;
        let late = self.lates.count(now) + times.silent.load(Ordering::Relaxed);
        let slowest = times.slowest().map_or(0.0, |block| block.share());
        // Without a card there is no last second.
        let recent = if self.card.is_some() { times.recent() } else { 0.0 };
        let blocks = self.shared.blocks.load(Ordering::Relaxed);
        let times = self.lates.show(times, now);
        let decks: Vec<Value> = (0..2)
            .map(|at| {
                let busy = self.busy(at);
                let deck = &mut self.decks[at];
                let report = deck.remote.report(now);
                let Some((song, sound)) = &deck.on else { return Value::Null };
                let s = report.status;
                let rate = f64::from(sound.track.rate());
                // The engine hasn't seen the newest track yet, or the owner still hears the old one.
                let here = s.track == deck.loads;
                let place = if here && report.heard.track == s.track { report.heard.position } else { s.position };
                let time = |frame: f64| if here { frame / rate } else { 0.0 };
                let looping = s.looping.filter(|_| here).map(|l| {
                    json!({"start": l.start as f64 / rate, "end": l.end() / rate, "beats": s.loop_beats})
                });
                json!({
                    "id": song.id, "title": song.title, "artist": song.artist,
                    "seconds": sound.track.expected_len().map_or(song.seconds, |n| n as f64 / rate),
                    "grid": song.grid.map(|g| json!({"first": g.first, "bpm": g.bpm, "bar": g.bar})),
                    "state": if !here { "paused" } else { match s.state {
                        State::Empty | State::Paused => "paused",
                        State::Playing => "playing",
                        State::Previewing => "cueing",
                    }},
                    "busy": busy, "position": time(place), "cue": time(s.cue as f64), "speed": if here { s.speed } else { 0.0 },
                    "tempo": s.tempo, "keyLock": s.key_lock, "quantize": s.quantize, "loop": looping,
                    "decoded": sound.track.decoded() as f64 / rate, "missing": s.missing,
                    "damaged": deck.changed || sound.outcome().is_some_and(|o| o.cut || o.damaged > 0),
                })
            })
            .collect();
        let value = |c| self.shared.value(c);
        let both = |c: fn(Channel) -> Control| Channel::ALL.map(|deck| value(c(deck)));
        let [a, b, room, phones, room_held, phones_held] = self.shared.meters();
        let output = self.card.as_ref().map(|(opened, _)| {
            let mut output = device(&opened.device);
            output["rate"] = opened.rate.into();
            output["block"] = opened.block.into();
            output["opened"] = self.opened.into();
            // Whether the headphones mix may take the place of the room here, and why something can't be heard at all.
            output["alone"] = self.alone.into();
            let never = Listen::ALL.map(|to| (name(to).to_string(), Value::from(refusal(to, &opened.device))));
            output["never"] = Value::Object(never.into_iter().collect());
            output
        });
        let listen = name(self.shared.listen());
        let hear = self.listed.as_ref().map(|listed| {
            let report = self.list.report(now);
            let s = report.status;
            let here = s.track == self.lists;
            let place = if here && report.heard.track == s.track { report.heard.position } else { s.position };
            json!({
                "id": listed.id, "position": if here { place / listed.rate } else { listed.start },
                "speed": if here { s.speed } else { 0.0 },
            })
        });
        json!({
            "hear": hear,
            "open": self.open, "decks": decks, "output": output, "trouble": self.trouble, "follows": self.chosen.is_none(),
            "listen": listen, "note": {"number": self.note.0, "text": self.note.1},
            "controls": {
                "gain": both(Control::Gain), "low": both(Control::Low), "mid": both(Control::Mid),
                "high": both(Control::High), "fader": both(Control::Slider), "cue": both(Control::Cue),
                "filter": both(Control::Filter), "echo": both(Control::Echo), "reverb": both(Control::Reverb),
                "echoAmount": value(Control::EchoAmount), "echoBeats": value(Control::EchoBeats),
                "reverbAmount": value(Control::ReverbAmount), "reverbLength": value(Control::ReverbLength),
                "echoTempo": value(Control::Tempo),
                "blend": value(Control::Blend), "phones": value(Control::Phones), "main": value(Control::Main),
            },
            "meters": {
                "channels": [a, b], "room": room, "phones": phones, "roomHeld": room_held, "phonesHeld": phones_held,
            },
            "late": late, "slowest": slowest, "recent": recent, "blocks": blocks, "times": times,
        })
    }
}

/// How far to go, in seconds, for a click at `to`. A playing deck moves by whole bars, so it stays in time. A paused one
/// lands on the nearest beat, ready to start. `None` when that is where it is.
fn seek(grid: Option<Grid>, from: f64, to: f64, end: f64, playing: bool) -> Option<f64> {
    let to = to.clamp(0.0, end);
    let way = match grid {
        None => to.min(end - 0.1) - from,
        Some(g) if playing => {
            let bar = 240.0 / g.bpm;
            let mut bars = ((to - from) / bar).round();
            // Never before the start, and never onto the end.
            bars = bars.min(((end - from) / bar - 0.01).floor()).max((-from / bar).ceil());
            bars * bar
        }
        Some(g) => {
            let beat = 60.0 / g.bpm;
            let last = ((end - g.first) / beat - 0.01).floor();
            let first = (-g.first / beat - 1e-9).ceil();
            g.first + ((to - g.first) / beat).round().min(last).max(first) * beat - from
        }
    };
    (way.abs() > 0.001).then_some(way)
}

fn name(listen: Listen) -> &'static str {
    match listen {
        Listen::Room => "room",
        Listen::Phones => "phones",
        Listen::Split => "split",
        Listen::Separate => "separate",
    }
}

/// Why this can't be heard on this output, if so.
fn refusal(to: Listen, on: &Device) -> Option<String> {
    let name = &on.name;
    if to != Listen::Room && on.place == Place::Speakers {
        return Some(format!("{name} is a loudspeaker. Connect headphones to hear Cue."));
    }
    if to.shares() && on.channels > 3 {
        return Some(format!(
            "On {name}, outputs 1 and 2 are for the room. Choose Separate outputs, with your headphones on 3 and 4."
        ));
    }
    if !to.fits(on.channels) {
        let needs = if to == Listen::Separate { 4 } else { 2 };
        return Some(format!("Needs an output with {needs} channels. This one has {}.", on.channels));
    }
    (to.shares() && on.place == Place::Several)
        .then(|| format!("{name} plays on several devices at once. Choose your headphones alone to hear Cue."))
}

fn device(d: &Device) -> Value {
    json!({"id": d.id, "name": d.name, "channels": d.channels, "default": d.default})
}

/// Why a card with this rate can't be used, if so.
pub fn check_rate(name: &str, rate: f64) -> Result<u32, String> {
    let whole = rate.round() as u32;
    if RATES.contains(&whole) {
        return Ok(whole);
    }
    Err(format!(
        "{name} runs at {} kHz, and the mixer needs 44.1 to 192. Headphones with a microphone do this during a call.",
        rate / 1000.0
    ))
}

#[cfg(test)]
#[path = "desk_tests.rs"]
mod tests;
