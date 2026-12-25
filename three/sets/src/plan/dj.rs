//! The DJ: looks at how everything stands, and decides what to do in the next seconds.

use super::chunk::{Act, Chunk, Moment, Ready};
use super::world::{START, World, apart, other, place};
use super::{Do, Failure, Life, Plan, Song, Step, Trouble, Turn};
use crate::dice::Dice;
use mixer_core::{Channel, Control};

/// A real player reads the whole file before it knows the beats.
const BEATS_COME: f64 = 4.0;
/// A script of `deck-play` can load 20 other songs.
const MOST_SONGS: usize = 20;

pub struct Dj {
    pub dice: Dice,
    pub seconds: f64,
    /// Short sets have short songs, so that something happens in them.
    pace: f64,
    /// Beats per minute that the set has now.
    bpm: f64,
    /// The slowest and the fastest that this DJ plays.
    range: (f64, f64),
    pub world: World,
    pub songs: Vec<Song>,
    /// Songs that were loaded by mistake, or prepared and lost.
    pub waiting: [Vec<usize>; 2],
    pub ready: [Ready; 2],
    pub main: Option<Channel>,
    pub blend: Option<(Channel, Channel)>,
    /// When the next song should begin.
    pub leave: f64,
    pub opened: bool,
    pub closed: bool,
    pub lives: [Vec<Life>; 2],
    turns: Vec<Turn>,
    pub failures: Vec<Failure>,
    pub diary: Vec<(f64, String)>,
}

fn name(on: Channel) -> &'static str {
    if on == Channel::A { "A" } else { "B" }
}

impl Dj {
    pub fn play(seed: u64, minutes: f64, _trouble: Trouble) -> Plan {
        let mut dice = Dice::of(seed, "dj");
        let seconds = (minutes * 60.0).max(30.0);
        let range = *dice.one_of(&[(118.0, 126.0), (120.0, 130.0), (128.0, 138.0), (100.0, 116.0), (168.0, 176.0)]);
        let bpm = dice.between(range.0, (range.0 + range.1) / 2.0);
        let mut dj = Dj {
            dice,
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
            leave: 0.0,
            opened: false,
            closed: false,
            lives: [Vec::new(), Vec::new()],
            turns: Vec::new(),
            failures: Vec::new(),
            diary: Vec::new(),
        };
        for on in Channel::ALL {
            let song = dj.new_song(on);
            dj.start_player(0.0, on, song);
        }
        while dj.world.now < seconds && !dj.closed {
            let chunk = dj.next();
            dj.commit(chunk);
        }
        dj.finish(seed)
    }

