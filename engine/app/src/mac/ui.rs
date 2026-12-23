//! The Mac test window UI (`eframe` + `egui`), track loading, waveform drawing, beats editing, and `--smoke` driver.

use crate::mac::audio::{AudioOutput, DevicePoll};
use crate::mac::clock;
use crate::mac::step5::{Next, STEP_5_CHECKS, Step5};
use deck_app::beats_file::{self, BeatsFile};
use deck_app::buttons::{Key, WheelMode, weight_label};
use deck_app::find_beats::{
    Answer, GRID_STEP, Search, after_load, doubts, fields, model_file, moved, next_bar_start, times_tempo,
};
use deck_app::fingers::{FingerEvent, FingerReport, Fingers};
use deck_app::helpers::{
    ButtonRects, ClockProbe, CounterOffsets, DeckInput, DiagInfo, HandSample, OverloadLog, PointerMoveKind, Rect2,
    SpeedPoint, StartupArgs, TARGET_BLOCK_FRAMES, Timeline, WheelDrag, WheelPointerEvent, describe_decode_outcome,
    describe_open_problem, effective_bpm_at, format_clock_probe_lines, format_diagnostics, format_drag_step,
    format_loop_info, format_loop_size, format_nudge, format_size, format_tempo_info, format_tempo_percent,
    format_time, loop_labels_outside, parse_beats_inputs, presses_for_new_deck, slip_label, slip_was_on, smoke_track,
    steady_beats_for_track,
};
use deck_app::shape::Shape;
use deck_core::{Beats, Engine, Loaded, Loop, Press, State, Track, Wheel};
use deck_decode::{Decoding, Problem};
use deck_live::{LateEvent, Nanos, Player, Remote, Report, Weight};
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, Vec2};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, Instant};
use winit::keyboard::{KeyCode, PhysicalKey};

/// Frames added to the waveform shape on each UI pass so long tracks never stall drawing.
const SHAPE_BUDGET_FRAMES: u64 = 65_536;

/// Visible span of the zoomed waveform, in seconds.
const DETAIL_WINDOW_SECS: f64 = WheelMode::DETAIL_WINDOW_SECS;

/// Target redraw interval (~60 Hz) with vsync disabled.
const FRAME_INTERVAL: Duration = Duration::from_millis(16);

/// The checks of the tempo and key lock (rules 40 to 54).
const SMOKE_CHECK_TEMPO: bool = true;

/// The checks of the hand on the wheel (rules 55 to 70).
const SMOKE_CHECK_SCRATCH: bool = true;

/// Hard watchdog limit for `--smoke` so CI never hangs.
const SMOKE_TIMEOUT: Duration = if SMOKE_CHECK_TEMPO { Duration::from_secs(35) } else { Duration::from_secs(27) };

/// Window background fill (dark theme regardless of macOS light/dark mode).
const BG_PANEL: Color32 = Color32::from_rgb(20, 22, 26);

/// Well background for waveforms and text fields.
const BG_WELL: Color32 = Color32::from_rgb(13, 15, 19);

/// Version shown in diagnostics. Set by the workflow for `try-*` tags, or Cargo version locally.
const APP_VERSION: &str = match option_env!("DJ_DECKS_VERSION") {
    Some(v) if !v.is_empty() => v,
    _ => env!("CARGO_PKG_VERSION"),
};

/// Shared main-thread controller used by both the winit event wrapper and the egui app.
pub struct DeckController {
    remote: Remote,
    input: DeckInput<PhysicalKey>,
    wheel_drag: WheelDrag,
    fingers: Fingers,
    hand_reports_sent: u64,
    nudge_reports_sent: u64,
    editing_text: bool,
    button_rects: ButtonRects,
    cursor_pos: Option<(f64, f64)>,
    scale_factor: f32,
    /// Optional event recorder used only by `--probe-mouse`.
    mouse_probe_log: Option<Vec<(f64, Nanos)>>,
}

impl DeckController {
    pub fn new(remote: Remote) -> Self {
        Self {
            remote,
            input: DeckInput::new(),
            wheel_drag: WheelDrag::new(),
            fingers: Fingers::new(),
            hand_reports_sent: 0,
            nudge_reports_sent: 0,
            editing_text: false,
            button_rects: ButtonRects::default(),
            cursor_pos: None,
            scale_factor: 1.0,
            mouse_probe_log: None,
        }
    }

    pub fn quantize(&self) -> bool {
        self.input.quantize()
    }

    pub fn key_lock(&self) -> bool {
        self.input.key_lock()
    }

    pub fn tempo(&self) -> f64 {
        self.input.tempo()
    }

    pub fn wheel_mode(&self) -> WheelMode {
        self.input.wheel_mode()
    }

    pub fn disc_weight(&self) -> Weight {
        self.input.disc_weight()
    }

    /// The smallest step of the pointer in all drags so far, in points.
    pub fn drag_step(&self) -> Option<f64> {
        self.wheel_drag.smallest_step()
    }

    pub fn is_hand_active(&self) -> bool {
        self.wheel_drag.is_active()
    }

    pub fn hand_reports_sent(&self) -> u64 {
        self.hand_reports_sent
    }

    pub fn nudge_reports_sent(&self) -> u64 {
        self.nudge_reports_sent
    }

    /// The size of the next automatic loop, in beats.
    pub fn loop_size(&self) -> f64 {
        self.input.buttons().loop_size()
    }

    /// The size of a beat jump, in beats.
    pub fn jump_size(&self) -> f64 {
        self.input.buttons().jump_size()
    }

    /// The nudge of the keys, as a change of speed.
    pub fn bend(&self) -> f64 {
        self.input.buttons().bend()
    }

    /// Whether two fingers turn the edge now.
    pub fn on_edge(&self) -> bool {
        self.fingers.on_edge()
    }

    fn send_fingers(&mut self, reports: impl IntoIterator<Item = FingerReport>) {
        for report in reports {
            match report {
                FingerReport::Hand(sample, when) => self.send_hand(sample, when),
                FingerReport::Nudge(gone, when) => {
                    self.remote.nudge(gone, when);
                    self.nudge_reports_sent = self.nudge_reports_sent.saturating_add(1);
                }
            }
        }
    }

    /// Two fingers on the trackpad, or a mouse wheel (also used by `--smoke`).
    pub fn handle_fingers(&mut self, event: FingerEvent) {
        let plays = matches!(self.remote.report(event.when).status.state, State::Playing | State::Previewing);
        let reports = self.fingers.handle(event, plays, &mut self.wheel_drag);
        self.send_fingers(reports);
    }

    /// Shift went down or came up: a nudge that is held follows it.
    pub fn handle_shift(&mut self, shift: bool, when: Nanos) {
        if let Some(press) = self.input.buttons_mut().set_shift(shift) {
            self.remote.press(press, when);
        }
    }

    /// Once for each picture: a mouse wheel that has stopped lets go, and the size on the screen follows the loop.
    pub fn tick(&mut self, now: Nanos, report: &Report) {
        let over = self.fingers.tick(now);
        self.send_fingers(over);
        self.input.buttons_mut().follow(report);
    }

    /// Nothing stays held: no hand, no Cue and no nudge.
    fn let_go(&mut self, drag_event: WheelPointerEvent, when: Nanos) {
        if let Some((sample, at_when)) = self.wheel_drag.handle_event(drag_event) {
            self.send_hand(sample, at_when);
        }
        let stopped = self.fingers.stop(when);
        self.send_fingers(stopped);
        self.remote.stop_disc(when);
        for press in self.input.let_go() {
            self.remote.press(press, when);
        }
    }

    pub fn start_mouse_probe_log(&mut self) {
        self.mouse_probe_log = Some(Vec::with_capacity(256));
    }

    pub fn take_mouse_probe_log(&mut self) -> Vec<(f64, Nanos)> {
        self.mouse_probe_log.take().unwrap_or_default()
    }

    pub fn loop_blend(&self) -> u32 {
        self.input.loop_blend()
    }

    pub fn replace_remote(&mut self, remote: Remote) {
        self.remote = remote;
        self.remote.set_loop_blend(f64::from(self.input.loop_blend()));
        let _ = self.input.let_go();
        let _ = self.wheel_drag.release();
        self.fingers.new_deck();
    }

    pub fn is_editing_text(&self) -> bool {
        self.editing_text
    }

    pub fn set_editing_text(&mut self, editing: bool) {
        if editing && !self.editing_text {
            // Release any held keyboard keys cleanly when the owner clicks into a number field.
            for press in self.input.let_go_keys() {
                self.remote.press(press, clock::now_nanos());
            }
        }
        self.editing_text = editing;
    }

    pub fn set_scale_factor(&mut self, scale: f32) {
        if scale.is_finite() && scale > 0.0 {
            self.scale_factor = scale;
        }
    }

    pub fn scale_factor(&self) -> f32 {
        self.scale_factor
    }

    pub fn set_button_rects(&mut self, rects: ButtonRects) {
        self.button_rects = rects;
    }

    pub fn button_rects(&self) -> ButtonRects {
        self.button_rects
    }

    /// Handles a physical winit key event immediately. Returns true if the event was consumed.
    pub fn handle_physical_key(
        &mut self,
        physical: PhysicalKey,
        mapped: Option<Key>,
        is_down: bool,
        is_repeat: bool,
        allow_press: bool,
        when: Nanos,
    ) -> bool {
        let report = self.remote.report(when);
        let (consumed, press) =
            self.input.handle_key_with_report(physical, mapped, is_down, is_repeat, allow_press, &report);
        self.remote.set_loop_blend(f64::from(self.input.loop_blend()));
        if let Some(press) = press {
            self.remote.press(press, when);
        }
        consumed
    }

    /// Handles a logical key event directly (used by `--smoke` through the same key pipeline).
    pub fn handle_key_event(&mut self, key: Key, is_down: bool, when: Nanos) {
        let report = self.remote.report(when);
        let press = self.input.handle_logical_key_with_report(key, is_down, &report);
        self.remote.set_loop_blend(f64::from(self.input.loop_blend()));
        if let Some(press) = press {
            self.remote.press(press, when);
        }
    }

    /// Sends a report of the hand. A release after a push also says how fast the hand was, for the disc.
    fn send_hand(&mut self, sample: HandSample, when: Nanos) {
        match sample.push {
            Some(push) => {
                let weight = self.input.disc_weight();
                self.remote.push(sample.touch, sample.gone, push.speed, push.last_report, weight, when);
            }
            None => self.remote.hand(sample.touch, sample.gone, sample.on, when),
        }
        self.hand_reports_sent = self.hand_reports_sent.saturating_add(1);
    }

    /// Handles a left-mouse event at the current cursor position immediately inside winit.
    pub fn handle_left_mouse_at_cursor(&mut self, is_down: bool, when: Nanos) {
        let pos = self.cursor_pos;
        self.handle_left_mouse_at(is_down, pos, when);
    }

    /// Handles a left-mouse event at a given logical `f64` position (also used by `--smoke` without a real mouse).
    pub fn handle_left_mouse_at(&mut self, is_down: bool, pos: Option<(f64, f64)>, when: Nanos) {
        let target = pos.and_then(|(x, y)| self.button_rects.hit_test(x as f32, y as f32));
        if is_down {
            if target.is_none()
                && let Some((x, y)) = pos
                && let Some(wave) = self.button_rects.detail_waveform
                && wave.contains_f64(x, y)
            {
                // One hand at a time: the fingers let go before the drag begins.
                let stopped = self.fingers.stop(when);
                self.send_fingers(stopped);
                let event = WheelPointerEvent::Down { x, width: wave.width_f64(), mode: self.input.wheel_mode(), when };
                if let Some((sample, at_when)) = self.wheel_drag.handle_event(event) {
                    self.send_hand(sample, at_when);
                }
                return;
            }
        } else if let Some((sample, at_when)) =
            self.wheel_drag.handle_event(WheelPointerEvent::Up { x: pos.map(|p| p.0), when })
        {
            self.send_hand(sample, at_when);
        }

        let report = self.remote.report(when);
        if let Some(press) = self.input.handle_left_mouse_with_report(is_down, target, &report) {
            self.remote.press(press, when);
        }
    }

