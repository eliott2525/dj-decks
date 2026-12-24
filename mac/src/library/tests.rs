use super::*;
use decks_types::{Correction, Device};
use std::fs;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::SystemTime;

// Mono, 16-bit PCM. The samples are all zero. Different durations give distinct ids.
fn silence(frames: u32) -> Vec<u8> {
    let size = frames * 2;
    let mut wav = b"RIFF".to_vec();
    wav.extend((36 + size).to_le_bytes());
    wav.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    wav.extend(44_100_u32.to_le_bytes());
    wav.extend(88_200_u32.to_le_bytes());
    wav.extend(b"\x02\0\x10\0data");
    wav.extend(size.to_le_bytes());
    wav.resize(44 + size as usize, 0);
    wav
}

struct Fixture {
    root: PathBuf,
    dir: PathBuf,
    music: PathBuf,
    file: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let now = SystemTime::UNIX_EPOCH.elapsed().unwrap().as_nanos();
        let root = std::env::temp_dir().join(format!("decks-prep-{}-{now}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let root = root.canonicalize().unwrap();
        let dir = root.join("library");
        let music = root.join("music");
        let file = music.join("Set").join("Entry.wav");
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, silence(4410)).unwrap();
        Self { root, dir, music, file }
    }

    fn open(&self) -> Catalog {
        Catalog::open(&self.dir, None).unwrap()
    }

    fn scanned(&self) -> (Catalog, AudioId) {
        let mut catalog = self.open();
        let scan = catalog.home.scan(&self.music, false, &AtomicBool::new(false), &mut |_, _| {}).unwrap();
        (catalog, scan.new[0])
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn list(catalog: &mut Catalog) -> Value {
    catalog.request("list", &Value::Null).unwrap()
}

fn change(catalog: &mut Catalog, id: AudioId, field: &str, value: Value) -> Result<Value, String> {
    catalog.request("edit", &json!({"id": id.to_string(), "field": field, "value": value}))
}

#[test]
fn cancel_before_registration_and_again_at_analysis_then_resume_after_reopening() {
    let f = Fixture::new();
    fs::write(f.music.join("Twice.m3u8"), "Set/Entry.wav\nSet/Entry.wav\nLost.wav\n").unwrap();
    let stop = AtomicBool::new(true);
    let stopped = prepare(&f.dir, None, Some(&f.music), &stop, &mut |_| {}).unwrap();
    assert_eq!(stopped["stopped"], true);
    assert_eq!(list(&mut f.open())["folders"], json!([f.music]));

    stop.store(false, Ordering::Relaxed);
    let stopped = prepare(&f.dir, None, None, &stop, &mut |event| {
        if event["stage"] == "Analysing" && event["total"] == 1 {
            stop.store(true, Ordering::Relaxed);
        }
    })
    .unwrap();
    assert_eq!(stopped["stopped"], true);
    let mut catalog = f.open();
    let before = list(&mut catalog);
    let id = &before["tracks"][0]["id"];
    assert_eq!(before["playlists"], json!([{"name":"Set","ids":[id]}, {"name":"Twice","ids":[id,id]}]));
    assert_eq!(catalog.request("wave", &json!({"id":id})).unwrap(), Value::Null);

    stop.store(false, Ordering::Relaxed);
    let mut progress = Vec::new();
    let result = prepare(&f.dir, None, None, &stop, &mut |event| progress.push(event)).unwrap();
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
