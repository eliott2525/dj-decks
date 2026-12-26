//! What the lists look like. Every place and size is from `screen.css` of the approved prototype.
use crate::{ASKED, Browse, HOLD, LETTER, Press, kind::Kind, within};
use deck_catalogue::{By, Song, SongId, Source};
use deck_look::{
    Scene, Wish,
    card::{CardOf, Layout, card},
    icons,
    parts::{
        SOON, Size, bpm_box, clock, key_heard, key_text, percent, player_box, range_text, source_says, source_tile,
        thousands, what_it_is,
    },
    theme,
};
use deck_paint::{ABOVE, Align, Area, BELOW, Colour, HIGH, Icon, Paint, Style, WIDE, area};
use decks_wave::Column;

const TOP: f32 = 90.0;
const KINDS: f32 = 90.0;
const PANE: f32 = 420.0;
const TITLES: f32 = 48.0;
const STRIP: f32 = 94.0;
const BOARD: f32 = 222.0;
/// Between the top and the line at the bottom.
const MIDDLE: f32 = HIGH - TOP - STRIP;
/// The columns that have the same width in every list.
const PREVIEW: f32 = 240.0;
const BPM: f32 = 96.0;
const KEY: f32 = 72.0;
/// The small cover in a row, and the height of the small waveform with the room above it.
const SMALL: f32 = 48.0;
/// Songs that the right side shows for a name.
pub const INSIDE: usize = 14;
/// Letters of a long text that the search shows: the end of it is what you are typing.
const TYPED: usize = 22;

/// How high all rows are together.
pub const fn list_high(search: bool) -> f32 {
    if search { MIDDLE - TITLES - BOARD } else { MIDDLE - TITLES }
}

/// Where the columns stand. What isn't shown has no place.
#[derive(Clone, Copy)]
struct Columns {
    preview: Option<Area>,
    title: Area,
    artist: Option<Area>,
    bpm: Area,
    key: Area,
}

impl Columns {
    fn new(row: Area, preview: bool, artist: bool) -> Columns {
        let (preview, rest) = if preview { row.cut_left(PREVIEW) } else { (Area::default(), row) };
        let (key, rest) = rest.cut_right(KEY);
        let (bpm, rest) = rest.cut_right(BPM);
        let (title, singer) = rest.cut_left(if artist { rest.w * 1.55 / 2.55 } else { rest.w });
        Columns { preview: (preview.w > 0.0).then_some(preview), title, artist: artist.then_some(singer), bpm, key }
    }
}

/// The room for words in a cell.
fn inner(cell: Area) -> Area {
    cell.grow(-12.0, 0.0)
}

/// An icon of this size in the middle of the height, from the left side on.
fn icon(paint: &mut Paint, at: Area, size: f32, icon: &Icon, colour: Colour) {
    paint.lines(icon, area(at.x, at.y + (at.h - size) / 2.0, size, size), icons::STROKE, colour);
}

/// The white key with bold words: `Load`.
fn white_key(paint: &mut Paint, at: Area, words: &str) {
    paint.rect(at, theme::INK);
    paint.words(at, Align::Middle, Style::new(25.0, theme::GROUND).bold(), words);
}

impl Browse {
    pub fn draw(&mut self, scene: &Scene, paint: &mut Paint, wishes: &mut Vec<Wish>) {
        self.catch_up(scene);
        self.ask_for(scene, wishes);
        self.keys.clear();
        paint.rect(area(0.0, 0.0, WIDE, HIGH), theme::GROUND);
        self.head(paint);
        let mut middle = area(0.0, TOP, WIDE, MIDDLE);
        if self.search {
            let (board, rest) = middle.cut_bottom(BOARD);
            self.board(paint, board);
            middle = rest;
        } else {
            let (kinds, rest) = middle.cut_left(KINDS);
            self.kinds(paint, kinds);
            middle = rest;
        }
        if self.pane() {
            let (pane, rest) = middle.cut_right(PANE);
            self.right_side(scene, paint, pane);
            middle = rest;
        }
        let (titles, list) = middle.cut_top(TITLES);
        self.titles(paint, titles);
        self.list(scene, paint, list);
        self.says(scene, paint, list);
        if let Some((letter, since)) = &self.letter
            && within(Some(*since), scene.now, LETTER)
        {
            let style = Style::new(96.0, theme::INK).bold();
            let (x, y) = middle.middle();
            let (w, h) = (paint.width(style, letter) + 68.0, 120.0);
            let at = area(x - w / 2.0, y - h / 2.0, w, h);
            paint.rect(at, theme::RAISED_2);
            paint.words(at, Align::Middle, style, letter);
        }
        self.strip(scene, paint);
        self.asks_you(scene, paint);
    }

