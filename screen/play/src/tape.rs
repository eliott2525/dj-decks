//! The moving waveform, and the beats of both players above it.
use deck_catalogue::Key;
use deck_core::Beats;
use deck_look::{
    Bars, OnDeck, Scene,
    parts::{NOT_READ, Zone, loop_shown},
    theme,
};
use deck_paint::{Align, Area, Colour, Lines, Paint, Style, area};
use decks_wave::{Column, PER_SECOND, Wave};
use std::{ops::Range, sync::Arc};

/// How high the low, middle and high notes stand against each other. With these, the loudest kick and the loudest melody of a
/// track both come close to the edges, and each colour can be told from the others.
const TALL: [f32; 3] = [1.0, 1.2, 0.9];
/// Below this, the loudest place doesn't fill the room: a track that is nearly silent looks silent.
const QUIETEST: f32 = 90.0;
/// Room for the marks above and under the waveform, and for the numbers under those.
const EDGE: f32 = 23.0;
const RULER: f32 = 34.0;
/// The marks at the edges: how wide and how tall. Always the same two, whatever anybody thinks of the beats (rule W3).
const RED: (f32, f32) = (3.0, 17.0);
const WHITE: (f32, f32) = (2.0, 11.0);

/// Which part of the track is on a stretch of the screen, with the line of now in the middle.
#[derive(Debug, Clone, Copy)]
struct View {
    at: Area,
    now: f64,
    /// The track, in seconds: where it is now, and how long it is.
    place: f64,
    length: f64,
    rate: f64,
    /// Steps of the panel for one second of track. A faster tempo brings the beats closer together.
    scale: f64,
}

impl View {
    /// `seconds` of music fit on it, at the tempo that is set. `None` when there is no track or no sense in the numbers.
    fn new(scene: &Scene, at: Area, seconds: f64) -> Option<View> {
        let on = scene.deck.on.as_ref()?;
        let rate = f64::from(on.rate);
        let view = View {
            at,
            now: f64::from(at.x + (at.w / 2.0).round()),
            place: scene.deck.place / rate,
            length: on.frames.max(on.read) as f64 / rate,
            rate,
            scale: f64::from(at.w) / seconds / (1.0 + scene.deck.status.tempo).max(0.01),
        };
        let all = [view.place, view.length, view.scale];
        (rate > 0.0 && view.scale > 0.0 && all.iter().all(|x| x.is_finite())).then_some(view)
    }

    /// From seconds of the track to steps of the panel.
    fn x(&self, place: f64) -> f64 {
        self.now + (place - self.place) * self.scale
    }

    fn x_of_frame(&self, frame: f64) -> f64 {
        self.x(frame / self.rate)
    }

    /// The seconds of the track that can be seen. It stops where the track stops (rule W1).
    fn seen(&self) -> (f64, f64) {
        let from = self.place - (self.now - f64::from(self.at.x)) / self.scale;
        let to = self.place + (f64::from(self.at.right()) - self.now) / self.scale;
        (from.max(0.0), to.min(self.length))
    }

    /// The beats that can be seen: their place on the screen, and whether each is the first of a bar.
    fn beats(&self, bars: &Bars, first: Option<u32>) -> impl Iterator<Item = (f32, bool)> {
        let (from, to) = self.seen();
        let places = bars.beats.places();
        // A beat just outside still shows a part of its mark.
        let more = 3.0 / self.scale;
        let start = places.partition_point(|b| *b < (from - more) * self.rate);
        let end = places.partition_point(|b| *b <= (to + more) * self.rate).max(start);
        places[start..end].iter().enumerate().map(move |(i, b)| {
            let red = first.is_some_and(|first| (start + i) % 4 == first as usize % 4);
            (self.x_of_frame(*b) as f32, red)
        })
    }
}

/// How far two beats are from each other, in frames. The mean of all, so that it doesn't tremble. `None`: there are none.
fn gap(beats: &Beats) -> Option<f64> {
    let places = beats.places();
    let gap = (places.last()? - places.first()?) / places.len().checked_sub(1).filter(|n| *n > 0)? as f64;
    (gap > 0.0).then_some(gap)
}

/// An upright bar around `x`, as far as it stands in `room`.
fn bar(paint: &mut Paint, room: Area, x: f32, y: f32, (wide, tall): (f32, f32), colour: Colour) {
    let from = (x - wide / 2.0).max(room.x);
    let to = (x + wide / 2.0).min(room.right());
    paint.rect_smooth(area(from, y, to - from, tall), colour);
}

