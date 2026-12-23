//! Mac entry point and winit `ApplicationHandler` wrapper for immediate key and mouse delivery.

mod audio;
mod clock;
mod step5;
mod ui;

use crate::mac::ui::{DeckController, TestWindowApp};
use deck_app::buttons::Key;
use deck_app::helpers::{Timeline, format_clock_probe_lines, parse_args};
use eframe::{EframeWinitApplication, NativeOptions, UserEvent, egui};
use std::cell::RefCell;
use std::rc::Rc;
use winit::application::ApplicationHandler;
use winit::event::{DeviceEvent, DeviceId, ElementState, KeyEvent, Modifiers, MouseButton, StartCause, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::keyboard::{Key as WinitKey, NamedKey};
use winit::window::WindowId;

pub fn run() -> Result<(), String> {
    let origin = clock::now_nanos();
    let args = parse_args(std::env::args().skip(1))?;

    if let Some(secs) = args.probe_silence_secs {
        let out = audio::run_silence_probe(secs, args.skip_clock_probe, origin)?;
        print!("{out}");
        return Ok(());
    }
    if let Some(secs) = args.probe_audio_secs {
        let out = audio::run_audio_only_probe(secs, args.skip_clock_probe, origin)?;
        print!("{out}");
        return Ok(());
    }

    let mut timeline = Timeline::new(origin);
    let clock_probe = if args.skip_clock_probe {
        deck_app::helpers::ClockProbe::default()
    } else {
        timeline.mark(clock::now_nanos(), "clock probe started");
        let probe = audio::probe_coreaudio_clock();
        timeline.mark(clock::now_nanos(), "clock probe done");
        probe
    };
    if args.clock_check {
        println!("{}", format_clock_probe_lines(&clock_probe));
        return Ok(());
    }

    let initial_rate = audio::initial_sample_rate();
    let (remote, player) = deck_live::connect(deck_app::make_engine(initial_rate), initial_rate);
    // Start the sound card only after the window has drawn its first picture, so window and GPU setup never compete
    // with the first audio callbacks.
    let pending_player = Some(player);

    let controller = Rc::new(RefCell::new(DeckController::new(remote)));
    let controller_for_app = Rc::clone(&controller);
    let smoke_exit_error: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
    let smoke_exit_for_app = Rc::clone(&smoke_exit_error);

    let mut native_options = NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("dj-decks")
            .with_inner_size([920.0, 670.0])
            .with_min_inner_size([720.0, 610.0]),
        persist_window: false,
        ..Default::default()
    };
    // Do not wait for display vsync: drawing must never hold back keyboard or mouse events.
    native_options.glow_options.vsync = false;

    let event_loop = EventLoop::<UserEvent>::with_user_event()
        .build()
        .map_err(|err| format!("Could not create window event loop: {err}"))?;

    let inner = eframe::create_native(
        "dj-decks",
        native_options,
        Box::new(move |cc| {
            timeline.mark(clock::now_nanos(), "window made");
            Ok(Box::new(TestWindowApp::new(
                cc,
                controller_for_app,
                None,
                pending_player,
                initial_rate,
                clock_probe,
                None,
                timeline,
                args,
                smoke_exit_for_app,
            )))
        }),
        &event_loop,
    );

    let mut wrapper = DeckEventWrapper { inner, controller, modifiers: Modifiers::default(), scale_factor: 1.0 };
    event_loop.run_app(&mut wrapper).map_err(|err| format!("Window loop error: {err}"))?;

    if let Some(err) = smoke_exit_error.borrow_mut().take() {
        return Err(err);
    }
    Ok(())
}

/// Wraps `EframeWinitApplication` to send keyboard and mouse transport presses at once with their OS timestamps.
struct DeckEventWrapper<'a> {
    inner: EframeWinitApplication<'a>,
    controller: Rc<RefCell<DeckController>>,
    modifiers: Modifiers,
    scale_factor: f64,
}

