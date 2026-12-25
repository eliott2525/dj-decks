//! What a DJ does while all is well.

use super::Do;
use super::chunk::{Act, Chunk, Moment, Ready};
use super::dj::{Dj, knobs, name, percent};
use super::world::{Deck, HEARD, START, apart, other};
use mixer_core::{Channel, Control};

/// A real player reads the whole file before it knows the beats.
const BEATS_COME: f64 = 4.0;

/// How a song goes over into the next one.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Way {
    /// The bass goes over, then the slider.
    Bass,
    Filter,
    Echo,
    Reverb,
    /// The next one is there at once, on the first beat.
    Cut,
    /// The old one stays in a loop that gets shorter.
    Loop,
    /// Back and forth some times.
    HotCuts,
}

/// What to do with the song that plays.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Fun {
    Listen,
    Sweep,
    Roll,
    LoopByHand,
    JumpBack,
    JumpAhead,
    Scratch,
    Bass,
    Knobs,
    Tempo,
    Volumes,
    Echo,
    Reverb,
    KeyLock,
}

impl Dj {
    fn deck(&self, on: Channel) -> Deck {
        // Whoever asks has looked whether it is there.
        self.world.deck(on).cloned().unwrap_or_else(|| Deck::new(self.world.now, 0, &self.songs[0]))
    }

    pub fn open(&mut self) -> Chunk {
        let mut c = Chunk::new(&self.world);
        self.opened = true;
        let first = *self.dice.one_of(&Channel::ALL);
        let main = self.dice.between(0.7, 1.0) as f32;
        c.hand(&mut self.dice, 0.3, 0.6, Control::Main, main);
        let phones = self.dice.between(0.4, 0.8) as f32;
        c.hand(&mut self.dice, 1.0, 0.4, Control::Phones, phones);
        c.hand(&mut self.dice, 1.5, 0.5, Control::Slider(first), 1.0);
        let at = 2.0 + self.dice.between(0.3, 1.5);
        let tempo = percent(self.bpm, self.deck(first).bpm);
        c.press(1.2, first, Do::Tempo(tempo), &self.songs);
        c.turn(1.3, Control::Tempo, self.bpm as f32);
        c.press(at, first, Do::Play, &self.songs);
        c.note(at, Act::Main(first));
        c.moment(self.dice.between(0.2, at + 1.8), Moment::FirstSeconds, first);
        c.say(at, format!("The set begins with {} on {}", self.song_name(first), name(first)));
        c.wait_until(at + 2.0);
        c
    }

    /// The last song fades out. When something breaks meanwhile, this is asked again.
    pub fn close(&mut self, main: Channel) -> Chunk {
        let now = self.world.now;
        let mut c = Chunk::new(&self.world);
        let left = self.seconds - now;
        let lasts = self.dice.between(3.0, 8.0).min(left * 0.6);
        let from = (self.seconds - 0.6 - lasts).max(now);
        // A few seconds before that there may be a last echo.
        if left > 1.2 {
            c.hand(&mut self.dice, from, lasts.min(left - 0.3), Control::Slider(main), 0.0);
        }
        if now < self.fading {
            c.say(from, "The last song fades out");
        }
        self.fading = from;
        c.moment(self.seconds - self.dice.between(0.3, 6.0).min(left), Moment::LastSeconds, main);
        c.wait_until(self.seconds);
        c
    }

    /// Puts the next song on the deck, sometimes a wrong one first.
    pub fn load(&mut self, on: Channel) -> Chunk {
        let mut c = Chunk::new(&self.world);
        let mut at = self.world.now + self.dice.between(1.0, 6.0);
        if self.dice.chance(0.09) && self.loaded(on).len() < 14 {
            let wrong = self.new_song(on);
            c.press(at, on, Do::Load(wrong), &self.songs);
            c.moment(at + self.dice.between(0.0, 0.4), Moment::Loading, on);
            c.say(at, format!("Loads {} on {}: the wrong one", self.songs[wrong].name, name(on)));
            self.waiting[super::world::place(on)].push(wrong);
            at += self.dice.between(0.4, 7.0);
        }
        let song = self.choose(on);
        c.press(at, on, Do::Load(song), &self.songs);
        c.moment(at + self.dice.between(0.0, 0.8), Moment::Loading, on);
        c.note(at, Act::Ready(on, Ready::Loaded));
        c.say(at, format!("Loads {} on {}", self.songs[song].name, name(on)));
        // Most songs play with key lock. Without it, the pitch goes with the speed.
        let lock = !self.dice.chance(0.12);
        if c.then.deck(on).is_some_and(|deck| deck.key_lock != lock) {
            let at = at + self.dice.between(0.8, 2.0);
            c.press(at, on, Do::KeyLock(lock), &self.songs);
            c.say(at, format!("Key lock of {} is {}", name(on), if lock { "on" } else { "off" }));
        }
        c.wait_until(at + 2.2);
        c
    }