    /// Handles fractional-point pointer motion; sends a hand report only for real drag/move events.
    pub fn handle_cursor_moved(&mut self, pos: (f64, f64), kind: PointerMoveKind, when: Nanos) {
        self.cursor_pos = Some(pos);
        if kind == PointerMoveKind::DragOrMove
            && let Some(log) = self.mouse_probe_log.as_mut()
        {
            log.push((pos.0, when));
        }
        if let Some((sample, at_when)) = self.wheel_drag.handle_event(WheelPointerEvent::Moved { x: pos.0, kind, when })
        {
            self.send_hand(sample, at_when);
        }
    }

    /// Pointer left the window: an active drag keeps going until button up, focus loss, or close.
    pub fn handle_cursor_left(&mut self) {
        let _ = self.wheel_drag.handle_event(WheelPointerEvent::LeftWindow);
        if !self.wheel_drag.is_active() {
            self.cursor_pos = None;
        }
    }

    /// Releases held keys, mouse buttons, and any active hand when the window loses focus. A turning disc stops too.
    pub fn handle_focus_lost(&mut self, when: Nanos) {
        self.let_go(WheelPointerEvent::FocusLost { when }, when);
    }

    /// Releases the same when the window closes (rules 60, 70a and 83).
    pub fn handle_window_close(&mut self, when: Nanos) {
        self.let_go(WheelPointerEvent::WindowClosed { when }, when);
        let _ = self.remote.report(when);
    }

    pub fn set_wheel(&mut self, wheel: Wheel) {
        self.remote.set_wheel(wheel);
    }

    pub fn send_press(&mut self, press: Press, when: Nanos) {
        self.remote.press(press, when);
    }

    pub fn report(&mut self, now: Nanos) -> Report {
        self.remote.report(now)
    }