/// The line of now, with a dark edge so that it can be seen in the middle of the sound.
fn line_of_now(paint: &mut Paint, at: Area, zone: Option<(&View, &Zone)>) {
    let x = at.x + (at.w / 2.0).round();
    paint.rect(area(x - 4.0, at.y, 8.0, at.h), theme::GROUND);
    // A short loop, seen from far, is not wider than this dark bar. It must be there all the same.
    if let Some((view, zone)) = zone {
        let inside = |frame: f64| (view.x_of_frame(frame) as f32).clamp(x - 4.0, x + 4.0);
        let (mut from, mut to) = (inside(zone.start), inside(zone.end));
        // The shortest ones are not even a pixel wide.
        if zone.on && to > from && view.x_of_frame(zone.end) - view.x_of_frame(zone.start) < 8.0 {
            (from, to) = (x - 4.0, x + 4.0);
        }
        let colour = theme::LOOP.cover(if zone.on { 0.6 } else { 0.3 });
        paint.rect_smooth(area(from, at.y + EDGE, to - from, at.h - 2.0 * EDGE), colour);
    }
    paint.rect_smooth(area(x - 1.5, at.y, 3.0, at.h), theme::HEAD);
}

/// One colour with a part of another one in it.
fn mixed(colour: Colour, with: Colour, part: f32) -> Colour {
    let mix = |a: u8, b: u8| (f32::from(a) * (1.0 - part) + f32::from(b) * part).round() as u8;
    Colour { r: mix(colour.r, with.r), g: mix(colour.g, with.g), b: mix(colour.b, with.b), a: colour.a }
}

/// The moving waveform.
#[derive(Default)]
pub struct Tape {
    /// The waveform that was drawn last, and its loudest moment, which fills the room.
    loudest: Option<(Arc<Wave>, f32)>,
    /// Kept, so that a picture asks for no new memory.
    heights: Vec<[f32; 3]>,
    line: Vec<(f32, f32)>,
}

impl Tape {
    /// `seconds` of music fit on it. `first` is the beat of 0 to 3 that has the red mark. Nothing else may be drawn over all of
    /// it: a waveform stands under the rest of the picture.
    pub fn draw(&mut self, paint: &mut Paint, at: Area, scene: &Scene, seconds: f64, first: Option<u32>) {
        let (ruler, room) = at.cut_bottom(RULER);
        paint.rect(ruler, theme::GROUND);
        if let (Some(view), Some(on)) = (View::new(scene, room, seconds), &scene.deck.on) {
            let zone = loop_shown(scene);
            let scale = paint.scale();
            paint.mirrored(room, theme::GROUND, |lines| self.waves(lines, &view, on, zone.as_ref(), scale));
            if let Some(zone) = zone {
                let x = view.x_of_frame(zone.start) as f32;
                if x >= room.x && x <= room.right() {
                    let y = room.y + EDGE;
                    paint.shape([(x, y), (x + 15.0, y), (x, y + 20.0)], theme::LOOP);
                }
            }
            if let Some(bars) = &on.bars {
                marks(paint, &view, bars, first);
            }
            // Here the sound ends that is there (rule W18).
            if let Some(x) = on.ends().map(|ends| view.x_of_frame(ends as f64) as f32) {
                bar(paint, room, x, room.y + EDGE, (3.0, room.h - 2.0 * EDGE), theme::INK);
            }
            // Where something of the track is, when it is in view.
            let find = |frame: f64| {
                let x = view.x_of_frame(frame) as f32;
                (x >= room.x - 20.0 && x <= room.right() + 20.0).then_some(x)
            };
            if let Some(x) = find(scene.deck.status.cue as f64) {
                let low = room.bottom();
                paint.shape([(x - 11.0, low), (x + 11.0, low), (x, low - 17.0)], theme::CUE);
            }
            // Slip: where the track is really going on.
            if let Some(x) = scene.deck.status.ghost.and_then(find) {
                let mut y = room.y + EDGE;
                while y < room.bottom() - EDGE {
                    bar(paint, room, x, y, (2.0, 6.0), theme::QUIET);
                    y += 12.0;
                }
            }
            line_of_now(paint, room, zone.as_ref().map(|zone| (&view, zone)));
            if let Some(bars) = &on.bars {
                numbers(paint, at, &view, bars);
            }
        } else {
            paint.rect(room, theme::GROUND);
        }
    }