    /// Presses Cue shortly, so many seconds from `at` on. Says when it is up again.
    pub fn tap(&mut self, c: &mut Chunk, at: f64, wait: (f64, f64), on: Channel) -> f64 {
        let at = at + self.dice.between(wait.0, wait.1);
        let up = at + self.dice.between(0.07, 0.16);
        c.press(at, on, Do::CueDown, &self.songs);
        c.press(up, on, Do::CueUp, &self.songs);
        up
    }

    /// Puts this deck in the headphones, and takes the other one out.
    fn listen_to(&mut self, c: &mut Chunk, at: f64, on: Channel) {
        c.turn(at, Control::Cue(on), 1.0);
        if !self.dice.chance(0.1) {
            c.turn(at + self.dice.between(0.1, 0.4), Control::Cue(other(on)), 0.0);
        }
        // How much of the room is in the headphones too.
        if self.dice.chance(0.5) {
            let blend = if self.dice.chance(0.3) { 0.0 } else { self.dice.between(0.05, 0.6) as f32 };
            c.hand(&mut self.dice, at + 0.4, 0.4, Control::Blend, blend);
        }
    }

    /// Finds the first beat, jumps to the place where the song should begin, and sets the cue point there.
    pub fn find_place(&mut self, main: Channel, on: Channel) -> Chunk {
        let mut c = Chunk::new(&self.world);
        let deck = self.deck(on);
        let mut at = (self.world.now + self.dice.between(0.3, 1.2)).max(deck.loaded_at + BEATS_COME);
        self.listen_to(&mut c, at, on);
        // The slider is set by the number on the screen, which is not always exact.
        let mut tempo = percent(self.deck(main).heard_bpm(), deck.bpm);
        if self.dice.chance(0.3) {
            tempo = ((tempo + self.dice.between(-0.4, 0.4)) * 100.0).round() / 100.0;
        }
        let tempo = tempo.clamp(-8.0, 8.0);
        let steps = 1 + self.dice.below(6);
        for step in 1..=steps {
            let part = step as f64 / steps as f64;
            let tempo = deck.tempo + (tempo - deck.tempo) * part;
            let tempo = if step == steps { tempo } else { (tempo * 100.0).round() / 100.0 };
            c.press(at, on, Do::Tempo(tempo), &self.songs);
            at += self.dice.between(0.05, 0.2);
        }
        let gap = deck.gap();
        let start = *self.dice.one_of(&[0.0, 0.0, 0.0, 32.0, 32.0, 64.0]);
        at += self.dice.between(0.2, 0.8);
        c.press(at, on, Do::Play, &self.songs);
        let speed = c.then.deck(on).map_or(1.0, |d| d.speed());
        let mut here = 0.0;
        if self.dice.chance(0.45) {
            // Looks around in the song first, and hears where things are.
            at += (deck.first + gap * self.dice.between(3.0, 9.0)) / speed;
            for _ in 0..2 + self.dice.below(4) {
                let way = *self.dice.one_of(&[16.0, 32.0, 64.0, 64.0, -16.0, -32.0]);
                c.press(at, on, Do::Jump(way), &self.songs);
                at += self.dice.between(0.3, 3.0);
            }
            // Pauses close to a beat.
            let beat = c.then.deck(on).map_or(at, |d| d.next(1.0, at));
            at = beat + HEARD + gap * self.dice.between(0.05, 0.3) / speed;
            here = c.then.deck(on).map_or(0.0, |d| (d.beat() + (beat - d.now()) * speed / gap).round());
        } else {
            // Pauses just after the first beat. Quantize does the rest.
            at += START + HEARD + (deck.first + gap * self.dice.between(0.08, 0.35)) / speed;
        }
        c.press(at, on, Do::Play, &self.songs);
        at = self.tap(&mut c, at, (0.25, 0.8), on);
        // From this beat to the one where the song should begin, with the buttons that a player has.
        let mut way: f64 = start - here;
        if way != 0.0 {
            while way.abs() >= 1.0 {
                let size = 2.0_f64.powf(way.abs().log2().floor()).min(64.0) * way.signum();
                at += self.dice.between(0.15, 0.5);
                c.press(at, on, Do::Jump(size), &self.songs);
                way -= size;
            }
            at = self.tap(&mut c, at, (0.3, 1.0), on);
        }
        // Holds Cue to hear whether it is the right place.
        if self.dice.chance(0.5) {
            at += self.dice.between(0.2, 0.6);
            c.press(at, on, Do::CueDown, &self.songs);
            at += self.dice.between(0.3, 2.0);
            c.press(at, on, Do::CueUp, &self.songs);
        }
        c.say(at, format!("Sets the cue point of {} at beat {start}", self.song_name(on)));
        c.note(at, Act::Ready(on, Ready::Cued));
        c.wait_until(at + 0.3);
        c
    }

