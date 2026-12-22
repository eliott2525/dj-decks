//! The Mac test window UI (`eframe` + `egui`), track loading, waveform drawing, beats editing, and `--smoke` driver.

use crate::mac::audio::AudioOutput;
use crate::mac::clock;
use deck_app::beats_file::{self, BeatsFile};
use deck_app::buttons::{Buttons, Key};
use deck_app::helpers::{
    DiagInfo, StartupArgs, describe_decode_outcome, describe_open_problem, format_diagnostics, format_time,
    parse_beats_inputs, smoke_track,
};
use deck_app::shape::Shape;
use deck_core::{Beats, Loaded, MAX_FRAMES, Press, State, Track};
use deck_decode::{Decoding, Problem};
use deck_live::{Nanos, Remote, Report};
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, Vec2};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, Instant};

/// Frames added to the waveform shape on each UI pass so long tracks never stall drawing.
const SHAPE_BUDGET_FRAMES: u64 = 65_536;

/// Visible span of the zoomed waveform, in seconds.
const DETAIL_WINDOW_SECS: f64 = 8.0;

/// Target redraw interval (~60 Hz) with vsync disabled.
const FRAME_INTERVAL: Duration = Duration::from_millis(16);

/// Hard watchdog limit for `--smoke` so CI never hangs past 15 seconds.
const SMOKE_TIMEOUT: Duration = Duration::from_secs(12);

/// Version shown in diagnostics. Set by the workflow for `try-*` tags, or Cargo version locally.
const APP_VERSION: &str = match option_env!("DJ_DECKS_VERSION") {
    Some(v) if !v.is_empty() => v,
    _ => env!("CARGO_PKG_VERSION"),
};

/// Shared main-thread controller used by both the winit event wrapper and the egui app.
pub struct DeckController {
    remote: Remote,
    buttons: Buttons,
    editing_text: bool,
    mouse_cue_down: bool,
}

impl DeckController {
    pub fn new(remote: Remote) -> Self {
        Self { remote, buttons: Buttons::new(), editing_text: false, mouse_cue_down: false }
    }

    pub fn is_editing_text(&self) -> bool {
        self.editing_text
    }

    pub fn set_editing_text(&mut self, editing: bool) {
        if editing && !self.editing_text {
            // Release any held keyboard keys cleanly when the owner clicks into a number field.
            if let Some(press) = self.buttons.focus_lost() {
                self.remote.press(press, clock::now_nanos());
            }
        }
        self.editing_text = editing;
    }

    /// Handles a key event immediately, right after winit delivers it.
    pub fn handle_key_event(&mut self, key: Key, is_down: bool, when: Nanos) {
        let press = if is_down { self.buttons.down(key) } else { self.buttons.up(key) };
        if let Some(press) = press {
            self.remote.press(press, when);
        }
    }

    /// Releases held keys when the window loses focus.
    pub fn handle_focus_lost(&mut self, when: Nanos) {
        if let Some(press) = self.buttons.focus_lost() {
            self.remote.press(press, when);
        }
        if self.mouse_cue_down {
            self.mouse_cue_down = false;
            self.remote.press(Press::CueUp, when);
        }
    }

    pub fn send_press(&mut self, press: Press, when: Nanos) {
        self.remote.press(press, when);
    }

    pub fn toggle_quantize_button(&mut self, when: Nanos) {
        let press = self.buttons.toggle_quantize();
        self.remote.press(press, when);
    }

    pub fn set_mouse_cue(&mut self, down: bool, when: Nanos) {
        if down && !self.mouse_cue_down {
            self.mouse_cue_down = true;
            self.remote.press(Press::CueDown, when);
        } else if !down && self.mouse_cue_down {
            self.mouse_cue_down = false;
            self.remote.press(Press::CueUp, when);
        }
    }

    pub fn report(&mut self, now: Nanos) -> Report {
        self.remote.report(now)
    }
}

struct LoadedTrack {
    name: String,
    path: Option<PathBuf>,
    track: Arc<Track>,
    decoding: Option<Decoding>,
    outcome_reported: bool,
    beats: Arc<Beats>,
    shape: Shape,
}

