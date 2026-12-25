//! What is left to do when something is broken.

use super::Do;
use super::chunk::{Act, Chunk, Moment, Ready};
use super::dj::{Dj, name, percent};
use super::world::{Deck, apart, other};
use mixer_core::{Channel, Control};

impl Dj {
    fn sounds(&self, on: Channel) -> bool {
        self.can_use(on) && self.world.deck(on).is_some_and(|d| d.sounds())
    }

    fn slider(&self, on: Channel) -> f32 {
        self.world.knob(Control::Slider(on))
    }

    /// Nobody hears anything. The decks go on, and the hands of the DJ are still there.
    pub fn wait_for_the_mixer(&mut self) -> Chunk {
        let now = self.world.now;
        let mut c = Chunk::new(&self.world);
        let mut at = now + 0.05;
        if self.dice.chance(0.5) && Channel::ALL.iter().any(|on| self.slider(*on) > 0.01) {
            c.say(at, "Pulls the sliders down until the mixer is back");
            for on in Channel::ALL {
                c.hand(&mut self.dice, at, 0.25, Control::Slider(on), 0.0);
            }
            at += 0.3;
        }
        if self.dice.chance(0.4) {
            // Whatever is touched now must count when it is back.
            let on = *self.dice.one_of(&Channel::ALL);
            let cue = 1.0 - self.world.knob(Control::Cue(on));
            c.turn(at, Control::Cue(on), cue);
            let blend = self.dice.unit() as f32;
            c.hand(&mut self.dice, at + 0.1, 0.3, Control::Blend, blend);
        }
        let back = self.mixer_back;
        c.until = c.until.max(back);
        c
    }

    /// Fingers that still hold something, switches and sliders that stand where they shouldn't, after an interruption or a
    /// mistake.
    pub fn put_right(&mut self) -> Option<Chunk> {
        let now = self.world.now;
        let mut c = Chunk::new(&self.world);
        let mut at = now + 0.05;
        // The set had only just begun.
        for (control, least, to) in [(Control::Main, 0.6, 0.9), (Control::Phones, 0.2, 0.6)] {
            if self.world.knob(control) < least {
                c.hand(&mut self.dice, at, 0.3, control, to);
                at += 0.3;
            }
        }
        for on in Channel::ALL {
            let in_blend = self.blend.is_some_and(|(a, b)| a == on || b == on);
            let alone = self.main == Some(on) && !in_blend;
            if let Some(deck) = self.world.deck(on).cloned().filter(|_| self.can_use(on)) {
                let mut press = |c: &mut Chunk, what| {
                    c.press(at, on, what, &self.songs);
                    at += 0.08;
                };
                if deck.held {
                    press(&mut c, Do::CueUp);
                }
                if deck.bend != 0.0 {
                    press(&mut c, Do::Bend(0.0));
                }
                if deck.looping.is_some() && self.holding != Some(on) && deck.sounds() && !in_blend {
                    press(&mut c, Do::LoopExit);
                }
                if deck.slip {
                    press(&mut c, Do::Slip(false));
                }
                // Without its cable it may have played on to the end of the song.
                let ended = deck.place >= deck.seconds && self.ready[super::world::place(on)] != Ready::Nothing;
                if (deck.playing || ended) && !alone && !in_blend && self.main.is_some() {
                    press(&mut c, Do::CueDown);
                    press(&mut c, Do::CueUp);
                }
            }
            for control in [Control::Echo(on), Control::Reverb(on)] {
                c.turn(at, control, 0.0);
            }
            if !alone && !in_blend && self.main.is_some() && self.slider(on) > 0.01 {
                c.hand(&mut self.dice, at, 0.2, Control::Slider(on), 0.0);
                at += 0.25;
            }
            if alone && self.sounds(on) && now < self.fading {
                if self.slider(on) < 0.7 {
                    let lasts = self.dice.between(0.2, 1.5);
                    c.hand(&mut self.dice, at, lasts, Control::Slider(on), 1.0);
                    c.moment(at + lasts * 0.5, Moment::SliderMoves, on);
                    c.say(at, format!("Opens the slider of {} again", name(on)));
                    at += lasts;
                }
                for control in [Control::Low(on), Control::Mid(on), Control::High(on), Control::Filter(on)] {
                    if self.world.knob(control).abs() > 0.3 {
                        c.hand(&mut self.dice, at, 0.2, control, 0.0);
                        at += 0.25;
                    }
                }
            }
        }
        if c.acts.is_empty() {
            return None;
        }
        c.wait_until(c.until + 0.1);
        Some(c)
    }