    /// Asks for the pictures of the songs that are on the screen or one page away, each once. The program answers the
    /// newest question first, so the most important one comes last.
    fn ask_for(&mut self, scene: &Scene, wishes: &mut Vec<Wish>) {
        self.asks.begin();
        // While the list runs, nobody can look at a cover, and there would be hundreds of them.
        if !self.can_load()
            || self.letter.as_ref().is_some_and(|(_, since)| scene.now.saturating_sub(*since) < LETTER / 3)
        {
            return;
        }
        let rows = if self.naming() { 0 } else { self.rows() };
        let (from, to) = (self.top, (self.top + rows).min(self.songs.len()));
        let some = |from: usize, to: usize| self.songs.get(from..to).unwrap_or_default().iter().copied();
        let mut songs: Vec<SongId> = Vec::with_capacity(3 * rows + 2);
        if self.pane() || self.preview {
            songs
                .extend(some(from.saturating_sub(rows), from).rev().chain(some(to, (to + rows).min(self.songs.len()))));
            songs.extend(some(from, to).rev());
        }
        // The question shows it too.
        songs.extend(self.song().filter(|_| self.pane() || self.preview || scene.playing()));
        songs.extend(self.question.map(|q| q.song));
        for song in songs {
            if self.asks.want_cover(song, scene.now) {
                wishes.push(Wish::Cover(song));
            }
            if self.preview && self.asks.want_small(song, scene.now) {
                wishes.push(Wish::Small(song));
            }
        }
    }

    fn head(&mut self, paint: &mut Paint) {
        paint.rect(area(0.0, 0.0, WIDE, TOP), theme::RAISED);
        source_tile(paint, area(0.0, 0.0, 90.0, TOP), &self.source);
        let back = area(90.0, 0.0, 84.0, TOP);
        icon(paint, back.grow(-27.0, 0.0), 30.0, &icons::BACK, theme::INK);
        self.keys.add(back, Press::Back);
        let right = if self.search { WIDE - 20.0 } else { 1006.0 };
        let name = match &self.name {
            _ if self.search => "Search".into(),
            Some(name) if self.kind == Kind::Bpm => format!("BPM {}", name.words),
            Some(name) => name.words.clone(),
            None => self.kind.words().into(),
        };
        let room = area(174.0, 0.0, right - 174.0, TOP);
        let mut end = paint.words(room, Align::Left, Style::new(28.0, theme::INK), &name).right();
        if self.search {
            let many = self.text.chars().count();
            let mut text: String = self.text.chars().skip(if many > TYPED { many + 1 - TYPED } else { 0 }).collect();
            if many > TYPED {
                text.insert(0, '…');
            }
            let x = end + 28.0;
            let style = Style::new(34.0, theme::INK).bold();
            let wide = paint.width(style, &text.to_uppercase());
            paint.words(area(x, 0.0, wide + 1.0, TOP), Align::Left, style, &text.to_uppercase());
            paint.rect(area(x + wide + 5.0, (TOP - 34.0) / 2.0, 2.0, 34.0), theme::PICK);
            end = x + wide + 8.0;
        } else {
            for (x, words, on, press) in
                [(1026.0, "Preview", self.preview, Press::Preview), (1156.0, "Info", self.info, Press::Info)]
            {
                let at = area(x, 0.0, 124.0, TOP);
                paint.rect(at, if on { theme::PICK } else { theme::RAISED_2 });
                paint.words(at, Align::Middle, Style::new(21.0, theme::INK), words);
                paint.rect(area(x + 34.0, TOP - 4.0, 56.0, 4.0), if on { theme::INK } else { theme::FAINT });
                self.keys.add(at, press);
            }
        }
        // Songs that were found can be used at once. This says that more of them come (rule N2).
        if let Source::Reading { kind, songs, .. } = &self.source
            && !self.all.songs().is_empty()
        {
            let what = what_it_is(*kind);
            let words = format!("Reading {what}, {} songs", thousands((*songs).max(self.all.songs().len())));
            let room = area(end + 28.0, 0.0, right - end - 28.0, TOP);
            if room.w > 120.0 {
                paint.words(room, Align::Right, Style::new(19.0, theme::QUIET), &words);
            }
        }
    }

