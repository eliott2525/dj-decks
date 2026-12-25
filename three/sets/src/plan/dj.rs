//! The DJ: looks at how everything stands, and decides what to do in the next seconds. Then the seconds go by, and
//! something may break in them. A person needs 1 to 3 s to notice that, drops everything else, and looks again.
//!
//! `moves.rs` has what a DJ does while all is well, and `rescue.rs` what is left to do when it isn't.

use super::chunk::{Act, Chunk, Moment, Ready};
use super::moves::Fun;
use super::trouble::{Fate, part};
use super::world::{Deck, World, other, place};
use super::{Do, Failure, Life, Plan, Song, Step, Trouble, Turn, What, Who};
use crate::dice::Dice;
use mixer_core::{Channel, Control};

/// A script of `deck-play` can load 20 other songs. The first one counts here too.
const MOST_SONGS: usize = 20;
/// A song that has not been read for so long may miss its end when the stick goes.
const READING: f64 = 8.0;

pub struct Dj {
    pub dice: Dice,
    pub fate: Fate,
    pub seconds: f64,
    /// Short sets have short songs, so that something happens in them.
    pub pace: f64,
    /// Beats per minute that the set has now.
    pub bpm: f64,
    /// The slowest and the fastest that this DJ plays.
    pub range: (f64, f64),
    pub world: World,
    pub songs: Vec<Song>,
    /// Songs that were loaded by mistake, or lost before the room heard them.
    pub waiting: [Vec<usize>; 2],
    pub ready: [Ready; 2],
    pub main: Option<Channel>,
    pub blend: Option<(Channel, Channel)>,
    /// This deck is in a loop on purpose, until the next song is ready.
    pub holding: Option<Channel>,
    /// When the next song should begin.
    pub leave: f64,
    pub opened: bool,
    /// From when on the last song fades out.
    pub fading: f64,
    /// The DJ knows from this moment on that the player can be used, its stick, and the mixer.
    pub player_back: [f64; 2],
    pub stick_back: [f64; 2],
    pub mixer_back: f64,
    /// The song that a crash took away, and at which beat it was.
    pub lost: [Option<(usize, f64)>; 2],
    /// When a player program starts again, and with which song.
    restart: [Option<(f64, usize)>; 2],
    /// How much this DJ does with the song that plays now, and what came last.
    pub mood: f64,
    pub last_fun: [Option<Fun>; 2],
    pub lives: [Vec<Life>; 2],
    turns: Vec<Turn>,
    failures: Vec<Failure>,
    diary: Vec<(f64, String)>,
}

pub fn name(on: Channel) -> &'static str {
    if on == Channel::A { "A" } else { "B" }
}

impl Dj {
    pub fn play(seed: u64, minutes: f64, trouble: Trouble) -> Plan {
        let mut dice = Dice::of(seed, "dj");
        let seconds = (minutes * 60.0).max(30.0);
        let range = *dice.one_of(&[(118.0, 126.0), (120.0, 130.0), (128.0, 138.0), (100.0, 116.0), (168.0, 176.0)]);
        let bpm = dice.between(range.0, (range.0 + range.1) / 2.0);
        let mut dj = Dj {
            dice,
            fate: Fate::new(seed, seconds, trouble),
            seconds,
            pace: (minutes / 15.0).clamp(0.3, 1.0),
            bpm,
            range,
            world: World::default(),
            songs: Vec::new(),
            waiting: [Vec::new(), Vec::new()],
            ready: [Ready::Loaded; 2],
            main: None,
            blend: None,
            holding: None,
            leave: 0.0,
            opened: false,
            fading: f64::INFINITY,
            player_back: [0.0; 2],
            stick_back: [0.0; 2],
            mixer_back: 0.0,
            lost: [None; 2],
            restart: [None; 2],
            mood: 1.0,
            last_fun: [None; 2],
            lives: [Vec::new(), Vec::new()],
            turns: Vec::new(),
            failures: Vec::new(),
            diary: Vec::new(),
        };
        for on in Channel::ALL {
            let song = dj.new_song(on);
            dj.start_player(0.0, on, song);
        }
        while dj.world.now < seconds {
            let chunk = dj.next();
            dj.happen(chunk);
        }
        dj.finish(seed)
    }

