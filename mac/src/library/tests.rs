use super::fixture::{Fixture, silence};
use super::*;
use deck_core::Track;
use decks_analyse::{Analyser, Answer, Pace};
use decks_types::{Correction, Device};
use std::fs;
use std::sync::atomic::{AtomicBool, Ordering};

fn list(catalog: &mut Catalog) -> Value {
    catalog.request("list", &Value::Null).unwrap()
}

fn change(catalog: &mut Catalog, id: AudioId, field: &str, value: Value) -> Result<Value, String> {
    catalog.request("edit", &json!({"id": id.to_string(), "field": field, "value": value}))
}

/// The first pass, without an AI model.
fn prepare(dir: &Path, look: Look, stop: &AtomicBool, tell: &mut dyn FnMut(Value)) -> Result<Value, String> {
    let pace = Pace { songs: &|| 2, first: &Vec::new };
    quick(dir, false, look, 2, &pace, stop, &mut |news| {
        if let News::Progress(progress) = news {
            tell(progress);
        }
    })
}

#[test]
fn cancel_before_registration_and_again_at_analysis_then_resume_after_reopening() {
    let f = Fixture::new();
    fs::write(f.music.join("Twice.m3u8"), "Set/Entry.wav\nSet/Entry.wav\nLost.wav\n").unwrap();
    let stop = AtomicBool::new(true);
    let stopped = prepare(&f.dir, Look::Folder(f.music.clone()), &stop, &mut |_| {}).unwrap();
    assert_eq!(stopped["stopped"], true);
    assert_eq!(list(&mut f.open())["folders"], json!([f.music]));

    stop.store(false, Ordering::Relaxed);
    let stopped = prepare(&f.dir, Look::All, &stop, &mut |event| {
        if event["stage"] == "Analysing" && event["total"] == 1 {
            stop.store(true, Ordering::Relaxed);
        }
    })
    .unwrap();
    assert_eq!(stopped["stopped"], true);
    let mut catalog = f.open();
    let before = list(&mut catalog);
    let id = &before["tracks"][0]["id"];
    let lists = before["playlists"].as_array().unwrap().iter();
    let lists: Vec<_> = lists.map(|list| json!([list["name"], list["kind"], list["ids"]])).collect();
    assert_eq!(lists, [json!(["Set", "folder", [id]]), json!(["Twice", "file", [id, id]])]);
    assert_eq!(catalog.request("wave", &json!({"id":id})).unwrap(), Value::Null);

    stop.store(false, Ordering::Relaxed);
    let mut progress = Vec::new();
    let result = prepare(&f.dir, Look::All, &stop, &mut |event| progress.push(event)).unwrap();
    assert_eq!(result["stopped"], false);
    assert!(result["warnings"].to_string().contains("Lost.wav"));
    assert!(progress.iter().any(|e| e["stage"] == "Analysing" && e["done"] == 1 && e["total"] == 1));
    let after = list(&mut catalog);
    assert_eq!(after["folders"], before["folders"]);
    assert_eq!(after["tracks"][0]["id"], *id);
    assert_eq!(after["tracks"][0]["available"], true);
    assert_eq!(after["model"], false);
    let wave = catalog.request("wave", &json!({"id":id})).unwrap();
    assert_eq!(wave["rate"], 150);
    assert_eq!(BASE64_STANDARD.decode(wave["data"].as_str().unwrap()).unwrap(), vec![0; 15 * 4]);
}