    /// The sound itself: low, middle and high notes over each other, and the loop behind and over them.
    fn waves(&mut self, lines: &mut Lines, view: &View, on: &OnDeck, zone: Option<&Zone>, scale: f32) {
        let half = (view.at.h / 2.0 - EDGE).max(1.0);
        if let Some(zone) = zone {
            let (from, to) = shown(view, zone);
            lines.fill([(from, half), (to, half)], theme::LOOP.cover(if zone.on { 0.24 } else { 0.12 }));
        }
        let Some(wave) = &on.wave else { return };
        let per_second = f64::from(PER_SECOND);
        let (from, to) = view.seen();
        // What wasn't read yet stays empty (rule W7).
        let to = to.min(wave.columns.len() as f64 / per_second);
        if to <= from {
            return;
        }
        let half = half / self.loudest(wave);

        // Columns that fall on one pixel become one, their loudest. Which ones belong together depends on the track and
        // never on the place, so a peak keeps its height while it moves (rule W8).
        let step = (per_second / (view.scale * f64::from(scale))).ceil().max(1.0);
        let group = |seconds: f64| seconds * per_second / step;
        let groups = (group(from) - 0.5).floor() as i64..(group(to) + 0.5).ceil() as i64;
        self.heights.clear();
        self.heights.extend(groups.clone().map(|i| {
            let column = |i: i64| ((i.max(0) as u64).saturating_mul(step as u64) as usize).min(wave.columns.len());
            let [low, mid, high] = loudest(&wave.columns[column(i)..column(i + 1).max(column(i))]);
            [low * TALL[0], mid * TALL[1], high * TALL[2]].map(|x| x * half + 0.5)
        }));
        let place = |i: usize| (groups.start as f64 + i as f64 + 0.5) * step / per_second;

        // The loop has its own colours, and what wasn't read yet is dark (rule W18). They are cut out exactly, so their edges
        // move as smoothly as the rest. No loop goes further than what was read.
        let read = on.ends().map_or(to, |ends| (ends as f64 / view.rate).clamp(from, to));
        let mut parts =
            [(from, read, None), (0.0, 0.0, None), (0.0, 0.0, None), (read, to, Some((theme::GROUND, NOT_READ)))];
        if let Some(zone) = zone {
            let a = (zone.start / view.rate).clamp(from, read);
            let b = (zone.end / view.rate).clamp(a, read);
            parts[0].1 = a;
            parts[1] = (a, b, Some((theme::LOOP, if zone.on { 0.6 } else { 0.3 })));
            parts[2] = (b, read, None);
        }
        for (from, to, other) in parts.into_iter().filter(|(from, to, _)| to > from) {
            let index = |seconds: f64| group(seconds) - 0.5 - groups.start as f64;
            // The groups whose middle lies inside.
            let inside = (index(from).floor() + 1.0).max(0.0) as usize..index(to).ceil().max(0.0) as usize;
            for (band, colour) in [theme::LOW, theme::MID, theme::HIGH].into_iter().enumerate() {
                self.outline(view, (from, to), inside.clone(), band, &place, &index);
                let colour = other.map_or(colour, |(with, part)| mixed(colour, with, part));
                lines.fill(self.line.iter().copied(), colour);
            }
        }
    }

    /// The upper edge of one band from one moment to another, in `line`.
    fn outline(
        &mut self,
        view: &View,
        (from, to): (f64, f64),
        inside: Range<usize>,
        band: usize,
        place: &impl Fn(usize) -> f64,
        index: &impl Fn(f64) -> f64,
    ) {
        let height = |i: usize| self.heights.get(i).map_or(0.5, |h| h[band]);
        // Between the middles of two groups the edge is a straight line, also where it is cut.
        let cut = |seconds: f64| {
            let i = index(seconds).max(0.0);
            let (before, part) = (i.floor() as usize, i.fract() as f32);
            height(before) + (height(before + 1) - height(before)) * part
        };
        self.line.clear();
        self.line.push((view.x(from) as f32, cut(from)));
        self.line.extend(inside.map(|i| (view.x(place(i)) as f32, height(i))));
        self.line.push((view.x(to) as f32, cut(to)));
    }

    /// The loudest moment of the track fills the room.
    fn loudest(&mut self, wave: &Arc<Wave>) -> f32 {
        match &self.loudest {
            Some((of, loud)) if Arc::ptr_eq(of, wave) => *loud,
            _ => {
                let [low, mid, high] = loudest(&wave.columns);
                let loud = QUIETEST.max(low * TALL[0]).max(mid * TALL[1]).max(high * TALL[2]);
                self.loudest = Some((wave.clone(), loud));
                loud
            }
        }
    }
}

fn loudest(columns: &[Column]) -> [f32; 3] {
    let most = columns.iter().fold([0; 3], |most, c| [most[0].max(c.low), most[1].max(c.mid), most[2].max(c.high)]);
    most.map(f32::from)
}

/// Where a loop begins and ends on the screen, as far as it is in view.
fn shown(view: &View, zone: &Zone) -> (f32, f32) {
    let (left, right) = (f64::from(view.at.x), f64::from(view.at.right()));
    let from = view.x_of_frame(zone.start).clamp(left, right);
    let to = view.x_of_frame(zone.end).clamp(left, right);
    (from as f32, to as f32)
}