    fn finish(mut self, seed: u64) -> Plan {
        self.diary.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut dice = Dice::of(seed, "clocks");
        // Each clock hangs on a crystal. A cheap one is at most 50 millionths off, warmth and age included, so two of them
        // are at most 100 apart. In five of 16 sets they are as far apart as that. In one of 16 they are 300 apart, which no
        // real part does, but rule 102 of `mixer/SPEC.md` promises it.
        let (most, apart) = match dice.below(16) {
            0 => (150.0, true),
            1..=5 => (50.0, true),
            _ => (50.0, false),
        };
        let ends = *dice.one_of(&[[1.0, -1.0, -1.0], [-1.0, 1.0, 1.0], [1.0, -1.0, 1.0], [-1.0, 1.0, -1.0]]);
        let drifts = std::array::from_fn(|of| {
            let start: f64 = if apart { most * ends[of] } else { dice.between(-40.0, 40.0).round() };
            let mut drift = vec![(0.0, start)];
            for part in 1..=3 {
                let at = (self.seconds * (f64::from(part) + dice.between(-0.3, 0.3)) / 4.0).round();
                if at > drift[drift.len() - 1].0 {
                    // It changes a little when the box gets warm.
                    drift.push((at, (start + dice.between(-15.0, 15.0).round()).clamp(-most, most)));
                }
            }
            drift
        });
        Plan {
            seed,
            seconds: self.seconds,
            songs: self.songs,
            lives: self.lives,
            turns: self.turns,
            failures: self.failures,
            drifts,
            diary: self.diary,
        }
    }

    pub fn new_song(&mut self, on: Channel) -> usize {
        let number = self.songs.len() + 1;
        // Most songs are close to the speed of the set. All of them can be brought to it within 8%, also a bit later.
        let bpm = self.bpm * (1.0 + self.dice.between(-0.03, 0.03) + self.dice.between(-0.02, 0.02));
        let bpm = if self.dice.chance(0.8) { bpm.round() } else { (bpm * 100.0).round() / 100.0 };
        let gap = 60.0 / bpm;
        let first = if self.dice.chance(0.2) { 0.0 } else { (self.dice.between(0.01, 0.9) * 1000.0).round() / 1000.0 };
        let phrases = (self.dice.between(300.0, 420.0) / gap / 32.0).round();
        let seconds = first + phrases * 32.0 * gap + self.dice.between(0.3, 4.0);
        let seconds = (seconds * 100.0).round() / 100.0;
        // No name is a part of another one, because the player finds a song by its words.
        let name = if self.seconds > 14_000.0 { format!("song {number:04}") } else { format!("song {number:02}") };
        self.songs.push(Song { name, seed: self.dice.number(), bpm, first, seconds, on });
        number - 1
    }

    fn start_player(&mut self, at: f64, on: Channel, song: usize) {
        self.lives[place(on)].push(Life { at, until: self.seconds, first: song, steps: Vec::new() });
        self.world.decks[place(on)] = Some(Deck::new(at, song, &self.songs[song]));
        self.ready[place(on)] = Ready::Loaded;
    }

    pub fn say(&mut self, at: f64, words: impl Into<String>) {
        self.diary.push((at, words.into()));
    }

    /// The seconds of this chunk go by.
    fn happen(&mut self, chunk: Chunk) {
        self.world.broken.retain(|f| f.at + f.lasts > self.world.now - 60.0);
        self.fate.look(self.world.now, &chunk, &self.world.broken);
        let mut until = chunk.until.min(self.seconds);
        let loads: Vec<_> = (chunk.acts.iter())
            .filter_map(|(at, act)| if let Act::Press(on, Do::Load(_)) = act { Some((*at, *on)) } else { None })
            .collect();
        let mut acts = chunk.acts;
        acts.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut acts = acts.into_iter().peekable();
        let mut struck = false;
        loop {
            let act = acts.peek().map_or(f64::INFINITY, |act| act.0);
            let failure = self.fate.queue.first().map_or(f64::INFINITY, |f| f.at);
            // The last steps of a set must still fit into it.
            if act.min(failure) >= until.min(self.seconds - 0.002) {
                break;
            }
            if failure <= act {
                let failure = self.fate.queue.remove(0);
                if let Some(noticed) = self.fail(failure, &loads) {
                    // Until then the DJ goes on, or waits when there was nothing more to do.
                    until = if struck { until.min(noticed) } else { noticed };
                    struck = true;
                    self.fate.lost_its_moments();
                }
            } else if let Some((at, act)) = acts.next() {
                // What the DJ thinks is wrong from then on.
                if !(struck && matches!(act, Act::Say(_) | Act::Ready(..))) {
                    self.act(at, act);
                }
            }
        }
        if struck {
            for on in Channel::ALL {
                until = until.max(self.let_go(on, until, false)).min(self.seconds);
            }
        }
        self.go_to(until);
    }