#[test]
fn corrections_persist_and_interleaved_undo_keeps_the_whole_history() {
    let f = Fixture::new();
    let (mut catalog, id) = f.scanned();
    let mut grid = json!({"first":0.05, "bpm":120, "bar":false});
    let beat = change(&mut catalog, id, "grid", grid.clone()).unwrap();
    assert_eq!(beat["track"]["review"], "Find first beat");
    assert!(beat["track"]["issues"].to_string().contains("first beat"));
    assert_eq!(beat["track"]["gridEdited"], true);
    grid["bar"] = json!(true);
    let bar = change(&mut catalog, id, "grid", grid).unwrap();
    assert_ne!(bar["track"]["review"], "Find first beat");
    assert!(!bar["track"]["issues"].to_string().contains("first beat"));
    let key = change(&mut catalog, id, "key", json!("Am")).unwrap();
    assert_eq!(key["track"]["wheel"], "8A");
    assert_eq!(key["track"]["keyEdited"], true);
    change(&mut catalog, id, "resetGrid", Value::Null).unwrap();
    change(&mut catalog, id, "resetKey", Value::Null).unwrap();
    let mut undo = || catalog.request("undo", &Value::Null).unwrap();
    assert_eq!(undo()["track"]["key"], "Am");
    assert_eq!(undo()["track"]["grid"]["bar"], true);
    let reopened = list(&mut f.open());
    assert_eq!(reopened["canUndo"], false);
    assert_eq!(reopened["tracks"][0]["key"], "Am");
    assert_eq!(reopened["tracks"][0]["grid"]["bar"], true);
    assert_eq!(undo()["track"]["keyEdited"], false);
    assert_eq!(undo()["track"]["grid"]["bar"], false);
    let last = undo();
    assert_eq!(last["track"]["gridEdited"], false);
    assert_eq!(last["canUndo"], false);
    assert!(catalog.request("undo", &Value::Null).is_err());
    assert_eq!(catalog.home.history(id, Field::Grid).unwrap().len(), 6);
    assert_eq!(catalog.home.history(id, Field::Key).unwrap().len(), 4);
}

#[test]
fn a_replaced_file_cannot_receive_another_songs_edits_or_play_in_its_place() {
    let f = Fixture::new();
    let (mut catalog, id) = f.scanned();
    let text = id.to_string();
    assert_eq!(catalog.preview(&text).unwrap().path, f.file);
    assert!(catalog.preview(&text[..8]).is_err());
    assert!(change(&mut catalog, AudioId([0; 16]), "key", json!("Am")).is_err());
    change(&mut catalog, id, "key", json!("C")).unwrap();
    let queued = catalog.preview(&text).unwrap();
    fs::write(&f.file, silence(8820)).unwrap();
    assert!(crate::audio::Preview::default().open(1, &queued).is_err());
    assert!(catalog.preview(&text).is_err());
    assert!(change(&mut catalog, id, "key", json!("Am")).is_err());
    assert!(catalog.request("undo", &Value::Null).is_err());
    assert_eq!(catalog.home.history(id, Field::Key).unwrap().len(), 1);
    fs::remove_file(&f.file).unwrap();
    assert_eq!(list(&mut catalog)["tracks"][0]["available"], false);
}

#[test]
fn invalid_values_and_changes_from_elsewhere_never_become_an_unintended_choice() {
    let f = Fixture::new();
    let (mut catalog, id) = f.scanned();
    for invalid in [
        json!({"first":0,"bpm":0,"bar":true}),
        json!({"first":-1,"bpm":120,"bar":true}),
        json!({"first":1,"bpm":120,"bar":true}),
        json!({"first":0,"bpm":1001,"bar":false}),
        json!({"first":0,"bpm":120}),
    ] {
        assert!(change(&mut catalog, id, "grid", invalid).is_err());
    }
    assert!(change(&mut catalog, id, "key", json!("13A")).is_err());
    assert!(catalog.home.history(id, Field::Grid).unwrap().is_empty());
    assert!(catalog.undo.is_empty());
    change(&mut catalog, id, "key", json!("Am")).unwrap();
    let mut other = Home::open(&f.dir).unwrap();
    let latest = other.correct(id, What::Key(Key::parse("C"))).unwrap();
    assert!(catalog.request("undo", &Value::Null).is_err());
    assert!(change(&mut catalog, id, "resetKey", Value::Null).is_err());
    other
        .take(&[Correction {
            id,
            stamp: Stamp { count: latest.stamp.count, by: Device(latest.stamp.by.0 ^ 1) },
            what: What::Key(Key::parse("D")),
            decoder: DECODER,
            replaces: Vec::new(),
        }])
        .unwrap();
    assert!(list(&mut catalog)["tracks"][0]["issues"].to_string().contains("disagree"));
    assert!(change(&mut catalog, id, "key", json!("C")).is_err());
    assert!(other.said(id, Field::Key).unwrap().unwrap().disagree());
}