struct PendingOpen {
    path: PathBuf,
    rx: mpsc::Receiver<Result<Decoding, Problem>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SmokeStage {
    WaitWaveform,
    PlayStarted(Instant),
    WaitShot1,
    AfterPause(Instant),
    CueHold(Instant),
    AfterCueRelease(Instant),
    WaitShot2,
    Done,
}

struct SmokeRunner {
    folder: PathBuf,
    started_at: Instant,
    stage: SmokeStage,
    shot_done: Option<mpsc::Receiver<Result<(), String>>>,
    failed: Option<String>,
}

impl SmokeRunner {
    fn new(folder: PathBuf) -> Self {
        Self { folder, started_at: Instant::now(), stage: SmokeStage::WaitWaveform, shot_done: None, failed: None }
    }
}

/// The eframe application for the Mac test window.
pub struct TestWindowApp {
    controller: Rc<RefCell<DeckController>>,
    audio: AudioOutput,
    mac_kind: String,
    track: Option<LoadedTrack>,
    expected_track_id: u64,
    pending_open: Option<PendingOpen>,
    bpm_text: String,
    first_text: String,
    pending_beats: Option<Arc<Beats>>,
    beats_message: Option<String>,
    beats_error: Option<String>,
    error_message: Option<String>,
    notice_message: Option<String>,
    copied_until: Option<Instant>,
    smoke: Option<SmokeRunner>,
    smoke_exit_error: Rc<RefCell<Option<String>>>,
}

impl TestWindowApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        controller: Rc<RefCell<DeckController>>,
        audio: AudioOutput,
        initial_note: Option<String>,
        args: StartupArgs,
        smoke_exit_error: Rc<RefCell<Option<String>>>,
    ) -> Self {
        configure_dark_style(&cc.egui_ctx);

        let mut app = Self {
            controller,
            audio,
            mac_kind: clock::mac_kind(),
            track: None,
            expected_track_id: 0,
            pending_open: None,
            bpm_text: String::new(),
            first_text: String::new(),
            pending_beats: None,
            beats_message: None,
            beats_error: None,
            error_message: None,
            notice_message: initial_note,
            copied_until: None,
            smoke: None,
            smoke_exit_error,
        };

        if let Some(folder) = args.smoke_dir {
            if let Err(err) = std::fs::create_dir_all(&folder) {
                *app.smoke_exit_error.borrow_mut() = Some(format!("Could not create smoke folder: {err}"));
            } else {
                app.load_smoke_track();
                app.smoke = Some(SmokeRunner::new(folder));
            }
        } else if let Some(path) = args.initial_track {
            app.start_opening_file(path);
        }

        app
    }

    fn load_smoke_track(&mut self) {
        let rate = self.audio.info().rate;
        let (track, bf) = smoke_track(rate);
        let frames = track.expected_len().unwrap_or(MAX_FRAMES);
        let beats = Arc::new(Beats::steady(bf.bpm, bf.first, track.rate(), frames));
        self.bpm_text = format!("{}", bf.bpm);
        self.first_text = format!("{}", bf.first);
        self.install_track("Smoke test track".into(), None, track, None, beats);
    }

    fn start_opening_file(&mut self, path: PathBuf) {
        self.error_message = None;
        self.notice_message = None;
        let (tx, rx) = mpsc::sync_channel(1);
        let bg_path = path.clone();
        thread::Builder::new()
            .name("deck-open".into())
            .spawn(move || {
                let _ = tx.send(deck_decode::open(&bg_path));
            })
            .ok();
        self.pending_open = Some(PendingOpen { path, rx });
    }

    fn poll_pending_open(&mut self) {
        let Some(pending) = &self.pending_open else {
            return;
        };
        let Ok(result) = pending.rx.try_recv() else {
            return;
        };
        let path = pending.path.clone();
        self.pending_open = None;

        match result {
            Ok(decoding) => {
                let track = Arc::clone(&decoding.track);
                let name = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .map(str::to_string)
                    .unwrap_or_else(|| path.display().to_string());
                let (beats, bf, beats_err) = load_sidecar_beats(&path, &track);
                self.bpm_text = bf.map(|b| format!("{}", b.bpm)).unwrap_or_default();
                self.first_text = bf.map(|b| format!("{}", b.first)).unwrap_or_default();
                self.beats_error = beats_err;
                self.beats_message = None;
                self.pending_beats = None;
                self.install_track(name, Some(path), track, Some(decoding), beats);
            }
            Err(problem) => {
                self.error_message = Some(describe_open_problem(&path, &problem));
            }
        }
    }

    fn install_track(
        &mut self,
        name: String,
        path: Option<PathBuf>,
        track: Arc<Track>,
        decoding: Option<Decoding>,
        beats: Arc<Beats>,
    ) {
        let loaded = Loaded { track: track.another(), beats: Arc::clone(&beats) };
        self.expected_track_id += 1;
        self.controller.borrow_mut().send_press(Press::Load(loaded), clock::now_nanos());
        self.track =
            Some(LoadedTrack { name, path, track, decoding, outcome_reported: false, beats, shape: Shape::new() });
    }

    fn apply_or_queue_beats(&mut self, report: &Report) {
        let Some(loaded) = self.track.as_mut() else {
            self.beats_error = Some("Load a track first.".into());
            return;
        };
        let bf = match parse_beats_inputs(&self.bpm_text, &self.first_text) {
            Ok(bf) => bf,
            Err(err) => {
                self.beats_error = Some(err);
                return;
            }
        };
        self.beats_error = None;

        // Save the text file next to the track when loaded from disk.
        if let Some(track_path) = &loaded.path {
            let beats_path = beats_file::path_for(track_path);
            if let Err(err) = std::fs::write(&beats_path, beats_file::write(&bf)) {
                self.beats_error = Some(format!("Could not save {}: {err}", beats_path.display()));
                return;
            }
        }

        let frames = loaded.track.expected_len().unwrap_or(MAX_FRAMES);
        let new_beats = Arc::new(Beats::steady(bf.bpm, bf.first, loaded.track.rate(), frames));
        loaded.beats = Arc::clone(&new_beats);

        if matches!(report.status.state, State::Paused | State::Empty) {
            let req = Loaded { track: loaded.track.another(), beats: new_beats };
            self.expected_track_id += 1;
            self.controller.borrow_mut().send_press(Press::Load(req), clock::now_nanos());
            self.pending_beats = None;
            self.beats_message = Some("Beats saved and applied (reloaded at 00:00.000).".into());
        } else {
            self.pending_beats = Some(new_beats);
            self.beats_message = Some("Beats saved. Pause the track to apply them (resets to 00:00.000).".into());
        }
    }

    fn flush_pending_beats(&mut self, report: &Report) {
        if report.status.state != State::Paused {
            return;
        }
        let Some(new_beats) = self.pending_beats.take() else {
            return;
        };
        if let Some(loaded) = self.track.as_ref() {
            let req = Loaded { track: loaded.track.another(), beats: new_beats };
            self.expected_track_id += 1;
            self.controller.borrow_mut().send_press(Press::Load(req), clock::now_nanos());
            self.beats_message = Some("Beats applied while paused (reloaded at 00:00.000).".into());
        }
    }

    fn diag_info(&self, report: &Report) -> DiagInfo {
        let card = self.audio.info();
        DiagInfo::from_report(
            report,
            card.name.clone(),
            card.rate,
            card.block_size(),
            self.mac_kind.clone(),
            APP_VERSION.to_string(),
        )
    }

    fn step_smoke(&mut self, ctx: &egui::Context, report: &Report) {
        let diag_line = format_diagnostics(&self.diag_info(report));
        let waveform_ready =
            self.track.as_ref().is_some_and(|t| !t.shape.columns().is_empty() && t.shape.columns().len() >= 100);

        let Some(smoke) = self.smoke.as_mut() else {
            return;
        };

        if smoke.started_at.elapsed() >= SMOKE_TIMEOUT {
            let _ = std::fs::write(smoke.folder.join("numbers.txt"), format!("{diag_line}\n"));
            let reason = smoke.failed.clone().unwrap_or_else(|| "smoke test timed out before finishing".into());
            *self.smoke_exit_error.borrow_mut() = Some(reason);
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }

        // Check in-flight screenshot completion.
        if let Some(rx) = &smoke.shot_done {
            match rx.try_recv() {
                Ok(Ok(())) => {
                    smoke.shot_done = None;
                }
                Ok(Err(err)) => {
                    smoke.shot_done = None;
                    smoke.failed = Some(err);
                    *self.smoke_exit_error.borrow_mut() = smoke.failed.clone();
                    let _ = std::fs::write(smoke.folder.join("numbers.txt"), format!("{diag_line}\n"));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    return;
                }
                Err(mpsc::TryRecvError::Empty) => return,
                Err(mpsc::TryRecvError::Disconnected) => {
                    smoke.shot_done = None;
                    smoke.failed = Some("screenshot callback did not run".into());
                    *self.smoke_exit_error.borrow_mut() = smoke.failed.clone();
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    return;
                }
            }
        }

        match smoke.stage {
            SmokeStage::WaitWaveform => {
                if waveform_ready && smoke.started_at.elapsed() >= Duration::from_millis(300) {
                    let mut ctrl = self.controller.borrow_mut();
                    let now = clock::now_nanos();
                    ctrl.handle_key_event(Key::Space, true, now);
                    ctrl.handle_key_event(Key::Space, false, now + 10_000);
                    smoke.stage = SmokeStage::PlayStarted(Instant::now());
                }
            }
            SmokeStage::PlayStarted(since) => {
                if since.elapsed() >= Duration::from_millis(900) {
                    let path = smoke.folder.join("playing.png");
                    smoke.shot_done = Some(request_png_screenshot(ctx, path));
                    smoke.stage = SmokeStage::WaitShot1;
                }
            }
            SmokeStage::WaitShot1 => {
                // Screenshot 1 finished: press Space to pause, then tap Cue to set cue point.
                let mut ctrl = self.controller.borrow_mut();
                let now = clock::now_nanos();
                ctrl.handle_key_event(Key::Space, true, now);
                ctrl.handle_key_event(Key::Space, false, now + 10_000);
                smoke.stage = SmokeStage::AfterPause(Instant::now());
            }
            SmokeStage::AfterPause(since) => {
                if since.elapsed() >= Duration::from_millis(250) {
                    let mut ctrl = self.controller.borrow_mut();
                    let now = clock::now_nanos();
                    // Tap Cue while paused away from cue to move the cue point here, then hold Cue to preview.
                    ctrl.handle_key_event(Key::C, true, now);
                    ctrl.handle_key_event(Key::C, false, now + 10_000);
                    ctrl.handle_key_event(Key::C, true, now + 20_000);
                    smoke.stage = SmokeStage::CueHold(Instant::now());
                }
            }
            SmokeStage::CueHold(since) => {
                if since.elapsed() >= Duration::from_millis(400) {
                    let mut ctrl = self.controller.borrow_mut();
                    ctrl.handle_key_event(Key::C, false, clock::now_nanos());
                    smoke.stage = SmokeStage::AfterCueRelease(Instant::now());
                }
            }
            SmokeStage::AfterCueRelease(since) => {
                if since.elapsed() >= Duration::from_millis(250) {
                    let path = smoke.folder.join("after-cue.png");
                    smoke.shot_done = Some(request_png_screenshot(ctx, path));
                    smoke.stage = SmokeStage::WaitShot2;
                }
            }
            SmokeStage::WaitShot2 => {
                if let Err(err) = std::fs::write(smoke.folder.join("numbers.txt"), format!("{diag_line}\n")) {
                    *self.smoke_exit_error.borrow_mut() = Some(format!("Could not write numbers.txt: {err}"));
                }
                smoke.stage = SmokeStage::Done;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            SmokeStage::Done => {}
        }
    }
}