    /// Something broke while two songs were in the room.
    pub fn go_on_with(&mut self, from: Channel, to: Channel) -> Chunk {
        match (self.sounds(from), self.sounds(to)) {
            (true, true) => {}
            (false, true) => return self.only(to, from),
            (true, false) => return self.back_to(from, to),
            (false, false) => {
                self.blend = None;
                return self.rescue();
            }
        }
        let now = self.world.now;
        let (Some(a), Some(b)) = (self.world.deck(from).cloned(), self.world.deck(to).cloned()) else {
            return self.rescue();
        };
        let real = 60.0 / a.heard_bpm();
        let off = apart(&a, &b);
        // It isn't worth it when the old one is nearly gone, or only repeats a part of a beat.
        let tiny = a.looping.is_some_and(|l| l.long < a.gap() * 0.99);
        if tiny || self.slider(from) < 0.05 || a.left() < 20.0 * real {
            return self.only(to, from);
        }
        // A program that has just started again plays from anywhere, at the speed of the file.
        if (a.heard_bpm() / b.heard_bpm() - 1.0).abs() > 1e-4 {
            return if b.since > a.since { self.back_to(from, to) } else { self.only(to, from) };
        }
        if off.abs() > 0.002 {
            if self.slider(to) < 0.4 {
                return self.back_to(from, to);
            }
            if off.abs() > 0.1 && self.dice.chance(0.6) {
                return self.only(to, from);
            }
            let mut c = Chunk::new(&self.world);
            let at = now + self.dice.between(0.1, 0.6);
            c.say(at, format!("{} is {:.0} ms off: nudges it back", name(to), off * 1000.0));
            let at = self.correct(&mut c, at, from, to);
            c.wait_until(at + 0.1);
            return c;
        }
        let mut c = Chunk::new(&self.world);
        let start = a.next(4.0, now + 0.3);
        c.say(now + 0.1, "Both are still on the beat: goes on with the blend");
        c.hand(&mut self.dice, now + 0.1, 0.3, Control::Slider(to), 1.0);
        c.hand(&mut self.dice, start + 0.2, 0.2, Control::Low(from), -1.0);
        c.hand(&mut self.dice, start + 0.2, 0.2, Control::Low(to), 0.0);
        c.moment(start + 0.3, Moment::BassSwap, from);
        let end = start + 8.0 * real;
        let closed = c.hand(&mut self.dice, start + 4.0 * real, 4.0 * real, Control::Slider(from), 0.0);
        c.moment(closed + 0.01, Moment::SliderClosed, from);
        c.note(end, Act::Main(to));
        c.note(end, Act::Blend(None));
        let at = self.tap(&mut c, end, (0.4, 1.5), from);
        c.wait_until(at + 0.5);
        c
    }

    /// The next song takes over at once, because the old one is gone.
    fn only(&mut self, to: Channel, from: Channel) -> Chunk {
        let now = self.world.now;
        let mut c = Chunk::new(&self.world);
        c.hand(&mut self.dice, now + 0.05, 0.12, Control::Slider(from), 0.0);
        c.hand(&mut self.dice, now + 0.17, 0.15, Control::Slider(to), 1.0);
        self.flat(&mut c, now + 0.4, to);
        c.note(now + 0.35, Act::Main(to));
        c.note(now + 0.35, Act::Blend(None));
        c.say(now + 0.05, format!("Only {} from now on", self.song_name(to)));
        c.wait_until(now + 1.0);
        c
    }

    /// The next song is gone, so the old one stays.
    fn back_to(&mut self, from: Channel, to: Channel) -> Chunk {
        let now = self.world.now;
        let mut c = Chunk::new(&self.world);
        c.hand(&mut self.dice, now + 0.05, 0.12, Control::Slider(to), 0.0);
        c.hand(&mut self.dice, now + 0.17, 0.15, Control::Slider(from), 1.0);
        self.flat(&mut c, now + 0.4, from);
        c.note(now + 0.35, Act::Blend(None));
        c.say(now + 0.05, format!("Goes back to {}", self.song_name(from)));
        self.leave = now + self.dice.between(30.0, 60.0);
        c.wait_until(now + 1.0);
        c
    }