    fn kinds(&mut self, paint: &mut Paint, at: Area) {
        paint.rect(at, theme::RAISED);
        for (cell, kind) in at.rows(Kind::ALL.len(), 0.0).zip(Kind::ALL) {
            let on = kind == self.kind;
            if on {
                paint.rect(cell, theme::PICK);
            }
            paint.rect(area(cell.x, cell.bottom() - 1.0, cell.w, 1.0), theme::GROUND);
            let ink = if on { theme::INK } else { theme::QUIET };
            let top = cell.y + (cell.h - 49.0) / 2.0;
            paint.lines(kind.icon(), area(cell.x + (cell.w - 28.0) / 2.0, top, 28.0, 28.0), icons::STROKE, ink);
            paint.words(area(cell.x, top + 33.0, cell.w, 16.0), Align::Middle, Style::new(16.0, ink), kind.words());
            self.keys.add(cell, Press::Kind(kind));
        }
    }

    /// The columns of this list, for a line of it.
    fn columns(&self, row: Area) -> Columns {
        let preview = self.preview && !self.naming();
        // With both sides open there is no room for the artist. The right side says it.
        Columns::new(row, preview, !(preview && self.pane()))
    }

    /// The heads of the columns. A touch sorts by one of them.
    fn titles(&mut self, paint: &mut Paint, at: Area) {
        paint.rect(at, theme::RAISED_2);
        let (naming, order) = (self.naming(), self.order());
        let columns = self.columns(at);
        let line = |paint: &mut Paint, cell: Area| {
            paint.rect(area(cell.right() - 1.0, cell.y, 1.0, cell.h), theme::GROUND);
        };
        let quiet = Style::new(19.0, theme::QUIET);
        if let Some(cell) = columns.preview {
            paint.words(inner(cell), Align::Left, quiet, "Preview");
            line(paint, cell);
        }
        let mut heads = vec![(Some(columns.title), By::Title, if naming { self.kind.words() } else { "Track" })];
        if !naming {
            heads.push((columns.artist, By::Artist, "Artist"));
            heads.push((Some(columns.bpm), By::Bpm, "BPM"));
            heads.push((Some(columns.key), By::Key, "Key"));
        }
        for (cell, by, words) in heads {
            let Some(cell) = cell else { continue };
            let on = order.by == Some(by) && !naming;
            let style = quiet.colour(if on { theme::INK } else { theme::QUIET });
            let mut x = paint.words(inner(cell), Align::Left, style, words).right() + 9.0;
            if by == By::Title {
                let nothing = self.search && self.text.is_empty() || self.all.songs().is_empty();
                let many = if nothing { String::new() } else { thousands(self.many()) };
                let room = area(x, cell.y, cell.right() - x, cell.h);
                x = paint.words(room, Align::Left, quiet.colour(theme::FAINT), &many).right() + 9.0;
            }
            line(paint, cell);
            if naming {
                continue;
            }
            // Up is from the first to the last.
            let (top, bottom) = (cell.y + (cell.h - 9.0) / 2.0, cell.y + (cell.h + 9.0) / 2.0);
            let (tip, base) = if on && order.down { (bottom, top) } else { (top, bottom) };
            let colour = if on { theme::PICK } else { theme::LINE };
            paint.shape([(x, base), (x + 12.0, base), (x + 6.0, tip)], colour);
            self.keys.add(cell, Press::Head(by));
        }
    }

    fn list(&mut self, scene: &Scene, paint: &mut Paint, at: Area) {
        let (rows, many) = (self.rows(), self.many());
        for (i, row) in at.rows(rows, 0.0).enumerate() {
            let line = self.top + i;
            if line >= many {
                break;
            }
            let chosen = line == self.at;
            paint.rect(row, if line % 2 == 1 { theme::RAISED } else { theme::GROUND });
            if chosen {
                paint.rect(row, if self.can_load() { theme::PICK } else { theme::RAISED_2 });
                paint.rect(area(row.x, row.y, row.w * self.held_part(scene), row.h), theme::GO);
            }
            self.keys.add(row, Press::Row(i));
            if self.naming() {
                self.name_row(paint, row, line, chosen);
            } else if let Some(id) = self.songs.get(line).copied() {
                self.song_row(scene, paint, row, id, chosen);
            }
        }
        // Where this page stands in the list. It never gets shorter than a finger can see.
        if many > rows {
            let high = (at.h * rows as f32 / many as f32).max(24.0);
            let part = self.top as f32 / (many - rows) as f32;
            paint.rect(area(at.right() - 5.0, at.y + (at.h - high) * part, 5.0, high), theme::QUIET);
        }
    }

