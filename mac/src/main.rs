// The UI thread only posts requests. The catalog serializes edits; analysis,
// disk inspection and preview run independently, with their own connections.
mod audio;
mod drives;
mod export;
mod library;
mod mix;

use library::Catalog;
use serde_json::{Value, json};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, mpsc};
use std::thread;

type Answer = Result<Value, String>;
type Deliver = fn(Value);

const STOPPED: &str = "A worker stopped. Reopen Decks to continue.";

// The page waits for one answer to each request, and it closes the window only after those to its edits. So a worker
// that stops with a request in its hands, or in its queue, answers too: by dropping it.
struct Asker {
    number: u64,
    session: u64,
    deliver: Deliver,
    waits: bool,
}

impl Asker {
    fn answer(&mut self, answer: Answer) {
        self.waits = false;
        let mut envelope = json!({"number": self.number, "session": self.session});
        match answer {
            Ok(data) => envelope["result"] = data,
            Err(error) => envelope["error"] = Value::String(error),
        }
        (self.deliver)(envelope);
    }
}

impl Drop for Asker {
    fn drop(&mut self) {
        if self.waits {
            self.answer(Err(STOPPED.into()));
        }
    }
}

struct Request {
    asker: Asker,
    op: String,
    args: Value,
    source: Option<audio::Source>,
    // Only from the Mac's own panel, never from the page.
    folder: Option<PathBuf>,
    turn: Option<Turn>,
}

impl Request {
    fn new(number: u64, session: u64, op: &str, args: Value, deliver: Deliver) -> Self {
        let asker = Asker { number, session, deliver, waits: true };
        Self { asker, op: op.into(), args, source: None, folder: None, turn: None }
    }

    fn token(&self) -> u64 {
        self.args["token"].as_u64().unwrap_or_default()
    }

    fn id(&self) -> &str {
        self.args["id"].as_str().unwrap_or_default()
    }

    fn progress(&self, progress: Value) {
        (self.asker.deliver)(json!({"progress": progress, "session": self.asker.session}));
    }

    fn reply(mut self, answer: Answer) {
        self.asker.answer(answer);
    }
}

fn send(sender: &mpsc::Sender<Request>, request: Request) {
    if let Err(e) = sender.send(request) {
        e.0.reply(Err(STOPPED.into()));
    }
}

#[derive(Default)]
struct Analysis {
    running: Mutex<Option<Arc<AtomicBool>>>,
    idle: Condvar,
}

// The one long job that can run: a preparation or an export. Dropping it lets the next one start.
struct Turn {
    jobs: Arc<Analysis>,
    stop: Arc<AtomicBool>,
}

impl Drop for Turn {
    fn drop(&mut self) {
        *self.jobs.running.lock().unwrap() = None;
        self.jobs.idle.notify_all();
    }
}

impl Analysis {
    fn begin(self: &Arc<Self>) -> Result<Turn, String> {
        let mut current = self.running.lock().unwrap();
        if current.is_some() {
            return Err("Decks is still preparing or exporting. Wait or cancel it first.".into());
        }
        let stop = Arc::new(AtomicBool::new(false));
        *current = Some(stop.clone());
        Ok(Turn { jobs: self.clone(), stop })
    }

    fn cancel(&self) {
        if let Some(stop) = self.running.lock().unwrap().as_ref() {
            stop.store(true, Ordering::Release);
        }
    }

    fn finish(&self) {
        self.cancel();
        let _idle = self.idle.wait_while(self.running.lock().unwrap(), |run| run.is_some()).unwrap();
    }
}

struct App {
    dir: PathBuf,
    model: Option<PathBuf>,
    deliver: Deliver,
    catalog: mpsc::Sender<Request>,
    disks: mpsc::Sender<Request>,
    preview: mpsc::Sender<Request>,
    mix: mix::Mix,
    playing: Arc<AtomicU64>,
    analysis: Arc<Analysis>,
}

