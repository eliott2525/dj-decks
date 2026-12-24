//! The window, on a Mac and on Linux with a desktop. Its thread takes the events and gives the presses to the deck at once.
//! The pictures are made and put on the display by the drawing thread, so neither waits for the other.
use crate::{
    clock::{self, Nanos},
    deck::{self, DeckHandle},
    drawing::{self, Order, Pace, Watch},
    events::Hands,
    keys::{self, Does},
    music,
    options::Options,
    settings::{self, Settings, place_of},
    show::{Hand, Setup},
    sound::{self, Sound},
    turned::{Fit, Turn},
};
use deck_controls::{Act, Button};
use deck_face::{Finger, theme};
use deck_paint::fonts_of_the_computer;
use softbuffer::{Context, Surface};
use std::{
    num::NonZeroU32,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{Sender, channel},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use winit::{
    application::ApplicationHandler,
    dpi::{LogicalSize, PhysicalPosition, PhysicalSize},
    event::{ElementState, KeyEvent, MouseButton, MouseScrollDelta, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy, OwnedDisplayHandle},
    keyboard::{Key, ModifiersState, PhysicalKey},
    window::{Window, WindowId},
};

mod folder;
#[cfg(target_os = "macos")]
mod mac;

const TITLE: &str = "Deck Screen";
/// One step of the wheel of a mouse turns the knob by one.
const LINE: f32 = 26.0;

/// What other threads tell the thread of the window.
#[derive(Debug)]
enum Told {
    /// The screen asks for a folder.
    Open,
    /// The owner chose one.
    Chosen(PathBuf),
    /// For a test: a button goes down or up.
    Tap(Button, bool),
}

/// The size of the whole picture, in steps.
fn steps() -> (f32, f32) {
    let setup = Setup { body: true, scale: 1.0, player: 1, today: 0, can_open: true };
    setup.size()
}

fn fit(size: PhysicalSize<u32>) -> Option<Fit> {
    Fit::new((size.width as usize, size.height as usize), steps(), Turn::None)
}

/// The window's size, for the thread that draws, and whether it must put its picture there again.
struct Shared {
    size: AtomicU64,
    again: AtomicBool,
    /// Pictures that were put on the display.
    shown: AtomicU64,
}

impl Shared {
    fn set(&self, size: PhysicalSize<u32>) {
        self.size.store(u64::from(size.width) << 32 | u64::from(size.height), Ordering::Relaxed);
        self.again.store(true, Ordering::Release);
    }

    fn size(&self) -> PhysicalSize<u32> {
        let size = self.size.load(Ordering::Relaxed);
        PhysicalSize::new((size >> 32) as u32, size as u32)
    }
}

struct App {
    options: Options,
    settings: Settings,
    settings_file: Option<PathBuf>,
    proxy: EventLoopProxy<Told>,
    deck: Arc<DeckHandle>,
    hands: Hands,
    shared: Arc<Shared>,
    window: Option<Arc<Window>>,
    #[cfg(target_os = "macos")]
    link: Option<mac::Link>,
    orders: Option<Sender<Order>>,
    #[cfg(target_os = "linux")]
    feel: deck_board::Feel,
    /// Looks for the button board.
    #[cfg(target_os = "linux")]
    buttons: Option<crate::board::usb::Usb>,
    drawing: Option<JoinHandle<()>>,
    /// Where the mouse is, in pixels of the window.
    mouse: PhysicalPosition<f64>,
    modifiers: ModifiersState,
    /// The keys that are down, and what each did then. Another one with Shift must not change what its release does.
    down: Vec<(PhysicalKey, Button)>,
    asking: bool,
    started: Instant,
    /// What went wrong, for the end.
    wrong: Option<String>,
    ended: bool,
}

/// Runs the window until it is closed.
pub fn run(options: Options) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    let feel = crate::board::feel(options.feel.as_deref())?;
    #[cfg(not(target_os = "linux"))]
    if options.feel.is_some() {
        return Err("--feel is for the button board, and that only works on Linux".into());
    }
    let settings_file = settings::file();
    let settings = settings_file.as_deref().map(Settings::read).unwrap_or_default();
    let event_loop =
        EventLoop::<Told>::with_user_event().build().map_err(|err| format!("can't open a window: {err}"))?;
    let rate = sound::rate(options.card.as_deref());
    let (remote, player) = deck::engine(rate);
    let deck = Arc::new(DeckHandle::new(remote, clock::now()));
    let failed = |err| format!("can't start a thread: {err}");
    let _watch = Watch::start(deck.clone()).map_err(failed)?;
    let _sound = Sound::start(player, deck.clone(), options.card.clone()).map_err(failed)?;
    let mut app = App {
        hands: Hands::new(deck.clone(), true),
        options,
        settings,
        settings_file,
        proxy: event_loop.create_proxy(),
        deck,
        shared: Arc::new(Shared { size: AtomicU64::new(0), again: AtomicBool::new(true), shown: AtomicU64::new(0) }),
        window: None,
        #[cfg(target_os = "macos")]
        link: None,
        orders: None,
        #[cfg(target_os = "linux")]
        feel,
        #[cfg(target_os = "linux")]
        buttons: None,
        drawing: None,
        mouse: PhysicalPosition::new(0.0, 0.0),
        modifiers: ModifiersState::empty(),
        down: Vec::new(),
        asking: false,
        started: Instant::now(),
        wrong: None,
        ended: false,
    };
    event_loop.run_app(&mut app).map_err(|err| format!("the window stopped: {err}"))?;
    app.end();
    app.wrong.take().map_or(Ok(()), Err)
}