impl eframe::App for TestWindowApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        // Pace repaints at ~60 Hz by timer so vsync never blocks key delivery.
        ctx.request_repaint_after(FRAME_INTERVAL);

        if let Some(notice) = self.audio.poll_device() {
            self.notice_message = Some(notice);
        }
        self.poll_pending_open();

        // Accept files dropped onto the window, replacing any playing track.
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
        if let Some(path) = dropped.into_iter().last() {
            self.start_opening_file(path);
        }

        // Grow the waveform shape incrementally and notice when background decoding finishes with issues.
        if let Some(loaded) = self.track.as_mut() {
            let _ = loaded.shape.update(&loaded.track, SHAPE_BUDGET_FRAMES);
            if !loaded.outcome_reported
                && let Some(outcome) = loaded.decoding.as_ref().and_then(Decoding::outcome)
            {
                loaded.outcome_reported = true;
                if let Some(note) = describe_decode_outcome(&outcome) {
                    self.notice_message = Some(note);
                }
            }
        }

        let mut report = self.controller.borrow_mut().report(clock::now_nanos());
        // While a newly loaded track has not reached the audio thread yet, avoid flashing the old track's position.
        if self.track.is_some() && report.heard.track != self.expected_track_id {
            report.heard.position = 0.0;
            report.heard.state = State::Paused;
        }
        if self.track.is_some() && report.status.track != self.expected_track_id {
            report.status.cue = 0;
        }
        self.flush_pending_beats(&report);
        self.step_smoke(&ctx, &report);

        let hovering_file = ctx.input(|i| !i.raw.hovered_files.is_empty());

        egui::CentralPanel::default().show(ui, |ui| {
            ui.spacing_mut().item_spacing = Vec2::new(10.0, 10.0);

            // Header: track name, state, quantize, and heard time.
            ui.horizontal(|ui| {
                let title = self
                    .track
                    .as_ref()
                    .map(|t| t.name.as_str())
                    .unwrap_or("Drop an audio file here to start");
                ui.label(egui::RichText::new(title).size(18.0).strong().color(Color32::from_rgb(235, 238, 242)));

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let q_text = if report.status.quantize { "Quantize: On" } else { "Quantize: Off" };
                    let q_color = if report.status.quantize {
                        Color32::from_rgb(130, 200, 150)
                    } else {
                        Color32::from_rgb(150, 156, 166)
                    };
                    ui.label(egui::RichText::new(q_text).size(14.0).color(q_color));
                    ui.separator();
                    let (state_label, state_color) = state_badge(report.heard.state);
                    ui.label(egui::RichText::new(state_label).size(14.0).strong().color(state_color));
                });
            });

            // Position and length (using Report::heard, what is leaving the speaker now).
            ui.horizontal(|ui| {
                let (pos_str, len_str, decoding_note) = match &self.track {
                    Some(loaded) => {
                        let rate = f64::from(loaded.track.rate());
                        let pos = format_time(report.heard.position / rate);
                        let len = loaded
                            .track
                            .expected_len()
                            .map(|f| format_time(f as f64 / rate))
                            .unwrap_or_else(|| "--:--.---".into());
                        let note = if loaded.track.len().is_none() { " (decoding)" } else { "" };
                        (pos, len, note)
                    }
                    None => ("00:00.000".into(), "00:00.000".into(), ""),
                };
                ui.label(
                    egui::RichText::new(format!("{pos_str} / {len_str}{decoding_note}"))
                        .size(16.0)
                        .monospace()
                        .color(Color32::from_rgb(220, 224, 230)),
                );
                if let Some(loaded) = &self.track {
                    let cue_secs = report.status.cue as f64 / f64::from(loaded.track.rate());
                    ui.separator();
                    ui.label(
                        egui::RichText::new(format!("Cue: {}", format_time(cue_secs)))
                            .size(14.0)
                            .monospace()
                            .color(Color32::from_rgb(235, 175, 85)),
                    );
                }
            });

            // Error or status banner.
            if let Some(err) = &self.error_message {
                ui.label(egui::RichText::new(err).size(14.0).color(Color32::from_rgb(235, 110, 110)));
            } else if let Some(note) = &self.notice_message {
                ui.label(egui::RichText::new(note).size(13.0).color(Color32::from_rgb(175, 195, 220)));
            } else if self.pending_open.is_some() {
                ui.label(egui::RichText::new("Opening track...").size(13.0).color(Color32::from_rgb(175, 195, 220)));
            }

            // Zoomed waveform (~8 seconds around the heard position).
            draw_detail_waveform(ui, self.track.as_ref(), &report, hovering_file);

            // Whole-track overview waveform.
            draw_overview_waveform(ui, self.track.as_ref(), &report);

            // On-screen transport buttons (Play, holdable Cue, Quantize).
            ui.horizontal(|ui| {
                let play_text = if report.heard.state == State::Playing { "Pause (Space)" } else { "Play (Space)" };
                let play_btn = egui::Button::new(egui::RichText::new(play_text).size(15.0)).min_size(Vec2::new(130.0, 36.0));
                if ui.add(play_btn).clicked() {
                    self.controller.borrow_mut().send_press(Press::Play, clock::now_nanos());
                }

                let cue_btn = egui::Button::new(egui::RichText::new("Cue (C)").size(15.0))
                    .min_size(Vec2::new(110.0, 36.0))
                    .sense(Sense::click_and_drag());
                let cue_resp = ui.add(cue_btn);
                let cue_held = cue_resp.is_pointer_button_down_on();
                self.controller.borrow_mut().set_mouse_cue(cue_held, clock::now_nanos());

                let q_label = if report.status.quantize { "Quantize: On (Q)" } else { "Quantize: Off (Q)" };
                let q_btn = egui::Button::new(egui::RichText::new(q_label).size(15.0)).min_size(Vec2::new(150.0, 36.0));
                if ui.add(q_btn).clicked() {
                    self.controller.borrow_mut().toggle_quantize_button(clock::now_nanos());
                }
            });

            ui.separator();

            // Beats controls: BPM, first beat time, "First beat is here", Save & Apply.
            let mut apply_beats = false;
            let mut editing_any = false;
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("BPM").size(14.0));
                let bpm_resp = ui.add(egui::TextEdit::singleline(&mut self.bpm_text).desired_width(72.0));
                if bpm_resp.has_focus() {
                    editing_any = true;
                }
                if bpm_resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    apply_beats = true;
                }

                ui.label(egui::RichText::new("First beat (s)").size(14.0));
                let first_resp = ui.add(egui::TextEdit::singleline(&mut self.first_text).desired_width(88.0));
                if first_resp.has_focus() {
                    editing_any = true;
                }
                if first_resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    apply_beats = true;
                }

                if ui.button("First beat is here").clicked()
                    && let Some(loaded) = &self.track
                {
                    let cue_secs = report.status.cue as f64 / f64::from(loaded.track.rate());
                    self.first_text = format!("{cue_secs:.6}");
                    apply_beats = true;
                }

                if ui.button("Save beats").clicked() {
                    apply_beats = true;
                }
            });

            self.controller.borrow_mut().set_editing_text(editing_any);

            if apply_beats {
                self.apply_or_queue_beats(&report);
            }

            if let Some(err) = &self.beats_error {
                ui.label(egui::RichText::new(err).size(13.0).color(Color32::from_rgb(235, 110, 110)));
            } else if let Some(msg) = &self.beats_message {
                ui.label(egui::RichText::new(msg).size(13.0).color(Color32::from_rgb(165, 175, 188)));
            }

            ui.separator();

            // Diagnostic numbers line + Copy button.
            let diag = self.diag_info(&report);
            let diag_line = format_diagnostics(&diag);
            ui.horizontal_wrapped(|ui| {
                let normal = Color32::from_rgb(170, 176, 186);
                let red = Color32::from_rgb(235, 90, 90);
                let late_color = if diag.late_blocks > 0 { red } else { normal };
                let missing_color = if diag.missing_frames > 0 { red } else { normal };

                ui.label(egui::RichText::new(format!("late blocks: {}", diag.late_blocks)).size(13.0).color(late_color));
                ui.label(egui::RichText::new("|").size(13.0).color(normal));
                ui.label(egui::RichText::new(format!("late presses: {}", diag.late_presses)).size(13.0).color(normal));
                ui.label(egui::RichText::new("|").size(13.0).color(normal));
                ui.label(
                    egui::RichText::new(format!("sound missing: {}", diag.missing_frames))
                        .size(13.0)
                        .color(missing_color),
                );
                ui.label(egui::RichText::new("|").size(13.0).color(normal));
                let slowest_pct = if diag.slowest_ratio.is_finite() { diag.slowest_ratio * 100.0 } else { 0.0 };
                let delay_ms = if diag.delay_seconds.is_finite() { diag.delay_seconds * 1000.0 } else { 0.0 };
                ui.label(
                    egui::RichText::new(format!(
                        "slowest block: {slowest_pct:.1}% | press to sound: {delay_ms:.1} ms | card: {} ({} Hz, {} frames) | Mac: {} | version: {}",
                        diag.card_name, diag.card_rate, diag.card_block, diag.mac_kind, diag.version
                    ))
                    .size(13.0)
                    .color(normal),
                );

                let copied = self.copied_until.is_some_and(|t| Instant::now() < t);
                let copy_label = if copied { "Copied" } else { "Copy numbers" };
                if ui.button(copy_label).clicked() {
                    ctx.copy_text(diag_line.clone());
                    match clock::copy_to_clipboard(&diag_line) {
                        Ok(()) => self.copied_until = Some(Instant::now() + Duration::from_secs(2)),
                        Err(err) => self.error_message = Some(err),
                    }
                }
            });
        });
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.audio.shutdown();
    }
}

