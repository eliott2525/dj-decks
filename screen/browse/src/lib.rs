//! The lists, the search and the question (rules L, S, Q and N).
#![forbid(unsafe_code)]

mod asks;
mod draw;
mod kind;
mod places;

use asks::Asks;
use deck_catalogue::{By, Catalogue, Key, Name, News, Next, SongId, Source, SourceKind, What, whole_bpm};
use deck_controls::Button;
use deck_look::{Finger, Go, Input, Keys, ListSeen, QuestionSeen, Scene, Seen, Wish, card::Covers, parts};
use kind::Kind;
use places::{Chosen, History, Kept, NameOf, SongOf, Which};
use std::{collections::HashMap, sync::Arc};

const MS: u64 = 1_000_000;
/// How long to hold before the screen asks. Short, because the question already protects the track that plays (rule Q2).
const HOLD: u64 = 350 * MS;
/// Two pushes for one, from a contact that bounces or a nervous hand, must not open a list and load from it.
const BOUNCE: u64 = 300 * MS;
/// `Load` in a row takes a touch this long after it came: a double tap must not load.
const READY: u64 = 350 * MS;
/// How long the key on the right says that it needs a hold.
const ASKED: u64 = 1200 * MS;
/// How long the big letter stays after the last step.
const LETTER: u64 = 450 * MS;
/// Delete that is held goes on after this long, and then each time after `ERASE`.
const ERASE_FIRST: u64 = 500 * MS;
const ERASE: u64 = 110 * MS;
/// A finger that moves this many steps pulls the list.
const PULL: f32 = 24.0;
/// Rows around the chosen one while the knob turns (rule L3).
const AROUND: usize = 2;
/// Rows above the tempo or the key that plays, when a list begins there.
const ABOVE_NOW: usize = 3;
/// Rows of a list, and of the search.
const ROWS: usize = 10;
const FOUND_ROWS: usize = 5;

/// The keys on the glass.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Press {
    Back,
    Preview,
    Info,
    Kind(Kind),
    Head(By),
    /// A row, counted from the first one on the screen.
    Row(usize),
    /// `Load` in the chosen row.
    Here,
    /// The key on the right.
    Load,
    Type(char),
    Delete,
    /// The line at the bottom.
    Strip,
    Open,
    Answer(bool),
    /// Next to the box of the question.
    Beside,
    /// The box itself.
    Nothing,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Order {
    by: Option<By>,
    down: bool,
}

#[derive(Debug, Clone, Copy)]
struct Question {
    song: SongId,
    asked: u64,
    load: bool,
}

/// The finger that is down.
#[derive(Debug, Clone)]
struct Down {
    on: Press,
    since: u64,
    y: f32,
    /// The first row on the screen when it came down.
    top: usize,
    pulls: bool,
    /// What was under it. More songs can put something else there before it comes up.
    row: Option<Kept>,
}

/// The lists, the search and the question.
pub struct Browse {
    source: Source,
    all: Arc<Catalogue>,
    /// Counts how often a source came: the number of a song only counts for one of them.
    reading: u64,
    /// The name of the source that the places belong to.
    from: Option<(String, SourceKind)>,
    /// The songs belong to the source that is there now.
    fits: bool,
    /// There are other songs, and the list isn't made of them yet.
    stale: bool,
    /// What was chosen before they came.
    before: Option<Kept>,

    search: bool,
    kind: Kind,
    name: Option<NameOf>,
    /// The line of `name` in the list of names.
    line: Option<usize>,
    orders: HashMap<Which, Order>,
    places: HashMap<Which, Kept>,
    /// The songs of the list. Empty while it shows names.
    songs: Vec<SongId>,
    at: usize,
    top: usize,
    /// The songs behind the name that is chosen, for the right side.
    inside: Vec<SongId>,
    text: String,
    next: Next,
    /// The key and the tempo that the list Matching was made for.
    with: Option<(Key, f64)>,