/// The moment of the event that is being handled.
fn when() -> Nanos {
    let now = clock::now();
    #[cfg(target_os = "macos")]
    return mac::event_time(now);
    #[cfg(not(target_os = "macos"))]
    now
}

impl App {
    fn open(&mut self, event_loop: &ActiveEventLoop) -> Result<(), String> {
        #[cfg(target_os = "macos")]
        mac::hear_every_move();
        let (wide, high) = steps();
        let (wide, high) = (f64::from(wide), f64::from(high));
        // As big as the picture, or as a small display allows.
        let room = event_loop.primary_monitor().or_else(|| event_loop.available_monitors().next());
        let room = room.map(|display| display.size().to_logical::<f64>(display.scale_factor()));
        let part = room.map_or(1.0, |room| (room.width * 0.95 / wide).min(room.height * 0.82 / high));
        let part = if part > 0.0 { part.min(1.0) } else { 1.0 };
        let size = self.settings.window.unwrap_or((wide * part, high * part));
        let look = Window::default_attributes()
            .with_title(TITLE)
            .with_inner_size(LogicalSize::new(size.0, size.1))
            .with_min_inner_size(LogicalSize::new(wide / 3.0, high / 3.0));
        let window = Arc::new(event_loop.create_window(look).map_err(|err| format!("can't open a window: {err}"))?);
        self.shared.set(window.inner_size());

        let said = |err| format!("can't draw in the window: {err}");
        let context = Context::new(event_loop.owned_display_handle()).map_err(said)?;
        let mut surface = Surface::new(&context, window.clone()).map_err(said)?;
        let setup = Setup {
            body: true,
            scale: fit(window.inner_size()).map_or(1.0, |fit| fit.scale),
            player: 1,
            today: self.options.today.unwrap_or_else(clock::today),
            can_open: folder::can_ask(),
        };
        let music = music::from(&self.options, || Some(self.settings.place()));
        let (orders, taken) = channel();
        let (shared, proxy) = (self.shared.clone(), self.proxy.clone());
        let present = move |show: &mut crate::show::Show, changed: bool| {
            if show.take_open() {
                let _ = proxy.send_event(Told::Open);
            }
            let again = shared.again.swap(false, Ordering::AcqRel);
            let size = shared.size();
            let Some(fit) = fit(size) else {
                return;
            };
            if fit.scale != show.setup().scale {
                show.resize(fit.scale);
                show.picture(clock::now());
            } else if !changed && !again {
                return;
            }
            if put(&mut surface, show, size, fit).is_ok() {
                shared.shown.fetch_add(1, Ordering::Relaxed);
            } else {
                shared.again.store(true, Ordering::Release);
            }
        };
        let pace = self.pace(&window);
        let drawing = drawing::start(setup, self.deck.clone(), music, taken, pace, present);
        self.drawing = Some(drawing.map_err(|err| format!("can't start a thread: {err}"))?);
        // Letters for names in other alphabets come a little later, because looking for them takes a while.
        let later = orders.clone();
        let _ = thread::Builder::new().name("fonts".into()).spawn(move || {
            let _ = later.send(Order::Fonts(fonts_of_the_computer()));
        });
        #[cfg(target_os = "linux")]
        {
            let buttons = crate::board::usb::Usb::start(self.deck.clone(), self.feel, orders.clone());
            self.buttons = Some(buttons.map_err(|err| format!("can't start a thread: {err}"))?);
        }
        self.orders = Some(orders);
        self.window = Some(window);
        Ok(())
    }

    #[cfg(target_os = "macos")]
    fn pace(&mut self, window: &Window) -> Box<dyn Pace> {
        match mac::Link::start(mac::display_of(window)) {
            Some((link, turns)) => {
                self.link = Some(link);
                Box::new(turns)
            }
            None => Box::new(drawing::Timer::new(refresh(window))),
        }
    }

