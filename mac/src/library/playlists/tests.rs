use crate::library::Catalog;
use crate::library::fixture::{Fixture, silence};
use base64::prelude::*;
use decks_home::Home;
use decks_types::{Key, What};
use serde_json::{Value, json};
use std::fs;
use std::sync::atomic::AtomicBool;

fn frame(name: &[u8; 4], inside: &[u8]) -> Vec<u8> {
    [name, &(inside.len() as u32).to_be_bytes()[..], &[0, 0], inside].concat()
}

/// A silent song with a title, an artist and a cover of one colour.
fn song(frames: u32, title: &str, artist: &str, colour: [u8; 3]) -> Vec<u8> {
    let mut picture = Vec::new();
    let mut png = png::Encoder::new(&mut picture, 100, 100);
    png.set_color(png::ColorType::Rgb);
    png.write_header().unwrap().write_image_data(&colour.repeat(100 * 100)).unwrap();
    let text = |name, text: &str| frame(name, &[b"\x03", text.as_bytes()].concat());
    let cover = frame(b"APIC", &[b"\0image/png\0\x03\0", &picture[..]].concat());
    let inside = [text(b"TIT2", title), text(b"TPE1", artist), cover].concat();
    let size = [21, 14, 7, 0].map(|by| (inside.len() >> by) as u8 & 0x7f);
    let mut tags = [b"ID3\x03\0\0", &size[..], &inside].concat();
    tags.resize(tags.len().next_multiple_of(2), 0);
    let mut wav = silence(frames);
    wav.extend([b"id3 ", &(tags.len() as u32).to_le_bytes()[..], &tags].concat());
    let size = (wav.len() as u32 - 8).to_le_bytes();
    wav[4..8].copy_from_slice(&size);
    wav
}

/// Four songs in one folder, in the order of their titles, and the folder's playlist.
fn four() -> (Fixture, Catalog, Vec<String>) {
    let f = Fixture::new();
    fs::remove_file(&f.file).unwrap();
    for (n, title) in ["Ålesund", "Beta", "Gamma", "Delta"].into_iter().enumerate() {
        let colour = [50 * n as u8, 10, 20];
        let artist = if n < 2 { "First Artist" } else { "Second" };
        fs::write(f.music.join(format!("Set/{n}.wav")), song(4410 * (n as u32 + 1), title, artist, colour)).unwrap();
    }
    let mut catalog = f.open();
    catalog.home.scan(&f.music, false, &AtomicBool::new(false), &mut |_, _| {}).unwrap();
    let list = catalog.request("list", &Value::Null).unwrap();
    let ids = list["playlists"][0]["ids"].as_array().unwrap().iter().map(|id| id.as_str().unwrap().into()).collect();
    (f, catalog, ids)
}

/// The names, and the songs as places in `ids`.
fn seen(answer: &Value, ids: &[String]) -> Vec<(String, Vec<usize>)> {
    let place = |id: &Value| ids.iter().position(|one| id == one).unwrap();
    let lists = answer["playlists"].as_array().unwrap().iter();
    lists
        .map(|list| {
            (list["name"].as_str().unwrap().into(), list["ids"].as_array().unwrap().iter().map(place).collect())
        })
        .collect()
}