    fn name_row(&self, paint: &mut Paint, row: Area, line: usize, chosen: bool) {
        let Some(name) = self.names().get(line) else { return };
        let columns = self.columns(row);
        let cell = inner(columns.title);
        icon(paint, cell, 22.0, self.kind.icon(), theme::INK);
        let (_, words) = cell.cut_left(28.0);
        paint.words(words, Align::Left, Style::new(24.0, theme::INK), &name.words);
        let style = Style::new(24.0, if chosen { theme::INK } else { theme::QUIET });
        // A big number goes to the left, where nothing stands.
        let wide = paint.width(style, &name.many.to_string()).max(KEY - 16.0);
        let at = area(columns.key.right() - 8.0 - wide, row.y, wide, row.h);
        paint.words(at, Align::Middle, style, &name.many.to_string());
    }

    fn song_row(&mut self, scene: &Scene, paint: &mut Paint, row: Area, id: SongId, chosen: bool) {
        let all = self.all.clone();
        let Some(song) = all.song(id) else { return };
        let columns = self.columns(row);
        // Pulled out: the names can be read, but nothing can be done with them (rule N3).
        let (ink, quiet) = match (self.can_load(), chosen) {
            (true, _) => (theme::INK, theme::QUIET),
            (false, true) => (theme::QUIET, theme::QUIET),
            (false, false) => (theme::FAINT, theme::FAINT),
        };
        if let Some(at) = columns.preview {
            self.preview(paint, at, id);
        }
        let green = if chosen { theme::GO_ON_PICK } else { theme::GO };
        let was = self.history.green.contains(&id) && self.can_load();
        let named = if was { green } else { ink };
        let cell = inner(columns.title);
        icon(paint, cell, 22.0, &icons::NOTE, named);
        let (_, words) = cell.cut_left(28.0);
        paint.words(words, Align::Left, Style::new(24.0, named), &song.title);
        if let Some(cell) = columns.artist {
            let style = Style::new(24.0, if chosen { ink } else { quiet });
            paint.words(inner(cell), Align::Left, style, &song.artist);
        }
        let bpm = song.bpm.map_or("–".into(), |bpm| format!("{bpm:.1}"));
        paint.words(inner(columns.bpm), Align::Right, Style::new(24.0, ink), &bpm);
        let goes = self.can_load() && self.goes_well(scene, id, song);
        let style = Style::new(24.0, if goes { green } else { ink });
        paint.words(columns.key, Align::Middle, style, &key_text(song.key));
        if chosen && self.load.is_some() && !self.pane() {
            let here = area(row.right() - 322.0, row.y + 3.0, 150.0, row.h - 6.0);
            white_key(paint, here, "Load");
            self.keys.add(here, Press::Here);
        } else if chosen && !self.pane() && scene.playing() && within(self.asked, scene.now, ASKED) {
            // The key on the right says it when it is there (rule Q2).
            let here = area(row.right() - 362.0, row.y + 3.0, 190.0, row.h - 6.0);
            paint.rect(here, theme::MASTER);
            paint.words(here, Align::Middle, Style::new(25.0, theme::GROUND).bold(), "Hold to load");
        }
    }

    /// Another song, with a key that goes well with the master (rule L10).
    fn goes_well(&self, scene: &Scene, id: SongId, song: &Song) -> bool {
        self.key_beside(scene, id).zip(song.key).is_some_and(|(master, key)| key.goes_with(master))
    }

    /// The key that this song must go with. None when it is the master itself.
    fn key_beside(&self, scene: &Scene, id: SongId) -> Option<deck_catalogue::Key> {
        let own = scene.deck.on.as_ref().and_then(|on| on.id);
        if scene.master() && own == Some(id) { None } else { scene.master_key() }
    }

