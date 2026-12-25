// The UI thread only posts requests. The catalog serializes edits; the two passes
// of the analysis, disk inspection and preview run independently, with their own
// connections.
mod audio;
mod covers;
mod drives;
mod export;
mod library;
mod mix;
mod passes;

use decks_types::AudioId;
use library::{Catalog, Look, check};
use passes::{Around, Event, Passes, Turn};
use serde_json::{Value, json};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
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
    /// Where the cover may be.
    files: Vec<PathBuf>,
    /// Tells the decks that a song is on its way. It ends with the answer.
    coming: Option<Arc<()>>,
}

impl Request {
    fn new(number: u64, session: u64, op: &str, args: Value, deliver: Deliver) -> Self {
        let asker = Asker { number, session, deliver, waits: true };
        Self { asker, op: op.into(), args, source: None, folder: None, turn: None, files: Vec::new(), coming: None }
    }

    fn token(&self) -> u64 {
        self.args["token"].as_u64().unwrap_or_default()
    }

    fn id(&self) -> &str {
        self.args["id"].as_str().unwrap_or_default()
    }

    fn tell(&self, name: &str, news: Value) {
        (self.asker.deliver)(json!({name: news, "session": self.asker.session}));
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

/// What the catalog's thread does, one after the other. So the page and the decks never hear old beats after new ones.
enum Work {
    Ask(Request),
    Found(Event),
}

struct App {
    dir: PathBuf,
    deliver: Deliver,
    catalog: mpsc::Sender<Work>,
    disks: mpsc::Sender<Request>,
    /// Which sticks are in. A copy that takes long never holds this up.
    sticks: mpsc::Sender<Request>,
    /// The owner cancelled the export that runs. When Decks quits, this stays false.
    cancelled: Arc<AtomicBool>,
    preview: mpsc::Sender<Request>,
    mix: mix::Mix,
    playing: Arc<AtomicU64>,
    passes: Passes,
    /// The song that is open in the editor.
    focus: Arc<Mutex<Option<AudioId>>>,
    /// The page that is there now. The passes go on when WebKit starts it again.
    session: Arc<AtomicU64>,
    /// What the hand has dropped on the window, until the page asks for it.
    dropped: Mutex<Vec<PathBuf>>,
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
        let (sticks, asked) = mpsc::channel::<Request>();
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
        let known = drives::Sticks::new(&dir);
        thread::spawn({
            let (known, tell) = (known.clone(), tell.clone());
            move || known.watch(asked, tell)
        });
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
                    Ok(_) if decks.replaced(&request) => Ok(Value::Bool(false)),
                    Ok(catalog) if matches!(request.op.as_str(), "mixLoad" | "mixHear") => {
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
        let mut pictures = covers::Covers::new(&dir);
        thread::spawn(move || {
            for request in wanted {
                let cover = pictures.read(&request.files, &request.args["side"]);
                request.reply(cover);
            }
        });
        let data = dir.clone();
        // Before the page can ask for the passes, because both need the library for themselves.
        let turn = export::is_unfinished(&dir).then(|| passes.export().ok());
        let mut exports = export::Exports::new(&data);
        let cancelled = exports.cancelled.clone();
        thread::spawn(move || {
            let mut drives = drives::Drives::default();
            export::recover(&data);
            drop(turn);
            for mut request in inspections {
                let result = match request.op.as_str() {
                    "drives" => drives.list(),
                    "preview" => check(&data).and_then(|_| drives.preview(&data, request.id())),
                    "exportTracks" => check(&data).and_then(|_| exports.tracks(&request.args)),
                    "exportStick" => check(&data).and_then(|_| exports.stick(&known, &request.args)),
                    "stickEject" => known.eject(&request.args["id"]),
                    "exportTo" => {
                        let on = request.folder.as_deref().filter(|_| request.args["sticks"] == true);
                        match on.and_then(|folder| known.around(folder)) {
                            Some(id) => Ok(json!({"stick": id})),
                            None => exports.choose(request.folder.as_deref()),
                        }
                    }
                    "exportChanges" => check(&data).and_then(|_| exports.changes(&request.args)),
                    _ => match request.turn.take() {
                        Some(turn) => catch_unwind(AssertUnwindSafe(|| {
                            turn.ready();
                            check(&data)?;
                            let _hold = exports.is_stick(&request.args).then(|| known.hold());
                            let name = if request.args["quiet"] == true { "copying" } else { "progress" };
                            exports.start(&request.args, &turn.stop, &mut |progress| request.tell(name, progress))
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
        let dropped = Mutex::default();
        Self { dir, deliver, catalog, disks, sticks, cancelled, preview, mix, playing, passes, focus, session, dropped }
    }

    fn library(&self, request: Request) {
        if let Err(mpsc::SendError(Work::Ask(request))) = self.catalog.send(Work::Ask(request)) {
            request.reply(Err(STOPPED.into()));
        }
    }

    /// New music. The page hears how much it is, and asks for it, so that it also hears how it goes.
    fn drop_here(&self, places: Vec<PathBuf>) {
        let count = places.len();
        *self.dropped.lock().unwrap() = places;
        let page = self.session.load(Ordering::Acquire);
        (self.deliver)(json!({"dropped": {"count": count}, "session": page}));
    }

    /// Reads and writes on disks that can be slow, so the window doesn't wait for it.
    fn add(&self, request: Request, places: Vec<PathBuf>) {
        let (dir, passes) = (self.dir.clone(), self.passes.clone());
        thread::spawn(move || match library::music::chosen(&dir, &places, &request.args["find"]) {
            Ok(places) => {
                passes.begin(Look::These { places, all: false }, Box::new(|result| request.reply(result)));
            }
            Err(why) => request.reply(Err(why)),
        });
    }

    fn leave(&self, request: Request) {
        // The same right as for an export: a look that runs now would bring the folder back.
        let turn = match self.passes.export() {
            Ok(turn) => turn,
            Err(why) => return request.reply(Err(why)),
        };
        let dir = self.dir.clone();
        thread::spawn(move || {
            turn.ready();
            let place = request.args["place"].as_str().map(PathBuf::from);
            let answer = place.ok_or("Choose a folder of the library.".into());
            let answer = answer.and_then(|place| library::music::leave(&dir, &place));
            drop(turn);
            request.reply(answer);
        });
    }

    fn request(&self, message: &str, folder: Option<PathBuf>) {
        self.request_with(message, folder.into_iter().collect());
    }

    /// `picked`: only from the Mac's own panel, never from the page.
    fn request_with(&self, message: &str, picked: Vec<PathBuf>) {
        let Ok(value) = serde_json::from_str::<Value>(message) else { return };
        let Some(number) = value["number"].as_u64() else { return };
        let session = value["session"].as_u64().unwrap_or_default();
        let op = value["op"].as_str().unwrap_or_default();
        let request = Request::new(number, session, op, value["args"].clone(), self.deliver);
        if session != 0 {
            self.session.store(session, Ordering::Release);
        }
        match request.op.as_str() {
            "choose" if picked.is_empty() => request.reply(Ok(Value::Null)),
            "choose" => self.add(request, picked),
            "dropped" => match std::mem::take(&mut *self.dropped.lock().unwrap()) {
                places if places.is_empty() => request.reply(Ok(Value::Null)),
                places => self.add(request, places),
            },
            "leave" => self.leave(request),
            "resume" | "continue" => {
                let look = match request.op.as_str() {
                    "resume" => Look::All,
                    _ if request.args["look"] == true => Look::Quietly,
                    _ => Look::Nowhere,
                };
                self.passes.begin(look, Box::new(|result| request.reply(result)));
            }
            "cancel" => {
                // The page can send this just before an export begins here, or just after its end. The passes stay then.
                if request.args["export"] == true {
                    self.cancelled.store(true, Ordering::Release);
                    self.passes.cancel_export();
                } else {
                    self.passes.cancel();
                }
                request.reply(Ok(Value::Null));
            }
            "focus" => {
                *self.focus.lock().unwrap() = AudioId::parse(request.id());
                request.reply(Ok(Value::Null));
            }
            "drain" => {
                // A library worker that has stopped has nothing left to save, and Decks must still be able to quit.
                if let Err(mpsc::SendError(Work::Ask(request))) = self.catalog.send(Work::Ask(request)) {
                    let jobs = self.passes.clone();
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
            "mixLoad" | "mixHear" => self.library(self.mix.coming(request)),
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
            "sticks" => send(&self.sticks, request),
            "drives" | "preview" | "exportTracks" | "exportStick" | "exportChanges" | "stickEject" => {
                send(&self.disks, request);
            }
            "exportTo" => send(&self.disks, Request { folder: picked.into_iter().next(), ..request }),
            "exportStart" => match self.passes.export() {
                Ok(turn) => {
                    self.cancelled.store(false, Ordering::Release);
                    send(&self.disks, Request { turn: Some(turn), ..request });
                }
                Err(why) => request.reply(Err(why)),
            },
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

    /// Folders and files that the owner chose in the panel for this message, or dropped on the window without one.
    #[unsafe(no_mangle)]
    unsafe extern "C" fn decks_chosen(message: *const c_char, places: *const *const c_char, count: usize) {
        // All strings are borrowed for the duration of this call only.
        let text = |text: *const c_char| unsafe { CStr::from_ptr(text) }.to_string_lossy().into_owned();
        let places = (0..count).map(|n| PathBuf::from(text(unsafe { *places.add(n) }))).collect();
        let app = APP.get().unwrap();
        if message.is_null() { app.drop_here(places) } else { app.request_with(&text(message), places) }
    }

    #[unsafe(no_mangle)]
    extern "C" fn decks_interrupt() {
        let app = APP.get().unwrap();
        app.passes.cancel_all();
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
    if std::env::args().nth(1).is_some_and(|arg| arg == "--control") {
        std::process::exit(mix::control(std::env::args().nth(2).and_then(|n| n.parse().ok()).unwrap_or(10)));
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
        let places = |file: &str| -> Option<Vec<PathBuf>> {
            let lines = std::fs::read_to_string(root.join(file)).ok()?;
            Some(lines.lines().map(PathBuf::from).collect())
        };
        match message["op"].as_str() {
            Some("choose") => {
                app.request_with(&line, places("chosen").unwrap_or_else(|| vec![root.join("source")]));
            }
            Some("exportTo") => {
                app.request(&line, std::fs::read_to_string(root.join("picked")).ok().map(PathBuf::from));
            }
            // The hand of a test, which has no Finder.
            Some("testDrop") => app.drop_here(places("dropped").unwrap_or_default()),
            _ => app.request(&line, None),
        }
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
        let (catalog, incoming) = mpsc::channel::<Work>();
        app.catalog = catalog;
        app.request(r#"{"number":1,"op":"edit"}"#, None);
        app.request(r#"{"number":2,"op":"list"}"#, None);
        let worker = thread::spawn(move || {
            let Work::Ask(request) = incoming.recv().unwrap() else { panic!("nothing was found") };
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
