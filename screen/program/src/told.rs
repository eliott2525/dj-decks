//! What the robot answers to `state`: what is on the screen and on the deck, as JSON.
use crate::show::Show;
use deck_catalogue::{Song, SongId, Source, SourceKind};
use deck_core::State;
use deck_face::{Deck, OVER, OnDeck, Open, Screen};
use deck_live::Report;
use serde_json::{Map, Value, json};

/// A number that JSON can hold, without the last digits of a calculation. Anything else is null.
fn number(x: f64) -> Value {
    json!(if x.is_finite() { Some((x * 1e6).round() / 1e6) } else { None })
}

fn short(x: f32) -> Value {
    number((f64::from(x) * 100.0).round() / 100.0)
}

fn song(song: &Song, id: Option<SongId>) -> Value {
    json!({
        "id": id, "title": song.title, "artist": song.artist, "bpm": song.bpm.map(number),
        "key": song.key.map(|key| key.to_string()), "seconds": number(song.seconds),
    })
}

/// The screen: all of `Seen`, the words with their places, and the source.
pub fn screen(show: &Show) -> Map<String, Value> {
    let seen = show.seen();
    let with_id = |id: SongId| show.songs().song(id).map(|found| song(found, Some(id)));
    let down = if show.setup().body { OVER } else { 0.0 };
    let said = show.paint().said().iter().map(|said| {
        let (at, style) = (said.at, said.style);
        json!({
            "text": said.text, "at": [short(at.x), short(at.y - down), short(at.w), short(at.h)],
            "size": short(style.size), "bold": style.bold, "colour": format!("#{:06x}", style.colour.rgb()),
            "covers": short(f32::from(style.colour.a) / 255.0),
        })
    });
    let mut told = Map::new();
    let mut put = |name: &str, value: Value| told.insert(name.into(), value);
    put(
        "screen",
        json!(match seen.screen {
            Screen::Wave => "wave",
            Screen::Browse => "browse",
            Screen::Search => "search",
        }),
    );
    put(
        "open",
        json!(match seen.open {
            Open::Nothing => "nothing",
            Open::Loops => "loops",
            Open::Jumps => "jumps",
            Open::Grid => "grid",
            Open::Details => "details",
        }),
    );
    put("width", number(seen.width));
    put("first", json!(seen.first));
    let list = seen.list;
    put(
        "list",
        json!({
            "kind": list.kind, "name": list.name, "naming": list.naming, "many": list.many, "chosen": list.chosen,
            "top": list.top, "song": list.song.and_then(with_id), "typed": list.typed,
        }),
    );
    put(
        "question",
        seen.question.map_or(Value::Null, |asked| json!({ "song": with_id(asked.song), "load": asked.load })),
    );
    put("said", said.collect());
    let (fault, waiting) = show.fault();
    put("fault", json!(fault.map(|words| &**words)));
    put("waiting", json!(waiting));
    put("source", source(show.source(), show.songs().songs().len()));
    put("panics", json!(show.panics));
    told
}

fn source(source: &Source, songs: usize) -> Value {
    let of = |is: &str, name: &str, kind: SourceKind| {
        let (kind, player) = match kind {
            SourceKind::Prepared => ("prepared", None),
            SourceKind::Folder => ("folder", None),
            SourceKind::Player(number) => ("player", Some(number)),
        };
        json!({ "is": is, "name": name, "kind": kind, "player": player, "songs": songs })
    };
    match source {
        Source::None => json!({ "is": "none", "songs": songs }),
        Source::Reading { name, kind, songs: found } => {
            let mut value = of("reading", name, *kind);
            value["found"] = json!(found);
            value
        }
        Source::Ready { name, kind } => of("ready", name, *kind),
        Source::Gone { name, kind } => of("gone", name, *kind),
        Source::Silent { name, kind } => of("silent", name, *kind),
        Source::Unreadable { name, kind, why } => {
            let mut value = of("unreadable", name, *kind);
            value["why"] = json!(why);
            value
        }
    }
}

pub fn state_name(state: State) -> &'static str {
    match state {
        State::Empty => "empty",
        State::Paused => "paused",
        State::Playing => "playing",
        State::Previewing => "previewing",
    }
}

/// The deck as it is heard, and what was counted. It doesn't need the screen, so it also answers while that stands still.
/// `coming` and `refused` are known by the screen alone.
pub fn deck(deck: &Deck, report: &Report, tempo_put: f64) -> Map<String, Value> {
    let status = &deck.status;
    let on: Option<&OnDeck> = deck.on.as_deref();
    let rate = on.map_or(0.0, |on| f64::from(on.rate));
    let seconds = |frames: f64| if rate > 0.0 { number(frames / rate) } else { Value::Null };
    let beats = on.and_then(|on| on.bars.as_ref());
    let beat = |frames: f64| beats.and_then(|bars| bars.beats.number(frames, None)).map(number);
    let looping = status.looping.map(|on| {
        json!({
            "start": seconds(on.start as f64), "end": seconds(on.end()), "start_beat": beat(on.start as f64),
            "beats": status.loop_beats.map(number),
        })
    });
    let mut told = Map::new();
    told.insert(
        "deck".into(),
        json!({
            "state": state_name(deck.state), "place": seconds(deck.place), "beat": beat(deck.place),
            "track": on.map(|on| song(&on.song, on.id)), "load": on.map(|on| on.load),
            "length": on.map(|on| number(on.seconds())), "read": on.map(|on| seconds(on.read as f64)),
            "first": beats.and_then(|bars| bars.first), "has_beats": beats.is_some(),
            "has_wave": on.is_some_and(|on| on.wave.is_some()), "has_cover": on.is_some_and(|on| on.cover.is_some()),
            "cue": seconds(status.cue as f64), "loop": looping, "mark": status.mark.map(|at| seconds(at as f64)),
            "tempo": number(status.tempo), "tempo_put": number(tempo_put), "speed": number(status.speed),
            "quantize": status.quantize, "key_lock": status.key_lock, "slip": status.slip, "hand": status.hand,
            "ghost": status.ghost.map(seconds), "jump": number(deck.jump),
        }),
    );
    told.insert(
        "sound".into(),
        json!({
            "late_blocks": report.late_blocks, "late_presses": report.late_presses, "late_hands": report.late_hands,
            "slowest_block": number(report.slowest), "missing_frames": status.missing,
            "delay_ms": number(report.delay * 1000.0),
        }),
    );
    told
}

/// What only the screen knows about the deck: the song that is coming, and the one that was refused, with the words that
/// say why.
pub fn loading(show: &Show) -> Map<String, Value> {
    let (coming, refused) = show.loading();
    let mut told = Map::new();
    told.insert("coming".into(), json!(coming.map(|coming| song(coming, None))));
    let refused = refused.map(|(refused, words)| {
        let mut value = song(refused, None);
        value["why"] = json!(&**words);
        value
    });
    told.insert("refused".into(), json!(refused));
    told
}