    pub fn take_late_events(&mut self, out: &mut Vec<LateEvent>) {
        self.remote.take_late_events(out);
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

#[derive(Debug, Clone, Copy, PartialEq)]
enum SmokeStage {
    WaitWaveform,
    WaitMousePlayStart(Instant),
    Playing {
        start: SpeedPoint,
        since: Instant,
    },
    WaitShot1,
    WaitPaused(Instant),
    WaitQuantize(Instant),
    WaitQuantizedCue {
        expected_cue: u64,
        since: Instant,
    },
    MouseCueFocusPreview {
        cue: u64,
        since: Instant,
    },
    MouseCueFocusCheck {
        cue: u64,
        since: Instant,
    },
    CueHoldWithMouseTap {
        cue: u64,
        since: Instant,
        saw_previewing: bool,
        tapped_mouse: bool,
        still_previewing_after_tap: bool,
    },
    WaitCueRelease {
        cue: u64,
        since: Instant,
    },
    WaitShot2,
    LoopWaitPlay(Instant),
    LoopWaitMark {
        expected_start: u64,
        beat_frames: f64,
        since: Instant,
    },
    LoopWaitOutTime {
        start: u64,
        beat_frames: f64,
        since: Instant,
    },
    LoopWaitActive {
        start: u64,
        beat_frames: f64,
        since: Instant,
    },
    LoopWaitShot(Loop),
    LoopRunLaps {
        on: Loop,
        since: Instant,
        entered: bool,
        stayed_inside: bool,
        wraps: u32,
        last_pos: f64,
    },
    LoopWaitExit {
        end: f64,
        since: Instant,
    },
    TempoWaitActive(Instant),
    TempoRun5s {
        start: SpeedPoint,
        since: Instant,
    },
    HandDrag {
        step: usize,
        start_x: f64,
        y: f64,
        base_pos: f64,
        saw_hand_on: bool,
        saw_moved_back: bool,
        sent_before: u64,
        last_step_at: Instant,
    },
    HandWaitRelease {
        saw_hand_on: bool,
        saw_moved_back: bool,
        sent_count: u64,
        since: Instant,
    },
    /// Loop sizes, beat jump, nudge and slip, in `step5.rs`.
    Step5,
    DiscPush {
        step: usize,
        start_x: f64,
        y: f64,
        last_step_at: Instant,
    },
    DiscTurns {
        released_at: f64,
        went_back: f64,
        turned_on: bool,
        since: Instant,
    },
    Done,
}

struct SmokeRunner {
    folder: PathBuf,
    started_at: Instant,
    stage: SmokeStage,
    shot_done: Option<(String, mpsc::Receiver<Result<Nanos, String>>)>,
    checks: Vec<(String, bool, String)>,
    failed: Option<String>,
    step5: Step5,
}

impl SmokeRunner {
    fn new(folder: PathBuf) -> Self {
        Self {
            folder,
            started_at: Instant::now(),
            stage: SmokeStage::WaitWaveform,
            shot_done: None,
            checks: Vec::new(),
            failed: None,
            step5: Step5::new(),
        }
    }

    fn record(&mut self, name: &str, ok: bool, detail: impl Into<String>) {
        self.checks.push((name.to_string(), ok, detail.into()));
    }

    fn all_passed(&self) -> bool {
        let required = 14 + usize::from(SMOKE_CHECK_TEMPO) * 2 + STEP_5_CHECKS;
        self.failed.is_none() && self.checks.len() >= required && self.checks.iter().all(|(_, ok, _)| *ok)
    }

    fn format_report(&self, diag_line: &str, probe: &ClockProbe, timeline_text: &str) -> String {
        let mut lines = Vec::new();
        lines.push(diag_line.to_string());
        for (name, ok, detail) in &self.checks {
            let status = if *ok { "ok" } else { "FAILED" };
            if detail.is_empty() {
                lines.push(format!("{name}: {status}"));
            } else {
                lines.push(format!("{name}: {status} ({detail})"));
            }
        }
        lines.extend(self.step5.not_checked().iter().map(|line| format!("not checked yet: {line}")));
        lines.push(format_clock_probe_lines(probe));
        lines.push(timeline_text.to_string());
        lines.join("\n") + "\n"
    }
}

/// The eframe application for the Mac test window.
pub struct TestWindowApp {
    controller: Rc<RefCell<DeckController>>,
    audio: Option<AudioOutput>,
    pending_player: Option<Player<Engine>>,
    initial_rate: u32,
    frames_drawn: u64,
    first_block_marked: bool,
    timeline: Timeline,
    clock_probe: ClockProbe,
    mac_kind: String,
    track: Option<LoadedTrack>,
    expected_track_id: u64,
    /// The deck was asked to switch slip on again after an error of the sound card. A new track ends that.
    asked_for_slip: bool,
    offsets: CounterOffsets,
    last_raw_report: Report,
    pending_open: Option<PendingOpen>,
    bpm_text: String,
    first_text: String,
    /// The beats that are drawn. The deck itself doesn't know which of them start a bar.
    grid: Option<BeatsFile>,
    /// The beats file of this track can't be read. It stays as it is until the owner presses a button.
    broken_file: bool,
    beat_search: Option<Search>,
    beats_message: Option<String>,
    beats_error: Option<String>,
    error_message: Option<String>,
    notice_message: Option<String>,
    copied_until: Option<Instant>,
    smoke: Option<SmokeRunner>,
    mouse_probe_stage: Option<(u8, Instant)>,
    smoke_exit_error: Rc<RefCell<Option<String>>>,
}

impl TestWindowApp {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        controller: Rc<RefCell<DeckController>>,
        audio: Option<AudioOutput>,
        pending_player: Option<Player<Engine>>,
        initial_rate: u32,
        clock_probe: ClockProbe,
        initial_note: Option<String>,
        mut timeline: Timeline,
        args: StartupArgs,
        smoke_exit_error: Rc<RefCell<Option<String>>>,
    ) -> Self {
        configure_dark_style(&cc.egui_ctx);
        let (coal_before, coal_after) = clock::disable_mouse_coalescing();
        timeline.mark(clock::now_nanos(), format!("mouse coalescing: before={coal_before} after={coal_after}"));
        controller.borrow_mut().set_wheel(Wheel::TRACKPAD);

        let mut app = Self {
            controller,
            audio,
            pending_player,
            initial_rate,
            frames_drawn: 0,
            first_block_marked: false,
            timeline,
            clock_probe,
            mac_kind: clock::mac_kind(),
            track: None,
            expected_track_id: 0,
            asked_for_slip: false,
            offsets: CounterOffsets::default(),
            last_raw_report: Report::default(),
            pending_open: None,
            bpm_text: String::new(),
            first_text: String::new(),
            grid: None,
            broken_file: false,
            beat_search: None,
            beats_message: None,
            beats_error: None,
            error_message: None,
            notice_message: initial_note,
            copied_until: None,
            smoke: None,
            mouse_probe_stage: args.probe_mouse.then(|| (0, Instant::now())),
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

    fn audio_rate(&self) -> u32 {
        self.audio.as_ref().map_or(self.initial_rate, |a| a.info().rate).max(1)
    }

    fn audio_is_running(&self) -> bool {
        self.audio.as_ref().is_some_and(AudioOutput::is_running)
    }

    fn load_smoke_track(&mut self) {
        let rate = self.audio_rate();
        let (track, bf) = smoke_track(rate);
        let beats = steady_beats_for_track(bf, &track);
        self.bpm_text = format!("{}", bf.bpm);
        self.first_text = format!("{}", bf.first);
        self.grid = Some(bf);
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
                let (saved, problem) = match beats_file::read(&path) {
                    Ok(saved) => (saved, None),
                    Err(problem) => (None, Some(problem)),
                };
                let beats = saved.map_or_else(Arc::default, |saved| steady_beats_for_track(saved, &track));
                [self.bpm_text, self.first_text] = saved.map(|saved| fields(&saved)).unwrap_or_default();
                self.grid = saved;
                self.broken_file = problem.is_some();
                self.beats_error = problem;
                self.install_track(name, Some(path), track, Some(decoding), beats);
                let (search, text) = after_load(saved, model_file().exists());
                if search {
                    self.find_beats(saved);
                }
                self.beats_message = Some(text).filter(|text| !text.is_empty());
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
        self.asked_for_slip = false;
        self.beat_search = None;
        let now = clock::now_nanos();
        self.controller.borrow_mut().send_press(Press::Load(loaded), now);
        self.timeline.mark(now, format!("track loaded: {name}"));
        self.track =
            Some(LoadedTrack { name, path, track, decoding, outcome_reported: false, beats, shape: Shape::new() });
    }

    /// Rebuilds both `Remote` and `Player` together if the old audio stream lost `Player`, keeping diagnostic counts
    /// and the settings of the deck intact.
    fn rebind_audio(&mut self, reason: String) {
        self.offsets.carry_over(&self.last_raw_report);
        // While no sound card opens, this comes again and again, and the deck in between has reported nothing.
        let slip_was_on = slip_was_on(&self.last_raw_report.status, self.expected_track_id, self.asked_for_slip);
        self.asked_for_slip = slip_was_on;
        self.last_raw_report = Report::default();
        let overloads = self.audio.as_ref().map_or_else(|| Arc::new(OverloadLog::new()), AudioOutput::overloads_log);
        let (quantize_was_on, key_lock_was_on, tempo_was) = {
            let ctrl = self.controller.borrow();
            (ctrl.quantize(), ctrl.key_lock(), ctrl.tempo())
        };

        let rate = crate::mac::audio::initial_sample_rate();
        let deck = Engine::with_key_lock_state(rate, deck_app::KEY_LOCK_STRETCH, key_lock_was_on);
        let (remote, player) = deck_live::connect(deck, rate);
        self.controller.borrow_mut().replace_remote(remote);
        self.expected_track_id = u64::from(self.track.is_some());

        let (new_audio, note) = AudioOutput::start_with_overloads(player, overloads);
        self.audio = Some(new_audio);

        let now = clock::now_nanos();
        let track = self
            .track
            .as_ref()
            .map(|loaded| Loaded { track: loaded.track.another(), beats: Arc::clone(&loaded.beats) });
        for press in presses_for_new_deck(quantize_was_on, tempo_was, slip_was_on, track) {
            self.controller.borrow_mut().send_press(press, now);
        }

        self.notice_message = Some(
            note.unwrap_or_else(|| format!("Audio restarted after error ({reason}). Track reloaded at 00:00.000.")),
        );
    }

    /// Looks for the beats in the background. The answer fills the text fields, unless they change meanwhile. The
    /// beats from the file, if there are any, stay until the last answer.
    fn find_beats(&mut self, saved: Option<BeatsFile>) {
        let Some(loaded) = &self.track else {
            self.beats_error = Some("Load a track first.".into());
            return;
        };
        let search = Search::start(loaded.track.another(), model_file(), &self.bpm_text, &self.first_text);
        self.beat_search = Some(search.instead_of(saved));
        self.beats_message = Some("Finding the beats...".into());
    }

    fn poll_beat_search(&mut self) {
        let Some(answer) = self.beat_search.as_mut().and_then(|s| s.poll(&self.bpm_text, &self.first_text)) else {
            return;
        };
        if !matches!(answer, Answer::Early(..)) {
            self.beat_search = None;
        }
        // An older "type the BPM" has no use left.
        if !self.broken_file {
            self.beats_error = None;
        }
        let text = match answer {
            Answer::Keep(text) => text,
            Answer::Early(found, text) => {
                self.use_beats(found);
                text
            }
            Answer::Use(found, text) => {
                self.use_beats(found);
                if self.broken_file {
                    format!("{text} To replace the file with these beats, press \"Save beats\".")
                } else {
                    self.save_file(&beats_file::write(&found));
                    text
                }
            }
        };
        self.beats_message = Some(text);
    }

    fn knows_bar(&self) -> bool {
        self.grid.is_some_and(|grid| grid.bar)
    }

    /// The row of buttons that finds the beats and corrects them. `None` when nothing was pressed, or it can't be done.
    fn beat_buttons(&mut self, ui: &mut egui::Ui) -> Option<BeatsFile> {
        let mut change: Option<fn(BeatsFile) -> Option<BeatsFile>> = None;
        ui.horizontal(|ui| {
            if ui.button("Find beats").clicked() {
                self.beats_error = None;
                self.broken_file = false;
                self.find_beats(None);
            }
            ui.label("Grid");
            if ui.button("5 ms left").clicked() {
                change = Some(|beats| Some(moved(beats, -GRID_STEP)));
            }
            if ui.button("5 ms right").clicked() {
                change = Some(|beats| Some(moved(beats, GRID_STEP)));
            }
            ui.label("BPM");
            if ui.button("Half").clicked() {
                change = Some(|beats| times_tempo(beats, 0.5));
            }
            if ui.button("Double").clicked() {
                change = Some(|beats| times_tempo(beats, 2.0));
            }
            ui.label("1st beat");
            if ui.button("1 beat right").clicked() {
                change = Some(|beats| Some(next_bar_start(beats)));
            }
        });
        // Without good numbers in the text fields, the usual message says what to type.
        match parse_beats_inputs(&self.bpm_text, &self.first_text) {
            Ok(typed) => change?(BeatsFile { bpm: typed.bpm, first: typed.first, ..self.grid.unwrap_or(typed) }),
            Err(err) => {
                change?;
                self.beats_error = Some(err);
                None
            }
        }
    }

    /// Uses and saves the beats that the owner chose. They count more than what a search may still find.
    fn save_beats(&mut self, beats: BeatsFile) {
        if self.track.is_none() {
            self.beats_error = Some("Load a track first.".into());
            return;
        }
        self.beat_search = None;
        self.beats_error = None;
        self.broken_file = false;
        self.use_beats(beats);
        self.save_file(&beats_file::write(&beats));
        let saved = if self.beats_error.is_none() { "Beats saved." } else { "The deck uses these beats for now." };
        self.beats_message = Some(format!("{saved} {}", doubts(&beats)).trim_end().into());
    }

    /// Writes the file next to the track, if the track comes from the disk. Without it, the beats still count for now.
    fn save_file(&mut self, text: &str) {
        if let Some(path) = self.track.as_ref().and_then(|loaded| loaded.path.as_ref())
            && let Err(problem) = beats_file::save(path, text)
        {
            self.beats_error = Some(problem);
        }
    }

    /// Shows the beats, and gives them to the deck at once, also while it plays (rule 23a).
    fn use_beats(&mut self, beats: BeatsFile) {
        let Some(loaded) = self.track.as_mut() else {
            return;
        };
        [self.bpm_text, self.first_text] = fields(&beats);
        self.grid = Some(beats);
        // Kept here too, for the drawing, and for a new deck after an error of the sound card.
        loaded.beats = steady_beats_for_track(beats, &loaded.track);
        let press = Press::Beats(Arc::clone(&loaded.beats));
        self.controller.borrow_mut().send_press(press, clock::now_nanos());
    }

    fn diag_info(&self, report: &Report) -> DiagInfo {
        let (card_name, card_rate, card_block, mac_overloads) = match &self.audio {
            Some(audio) => {
                let card = audio.info();
                (card.name.clone(), card.rate, card.block_size(), audio.mac_overloads())
            }
            None => ("starting...".into(), self.initial_rate, TARGET_BLOCK_FRAMES, 0),
        };
        let mut info =
            DiagInfo::from_report(report, card_name, card_rate, card_block, self.mac_kind.clone(), APP_VERSION.into());
        info.mac_overloads = mac_overloads;
        info.old_key_events = clock::old_key_events();
        info.drag_step = self.controller.borrow().drag_step();
        info.clock_probe = Some(self.clock_probe.clone());
        info
    }

    fn step_smoke(&mut self, ctx: &egui::Context, now: Nanos, report: &Report) {
        let diag_line = format_diagnostics(&self.diag_info(report));
        let track_info = self.track.as_ref().map(|t| {
            let ready = !t.shape.columns().is_empty() && t.shape.columns().len() >= 100;
            (ready, t.track.rate(), t.track.len(), Arc::clone(&t.beats))
        });
        let probe = self.clock_probe.clone();
        let audio_running = self.audio_is_running();
        let rects = self.controller.borrow().button_rects();
        let overloads = self.audio.as_ref().map_or_else(Vec::new, AudioOutput::overload_timestamps);
        let overload_count = self.audio.as_ref().map_or(0, AudioOutput::mac_overloads);
        let card_rate = self.audio.as_ref().map_or(self.initial_rate, |audio| audio.info().rate);

        let Some(smoke) = self.smoke.as_mut() else {
            return;
        };

        if smoke.started_at.elapsed() >= SMOKE_TIMEOUT {
            smoke.record("check timeout", false, format!("timed out in stage {:?}", smoke.stage));
            let timeline_text = self.timeline.format(&overloads);
            let text = smoke.format_report(&diag_line, &probe, &timeline_text);
            print!("{text}");
            let _ = std::fs::write(smoke.folder.join("numbers.txt"), text);
            *self.smoke_exit_error.borrow_mut() = Some("smoke test timed out before finishing".into());
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }

        // Check in-flight screenshot completion.
        if let Some((shot_name, rx)) = &smoke.shot_done {
            match rx.try_recv() {
                Ok(Ok(saved_at)) => {
                    let label = format!("picture saved: {shot_name}");
                    smoke.shot_done = None;
                    self.timeline.mark(saved_at, label);
                }
                Ok(Err(err)) => {
                    smoke.shot_done = None;
                    smoke.failed = Some(err.clone());
                    let timeline_text = self.timeline.format(&overloads);
                    let text = smoke.format_report(&diag_line, &probe, &timeline_text);
                    print!("{text}");
                    let _ = std::fs::write(smoke.folder.join("numbers.txt"), text);
                    *self.smoke_exit_error.borrow_mut() = Some(err);
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    return;
                }
                Err(mpsc::TryRecvError::Empty) => return,
                Err(mpsc::TryRecvError::Disconnected) => {
                    smoke.shot_done = None;
                    let err = "screenshot callback did not run".to_string();
                    smoke.failed = Some(err.clone());
                    let timeline_text = self.timeline.format(&overloads);
                    let text = smoke.format_report(&diag_line, &probe, &timeline_text);
                    print!("{text}");
                    let _ = std::fs::write(smoke.folder.join("numbers.txt"), text);
                    *self.smoke_exit_error.borrow_mut() = Some(err);
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    return;
                }
            }
        }

        let Some((waveform_ready, rate, track_len, beats)) = track_info else {
            return;
        };
        let rate_f = f64::from(rate.max(1));
        let speed_point = SpeedPoint {
            now,
            frame: report.status.frame,
            overloads: overload_count,
            place: report.heard.position / rate_f,
        };

        match smoke.stage {
            SmokeStage::WaitWaveform => {
                if audio_running
                    && waveform_ready
                    && let Some(play_rect) = rects.play
                    && smoke.started_at.elapsed() >= Duration::from_millis(250)
                {
                    // Start playback with mouse Play DOWN alone (before releasing mouse button).
                    let mut ctrl = self.controller.borrow_mut();
                    let (cx, cy) = play_rect.center();
                    ctrl.handle_left_mouse_at(true, Some((f64::from(cx), f64::from(cy))), clock::now_nanos());
                    smoke.stage = SmokeStage::WaitMousePlayStart(Instant::now());
                }
            }
            SmokeStage::WaitMousePlayStart(since) => {
                if report.heard.state == State::Playing && report.heard.position > 0.0 {
                    // Release mouse Play now that mouse-down already started playback.
                    self.controller.borrow_mut().handle_left_mouse_at(
                        false,
                        rects.play.map(|r| {
                            let (cx, cy) = r.center();
                            (f64::from(cx), f64::from(cy))
                        }),
                        clock::now_nanos(),
                    );
                    smoke.record("check mouse play on down", true, "started before mouse release");
                    smoke.record("check playing state", true, "Playing");
                    smoke.stage = SmokeStage::Playing { start: speed_point, since: Instant::now() };
                } else if since.elapsed() >= Duration::from_secs(2) {
                    self.controller.borrow_mut().handle_left_mouse_at(
                        false,
                        rects.play.map(|r| {
                            let (cx, cy) = r.center();
                            (f64::from(cx), f64::from(cy))
                        }),
                        clock::now_nanos(),
                    );
                    smoke.record("check mouse play on down", false, format!("state stayed {:?}", report.heard.state));
                    smoke.record("check playing state", false, format!("state stayed {:?}", report.heard.state));
                    smoke.stage = SmokeStage::Playing { start: speed_point, since: Instant::now() };
                }
            }
            SmokeStage::Playing { start, since } => {
                let pos_secs = report.heard.position / rate_f;
                // Wait ~1.0 s and pause cleanly between two 0.5 s beats (e.g. 0.08..0.20 s after a beat).
                let in_beat_frac = pos_secs % 0.5;
                let clearly_off_beat = (0.08..=0.20).contains(&in_beat_frac);
                if (since.elapsed() >= Duration::from_millis(850) && clearly_off_beat)
                    || since.elapsed() >= Duration::from_millis(1500)
                {
                    let (right, numbers) = start.speed_until(&speed_point, card_rate, 1.0);
                    smoke.record("check play speed", right && report.heard.state == State::Playing, numbers);
                    let path = smoke.folder.join("playing.png");
                    self.timeline.mark(clock::now_nanos(), "picture requested: playing.png");
                    smoke.shot_done = Some(("playing.png".into(), request_png_screenshot(ctx, path)));
                    smoke.stage = SmokeStage::WaitShot1;
                }
            }
            SmokeStage::WaitShot1 => {
                // Pause using Space through the key path.
                let mut ctrl = self.controller.borrow_mut();
                let t = clock::now_nanos();
                ctrl.handle_key_event(Key::Space, true, t);
                ctrl.handle_key_event(Key::Space, false, t + 10_000);
                smoke.stage = SmokeStage::WaitPaused(Instant::now());
            }
            SmokeStage::WaitPaused(since) => {
                if (report.heard.state == State::Paused && report.status.state == State::Paused)
                    || since.elapsed() >= Duration::from_millis(800)
                {
                    // Turn Quantize ON via Q through the key path.
                    let mut ctrl = self.controller.borrow_mut();
                    let t = clock::now_nanos();
                    ctrl.handle_key_event(Key::Q, true, t);
                    ctrl.handle_key_event(Key::Q, false, t + 10_000);
                    smoke.stage = SmokeStage::WaitQuantize(Instant::now());
                }
            }
            SmokeStage::WaitQuantize(since) => {
                if report.status.quantize || since.elapsed() >= Duration::from_millis(500) {
                    let paused_pos = report.status.position;
                    let expected_cue = beats
                        .nearest(paused_pos, track_len)
                        .map(|b| b.round() as u64)
                        .unwrap_or(paused_pos.round() as u64);
                    // Tap Cue while paused between beats with Quantize on: Cue must snap to nearest beat (rule 18).
                    let mut ctrl = self.controller.borrow_mut();
                    let t = clock::now_nanos();
                    ctrl.handle_key_event(Key::C, true, t);
                    ctrl.handle_key_event(Key::C, false, t + 10_000);
                    smoke.stage = SmokeStage::WaitQuantizedCue { expected_cue, since: Instant::now() };
                }
            }
            SmokeStage::WaitQuantizedCue { expected_cue, since } => {
                let snapped = report.status.cue == expected_cue
                    && report.status.quantize
                    && (report.heard.position - expected_cue as f64).abs() < 0.5;
                if snapped || since.elapsed() >= Duration::from_millis(500) {
                    let cue_ok = report.status.quantize && report.status.cue == expected_cue;
                    smoke.record(
                        "check quantize cue",
                        cue_ok,
                        format!(
                            "cue {} vs expected beat {}, quantize={}",
                            report.status.cue, expected_cue, report.status.quantize
                        ),
                    );
                    // Hold Cue with the mouse at the cue point, then lose the focus: the deck must stop and stay paused.
                    let mut ctrl = self.controller.borrow_mut();
                    ctrl.handle_left_mouse_at(
                        true,
                        rects.cue.map(|r| {
                            let (cx, cy) = r.center();
                            (f64::from(cx), f64::from(cy))
                        }),
                        clock::now_nanos(),
                    );
                    smoke.stage = SmokeStage::MouseCueFocusPreview { cue: report.status.cue, since: Instant::now() };
                }
            }
            SmokeStage::MouseCueFocusPreview { cue, since } => {
                if report.heard.state == State::Previewing || since.elapsed() >= Duration::from_millis(400) {
                    let mut ctrl = self.controller.borrow_mut();
                    ctrl.handle_focus_lost(clock::now_nanos());
                    smoke.stage = SmokeStage::MouseCueFocusCheck { cue, since: Instant::now() };
                }
            }
            SmokeStage::MouseCueFocusCheck { cue, since } => {
                if since.elapsed() >= Duration::from_millis(200) {
                    let stayed_paused = report.heard.state == State::Paused && report.status.state == State::Paused;
                    smoke.record(
                        "check mouse cue focus lost",
                        stayed_paused,
                        format!("state={:?} after focus_lost while held", report.heard.state),
                    );
                    // Release the mouse button, then hold the C key for the next check: a mouse tap while C is held.
                    let mut ctrl = self.controller.borrow_mut();
                    let t = clock::now_nanos();
                    ctrl.handle_left_mouse_at(
                        false,
                        rects.cue.map(|r| {
                            let (cx, cy) = r.center();
                            (f64::from(cx), f64::from(cy))
                        }),
                        t,
                    );
                    ctrl.handle_physical_key(
                        PhysicalKey::Code(KeyCode::KeyC),
                        Some(Key::C),
                        true,
                        false,
                        true,
                        t + 10_000,
                    );
                    smoke.stage = SmokeStage::CueHoldWithMouseTap {
                        cue,
                        since: Instant::now(),
                        saw_previewing: false,
                        tapped_mouse: false,
                        still_previewing_after_tap: false,
                    };
                }
            }
            SmokeStage::CueHoldWithMouseTap {
                cue,
                since,
                mut saw_previewing,
                mut tapped_mouse,
                mut still_previewing_after_tap,
            } => {
                if report.heard.state == State::Previewing {
                    saw_previewing = true;
                }
                if !tapped_mouse && saw_previewing && since.elapsed() >= Duration::from_millis(120) {
                    // Tap mouse Cue while C key stays held.
                    let mut ctrl = self.controller.borrow_mut();
                    let t = clock::now_nanos();
                    let cue_pos = rects.cue.map(|r| {
                        let (cx, cy) = r.center();
                        (f64::from(cx), f64::from(cy))
                    });
                    ctrl.handle_left_mouse_at(true, cue_pos, t);
                    ctrl.handle_left_mouse_at(false, cue_pos, t + 20_000);
                    tapped_mouse = true;
                }
                if tapped_mouse && since.elapsed() >= Duration::from_millis(320) {
                    still_previewing_after_tap =
                        report.heard.state == State::Previewing && report.heard.position > cue as f64 + 100.0;
                    smoke.record(
                        "check cue previewing",
                        saw_previewing && still_previewing_after_tap,
                        format!("saw_previewing={saw_previewing}, pos={:.0}, cue={cue}", report.heard.position),
                    );
                    smoke.record(
                        "check mouse tap keeps cue key",
                        still_previewing_after_tap,
                        format!("state={:?} after mouse Cue tap while C held", report.heard.state),
                    );
                    let mut ctrl = self.controller.borrow_mut();
                    ctrl.handle_physical_key(
                        PhysicalKey::Code(KeyCode::KeyC),
                        Some(Key::C),
                        false,
                        false,
                        true,
                        clock::now_nanos(),
                    );
                    smoke.stage = SmokeStage::WaitCueRelease { cue, since: Instant::now() };
                } else if since.elapsed() >= Duration::from_millis(700) {
                    smoke.record(
                        "check cue previewing",
                        false,
                        format!("state={:?}, pos={:.0}, cue={cue}", report.heard.state, report.heard.position),
                    );
                    smoke.record("check mouse tap keeps cue key", false, "did not reach previewing before tap");
                    let mut ctrl = self.controller.borrow_mut();
                    ctrl.handle_physical_key(
                        PhysicalKey::Code(KeyCode::KeyC),
                        Some(Key::C),
                        false,
                        false,
                        true,
                        clock::now_nanos(),
                    );
                    smoke.stage = SmokeStage::WaitCueRelease { cue, since: Instant::now() };
                } else {
                    smoke.stage = SmokeStage::CueHoldWithMouseTap {
                        cue,
                        since,
                        saw_previewing,
                        tapped_mouse,
                        still_previewing_after_tap,
                    };
                }
            }
            SmokeStage::WaitCueRelease { cue, since } => {
                let back_on_cue = report.heard.state == State::Paused
                    && report.status.state == State::Paused
                    && (report.heard.position - cue as f64).abs() < 0.5
                    && report.status.cue == cue;
                if back_on_cue || since.elapsed() >= Duration::from_millis(600) {
                    smoke.record(
                        "check cue release",
                        back_on_cue,
                        format!(
                            "state={:?}, pos={:.1}, cue={}",
                            report.heard.state, report.heard.position, report.status.cue
                        ),
                    );
                    let path = smoke.folder.join("after-cue.png");
                    self.timeline.mark(clock::now_nanos(), "picture requested: after-cue.png");
                    smoke.shot_done = Some(("after-cue.png".into(), request_png_screenshot(ctx, path)));
                    smoke.stage = SmokeStage::WaitShot2;
                }
            }
            SmokeStage::WaitShot2 => {
                // Start playing again with Quantize still ON so we can test a 1-beat quantized loop.
                let mut ctrl = self.controller.borrow_mut();
                let t = clock::now_nanos();
                ctrl.handle_key_event(Key::Space, true, t);
                ctrl.handle_key_event(Key::Space, false, t + 10_000);
                smoke.stage = SmokeStage::LoopWaitPlay(Instant::now());
            }
            SmokeStage::LoopWaitPlay(since) => {
                let near = beats.nearest(report.heard.position, track_len);
                let clearly_near_beat = near.is_some_and(|b| (report.heard.position - b).abs() < 0.12 * rate_f);
                if (report.heard.state == State::Playing && clearly_near_beat)
                    || since.elapsed() >= Duration::from_secs(1)
                {
                    let expected_start = near.map(|b| b.round() as u64).unwrap_or(report.heard.position.round() as u64);
                    let beat_frames = 0.5 * rate_f;
                    let mut ctrl = self.controller.borrow_mut();
                    let t = clock::now_nanos();
                    ctrl.handle_key_event(Key::I, true, t);
                    ctrl.handle_key_event(Key::I, false, t + 10_000);
                    smoke.stage = SmokeStage::LoopWaitMark { expected_start, beat_frames, since: Instant::now() };
                }
            }
            SmokeStage::LoopWaitMark { expected_start, beat_frames, since } => {
                let marked = report.status.mark == Some(expected_start);
                if marked || since.elapsed() >= Duration::from_millis(600) {
                    smoke.record(
                        "check loop in",
                        marked,
                        format!("mark={:?}, expected Some({expected_start})", report.status.mark),
                    );
                    smoke.stage =
                        SmokeStage::LoopWaitOutTime { start: expected_start, beat_frames, since: Instant::now() };
                }
            }
            SmokeStage::LoopWaitOutTime { start, beat_frames, since } => {
                // Wait just past one beat after `start`, then press O twice within 1 ms (within the press wait).
                if report.heard.position >= start as f64 + beat_frames + 0.06 * rate_f
                    || since.elapsed() >= Duration::from_millis(1500)
                {
                    let mut ctrl = self.controller.borrow_mut();
                    let t = clock::now_nanos();
                    ctrl.handle_key_event(Key::O, true, t);
                    ctrl.handle_key_event(Key::O, false, t + 10_000);
                    ctrl.handle_key_event(Key::O, true, t + 1_000_000);
                    ctrl.handle_key_event(Key::O, false, t + 1_010_000);
                    smoke.stage = SmokeStage::LoopWaitActive { start, beat_frames, since: Instant::now() };
                }
            }
            SmokeStage::LoopWaitActive { start, beat_frames, since } => {
                if let Some(on) = report.status.looping {
                    let ok = on.start == start && (on.length - beat_frames).abs() <= 1.0;
                    smoke.record(
                        "check loop one beat",
                        ok,
                        format!("start={} (exp {start}), len={:.1} (exp {beat_frames:.1})", on.start, on.length),
                    );
                    let path = smoke.folder.join("looping.png");
                    self.timeline.mark(clock::now_nanos(), "picture requested: looping.png");
                    smoke.shot_done = Some(("looping.png".into(), request_png_screenshot(ctx, path)));
                    smoke.stage = SmokeStage::LoopWaitShot(on);
                } else if since.elapsed() >= Duration::from_millis(600) {
                    smoke.record("check loop one beat", false, "loop did not turn on");
                    smoke.record("check loop five laps", false, "no loop active");
                    smoke.record("check loop exit", false, "no loop active");
                    let timeline_text = self.timeline.format(&overloads);
                    let text = smoke.format_report(&diag_line, &probe, &timeline_text);
                    print!("{text}");
                    let _ = std::fs::write(smoke.folder.join("numbers.txt"), text);
                    *self.smoke_exit_error.borrow_mut() = Some("smoke checks failed: check loop one beat".into());
                    smoke.stage = SmokeStage::Done;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
            SmokeStage::LoopWaitShot(on) => {
                // Start timing the 5 laps only after `looping.png` finished saving.
                smoke.stage = SmokeStage::LoopRunLaps {
                    on,
                    since: Instant::now(),
                    entered: false,
                    stayed_inside: true,
                    wraps: 0,
                    last_pos: report.heard.position,
                };
            }
            SmokeStage::LoopRunLaps { on, since, mut entered, mut stayed_inside, mut wraps, last_pos } => {
                let lo = on.start as f64 - 1.0;
                let hi = on.end() + 1.0;
                let pos = report.heard.position;
                if pos >= lo && pos <= hi {
                    entered = true;
                }
                if entered {
                    if pos < lo || pos > hi {
                        stayed_inside = false;
                    }
                    if pos < last_pos - 0.1 * rate_f {
                        wraps = wraps.saturating_add(1);
                    }
                }
                // Run past 5 full 0.5 s laps (2.5 s) so we verify the loop stays in place and wraps cleanly.
                if since.elapsed() >= Duration::from_millis(2750) {
                    let still_on = report.status.looping == Some(on);
                    let laps_ok = still_on && entered && stayed_inside && wraps >= 4;
                    smoke.record(
                        "check loop five laps",
                        laps_ok,
                        format!(
                            "still_on={still_on}, entered={entered}, stayed_inside={stayed_inside}, wraps={wraps}, pos={pos:.0}"
                        ),
                    );
                    let mut ctrl = self.controller.borrow_mut();
                    let t = clock::now_nanos();
                    ctrl.handle_key_event(Key::O, true, t);
                    ctrl.handle_key_event(Key::O, false, t + 10_000);
                    smoke.stage = SmokeStage::LoopWaitExit { end: on.end(), since: Instant::now() };
                } else {
                    smoke.stage = SmokeStage::LoopRunLaps { on, since, entered, stayed_inside, wraps, last_pos: pos };
                }
            }
            SmokeStage::LoopWaitExit { end, since } => {
                let past_end = report.status.looping.is_none()
                    && report.status.mark.is_none()
                    && report.heard.state == State::Playing
                    && report.heard.position > end + 0.15 * rate_f;
                if past_end || since.elapsed() >= Duration::from_millis(1200) {
                    smoke.record(
                        "check loop exit",
                        past_end,
                        format!(
                            "looping={:?}, mark={:?}, state={:?}, pos={:.0} vs end={end:.0}",
                            report.status.looping, report.status.mark, report.heard.state, report.heard.position
                        ),
                    );
                    if SMOKE_CHECK_TEMPO {
                        // Check the startup setting at +4.0% without pressing K.
                        let mut ctrl = self.controller.borrow_mut();
                        let t = clock::now_nanos();
                        for step in 0..4u64 {
                            let at = t + (step + 1) * 100_000;
                            ctrl.handle_key_event(Key::TempoUpBig, true, at);
                            ctrl.handle_key_event(Key::TempoUpBig, false, at + 10_000);
                        }
                        smoke.stage = SmokeStage::TempoWaitActive(Instant::now());
                    } else if let Some(wave) = rects.detail_waveform {
                        // Start a pretend hand drag on the large waveform (down, fractional drag steps, leave).
                        let (cx, cy) = wave.center();
                        let (x0, y0) = (f64::from(cx), f64::from(cy));
                        let mut ctrl = self.controller.borrow_mut();
                        let sent_before = ctrl.hand_reports_sent();
                        ctrl.handle_left_mouse_at(true, Some((x0, y0)), clock::now_nanos());
                        smoke.stage = SmokeStage::HandDrag {
                            step: 0,
                            start_x: x0,
                            y: y0,
                            base_pos: report.heard.position,
                            saw_hand_on: false,
                            saw_moved_back: false,
                            sent_before,
                            last_step_at: Instant::now(),
                        };
                    } else {
                        smoke.record("check hand on wheel", false, "large waveform rect missing");
                        let timeline_text = self.timeline.format(&overloads);
                        let text = smoke.format_report(&diag_line, &probe, &timeline_text);
                        print!("{text}");
                        let _ = std::fs::write(smoke.folder.join("numbers.txt"), text);
                        *self.smoke_exit_error.borrow_mut() = Some("smoke checks failed: check hand on wheel".into());
                        smoke.stage = SmokeStage::Done;
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                }
            }
            SmokeStage::TempoWaitActive(since) => {
                let active = report.status.key_lock
                    && (report.status.tempo - 0.04).abs() < 1e-6
                    && (report.status.speed - 1.04).abs() < 1e-4;
                if active || since.elapsed() >= Duration::from_millis(800) {
                    smoke.record(
                        "check tempo and key lock",
                        active,
                        format!(
                            "tempo={:.4}, speed={:.4}, key_lock={}",
                            report.status.tempo, report.status.speed, report.status.key_lock
                        ),
                    );
                    smoke.stage = SmokeStage::TempoRun5s { start: speed_point, since: Instant::now() };
                }
            }
            SmokeStage::TempoRun5s { start, since } => {
                if now.saturating_sub(start.now) >= 5_000_000_000 || since.elapsed() >= Duration::from_secs(6) {
                    let (right, numbers) = start.speed_until(&speed_point, card_rate, 1.04);
                    let ok = right
                        && report.heard.state == State::Playing
                        && report.status.key_lock
                        && (report.status.tempo - 0.04).abs() < 1e-6;
                    smoke.record("check tempo 5s position", ok, numbers);
                    if let Some(wave) = rects.detail_waveform {
                        let (cx, cy) = wave.center();
                        let (x0, y0) = (f64::from(cx), f64::from(cy));
                        let mut ctrl = self.controller.borrow_mut();
                        let sent_before = ctrl.hand_reports_sent();
                        ctrl.handle_left_mouse_at(true, Some((x0, y0)), clock::now_nanos());
                        smoke.stage = SmokeStage::HandDrag {
                            step: 0,
                            start_x: x0,
                            y: y0,
                            base_pos: report.heard.position,
                            saw_hand_on: false,
                            saw_moved_back: false,
                            sent_before,
                            last_step_at: Instant::now(),
                        };
                    } else {
                        smoke.record("check hand on wheel", false, "large waveform rect missing");
                        let timeline_text = self.timeline.format(&overloads);
                        let text = smoke.format_report(&diag_line, &probe, &timeline_text);
                        print!("{text}");
                        let _ = std::fs::write(smoke.folder.join("numbers.txt"), text);
                        *self.smoke_exit_error.borrow_mut() = Some("smoke checks failed: check hand on wheel".into());
                        smoke.stage = SmokeStage::Done;
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                }
            }
            SmokeStage::HandDrag {
                mut step,
                start_x,
                y,
                base_pos,
                mut saw_hand_on,
                mut saw_moved_back,
                sent_before,
                mut last_step_at,
            } => {
                if report.status.hand {
                    saw_hand_on = true;
                }
                if report.heard.position < base_pos - 100.0 {
                    saw_moved_back = true;
                }
                // The hand stands still before it lets go, so it pushes nothing.
                let wait = if step < 10 { 12 } else { 80 };
                if last_step_at.elapsed() >= Duration::from_millis(wait) {
                    step += 1;
                    last_step_at = Instant::now();
                    // Drag right by 10 fractional steps (+3.25 pt each = pull track backwards), verify leaving the
                    // window keeps the drag alive, then release on mouse up.
                    if step <= 10 {
                        let x = start_x + (step as f64) * 3.25;
                        self.controller.borrow_mut().handle_cursor_moved(
                            (x, y),
                            PointerMoveKind::DragOrMove,
                            clock::now_nanos(),
                        );
                        smoke.stage = SmokeStage::HandDrag {
                            step,
                            start_x,
                            y,
                            base_pos,
                            saw_hand_on,
                            saw_moved_back,
                            sent_before,
                            last_step_at,
                        };
                    } else {
                        let mut ctrl = self.controller.borrow_mut();
                        let still_active = ctrl.is_hand_active();
                        ctrl.handle_cursor_left();
                        let kept_after_leave = ctrl.is_hand_active();
                        let last_x = start_x + 10.0 * 3.25;
                        ctrl.handle_left_mouse_at(false, Some((last_x, y)), clock::now_nanos());
                        let released = !ctrl.is_hand_active();
                        let sent_count = ctrl.hand_reports_sent().saturating_sub(sent_before);
                        if !still_active || !kept_after_leave || !released {
                            smoke.record(
                                "check hand on wheel",
                                false,
                                format!(
                                    "active_before_leave={still_active}, kept_after_leave={kept_after_leave}, released={released}, sent={sent_count}"
                                ),
                            );
                        }
                        smoke.stage = SmokeStage::HandWaitRelease {
                            saw_hand_on: saw_hand_on && still_active && kept_after_leave && released,
                            saw_moved_back,
                            sent_count,
                            since: Instant::now(),
                        };
                    }
                } else {
                    smoke.stage = SmokeStage::HandDrag {
                        step,
                        start_x,
                        y,
                        base_pos,
                        saw_hand_on,
                        saw_moved_back,
                        sent_before,
                        last_step_at,
                    };
                }
            }
            SmokeStage::HandWaitRelease { saw_hand_on, saw_moved_back, sent_count, since } => {
                if since.elapsed() >= Duration::from_millis(120) {
                    let ok = if SMOKE_CHECK_SCRATCH {
                        sent_count == 12
                            && saw_hand_on
                            && saw_moved_back
                            && !report.status.hand
                            && report.late_hands == 0
                    } else {
                        sent_count == 12 && report.late_hands == 0
                    };
                    smoke.record(
                        "check hand on wheel",
                        ok,
                        format!(
                            "sent={sent_count}, late_hands={}, saw_hand_on={saw_hand_on}, saw_moved_back={saw_moved_back}",
                            report.late_hands
                        ),
                    );
                    let (x, y) = rects.detail_waveform.map_or((0.0, 0.0), |wave| wave.center());
                    let (start_x, y) = (f64::from(x), f64::from(y));
                    self.controller.borrow_mut().handle_left_mouse_at(true, Some((start_x, y)), clock::now_nanos());
                    smoke.stage = SmokeStage::DiscPush { step: 0, start_x, y, last_step_at: Instant::now() };
                }
            }
            // A hard push backwards that lets go while it moves: the disc goes on turning, and then the track plays on.
            SmokeStage::DiscPush { step, start_x, y, last_step_at } => {
                if last_step_at.elapsed() >= Duration::from_millis(12) {
                    let step = step + 1;
                    let x = start_x + step as f64 * 12.0;
                    let when = clock::now_nanos();
                    let mut ctrl = self.controller.borrow_mut();
                    ctrl.handle_cursor_moved((x, y), PointerMoveKind::DragOrMove, when);
                    smoke.stage = if step < 6 {
                        SmokeStage::DiscPush { step, start_x, y, last_step_at: Instant::now() }
                    } else {
                        ctrl.handle_left_mouse_at(false, Some((x, y)), when + 1_000_000);
                        SmokeStage::DiscTurns {
                            released_at: report.heard.position,
                            went_back: 0.0,
                            turned_on: false,
                            since: Instant::now(),
                        }
                    };
                }
            }
            SmokeStage::DiscTurns { released_at, went_back, turned_on, since } => {
                let went_back = went_back.max((released_at - report.heard.position) / rate_f);
                let waited = since.elapsed();
                // Without a turn, the hand would be off after about 50 ms.
                let turned_on = turned_on || (report.status.hand && waited >= Duration::from_millis(250));
                let over = waited >= Duration::from_millis(400) && !report.status.hand;
                smoke.stage = SmokeStage::DiscTurns { released_at, went_back, turned_on, since };
                if over || waited >= Duration::from_secs(4) {
                    smoke.record(
                        "check disc after a push",
                        over && turned_on && went_back > 0.5 && report.status.state == State::Playing,
                        format!(
                            "turned for {:.0} ms, back by {went_back:.2} s, turned_on={turned_on}, late_hands={}",
                            waited.as_secs_f64() * 1000.0,
                            report.late_hands
                        ),
                    );
                    smoke.stage = SmokeStage::Step5;
                }
            }
            SmokeStage::Step5 => {
                let next = smoke.step5.step(&mut self.controller.borrow_mut(), report, &rects, rate_f);
                match next {
                    Next::Wait => {}
                    Next::Picture => {
                        let path = smoke.folder.join("slip.png");
                        self.timeline.mark(clock::now_nanos(), "picture requested: slip.png");
                        smoke.shot_done = Some(("slip.png".into(), request_png_screenshot(ctx, path)));
                    }
                    Next::NewBeats => {
                        if let Some(grid) = self.grid {
                            self.use_beats(times_tempo(moved(grid, GRID_STEP), 0.5).unwrap_or(grid));
                            // About the longest texts, to see in the picture if they fit.
                            let unsure = BeatsFile { doubt_beats: true, doubt_bar: true, ..grid };
                            self.beats_message = Some(format!(
                                "Found 60.00 BPM. After listening to the whole track, the lines moved to a better \
                                 place. {} The first beat of the bar was not found.",
                                doubts(&unsure)
                            ));
                            self.beats_error = parse_beats_inputs("60", "").err();
                            if let Some(loaded) = &mut self.track {
                                loaded.name = "Smoke test track with a very long name (Extended Club Mix).wav".into();
                            }
                        }
                    }
                    Next::Done => {
                        let done = smoke.step5.take_checks();
                        smoke.checks.extend(done);
                        let timeline_text = self.timeline.format(&overloads);
                        let text = smoke.format_report(&diag_line, &probe, &timeline_text);
                        print!("{text}");
                        if let Err(err) = std::fs::write(smoke.folder.join("numbers.txt"), text) {
                            *self.smoke_exit_error.borrow_mut() = Some(format!("Could not write numbers.txt: {err}"));
                        } else if !smoke.all_passed() {
                            let failed_names: Vec<&str> =
                                smoke.checks.iter().filter(|(_, ok, _)| !*ok).map(|(n, _, _)| n.as_str()).collect();
                            *self.smoke_exit_error.borrow_mut() =
                                Some(format!("smoke checks failed: {}", failed_names.join(", ")));
                        }
                        smoke.stage = SmokeStage::Done;
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                }
            }
            SmokeStage::Done => {}
        }
    }
}

impl eframe::App for TestWindowApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        BG_PANEL.to_normalized_gamma_f32()
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        // Keep dark theme pinned even if macOS switches appearance.
        if ctx.theme() != egui::Theme::Dark {
            configure_dark_style(&ctx);
        }
        // Keep scale factor synced so winit cursor coordinates match egui logical points.
        self.controller.borrow_mut().set_scale_factor(ctx.pixels_per_point());
        // Pace repaints at ~60 Hz by timer so vsync never blocks key delivery.
        ctx.request_repaint_after(FRAME_INTERVAL);

        if self.frames_drawn == 1 {
            // Frame 0 finished presenting to the GPU before this second UI pass began.
            self.timeline.mark(clock::now_nanos(), "first picture drawn");
            if let Some(player) = self.pending_player.take() {
                self.timeline.mark(clock::now_nanos(), "sound started (after first picture)");
                let (audio, note) = AudioOutput::start(player);
                self.audio = Some(audio);
                if let Some(note) = note {
                    self.notice_message = Some(note);
                }
            }
        }

        if !self.first_block_marked
            && let Some(t) = self.audio.as_ref().and_then(AudioOutput::first_block_ns)
        {
            self.first_block_marked = true;
            self.timeline.mark(t, "first audio block");
        }

        let poll = self.audio.as_mut().map_or(DevicePoll::Unchanged, AudioOutput::poll_device);
        match poll {
            DevicePoll::Unchanged => {}
            DevicePoll::Notice(msg) => self.notice_message = Some(msg),
            DevicePoll::NeedsRebind(reason) => self.rebind_audio(reason),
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

        let now = clock::now_nanos();
        let (raw_report, late_events) = {
            let mut ctrl = self.controller.borrow_mut();
            let rep = ctrl.report(now);
            let mut events = Vec::new();
            ctrl.take_late_events(&mut events);
            (rep, events)
        };
        if !late_events.is_empty() {
            self.timeline.extend_late(&late_events);
        }
        self.last_raw_report = raw_report;
        let mut report = self.offsets.apply(raw_report);
        // While a newly loaded track has not reached the audio thread yet, avoid flashing the old track's position.
        if self.track.is_some() && report.heard.track != self.expected_track_id {
            report.heard.position = 0.0;
            report.heard.state = State::Paused;
        }
        if self.track.is_some() && report.status.track != self.expected_track_id {
            report.status.cue = 0;
            report.status.mark = None;
            report.status.looping = None;
            report.status.loop_beats = None;
            report.status.ghost = None;
        }
        // Never show Playing or Previewing while no audio card is calling Player::fill.
        let audio_running = self.audio_is_running();
        if !audio_running {
            report.heard.state = if self.track.is_some() { State::Paused } else { State::Empty };
            report.status.state = report.heard.state;
        }

        self.controller.borrow_mut().tick(now, &report);
        self.poll_beat_search();
        self.step_smoke(&ctx, now, &report);
        self.step_mouse_probe(&ctx);

        let hovering_file = ctx.input(|i| !i.raw.hovered_files.is_empty());

        let panel_frame = egui::Frame::central_panel(ui.style()).fill(BG_PANEL);
        egui::CentralPanel::default().frame(panel_frame).show(ui, |ui| {
            ui.spacing_mut().item_spacing = Vec2::new(10.0, 7.0);

            // Header: track name, state, and quantize (the primary things on the screen).
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let kl_text = if report.status.key_lock { "Key lock: On" } else { "Key lock: Off" };
                    let kl_color = if report.status.key_lock {
                        Color32::from_rgb(125, 200, 245)
                    } else {
                        Color32::from_rgb(180, 186, 198)
                    };
                    ui.label(egui::RichText::new(kl_text).size(15.0).color(kl_color));
                    ui.separator();
                    let q_text = if report.status.quantize { "Quantize: On" } else { "Quantize: Off" };
                    let q_color = if report.status.quantize {
                        Color32::from_rgb(130, 220, 155)
                    } else {
                        Color32::from_rgb(180, 186, 198)
                    };
                    ui.label(egui::RichText::new(q_text).size(15.0).color(q_color));
                    ui.separator();
                    ui.label(egui::RichText::new(slip_label(&report.status)).size(15.0).color(slip_color(&report)));
                    ui.separator();
                    let (state_label, state_color) = if audio_running {
                        state_badge(report.heard.state)
                    } else {
                        ("No sound", Color32::from_rgb(255, 105, 105))
                    };
                    ui.label(egui::RichText::new(state_label).size(19.0).strong().color(state_color));

                    // Last, so that a long name gets what is left.
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        let title =
                            self.track.as_ref().map(|t| t.name.as_str()).unwrap_or("Drop an audio file here to start");
                        let title = egui::RichText::new(title).size(22.0).strong();
                        ui.add(egui::Label::new(title.color(Color32::from_rgb(245, 247, 250))).truncate());
                    });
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
                        .size(20.0)
                        .strong()
                        .monospace()
                        .color(Color32::from_rgb(238, 242, 248)),
                );
                if let Some(loaded) = &self.track {
                    let cue_secs = report.status.cue as f64 / f64::from(loaded.track.rate());
                    ui.separator();
                    ui.label(
                        egui::RichText::new(format!("Cue: {}", format_time(cue_secs)))
                            .size(15.0)
                            .monospace()
                            .color(Color32::from_rgb(245, 185, 85)),
                    );
                }
                ui.separator();
                let (bend, edge) = {
                    let ctrl = self.controller.borrow();
                    (ctrl.bend(), ctrl.on_edge())
                };
                let nudge_color = if bend != 0.0 || edge {
                    Color32::from_rgb(250, 200, 120)
                } else {
                    Color32::from_rgb(155, 162, 174)
                };
                let nudge_line = format_nudge(&report.status, bend, edge);
                ui.label(egui::RichText::new(nudge_line).size(14.0).monospace().color(nudge_color));
            });

            // Loop length line + tempo / BPM / key lock readout (always present so layout does not jump).
            ui.horizontal(|ui| {
                let loop_line = match &self.track {
                    Some(loaded) => {
                        let status = &report.status;
                        let rate = loaded.track.rate();
                        format_loop_info(status.mark, status.looping, status.loop_beats, rate, &loaded.beats)
                    }
                    None => "Loop: off".into(),
                };
                let loop_color = if report.status.looping.is_some() {
                    Color32::from_rgb(105, 230, 170)
                } else if report.status.mark.is_some() {
                    Color32::from_rgb(165, 220, 195)
                } else {
                    Color32::from_rgb(155, 162, 174)
                };
                let loop_line = format!("{loop_line} | blend: {} ms (B)", self.controller.borrow().loop_blend());
                ui.label(egui::RichText::new(loop_line).size(13.0).monospace().color(loop_color));

                ui.separator();
                let bpm_at_playhead = self.track.as_ref().and_then(|loaded| {
                    effective_bpm_at(report.heard.position, loaded.track.rate(), report.status.tempo, &loaded.beats)
                });
                let tempo_line = format_tempo_info(report.status.tempo, report.status.key_lock, bpm_at_playhead);
                let tempo_color = if report.status.tempo.abs() > 1e-6 || report.status.key_lock {
                    Color32::from_rgb(160, 215, 250)
                } else {
                    Color32::from_rgb(195, 202, 212)
                };
                ui.label(egui::RichText::new(tempo_line).size(13.0).monospace().color(tempo_color));
            });

            // Error or status banner.
            if let Some(reason) = self.audio.as_ref().and_then(AudioOutput::unavailable_reason) {
                ui.label(
                    egui::RichText::new(format!("No sound ({reason}). Trying to reconnect..."))
                        .size(14.0)
                        .color(Color32::from_rgb(255, 105, 105)),
                );
            } else if let Some(err) = &self.error_message {
                ui.label(egui::RichText::new(err).size(14.0).color(Color32::from_rgb(255, 105, 105)));
            } else if let Some(note) = &self.notice_message {
                ui.label(egui::RichText::new(note).size(13.0).color(Color32::from_rgb(165, 200, 240)));
            } else if self.pending_open.is_some() {
                ui.label(egui::RichText::new("Opening track...").size(13.0).color(Color32::from_rgb(165, 200, 240)));
            }

            // Zoomed waveform (~8 seconds around the heard position). Dragging here is the hand on the wheel.
            let detail_rect = draw_detail_waveform(ui, self.track.as_ref(), self.grid, &report, hovering_file);

            // Whole-track overview waveform.
            draw_overview_waveform(ui, self.track.as_ref(), &report);

            // On-screen transport buttons. Left-mouse presses act immediately on mouse down in winit (mac/mod.rs);
            // these widgets draw the buttons and record their hitboxes for winit.
            let mut rects = ButtonRects { detail_waveform: Some(rect_to_rect2(detail_rect)), ..ButtonRects::default() };
            ui.horizontal_wrapped(|ui| {
                let play_text = if report.heard.state == State::Playing { "Pause (Space)" } else { "Play (Space)" };
                let play_btn =
                    egui::Button::new(egui::RichText::new(play_text).size(15.0)).min_size(Vec2::new(125.0, 36.0));
                let play_resp = ui.add(play_btn);
                rects.play = Some(rect_to_rect2(play_resp.rect));

                let cue_btn = egui::Button::new(egui::RichText::new("Cue (C)").size(15.0))
                    .min_size(Vec2::new(95.0, 36.0))
                    .sense(Sense::click_and_drag());
                let cue_resp = ui.add(cue_btn);
                rects.cue = Some(rect_to_rect2(cue_resp.rect));

                let in_label = if report.status.mark.is_some() && report.status.looping.is_none() {
                    "Loop in* (I)"
                } else {
                    "Loop in (I)"
                };
                let mut in_btn =
                    egui::Button::new(egui::RichText::new(in_label).size(15.0)).min_size(Vec2::new(108.0, 36.0));
                if report.status.mark.is_some() && report.status.looping.is_none() {
                    in_btn = in_btn.fill(Color32::from_rgb(32, 62, 50));
                }
                let in_resp = ui.add(in_btn);
                rects.loop_in = Some(rect_to_rect2(in_resp.rect));

                let loop_on = report.status.looping.is_some();
                let out_label = if loop_on { "Exit loop (O)" } else { "Loop out (O)" };
                let mut out_btn =
                    egui::Button::new(egui::RichText::new(out_label).size(15.0)).min_size(Vec2::new(122.0, 36.0));
                if loop_on {
                    out_btn = out_btn.fill(Color32::from_rgb(34, 86, 64));
                }
                let out_resp = ui.add(out_btn);
                rects.loop_out = Some(rect_to_rect2(out_resp.rect));

                let q_label = if report.status.quantize { "Quantize: On (Q)" } else { "Quantize: Off (Q)" };
                let q_btn =
                    egui::Button::new(egui::RichText::new(q_label).size(15.0)).min_size(Vec2::new(148.0, 36.0));
                let q_resp = ui.add(q_btn);
                rects.quantize = Some(rect_to_rect2(q_resp.rect));

                // How long the disc goes on turning after a push.
                let v_label = format!("Disc: {} (V)", weight_label(self.controller.borrow().disc_weight()));
                let v_btn =
                    egui::Button::new(egui::RichText::new(v_label).size(15.0)).min_size(Vec2::new(130.0, 36.0));
                rects.disc_weight = Some(rect_to_rect2(ui.add(v_btn).rect));
            });

            // Tempo and key lock buttons (also act on mouse down via winit).
            ui.horizontal_wrapped(|ui| {
                let dn_big =
                    egui::Button::new(egui::RichText::new("-1% (Shift+Down)").size(14.0)).min_size(Vec2::new(120.0, 32.0));
                rects.tempo_down_big = Some(rect_to_rect2(ui.add(dn_big).rect));

                let dn_small =
                    egui::Button::new(egui::RichText::new("-0.1% (Down)").size(14.0)).min_size(Vec2::new(105.0, 32.0));
                rects.tempo_down = Some(rect_to_rect2(ui.add(dn_small).rect));

                let reset_label = format!("{} -> 0% (R)", format_tempo_percent(report.status.tempo));
                let reset_btn =
                    egui::Button::new(egui::RichText::new(reset_label).size(14.0)).min_size(Vec2::new(115.0, 32.0));
                rects.tempo_reset = Some(rect_to_rect2(ui.add(reset_btn).rect));

                let up_small =
                    egui::Button::new(egui::RichText::new("+0.1% (Up)").size(14.0)).min_size(Vec2::new(95.0, 32.0));
                rects.tempo_up = Some(rect_to_rect2(ui.add(up_small).rect));

                let up_big =
                    egui::Button::new(egui::RichText::new("+1% (Shift+Up)").size(14.0)).min_size(Vec2::new(110.0, 32.0));
                rects.tempo_up_big = Some(rect_to_rect2(ui.add(up_big).rect));

                let kl_label = if report.status.key_lock { "Key lock: On (K)" } else { "Key lock: Off (K)" };
                let mut kl_btn =
                    egui::Button::new(egui::RichText::new(kl_label).size(14.0)).min_size(Vec2::new(135.0, 32.0));
                if report.status.key_lock {
                    kl_btn = kl_btn.fill(Color32::from_rgb(30, 62, 86));
                }
                rects.key_lock = Some(rect_to_rect2(ui.add(kl_btn).rect));
            });

            // Loop size, beat jump and slip, then nudge and wheel. The two sizes are part of the buttons that use them.
            let (loop_size, jump_size, bend) = {
                let ctrl = self.controller.borrow();
                (ctrl.loop_size(), format_size(ctrl.jump_size()), ctrl.bend())
            };
            let track_rate = self.track.as_ref().map_or(self.initial_rate, |loaded| loaded.track.rate());
            let loop_size = format_loop_size(&report.status, loop_size, track_rate);
            let loop_fill = report.status.looping.is_some().then_some(Color32::from_rgb(34, 86, 64));
            let nudge_fill = Color32::from_rgb(92, 66, 26);
            let slip_fill = if report.status.ghost.is_some() {
                Some(Color32::from_rgb(112, 62, 158))
            } else {
                report.status.slip.then_some(Color32::from_rgb(62, 44, 86))
            };
            ui.horizontal(|ui| {
                key_button(ui, &mut rects, Key::L, format!("Loop {loop_size} (L)"), 118.0, loop_fill);
                key_button(ui, &mut rects, Key::H, "Loop / 2 (H)".into(), 98.0, None);
                key_button(ui, &mut rects, Key::D, "Loop x 2 (D)".into(), 98.0, None);
                ui.separator();
                key_button(ui, &mut rects, Key::JumpBack, format!("< Jump {jump_size} (Left)"), 128.0, None);
                key_button(ui, &mut rects, Key::JumpForward, format!("Jump {jump_size} > (Right)"), 134.0, None);
                ui.separator();
                let slip = format!("{} (S)", slip_label(&report.status));
                key_button(ui, &mut rects, Key::S, slip, 118.0, slip_fill);
            });
            ui.horizontal(|ui| {
                key_button(ui, &mut rects, Key::JumpHalve, "Jump / 2 (Shift+Left)".into(), 150.0, None);
                key_button(ui, &mut rects, Key::JumpDouble, "Jump x 2 (Shift+Right)".into(), 156.0, None);
                ui.separator();
                let slower = (bend < 0.0).then_some(nudge_fill);
                key_button(ui, &mut rects, Key::N, "Slower (N)".into(), 90.0, slower);
                let faster = (bend > 0.0).then_some(nudge_fill);
                key_button(ui, &mut rects, Key::M, "Faster (M)".into(), 90.0, faster);
                ui.separator();
                let wheel_mode = self.controller.borrow().wheel_mode();
                let w_label = format!("Wheel: {} (W)", wheel_mode.label());
                let w_btn =
                    egui::Button::new(egui::RichText::new(w_label).size(14.0)).min_size(Vec2::new(150.0, 32.0));
                rects.wheel_mode = Some(rect_to_rect2(ui.add(w_btn).rect));
            });
            self.controller.borrow_mut().set_button_rects(rects);

            ui.separator();

            // Beats controls: BPM, first beat time, "First beat is here", Save beats.
            let mut apply_beats = false;
            let mut bar = self.knows_bar();
            let mut editing_any = false;
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("BPM").size(14.0).color(Color32::from_rgb(215, 220, 228)));
                let bpm_resp = ui.add(egui::TextEdit::singleline(&mut self.bpm_text).desired_width(72.0));
                if bpm_resp.has_focus() {
                    editing_any = true;
                }
                if bpm_resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    apply_beats = true;
                }

                ui.label(egui::RichText::new("First beat (seconds)").size(14.0).color(Color32::from_rgb(215, 220, 228)));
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
                    bar = true;
                    apply_beats = true;
                }

                if ui.button("Save beats").clicked() {
                    apply_beats = true;
                }
            });