#[test]
fn commands_undo_and_reopening() {
    let (f, mut catalog, ids) = four();
    let mut ask = |op: &str, args: Value| catalog.request(op, &args);
    let folder = ("Set".to_string(), vec![0, 1, 2, 3]);
    let made = ask("playlistMake", json!({"name": " Warm  up ", "ids": [ids[2], ids[0]]})).unwrap();
    let id = made["made"].as_str().unwrap().to_string();
    let first = &made["playlists"][0];
    assert_eq!((&first["key"], &first["kind"], &first["items"]), (&json!(id), &json!("own"), &json!([1, 2])));
    let last = &made["playlists"][1];
    let key = format!("folder:{}", f.music.join("Set").display());
    assert_eq!((&last["key"], &last["kind"], &last["items"]), (&json!(key), &json!("folder"), &Value::Null));

    let peak = ask("playlistMake", json!({"name": "Peak"})).unwrap()["made"].clone();
    ask("playlistAdd", json!({"id": id, "ids": [ids[1], ids[0]], "before": 2})).unwrap();
    let twice = ask("playlistAdd", json!({"id": peak, "ids": [ids[3], ids[3]], "twice": true})).unwrap();
    let both =
        |a: &[usize], b: &[usize]| vec![("Warm up".into(), a.to_vec()), ("Peak".into(), b.to_vec()), folder.clone()];
    assert_eq!(seen(&twice, &ids), both(&[2, 1, 0], &[3, 3]));
    let moved = ask("playlistMove", json!({"id": id, "items": [2], "before": 1})).unwrap();
    assert_eq!(seen(&moved, &ids), both(&[0, 2, 1], &[3, 3]));

    // One Undo for corrections and playlists, in the order in which the owner did them.
    let edit = json!({"id": ids[0], "field": "key", "value": "Am"});
    assert_eq!(ask("edit", edit).unwrap()["track"]["key"], "Am");
    ask("playlistRemove", json!({"id": peak, "items": [1]})).unwrap();
    ask("playlistDelete", json!({"id": id})).unwrap();
    let undone = ask("undo", Value::Null).unwrap();
    assert!(undone["track"].is_null());
    assert_eq!(seen(&undone, &ids), both(&[0, 2, 1], &[3]));
    assert_eq!(seen(&ask("undo", Value::Null).unwrap(), &ids), both(&[0, 2, 1], &[3, 3]));
    assert_eq!(ask("undo", Value::Null).unwrap()["track"]["keyEdited"], false);
    assert_eq!(seen(&ask("undo", Value::Null).unwrap(), &ids), both(&[2, 1, 0], &[3, 3]));

    // Another window changed it since then. That step is gone, and the one before it can still be taken back.
    ask("playlistName", json!({"id": id, "name": "Mine"})).unwrap();
    let own = decks_home::ListId::parse(&id).unwrap();
    let mut other = Home::open(&f.dir).unwrap();
    other.rename_list(own, "Theirs").unwrap();
    assert!(ask("undo", Value::Null).unwrap_err().contains("somewhere else"));
    let undone = ask("undo", Value::Null).unwrap();
    assert_eq!(undone["playlists"][1]["ids"], json!([]));

    // What makes no sense changes nothing.
    let before = ask("playlists", Value::Null).unwrap();
    let nobody = "0".repeat(32);
    for (op, args) in [
        ("playlistMake", json!({"name": "  "})),
        ("playlistMake", json!({"name": "Other", "ids": [nobody]})),
        ("playlistMake", json!({"name": "Other", "ids": ["../x"]})),
        ("playlistName", json!({"id": id, "name": "peak"})),
        ("playlistName", json!({"id": key, "name": "Folder"})),
        ("playlistDelete", json!({"id": nobody})),
        ("playlistAdd", json!({"id": id, "ids": [ids[3]], "before": 99})),
        ("playlistAdd", json!({"id": id, "ids": [ids[3]], "before": "1"})),
        ("playlistMove", json!({"id": id, "items": [1, 99]})),
        ("playlistMove", json!({"id": id, "items": 1})),
        ("playlistRemove", json!({"id": id, "items": [-1]})),
        ("playlistPlace", json!({"id": id, "before": 4})),
        ("playlistBurn", json!({"id": id})),
    ] {
        assert!(ask(op, args.clone()).is_err(), "{op} {args}");
    }
    assert_eq!(ask("playlists", Value::Null).unwrap(), before);

    ask("playlistDelete", json!({"id": peak})).unwrap();
    let reopened = f.open().request("list", &Value::Null).unwrap();
    assert_eq!(seen(&reopened, &ids), [("Theirs".into(), vec![2, 1, 0]), folder.clone()]);
    assert_eq!(reopened["deleted"], json!([]), "an empty one isn't offered");
    let back = f.open().request("playlistBack", &json!({"id": peak})).unwrap();
    assert_eq!(back["playlists"][1]["name"], "Peak");
    let placed = f.open().request("playlistPlace", &json!({"id": peak, "before": id})).unwrap();
    assert_eq!(placed["playlists"][0]["key"], peak);
}

/// A correction that can't be taken back never stands before the playlists.
#[test]
fn undo_goes_on_after_a_correction_that_is_stuck() {
    let (f, mut catalog, ids) = four();
    let id = decks_types::AudioId::parse(&ids[0]).unwrap();
    let file = f.music.join("Set/0.wav");
    let bytes = fs::read(&file).unwrap();
    let mut ask = |op: &str, args: Value| catalog.request(op, &args);
    let key = |answer: &Value| answer["track"]["key"].clone();
    ask("playlistMake", json!({"name": "Mine", "ids": [ids[1]]})).unwrap();
    for to in ["Am", "C"] {
        ask("edit", json!({"id": ids[0], "field": "key", "value": to})).unwrap();
    }
    // Its disk is gone. The steps of this song wait, in their order.
    fs::remove_file(&file).unwrap();
    assert!(ask("undo", Value::Null).unwrap_err().contains("missing"));
    let undone = ask("undo", Value::Null).unwrap();
    assert_eq!((undone["playlists"].as_array().unwrap().len(), &undone["canUndo"]), (1, &json!(true)));
    assert!(ask("undo", Value::Null).unwrap_err().contains("missing"));
    fs::write(&file, &bytes).unwrap();
    assert_eq!(key(&ask("undo", Value::Null).unwrap()), "Am");
    assert_eq!(ask("undo", Value::Null).unwrap()["canUndo"], false);

    // Another program corrected the song since then. That step is gone, and says so once.
    ask("playlistMake", json!({"name": "Mine", "ids": [ids[1]]})).unwrap();
    ask("edit", json!({"id": ids[0], "field": "key", "value": "Am"})).unwrap();
    Home::open(&f.dir).unwrap().correct(id, What::Key(Key::parse("D"))).unwrap();
    assert!(ask("undo", Value::Null).unwrap_err().contains("changed elsewhere"));
    assert_eq!(ask("undo", Value::Null).unwrap()["playlists"].as_array().unwrap().len(), 1);
    assert!(ask("undo", Value::Null).unwrap_err().contains("nothing to undo"));
}