    /// Plays the next song in the headphones on the beat of the room, corrects it, and goes back to the cue point.
    pub fn check(&mut self, main: Channel, on: Channel) -> Chunk {
        let mut c = Chunk::new(&self.world);
        let real = 60.0 / self.deck(main).heard_bpm();
        self.listen_to(&mut c, self.world.now + 0.1, on);
        if self.dice.chance(0.4) {
            // Some songs are recorded louder than others.
            let gain = self.dice.between(-0.25, 0.25) as f32;
            self.knob(&mut c, self.world.now + 0.9, (0.3, 1.0), Control::Gain(on), gain);
        }
        let ready = self.world.now + self.dice.between(1.0, 2.0);
        let beat = self.deck(main).next(4.0, ready);
        let late = self.dice.between(-0.06, 0.06);
        let mut at = beat - START + late;
        c.press(at, on, Do::Play, &self.songs);
        if self.dice.chance(0.08) {
            // The wrong button. Nobody but the DJ hears it.
            let wrong = at + self.dice.between(1.0, 4.0);
            c.say(wrong, format!("Presses Cue on {} by mistake, only in the headphones", name(on)));
            let up = self.tap(&mut c, wrong, (0.0, 0.1), on);
            at = self.deck(main).next(4.0, up + 0.5) - START;
            c.press(at, on, Do::Play, &self.songs);
        }
        c.moment(at + self.dice.between(0.0, 3.0), Moment::InTheHeadphones, on);
        // A scratch at the first beat, as DJs do to find the kick.
        if self.dice.chance(0.12) || self.fate.wants(Moment::Scratch) && self.dice.chance(0.3) {
            at += self.dice.between(0.6, 1.5);
            let times = self.dice.between(1.5, 5.0).round();
            let lasts = self.dice.between(1.0, 3.0).round() * 2.0 / times;
            c.press(at, on, Do::Scratch(lasts, self.dice.between(40.0, 250.0).round(), times), &self.songs);
            at += lasts + 0.1;
        }
        // Hears it for some beats before it is clear in which direction it is off.
        at += self.dice.between(2.0, 6.0) * real;
        self.same_speed(&mut c, at, main, on);
        at = self.correct(&mut c, at + 0.1, main, on);
        at += self.dice.between(6.0, 28.0) * real;
        at = self.tap(&mut c, at, (0.0, 0.1), on);
        c.say(at, format!("Has heard {} in the headphones, {:.0} ms off at first", self.song_name(on), late * 1000.0));
        c.note(at, Act::Ready(on, Ready::Checked));
        c.wait_until(at + 0.5);
        c
    }

    /// Gives `on` the speed that `main` has.
    fn same_speed(&mut self, c: &mut Chunk, at: f64, main: Channel, on: Channel) {
        if let (Some(a), Some(b)) = (c.then.deck(main), c.then.deck(on)) {
            let tempo = percent(a.heard_bpm(), b.bpm).clamp(-8.0, 8.0);
            if b.tempo != tempo {
                c.press(at, on, Do::Tempo(tempo), &self.songs);
            }
        }
    }

    /// Brings the beats of `on` to those of `main`, with a nudge key or the edge of the wheel. Says when that is done.
    pub fn correct(&mut self, c: &mut Chunk, at: f64, main: Channel, on: Channel) -> f64 {
        c.then.go_to(at);
        let (Some(a), Some(b)) = (c.then.deck(main), c.then.deck(on)) else {
            return at;
        };
        let off = apart(a, b) * (1.0 + b.tempo / 100.0);
        if off.abs() < 0.0002 {
            return at;
        }
        if (0.004..0.08).contains(&off) && self.dice.chance(0.4) {
            // Half a turn of the hand there, and it stays there. The edge can't move the track faster than half its speed.
            let lasts = self.dice.between(0.6, 1.0);
            let width = (off * 1e6).round() / 1e3;
            c.press(at, on, Do::Edge(lasts, width, 0.5 / lasts), &self.songs);
            return at + lasts + 0.02;
        }
        // A small distance needs a slow key, or it would be too short to press.
        let most: f64 = if off.abs() < 0.02 { 2.0 } else { 6.0 };
        let much = self.dice.between(1.0, most).round() * off.signum();
        let much = if off.abs() > 0.15 { 12.0 * off.signum() } else { much };
        let until = at + off / (much / 100.0);
        c.press(at, on, Do::Bend(much), &self.songs);
        c.press(until, on, Do::Bend(0.0), &self.songs);
        until
    }

    /// Moves a knob, and says how long that took.
    fn knob(&mut self, c: &mut Chunk, at: f64, quick: (f64, f64), control: Control, to: f32) -> f64 {
        let lasts = self.dice.between(quick.0, quick.1);
        c.hand(&mut self.dice, at, lasts, control, to);
        at + lasts
    }

    /// All knobs of this channel but its gain to the middle, one after the other, and its effects off.
    pub fn flat(&mut self, c: &mut Chunk, mut at: f64, on: Channel) -> f64 {
        for control in [Control::Echo(on), Control::Reverb(on)] {
            c.turn(at, control, 0.0);
        }
        for control in knobs(on) {
            if c.then.knob(control) != 0.0 && control != Control::Gain(on) {
                at = self.knob(c, at, (0.08, 0.3), control, 0.0) + 0.05;
            }
        }
        at
    }

