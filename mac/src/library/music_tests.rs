//! Music in, and songs whose file is gone: rules M6 to M8, as the window sees them.
use super::fixture::{Fixture, prepare, silence};
use super::music::{chosen, leave};
use super::{Catalog, Look};
use decks_types::AudioId;
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

fn ask(catalog: &mut Catalog, op: &str, args: Value) -> Value {
    catalog.request(op, &args).unwrap()
}

fn look(f: &Fixture, look: Look) -> Value {
    prepare(&f.dir, look, &AtomicBool::new(false), &mut |_| {}).unwrap()["look"].clone()
}

fn put(folder: &Path, name: &str, number: u32) -> PathBuf {
    fs::create_dir_all(folder).unwrap();
    let file = folder.join(name);
    fs::write(&file, silence(4410 + 441 * number)).unwrap();
    file
}

fn titles(catalog: &mut Catalog) -> Vec<String> {
    let list = ask(catalog, "list", Value::Null);
    list["tracks"].as_array().unwrap().iter().map(|track| track["title"].as_str().unwrap().into()).collect()
}

fn id_of(catalog: &mut Catalog, title: &str) -> String {
    let list = ask(catalog, "list", Value::Null);
    let track = list["tracks"].as_array().unwrap().iter().find(|track| track["title"] == title).unwrap();
    track["id"].as_str().unwrap().into()
}

#[test]
fn a_missing_song_says_where_it_was_and_comes_back_with_everything() {
    let f = Fixture::new();
    let more = f.root.join("more");
    let (gone, far) = (put(&f.music, "Gone.wav", 1), put(&more, "Far.wav", 2));
    look(&f, Look::These { places: vec![f.music.clone(), more.clone()], all: false });
    let mut catalog = f.open();
    let (gone_id, far_id) = (id_of(&mut catalog, "Gone"), id_of(&mut catalog, "Far"));
    ask(&mut catalog, "playlistMake", json!({"name": "Mine", "ids": [gone_id, far_id]}));
    ask(&mut catalog, "edit", json!({"id": gone_id, "field": "key", "value": "Am"}));
    let music = ask(&mut catalog, "music", Value::Null);
    let place = |folder: &Path, songs: usize, there: bool| json!({"place": folder, "songs": songs, "there": there, "waits": false});
    assert_eq!(
        music,
        json!({"folders": [place(&f.music, 2, true), place(&more, 1, true)], "files": [], "missing": []})
    );

    fs::remove_file(&gone).unwrap();
    fs::rename(&more, f.root.join("elsewhere")).unwrap();
    let missing = |catalog: &mut Catalog| ask(catalog, "music", Value::Null)["missing"].clone();
    let want = json!([
        {"id": gone_id, "places": [gone], "folder": f.music, "away": false},
        {"id": far_id, "places": [far], "folder": more, "away": true},
    ]);
    let sorted = |mut list: Value| {
        list.as_array_mut().unwrap().sort_by_key(|one| one["away"] == true);
        list
    };
    assert_eq!(sorted(missing(&mut catalog)), want, "before a look has seen it");
    look(&f, Look::All);
    assert_eq!(sorted(missing(&mut catalog)), want);
    assert_eq!(ask(&mut catalog, "music", Value::Null)["folders"][1], place(&more, 1, false));

    // Another song is refused, and nothing of it stays in the library.
    let other = put(&f.root.join("Downloads"), "Other.wav", 9);
    let why = chosen(&f.dir, std::slice::from_ref(&other), &json!(gone_id)).unwrap_err();
    assert!(why.contains("Other.wav") && why.contains("another song"), "{why}");
    assert!(chosen(&f.dir, &[f.root.join("nothing")], &Value::Null).unwrap_err().contains("Can't open"));
    assert_eq!(titles(&mut catalog).len(), 3);

    let found = put(&f.root.join("Downloads"), "New name.wav", 1);
    let places = chosen(&f.dir, std::slice::from_ref(&found), &json!(gone_id)).unwrap();
    let told = look(&f, Look::These { places, all: false });
    assert_eq!((&told["new"], &told["places"]), (&json!(0), &json!([found])));
    look(&f, Look::Folder(f.root.join("elsewhere")));
    assert_eq!(missing(&mut catalog), json!([]));
    let list = ask(&mut catalog, "list", Value::Null);
    let track = list["tracks"].as_array().unwrap().iter().find(|track| track["id"] == json!(gone_id)).unwrap();
    assert_eq!((&track["title"], &track["key"], &track["keyEdited"]), (&json!("New name"), &json!("Am"), &json!(true)));
    assert_eq!(list["playlists"][0]["ids"], json!([gone_id, far_id]));
    let music = ask(&mut catalog, "music", Value::Null);
    assert_eq!(music["files"], json!([{"place": found, "id": gone_id}]));

    // The old folder is empty for the library now, so it can go.
    assert_eq!(music["folders"][1], place(&more, 0, false));
    assert_eq!(leave(&f.dir, &more).unwrap(), json!({"songs": 0}));
    assert_eq!(titles(&mut catalog).len(), 3);
}