            let corrected = self.beat_buttons(ui);

            self.controller.borrow_mut().set_editing_text(editing_any);

            if let Some(corrected) = corrected {
                self.save_beats(corrected);
            } else if apply_beats {
                match parse_beats_inputs(&self.bpm_text, &self.first_text) {
                    Ok(typed) => self.save_beats(BeatsFile { bar, ..typed }),
                    Err(problem) => self.beats_error = Some(problem),
                }
            }

            if let Some(err) = &self.beats_error {
                ui.label(egui::RichText::new(err).size(13.0).color(Color32::from_rgb(255, 105, 105)));
            }
            if let Some(msg) = &self.beats_message {
                ui.label(egui::RichText::new(msg).size(13.0).color(Color32::from_rgb(185, 195, 208)));
            }

            ui.separator();

            // Diagnostic numbers line + Copy button.
            let diag = self.diag_info(&report);
            let diag_line = format_diagnostics(&diag);
            ui.horizontal_wrapped(|ui| {
                let normal = Color32::from_rgb(195, 202, 212);
                let red = Color32::from_rgb(255, 100, 100);
                let late_color = if diag.late_blocks > 0 { red } else { normal };
                let overload_color = if diag.mac_overloads > 0 { red } else { normal };
                let missing_color = if diag.missing_frames > 0 { red } else { normal };

                ui.label(egui::RichText::new(format!("late blocks: {}", diag.late_blocks)).size(13.0).color(late_color));
                ui.label(egui::RichText::new("|").size(13.0).color(normal));
                ui.label(
                    egui::RichText::new(format!("Mac overloads: {}", diag.mac_overloads))
                        .size(13.0)
                        .color(overload_color),
                );
                ui.label(egui::RichText::new("|").size(13.0).color(normal));
                ui.label(
                    egui::RichText::new(format!("late presses: {}", diag.late_presses)).size(13.0).color(normal),
                );
                ui.label(egui::RichText::new("|").size(13.0).color(normal));
                ui.label(egui::RichText::new(format!("late hands: {}", diag.late_hands)).size(13.0).color(normal));
                ui.label(egui::RichText::new("|").size(13.0).color(normal));
                ui.label(egui::RichText::new(format_drag_step(diag.drag_step)).size(13.0).color(normal));
                ui.label(egui::RichText::new("|").size(13.0).color(normal));
                ui.label(
                    egui::RichText::new(format!("old keys: {}", diag.old_key_events)).size(13.0).color(normal),
                );
                ui.label(egui::RichText::new("|").size(13.0).color(normal));
                ui.label(
                    egui::RichText::new(format!("sound missing: {}", diag.missing_frames))
                        .size(13.0)
                        .color(missing_color),
                );
                ui.label(egui::RichText::new("|").size(13.0).color(normal));
                let slowest_pct = if diag.slowest_ratio.is_finite() { diag.slowest_ratio * 100.0 } else { 0.0 };
                let delay_ms = if diag.delay_seconds.is_finite() { diag.delay_seconds * 1000.0 } else { 0.0 };
                let clock_inline = diag
                    .clock_probe
                    .as_ref()
                    .map(deck_app::helpers::format_clock_probe_inline)
                    .filter(|s| !s.is_empty())
                    .map(|s| format!(" | {s}"))
                    .unwrap_or_default();
                ui.label(
                    egui::RichText::new(format!(
                        "slowest block: {slowest_pct:.1}% | press to sound: {delay_ms:.1} ms | card: {} ({} Hz, {} frames) | Mac: {} | version: {}{}",
                        diag.card_name, diag.card_rate, diag.card_block, diag.mac_kind, diag.version, clock_inline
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
        if self.frames_drawn == 0 {
            self.timeline.mark(clock::now_nanos(), "first ui pass done");
        }
        self.frames_drawn = self.frames_drawn.saturating_add(1);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.controller.borrow_mut().handle_window_close(clock::now_nanos());
        if let Some(audio) = self.audio.as_mut() {
            audio.shutdown();
        }
    }
}

impl TestWindowApp {
    /// Drives `--probe-mouse` inside the real macOS window to verify `setMouseCoalescingEnabled`,
    /// `NSEvent.timestamp` resolution, and fractional point preservation through AppKit + winit.
    fn step_mouse_probe(&mut self, ctx: &egui::Context) {
        let Some((stage, since)) = self.mouse_probe_stage else {
            return;
        };
        if self.frames_drawn < 3 {
            return;
        }
        match stage {
            0 => {
                // Burst 1: coalescing ON.
                let enabled = clock::set_mouse_coalescing(true);
                self.controller.borrow_mut().start_mouse_probe_log();
                let base = clock::now_nanos().saturating_sub(25_000_000);
                let posted = clock::post_synthetic_drag_burst(200.0, 200.0, 0.25, 20, base, 1_000_000);
                println!("mouse probe coalescing=ON (actual={enabled}) posted={posted:?}");
                self.mouse_probe_stage = Some((1, Instant::now()));
            }
            1 if since.elapsed() >= Duration::from_millis(120) => {
                let events = self.controller.borrow_mut().take_mouse_probe_log();
                print_mouse_probe_summary("coalescing=ON", &events);
                // Burst 2: coalescing OFF.
                let enabled = clock::set_mouse_coalescing(false);
                self.controller.borrow_mut().start_mouse_probe_log();
                let base = clock::now_nanos().saturating_sub(25_000_000);
                let posted = clock::post_synthetic_drag_burst(200.0, 200.0, 0.25, 20, base, 1_000_000);
                println!("mouse probe coalescing=OFF (actual={enabled}) posted={posted:?}");
                self.mouse_probe_stage = Some((2, Instant::now()));
            }
            2 if since.elapsed() >= Duration::from_millis(120) => {
                let events = self.controller.borrow_mut().take_mouse_probe_log();
                print_mouse_probe_summary("coalescing=OFF", &events);
                self.mouse_probe_stage = None;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            _ => {}
        }
    }
}

fn print_mouse_probe_summary(label: &str, events: &[(f64, Nanos)]) {
    let mut dxs = Vec::new();
    let mut dts = Vec::new();
    for pair in events.windows(2) {
        dxs.push(pair[1].0 - pair[0].0);
        dts.push(pair[1].1.saturating_sub(pair[0].1) as f64 / 1_000_000.0);
    }
    let has_frac = events.iter().any(|(x, _)| (x - x.round()).abs() > 1e-4);
    println!(
        "mouse probe {label}: received={} has_fractional_points={has_frac} dxs={dxs:.3?} dt_ms={dts:.3?}",
        events.len()
    );
}

/// Draws a button that does the same as a key. The mouse is handled in `mac/mod.rs`, like that of the other buttons.
fn key_button(ui: &mut egui::Ui, rects: &mut ButtonRects, key: Key, label: String, width: f32, fill: Option<Color32>) {
    let mut button = egui::Button::new(egui::RichText::new(label).size(14.0)).min_size(Vec2::new(width, 32.0));
    if let Some(fill) = fill {
        button = button.fill(fill);
    }
    rects.add(key, rect_to_rect2(ui.add(button).rect));
}

/// The colour of everything that belongs to slip.
const SLIP_COLOR: Color32 = Color32::from_rgb(200, 140, 255);

fn slip_color(report: &Report) -> Color32 {
    if report.status.slip || report.status.ghost.is_some() { SLIP_COLOR } else { Color32::from_rgb(180, 186, 198) }
}

fn rect_to_rect2(r: Rect) -> Rect2 {
    Rect2 { min_x: r.min.x, min_y: r.min.y, max_x: r.max.x, max_y: r.max.y }
}

/// Pins one dark theme for the whole window regardless of macOS light/dark appearance.
fn configure_dark_style(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = BG_PANEL;
    visuals.window_fill = BG_PANEL;
    visuals.extreme_bg_color = BG_WELL;
    visuals.faint_bg_color = Color32::from_rgb(26, 29, 35);
    visuals.override_text_color = Some(Color32::from_rgb(225, 229, 236));
    visuals.widgets.inactive.bg_fill = Color32::from_rgb(36, 40, 48);
    visuals.widgets.inactive.weak_bg_fill = Color32::from_rgb(36, 40, 48);
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, Color32::from_rgb(62, 68, 80));
    visuals.widgets.hovered.bg_fill = Color32::from_rgb(48, 54, 65);
    visuals.widgets.hovered.weak_bg_fill = Color32::from_rgb(48, 54, 65);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, Color32::from_rgb(95, 110, 130));
    visuals.widgets.active.bg_fill = Color32::from_rgb(62, 72, 88);
    visuals.widgets.active.weak_bg_fill = Color32::from_rgb(62, 72, 88);
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, Color32::from_rgb(46, 52, 62));

    ctx.set_theme(egui::ThemePreference::Dark);
    ctx.set_visuals_of(egui::Theme::Dark, visuals.clone());
    // Also set Light visuals to the same dark palette so the window can never flash light.
    ctx.set_visuals_of(egui::Theme::Light, visuals);
}

fn state_badge(state: State) -> (&'static str, Color32) {
    match state {
        State::Empty => ("Empty", Color32::from_rgb(175, 182, 194)),
        State::Paused => ("Paused", Color32::from_rgb(235, 210, 130)),
        State::Playing => ("Playing", Color32::from_rgb(115, 220, 145)),
        State::Previewing => ("Previewing", Color32::from_rgb(245, 185, 80)),
    }
}

fn draw_detail_waveform(
    ui: &mut egui::Ui,
    loaded: Option<&LoadedTrack>,
    grid: Option<BeatsFile>,
    report: &Report,
    hovering_file: bool,
) -> Rect {
    let desired = Vec2::new(ui.available_width(), 160.0);
    let (rect, _resp) = ui.allocate_exact_size(desired, Sense::hover());
    let painter = ui.painter_at(rect);

    let bg = if hovering_file { Color32::from_rgb(28, 36, 46) } else { BG_WELL };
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
            Color32::from_rgb(170, 178, 190),
        );
        return rect;
    };