    #[cfg(not(target_os = "macos"))]
    fn pace(&mut self, window: &Window) -> Box<dyn Pace> {
        Box::new(drawing::Timer::new(refresh(window)))
    }

    fn give(&self, hands: Vec<Hand>, when: Nanos) {
        if let Some(orders) = &self.orders {
            for hand in hands {
                let _ = orders.send(Order::Hand(hand, when));
            }
        }
    }

    fn steps_at(&self, place: PhysicalPosition<f64>) -> Option<(f32, f32)> {
        Some(fit(self.shared.size())?.steps(place.x, place.y))
    }

    fn pointer(&mut self, finger: Finger, when: Nanos) {
        if let Some((x, y)) = self.steps_at(self.mouse) {
            let hands = self.hands.pointer(finger, x, y, when);
            self.give(hands, when);
        }
    }

    fn key(&mut self, event: &KeyEvent, when: Nanos) {
        if event.state == ElementState::Released {
            if let Some(at) = self.down.iter().position(|(place, _)| *place == event.physical_key) {
                let (_, button) = self.down.remove(at);
                let hands = self.hands.button(button, false, when);
                self.give(hands, when);
            }
            return;
        }
        let held = self.modifiers;
        if held.super_key() || held.control_key() {
            let open = matches!(&event.logical_key, Key::Character(sign) if sign.eq_ignore_ascii_case("o"));
            if open && !event.repeat {
                self.ask();
            }
            return;
        }
        if held.alt_key() {
            return;
        }
        let Some(does) = keys::does(&event.logical_key, event.physical_key, held.shift_key()) else {
            return;
        };
        if event.repeat && !does.repeats() {
            return;
        }
        match does {
            Does::Button(button) => {
                self.down.retain(|(place, _)| *place != event.physical_key);
                self.down.push((event.physical_key, button));
                let hands = self.hands.button(button, true, when);
                self.give(hands, when);
            }
            Does::Turn(steps) => {
                let hands = self.hands.turn(steps, when);
                self.give(hands, when);
            }
            Does::TempoBy(by) => self.deck.act(Act::TempoBy(by), when),
            Does::TempoZero => self.deck.act(Act::Tempo(0.0), when),
        }
    }

    fn let_go(&mut self, when: Nanos) {
        self.down.clear();
        let hands = self.hands.let_go(when);
        self.give(hands, when);
    }

    fn ask(&mut self) {
        if !self.asking && folder::can_ask() {
            self.asking = true;
            let proxy = self.proxy.clone();
            // Without an answer, the empty path says that it is over.
            folder::ask(move |path| drop(proxy.send_event(Told::Chosen(path.unwrap_or_default()))));
        }
    }

    fn choose(&mut self, path: PathBuf) {
        let place = place_of(&path);
        let (deck_shelf::Place::Stick(folder) | deck_shelf::Place::Folder(folder)) = &place else {
            return;
        };
        self.settings.folder = Some(folder.clone());
        self.save();
        if let Some(orders) = &self.orders {
            let _ = orders.send(Order::Open(place));
        }
    }

    fn save(&mut self) {
        if let Some(window) = &self.window {
            let size = window.inner_size().to_logical::<f64>(window.scale_factor());
            // A window over the whole display isn't a size that somebody chose.
            if window.fullscreen().is_none() && size.width > 1.0 {
                self.settings.window = Some((size.width, size.height));
            }
        }
        if let Some(file) = &self.settings_file
            && let Err(err) = self.settings.write(file)
        {
            eprintln!("can't write '{}': {err}", file.display());
        }
    }

    /// The buttons come up, the size is remembered, and the drawing ends before its window does.
    fn end(&mut self) {
        if std::mem::replace(&mut self.ended, true) {
            return;
        }
        self.let_go(clock::now());
        #[cfg(target_os = "linux")]
        drop(self.buttons.take());
        if self.options.close.is_none() {
            self.save();
        }
        if let Some(orders) = self.orders.take() {
            let _ = orders.send(Order::Stop);
        }
        if let Some(drawing) = self.drawing.take() {
            let _ = drawing.join();
        }
    }

    /// For a test: writes what is on the window, says how it went, and ends.
    fn close_by_itself(&mut self, picture: PathBuf) {
        let Some(orders) = &self.orders else {
            return;
        };
        let pictures = self.shared.shown.load(Ordering::Relaxed);
        let written = drawing::report(orders, &self.deck, picture, self.started.elapsed(), pictures);
        self.wrong = written.err();
    }
}

/// For a test: taps these buttons, one a second, as the keys would.
fn tap_by_itself(proxy: EventLoopProxy<Told>, taps: Vec<Button>) {
    let _ = thread::Builder::new().name("taps".into()).spawn(move || {
        for button in taps {
            thread::sleep(Duration::from_millis(900));
            let _ = proxy.send_event(Told::Tap(button, true));
            thread::sleep(Duration::from_millis(100));
            let _ = proxy.send_event(Told::Tap(button, false));
        }
    });
}