#[test]
fn songs_that_are_taken_out_come_back_with_undo() {
    let f = Fixture::new();
    let gone = put(&f.music, "Gone.wav", 1);
    look(&f, Look::Folder(f.music.clone()));
    let mut catalog = f.open();
    let (here, id) = (id_of(&mut catalog, "Entry"), id_of(&mut catalog, "Gone"));
    ask(&mut catalog, "playlistMake", json!({"name": "Mine", "ids": [id, here]}));
    let why = catalog.request("takeOut", &json!({"ids": [here]})).unwrap_err();
    assert!(why.contains("are there"), "{why}");
    fs::remove_file(&gone).unwrap();
    let answer = ask(&mut catalog, "takeOut", json!({"ids": [id]}));
    assert_eq!((&answer["songs"], &answer["canUndo"]), (&json!(1), &json!(true)));
    assert_eq!(answer["playlists"][0]["ids"], json!([here]));
    assert_eq!(
        (titles(&mut catalog), &ask(&mut catalog, "music", Value::Null)["missing"]),
        (vec!["Entry".into()], &json!([]))
    );
    assert_eq!(ask(&mut catalog, "search", json!({"words": "gone"}))["ids"], json!([]));
    let answer = ask(&mut catalog, "undo", Value::Null);
    assert_eq!((&answer["songs"], &answer["playlists"][0]["ids"]), (&json!(1), &json!([id, here])));
    assert_eq!(titles(&mut catalog).len(), 2);
    // The step before it can still be taken back.
    assert_eq!(
        ask(&mut catalog, "undo", Value::Null)["playlists"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|list| list["kind"] == "own")
            .count(),
        0
    );
}

#[test]
fn a_folder_that_leaves_doesnt_come_back_by_itself() {
    let f = Fixture::new();
    let more = f.root.join("more");
    let far = put(&more, "Far.wav", 2);
    look(&f, Look::These { places: vec![f.music.clone(), more.clone()], all: false });
    // It is in the library, and it also waits for another look.
    chosen(&f.dir, std::slice::from_ref(&more), &Value::Null).unwrap();
    assert_eq!(leave(&f.dir, &more).unwrap(), json!({"songs": 1}));
    assert!(leave(&f.dir, &more).unwrap_err().contains("isn't in the library"));
    look(&f, Look::Quietly);
    let mut catalog = f.open();
    assert_eq!(titles(&mut catalog), ["Entry"]);
    assert!(far.is_file(), "nothing on the disk changes");
    look(&f, Look::Folder(more));
    assert_eq!(titles(&mut catalog).len(), 2);
}

/// Damaged, empty, renamed and foreign files in one folder. The good ones are there, and each other one says why.
#[test]
fn each_file_that_cant_be_used_says_why() {
    let f = Fixture::new();
    put(&f.music, "Good.wav", 1);
    let whole = silence(44_100);
    for (name, bytes) in [
        ("empty.mp3", &b""[..]),
        ("text.flac", b"This is a shopping list."),
        ("half.wav", &whole[..30]),
        ("old.ogg", b"OggS"),
        ("cover.jpg", b"a picture"),
        ("Lost.m3u8", b"Good.wav\nLost.wav\n"),
    ] {
        fs::write(f.music.join(name), bytes).unwrap();
    }
    let told = look(&f, Look::Folder(f.music.clone()));
    let mut troubles: Vec<(String, String)> = told["troubles"]
        .as_array()
        .unwrap()
        .iter()
        .map(|one| {
            let name = Path::new(one["place"].as_str().unwrap()).file_name().unwrap().to_string_lossy();
            (format!("{} {name}", one["kind"].as_str().unwrap()), one["why"].as_str().unwrap().into())
        })
        .collect();
    troubles.sort();
    let names: Vec<_> = troubles.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, ["file empty.mp3", "file half.wav", "file old.ogg", "file text.flac", "line Lost.m3u8"]);
    assert!(troubles.iter().all(|(_, why)| !why.is_empty()), "{troubles:?}");
    assert_eq!((&troubles[0].1[..], &troubles[4].1[..]), ("This file is empty.", "Lost.wav"));
    assert_eq!(told["new"], 2);
    // The same again, because nothing was repaired. When it is, nobody hears of it any more.
    assert_eq!(look(&f, Look::Quietly)["troubles"].as_array().unwrap().len(), 5);
    fs::write(f.music.join("empty.mp3"), "").unwrap();
    fs::write(f.music.join("half.wav"), whole).unwrap();
    assert_eq!(look(&f, Look::Quietly)["troubles"].as_array().unwrap().len(), 4);
}

/// Nobody can say that a song is gone because its name isn't known here.
#[test]
fn an_unknown_song_isnt_taken_out() {
    let f = Fixture::new();
    let mut catalog = f.open();
    let unknown = AudioId([7; 16]).to_string();
    assert!(catalog.request("takeOut", &json!({"ids": [unknown]})).is_err());
    assert!(catalog.request("takeOut", &json!({"ids": ["nonsense"]})).is_err());
}