#[test]
fn another_copy_can_play_and_tempo_alone_does_not_confirm_decoder_timing() {
    let f = Fixture::new();
    let (mut catalog, id) = f.scanned();
    let second = f.music.join("Second.wav");
    fs::copy(&f.file, &second).unwrap();
    catalog.home.scan(&f.music, false, &AtomicBool::new(false), &mut |_, _| {}).unwrap();
    let old = Grid { first: 0.05, bpm: 120.0, bar: true };
    catalog.home.correct_as(id, What::Grid(Some(old)), DECODER + 1).unwrap();
    assert_eq!(list(&mut catalog)["tracks"].as_array().unwrap().len(), 1);
    fs::write(&f.file, silence(8820)).unwrap();
    assert_eq!(catalog.preview(&id.to_string()).unwrap().path, second);
    let tempo = json!({"first":0.05, "bpm":123, "bar":true});
    let changed = change(&mut catalog, id, "grid", tempo.clone()).unwrap();
    assert!(changed["track"]["issues"].to_string().contains("decoder"));
    let confirmed = change(&mut catalog, id, "grid", tempo).unwrap();
    assert!(!confirmed["track"]["issues"].to_string().contains("decoder"));
    let restored = catalog.request("undo", &Value::Null).unwrap();
    assert!(restored["track"]["issues"].to_string().contains("decoder"));
}

/// Finds no steady beat in silence, or these beats.
struct Beats(u32, Option<Grid>);

impl Analyser for Beats {
    fn name(&self) -> &str {
        "beats"
    }

    fn version(&self) -> u32 {
        self.0
    }

    fn run(&self, _: &Track, _: &AtomicBool) -> Result<Option<Answer>, String> {
        Ok(Some(Answer::Grid { grid: self.1, beats_doubt: true, bar_doubt: true }))
    }
}

/// What isn't finished yet is no question for the owner: not before the first pass, and not before the AI model. When
/// the model has answered and is still not sure, or there is no model, the owner is asked as before.
#[test]
fn a_song_that_waits_is_nothing_to_check() {
    let f = Fixture::new();
    let (_, id) = f.scanned();
    let model = f.root.join("model");
    fs::write(&model, "only its place counts here").unwrap();
    let mut with = Catalog::open(&f.dir, Some(&model)).unwrap();
    let mut without = f.open();
    let track = |catalog: &mut Catalog| list(catalog)["tracks"][0].clone();
    let labels = |track: &Value| (track["waiting"].clone(), track["review"].clone(), track["issues"].clone());
    let analysis = (json!("analysis"), Value::Null, json!([]));
    assert_eq!(labels(&track(&mut with)), analysis);
    assert_eq!(labels(&track(&mut without)), analysis);

    let made = |beats: &Beats| {
        let mut home = Home::open(&f.dir).unwrap();
        let (key, wave) = (decks_analyse::key(), decks_analyse::wave());
        home.prepare(&[beats, &*key, &*wave], 1, &AtomicBool::new(false), &mut |_, _, _| {}).unwrap();
    };
    let doubts = |track: &Value| {
        let all: Vec<_> = track["issues"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
        all.into_iter().filter(|issue| issue.contains("beat")).map(String::from).collect::<Vec<_>>()
    };
    // The first pass finds a tempo, but not the first beat of the bar.
    made(&Beats(beats_version(false), Some(Grid { first: 0.0, bpm: 120.0, bar: false })));
    let waits = track(&mut with);
    assert_eq!((waits["waiting"].as_str(), waits["grid"]["bpm"].as_f64()), (Some("model"), Some(120.0)));
    assert_eq!((doubts(&waits), &waits["review"]), (vec![], &Value::Null), "{waits}");
    let alone = track(&mut without);
    assert_eq!((&alone["waiting"], doubts(&alone).len()), (&Value::Null, 2), "{alone}");
    assert_eq!(with.refresh(id).unwrap().unwrap(), waits, "a song alone is told like the list tells it");

    // The owner sets a beat that isn't the first one of a bar. That is no doubt of the program, so it is told.
    let beat = change(&mut with, id, "grid", json!({"first": 0.01, "bpm": 120, "bar": false})).unwrap();
    assert_eq!(beat["track"]["review"], "Find first beat");
    with.request("undo", &Value::Null).unwrap();

    made(&Beats(beats_version(true), Some(Grid { first: 0.0, bpm: 121.0, bar: true })));
    let heard = with.refresh(id).unwrap().unwrap();
    assert_eq!((&heard["waiting"], heard["grid"]["bpm"].as_f64()), (&Value::Null, Some(121.0)));
    assert_eq!(doubts(&heard).len(), 2, "the model isn't sure, so the owner is asked: {heard}");
    assert_eq!(with.refresh(AudioId([0; 16])).unwrap(), None);
}