    preview: bool,
    info: bool,
    question: Option<Question>,
    /// Since when the knob or the key on the right is held.
    held: Option<u64>,
    /// Since when `Load` stands in the chosen row.
    load: Option<u64>,
    down: Option<Down>,
    entered: Option<u64>,
    /// When a push was too short.
    asked: Option<u64>,
    /// When Delete takes the next letter.
    erase: Option<u64>,
    letter: Option<(String, u64)>,

    history: History,
    asks: Asks,
    keys: Keys<Press>,
    covers: Covers,
    whole: parts::Whole,
}

impl Default for Browse {
    fn default() -> Browse {
        Browse {
            source: Source::None,
            all: Arc::default(),
            reading: 0,
            from: None,
            fits: false,
            stale: false,
            before: None,
            search: false,
            kind: Kind::Track,
            name: None,
            line: None,
            orders: HashMap::new(),
            places: HashMap::new(),
            songs: Vec::new(),
            at: 0,
            top: 0,
            inside: Vec::new(),
            text: String::new(),
            next: Next::default(),
            with: None,
            preview: false,
            info: true,
            question: None,
            held: None,
            load: None,
            down: None,
            entered: None,
            asked: None,
            erase: None,
            letter: None,
            history: History::default(),
            asks: Asks::default(),
            keys: Keys::default(),
            covers: Covers::default(),
            whole: parts::Whole::default(),
        }
    }
}

/// How far a step of the knob goes: 1 for a slow turn or a short list, more in a long one (rule L2).
fn reach(rate: f32, rows: usize) -> usize {
    if rows <= 20 || rate.is_nan() || rate < 14.0 {
        return 1;
    }
    let far = (f64::from(rate) - 10.0) / 6.0 * ((rows as f64).log10() - 1.0).max(1.0);
    (far.round() as usize).min(rows.div_ceil(40)).max(1)
}

fn within(since: Option<u64>, now: u64, long: u64) -> bool {
    since.is_some_and(|since| now.saturating_sub(since) < long)
}

/// The name and the kind of a source that has songs, or had them.
fn name_of(source: &Source) -> Option<(&str, SourceKind)> {
    match source {
        Source::Reading { name, kind, .. } | Source::Ready { name, kind } | Source::Gone { name, kind } => {
            Some((name, *kind))
        }
        Source::None | Source::Unreadable { .. } => None,
    }
}

impl Browse {
    pub fn new() -> Browse {
        Browse::default()
    }

    /// It also comes while the waveform is on.
    pub fn tell(&mut self, news: News) {
        match news {
            News::Source(source) => self.other_source(source),
            News::Songs(all) => {
                self.remember();
                self.all = all;
                self.fits = true;
                self.stale = true;
                self.history.number(&self.all, self.reading);
                if self.question.is_some_and(|q| self.all.song(q.song).is_none()) {
                    self.question = None;
                }
            }
            News::Cover { song, cover } => self.asks.cover_came(song, cover),
            News::Small { song, columns } => self.asks.small_came(song, columns),
        }
    }

    fn other_source(&mut self, source: Source) {
        let there = |s: &Source| matches!(s, Source::Reading { .. } | Source::Ready { .. });
        let (was, is) = (name_of(&self.source), name_of(&source));
        let goes_on = is.is_some() && was == is && (there(&self.source) || !there(&source));
        if !there(&source) {
            // Its songs can't be loaded any more (rule Q6).
            self.let_go();
            self.fits = false;
        }
        if !goes_on {
            self.remember();
            self.reading += 1;
            self.asks.forget();
            self.let_go();
            // Songs that came after the last source went, and before the word that this one is there, belong to it.
            if !self.fits || there(&self.source) {
                self.all = Arc::default();
            }
            self.stale = true;
            self.history.number(&self.all, self.reading);
        }
        if let Some((name, kind)) = is
            && self.from.as_ref().is_none_or(|from| (from.0.as_str(), from.1) != (name, kind))
        {
            // Another one: nothing of the last one counts (rule L5).
            self.from = Some((name.to_owned(), kind));
            self.places.clear();
            self.orders.clear();
            self.before = None;
            self.name = None;
            self.text.clear();
        }
        self.source = source;
    }

    /// No finger and no knob is down any more, and no question is open.
    fn let_go(&mut self) {
        (self.question, self.held, self.load, self.down, self.erase) = (None, None, None, None, None);
    }