#[test]
fn a_cover_comes_from_the_file_of_its_song() {
    let (f, mut catalog, ids) = four();
    let mut colour = |id: &str, side: Value| {
        let cover = crate::covers::read(&catalog.files(id)?, &side)?;
        let Some(text) = cover.as_str() else { return Ok(None) };
        let bytes = BASE64_STANDARD.decode(text.strip_prefix("data:image/png;base64,").unwrap()).unwrap();
        let mut png = png::Decoder::new(std::io::Cursor::new(bytes)).read_info().unwrap();
        let mut pixels = vec![0; png.output_buffer_size().unwrap()];
        let info = png.next_frame(&mut pixels).unwrap();
        Ok::<_, String>(Some((info.width, info.height, pixels[..4].to_vec())))
    };
    assert_eq!(colour(&ids[2], json!(80)).unwrap(), Some((80, 80, vec![100, 10, 20, 255])));
    // A small one keeps its size.
    assert_eq!(colour(&ids[1], json!(640)).unwrap(), Some((100, 100, vec![50, 10, 20, 255])));
    for side in [json!(0), json!(15), json!(1025), json!(-80), json!("80"), Value::Null] {
        assert!(colour(&ids[0], side).is_err());
    }
    assert!(colour(&"0".repeat(32), json!(80)).is_err());
    fs::remove_file(f.music.join("Set/3.wav")).unwrap();
    assert_eq!(colour(&ids[3], json!(80)).unwrap(), None);
}

#[test]
fn the_search_keeps_the_order_of_a_playlist() {
    let (_f, mut catalog, ids) = four();
    let mut ask = |op: &str, args: Value| catalog.request(op, &args).unwrap();
    let made = ask("playlistMake", json!({"name": "Mine", "ids": [ids[3], ids[1], ids[0], ids[1]]}));
    let mine = made["made"].clone();
    let mut find = |args: Value| {
        let found = ask("search", args);
        let place = |id: &Value| ids.iter().position(|one| id == one).unwrap();
        (found["ids"].as_array().unwrap().iter().map(place).collect::<Vec<_>>(), found["items"].clone())
    };
    // By artist and then by title.
    assert_eq!(find(json!({"words": ""})), (vec![0, 1, 3, 2], Value::Null));
    assert_eq!(find(json!({"words": "alesund"})), (vec![0], Value::Null));
    assert_eq!(find(json!({"words": "art FIR", "sort": "title"})), (vec![0, 1], Value::Null));
    assert_eq!(find(json!({"words": "first", "playlist": mine})), (vec![1, 0, 1], json!([2, 3, 4])));
    assert_eq!(find(json!({"words": "", "playlist": mine, "sort": "title"})), (vec![0, 1, 1, 3], json!([3, 2, 4, 1])));

    // It knows a correction at once, also after it is taken back.
    let grid = |bpm: u32| json!({"id": ids[3], "field": "grid", "value": {"first": 0, "bpm": bpm, "bar": true}});
    ask("edit", grid(124));
    ask("edit", json!({"id": ids[3], "field": "key", "value": "Am"}));
    let mut find = |args: Value| ask("search", args)["ids"].clone();
    assert_eq!(find(json!({"bpm": [120, 124]})), json!([ids[3]]));
    assert_eq!(find(json!({"bpm": [125, 130]})), json!([]));
    assert_eq!(find(json!({"goesWith": "C"})), json!([ids[3]]));
    ask("undo", Value::Null);
    assert_eq!(ask("search", json!({"goesWith": "C"}))["ids"], json!([]));
    for wrong in [json!({"sort": "colour"}), json!({"bpm": [1]}), json!({"goesWith": "13A"}), json!({"playlist": "x"})]
    {
        assert!(catalog.request("search", &wrong).is_err(), "{wrong}");
    }
}