    fn go_to(&mut self, now: f64) {
        for on in Channel::ALL {
            if let Some((at, song)) = self.restart[place(on)].filter(|(at, _)| *at <= now) {
                self.restart[place(on)] = None;
                self.world.go_to(at);
                self.start_player(at, on, song);
                self.say(at, format!("{} is there again, with {}", name(on), self.songs[song].name));
            }
        }
        self.world.go_to(now);
    }

    /// Whether the program runs and gets the buttons.
    fn listens(&self, on: Channel) -> bool {
        self.world.deck(on).is_some() && !self.world.is_broken(self.world.now, |w| w == What::Freeze(Who::Player(on)))
    }

    fn act(&mut self, at: f64, act: Act) {
        self.go_to(at);
        match act {
            Act::Press(on, what) => {
                let gone = matches!(what, Do::Load(_)) && self.world.is_broken(at, |w| w == What::Stick(on));
                // A hand on the wheel must be able to finish before the set is over.
                let late =
                    matches!(what, Do::Scratch(lasts, ..) | Do::Edge(lasts, ..) if at + lasts > self.seconds - 0.05);
                if self.listens(on) && !gone && !late {
                    self.world.press(at, on, what, &self.songs);
                    if let Some(life) = self.lives[place(on)].last_mut() {
                        life.steps.push(Step { at, what });
                    }
                }
            }
            Act::Turn(control, value) => {
                self.world.turn(control, value);
                self.turns.push(Turn { at, control, value });
            }
            Act::Say(words) => self.say(at, words),
            Act::Ready(on, ready) => {
                if self.listens(on) {
                    self.ready[place(on)] = ready;
                }
            }
            Act::Main(on) => {
                self.main = Some(on);
                self.holding = None;
                self.ready[place(on)] = Ready::Nothing;
                let song = self.dice.between(170.0, 290.0) * self.pace;
                // Some songs are played to their end.
                self.leave = if self.dice.chance(0.2) { f64::INFINITY } else { at + song.max(50.0) };
                self.mood = self.dice.between(0.3, 1.3);
                self.bpm = self.world.deck(on).map_or(self.bpm, |d| d.heard_bpm());
            }
            Act::Blend(blend) => self.blend = blend,
            Act::Hold(on) => self.holding = on,
        }
    }

    /// The hand leaves the wheel or its edge at `at`, or a bit later when its turn is over. Says when.
    fn let_go(&mut self, on: Channel, at: f64, at_once: bool) -> f64 {
        let Some(step) = self.lives[place(on)].last_mut().and_then(|life| life.steps.last_mut()) else {
            return at;
        };
        let (Do::Scratch(lasts, ..) | Do::Edge(lasts, ..)) = &mut step.what else {
            return at;
        };
        if step.at + *lasts <= at {
            return at;
        }
        if at_once {
            *lasts = super::chunk::tidy(at - step.at).max(0.001);
        }
        let until = step.at + *lasts;
        if let Some(deck) = &mut self.world.decks[place(on)] {
            deck.let_go_at(until);
        }
        // It broke before the hand had moved at all. A sum of two numbers can be off in its last digit.
        if at_once
            && until > at + 1e-6
            && let Some(life) = self.lives[place(on)].last_mut()
        {
            let never = life.steps.pop().map(|step| step.at);
            self.diary.retain(|(when, words)| Some(*when) != never || !words.starts_with("Scratches"));
        }
        until
    }