    /// Keeps what is chosen now, before other songs come.
    fn remember(&mut self) {
        if !self.stale {
            self.before = self.kept(self.at);
        }
    }

    /// Browse or Search was pressed.
    pub fn open(&mut self, scene: &Scene, search: bool) {
        self.look(scene);
        self.let_go();
        self.letter = None;
        self.search = search;
        self.entered = Some(scene.now);
        self.refresh(scene);
    }

    /// Another screen comes, or this one again: no finger and no knob is down any more, and no question is open.
    pub fn leave(&mut self) {
        self.let_go();
        self.keys.clear();
    }

    pub fn input(&mut self, scene: &Scene, input: Input, wishes: &mut Vec<Wish>) -> Go {
        self.catch_up(scene);
        match input {
            Input::Button(Button::Back, true) => self.back(scene),
            Input::Button(Button::Knob, true) => self.push(scene, wishes),
            Input::Button(Button::Knob, false) => self.release(scene, wishes),
            Input::Button(Button::Waveform, true) => Go::Wave,
            Input::Button(..) => Go::Stay,
            Input::Turn { steps, rate } => {
                self.turn(scene, steps, rate);
                Go::Stay
            }
            Input::Touch(Finger::Down, x, y) => self.finger_down(scene, x, y, wishes),
            Input::Touch(Finger::Move, _, y) => {
                self.pull(y);
                Go::Stay
            }
            Input::Touch(Finger::Up, ..) => self.finger_up(scene, wishes),
            Input::Touch(Finger::Cancel, ..) => {
                if self.down.take().is_some_and(|down| down.on == Press::Load) {
                    self.held = None;
                }
                self.erase = None;
                Go::Stay
            }
        }
    }

    /// Before each picture: what happens by itself, as a hold that is long enough.
    pub fn tick(&mut self, scene: &Scene, wishes: &mut Vec<Wish>) -> Go {
        let _ = wishes;
        self.catch_up(scene);
        if self.question.is_some() && !scene.playing() {
            // The track stopped by itself, or somebody paused it: nothing is left to protect.
            self.question = None;
        }
        if self.held_for(scene).is_some_and(|long| long >= HOLD) {
            self.ask(scene);
        }
        if let Some(at) = self.erase
            && scene.now >= at
        {
            self.delete(scene);
            self.erase = (!self.text.is_empty()).then_some(scene.now + ERASE);
        }
        Go::Stay
    }

    /// How long the knob or the key on the right is held, when that leads to the question.
    fn held_for(&self, scene: &Scene) -> Option<u64> {
        let held = self.held?;
        (scene.playing() && self.can_load() && self.song().is_some()).then(|| scene.now.saturating_sub(held))
    }

    pub fn seen(&self, seen: &mut Seen) {
        let name = if self.search { None } else { self.name.as_ref() };
        seen.list = ListSeen {
            kind: self.kind.words().into(),
            name: name.map(|n| n.words.clone()).unwrap_or_default(),
            naming: self.naming(),
            many: self.many(),
            chosen: self.at,
            top: self.top,
            song: self.song(),
            typed: self.text.clone(),
        };
        seen.question = self.question.map(|q| QuestionSeen { song: q.song, load: q.load });
    }

    // What the list is

    /// It shows names to choose from.
    fn naming(&self) -> bool {
        !self.search && self.kind.group().is_some() && self.name.is_none()
    }

    fn names(&self) -> &[Name] {
        self.kind.group().map(|group| self.all.names(group)).unwrap_or_default()
    }

    fn many(&self) -> usize {
        if self.naming() { self.names().len() } else { self.songs.len() }
    }

    fn rows(&self) -> usize {
        if self.search { FOUND_ROWS } else { ROWS }
    }

    /// The song in the chosen row.
    fn song(&self) -> Option<SongId> {
        if self.naming() { None } else { self.songs.get(self.at).copied() }
    }

    fn can_load(&self) -> bool {
        matches!(self.source, Source::Reading { .. } | Source::Ready { .. })
    }

    /// The right side is open.
    fn pane(&self) -> bool {
        self.info && !self.search
    }