fn configure_dark_style(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = Color32::from_rgb(20, 22, 26);
    visuals.window_fill = Color32::from_rgb(20, 22, 26);
    visuals.extreme_bg_color = Color32::from_rgb(14, 16, 20);
    ctx.set_visuals(visuals);
}

fn state_badge(state: State) -> (&'static str, Color32) {
    match state {
        State::Empty => ("Empty", Color32::from_rgb(140, 146, 156)),
        State::Paused => ("Paused", Color32::from_rgb(215, 195, 130)),
        State::Playing => ("Playing", Color32::from_rgb(115, 205, 140)),
        State::Previewing => ("Previewing", Color32::from_rgb(235, 175, 85)),
    }
}

fn draw_detail_waveform(ui: &mut egui::Ui, loaded: Option<&LoadedTrack>, report: &Report, hovering_file: bool) {
    let desired = Vec2::new(ui.available_width(), 160.0);
    let (rect, _resp) = ui.allocate_exact_size(desired, Sense::hover());
    let painter = ui.painter_at(rect);

    let bg = if hovering_file { Color32::from_rgb(28, 36, 46) } else { Color32::from_rgb(14, 16, 20) };
    let border = if hovering_file { Color32::from_rgb(110, 165, 220) } else { Color32::from_rgb(46, 52, 62) };
    painter.rect_filled(rect, 4.0, bg);
    painter.rect_stroke(rect, 4.0, Stroke::new(1.0, border), egui::StrokeKind::Inside);

    let mid_y = rect.center().y;
    painter.line_segment(
        [Pos2::new(rect.left(), mid_y), Pos2::new(rect.right(), mid_y)],
        Stroke::new(1.0, Color32::from_rgb(34, 38, 46)),
    );

    let Some(loaded) = loaded else {
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            "Drop an audio file onto this window",
            FontId::proportional(15.0),
            Color32::from_rgb(130, 138, 150),
        );
        return;
    };

    let rate = f64::from(loaded.track.rate());
    let half_frames = (DETAIL_WINDOW_SECS * 0.5) * rate;
    let center_frame = report.heard.position;
    let view_start = center_frame - half_frames;
    let view_end = center_frame + half_frames;
    let span = view_end - view_start;
    let width = rect.width().max(1.0);
    let half_h = rect.height() * 0.44;

    // Beat grid lines inside the visible window.
    let places = loaded.beats.places();
    let first_idx = places.partition_point(|&b| b < view_start);
    for &beat in &places[first_idx..] {
        if beat > view_end {
            break;
        }
        let x = rect.left() + ((beat - view_start) / span) as f32 * width;
        painter.line_segment(
            [Pos2::new(x, rect.top() + 1.0), Pos2::new(x, rect.bottom() - 1.0)],
            Stroke::new(1.0, Color32::from_rgb(56, 64, 78)),
        );
    }

    // Waveform bars, one per horizontal point.
    let cols = width.ceil() as usize;
    let wave_color = Color32::from_rgb(112, 168, 224);
    for px in 0..cols {
        let f0 = view_start + (px as f64 / cols as f64) * span;
        let f1 = view_start + ((px + 1) as f64 / cols as f64) * span;
        let [lo, hi] = loaded.shape.between(f0, f1);
        if lo == 0.0 && hi == 0.0 {
            continue;
        }
        let x = rect.left() + px as f32 + 0.5;
        let y_top = mid_y - hi.clamp(-1.0, 1.0) * half_h;
        let y_bot = mid_y - lo.clamp(-1.0, 1.0) * half_h;
        painter.line_segment([Pos2::new(x, y_top), Pos2::new(x, y_bot.max(y_top + 1.0))], Stroke::new(1.0, wave_color));
    }

    // Cue point line.
    let cue = report.status.cue as f64;
    if cue >= view_start && cue <= view_end {
        let x = rect.left() + ((cue - view_start) / span) as f32 * width;
        let cue_color = Color32::from_rgb(235, 175, 85);
        painter.line_segment([Pos2::new(x, rect.top()), Pos2::new(x, rect.bottom())], Stroke::new(2.0, cue_color));
        painter.text(
            Pos2::new(x + 4.0, rect.top() + 4.0),
            Align2::LEFT_TOP,
            "CUE",
            FontId::proportional(11.0),
            cue_color,
        );
    }

    // Heard playhead at the center.
    let playhead_x = rect.center().x;
    painter.line_segment(
        [Pos2::new(playhead_x, rect.top()), Pos2::new(playhead_x, rect.bottom())],
        Stroke::new(2.0, Color32::from_rgb(240, 244, 248)),
    );
}