    /// The small waveform and the cover in front of a row. While they aren't there, their place is.
    fn preview(&mut self, paint: &mut Paint, at: Area, id: SongId) {
        paint.rect(at, Colour::hex(0));
        let (cover, wave) = at.cut_right(SMALL);
        let top = at.y + (at.h - SMALL) / 2.0;
        if let Some(Some(columns)) = self.asks.small.get(id) {
            small_wave(paint, area(wave.x, top + 5.0, wave.w, SMALL - 5.0), columns);
        }
        let square = self.asks.cover(id).map(|cover| &cover.small);
        self.covers.draw(paint, area(cover.x, top, SMALL, SMALL), square);
    }

    /// Everything about the song you are on, or what is behind the name you are on (rule L9).
    fn right_side(&mut self, scene: &Scene, paint: &mut Paint, at: Area) {
        paint.rect(at, theme::RAISED);
        paint.rect(area(at.x, at.y, 2.0, at.h), theme::PICK);
        let all = self.all.clone();
        if self.naming() {
            paint.clip(at, |paint| {
                let rows = area(at.x + 18.0, at.y + 10.0, at.w - 36.0, INSIDE as f32 * 38.0).rows(INSIDE, 0.0);
                for (row, song) in rows.zip(self.inside.iter().filter_map(|id| all.song(*id))) {
                    icon(paint, row, 20.0, &icons::NOTE, theme::QUIET);
                    let (_, words) = row.cut_left(28.0);
                    paint.words(words, Align::Left, Style::new(22.0, theme::QUIET), &song.title);
                }
            });
            return;
        }
        let Some((id, song)) = self.song().and_then(|id| Some((id, all.song(id)?))) else { return };
        let of = CardOf { song, cover: self.asks.cover(id), with: self.key_beside(scene, id) };
        card(paint, at, Layout::Beside, of, &mut self.covers);
        let key = area(at.x + 20.0, at.bottom() - 78.0, at.w - 40.0, 62.0);
        if !self.can_load() {
            paint.rect(key, theme::RAISED_2);
            paint.words(key, Align::Middle, Style::new(25.0, theme::FAINT).bold(), "Load");
            return;
        }
        white_key(paint, key, "");
        if within(self.asked, scene.now, ASKED) {
            paint.rect(key, theme::MASTER);
        }
        paint.rect(area(key.x, key.y, key.w * self.held_part(scene), key.h), theme::GO);
        let words = if scene.playing() { "Hold to load" } else { "Load" };
        paint.words(key, Align::Middle, Style::new(25.0, theme::GROUND).bold(), words);
        self.keys.add(key, Press::Load);
    }

    /// How much of the hold is done, from 0 to 1.
    fn held_part(&self, scene: &Scene) -> f32 {
        (self.held_for(scene).unwrap_or(0) as f32 / HOLD as f32).min(1.0)
    }

    /// Words in the middle of a list with nothing in it, or of a stick that was pulled out (rules N1 to N6).
    fn says(&mut self, scene: &Scene, paint: &mut Paint, at: Area) {
        let source = source_says(&self.source, self.all.songs().len());
        let gone = self.source.is_away();
        if source.is_none() && self.many() > 0 {
            return;
        }
        let (first, second) = match source {
            Some(says) => says,
            None => (self.nothing(), String::new()),
        };
        let can_open = matches!(self.source, Source::None) && scene.can_open;
        let (x, y) = at.middle();
        let style = Style::new(24.0, theme::QUIET);
        if gone && self.many() > 0 {
            // The songs can still be read around it.
            let wide = (paint.width(style, &first) + 68.0).min(at.w);
            let around = area(x - wide / 2.0, y - 36.0, wide, 72.0);
            paint.rect(around, theme::RAISED_2);
            paint.frame(around, 2.0, theme::LINE);
            paint.words(around.grow(-20.0, 0.0), Align::Middle, style.colour(theme::INK), &first);
            return;
        }
        let room = at.grow(-20.0, 0.0);
        let high = 24.0 + if second.is_empty() { 0.0 } else { 34.0 } + if can_open { 86.0 } else { 0.0 };
        let mut top = y - high / 2.0;
        paint.words(area(room.x, top, room.w, 24.0), Align::Middle, style, &first);
        top += 34.0;
        if !second.is_empty() {
            paint.words(area(room.x, top, room.w, 24.0), Align::Middle, Style { size: 21.0, ..style }, &second);
            top += 34.0;
        }
        if can_open {
            let key = area(x - 170.0, top + 14.0, 340.0, 62.0);
            white_key(paint, key, "Open a folder of music");
            self.keys.add(key, Press::Open);
        }
    }