    /// From one song to the next.
    pub fn mix(&mut self, from: Channel, to: Channel) -> Chunk {
        let mut c = Chunk::new(&self.world);
        let now = self.world.now;
        let deck = self.deck(from);
        let real = 60.0 / deck.heard_bpm();
        let phrase = if self.pace < 0.8 { 16.0 } else { 32.0 };
        let start = deck.next(phrase, now + 1.6);
        let beat = |number: f64| start + number * real;
        let room = if deck.looping.is_some() { 1000.0 } else { deck.left() / real - (start - now) / real - 12.0 };
        let ways = [
            Way::Bass,
            Way::Bass,
            Way::Bass,
            Way::Bass,
            Way::Filter,
            Way::Echo,
            Way::Reverb,
            Way::Cut,
            Way::Loop,
            Way::HotCuts,
        ];
        let mut way = *self.dice.one_of(&ways);
        if self.fate.wants(Moment::EchoTail) && self.dice.chance(0.3) {
            way = Way::Echo;
        }
        let long = *self.dice.one_of(&[16.0, 32.0, 32.0, 48.0, 64.0]);
        let long = if self.pace < 0.8 { long / 2.0_f64 } else { long }.max(16.0).min((room / 16.0).floor() * 16.0);
        if long < 16.0 {
            return self.hold(from);
        }
        self.flat(&mut c, now + 0.05, to);
        self.same_speed(&mut c, now + 0.5, from, to);
        c.turn(now + 0.6, Control::Tempo, deck.heard_bpm() as f32);
        let words = match way {
            Way::Bass => "the bass goes over",
            Way::Filter => "the filter takes the old one away",
            Way::Echo => "the old one ends in an echo",
            Way::Reverb => "the old one ends in the reverb",
            Way::Cut => "with one cut",
            Way::Loop => "the old one in a loop",
            Way::HotCuts => "back and forth with cuts",
        };
        c.say(
            start,
            format!("Blends from {} to {} over {long} beats: {words}", self.song_name(from), self.song_name(to)),
        );
        // Sometimes Play comes a little early or late, and the next beats put it right while nobody else hears it.
        let quiet = matches!(way, Way::Cut | Way::HotCuts);
        let late = if long >= 32.0 && self.dice.chance(0.3) { self.dice.between(-0.025, 0.025) } else { 0.0 };
        let play = start - START + late;
        c.press(play, to, Do::Play, &self.songs);
        c.moment(play + self.dice.between(0.0, 0.9), Moment::FirstSecond, to);
        c.note(start, Act::Blend(Some((from, to))));
        let mut up = 0.0;
        if late != 0.0 {
            let right = self.correct(&mut c, beat(1.0), from, to);
            // The slider stays down until then.
            up = ((right - start) / real / 4.0).ceil() * 4.0;
        }
        let mut end = beat(long);
        if !quiet {
            self.knob(&mut c, now + 0.8, (0.2, 0.5), Control::Low(to), -1.0);
            // The next one comes in, slowly or with a quick hand.
            let slow = real * (long * 0.25).min(long * 0.42 - up);
            let lasts = if self.dice.chance(0.3) { self.dice.between(0.1, 0.6) } else { slow };
            c.hand(&mut self.dice, beat(up), lasts, Control::Slider(to), 1.0);
            c.moment(beat(up) + lasts * self.dice.between(0.3, 0.8), Moment::SliderMoves, to);
            c.moment(beat(long * self.dice.between(0.3, 0.6)), Moment::Blend, to);
            // The bass goes over on the first beat of a bar.
            let slow = long >= 32.0 && self.dice.chance(0.3);
            let lasts = if slow { 4.0 * real } else { self.dice.between(0.06, 0.35) };
            let swap = beat(long / 2.0);
            c.hand(&mut self.dice, swap - lasts / 2.0, lasts, Control::Low(from), -1.0);
            c.hand(&mut self.dice, swap - lasts / 2.0, lasts, Control::Low(to), 0.0);
            c.moment(swap, Moment::BassSwap, from);
        }
        let mut down = beat(long * 0.7);
        match way {
            Way::Bass => {
                if self.dice.chance(0.4) {
                    let control = if self.dice.chance(0.5) { Control::Mid(from) } else { Control::High(from) };
                    let lasts = long * 0.1 * real;
                    c.hand(&mut self.dice, beat(long * 0.58), lasts, control, -0.5);
                }
            }
            Way::Filter => {
                let to = if self.dice.chance(0.7) { 0.85 } else { -0.85 };
                c.hand(&mut self.dice, beat(long * 0.58), long * 0.3 * real, Control::Filter(from), to);
                down = beat(long * 0.9);
            }
            Way::Echo | Way::Reverb => {
                let (switch, amount) = match way {
                    Way::Echo => (Control::Echo(from), Control::EchoAmount),
                    _ => (Control::Reverb(from), Control::ReverbAmount),
                };
                if way == Way::Echo {
                    c.turn(beat(long * 0.6), Control::EchoBeats, *self.dice.one_of(&[0.25, 0.5, 0.5, 0.75, 1.0]));
                } else {
                    let length = self.dice.between(0.3, 0.8) as f32;
                    self.knob(&mut c, beat(long * 0.6), (0.2, 0.5), Control::ReverbLength, length);
                }
                let much = self.dice.between(0.35, 0.6) as f32;
                self.knob(&mut c, beat(long * 0.6) + 0.6, (0.2, 0.5), amount, much);
                c.turn(end - 4.0 * real, switch, 1.0);
                down = end - self.dice.between(0.05, 0.3);
                c.moment(end + self.dice.between(0.2, 1.5), Moment::EchoTail, from);
                c.turn(end + self.dice.between(2.0, 4.0), switch, 0.0);
            }
            Way::Cut => {
                down = end - self.dice.between(0.03, 0.08);
                c.hand(&mut self.dice, down, end - down, Control::Slider(to), 1.0);
            }
            Way::Loop => {
                // Begins before the bass goes, and gets shorter until the slider is down.
                let press = beat(long * 0.5 - 8.0) + real * self.dice.between(-0.1, 0.2);
                if c.then.deck(from).is_some_and(|d| d.looping.is_none()) {
                    c.press(press, from, Do::Loop(8.0), &self.songs);
                } else {
                    c.press(press, from, Do::LoopHalve, &self.songs);
                }
                let mut last = press;
                for step in 0..self.dice.below(8) {
                    last = end - (8.0 - step as f64) * real + real * self.dice.between(-0.1, 0.1);
                    c.press(last, from, Do::LoopHalve, &self.songs);
                }
                down = end - 4.0 * real;
                let tiny = c.then.deck(from).is_some_and(|d| d.loop_beats().is_some_and(|beats| beats < 0.124));
                let moment = if tiny { Moment::TinyLoop } else { Moment::Loop };
                c.moment((end - self.dice.between(0.1, 1.5) * real).max(last), moment, from);
            }
            Way::HotCuts => {
                let every = *self.dice.one_of(&[1.0, 2.0, 4.0]);
                let first = beat(long / 2.0);
                let cuts = ((long / 2.0 / every) as usize).min(12) | 1;
                let hurts = self.dice.below(cuts);
                for cut in 0..cuts {
                    let at = first + cut as f64 * every * real;
                    let (opens, closes) = if cut % 2 == 0 { (to, from) } else { (from, to) };
                    let lasts = self.dice.between(0.02, 0.06);
                    c.hand(&mut self.dice, at - lasts, lasts, Control::Slider(opens), 1.0);
                    c.hand(&mut self.dice, at - lasts, lasts, Control::Slider(closes), 0.0);
                    if cut == hurts {
                        c.moment(at + self.dice.between(0.0, 0.03), Moment::SliderClosed, closes);
                    }
                    end = at;
                }
                down = end;
            }
        }
        // The usual mistakes: the slider comes down too late, or Cue is pressed before it is down.
        let mistake = self.dice.unit();
        if mistake < 0.05 && !quiet && way != Way::Loop && deck.left() > end - now + 12.0 * real {
            c.say(end, "Forgets the slider, and closes it too late");
            end += 8.0 * real;
            down = end - 0.2;
        }
        if way != Way::HotCuts {
            // A worn slider shakes a little at the bottom.
            let bottom = if self.dice.chance(0.2) { self.dice.between(0.001, 0.009) as f32 } else { 0.0 };
            let closed = c.hand(&mut self.dice, down, end - down, Control::Slider(from), bottom);
            c.moment(closed + self.dice.between(0.0, 0.03), Moment::SliderClosed, from);
            c.moment(down + (end - down) * self.dice.between(0.3, 0.9), Moment::SliderMoves, from);
        }
        // The old song may be nearly over by now. In a loop it never is.
        let over = now + deck.left() - self.dice.between(2.0, 28.0);
        if way != Way::Loop && (start..down).contains(&over) {
            c.moment(over, Moment::LastOfSong, from);
        }
        c.note(end, Act::Main(to));
        c.note(end, Act::Blend(None));
        let mut at = end;
        if mistake > 0.95 && way == Way::Bass {
            let early = down + (end - down) * 0.6;
            c.say(early, format!("Presses Cue on {} before its slider is down", name(from)));
            self.tap(&mut c, early, (0.0, 0.1), from);
        } else if mistake > 0.9 {
            at += self.dice.between(3.0, 8.0);
            c.say(at, format!("{} still plays, but nobody hears it", name(from)));
            at = self.tap(&mut c, at, (0.0, 0.1), from);
        } else if self.dice.chance(0.5) {
            at = self.tap(&mut c, at, (0.4, 2.0), from);
        } else {
            at += self.dice.between(0.4, 2.0);
            c.press(at, from, Do::Play, &self.songs);
        }
        let mut last = at;
        for control in knobs(from) {
            if c.then.knob(control) != 0.0 {
                last = self.knob(&mut c, last + 0.1, (0.1, 0.4), control, 0.0);
            }
        }
        c.wait_until(last + self.dice.between(0.5, 4.0));
        c
    }