fn draw_overview_waveform(ui: &mut egui::Ui, loaded: Option<&LoadedTrack>, report: &Report) {
    let desired = Vec2::new(ui.available_width(), 56.0);
    let (rect, _resp) = ui.allocate_exact_size(desired, Sense::hover());
    let painter = ui.painter_at(rect);

    painter.rect_filled(rect, 4.0, Color32::from_rgb(14, 16, 20));
    painter.rect_stroke(rect, 4.0, Stroke::new(1.0, Color32::from_rgb(46, 52, 62)), egui::StrokeKind::Inside);

    let Some(loaded) = loaded else {
        return;
    };

    let decoded = loaded.track.decoded();
    let total = loaded.track.expected_len().unwrap_or(decoded).max(decoded).max(1) as f64;
    let width = rect.width().max(1.0);
    let mid_y = rect.center().y;
    let half_h = rect.height() * 0.42;

    // Decoded fraction tint when still decoding.
    if loaded.track.len().is_none() {
        let dec_w = ((decoded as f64 / total).clamp(0.0, 1.0) as f32) * width;
        let dec_rect = Rect::from_min_max(rect.min, Pos2::new(rect.left() + dec_w, rect.bottom()));
        painter.rect_filled(dec_rect, 2.0, Color32::from_rgb(20, 24, 30));
    }

    let cols = width.ceil() as usize;
    let wave_color = Color32::from_rgb(86, 126, 168);
    for px in 0..cols {
        let f0 = (px as f64 / cols as f64) * total;
        let f1 = ((px + 1) as f64 / cols as f64) * total;
        let [lo, hi] = loaded.shape.between(f0, f1);
        if lo == 0.0 && hi == 0.0 {
            continue;
        }
        let x = rect.left() + px as f32 + 0.5;
        let y_top = mid_y - hi.clamp(-1.0, 1.0) * half_h;
        let y_bot = mid_y - lo.clamp(-1.0, 1.0) * half_h;
        painter.line_segment([Pos2::new(x, y_top), Pos2::new(x, y_bot.max(y_top + 1.0))], Stroke::new(1.0, wave_color));
    }

    // Highlight box for the zoomed 8-second window.
    let half_frames = (DETAIL_WINDOW_SECS * 0.5) * f64::from(loaded.track.rate());
    let win_left = ((report.heard.position - half_frames) / total).clamp(0.0, 1.0) as f32 * width;
    let win_right = ((report.heard.position + half_frames) / total).clamp(0.0, 1.0) as f32 * width;
    let win_rect = Rect::from_min_max(
        Pos2::new(rect.left() + win_left, rect.top() + 1.0),
        Pos2::new(rect.left() + win_right.max(win_left + 2.0), rect.bottom() - 1.0),
    );
    painter.rect_filled(win_rect, 0.0, Color32::from_rgba_unmultiplied(220, 230, 245, 22));

    // Cue point marker.
    let cue_x = rect.left() + ((report.status.cue as f64 / total).clamp(0.0, 1.0) as f32) * width;
    painter.line_segment(
        [Pos2::new(cue_x, rect.top()), Pos2::new(cue_x, rect.bottom())],
        Stroke::new(2.0, Color32::from_rgb(235, 175, 85)),
    );

    // Heard position marker.
    let pos_x = rect.left() + ((report.heard.position / total).clamp(0.0, 1.0) as f32) * width;
    painter.line_segment(
        [Pos2::new(pos_x, rect.top()), Pos2::new(pos_x, rect.bottom())],
        Stroke::new(2.0, Color32::from_rgb(240, 244, 248)),
    );
}