    /// The song in the room is gone, or it is over. Whatever can play soonest comes next.
    pub fn rescue(&mut self) -> Chunk {
        let now = self.world.now;
        let mut c = Chunk::new(&self.world);
        let mut at = now + 0.05;
        let lost = self.main.take();
        self.holding = None;
        // First a deck that plays already, then one with a song that nobody has heard, then one that can load.
        let usable: Vec<_> = Channel::ALL.into_iter().filter(|on| self.can_use(*on)).collect();
        let ready = |dj: &Dj, on: Channel| dj.ready[super::world::place(on)] != Ready::Nothing;
        let best = (usable.iter().copied().find(|on| self.sounds(*on)))
            .or_else(|| usable.iter().copied().find(|on| ready(self, *on)))
            .or_else(|| usable.iter().copied().find(|on| self.can_load(*on)))
            .or_else(|| usable.first().copied());
        let Some(on) = best else {
            // Neither player can be used. Some pull the slider down, and some leave it open.
            if let Some(lost) = lost.filter(|lost| self.slider(*lost) > 0.01 && self.dice.chance(0.7)) {
                c.say(at, format!("Pulls the slider of {} down and waits", name(lost)));
                c.hand(&mut self.dice, at, 0.25, Control::Slider(lost), 0.0);
            }
            let back = self.player_back[0].min(self.player_back[1]);
            c.until = c.until.max(back);
            return c;
        };
        let away = other(on);
        if self.slider(away) > 0.01 {
            let lasts = self.dice.between(0.08, 0.3);
            c.hand(&mut self.dice, at, lasts, Control::Slider(away), 0.0);
            at += lasts;
        }
        let deck = self.world.deck(on).cloned().unwrap_or_else(|| Deck::new(now, 0, &self.songs[0]));
        if !deck.sounds() {
            let mut song = deck.song;
            if !ready(self, on) {
                if self.can_load(on) {
                    song = self.choose(on);
                    c.press(at, on, Do::Load(song), &self.songs);
                    c.moment(at + self.dice.between(0.0, 0.5), Moment::Loading, on);
                    c.say(at, format!("Loads {} on {} as fast as possible", self.songs[song].name, name(on)));
                    at += self.dice.between(1.2, 2.2);
                } else {
                    // The stick is gone too. What is in memory must do.
                    c.say(at, format!("Plays {} again", self.song_name(on)));
                    if deck.place >= deck.seconds {
                        at = self.tap(&mut c, at, (0.0, 0.1), on);
                    }
                    for _ in 0..3 {
                        if c.then.deck(on).is_some_and(|d| d.left() < 100.0) {
                            at += 0.15;
                            c.press(at, on, Do::Jump(-64.0), &self.songs);
                        }
                    }
                }
            }
            c.press(at + 0.05, on, Do::Tempo(percent(self.bpm, self.songs[song].bpm).clamp(-8.0, 8.0)), &self.songs);
        }
        self.quick_flat(&mut c, at, on);
        let lasts = self.dice.between(0.08, 0.4);
        c.hand(&mut self.dice, at, lasts, Control::Slider(on), 1.0);
        at += lasts;
        if !deck.sounds() {
            c.press(at, on, Do::Play, &self.songs);
            c.moment(at + self.dice.between(0.0, 0.9), Moment::FirstSecond, on);
        }
        let song = c.then.deck(on).map_or(0, |deck| deck.song);
        c.say(at, format!("{} comes in early on {}", self.songs[song].name, name(on)));
        c.note(at, Act::Main(on));
        // The same song as before the crash: jumps towards the place where it was.
        if let Some((was, beat)) = self.lost[super::world::place(on)].take()
            && was == song
            && c.then.deck(on).is_some_and(|d| d.beat() < 8.0)
        {
            let jumps = ((beat / 64.0).floor() as usize).min(4);
            at = at.max(deck.loaded_at + 4.0) + self.dice.between(1.0, 3.0);
            for _ in 0..jumps {
                c.press(at, on, Do::Jump(64.0), &self.songs);
                at += self.dice.between(0.3, 2.0);
            }
            if jumps > 0 {
                c.say(at, format!("Finds the place where {} was", self.songs[song].name));
            }
        }
        c.wait_until(at + 1.0);
        c
    }

    /// The knobs that take a song away, at once.
    fn quick_flat(&mut self, c: &mut Chunk, at: f64, on: Channel) {
        for control in super::dj::knobs(on) {
            if c.then.knob(control).abs() > 0.3 {
                c.turn(at, control, 0.0);
            }
        }
        for control in [Control::Echo(on), Control::Reverb(on)] {
            c.turn(at, control, 0.0);
        }
    }
}