// A missing library with existing backups is a recovery case, never a new library (M5).
fn check(dir: &Path) -> Result<(), String> {
    if !dir.join("library.sqlite").metadata().is_ok_and(|m| m.len() > 0)
        && !decks_home::Home::backups(dir).map_err(|why| why.0)?.is_empty()
    {
        return Err("The library is missing or empty. Restore a backup with decks-library before continuing.".into());
    }
    Ok(())
}

impl App {
    fn start(dir: PathBuf, model: Option<PathBuf>, deliver: Deliver) -> Self {
        let (catalog, incoming) = mpsc::channel::<Request>();
        let (disks, inspections) = mpsc::channel::<Request>();
        let (preview, controls) = mpsc::channel::<Request>();
        let playing = Arc::new(AtomicU64::new(0));
        let active = playing.clone();
        let data = dir.clone();
        let beat_model = model.clone();
        let resolved = preview.clone();
        let analysis = Arc::new(Analysis::default());
        let jobs = analysis.clone();
        let mix = mix::Mix::start();
        let decks = mix.clone();
        thread::spawn(move || {
            let mut catalog = check(&data).and_then(|_| Catalog::open(&data, beat_model.as_deref()));
            for mut request in incoming {
                if request.op == "drain" {
                    jobs.finish();
                    request.reply(Ok(Value::Null));
                    continue;
                }
                if catalog.is_err() && request.op == "list" {
                    catalog = check(&data).and_then(|_| Catalog::open(&data, beat_model.as_deref()));
                }
                let result = match &mut catalog {
                    Ok(catalog) if request.op == "audio" => match catalog.preview(request.id()) {
                        Ok(path) => {
                            request.source = Some(path);
                            send(&resolved, request);
                            continue;
                        }
                        Err(why) => Err(why),
                    },
                    Ok(catalog) if request.op == "mixLoad" => {
                        let found = catalog.song(request.id());
                        decks.song(request, found);
                        continue;
                    }
                    Ok(catalog) => {
                        let result = catalog.request(&request.op, &request.args);
                        if matches!(request.op.as_str(), "list" | "edit" | "undo") {
                            decks.regrid(|id| catalog.grid(id));
                        }
                        result
                    }
                    Err(message) => Err(message.clone()),
                };
                request.reply(result);
            }
        });
        let data = dir.clone();
        thread::spawn(move || {
            let mut drives = drives::Drives::default();
            let mut exports = export::Exports::new(&data);
            export::recover(&data);
            for mut request in inspections {
                let result = match request.op.as_str() {
                    "drives" => drives.list(),
                    "preview" => check(&data).and_then(|_| drives.preview(&data, request.id())),
                    "exportTracks" => check(&data).and_then(|_| exports.tracks(&request.args)),
                    "exportTo" => exports.choose(request.folder.as_deref()),
                    "exportChanges" => check(&data).and_then(|_| exports.changes(&request.args)),
                    _ => match request.turn.take() {
                        Some(turn) => catch_unwind(AssertUnwindSafe(|| {
                            check(&data)?;
                            exports.start(&request.args, &turn.stop, &mut |progress| request.progress(progress))
                        }))
                        .unwrap_or_else(|_| Err("The export stopped unexpectedly. No new folder was created, and an earlier export still works.".into())),
                        None => Err("Unknown request.".into()),
                    },
                };
                request.reply(result);
            }
        });
        thread::spawn(move || {
            let mut audio = audio::Preview::default();
            for request in controls {
                let token = request.token();
                let result = if request.op == "stop" {
                    audio.close();
                    Ok(Value::Null)
                } else if active.load(Ordering::Acquire) != token || token == 0 {
                    Err("Preview stopped.".into())
                } else if request.op == "audio" {
                    request
                        .source
                        .as_ref()
                        .ok_or_else(|| "Choose a track.".to_string())
                        .and_then(|path| audio.open(token, path))
                } else {
                    audio.read(token, &active, &request.args)
                };
                request.reply(result);
            }
        });
        Self { dir, model, deliver, catalog, disks, preview, mix, playing, analysis }
    }