    fn which(&self) -> Which {
        match &self.name {
            _ if self.search => Which::Search,
            Some(name) => Which::Behind(self.kind, name.clone()),
            None => Which::Kind(self.kind),
        }
    }

    fn order(&self) -> Order {
        let first = Order { by: if self.search { None } else { self.kind.by() }, down: false };
        self.orders.get(&self.which()).copied().unwrap_or(first)
    }

    /// What stands in a row, to find it again.
    fn kept(&self, at: usize) -> Option<Kept> {
        let chosen = if self.naming() {
            Chosen::Name(NameOf::at(self.names(), self.kind, at)?)
        } else {
            let id = *self.songs.get(at)?;
            Chosen::Song(SongOf::new(Some(id), self.reading, self.all.song(id)?))
        };
        Some(Kept { chosen, row: at.saturating_sub(self.top), at, reading: self.reading })
    }

    fn find(&self, kept: &Kept) -> Option<usize> {
        kept.find(self.names(), &self.songs, &self.all, self.reading)
    }

    /// Remembers the place of this list.
    fn keep(&mut self) {
        self.before = None;
        if let Some(kept) = self.kept(self.at) {
            self.places.insert(self.which(), kept);
        }
    }

    // Making the list

    /// What the deck did since the last time.
    fn look(&mut self, scene: &Scene) {
        let Some(on) = &scene.deck.on else { return };
        let another = self.history.see(on.load, on.id, &on.song, &self.all, self.reading);
        // Two lists follow what is on the deck.
        if another && !self.search && matches!(self.kind, Kind::History | Kind::Matching) {
            self.remember();
            self.stale = true;
            self.with = scene.master_key().zip(scene.master_bpm());
        }
    }

    fn catch_up(&mut self, scene: &Scene) {
        self.look(scene);
        if self.stale {
            self.again(scene);
        }
    }

    /// The songs of the list, in order.
    fn make(&mut self, scene: &Scene) {
        self.stale = false;
        self.line = self.name.as_ref().and_then(|name| name.find(self.names()));
        if self.name.is_some() && self.line.is_none() && matches!(self.source, Source::Ready { .. }) && self.fits {
            // Everything was read, and nobody has this name any more.
            self.name = None;
        }
        let Order { by, down } = self.order();
        let all = self.all.clone();
        self.songs = if self.search {
            self.next = all.next(&self.text);
            if self.text.trim().is_empty() { Vec::new() } else { all.list(What::Found(&self.text), by, down) }
        } else {
            match (self.kind, self.kind.group(), self.line) {
                (_, Some(group), Some(name)) => all.list(What::Behind { group, name }, by, down),
                (_, Some(_), None) => Vec::new(),
                (Kind::Matching, ..) => match self.with {
                    Some((key, bpm)) => all.list(What::Matching { key: Some(key), bpm }, by, down),
                    None => Vec::new(),
                },
                (Kind::History, ..) => all.list(What::These(&self.history.ids), by, down),
                _ => all.list(What::All, by, down),
            }
        };
        // The track on the deck goes well with itself, and nobody wants to be told.
        if !self.search && self.kind == Kind::Matching && scene.master() {
            let own = scene.deck.on.as_ref().and_then(|on| on.id);
            self.songs.retain(|id| Some(*id) != own);
        }
    }

    /// Makes the list after a touch or a button, where it was the last time (rule L5).
    fn refresh(&mut self, scene: &Scene) {
        (self.held, self.load, self.before) = (None, None, None);
        // A finger that came down on a row of the last list means nothing in this one.
        self.down.take_if(|down| matches!(down.on, Press::Row(_) | Press::Here));
        // What stands on the glass until the next picture belongs to the last list.
        self.keys.clear();
        self.with = scene.master_key().zip(scene.master_bpm());
        self.make(scene);
        match self.places.get(&self.which()).and_then(|kept| Some((self.find(kept)?, kept.row))) {
            Some((at, row)) => self.stand(at, row),
            None => self.begin(scene),
        }
        self.look_inside();
    }