    /// The next song isn't ready, and this one is nearly over: a loop, or a jump back.
    pub fn hold(&mut self, main: Channel) -> Chunk {
        let mut c = Chunk::new(&self.world);
        let now = self.world.now;
        let deck = self.deck(main);
        let real = 60.0 / deck.heard_bpm();
        let left = deck.left() / real;
        if !self.can_load(main) && deck.looping.is_none() && deck.beat() > 100.0 {
            // Its stick is gone, so nothing else can come on this deck for a long time. The song plays once more.
            let mut at = now;
            let many = ((deck.beat() / 64.0) as usize).min(5);
            c.say(at + 0.1, format!("{} is nearly over, and there is no stick: jumps far back", self.song_name(main)));
            for _ in 0..many {
                at += self.dice.between(0.1, 0.3);
                c.press(at, main, Do::Jump(-64.0), &self.songs);
            }
            c.wait_until(at + 2.0);
            return c;
        }
        if left < 9.0 || self.dice.chance(0.25) {
            let at = now + self.dice.between(0.05, 0.3);
            c.press(at, main, Do::Jump(-64.0), &self.songs);
            c.say(at, format!("{} is nearly over: jumps back 64 beats", self.song_name(main)));
            c.wait_until(at + self.dice.between(2.0, 6.0));
            return c;
        }
        let size = [32.0, 16.0, 8.0].into_iter().find(|size| size + 6.0 < left).unwrap_or(4.0);
        let at = deck.next(1.0, now + 0.3) + real * self.dice.between(-0.1, 0.25);
        c.press(at, main, Do::Loop(size), &self.songs);
        c.note(at, Act::Hold(Some(main)));
        c.moment(at + self.dice.between(0.1, 1.0), Moment::Loop, main);
        c.say(at, format!("{} is nearly over: loops {size} beats", self.song_name(main)));
        c.wait_until(at + 1.0);
        c
    }