fn refresh(window: &Window) -> f64 {
    let display = window.current_monitor().and_then(|display| display.refresh_rate_millihertz());
    display.map_or(60.0, |rate| f64::from(rate) / 1000.0)
}

type Drawn = Surface<OwnedDisplayHandle, Arc<Window>>;

fn put(surface: &mut Drawn, show: &crate::show::Show, size: PhysicalSize<u32>, fit: Fit) -> Result<(), String> {
    let (Some(wide), Some(high)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) else {
        return Ok(());
    };
    let said = |err: softbuffer::SoftBufferError| err.to_string();
    surface.resize(wide, high).map_err(said)?;
    let mut buffer = surface.buffer_mut().map_err(said)?;
    fit.copy(show.paint().pixels(), show.paint().size(), &mut buffer, size.width as usize, theme::ROOM.rgb());
    buffer.present().map_err(said)
}

impl ApplicationHandler<Told> for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        if let Err(why) = self.open(event_loop) {
            self.wrong = Some(why);
            event_loop.exit();
        }
        let taps = std::mem::take(&mut self.options.taps);
        if !taps.is_empty() {
            tap_by_itself(self.proxy.clone(), taps);
        }
        if let Some((seconds, _)) = &self.options.close {
            event_loop.set_control_flow(ControlFlow::WaitUntil(self.started + Duration::from_secs_f64(*seconds)));
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if let Some((seconds, picture)) = self.options.close.clone()
            && self.started.elapsed().as_secs_f64() >= seconds
        {
            self.options.close = Some((f64::INFINITY, PathBuf::new()));
            self.close_by_itself(picture);
            event_loop.exit();
        }
    }

    fn user_event(&mut self, _: &ActiveEventLoop, told: Told) {
        match told {
            Told::Open => self.ask(),
            Told::Chosen(path) => {
                self.asking = false;
                if !path.as_os_str().is_empty() {
                    self.choose(path);
                }
            }
            Told::Tap(button, down) => {
                let when = clock::now();
                let hands = self.hands.button(button, down, when);
                self.give(hands, when);
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        let when = when();
        match event {
            WindowEvent::KeyboardInput { event, is_synthetic, .. } => {
                // X11 makes up presses of the keys that are down when the window gets the keyboard. Nobody pressed them here.
                if !(is_synthetic && event.state == ElementState::Pressed) {
                    self.key(&event, when);
                }
            }
            WindowEvent::ModifiersChanged(now) => self.modifiers = now.state(),
            WindowEvent::MouseInput { state, button: MouseButton::Left, .. } => {
                self.pointer(if state == ElementState::Pressed { Finger::Down } else { Finger::Up }, when);
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.mouse = position;
                self.pointer(Finger::Move, when);
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let scale = fit(self.shared.size()).map_or(1.0, |fit| fit.scale);
                // Down is above 0 for us, and below 0 here. Sideways counts when it is more.
                let (across, down) = match delta {
                    MouseScrollDelta::LineDelta(across, down) => (-across * LINE, -down * LINE),
                    MouseScrollDelta::PixelDelta(by) => (-by.x as f32 / scale, -by.y as f32 / scale),
                };
                if let Some((x, y)) = self.steps_at(self.mouse) {
                    let by = if across.abs() > down.abs() { across } else { down };
                    let hands = self.hands.scroll(x, y, by, when);
                    self.give(hands, when);
                }
            }
            WindowEvent::Focused(false) => self.let_go(when),
            WindowEvent::DroppedFile(path) => self.choose(path),
            WindowEvent::Resized(size) => self.shared.set(size),
            WindowEvent::RedrawRequested => self.shared.again.store(true, Ordering::Release),
            #[cfg(target_os = "macos")]
            WindowEvent::Moved(_) | WindowEvent::ScaleFactorChanged { .. } => {
                if let (Some(link), Some(window)) = (&mut self.link, &self.window) {
                    link.go_to(mac::display_of(window));
                }
            }
            WindowEvent::CloseRequested => event_loop.exit(),
            _ => {}
        }
    }

    fn exiting(&mut self, _: &ActiveEventLoop) {
        // On a Mac, Quit in the menu ends the program without coming back to `run`.
        self.end();
    }
}

/// Whether a window can be opened here. On Linux without a desktop, the program takes the panel. A desktop with Wayland says
/// `DISPLAY` too, for programs like this one.
pub fn has_desktop() -> bool {
    !cfg!(target_os = "linux") || std::env::var_os("DISPLAY").is_some_and(|value| !value.is_empty())
}