    /// The first place in a list: at what plays, when it is there (rule L12).
    fn begin(&mut self, scene: &Scene) {
        let now = match self.kind {
            _ if !self.naming() => None,
            Kind::Bpm => scene.master_bpm().map(whole_bpm),
            Kind::Key => scene.master_key().map(|key| parts::key_text(Some(key))),
            _ => None,
        };
        if let Some(at) = self.nearest(scene) {
            return self.stand(at, ABOVE_NOW);
        }
        match now.and_then(|now| self.names().iter().position(|name| name.words == now)) {
            Some(at) => self.stand(at, ABOVE_NOW),
            None => self.stand(0, 0),
        }
    }

    /// In Matching, the song with the tempo that is closest to what plays (rule L12).
    fn nearest(&self, scene: &Scene) -> Option<usize> {
        if self.search || self.kind != Kind::Matching || !matches!(self.order().by, None | Some(By::Bpm)) {
            return None;
        }
        let now = scene.master_bpm()?;
        let far = |id: &SongId| self.all.song(*id).and_then(|song| song.bpm).map(|bpm| (bpm - now).abs());
        let songs = self.songs.iter().enumerate().filter_map(|(at, id)| Some((at, far(id)?)));
        songs.min_by(|a, b| a.1.total_cmp(&b.1)).map(|(at, _)| at)
    }

    /// Makes the list again because there are other songs. The chosen one stays chosen and in its row (rule L4).
    fn again(&mut self, scene: &Scene) {
        let (old, before, many, named) = (self.top, self.before.take(), self.many(), self.name.is_some());
        self.make(scene);
        if named != self.name.is_some() {
            self.refresh(scene);
            return;
        }
        // The place from before the stick was pulled out counts as long as nobody chose another one (rule N4).
        let last = self.places.get(&self.which()).filter(|kept| kept.reading != self.reading);
        let found = [last, before.as_ref()].into_iter().flatten().find_map(|kept| Some((self.find(kept)?, kept.row)));
        match found {
            Some((at, row)) => self.stand(at, row),
            None if before.is_none() || many == 0 => self.begin(scene),
            None => {
                // The chosen song is gone. A hold must not load the one that takes its place.
                (self.held, self.load) = (None, None);
                self.stand(self.at, self.at.saturating_sub(old));
            }
        }
        if let Some(down) = &mut self.down {
            down.top = (down.top + self.top).saturating_sub(old);
        }
        self.look_inside();
    }

    /// Chooses line `at`, in this row of the screen.
    fn stand(&mut self, at: usize, row: usize) {
        self.at = at.min(self.many().saturating_sub(1));
        self.top = self.at.saturating_sub(row);
        self.settle(0);
    }

    /// Moves the first row, only when it must, so that the chosen one is in sight with `around` rows on each side.
    fn settle(&mut self, around: usize) {
        let (rows, many) = (self.rows(), self.many());
        let around = around.min((rows - 1) / 2);
        let least = (self.at + around + 1).saturating_sub(rows);
        let most = self.at.saturating_sub(around);
        self.top = self.top.clamp(least.min(most), most).min(many.saturating_sub(rows));
    }

    /// What the right side shows for a name.
    fn look_inside(&mut self) {
        let (at, by) = (self.at, self.kind.by());
        self.inside = match self.kind.group() {
            Some(group) if self.naming() && self.pane() => {
                let mut songs = self.all.list(What::Behind { group, name: at }, by, false);
                songs.truncate(draw::INSIDE);
                songs
            }
            _ => Vec::new(),
        };
    }

    // What the hands do

    fn sort_by(&mut self, scene: &Scene, by: By) {
        if self.naming() {
            return;
        }
        let now = self.order();
        let which = self.which();
        if now.by == Some(by) && now.down && (self.search || self.kind.by().is_none()) {
            // The third touch gives a list with an order of its own that order back.
            self.orders.remove(&which);
        } else {
            self.orders.insert(which.clone(), Order { by: Some(by), down: now.by == Some(by) && !now.down });
        }
        // As on the prototype, another order begins at its first song.
        self.places.remove(&which);
        self.refresh(scene);
    }