    /// Why this list has nothing in it, when the source has songs.
    fn nothing(&self) -> String {
        if self.search {
            return if self.text.trim().is_empty() { "Title, artist or BPM" } else { "Nothing found" }.into();
        }
        if self.name.is_some() {
            return "Nothing in this list".into();
        }
        match self.kind {
            Kind::History => "No track played yet".into(),
            Kind::Matching => match self.with {
                Some((key, bpm)) => format!("Nothing goes with {} at {bpm:.1} BPM", key_text(Some(key))),
                None => "Load a track with a BPM and a key first".into(),
            },
            Kind::Playlist => "No playlists".into(),
            Kind::Bpm => "No song has a BPM".into(),
            Kind::Key => "No song has a key".into(),
            Kind::Track | Kind::Artist | Kind::Added => "No songs".into(),
        }
    }

    /// The letters of the search. Only those that lead to a song are lit (rule S3).
    fn board(&mut self, paint: &mut Paint, at: Area) {
        paint.rect(at, theme::RAISED);
        let letters = |from: char, to: char| (from..=to).map(|c| (Press::Type(c), 1.0));
        let lines: [Vec<(Press, f32)>; 3] = [
            letters('0', '9').chain([(Press::Delete, 3.0)]).collect(),
            letters('a', 'm').collect(),
            letters('n', 'z').chain([(Press::Type(' '), 2.0)]).collect(),
        ];
        for (row, line) in at.grow(-6.0, -6.0).rows(lines.len(), 0.0).zip(lines) {
            let part = row.w / line.iter().map(|(_, parts)| parts).sum::<f32>();
            let mut rest = row;
            for (press, parts) in line {
                let (cell, others) = rest.cut_left(part * parts);
                rest = others;
                let (lit, words, size) = match press {
                    Press::Type(' ') => (self.next.space, "Space".into(), 23.0),
                    Press::Type(c) => (self.next.letters.contains(&c), c.to_ascii_uppercase().to_string(), 32.0),
                    _ => (!self.text.is_empty(), "Delete".into(), 23.0),
                };
                if lit {
                    let on = self.down.as_ref().is_some_and(|down| down.on == press);
                    paint.rect(cell.grow(-4.0, -4.0), if on { theme::PICK } else { theme::RAISED_2 });
                    self.keys.add(cell, press);
                }
                let style = Style::new(size, if lit { theme::INK } else { theme::LINE });
                paint.words(cell, Align::Middle, style, &words);
            }
        }
    }

    /// What plays, in one line. A touch goes to the waveform.
    fn strip(&mut self, scene: &Scene, paint: &mut Paint) {
        let at = area(0.0, HIGH - STRIP, WIDE, STRIP);
        paint.rect(at, theme::GROUND);
        paint.rect(area(at.x, at.y, at.w, 1.0), theme::RAISED_2);
        self.keys.add(at, Press::Strip);
        // The middle of what stands under the line.
        let middle = at.y + 2.0 + (at.h - 2.0) / 2.0;
        let box_of = |x: f32, w: f32, h: f32| area(x, middle - h / 2.0, w, h);
        player_box(paint, box_of(20.0, 62.0, 66.0), Size::Strip, scene.player);
        bpm_box(paint, box_of(1134.0, 132.0, 66.0), Size::Strip, scene);

        let status = &scene.deck.status;
        let on = scene.deck.on.as_ref();
        let top = middle - 36.0;
        paint.words(area(100.0, top, 200.0, 17.0), Align::Left, Style::new(17.0, theme::QUIET), "Remain");
        let left = on.filter(|on| on.rate > 0).map(|on| {
            let frames = (on.frames.max(on.read) as f64 - scene.deck.place.max(0.0)).max(0.0);
            frames / f64::from(on.rate) / (1.0 + status.tempo).max(0.01)
        });
        let ink = match left {
            _ if on.is_none() => theme::FAINT,
            Some(left) if scene.playing() && left < SOON => theme::MASTER,
            _ => theme::INK,
        };
        let style = Style::new(50.0, ink);
        let y = top + 47.0 + (ABOVE - BELOW) / 2.0 * style.size;
        let end = paint.text(100.0, y, style, &clock(left.unwrap_or(0.0), true));

        let own = on.and_then(|on| on.song.key);
        let tempo = percent(if status.tempo.is_finite() { status.tempo } else { 0.0 }, 2);
        let style = Style::new(24.0, theme::INK);
        let fits = !scene.master() && scene.master_key().zip(own).is_some_and(|(a, b)| b.goes_with(a));
        // The dash for a key that nobody knows would look like a minus in front of the tempo.
        let key = if own.is_some() { key_heard(own, status) } else { String::new() };
        let wide = paint.width(style, &key) + 16.0 + paint.width(style, &tempo);
        let pair = area(1116.0 - wide, middle - 30.5, wide, 61.0);
        let small = Style::new(19.0, if status.key_lock { theme::FIRST } else { theme::FAINT });
        paint.words(area(pair.x, pair.y, 60.0, 25.0), Align::Left, small, "MT");
        let range = range_text(status.tempo);
        let range_wide = paint.width(small, range) + 24.0;
        let range_at = area(pair.right() - range_wide, pair.y, range_wide, 25.0);
        paint.rect(range_at, theme::RAISED_2);
        paint.words(range_at, Align::Middle, small.colour(theme::INK), range);
        let (_, low) = pair.cut_top(37.0);
        paint.words(low, Align::Left, style.colour(if fits { theme::GO } else { theme::INK }), &key);
        paint.words(low, Align::Right, style, &tempo);

        let whole = area(end + 18.0, middle - 35.0, pair.x - end - 36.0, 70.0);
        // What is wrong with the song that was chosen last, with the buttons or with the source (rule M1).
        match scene.deck.refused.as_ref().map(|(_, why)| why).or(scene.fault.as_ref()) {
            Some(words) => {
                let _ = paint.words(whole, Align::Middle, Style::new(24.0, theme::MASTER), words);
            }
            None => self.whole.draw(paint, whole, Size::Strip, scene),
        }
    }