    let rate = f64::from(loaded.track.rate());
    let half_frames = (DETAIL_WINDOW_SECS * 0.5) * rate;
    let center_frame = report.heard.position;
    let view_start = center_frame - half_frames;
    let view_end = center_frame + half_frames;
    let span = view_end - view_start;
    let width = rect.width().max(1.0);
    let half_h = rect.height() * 0.44;
    let track_end = loaded.track.len().map(|n| n as f64);

    // Beat grid lines inside the visible window, stopping at the real end of the track once known.
    let places = loaded.beats.places();
    let first_idx = places.partition_point(|&b| b < view_start);
    for &beat in &places[first_idx..] {
        if beat > view_end {
            break;
        }
        if let Some(end) = track_end
            && beat >= end
        {
            break;
        }
        let x = rect.left() + ((beat - view_start) / span) as f32 * width;
        let starts_bar = grid.is_some_and(|grid| grid.starts_bar(beat / f64::from(loaded.track.rate())));
        let stroke = if starts_bar {
            Stroke::new(2.0, Color32::from_rgb(132, 146, 168))
        } else {
            Stroke::new(1.0, Color32::from_rgb(56, 64, 78))
        };
        painter.line_segment([Pos2::new(x, rect.top() + 1.0), Pos2::new(x, rect.bottom() - 1.0)], stroke);
    }

