// The UI thread only posts requests. The catalog serializes edits; analysis,
// disk inspection and preview run independently, with their own connections.
mod audio;
mod drives;
mod library;
mod mix;

use library::Catalog;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, mpsc};
use std::thread;

type Answer = Result<Value, String>;
type Deliver = fn(Value);

struct Request {
    number: u64,
    session: u64,
    op: String,
    args: Value,
    source: Option<audio::Source>,
    deliver: Deliver,
}

impl Request {
    fn token(&self) -> u64 {
        self.args["token"].as_u64().unwrap_or_default()
    }

    fn id(&self) -> &str {
        self.args["id"].as_str().unwrap_or_default()
    }

    fn reply(self, answer: Answer) {
        let mut envelope = json!({"number": self.number, "session": self.session});
        match answer {
            Ok(data) => envelope["result"] = data,
            Err(error) => envelope["error"] = Value::String(error),
        }
        (self.deliver)(envelope);
    }
}

fn send(sender: &mpsc::Sender<Request>, request: Request) {
    if let Err(e) = sender.send(request) {
        e.0.reply(Err("A worker stopped. Reopen Decks to continue.".into()));
    }
}

#[derive(Default)]
struct Analysis {
    running: Mutex<Option<Arc<AtomicBool>>>,
    idle: Condvar,
}

impl Analysis {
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
            for request in inspections {
                let result = if request.op == "drives" {
                    drives.list()
                } else {
                    check(&data).and_then(|_| drives.preview(&data, request.id()))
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
        let request = Request {
            number,
            session: value["session"].as_u64().unwrap_or_default(),
            op: value["op"].as_str().unwrap_or_default().into(),
            args: value["args"].clone(),
            source: None,
            deliver: self.deliver,
        };
        match request.op.as_str() {
            "choose" if folder.is_none() => request.reply(Ok(Value::Null)),
            "choose" | "resume" => self.prepare(request, folder),
            "cancel" => {
                self.analysis.cancel();
                request.reply(Ok(Value::Null));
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
            "drives" | "preview" => send(&self.disks, request),
            _ => send(&self.catalog, request),
        }
    }

    fn prepare(&self, request: Request, folder: Option<PathBuf>) {
        let mut current = self.analysis.running.lock().unwrap();
        if current.is_some() {
            drop(current);
            request.reply(Err("Preparation is already running.".into()));
            return;
        }
        let stop = Arc::new(AtomicBool::new(false));
        *current = Some(stop.clone());
        drop(current);
        let (dir, model, analysis) = (self.dir.clone(), self.model.clone(), self.analysis.clone());
        thread::spawn(move || {
            let result = std::panic::catch_unwind(|| {
                check(&dir)?;
                library::prepare(&dir, model.as_deref(), folder.as_deref(), &stop, &mut |progress| {
                    (request.deliver)(json!({"progress":progress, "session":request.session}));
                })
            })
            .unwrap_or_else(|_| Err("Preparation stopped unexpectedly. Resume to try again.".into()));
            *analysis.running.lock().unwrap() = None;
            analysis.idle.notify_all();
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
        let folder = (message["op"] == "choose").then(|| root.join("source"));
        app.request(&line, folder);
    }
}
