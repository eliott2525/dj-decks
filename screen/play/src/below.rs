//! Below the waveform: the numbers, and the whole track.
use crate::{Key, Play, tape::fits};
use deck_controls::Button;
use deck_look::{
    Open, Scene,
    parts::{SOON, Size, beats_text, bpm_box, clock, key_heard, percent, player_box, range_text},
    theme,
};
use deck_paint::{ABOVE, Align, Area, BELOW, Paint, Style, WIDE, area};

/// The whole track.
pub(crate) const WHOLE: Area = area(128.0, 595.0, 1022.0, 119.0);

impl Play {
    pub(crate) fn below(&mut self, scene: &Scene, paint: &mut Paint) {
        let status = &scene.deck.status;
        paint.rect(area(0.0, 484.0, WIDE, 1.0), theme::RAISED_2);
        player_box(paint, area(20.0, 497.0, 88.0, 84.0), Size::Big, scene.player);
        let slip = area(172.0, 523.0, 100.0, 34.0);
        flag(paint, slip, "Slip", status.slip);
        // The keys here are bigger than what is drawn: a finger needs about 9 mm, and on 7 inches that is 74 steps.
        self.keys.add(area(120.0, 488.0, 204.0, 96.0), Key::Sound(Button::Slip));
        self.time(scene, paint);

        paint.words(area(814.0, 499.0, 170.0, 17.0), Align::Left, Style::new(17.0, theme::QUIET), "Tempo");
        let range = area(985.0, 495.0, 59.0, 25.0);
        paint.rect(range, theme::RAISED_2);
        paint.words(range, Align::Middle, Style::new(19.0, theme::INK), range_text(status.tempo));
        let tempo = percent(if status.tempo.is_finite() { status.tempo } else { 0.0 }, 2);
        paint.words(area(784.0, 534.0, 260.0, 46.0), Align::Right, Style::new(46.0, theme::INK), &tempo);
        bpm_box(paint, area(1072.0, 497.0, 194.0, 88.0), Size::Big, scene);

        let quantize = area(20.0, 591.0, 88.0, 56.0);
        let ink = if status.quantize { theme::FIRST } else { theme::FAINT };
        little(paint, quantize, ("Quantize", ink), ("1", ink), if status.quantize { ink } else { theme::LINE });
        self.keys.add(area(0.0, 584.0, 120.0, 67.0), Key::Sound(Button::Quantize));
        let jump = area(20.0, 655.0, 88.0, 56.0);
        // Nobody has said it yet: what the jump buttons begin with (rule C6).
        let size = if scene.deck.jump > 0.0 { scene.deck.jump } else { 4.0 };
        little(paint, jump, ("Beat jump", theme::QUIET), (&beats_text(size), theme::INK), theme::LINE);
        self.keys.add(area(0.0, 651.0, 120.0, 69.0), Key::Opens(Open::Jumps));

        self.whole.draw(paint, WHOLE, Size::Big, scene);
        self.keys.add(area(122.0, 597.0, 1034.0, 123.0), Key::Whole);
        let lock = area(1172.0, 601.0, 88.0, 34.0);
        flag(paint, lock, "MT", status.key_lock);
        self.keys.add(area(1158.0, 588.0, 122.0, 74.0), Key::Sound(Button::KeyLock));
        paint.words(area(1166.0, 653.0, 100.0, 17.0), Align::Middle, Style::new(17.0, theme::QUIET), "Key");
        let key = scene.deck.on.as_ref().and_then(|on| on.song.key);
        let text = key_heard(key, status);
        let style = Style::new(30.0, if fits(scene, key) { theme::GO } else { theme::INK });
        // With the half tones behind it, it is too wide for its place at this size.
        let size = 30.0 * (108.0 / paint.width(style, &text)).min(1.0);
        paint.words(area(1156.0, 678.0, 120.0, 30.0), Align::Middle, Style { size, ..style }, &text);
    }

    /// What is left at this tempo, or what has passed (rule W13).
    fn time(&mut self, scene: &Scene, paint: &mut Paint) {
        let on = scene.deck.on.as_ref().filter(|on| on.rate > 0);
        let speed = (1.0 + scene.deck.status.tempo).max(0.01);
        let (left, passed) = on.map_or((0.0, 0.0), |on| {
            let (all, place) = (on.frames.max(on.read) as f64, scene.deck.place.max(0.0));
            let seconds = f64::from(on.rate) * speed;
            ((all - place).max(0.0) / seconds, place / seconds)
        });
        let shown = if self.passed { passed } else { left };
        let shown = if shown.is_finite() { shown } else { 0.0 };
        let ink = match on {
            None => theme::FAINT,
            Some(_) if scene.playing() && left < SOON => theme::MASTER,
            Some(_) => theme::INK,
        };
        let name = if self.passed { "Time" } else { "Remain" };
        paint.words(area(398.0, 497.0, 200.0, 24.0), Align::Left, Style::new(17.0, theme::QUIET), name);
        let big = Style::new(72.0, ink).spacing(-0.01);
        let y = 561.0 + (ABOVE - BELOW) / 2.0 * big.size;
        let x = paint.text(398.0, y, big, &clock(shown, true));
        paint.text(x, y, Style::new(40.0, ink), &format!(".{:03}", (shown * 1000.0) as u64 % 1000));
        self.keys.add(area(398.0, 495.0, 296.0, 102.0), Key::Time);
    }
}

/// A word in a frame that is red when it is on.
fn flag(paint: &mut Paint, at: Area, word: &str, on: bool) {
    paint.frame(at, 2.0, if on { theme::FIRST } else { theme::LINE });
    let style = Style::new(20.0, if on { theme::FIRST } else { theme::FAINT });
    paint.words(at, Align::Middle, style, word);
}

/// A small box: a name and a number.
fn little(
    paint: &mut Paint,
    at: Area,
    name: (&str, deck_paint::Colour),
    number: (&str, deck_paint::Colour),
    line: deck_paint::Colour,
) {
    paint.frame(at, 2.0, line);
    paint.words(area(at.x, at.y + 6.0, at.w, 15.0), Align::Middle, Style::new(15.0, name.1), name.0);
    paint.words(area(at.x, at.y + 26.0, at.w, 24.0), Align::Middle, Style::new(24.0, number.1), number.0);
}