    // Active loop shaded region (drawn behind the waveform bars so peaks stay clear).
    let loop_edge = Color32::from_rgb(95, 225, 165);
    let loop_fill = Color32::from_rgba_unmultiplied(70, 200, 145, 52);
    if let Some(on) = report.status.looping {
        let start = on.start as f64;
        let end = on.end();
        if end >= view_start && start <= view_end {
            let x0 = rect.left() + (((start - view_start) / span).clamp(0.0, 1.0) as f32) * width;
            let x1 = rect.left() + (((end - view_start) / span).clamp(0.0, 1.0) as f32) * width;
            let shade =
                Rect::from_min_max(Pos2::new(x0, rect.top() + 1.0), Pos2::new(x1.max(x0 + 1.0), rect.bottom() - 1.0));
            painter.rect_filled(shade, 0.0, loop_fill);
        }
    }

    // Waveform bars, one per horizontal point, never drawing past the track end.
    let cols = width.ceil() as usize;
    let wave_color = Color32::from_rgb(112, 168, 224);
    for px in 0..cols {
        let f0 = view_start + (px as f64 / cols as f64) * span;
        let f1 = view_start + ((px + 1) as f64 / cols as f64) * span;
        if let Some(end) = track_end
            && f0 >= end
        {
            break;
        }
        let [lo, hi] = loaded.shape.between(f0, f1);
        if lo == 0.0 && hi == 0.0 {
            continue;
        }
        let x = rect.left() + px as f32 + 0.5;
        let y_top = mid_y - hi.clamp(-1.0, 1.0) * half_h;
        let y_bot = mid_y - lo.clamp(-1.0, 1.0) * half_h;
        painter.line_segment([Pos2::new(x, y_top), Pos2::new(x, y_bot.max(y_top + 1.0))], Stroke::new(1.0, wave_color));
    }