    /// Something breaks now. Says when the DJ stops whatever is going on, because of it.
    fn fail(&mut self, mut failure: Failure, loads: &[(f64, Channel)]) -> Option<f64> {
        let at = failure.at;
        self.go_to(at);
        let notices = at + self.dice.between(1.0, 3.0);
        let after = self.dice.between(1.0, 3.0);
        // Whatever was over before the DJ could notice it needs no rescue. The beats may be off, and that can be heard.
        let known = |over: f64| if over <= notices { notices } else { over + after };
        let mut stops = true;
        match failure.what {
            What::Crash(Who::Player(on)) => {
                self.let_go(on, at, true);
                let song = self.world.deck(on).map_or(0, |deck| deck.song);
                self.lost[place(on)] = self.world.deck(on).map(|deck| (deck.song, deck.beat()));
                self.world.decks[place(on)] = None;
                if let Some(life) = self.lives[place(on)].last_mut() {
                    life.until = at;
                }
                let lost = self.ready[place(on)] != Ready::Nothing;
                self.ready[place(on)] = Ready::Nothing;
                let back = at + failure.lasts;
                if back < self.seconds - 1.0 {
                    // Whoever starts it again takes the same song, or already the next one.
                    let same = self.dice.chance(0.65);
                    let next = if same { song } else { self.new_song(on) };
                    if !same && lost {
                        self.waiting[place(on)].push(song);
                    }
                    self.restart[place(on)] = Some((back, next));
                } else {
                    failure.lasts = self.seconds - at;
                }
                self.player_back[place(on)] = back + after;
            }
            What::Freeze(Who::Player(on)) => {
                self.let_go(on, at, true);
                if let Some(deck) = &mut self.world.decks[place(on)] {
                    deck.freeze(at, at + failure.lasts);
                }
                self.player_back[place(on)] = known(at + failure.lasts);
            }
            // Nobody stops for a short crackle.
            What::Cable(_) | What::Freeze(Who::Mixer) | What::CardStalls if failure.lasts < 0.12 => stops = false,
            What::Cable(on) => self.player_back[place(on)] = known(at + failure.lasts),
            What::Crash(Who::Mixer) | What::Freeze(Who::Mixer) | What::Card | What::CardStalls => {}
            What::Stick(on) => {
                self.stick_back[place(on)] = at + failure.lasts + after;
                stops = loads.iter().any(|load| load.1 == on && load.0 > at - READING);
                // The end of this song was never read.
                if self.world.deck(on).is_some_and(|deck| deck.loaded_at > at - READING)
                    && self.ready[place(on)] != Ready::Nothing
                    && at > READING
                {
                    self.ready[place(on)] = Ready::Nothing;
                    if let Some(deck) = self.world.deck(on) {
                        self.waiting[place(on)].push(deck.song);
                    }
                }
            }
            What::Hands | What::Disk | What::Busy => stops = false,
        }
        // Another one of the same kind can't come before this one is over, also when that takes longer now.
        let (what, over) = (failure.what, at + failure.lasts);
        self.fate.queue.retain(|f| part(f.what) != part(what) || f.at > over + 0.02);
        self.diary.push((at, words(&failure)));
        self.failures.push(failure.clone());
        self.world.broken.push(failure);
        if let Some(silent) = self.world.mixer_silent_until(at)
            && silent > at + 0.12
        {
            self.mixer_back = self.mixer_back.max(known(silent));
        }
        stops.then_some(notices)
    }

    pub fn song_name(&self, on: Channel) -> String {
        self.world.deck(on).map_or(String::new(), |deck| self.songs[deck.song].name.clone())
    }

    /// The player runs, the mixer hears it, and the DJ knows it.
    pub fn can_use(&self, on: Channel) -> bool {
        self.world.deck(on).is_some() && self.world.now >= self.player_back[place(on)]
    }

    pub fn can_load(&self, on: Channel) -> bool {
        self.can_use(on) && self.world.now >= self.stick_back[place(on)]
    }

    /// The next seconds of the set.
    fn next(&mut self) -> Chunk {
        let now = self.world.now;
        if !self.opened {
            return self.open();
        }
        if now < self.mixer_back {
            return self.wait_for_the_mixer();
        }
        if let Some(chunk) = self.put_right() {
            return chunk;
        }
        if let Some((from, to)) = self.blend {
            return self.go_on_with(from, to);
        }
        let sounds = |dj: &Dj, on| dj.can_use(on) && dj.world.deck(on).is_some_and(|d| d.sounds());
        let Some(main) = self.main.filter(|main| sounds(self, *main)) else {
            return self.rescue();
        };
        if now > self.seconds - 25.0_f64.min(self.seconds * 0.2) {
            return self.close(main);
        }
        self.with_one_song(main)
    }