/// A short mark at both edges for each beat.
fn marks(paint: &mut Paint, view: &View, bars: &Bars, first: Option<u32>) {
    let near = gap(&bars.beats).map_or(0.0, |gap| gap / view.rate * view.scale) as f32;
    // From far away the white marks go, before they become a grey band.
    let some = ((near - 6.0) / 6.0).clamp(0.0, 1.0);
    let room = view.at;
    for (x, red) in view.beats(bars, first) {
        let (size, colour) = if red { (RED, theme::FIRST) } else { (WHITE, theme::INK.cover(0.8 * some)) };
        bar(paint, room, x, room.y, size, colour);
        bar(paint, room, x, room.bottom() - size.1, size, colour);
    }
}

/// Under the waveform: how many beats it is from now to there.
fn numbers(paint: &mut Paint, at: Area, view: &View, bars: &Bars) {
    let Some(now) = bars.beats.number(view.place * view.rate, None) else { return };
    let mut last = view.now as f32 + 26.0;
    for beats in [4_u32, 8, 16, 32, 64] {
        let Some(place) = bars.beats.place(now + f64::from(beats), None) else { return };
        let x = view.x_of_frame(place) as f32;
        if x - last < 34.0 || x > at.right() - 150.0 || place > view.length * view.rate {
            continue;
        }
        let words = area(x - 40.0, at.bottom() - RULER + 8.5, 80.0, 19.0);
        paint.words(words, Align::Middle, Style::new(19.0, theme::QUIET), &beats.to_string());
        last = x;
    }
}

/// The beats of both players on two lines, ten beats wide. Red over red: the bars are together (rule W15).
pub fn meter(paint: &mut Paint, at: Area, scene: &Scene, first: Option<u32>) {
    let own = if scene.other.is_some() { 0.88 } else { 0.65 };
    let line = |paint: &mut Paint, part: f32, master: bool| {
        let y = at.y + at.h * part;
        paint.rect_smooth(area(at.x, y, at.w, 4.0), if master { theme::MASTER } else { theme::PICK });
        y
    };
    let tick = |paint: &mut Paint, x: f32, y: f32, red: bool| {
        let (size, colour) = if red { ((3.0, 22.0), theme::FIRST) } else { ((2.0, 13.0), theme::INK) };
        bar(paint, at, x, y - size.1, size, colour);
    };
    // Ten beats of ours are as wide as the line. Without a BPM of ours, ten of the other one.
    let fine = |bpm: &f64| bpm.is_finite() && *bpm > 0.0;
    let bpm = scene.bpm().filter(fine).or(scene.other.map(|other| other.bpm).filter(fine));
    if let Some(other) = scene.other {
        let y = line(paint, 0.42, other.master);
        if let (Some(bpm), true, true) = (bpm, fine(&other.bpm), other.beat.is_finite()) {
            let near = f64::from(at.w) / 10.0 * bpm / other.bpm;
            let now = f64::from(at.x + (at.w / 2.0).round());
            let reach = f64::from(at.w) / 2.0 / near;
            // Far too close to tell apart: that is a mistake somewhere, and no picture.
            if near >= 2.0 {
                let from = (other.beat - reach).ceil().max(0.0) as i64;
                for n in from..=(other.beat + reach).floor() as i64 {
                    tick(paint, (now + (n as f64 - other.beat) * near) as f32, y, n % 4 == 0);
                }
            }
        }
    }
    let y = line(paint, own, scene.master());
    let bars = scene.deck.on.as_ref().and_then(|on| on.bars.as_ref());
    if let (Some(bars), Some(bpm)) = (bars, scene.bpm().filter(fine).or_else(|| heard(scene)))
        && let Some(view) = View::new(scene, at, 600.0 / bpm)
    {
        for (x, red) in view.beats(bars, first) {
            tick(paint, x, y, red);
        }
    }
    line_of_now(paint, at, None);
}

/// The BPM of the beats themselves, for a track whose beats are known without a BPM.
fn heard(scene: &Scene) -> Option<f64> {
    let on = scene.deck.on.as_ref()?;
    let gap = gap(&on.bars.as_ref()?.beats)?;
    Some(60.0 * f64::from(on.rate) / gap * (1.0 + scene.deck.status.tempo)).filter(|bpm| bpm.is_finite() && *bpm > 0.0)
}

/// A key that goes well with the one of the master, when that is another player.
pub fn fits(scene: &Scene, key: Option<Key>) -> bool {
    !scene.master() && matches!((key, scene.master_key()), (Some(a), Some(b)) if a.goes_with(b))
}