    fn finish(mut self, seed: u64) -> Plan {
        self.diary.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut dice = Dice::of(seed, "clocks");
        let drifts = std::array::from_fn(|_| {
            // Quartz: some ten millionths off, and it changes a little when the box gets warm.
            let start = dice.between(-60.0, 60.0).round();
            let warm = start + dice.between(-15.0, 15.0).round();
            vec![(0.0, start), (dice.between(300.0, 1500.0).round().min(self.seconds / 2.0), warm)]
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
        let bpm = self.bpm * (1.0 + self.dice.between(-0.035, 0.035) + self.dice.between(-0.025, 0.025));
        let bpm = if self.dice.chance(0.8) { bpm.round() } else { (bpm * 100.0).round() / 100.0 };
        let gap = 60.0 / bpm;
        let first = if self.dice.chance(0.2) { 0.0 } else { (self.dice.between(0.01, 0.9) * 1000.0).round() / 1000.0 };
        let phrases = (self.dice.between(300.0, 420.0) / gap / 32.0).round();
        let seconds = first + phrases * 32.0 * gap + self.dice.between(0.3, 4.0);
        let seconds = (seconds * 100.0).round() / 100.0;
        let name = if self.seconds > 14_000.0 { format!("song {number:04}") } else { format!("song {number:02}") };
        self.songs.push(Song { name, seed: self.dice.number(), bpm, first, seconds, on });
        number - 1
    }

    pub fn start_player(&mut self, at: f64, on: Channel, song: usize) {
        self.lives[place(on)].push(Life { at, until: self.seconds, first: song, steps: Vec::new() });
        self.world.decks[place(on)] = Some(super::world::Deck::new(at, song, &self.songs[song]));
        self.ready[place(on)] = Ready::Loaded;
    }

    /// Everything in the chunk really happens.
    pub fn commit(&mut self, chunk: Chunk) {
        let until = chunk.until.min(self.seconds);
        let mut acts = chunk.acts;
        acts.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (at, act) in acts {
            // The last steps of a set must still fit into it.
            if at < self.seconds - 0.001 {
                self.act(at, act);
            }
        }
        self.world.go_to(until);
    }

    fn act(&mut self, at: f64, act: Act) {
        match act {
            Act::Press(on, what) => {
                self.world.press(at, on, what, &self.songs);
                if let Some(life) = self.lives[place(on)].last_mut() {
                    life.steps.push(Step { at, what });
                }
            }
            Act::Turn(control, value) => {
                self.world.go_to(at);
                self.world.turn(control, value);
                self.turns.push(Turn { at, control, value });
            }
            Act::Say(words) => self.diary.push((at, words)),
            Act::Ready(on, ready) => self.ready[place(on)] = ready,
            Act::Main(on) => {
                self.main = Some(on);
                self.ready[place(on)] = Ready::Nothing;
                let song = self.dice.between(175.0, 300.0) * self.pace;
                self.leave = at + song.max(50.0);
                self.bpm = self.world.deck(on).map_or(self.bpm, |d| d.heard_bpm());
            }
            Act::Blend(blend) => self.blend = blend,
        }
    }

    fn song_name(&self, on: Channel) -> String {
        self.world.deck(on).map_or(String::new(), |deck| self.songs[deck.song].name.clone())
    }

    /// The next seconds of the set.
    pub fn next(&mut self) -> Chunk {
        let now = self.world.now;
        if !self.opened {
            return self.open();
        }
        if now > self.seconds - 25.0_f64.min(self.seconds * 0.2) {
            return self.close();
        }
        let Some(main) = self.main else {
            return self.wait(5.0);
        };
        let next = other(main);
        match self.ready[place(next)] {
            Ready::Nothing => self.load(next),
            Ready::Loaded => self.find_place(next),
            Ready::Cued => self.check(main, next),
            Ready::Checked => {
                let left = self.leave_at(main) - now;
                // No new song just before the end.
                if left > 8.0 || self.seconds - now < 75.0 {
                    self.wait(left.clamp(1.0, 20.0))
                } else {
                    self.mix(main, next)
                }
            }
        }
    }

    /// When the next song has to begin, at the latest 50 s before this one is over.
    fn leave_at(&self, main: Channel) -> f64 {
        let left = self.world.deck(main).map_or(0.0, |deck| deck.left());
        self.leave.min(self.world.now + left - 50.0)
    }

    fn wait(&mut self, seconds: f64) -> Chunk {
        let mut c = Chunk::new(&self.world);
        c.wait_until(self.world.now + seconds);
        c
    }

    fn open(&mut self) -> Chunk {
        let mut c = Chunk::new(&self.world);
        self.opened = true;
        let first = *self.dice.one_of(&Channel::ALL);
        let main = self.dice.between(0.7, 1.0) as f32;
        c.hand(&mut self.dice, 0.3, 0.6, Control::Main, main);
        let phones = self.dice.between(0.4, 0.8) as f32;
        c.hand(&mut self.dice, 1.0, 0.4, Control::Phones, phones);
        c.hand(&mut self.dice, 1.5, 0.5, Control::Slider(first), 1.0);
        let at = 2.0 + self.dice.between(0.3, 1.5);
        let deck = &self.songs[c.then.deck(first).map_or(0, |d| d.song)];
        let tempo = percent(self.bpm, deck.bpm);
        c.press(1.2, first, Do::Tempo(tempo), &self.songs);
        c.press(at, first, Do::Play, &self.songs);
        c.turn(1.3, Control::Tempo, self.bpm as f32);
        c.note(at, Act::Main(first));
        c.say(at, format!("The set begins with {} on {}", self.song_name(first), name(first)));
        c.wait_until(at + 2.0);
        c
    }

    fn close(&mut self) -> Chunk {
        let mut c = Chunk::new(&self.world);
        self.closed = true;
        let lasts = self.dice.between(3.0, 8.0);
        let from = self.seconds - 0.6 - lasts;
        for on in Channel::ALL {
            c.hand(&mut self.dice, from.max(self.world.now), lasts, Control::Slider(on), 0.0);
        }
        c.say(from, "The last song fades out");
        c.wait_until(self.seconds);
        c
    }

    /// The songs that this player program has loaded since its start.
    fn loaded(&self, on: Channel) -> Vec<usize> {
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

    /// The next song for this deck. When its program can't load any other, the one that was heard longest ago.
    fn choose(&mut self, on: Channel) -> usize {
        let loaded = self.loaded(on);
        if loaded.len() >= MOST_SONGS {
            return loaded[self.dice.below(5)];
        }
        self.new_song(on)
    }

    fn load(&mut self, on: Channel) -> Chunk {
        let song = self.choose(on);
        let mut c = Chunk::new(&self.world);
        let at = self.world.now + self.dice.between(1.0, 5.0);
        c.press(at, on, Do::Load(song), &self.songs);
        c.moment(at + 0.15, Moment::Loading, on);
        c.note(at, Act::Ready(on, Ready::Loaded));
        c.say(at, format!("Loads {} on {}", self.songs[song].name, name(on)));
        c.wait_until(at + BEATS_COME);
        c
    }

    /// Presses Cue shortly, so many seconds from `at` on. Says when it is up again.
    fn tap(&mut self, c: &mut Chunk, at: f64, wait: (f64, f64), on: Channel) -> f64 {
        let at = at + self.dice.between(wait.0, wait.1);
        let up = at + self.dice.between(0.07, 0.16);
        c.press(at, on, Do::CueDown, &self.songs);
        c.press(up, on, Do::CueUp, &self.songs);
        up
    }

    /// Finds the first beat, jumps to the place where the song should begin, and sets the cue point there.
    fn find_place(&mut self, on: Channel) -> Chunk {
        let mut c = Chunk::new(&self.world);
        let mut at = self.world.now + self.dice.between(0.3, 1.2);
        self.listen_to(&mut c, at, on);
        let song = self.songs[c.then.deck(on).map_or(0, |d| d.song)].clone();
        let gap = 60.0 / song.bpm;
        c.press(at, on, Do::Tempo(percent(self.bpm, song.bpm)), &self.songs);
        at += self.dice.between(0.3, 0.8);
        c.press(at, on, Do::Play, &self.songs);
        // Pauses close to the first beat. Quantize does the rest.
        let speed = c.then.deck(on).map_or(1.0, |d| d.speed());
        at += START + super::world::HEARD + (song.first + gap * self.dice.between(0.08, 0.35)) / speed;
        c.press(at, on, Do::Play, &self.songs);
        at = self.tap(&mut c, at, (0.25, 0.8), on);
        let begin = *self.dice.one_of(&[0.0, 0.0, 32.0, 32.0, 64.0]);
        if begin > 0.0 {
            at += self.dice.between(0.3, 0.9);
            c.press(at, on, Do::Jump(begin), &self.songs);
            at = self.tap(&mut c, at, (0.3, 1.0), on);
        }
        c.say(at, format!("Sets the cue point of {} at beat {begin}", song.name));
        c.note(at, Act::Ready(on, Ready::Cued));
        c.wait_until(at + 0.3);
        c
    }

    /// Puts this deck in the headphones, and takes the other one out.
    fn listen_to(&mut self, c: &mut Chunk, at: f64, on: Channel) {
        c.turn(at, Control::Cue(on), 1.0);
        c.turn(at + 0.2, Control::Cue(other(on)), 0.0);
    }

    /// Plays the next song in the headphones on the beat of the room, corrects it, and goes back to the cue point.
    fn check(&mut self, main: Channel, on: Channel) -> Chunk {
        let mut c = Chunk::new(&self.world);
        let mut at = self.world.now + self.dice.between(0.5, 1.5);
        self.same_speed(&mut c, at, main, on);
        at = c.then.deck(main).map_or(at, |d| d.next(4.0, at + 1.0));
        let late = self.dice.between(-0.05, 0.05);
        c.press(at - START + late, on, Do::Play, &self.songs);
        c.moment(at + late + 0.3, Moment::InTheHeadphones, on);
        at += self.dice.between(1.5, 3.0);
        at = self.correct(&mut c, at, main, on);
        at += self.dice.between(4.0, 12.0);
        at = self.tap(&mut c, at, (0.0, 0.1), on);
        c.say(at, format!("Has heard {} in the headphones, {:.0} ms off at first", self.song_name(on), late * 1000.0));
        c.note(at, Act::Ready(on, Ready::Checked));
        c.wait_until(at + 0.5);
        c
    }

    /// Gives `on` the speed that `main` has.
    fn same_speed(&mut self, c: &mut Chunk, at: f64, main: Channel, on: Channel) {
        if let (Some(a), Some(b)) = (c.then.deck(main), c.then.deck(on)) {
            let tempo = percent(a.heard_bpm(), b.bpm);
            if b.tempo != tempo {
                c.press(at, on, Do::Tempo(tempo), &self.songs);
            }
        }
    }

    /// Holds a nudge key until the beats of `on` are on those of `main`.
    fn correct(&mut self, c: &mut Chunk, at: f64, main: Channel, on: Channel) -> f64 {
        c.then.go_to(at);
        let (Some(a), Some(b)) = (c.then.deck(main), c.then.deck(on)) else {
            return at;
        };
        let off = apart(a, b) * (1.0 + b.tempo / 100.0);
        if off.abs() < 0.0002 {
            return at;
        }
        let much = self.dice.between(2.0, 6.0).round() * off.signum();
        let until = at + off / (much / 100.0);
        c.press(at, on, Do::Bend(much), &self.songs);
        c.press(until, on, Do::Bend(0.0), &self.songs);
        until
    }

    /// From one song to the next.
    fn mix(&mut self, from: Channel, to: Channel) -> Chunk {
        let mut c = Chunk::new(&self.world);
        let now = self.world.now;
        let Some(deck) = self.world.deck(from).cloned() else {
            return self.wait(1.0);
        };
        let start = deck.next(32.0, now + 2.0);
        self.same_speed(&mut c, now + 0.5, from, to);
        let real = 60.0 / deck.heard_bpm();
        let long = *self.dice.one_of(&[16.0, 32.0, 32.0, 48.0, 64.0]);
        let beat = |number: f64| start + number * real;
        c.hand(&mut self.dice, now + 0.6, 0.5, Control::Low(to), -1.0);
        c.press(start - START, to, Do::Play, &self.songs);
        c.note(start, Act::Blend(Some((from, to))));
        c.moment(start + 0.4, Moment::FirstSecond, to);
        c.say(start, format!("Blends from {} to {} over {long} beats", self.song_name(from), self.song_name(to)));
        c.hand(&mut self.dice, beat(0.0), real * long / 4.0, Control::Slider(to), 1.0);
        c.moment(beat(long / 8.0), Moment::SliderMoves, to);
        c.moment(beat(long / 2.0 - 2.0), Moment::Blend, to);
        // The bass goes over on the first beat of a bar.
        c.hand(&mut self.dice, beat(long / 2.0) - 0.15, 0.3, Control::Low(from), -1.0);
        c.hand(&mut self.dice, beat(long / 2.0) - 0.15, 0.3, Control::Low(to), 0.0);
        c.moment(beat(long / 2.0), Moment::BassSwap, from);
        let end = beat(long);
        c.hand(&mut self.dice, beat(long * 0.7), end - beat(long * 0.7), Control::Slider(from), 0.0);
        c.moment(end + 0.02, Moment::SliderClosed, from);
        c.note(end, Act::Main(to));
        c.note(end, Act::Blend(None));
        let at = self.tap(&mut c, end, (0.4, 2.0), from);
        c.hand(&mut self.dice, at + 0.5, 0.3, Control::Low(from), 0.0);
        c.wait_until(at + 1.5);
        c
    }
}

/// The tempo that brings a song to this speed, in percent. A slider has places that are close together, but not
/// infinitely many. Over a minute, this one is 0.03 ms off.
pub fn percent(want: f64, bpm: f64) -> f64 {
    ((want / bpm - 1.0) * 100.0 * 10_000.0).round() / 10_000.0
}