    /// One song plays in the room and all is well.
    fn with_one_song(&mut self, main: Channel) -> Chunk {
        let now = self.world.now;
        let next = other(main);
        let left = self.world.deck(main).map_or(0.0, |deck| deck.left());
        let ending = self.seconds - now < 75.0;
        // The set may have become too fast or too slow for the song that waits there.
        let far = |song: usize, bpm: f64| percent(bpm, self.songs[song].bpm).abs() > 7.9;
        if let (Some(deck), Some(room)) = (self.world.deck(next), self.world.deck(main))
            && self.ready[place(next)] != Ready::Nothing
            && far(deck.song, room.heard_bpm())
            && self.can_load(next)
            && self.loaded(next).len() < MOST_SONGS
        {
            self.ready[place(next)] = Ready::Nothing;
        }
        let ready = self.ready[place(next)];
        // Whether the other deck can become the next one at all.
        let helps = self.can_use(next) && (ready != Ready::Nothing || self.can_load(next));
        // So many seconds before the end of the song the next one should begin, and so many before it there must be a loop.
        // Whoever still has to look for the place, or to listen, needs more of them.
        let late = !self.leave.is_finite() && !ending && ready == Ready::Checked;
        let (early, close) = if late { (42.0, 26.0) } else { (64.0, 45.0) };
        let time = self.leave.min(now + left - early) - now;
        if left < close && !(helps && ready == Ready::Checked && !ending && left > close - 5.0) {
            return if left > 12.0 || !self.can_load(main) { self.hold(main) } else { self.next_on_one_deck(main) };
        }
        if !helps {
            // Another one may be back soon.
            return if time < 1.0 && self.can_load(main) && !ending {
                self.next_on_one_deck(main)
            } else {
                self.play_with(main, time.clamp(8.0, 25.0))
            };
        }
        match ready {
            Ready::Nothing => self.load(next),
            Ready::Loaded => self.find_place(main, next),
            Ready::Cued => self.check(main, next),
            Ready::Checked if ending => self.wait((self.seconds - now - 24.0).clamp(0.5, 20.0)),
            Ready::Checked if time > 8.0 => self.play_with(main, time - 4.0),
            Ready::Checked => self.mix(main, next),
        }
    }

    pub fn wait(&mut self, seconds: f64) -> Chunk {
        let mut c = Chunk::new(&self.world);
        c.wait_until(self.world.now + seconds);
        if let Some(main) = self.main {
            c.moment(self.world.now + seconds * self.dice.between(0.1, 0.9), Moment::OnlySong, main);
        }
        c
    }

    /// The songs that this player program has loaded since its start.
    pub fn loaded(&self, on: Channel) -> Vec<usize> {
        let mut songs = Vec::new();
        if let Some(life) = self.lives[place(on)].last() {
            songs.push(life.first);
            for step in &life.steps {
                if let Do::Load(song) = step.what
                    && !songs.contains(&song)
                {
                    songs.push(song);
                }
            }
        }
        songs
    }

    /// The next song for this deck. When its program can't load any other, one that was heard long ago.
    pub fn choose(&mut self, on: Channel) -> usize {
        let loaded = self.loaded(on);
        if loaded.len() >= MOST_SONGS {
            // Not one of the last ones, and one that can be brought to this speed, if there is one.
            let old = &loaded[..loaded.len() - 3];
            let far = |song: usize| percent(self.bpm, self.songs[song].bpm).abs();
            let fits: Vec<usize> = old.iter().copied().filter(|song| far(*song) < 7.0).collect();
            let nearest = old.iter().copied().min_by(|a, b| far(*a).total_cmp(&far(*b))).unwrap_or(0);
            return if fits.is_empty() { nearest } else { fits[self.dice.below(fits.len())] };
        }
        // A song that waits may be too slow or too fast by now.
        let bpm = self.bpm;
        let songs = &self.songs;
        self.waiting[place(on)].retain(|song| (bpm / songs[*song].bpm - 1.0).abs() < 0.07);
        if self.waiting[place(on)].is_empty() || self.dice.chance(0.3) {
            self.new_song(on)
        } else {
            self.waiting[place(on)].remove(0)
        }
    }
}

/// What a person would say about it.
fn words(failure: &Failure) -> String {
    let what = match failure.what {
        What::Crash(Who::Mixer) => "The mixer crashes".into(),
        What::Freeze(Who::Mixer) => "The mixer stands still".into(),
        What::Crash(Who::Player(on)) => format!("Player {} crashes", name(on)),
        What::Freeze(Who::Player(on)) => format!("Player {} stands still", name(on)),
        What::Cable(on) => format!("The cable of {} is out", name(on)),
        What::Card => "The sound card is gone".into(),
        What::CardStalls => "The sound card stops asking".into(),
        What::Hands => "The mixer doesn't hear its knobs".into(),
        What::Stick(on) => format!("The stick of {} is gone", name(on)),
        What::Disk => "The disk for the logs is full".into(),
        What::Busy => "Other programs want all processors".into(),
    };
    format!("!! {what}, {}, for {:.2} s", failure.moment, failure.lasts)
}

/// The tempo that brings a song to this speed, in percent. A slider has places that are close together, but not
/// infinitely many. Over a minute, this one is 0.03 ms off.
pub fn percent(want: f64, bpm: f64) -> f64 {
    ((want / bpm - 1.0) * 100.0 * 10_000.0).round() / 10_000.0
}

/// Everything flat on this channel, but its slider.
pub fn knobs(on: Channel) -> [Control; 5] {
    [Control::Gain(on), Control::Low(on), Control::Mid(on), Control::High(on), Control::Filter(on)]
}