    /// Only one player is left. Its song ends in an echo, and the next one starts as soon as it can.
    pub fn next_on_one_deck(&mut self, on: Channel) -> Chunk {
        let song = self.choose(on);
        let mut c = Chunk::new(&self.world);
        let now = self.world.now;
        let deck = self.deck(on);
        let real = 60.0 / deck.heard_bpm();
        let many = if deck.left() > 24.0 * real { 16.0 } else { 4.0 };
        // At the end of a phrase, or when the song itself is over.
        let end = deck.next(many, now + 1.5).min(now + (deck.left() - 0.2).max(0.8));
        c.turn(now + 0.2, Control::EchoBeats, 0.5);
        c.turn(now + 0.3, Control::Tempo, deck.heard_bpm() as f32);
        self.knob(&mut c, now + 0.4, (0.2, 0.5), Control::EchoAmount, 0.5);
        c.turn((end - 1.5 * real).max(now + 0.4), Control::Echo(on), 1.0);
        let down = end - self.dice.between(0.05, 0.2);
        c.hand(&mut self.dice, down, end - down, Control::Slider(on), 0.0);
        c.moment(end + self.dice.between(0.0, 0.3), Moment::EchoTail, on);
        let load = end + self.dice.between(0.15, 0.4);
        c.press(load, on, Do::Load(song), &self.songs);
        c.note(load, Act::Ready(on, Ready::Loaded));
        c.moment(load + self.dice.between(0.0, 0.6), Moment::Loading, on);
        c.say(load, format!("Only {} is left: loads {} while the echo rings", name(on), self.songs[song].name));
        c.press(load + 0.5, on, Do::Tempo(percent(self.bpm, self.songs[song].bpm).clamp(-8.0, 8.0)), &self.songs);
        c.turn(load + 0.6, Control::Echo(on), 0.0);
        let play = load + self.dice.between(1.3, 2.2);
        c.hand(&mut self.dice, play - 0.3, 0.2, Control::Slider(on), 1.0);
        c.press(play, on, Do::Play, &self.songs);
        c.note(play, Act::Main(on));
        c.moment(play + self.dice.between(0.0, 0.9), Moment::FirstSecond, on);
        c.wait_until(play + 2.0);
        c
    }