    /// The question before a track that plays is replaced (rule Q3).
    fn asks_you(&mut self, scene: &Scene, paint: &mut Paint) {
        let Some(question) = self.question else { return };
        let all = self.all.clone();
        let Some(song) = all.song(question.song) else { return };
        let screen = area(0.0, 0.0, WIDE, HIGH);
        paint.rect(screen, Colour::hex(0).cover(0.62));
        self.keys.add(screen, Press::Beside);
        let at = area(310.0, 213.0, 660.0, 294.0);
        paint.rect(at, theme::RAISED_2);
        paint.frame(at, 2.0, theme::LINE);
        self.keys.add(at, Press::Nothing);
        let room = at.grow(-30.0, -30.0);
        let words = format!("Player {} is playing. Replace the track?", scene.player);
        paint.words(area(room.x, room.y, room.w, 36.0), Align::Left, Style::new(30.0, theme::INK).bold(), &words);
        let line = area(room.x, room.y + 60.0, room.w, 72.0);
        let (cover, rest) = line.cut_left(72.0);
        self.covers.draw(paint, cover, self.asks.cover(question.song).map(|cover| &cover.big));
        paint.words(rest.cut_left(18.0).1, Align::Left, Style::new(26.0, theme::INK), &song.title);
        let answers = area(room.x, room.bottom() - 78.0, room.w, 78.0);
        for (at, load) in answers.columns(2, 14.0).zip([false, true]) {
            let on = question.load == load;
            paint.rect(at, if on { theme::PICK } else { theme::RAISED });
            let mut style = Style::new(27.0, theme::INK);
            if on {
                style = style.bold();
            } else {
                paint.frame(at, 2.0, theme::LINE);
            }
            paint.words(at, Align::Middle, style, if load { "Load" } else { "Cancel" });
            self.keys.add(at, Press::Answer(load));
        }
    }
}

/// Low notes in blue, with the others in white in front of them.
fn small_wave(paint: &mut Paint, at: Area, columns: &[Column]) {
    let low = |c: &Column| f32::from(c.low) * 1.25;
    let high = |c: &Column| (f32::from(c.mid) * 0.85).max(f32::from(c.high) * 0.6);
    // A quiet song fills the height too, and silence doesn't.
    let most = columns.iter().map(|c| low(c).max(high(c))).fold(60.0, f32::max) / 0.96;
    for (cell, column) in at.columns(columns.len(), 0.0).zip(columns) {
        for (part, colour) in [(low(column) / most, theme::LOW), (high(column) / most, theme::HIGH)] {
            let tall = part * at.h;
            paint.rect_smooth(area(cell.x, at.bottom() - tall, cell.w * 0.78, tall), colour);
        }
    }
}
