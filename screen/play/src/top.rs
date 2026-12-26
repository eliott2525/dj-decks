//! The top of the waveform screen: where the music comes from, the track, and two keys that open a row. Under it, the beats
//! of both players.
use crate::{Key, Play, tape};
use deck_catalogue::Square;
use deck_look::{
    Open, Scene, icons,
    parts::{clock, key_text, source_tile},
    theme,
};
use deck_paint::{Align, Area, Paint, Picture, Style, area};
use std::sync::Arc;

/// The cover at the top. It is much smaller than the picture that it comes from, so it is made once from all of its pixels.
/// Otherwise thin lines and letters on it would fall to pieces.
#[derive(Default)]
pub(crate) struct Thumb {
    /// What it was made from. It is held, so that another cover can't get the same address.
    of: Option<(Square, (u16, u16))>,
    picture: Option<Picture>,
}

impl Thumb {
    fn get(&mut self, square: &Square, size: (u16, u16)) -> Option<Picture> {
        let same = |(of, was): &(Square, (u16, u16))| Arc::ptr_eq(&of.rgba, &square.rgba) && *was == size;
        if !self.of.as_ref().is_some_and(same) {
            self.picture = shrunk(square, size);
            self.of = Some((square.clone(), size));
        }
        self.picture.clone()
    }
}

/// Each new pixel is the mean of those that fall on it.
fn shrunk(square: &Square, (wide, high): (u16, u16)) -> Option<Picture> {
    let side = usize::from(square.side);
    let (w, h) = (usize::from(wide), usize::from(high));
    let (pixels, _) = square.rgba.as_chunks::<4>();
    if side <= w || side <= h || pixels.len() != side * side {
        return Picture::new(square.side, square.side, &square.rgba);
    }
    let mut rgba = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        for x in 0..w {
            let mut sum = [0_u32; 4];
            let rows = y * side / h..(y + 1) * side / h;
            let columns = x * side / w..(x + 1) * side / w;
            for row in rows.clone() {
                for pixel in &pixels[row * side + columns.start..row * side + columns.end] {
                    sum.iter_mut().zip(pixel).for_each(|(sum, part)| *sum += u32::from(*part));
                }
            }
            let many = (rows.len() * columns.len()).max(1) as u32;
            rgba.extend(sum.map(|sum| ((sum + many / 2) / many) as u8));
        }
    }
    Picture::new(wide, high, &rgba)
}

impl Play {
    pub(crate) fn top(&mut self, scene: &Scene, paint: &mut Paint) {
        paint.rect(area(0.0, 0.0, 1280.0, 90.0), theme::RAISED);
        let tile = area(0.0, 0.0, 90.0, 90.0);
        source_tile(paint, tile, &self.source);
        if scene.can_open {
            self.keys.add(tile, Key::Source);
        }
        self.track(scene, paint);
        for (x, word, open) in [(1026.0, "loop", Open::Loops), (1156.0, "jump", Open::Jumps)] {
            let at = area(x, 0.0, 124.0, 90.0);
            let on = self.open == open;
            paint.rect(at, if on { theme::PICK } else { theme::RAISED_2 });
            let style = Style::new(21.0, theme::INK);
            paint.words(area(at.x, 21.0, at.w, 21.0), Align::Middle, style, "Beat");
            paint.words(area(at.x, 48.0, at.w, 21.0), Align::Middle, style, word);
            paint.rect(area(at.x + 34.0, 86.0, 56.0, 4.0), if on { theme::INK } else { theme::FAINT });
            self.keys.add(at, Key::Opens(open));
        }
    }

    /// The track on the deck, or the one that was chosen (rules D2 and D3). What else is wrong takes the place of the facts
    /// under the title (rule M1), and stands beside `Loading`.
    fn track(&mut self, scene: &Scene, paint: &mut Paint) {
        let line = |x: f32| area(x, 54.5, 776.0, 25.0);
        let style = Style::new(25.0, theme::QUIET);
        let on = scene.deck.on.as_ref();
        let other = scene.deck.coming.as_ref().map(|song| (song, "Loading", theme::QUIET));
        let refused = scene.deck.refused.as_ref().map(|(song, why)| (song, &**why, theme::MASTER));
        let instead = other.or(refused);
        let mut x = 230.0;
        if let Some((_, says, colour)) = instead {
            x += paint.words(line(x), Align::Left, style.colour(colour), says).w + 32.0;
        }
        // A song that can't be played takes the whole line. The rest waits for it.
        if let Some(fault) = scene.fault.as_ref().filter(|_| other.is_some() || refused.is_none()) {
            let room = area(x, 54.5, 1006.0 - x, 25.0);
            paint.words(room, Align::Left, style.colour(theme::MASTER), fault);
        }
        let Some(song) = instead.map(|(song, ..)| song).or(on.map(|on| &on.song)) else { return };
        let cover = on.filter(|_| instead.is_none()).and_then(|on| on.cover.as_ref());
        let at = area(110.0, 12.0, 66.0, 66.0);
        let size = paint.pixels_of(at);
        match cover.and_then(|cover| self.thumb.get(&cover.big, size)) {
            Some(picture) => paint.picture(&picture, at),
            None => self.covers.draw(paint, at, None),
        }
        paint.lines(&icons::NOTE, area(196.0, 12.0, 26.0, 26.0), icons::STROKE, theme::INK);
        paint.words(area(230.0, 9.0, 776.0, 32.0), Align::Left, Style::new(28.0, theme::INK), &song.title);

        if scene.fault.is_some() || instead.is_some() {
            return;
        }
        let Some(on) = on else { return };
        let seconds = if on.seconds() > 0.0 { on.seconds() } else { song.seconds };
        let length = if seconds > 0.0 { clock(seconds, true) } else { "–".into() };
        let bpm = song.bpm.filter(|b| b.is_finite()).map_or("–".into(), |bpm| format!("{bpm:.1}"));
        for fact in [&length, &bpm, &key_text(song.key)] {
            x += paint.words(line(x), Align::Left, style, fact).w + 32.0;
        }
        paint.lines(&icons::INFO, area(x, 53.0, 28.0, 28.0), icons::STROKE, theme::QUIET);
        self.keys.add(area(90.0, 0.0, 936.0, 90.0), Key::Opens(Open::Details));
    }

    /// The names of the players, and their beats.
    pub(crate) fn players(&self, scene: &Scene, paint: &mut Paint) {
        let name = |paint: &mut Paint, at: Area, player: u8, master: bool| {
            let style = Style::new(19.0, if master { theme::MASTER } else { theme::QUIET });
            paint.words(at, Align::Right, style, &format!("Player {player}"));
        };
        let line = area(0.0, 122.9, 254.0, 32.2);
        if let Some(other) = scene.other {
            name(paint, area(line.x, 106.8, line.w, line.h), other.player, other.master);
            name(paint, area(line.x, 139.0, line.w, line.h), scene.player, scene.master());
        } else {
            name(paint, line, scene.player, true);
        }
        tape::meter(paint, area(272.0, 104.0, 736.0, 70.0), scene, self.red());
    }
}