    fn open_name(&mut self, scene: &Scene) {
        let Some(name) = NameOf::at(self.names(), self.kind, self.at) else { return };
        self.keep();
        self.name = Some(name);
        self.entered = Some(scene.now);
        self.refresh(scene);
    }

    fn back(&mut self, scene: &Scene) -> Go {
        if self.question.is_some() {
            self.answer(scene, false);
            return Go::Stay;
        }
        if self.search || self.name.is_none() {
            return Go::Wave;
        }
        self.keep();
        self.name = None;
        self.refresh(scene);
        Go::Stay
    }

    fn push(&mut self, scene: &Scene, wishes: &mut Vec<Wish>) -> Go {
        if let Some(question) = self.question {
            return self.answered(scene, question.load, wishes);
        }
        self.held = (!within(self.entered, scene.now, BOUNCE)).then_some(scene.now);
        Go::Stay
    }

    /// The knob or the finger lets go of `Load`. While a track plays, a push only says that it needs a hold.
    fn release(&mut self, scene: &Scene, wishes: &mut Vec<Wish>) -> Go {
        let long = self.held_for(scene);
        if self.held.take().is_none() || self.question.is_some() {
            return Go::Stay;
        }
        if self.naming() {
            self.open_name(scene);
            return Go::Stay;
        }
        match long {
            // No picture was made in between.
            Some(long) if long >= HOLD => self.ask(scene),
            Some(_) => self.asked = Some(scene.now),
            None => return self.load_chosen(wishes),
        }
        Go::Stay
    }

    fn load_chosen(&mut self, wishes: &mut Vec<Wish>) -> Go {
        match self.song() {
            Some(song) => self.load(song, wishes),
            None => Go::Stay,
        }
    }

    fn load(&mut self, song: SongId, wishes: &mut Vec<Wish>) -> Go {
        if !self.can_load() || self.all.song(song).is_none() {
            return Go::Stay;
        }
        self.let_go();
        self.keep();
        // The next search begins empty (rule S6).
        self.text.clear();
        self.places.remove(&Which::Search);
        wishes.push(Wish::Load(song));
        Go::Wave
    }

    fn ask(&mut self, scene: &Scene) {
        (self.held, self.load, self.down) = (None, None, None);
        self.question = self.song().map(|song| Question { song, asked: scene.now, load: true });
    }

    /// Closes the question. Says whether it did: the end of the hold, or a contact that bounces, is no answer (rule Q4).
    fn answer(&mut self, scene: &Scene, load: bool) -> Option<SongId> {
        let question = self.question.filter(|q| scene.now.saturating_sub(q.asked) >= BOUNCE)?;
        self.question = None;
        self.keys.clear();
        load.then_some(question.song)
    }

    fn answered(&mut self, scene: &Scene, load: bool, wishes: &mut Vec<Wish>) -> Go {
        match self.answer(scene, load) {
            Some(song) => self.load(song, wishes),
            None => Go::Stay,
        }
    }

    fn turn(&mut self, scene: &Scene, steps: i32, rate: f32) {
        if let Some(question) = &mut self.question {
            if steps != 0 {
                question.load = steps > 0;
            }
            return;
        }
        (self.held, self.load) = (None, None);
        let many = self.many();
        if many == 0 || steps == 0 {
            return;
        }
        let far = reach(rate, many);
        let by = steps.unsigned_abs() as usize * far;
        self.at = if steps > 0 { self.at.saturating_add(by).min(many - 1) } else { self.at.saturating_sub(by) };
        if far > 1
            && let Some(letter) = self.letter_here(scene)
        {
            self.letter = Some((letter, scene.now));
        }
        self.settle(AROUND);
        self.keep();
        self.look_inside();
    }

    /// The big letter for the chosen row, in a list that is sorted by something.
    fn letter_here(&self, scene: &Scene) -> Option<String> {
        if self.naming() {
            let name = self.names().get(self.at)?;
            // Songs without an artist stand last, under a name of our own.
            let own = self.at + 1 == self.names().len() && name.words == "No artist";
            return (self.kind == Kind::Artist && !own)
                .then(|| name.words.chars().next())
                .flatten()
                .map(|c| c.to_uppercase().collect());
        }
        Some(self.all.letter(self.song()?, self.order().by?, scene.today)).filter(|letter| !letter.is_empty())
    }