    // Loop boundary lines or marked Loop in line. Labels sit at the bottom so they never collide with CUE at the top.
    if let Some(on) = report.status.looping {
        let start = on.start as f64;
        let end = on.end();
        let x_start = rect.left() + ((start - view_start) / span) as f32 * width;
        let x_end = rect.left() + ((end - view_start) / span) as f32 * width;
        let outside = loop_labels_outside(x_start, x_end);
        if start >= view_start && start <= view_end {
            painter.line_segment(
                [Pos2::new(x_start, rect.top()), Pos2::new(x_start, rect.bottom())],
                Stroke::new(2.0, loop_edge),
            );
            let (in_x, in_align) =
                if outside { (x_start - 4.0, Align2::RIGHT_BOTTOM) } else { (x_start + 4.0, Align2::LEFT_BOTTOM) };
            painter.text(Pos2::new(in_x, rect.bottom() - 4.0), in_align, "IN", FontId::proportional(11.0), loop_edge);
        }
        if end >= view_start && end <= view_end {
            painter.line_segment(
                [Pos2::new(x_end, rect.top()), Pos2::new(x_end, rect.bottom())],
                Stroke::new(2.0, loop_edge),
            );
            let (out_x, out_align) =
                if outside { (x_end + 4.0, Align2::LEFT_BOTTOM) } else { (x_end - 4.0, Align2::RIGHT_BOTTOM) };
            painter.text(
                Pos2::new(out_x, rect.bottom() - 4.0),
                out_align,
                "OUT",
                FontId::proportional(11.0),
                loop_edge,
            );
        }
    } else if let Some(mark) = report.status.mark {
        let start = mark as f64;
        if start >= view_start && start <= view_end {
            let x = rect.left() + ((start - view_start) / span) as f32 * width;
            painter.line_segment([Pos2::new(x, rect.top()), Pos2::new(x, rect.bottom())], Stroke::new(2.0, loop_edge));
            painter.text(
                Pos2::new(x + 4.0, rect.bottom() - 4.0),
                Align2::LEFT_BOTTOM,
                "IN",
                FontId::proportional(11.0),
                loop_edge,
            );
        }
    }