    fn request(&self, message: &str, folder: Option<PathBuf>) {
        let Ok(value) = serde_json::from_str::<Value>(message) else { return };
        let Some(number) = value["number"].as_u64() else { return };
        let session = value["session"].as_u64().unwrap_or_default();
        let op = value["op"].as_str().unwrap_or_default();
        let request = Request::new(number, session, op, value["args"].clone(), self.deliver);
        match request.op.as_str() {
            "choose" if folder.is_none() => request.reply(Ok(Value::Null)),
            "choose" | "resume" => self.prepare(request, folder),
            "cancel" => {
                self.analysis.cancel();
                request.reply(Ok(Value::Null));
            }
            "drain" => {
                // A library worker that has stopped has nothing left to save, and Decks must still be able to quit.
                if let Err(mpsc::SendError(request)) = self.catalog.send(request) {
                    let jobs = self.analysis.clone();
                    thread::spawn(move || {
                        jobs.finish();
                        request.reply(Ok(Value::Null));
                    });
                }
            }
            // The decks and the preview never sound together.
            "audio" if self.mix.sounding() => {
                request.reply(Err("A deck is playing. Pause it in Mix to listen here.".into()));
            }
            "mixPress" if matches!(request.args["press"].as_str(), Some("play" | "cueDown")) => {
                self.playing.store(0, Ordering::Release);
                self.mix.page(request);
            }
            #[cfg(not(target_os = "macos"))]
            "mixTest" => {
                let heard = mix::test(&request.args);
                request.reply(Ok(heard));
            }
            "mixLoad" => send(&self.catalog, request),
            op if op.starts_with("mix") => self.mix.page(request),
            "audio" | "stop" | "frames" => {
                if request.op != "frames" {
                    self.playing.store(request.token(), Ordering::Release);
                }
                send(if request.op == "audio" { &self.catalog } else { &self.preview }, request);
            }
            "drives" | "preview" | "exportTracks" | "exportChanges" => send(&self.disks, request),
            "exportTo" => send(&self.disks, Request { folder, ..request }),
            "exportStart" => match self.analysis.begin() {
                Ok(turn) => send(&self.disks, Request { turn: Some(turn), ..request }),
                Err(why) => request.reply(Err(why)),
            },
            _ => send(&self.catalog, request),
        }
    }

    fn prepare(&self, request: Request, folder: Option<PathBuf>) {
        let turn = match self.analysis.begin() {
            Ok(turn) => turn,
            Err(why) => return request.reply(Err(why)),
        };
        let (dir, model) = (self.dir.clone(), self.model.clone());
        thread::spawn(move || {
            let result = catch_unwind(AssertUnwindSafe(|| {
                check(&dir)?;
                library::prepare(&dir, model.as_deref(), folder.as_deref(), &turn.stop, &mut |progress| {
                    request.progress(progress);
                })
            }))
            .unwrap_or_else(|_| Err("Preparation stopped unexpectedly. Resume to try again.".into()));
            drop(turn);
            request.reply(result);
        });
    }
}

#[cfg(target_os = "macos")]
mod native {
    use super::*;
    use std::ffi::{CStr, CString, c_char};
    use std::sync::OnceLock;

    static APP: OnceLock<App> = OnceLock::new();
    unsafe extern "C" {
        fn decks_run();
        fn decks_deliver(script: *const c_char);
    }

    #[unsafe(no_mangle)]
    unsafe extern "C" fn decks_request(message: *const c_char, selected: *const c_char) {
        // Both strings are borrowed from NSString for the duration of this call only.
        let message = unsafe { CStr::from_ptr(message) }.to_string_lossy();
        let folder = (!selected.is_null())
            .then(|| PathBuf::from(unsafe { CStr::from_ptr(selected) }.to_string_lossy().as_ref()));
        APP.get().unwrap().request(&message, folder);
    }