    /// Something with the song in the room, or nothing. It is over within `limit` seconds.
    pub fn play_with(&mut self, main: Channel, limit: f64) -> Chunk {
        let now = self.world.now;
        let deck = self.deck(main);
        let real = 60.0 / deck.heard_bpm();
        let free = deck.looping.is_none();
        let left = deck.left();
        let beats = (limit - 0.5) / real;
        let mut all = vec![(12.0 / self.mood, Fun::Listen)];
        let mut may = |fits: bool, weight: f64, fun: Fun| {
            if fits {
                all.push((weight, fun));
            }
        };
        may(beats > 25.0, 2.0, Fun::Sweep);
        may(beats > 24.0 && free && left > 60.0, 2.5, Fun::Roll);
        may(beats > 40.0 && free && left > 60.0, 1.0, Fun::LoopByHand);
        may(beats > 20.0 && free && deck.beat() > 80.0, 1.0, Fun::JumpBack);
        may(beats > 20.0 && free && left > 200.0, 1.0, Fun::JumpAhead);
        may(beats > 14.0 && free, 1.0, Fun::Scratch);
        may(beats > 26.0, 1.5, Fun::Bass);
        may(limit > 6.0, 2.0, Fun::Knobs);
        may(limit > 32.0, 1.0, Fun::Tempo);
        may(limit > 6.0, 1.5, Fun::Volumes);
        may(beats > 22.0, 1.0, Fun::Echo);
        may(beats > 22.0, 0.7, Fun::Reverb);
        may(limit > 3.0, 0.2, Fun::KeyLock);
        // Nobody does the same thing again and again.
        all.retain(|(_, fun)| *fun == Fun::Listen || !self.last_fun.contains(&Some(*fun)));
        for (weight, fun) in &mut all {
            let moment = match fun {
                Fun::Roll => Moment::TinyLoop,
                Fun::Scratch => Moment::Scratch,
                Fun::Echo => Moment::EchoTail,
                _ => continue,
            };
            if self.fate.wants(moment) {
                *weight *= 4.0;
            }
        }
        let mut at = self.dice.unit() * all.iter().map(|a| a.0).sum::<f64>();
        let fun = all.iter().find(|(weight, _)| {
            at -= weight;
            at < 0.0
        });
        let fun = fun.map_or(Fun::Listen, |fun| fun.1);
        if fun != Fun::Listen {
            self.last_fun = [self.last_fun[1], Some(fun)];
        }
        let mut c = Chunk::new(&self.world);
        // The first beat of the next phrase, or of the next bar when there isn't time for more.
        let bar = deck.next(if beats > 56.0 { 16.0 } else { 4.0 }, now + 0.6);
        let beat = |number: f64| bar + number * real;
        let word = self.song_name(main);
        let hand = |dice: &mut crate::dice::Dice| real * dice.between(-0.08, 0.2);
        match fun {
            Fun::Listen => {
                let lasts = self.dice.between(5.0, 30.0).min(limit).max(0.3);
                return self.wait(lasts);
            }
            Fun::Sweep => {
                let to = if self.dice.chance(0.5) { 1.0 } else { -1.0 } * self.dice.between(0.35, 0.95) as f32;
                c.hand(&mut self.dice, bar, 12.0 * real, Control::Filter(main), to);
                let back = if self.dice.chance(0.5) { 0.08 } else { 4.0 * real };
                c.hand(&mut self.dice, beat(16.0) - back.min(0.1), back, Control::Filter(main), 0.0);
                c.say(bar, format!("Turns the filter on {word}"));
            }
            Fun::Roll => {
                // From 4 beats down to 1/32 and out again. With slip, the song has gone on meanwhile.
                let slip = self.dice.chance(0.6);
                if slip {
                    c.press(bar - 0.4, main, Do::Slip(true), &self.songs);
                }
                let press = bar + hand(&mut self.dice);
                c.press(press, main, Do::Loop(4.0), &self.songs);
                // Halves it seven times, always a little after a beat.
                let mut then = 4.0;
                for _ in 0..7 {
                    let at = beat(then) + real * self.dice.between(0.02, 0.2);
                    c.press(at, main, Do::LoopHalve, &self.songs);
                    then += if then < 7.0 { 1.0 } else { 0.5 };
                }
                c.moment(beat(then) + real * self.dice.between(0.0, 0.8), Moment::TinyLoop, main);
                // 1/32, or 1/16 in a fast song: no loop is shorter than 10 ms.
                let beats = c.then.deck(main).and_then(|d| d.loop_beats()).unwrap_or(4.0);
                c.say(press, format!("Loops {word}, from 4 beats down to 1/{:.0}", 1.0 / beats));
                let mut out = 16.0;
                if self.dice.chance(0.3) {
                    // And bigger again. Never close to the end of a lap, where some milliseconds decide which half comes next.
                    for double in 0..4 {
                        c.press(beat(10.0 + f64::from(double) + 1.0 / 128.0), main, Do::LoopDouble, &self.songs);
                    }
                } else if self.dice.chance(0.5) {
                    out = 12.0;
                }
                c.press(beat(out) - 0.004, main, Do::LoopExit, &self.songs);
                if slip {
                    c.press(beat(out) + 0.5, main, Do::Slip(false), &self.songs);
                }
            }
            Fun::LoopByHand => {
                let long = *self.dice.one_of(&[4.0, 8.0]);
                c.press(bar + hand(&mut self.dice), main, Do::LoopIn, &self.songs);
                let out = beat(long) + hand(&mut self.dice);
                c.press(out, main, Do::LoopOut, &self.songs);
                c.moment(out + long * real * self.dice.between(0.1, 1.5), Moment::Loop, main);
                c.press(beat(long * 3.0) + real * 0.5, main, Do::LoopExit, &self.songs);
                c.say(out, format!("Sets a loop of {long} beats in {word} by hand"));
            }
            Fun::JumpBack | Fun::JumpAhead => {
                let way = if fun == Fun::JumpBack { -1.0 } else { 1.0 } * *self.dice.one_of(&[16.0, 32.0, 64.0]);
                let at = bar + hand(&mut self.dice);
                c.press(at, main, Do::Jump(way), &self.songs);
                c.say(at, format!("Jumps {way} beats in {word}"));
                c.wait_until(at + 1.0);
            }
            Fun::Scratch => {
                // In the room always with slip, so that the song is where it would have been.
                c.press(bar - 0.3, main, Do::Slip(true), &self.songs);
                let times = self.dice.between(2.0, 6.0).round();
                let turns = (2.0 * real * times).round().max(1.0);
                let at = bar + hand(&mut self.dice);
                let lasts = turns / times;
                c.press(at, main, Do::Scratch(lasts, self.dice.between(50.0, 300.0).round(), times), &self.songs);
                c.moment(at + lasts * self.dice.between(0.1, 0.9), Moment::Scratch, main);
                c.press(at + lasts + 0.3, main, Do::Slip(false), &self.songs);
                c.say(at, format!("Scratches {word}"));
            }
            Fun::Bass => {
                let quick = self.dice.between(0.05, 0.25);
                c.hand(&mut self.dice, bar - quick, quick, Control::Low(main), -1.0);
                let back = if self.dice.chance(0.5) { 8.0 } else { 16.0 };
                c.hand(&mut self.dice, beat(back) - quick, quick, Control::Low(main), 0.0);
                c.say(bar, format!("Takes the bass of {word} away for {back} beats"));
            }
            Fun::Knobs => {
                let control = *self.dice.one_of(&[Control::Mid(main), Control::High(main), Control::Gain(main)]);
                let to = self.dice.between(-0.25, 0.2) as f32;
                let at = now + self.dice.between(0.3, 1.0);
                let at = self.knob(&mut c, at, (0.3, 2.0), control, to);
                c.wait_until(at + self.dice.between(0.5, 2.0));
            }
            Fun::Tempo => {
                // The whole set gets a little faster or slower.
                let want = (self.bpm * (1.0 + self.dice.between(-0.006, 0.01))).clamp(self.range.0, self.range.1);
                let to = percent(want, deck.bpm).clamp(-7.5, 7.5);
                // The next song must be able to follow.
                let next = self.world.deck(other(main)).map_or(0.0, |d| percent(deck.bpm * (1.0 + to / 100.0), d.bpm));
                if next.abs() > 7.8 && self.ready[super::world::place(other(main))] != Ready::Nothing {
                    return self.wait(limit.min(5.0));
                }
                let lasts = self.dice.between(5.0, 25.0);
                let steps = (lasts * self.dice.between(2.0, 8.0)).ceil();
                for step in 1..=steps as usize {
                    let part = step as f64 / steps;
                    let tempo = deck.tempo + (to - deck.tempo) * part;
                    let tempo = if part == 1.0 { to } else { (tempo * 1000.0).round() / 1000.0 };
                    c.press(now + 0.5 + lasts * part, main, Do::Tempo(tempo), &self.songs);
                }
                self.bpm = deck.bpm * (1.0 + to / 100.0);
                let at = now + 0.6 + lasts;
                c.turn(at, Control::Tempo, self.bpm as f32);
                c.say(now + 0.5, format!("Moves the tempo of {word} from {:.2}% to {to:.2}%", deck.tempo));
            }
            Fun::Volumes => {
                let main = self.dice.between(0.65, 1.0) as f32;
                let phones = self.dice.between(0.3, 0.9) as f32;
                let blend = self.dice.between(0.0, 1.0) as f32;
                let (control, to) =
                    *self.dice.one_of(&[(Control::Main, main), (Control::Phones, phones), (Control::Blend, blend)]);
                self.knob(&mut c, now + 0.4, (0.3, 3.0), control, to);
            }
            Fun::Echo | Fun::Reverb => {
                let (switch, amount) = if fun == Fun::Echo {
                    (Control::Echo(main), Control::EchoAmount)
                } else {
                    (Control::Reverb(main), Control::ReverbAmount)
                };
                let much = self.dice.between(0.2, 0.5) as f32;
                self.knob(&mut c, now + 0.1, (0.2, 0.4), amount, much);
                if fun == Fun::Echo {
                    let beats = *self.dice.one_of(&[0.0625, 0.25, 0.5, 0.75, 1.0, 2.0]);
                    c.turn(now + 0.55, Control::EchoBeats, beats);
                }
                let on = self.dice.between(1.0, 8.0).round();
                c.turn(beat(0.0), switch, 1.0);
                c.turn(beat(on), switch, 0.0);
                c.moment(beat(on) + self.dice.between(0.05, 1.0), Moment::EchoTail, main);
                let what = if fun == Fun::Echo { "echo" } else { "reverb" };
                c.say(bar, format!("The {what} on {word} for {on} beats"));
                c.wait_until(beat(on) + 1.5);
            }
            Fun::KeyLock => {
                let at = now + self.dice.between(0.3, 1.5);
                c.press(at, main, Do::KeyLock(!deck.key_lock), &self.songs);
                c.say(at, format!("Key lock of {word} is {}", if deck.key_lock { "off" } else { "on" }));
            }
        }
        c.wait_until(c.until + 0.3);
        c
    }
}
