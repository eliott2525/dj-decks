// The UI thread only posts requests. The catalog serializes edits; the two passes
// of the analysis, disk inspection and preview run independently, with their own
// connections.
mod audio;
mod covers;
mod drives;
mod library;
mod mix;
mod passes;

use decks_types::AudioId;
use library::{Catalog, Look, check};
use passes::{Around, Event, Passes};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;

type Answer = Result<Value, String>;
type Deliver = fn(Value);

struct Request {
    number: u64,
    session: u64,
    op: String,
    args: Value,
    source: Option<audio::Source>,
    /// Where the cover may be.
    files: Vec<PathBuf>,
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

const GONE: &str = "A worker stopped. Reopen Decks to continue.";

fn send(sender: &mpsc::Sender<Request>, request: Request) {
    if let Err(e) = sender.send(request) {
        e.0.reply(Err(GONE.into()));
    }
}

/// What the catalog's thread does, one after the other. So the page and the decks never hear old beats after new ones.
enum Work {
    Ask(Request),
    Found(Event),
}

struct App {
    deliver: Deliver,
    catalog: mpsc::Sender<Work>,
    disks: mpsc::Sender<Request>,
    preview: mpsc::Sender<Request>,
    mix: mix::Mix,
    playing: Arc<AtomicU64>,
    passes: Passes,
    /// The song that is open in the editor.
    focus: Arc<Mutex<Option<AudioId>>>,
    /// The page that is there now. The passes go on when WebKit starts it again.
    session: Arc<AtomicU64>,
}

impl App {
    fn start(dir: PathBuf, model: Option<PathBuf>, deliver: Deliver) -> Self {
        let (catalog, incoming) = mpsc::channel::<Work>();
        let (disks, inspections) = mpsc::channel::<Request>();
        let (preview, controls) = mpsc::channel::<Request>();
        let (covers, wanted) = mpsc::channel::<Request>();
        let playing = Arc::new(AtomicU64::new(0));
        let active = playing.clone();
        let data = dir.clone();
        let beat_model = model.clone();
        let resolved = preview.clone();
        let mix = mix::Mix::start();
        let decks = mix.clone();
        let (focus, session) = (Arc::<Mutex<Option<AudioId>>>::default(), Arc::new(AtomicU64::new(0)));
        let page = session.clone();
        let tell = move |mut news: Value| {
            news["session"] = page.load(Ordering::Acquire).into();
            deliver(news);
        };
        let passes = {
            let (tell, found) = (tell.clone(), catalog.clone());
            let (preview, sound, loaded, open) = (playing.clone(), mix.clone(), mix.clone(), focus.clone());
            Passes::start(Around {
                dir: dir.clone(),
                ears: model.map(|file| -> passes::Ears { Box::new(move || decks_analyse::beats(Some(&file), 2)) }),
                threads: passes::threads(),
                sounding: Box::new(move || preview.load(Ordering::Acquire) != 0 || sound.sounding()),
                wanted: Box::new(move || {
                    let decks = loaded.loaded().into_iter().filter_map(|id| AudioId::parse(&id));
                    decks.chain(*open.lock().unwrap()).collect()
                }),
                tell: Box::new(move |event| match event {
                    Event::Progress(progress) => tell(json!({"progress": progress})),
                    event => drop(found.send(Work::Found(event))),
                }),
            })
        };
        let jobs = passes.clone();
        thread::spawn(move || {
            let mut catalog = check(&data).and_then(|_| Catalog::open(&data, beat_model.as_deref()));
            for work in incoming {
                let mut request = match work {
                    Work::Ask(request) => request,
                    Work::Found(event) => {
                        found(event, &mut catalog, &decks, &tell);
                        continue;
                    }
                };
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
                    Ok(catalog) if request.op == "cover" => match catalog.files(request.id()) {
                        Ok(files) => {
                            request.files = files;
                            send(&covers, request);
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
        thread::spawn(move || {
            for request in wanted {
                let cover = covers::read(&request.files, &request.args["side"]);
                request.reply(cover);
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
        Self { deliver, catalog, disks, preview, mix, playing, passes, focus, session }
    }

    fn library(&self, request: Request) {
        if let Err(mpsc::SendError(Work::Ask(request))) = self.catalog.send(Work::Ask(request)) {
            request.reply(Err(GONE.into()));
        }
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
            files: Vec::new(),
            deliver: self.deliver,
        };
        if request.session != 0 {
            self.session.store(request.session, Ordering::Release);
        }
        match request.op.as_str() {
            "choose" if folder.is_none() => request.reply(Ok(Value::Null)),
            "choose" | "resume" | "continue" => {
                let look = match folder {
                    Some(folder) => Look::Folder(folder),
                    None if request.op == "resume" => Look::All,
                    None => Look::Nowhere,
                };
                self.passes.begin(look, Box::new(|result| request.reply(result)));
            }
            "cancel" => {
                self.passes.cancel();
                request.reply(Ok(Value::Null));
            }
            "focus" => {
                *self.focus.lock().unwrap() = AudioId::parse(request.id());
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
            "mixLoad" => self.library(request),
            op if op.starts_with("mix") => self.mix.page(request),
            "audio" | "stop" | "frames" => {
                if request.op != "frames" {
                    self.playing.store(request.token(), Ordering::Release);
                }
                if request.op == "audio" {
                    self.library(request);
                } else {
                    send(&self.preview, request);
                }
            }
            "drives" | "preview" => send(&self.disks, request),
            _ => self.library(request),
        }
    }
}

/// Something new from the passes: the decks and the page take it, in this order.
fn found(event: Event, catalog: &mut Result<Catalog, String>, decks: &mix::Mix, tell: &dyn Fn(Value)) {
    match event {
        Event::Progress(_) => {}
        // When it can't be read now, the page gets it with the next list.
        Event::Song(id) => {
            if let Ok(catalog) = catalog
                && let Ok(Some(track)) = catalog.refresh(id)
            {
                decks.regrid(|id| catalog.grid(id));
                tell(json!({"song": track}));
            }
        }
        Event::Listening { on, warnings, error } => {
            tell(json!({"listening": {"on": on, "warnings": warnings, "error": error}}));
        }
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
        app.passes.cancel();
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