    // Cue point line.
    let cue = report.status.cue as f64;
    if cue >= view_start && cue <= view_end {
        let x = rect.left() + ((cue - view_start) / span) as f32 * width;
        let cue_color = Color32::from_rgb(245, 185, 80);
        painter.line_segment([Pos2::new(x, rect.top()), Pos2::new(x, rect.bottom())], Stroke::new(2.0, cue_color));
        painter.text(
            Pos2::new(x + 4.0, rect.top() + 4.0),
            Align2::LEFT_TOP,
            "CUE",
            FontId::proportional(11.0),
            cue_color,
        );
    }

    // Where the track runs on in secret. Thinner than the line of the sound, which stays the main one.
    if let Some(ghost) = report.status.ghost
        && (view_start..=view_end).contains(&ghost)
    {
        let x = rect.left() + ((ghost - view_start) / span) as f32 * width;
        painter.line_segment([Pos2::new(x, rect.top()), Pos2::new(x, rect.bottom())], Stroke::new(1.5, SLIP_COLOR));
        painter.text(
            Pos2::new(x + 4.0, rect.top() + 18.0),
            Align2::LEFT_TOP,
            "SLIP",
            FontId::proportional(11.0),
            SLIP_COLOR,
        );
    }

    // Heard playhead at the center.
    let playhead_x = rect.center().x;
    painter.line_segment(
        [Pos2::new(playhead_x, rect.top()), Pos2::new(playhead_x, rect.bottom())],
        Stroke::new(2.0, Color32::from_rgb(242, 246, 250)),
    );
    rect
}

fn draw_overview_waveform(ui: &mut egui::Ui, loaded: Option<&LoadedTrack>, report: &Report) {
    let desired = Vec2::new(ui.available_width(), 56.0);
    let (rect, _resp) = ui.allocate_exact_size(desired, Sense::hover());
    let painter = ui.painter_at(rect);

    painter.rect_filled(rect, 4.0, BG_WELL);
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

    // Active loop shaded region or marked Loop in line on the overview.
    let loop_edge = Color32::from_rgb(95, 225, 165);
    let loop_fill = Color32::from_rgba_unmultiplied(70, 200, 145, 76);
    if let Some(on) = report.status.looping {
        let x0 = rect.left() + ((on.start as f64 / total).clamp(0.0, 1.0) as f32) * width;
        let x1 = rect.left() + ((on.end() / total).clamp(0.0, 1.0) as f32) * width;
        let shade = Rect::from_min_max(
            Pos2::new(x0, rect.top() + 1.0),
            Pos2::new(x1.max(x0 + 2.0).min(rect.right()), rect.bottom() - 1.0),
        );
        painter.rect_filled(shade, 0.0, loop_fill);
        painter.line_segment([Pos2::new(x0, rect.top()), Pos2::new(x0, rect.bottom())], Stroke::new(1.5, loop_edge));
        painter.line_segment(
            [
                Pos2::new(x1.clamp(rect.left(), rect.right()), rect.top()),
                Pos2::new(x1.clamp(rect.left(), rect.right()), rect.bottom()),
            ],
            Stroke::new(1.5, loop_edge),
        );
    } else if let Some(mark) = report.status.mark {
        let x = rect.left() + ((mark as f64 / total).clamp(0.0, 1.0) as f32) * width;
        painter.line_segment([Pos2::new(x, rect.top()), Pos2::new(x, rect.bottom())], Stroke::new(2.0, loop_edge));
    }

    // Cue point marker.
    let cue_x = rect.left() + ((report.status.cue as f64 / total).clamp(0.0, 1.0) as f32) * width;
    painter.line_segment(
        [Pos2::new(cue_x, rect.top()), Pos2::new(cue_x, rect.bottom())],
        Stroke::new(2.0, Color32::from_rgb(245, 185, 80)),
    );

    // Where the track runs on in secret.
    if let Some(ghost) = report.status.ghost {
        let x = rect.left() + ((ghost / total).clamp(0.0, 1.0) as f32) * width;
        painter.line_segment([Pos2::new(x, rect.top()), Pos2::new(x, rect.bottom())], Stroke::new(1.5, SLIP_COLOR));
    }

    // Heard position marker.
    let pos_x = rect.left() + ((report.heard.position / total).clamp(0.0, 1.0) as f32) * width;
    painter.line_segment(
        [Pos2::new(pos_x, rect.top()), Pos2::new(pos_x, rect.bottom())],
        Stroke::new(2.0, Color32::from_rgb(242, 246, 250)),
    );
}

fn request_png_screenshot(ctx: &egui::Context, path: PathBuf) -> mpsc::Receiver<Result<Nanos, String>> {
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
        .map(|()| clock::now_nanos())
        .map_err(|err| format!("Could not save screenshot {}: {err}", path.display()));
        let _ = tx.send(res);
        ctx_clone.request_repaint();
    });
    rx
}