    #[unsafe(no_mangle)]
    extern "C" fn decks_interrupt() {
        let app = APP.get().unwrap();
        app.analysis.cancel();
        app.mix.interrupt();
        app.request(r#"{"op":"stop","number":0}"#, None);
    }

    fn deliver(value: Value) {
        // serde_json escapes all strings. Only the fixed bridge function is called.
        let script = CString::new(format!("window.decks.receive({value})")).unwrap();
        unsafe { decks_deliver(script.as_ptr()) };
    }

    pub fn run() {
        let home = std::env::var_os("HOME").filter(|p| !p.is_empty()).expect("A Mac home folder is required");
        let dir = PathBuf::from(home).join("Library/Application Support/dj-decks");
        let model = std::env::current_exe()
            .ok()
            .and_then(|exe| Some(exe.parent()?.parent()?.join("Resources").join(decks_analyse::MODEL)))
            .filter(|path| path.is_file());
        APP.get_or_init(|| App::start(dir, model, deliver));
        unsafe { decks_run() };
    }
}

#[cfg(target_os = "macos")]
fn main() {
    // In Terminal: what each sound output does, without a window and without a sound.
    if std::env::args_os().nth(1).is_some_and(|arg| arg == "--sound-check") {
        std::process::exit(mix::check());
    }
    native::run();
}

// Linux UI tests connect the actual bridge to a temporary directory, over pipes.
// The Mac executable never accepts path arguments or listens on a port.
#[cfg(not(target_os = "macos"))]
fn main() {
    let mut args = std::env::args_os().skip(1);
    assert_eq!(args.next().as_deref(), Some(std::ffi::OsStr::new("--test-fixture")));
    let root = PathBuf::from(args.next().unwrap()).canonicalize().unwrap();
    let model = args.next().map(PathBuf::from);
    let app = App::start(root.join("catalog"), model, |value| println!("{value}"));
    for line in std::io::stdin().lines().map_while(Result::ok) {
        let message: Value = serde_json::from_str(&line).unwrap();
        // What a test picks in the panel. Without the file, the panel was dismissed.
        let folder = match message["op"].as_str() {
            Some("choose") => Some(root.join("source")),
            Some("exportTo") => std::fs::read_to_string(root.join("picked")).ok().map(PathBuf::from),
            _ => None,
        };
        app.request(&line, folder);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    static SAID: Mutex<Vec<Value>> = Mutex::new(Vec::new());

    fn said(number: u64) -> Value {
        for _ in 0..1000 {
            if let Some(answer) = SAID.lock().unwrap().iter().find(|said| said["number"] == number) {
                return answer.clone();
            }
            thread::sleep(Duration::from_millis(10));
        }
        panic!("no answer to request {number}");
    }

    #[test]
    fn a_library_worker_that_stops_still_answers_and_lets_decks_quit() {
        let dir = std::env::temp_dir().join(format!("decks-stopped-{}", std::process::id()));
        let mut app = App::start(dir.clone(), None, |answer| SAID.lock().unwrap().push(answer));
        // In place of the real worker, one that stops at its first request, with another one in its queue.
        let (catalog, incoming) = mpsc::channel::<Request>();
        app.catalog = catalog;
        app.request(r#"{"number":1,"op":"edit"}"#, None);
        app.request(r#"{"number":2,"op":"list"}"#, None);
        let worker = thread::spawn(move || {
            let request = incoming.recv().unwrap();
            assert_eq!(request.op, "another", "a fault that nobody expected");
        });
        assert!(worker.join().is_err());
        // The window hears that its edit was lost, so it stays open once.
        for number in [1, 2] {
            assert_eq!(said(number)["error"], STOPPED);
        }
        app.request(r#"{"number":3,"op":"drain"}"#, None);
        let answer = said(3);
        assert!(answer.get("error").is_none() && answer["result"].is_null(), "{answer}");
        assert_eq!(SAID.lock().unwrap().len(), 3);
        let _ = std::fs::remove_dir_all(dir);
    }
}