fn load_sidecar_beats(track_path: &Path, track: &Track) -> (Arc<Beats>, Option<BeatsFile>, Option<String>) {
    let beats_path = beats_file::path_for(track_path);
    let text = match std::fs::read_to_string(&beats_path) {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return (Arc::new(Beats::default()), None, None),
        Err(err) => {
            return (Arc::new(Beats::default()), None, Some(format!("Could not read {}: {err}", beats_path.display())));
        }
    };
    match beats_file::parse(&text) {
        Ok(bf) => {
            let frames = track.expected_len().unwrap_or(MAX_FRAMES);
            let beats = Arc::new(Beats::steady(bf.bpm, bf.first, track.rate(), frames));
            (beats, Some(bf), None)
        }
        Err(err) => (Arc::new(Beats::default()), None, Some(format!("In {}: {err}", beats_path.display()))),
    }
}

fn request_png_screenshot(ctx: &egui::Context, path: PathBuf) -> mpsc::Receiver<Result<(), String>> {
    let (tx, rx) = mpsc::sync_channel(1);
    let ctx_clone = ctx.clone();
    ctx.request_screenshot(move |image: Arc<egui::ColorImage>| {
        let [w, h] = image.resolution();
        let rgba: Vec<u8> = image.pixels().iter().flat_map(|c| c.to_array()).collect();
        let res = image::save_buffer_with_format(
            &path,
            &rgba,
            w as u32,
            h as u32,
            image::ColorType::Rgba8,
            image::ImageFormat::Png,
        )
        .map_err(|err| format!("Could not save screenshot {}: {err}", path.display()));
        let _ = tx.send(res);
        ctx_clone.request_repaint();
    });
    rx
}