    fn write(&mut self, scene: &Scene, change: impl FnOnce(&mut String)) {
        change(&mut self.text);
        self.places.remove(&Which::Search);
        self.refresh(scene);
    }

    fn delete(&mut self, scene: &Scene) {
        self.write(scene, |text| {
            text.pop();
        });
    }

    fn finger_down(&mut self, scene: &Scene, x: f32, y: f32, wishes: &mut Vec<Wish>) -> Go {
        self.held = None;
        self.down = None;
        let Some(on) = self.keys.at(x, y) else { return Go::Stay };
        // The question can be newer than the keys of the last picture.
        if self.question.is_some() && !matches!(on, Press::Answer(_) | Press::Beside | Press::Nothing) {
            return Go::Stay;
        }
        let row = match on {
            Press::Row(row) => self.kept(self.top + row),
            _ => None,
        };
        self.down = Some(Down { on, since: scene.now, y, top: self.top, pulls: false, row });
        match on {
            Press::Row(_) | Press::Here | Press::Nothing => {}
            Press::Back => return self.back(scene),
            Press::Strip => return Go::Wave,
            Press::Open => wishes.push(Wish::Open),
            Press::Answer(load) => return self.answered(scene, load, wishes),
            Press::Beside => return self.answered(scene, false, wishes),
            Press::Load => self.held = Some(scene.now),
            Press::Preview => self.preview = !self.preview,
            Press::Info => {
                self.info = !self.info;
                self.load = None;
                self.look_inside();
            }
            Press::Kind(kind) => {
                (self.kind, self.name) = (kind, None);
                self.entered = Some(scene.now);
                self.refresh(scene);
            }
            Press::Head(by) => self.sort_by(scene, by),
            Press::Type(letter) => self.write(scene, |text| text.push(letter)),
            Press::Delete => {
                self.delete(scene);
                self.erase = Some(scene.now + ERASE_FIRST);
            }
        }
        Go::Stay
    }

    /// A finger that moves pulls the list. The chosen row stays in sight, because the knob loads it (rule L6).
    fn pull(&mut self, y: f32) {
        let (rows, many) = (self.rows(), self.many());
        let Some(down) = &mut self.down else { return };
        let far = y - down.y;
        if !matches!(down.on, Press::Row(_) | Press::Here) || !far.is_finite() || !down.pulls && far.abs() < PULL {
            return;
        }
        down.pulls = true;
        let by = (f64::from(far) / f64::from(draw::list_high(self.search) / rows as f32)).round() as i64;
        let top = (down.top as i64).saturating_sub(by).clamp(0, many.saturating_sub(rows) as i64) as usize;
        self.load = None;
        if top != self.top {
            self.top = top;
            self.at = self.at.clamp(top, top + rows - 1).min(many.saturating_sub(1));
            self.keep();
            self.look_inside();
        }
    }

    fn finger_up(&mut self, scene: &Scene, wishes: &mut Vec<Wish>) -> Go {
        self.erase = None;
        let Some(down) = self.down.take() else { return Go::Stay };
        match down.on {
            Press::Load => return self.release(scene, wishes),
            Press::Row(_) if !down.pulls => {
                if let Some(at) = down.row.and_then(|row| self.find(&row)) {
                    self.touch_row(scene, at);
                }
            }
            Press::Here if !down.pulls => {
                let ready = self.load.is_some_and(|since| down.since.saturating_sub(since) >= READY);
                if ready && scene.playing() {
                    self.ask(scene);
                } else if ready {
                    return self.load_chosen(wishes);
                }
            }
            _ => {}
        }
        Go::Stay
    }

    fn touch_row(&mut self, scene: &Scene, at: usize) {
        if at != self.at {
            self.at = at;
            self.load = None;
            self.settle(0);
            self.keep();
            self.look_inside();
        } else if self.naming() {
            self.open_name(scene);
        } else if self.load.is_none() && self.can_load() && !self.pane() {
            // With the right side open, the key stands there.
            self.load = Some(scene.now);
        }
    }
}