impl ApplicationHandler<UserEvent> for DeckEventWrapper<'_> {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        self.inner.resumed(event_loop);
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, window_id: WindowId, event: WindowEvent) {
        match &event {
            WindowEvent::ModifiersChanged(new_mods) => {
                self.modifiers = *new_mods;
                let when = clock::modifier_event_nanos(clock::now_nanos());
                self.controller.borrow_mut().handle_shift(new_mods.state().shift_key(), when);
            }
            WindowEvent::MouseWheel { .. } => {
                // `winit` doesn't tell the momentum of the Mac from the fingers, so the event of the system is asked.
                if let Some(event) = clock::finger_event(clock::now_nanos()) {
                    self.controller.borrow_mut().handle_fingers(event);
                }
                // Nothing in this window scrolls.
                return;
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                self.scale_factor = *scale_factor;
                self.controller.borrow_mut().set_scale_factor(*scale_factor as f32);
            }
            WindowEvent::CursorMoved { position, .. } => {
                let scale = f64::from(self.controller.borrow().scale_factor().max(0.1));
                self.scale_factor = scale;
                // Keep full `f64` fractional points so fine trackpad movements reach the wheel unrounded.
                let logical = (position.x / scale, position.y / scale);
                let now = clock::now_nanos();
                let (kind, when) = clock::pointer_move_event(now);
                self.controller.borrow_mut().handle_cursor_moved(logical, kind, when);
            }
            WindowEvent::CursorLeft { .. } => {
                self.controller.borrow_mut().handle_cursor_left();
            }
            WindowEvent::Focused(false) => {
                self.controller.borrow_mut().handle_focus_lost(clock::now_nanos());
            }
            WindowEvent::CloseRequested | WindowEvent::Destroyed => {
                self.controller.borrow_mut().handle_window_close(clock::now_nanos());
            }
            WindowEvent::MouseInput { state, button: MouseButton::Left, .. } => {
                let now = clock::now_nanos();
                let is_down = *state == ElementState::Pressed;
                let when = clock::mouse_event_nanos(is_down, now);
                // Send transport buttons and waveform touch on the way down (and Cue/hand release on the way up).
                self.controller.borrow_mut().handle_left_mouse_at_cursor(is_down, when);
            }
            WindowEvent::KeyboardInput { event: key_event, is_synthetic, .. } => {
                let state = self.modifiers.state();
                let shortcut_mod = state.super_key() || state.control_key() || state.alt_key();
                let allow_press = !shortcut_mod && !self.controller.borrow().is_editing_text();
                let is_down = key_event.state == ElementState::Pressed;
                let is_repeat = key_event.repeat;
                let mapped = map_deck_key(key_event, state.shift_key());
                let now = clock::now_nanos();
                let when = if *is_synthetic { now } else { clock::key_event_nanos(is_down, now) };
                // Repeats never press; releases match by physical key even if Ctrl/Cmd/Alt is held or layout changed.
                let consumed = self.controller.borrow_mut().handle_physical_key(
                    key_event.physical_key,
                    mapped,
                    is_down,
                    is_repeat,
                    allow_press,
                    when,
                );
                if consumed {
                    // Do not forward deck keys to egui so focused buttons never double-fire.
                    return;
                }
            }
            _ => {}
        }

        self.inner.window_event(event_loop, window_id, event);
    }

    fn new_events(&mut self, event_loop: &ActiveEventLoop, cause: StartCause) {
        self.inner.new_events(event_loop, cause);
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: UserEvent) {
        self.inner.user_event(event_loop, event);
    }

    fn device_event(&mut self, event_loop: &ActiveEventLoop, device_id: DeviceId, event: DeviceEvent) {
        self.inner.device_event(event_loop, device_id, event);
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        self.inner.about_to_wait(event_loop);
    }

    fn suspended(&mut self, event_loop: &ActiveEventLoop) {
        self.inner.suspended(event_loop);
    }

    fn exiting(&mut self, event_loop: &ActiveEventLoop) {
        self.inner.exiting(event_loop);
    }

    fn memory_warning(&mut self, event_loop: &ActiveEventLoop) {
        self.inner.memory_warning(event_loop);
    }
}

/// Maps logical keys, so AZERTY and QWERTY both work.
fn map_deck_key(event: &KeyEvent, shift: bool) -> Option<Key> {
    match &event.logical_key {
        WinitKey::Named(NamedKey::Space) => Some(Key::Space),
        WinitKey::Named(NamedKey::ArrowUp) => Some(if shift { Key::TempoUpBig } else { Key::TempoUp }),
        WinitKey::Named(NamedKey::ArrowDown) => Some(if shift { Key::TempoDownBig } else { Key::TempoDown }),
        WinitKey::Named(NamedKey::ArrowLeft) => Some(if shift { Key::JumpHalve } else { Key::JumpBack }),
        WinitKey::Named(NamedKey::ArrowRight) => Some(if shift { Key::JumpDouble } else { Key::JumpForward }),
        WinitKey::Character(ch) if ch.eq_ignore_ascii_case("c") => Some(Key::C),
        WinitKey::Character(ch) if ch.eq_ignore_ascii_case("q") => Some(Key::Q),
        WinitKey::Character(ch) if ch.eq_ignore_ascii_case("i") => Some(Key::I),
        WinitKey::Character(ch) if ch.eq_ignore_ascii_case("o") => Some(Key::O),
        WinitKey::Character(ch) if ch.eq_ignore_ascii_case("k") => Some(Key::K),
        WinitKey::Character(ch) if ch.eq_ignore_ascii_case("r") => Some(Key::R),
        WinitKey::Character(ch) if ch.eq_ignore_ascii_case("w") => Some(Key::W),
        WinitKey::Character(ch) if ch.eq_ignore_ascii_case("l") => Some(Key::L),
        WinitKey::Character(ch) if ch.eq_ignore_ascii_case("h") => Some(Key::H),
        WinitKey::Character(ch) if ch.eq_ignore_ascii_case("d") => Some(Key::D),
        WinitKey::Character(ch) if ch.eq_ignore_ascii_case("n") => Some(Key::N),
        WinitKey::Character(ch) if ch.eq_ignore_ascii_case("m") => Some(Key::M),
        WinitKey::Character(ch) if ch.eq_ignore_ascii_case("s") => Some(Key::S),
        WinitKey::Character(ch) if ch.eq_ignore_ascii_case("b") => Some(Key::B),
        WinitKey::Character(ch) if ch.eq_ignore_ascii_case("v") => Some(Key::V),
        _ => None,
    }
}
