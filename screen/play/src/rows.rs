//! The three rows of keys that can open under the waveform.
use crate::{Key, Play};
use deck_look::{Scene, parts::beats_text, theme};
use deck_paint::{Align, Area, Colour, Paint, Style, area};

const LOOPS: [f64; 8] = [0.25, 0.5, 1.0, 2.0, 4.0, 8.0, 16.0, 32.0];
const JUMPS: [f64; 4] = [1.0, 4.0, 16.0, 32.0];

/// The beats are known, so the keys of the rows can do something (rule W11).
fn beats(scene: &Scene) -> bool {
    let bars = scene.deck.on.as_ref().and_then(|on| on.bars.as_ref());
    bars.is_some_and(|bars| bars.beats.places().len() > 1)
}

/// An arrow, drawn as a shape: the font has only the one to the right. `x` is its left edge.
pub(crate) fn arrow(paint: &mut Paint, x: f32, middle: f32, size: f32, back: bool, colour: Colour) {
    let (wide, half) = (0.79 * size, 0.375 * size);
    let (base, tip) = if back { (x + wide, x) } else { (x, x + wide) };
    paint.shape([(base, middle - half), (tip, middle), (base, middle + half)], colour);
}

impl Play {
    /// The ground of a key, and the colour of what is on it.
    fn key(&mut self, paint: &mut Paint, at: Area, key: Key, works: bool) -> Colour {
        if !works {
            return theme::FAINT;
        }
        if self.held == Some(key) {
            paint.rect(at, theme::PICK);
        }
        self.keys.add(at, key);
        theme::INK
    }

    pub(crate) fn loops(&mut self, scene: &Scene, paint: &mut Paint, row: Area) {
        let works = beats(scene);
        let on = scene.deck.status.looping.and(scene.deck.status.loop_beats);
        for (at, beats) in row.grow(-20.0, -8.0).columns(LOOPS.len(), 12.0).zip(LOOPS) {
            paint.rect(at, theme::RAISED_2);
            let ink = self.key(paint, at, Key::LoopSize(beats), works);
            let lit = works && on == Some(beats);
            if lit {
                paint.rect(at, theme::LOOP);
            }
            paint.frame(at, 2.0, theme::LOOP.cover(if works { 0.6 } else { 0.2 }));
            let style = Style { bold: lit, ..Style::new(30.0, if lit { theme::LOOP_INK } else { ink }) };
            paint.words(at, Align::Middle, style, &beats_text(beats));
        }
    }

    pub(crate) fn jumps(&mut self, scene: &Scene, paint: &mut Paint, row: Area) {
        let works = beats(scene);
        for (at, beats) in row.grow(-20.0, -8.0).columns(JUMPS.len(), 12.0).zip(JUMPS) {
            paint.rect(at, theme::RAISED_2);
            let text = beats_text(beats);
            let style = Style::new(30.0, theme::INK);
            let wide = paint.width(style, &text);
            let side = (at.w - wide) / 2.0;
            let middle = at.middle().1 + 0.9;
            for (back, key) in [(true, at.cut_left(side).0), (false, at.cut_right(side).0)] {
                let ink = self.key(paint, key, Key::Jump(if back { -beats } else { beats }), works);
                arrow(paint, key.middle().0 - 9.8, middle, 25.0, back, ink);
            }
            paint.words(at, Align::Middle, style.colour(if works { theme::INK } else { theme::FAINT }), &text);
        }
    }

    pub(crate) fn grid(&mut self, scene: &Scene, paint: &mut Paint, row: Area) {
        let works = beats(scene);
        let all = area(row.x + (row.w - 624.0) / 2.0, row.y + 8.0, 624.0, row.h - 16.0);
        let style = Style::new(24.0, theme::INK);
        for (at, key) in all.columns(3, 12.0).zip([Key::Bars(-1), Key::Bars(1), Key::Reset]) {
            paint.rect(at, theme::RAISED_2);
            let ink = self.key(paint, at, key, works);
            let style = style.colour(ink);
            let Key::Bars(beats) = key else {
                paint.words(at, Align::Middle, style, "Reset");
                continue;
            };
            let sign = 19.0;
            let space = paint.width(style, " ");
            let wide = sign + space + paint.width(style, "1 beat");
            let x = at.x + (at.w - wide) / 2.0;
            let back = beats < 0;
            let words = area(if back { x + sign + space } else { x }, at.y, at.w, at.h);
            paint.words(words, Align::Left, style, "1 beat");
            let sign_at = if back { x } else { x + wide - sign };
            arrow(paint, sign_at, at.middle().1 + 0.9, 24.0, back, ink);
        }
    }
}
