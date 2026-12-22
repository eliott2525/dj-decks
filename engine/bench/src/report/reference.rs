//! Small step-1 reference deck and faulty variants used only in tests to verify the real-deck report.

use super::real::evaluate_silence_vs_music;
use super::{Baseline, RealMeasurement, measure_open_file, measure_real_deck};
use deck_core::{
    Deck, Frame, HEARD_MAX, Loaded, Press, ROOM, SILENCE, START_MS, STOP_MS, Stamped, State, Status, Track, frames_in,
    rise,
};
use std::f64::consts::{PI, TAU};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

const PHASES: usize = 128;
const MAX_FALLS: usize = 16;
const MAX_SLOTS: usize = 24;
const RETURN_CAP: usize = 64;
const REF_FILE_RATES: [u32; 7] = [22_050, 32_000, 44_100, 48_000, 88_200, 96_000, 192_000];

#[derive(Clone, Copy, Debug)]
enum RefFault {
    None,
    PanicInNew,
    PanicOn96k,
    SecondStartOffByOne,
    SilentRise,
    FadeAtCue,
    ClockOffByOne,
    MovePosInRise,
    HardCutLateCue,
    RightKickLateMs(f64),
    LeftHumOnResample,
    SwapResampleChannels,
    SnapPlayToBlock,
    ExtraMemoryMb(usize),
    OtherRateCutStop,
    OtherRateLateStartMs(f64),
    OtherRatePosShift,
    StopSoundAfter10s,
    LateOnFirstPlay,
    LinearResample,
    QuietHigh22k,
    SpurAt7kOn48to44,
}

fn bessel_i0(x: f64) -> f64 {
    let mut sum = 1.0;
    let mut term = 1.0;
    let half = 0.5 * x;
    for k in 1..=40 {
        term *= half / f64::from(k);
        let sq = term * term;
        sum += sq;
        if sq < sum * 1e-18 {
            break;
        }
    }
    sum
}

struct PolyTable {
    file_rate: u32,
    radius: usize,
    taps: usize,
    /// `(PHASES + 1)` rows of `taps` weights for linear interpolation across fractional phase.
    weights: Box<[f32]>,
}

impl PolyTable {
    fn new(file_rate: u32, card_rate: u32) -> Self {
        let ratio = f64::from(file_rate) / f64::from(card_rate);
        // Cutoff at 95% of the lower Nyquist with Kaiser beta = 10 keeps 0..90% flat within 0.01 dB and
        // pushes stopband (>= 100% Nyquist) below -95 dB.
        let scale_len = ratio.max(1.0);
        let radius = (80.0 * scale_len).ceil() as usize;
        let taps = radius * 2;
        let cutoff = 0.475 / scale_len;
        let beta = 10.0;
        let inv_i0 = 1.0 / bessel_i0(beta);

        let mut weights = vec![0.0_f32; (PHASES + 1) * taps];
        let half = (radius - 1) as i32;
        let mut tmp = vec![0.0_f64; taps];

        for p in 0..=PHASES {
            let frac = p as f64 / PHASES as f64;
            let row = &mut weights[p * taps..(p + 1) * taps];
            let mut sum = 0.0_f64;
            for (j, slot) in tmp.iter_mut().enumerate() {
                let k = j as i32 - half;
                let d = frac - f64::from(k);
                let x = 2.0 * cutoff * d;
                let sinc = if x.abs() < 1e-12 { 1.0 } else { (PI * x).sin() / (PI * x) };
                let u = d / radius as f64;
                let win = if u.abs() >= 1.0 { 0.0 } else { bessel_i0(beta * (1.0 - u * u).sqrt()) * inv_i0 };
                *slot = sinc * win;
                sum += *slot;
            }
            let scale = if sum.abs() > 1e-12 { 1.0 / sum } else { 1.0 };
            for (dst, &v) in row.iter_mut().zip(&tmp) {
                *dst = (v * scale) as f32;
            }
        }
        Self { file_rate, radius, taps, weights: weights.into_boxed_slice() }
    }

    fn read(&self, track: &Track, int_pos: i64, frac: f64, scratch: &mut [Frame]) -> Frame {
        let buf = &mut scratch[..self.taps];
        let start = int_pos - (self.radius - 1) as i64;
        track.read(start, buf);
        let p_f = frac.clamp(0.0, 1.0) * PHASES as f64;
        let p0 = (p_f.floor() as usize).min(PHASES - 1);
        let alpha = (p_f - p0 as f64) as f32;
        let r0 = &self.weights[p0 * self.taps..(p0 + 1) * self.taps];
        let r1 = &self.weights[(p0 + 1) * self.taps..(p0 + 2) * self.taps];
        let mut l = 0.0_f32;
        let mut r = 0.0_f32;
        for j in 0..self.taps {
            let w = r0[j] + alpha * (r1[j] - r0[j]);
            l += w * buf[j][0];
            r += w * buf[j][1];
        }
        [l, r]
    }
}

#[derive(Clone, Copy)]
struct Voice {
    slot: usize,
    file_rate: u32,
    start_pos: i64,
    origin: i64,
    rise_start: u64,
    fall_start: Option<u64>,
}

static FIRST_PLAY_DONE: AtomicBool = AtomicBool::new(false);

struct ReferenceDeck {
    rate: u32,
    fault: RefFault,
    frame: u64,
    state: State,
    track_count: u64,
    current_slot: Option<usize>,
    position: f64,
    cue: u64,
    quantize: bool,
    missing: u64,
    active: Option<Voice>,
    falls: [Option<Voice>; MAX_FALLS],
    slots: [Option<Loaded>; MAX_SLOTS],
    returned: [Option<Loaded>; RETURN_CAP],
    queue: [Option<Stamped>; ROOM],
    queue_head: usize,
    queue_len: usize,
    rise_s: Box<[f32]>,
    rise_f: Box<[f32]>,
    tables: Box<[PolyTable]>,
    scratch: Box<[Frame]>,
    last_at: u64,
    ignore_before_heard: Option<u64>,
    starts_seen: u64,
    cue_presses_seen: u64,
    _ballast: Vec<u8>,
}

impl ReferenceDeck {
    fn build_tables(card_rate: u32) -> (Box<[PolyTable]>, Box<[Frame]>) {
        let tables: Box<[PolyTable]> =
            REF_FILE_RATES.into_iter().filter(|&fr| fr != card_rate).map(|fr| PolyTable::new(fr, card_rate)).collect();
        let max_taps = tables.iter().map(|t| t.taps).max().unwrap_or(2);
        let scratch = vec![SILENCE; max_taps].into_boxed_slice();
        (tables, scratch)
    }

    fn new(rate: u32, fault: RefFault) -> Self {
        let rate = rate.max(1);
        let s = frames_in(START_MS, rate) as usize;
        let f = frames_in(STOP_MS, rate) as usize;
        let (tables, scratch) = Self::build_tables(rate);
        let ballast = match fault {
            RefFault::ExtraMemoryMb(mb) => vec![1u8; mb * 1_000_000],
            _ => Vec::new(),
        };
        Self {
            rate,
            fault,
            frame: 0,
            state: State::Empty,
            track_count: 0,
            current_slot: None,
            position: 0.0,
            cue: 0,
            quantize: false,
            missing: 0,
            active: None,
            falls: [None; MAX_FALLS],
            slots: std::array::from_fn(|_| None),
            returned: std::array::from_fn(|_| None),
            queue: std::array::from_fn(|_| None),
            queue_head: 0,
            queue_len: 0,
            rise_s: rise(s),
            rise_f: rise(f),
            tables,
            scratch,
            last_at: 0,
            ignore_before_heard: None,
            starts_seen: 0,
            cue_presses_seen: 0,
            _ballast: ballast,
        }
    }

    fn s_frames(&self) -> u64 {
        self.rise_s.len() as u64
    }

    fn f_frames(&self) -> u64 {
        self.rise_f.len() as u64
    }

    fn current_is_other_rate(&self) -> bool {
        self.current_slot.and_then(|i| self.slots[i].as_ref()).is_some_and(|l| l.track.rate() != self.rate)
    }

    fn free_slot(&self) -> Option<usize> {
        self.slots.iter().position(Option::is_none)
    }

    fn return_slot_available(&self) -> bool {
        self.returned.iter().any(Option::is_none)
    }

    fn push_return(&mut self, loaded: Loaded) {
        if let Some(dst) = self.returned.iter_mut().find(|s| s.is_none()) {
            *dst = Some(loaded);
        }
    }

    fn gc_slots(&mut self) {
        for idx in 0..MAX_SLOTS {
            if self.slots[idx].is_none() || self.current_slot == Some(idx) {
                continue;
            }
            let used = self.active.is_some_and(|v| v.slot == idx) || self.falls.iter().flatten().any(|v| v.slot == idx);
            if !used
                && self.return_slot_available()
                && let Some(loaded) = self.slots[idx].take()
            {
                self.push_return(loaded);
            }
        }
    }

    fn track_len(&self, slot: usize) -> Option<u64> {
        self.slots[slot].as_ref().and_then(|l| l.track.len())
    }

    fn voice_pos_at(&self, v: &Voice, out_frame: u64) -> f64 {
        let dt = out_frame as i128 - v.origin as i128;
        v.start_pos as f64 + (dt as f64) * f64::from(v.file_rate) / f64::from(self.rate)
    }

    fn start_voice(&mut self, at: u64, state: State) {
        let Some(slot) = self.current_slot else {
            return;
        };
        let Some(loaded) = &self.slots[slot] else {
            return;
        };
        let len = loaded.track.len();
        if let Some(l) = len
            && self.position >= l as f64
        {
            return;
        }
        self.starts_seen += 1;
        let mut start_pos = self.position.round() as i64;
        if matches!(self.fault, RefFault::SecondStartOffByOne) && self.starts_seen == 2 {
            start_pos += 1;
        }
        let origin = if matches!(self.fault, RefFault::FadeAtCue) { at as i64 } else { (at + self.s_frames()) as i64 };
        self.active =
            Some(Voice { slot, file_rate: loaded.track.rate(), start_pos, origin, rise_start: at, fall_start: None });
        self.state = state;
    }

    fn stop_active(&mut self, at: u64, hard_cut: bool) {
        if let Some(mut v) = self.active.take() {
            let cut = hard_cut || (matches!(self.fault, RefFault::OtherRateCutStop) && v.file_rate != self.rate);
            if at > v.rise_start && !cut {
                v.fall_start = Some(at);
                if let Some(dst) = self.falls.iter_mut().find(|f| f.is_none()) {
                    *dst = Some(v);
                }
            }
        }
    }

    fn apply_press(&mut self, stamped: Stamped) {
        let at = self.frame;
        let max_lag = (HEARD_MAX * f64::from(self.rate)).round() as u64;
        let heard = stamped.heard.min(at).max(at.saturating_sub(max_lag));

        match stamped.press {
            Press::Load(loaded) => {
                let was_sounding = matches!(self.state, State::Playing | State::Previewing);
                if was_sounding && self.ignore_before_heard.is_none() {
                    self.ignore_before_heard = Some(at);
                }
                self.stop_active(at, false);
                if let Some(idx) = self.free_slot() {
                    self.slots[idx] = Some(loaded);
                    self.current_slot = Some(idx);
                    self.track_count += 1;
                    self.state = State::Paused;
                    self.position = 0.0;
                    self.cue = 0;
                } else {
                    self.push_return(loaded);
                }
                self.gc_slots();
            }
            Press::Quantize(on) => {
                self.quantize = on;
            }
            Press::Play | Press::CueDown | Press::CueUp => {
                if let Some(cut) = self.ignore_before_heard {
                    if heard < cut {
                        return;
                    }
                    self.ignore_before_heard = None;
                }
                match stamped.press {
                    Press::Play => self.handle_play(at, heard),
                    Press::CueDown => self.handle_cue_down(at),
                    Press::CueUp => self.handle_cue_up(at),
                    _ => {}
                }
            }
        }
    }

    fn handle_play(&mut self, at: u64, heard: u64) {
        match self.state {
            State::Empty => {}
            State::Previewing => {
                self.state = State::Playing;
            }
            State::Playing => {
                let paused_pos = if let Some(v) = self.active {
                    let p = if (heard as i64) < v.origin {
                        v.start_pos as f64
                    } else {
                        self.voice_pos_at(&v, heard).round()
                    };
                    let max_p = self.track_len(v.slot).map_or(f64::INFINITY, |l| l as f64);
                    p.clamp(0.0, max_p)
                } else {
                    self.position
                };
                self.stop_active(at, false);
                self.position = paused_pos;
                self.state = State::Paused;
            }
            State::Paused => {
                self.start_voice(at, State::Playing);
            }
        }
    }

    fn handle_cue_down(&mut self, at: u64) {
        self.cue_presses_seen += 1;
        let hard_cut = matches!(self.fault, RefFault::HardCutLateCue) && self.cue_presses_seen >= 10;
        let Some(slot) = self.current_slot else {
            return;
        };
        let len = self.track_len(slot);
        match self.state {
            State::Empty | State::Previewing => {}
            State::Playing => {
                self.stop_active(at, hard_cut);
                self.position = self.cue as f64;
                self.state = State::Paused;
            }
            State::Paused => {
                if len.is_some_and(|l| self.position >= l as f64) {
                    self.position = self.cue as f64;
                } else if (self.position - self.cue as f64).abs() < 0.5 {
                    self.position = self.cue as f64;
                    self.start_voice(at, State::Previewing);
                } else {
                    let target = if self.quantize
                        && let Some(loaded) = &self.slots[slot]
                        && let Some(b) = loaded.beats.nearest(self.position, len)
                    {
                        b.round() as u64
                    } else {
                        self.position.round().max(0.0) as u64
                    };
                    self.cue = target;
                    self.position = target as f64;
                }
            }
        }
    }

    fn handle_cue_up(&mut self, at: u64) {
        let hard_cut = matches!(self.fault, RefFault::HardCutLateCue) && self.cue_presses_seen >= 10;
        if self.state == State::Previewing {
            self.stop_active(at, hard_cut);
            self.position = self.cue as f64;
            self.state = State::Paused;
        }
    }

    fn sample_voice(&mut self, v: &Voice, out_frame: u64) -> Frame {
        let Some(loaded) = &self.slots[v.slot] else {
            return SILENCE;
        };
        let track = &loaded.track;
        let dt = out_frame as i128 - v.origin as i128;

        let mut frame = if v.file_rate == self.rate {
            let idx = v.start_pos as i128 + dt;
            if idx < i64::MIN as i128 || idx > i64::MAX as i128 {
                SILENCE
            } else {
                let mut one = [SILENCE];
                track.read(idx as i64, &mut one);
                one[0]
            }
        } else {
            let num = dt * i128::from(v.file_rate);
            let den = i128::from(self.rate);
            let q = num.div_euclid(den);
            let r = num.rem_euclid(den);
            let int_pos = v.start_pos + q as i64;
            let frac = r as f64 / den as f64;
            let mut s = if matches!(self.fault, RefFault::LinearResample) {
                let mut pair = [SILENCE; 2];
                track.read(int_pos, &mut pair);
                let a = frac as f32;
                [pair[0][0] + a * (pair[1][0] - pair[0][0]), pair[0][1] + a * (pair[1][1] - pair[0][1])]
            } else if let Some(table) = self.tables.iter().find(|t| t.file_rate == v.file_rate) {
                table.read(track, int_pos, frac, &mut self.scratch)
            } else {
                SILENCE
            };
            if matches!(self.fault, RefFault::LeftHumOnResample) && v.file_rate == 96_000 && self.rate == 44_100 {
                let hum = (10.0_f64.powf(-88.0 / 20.0) * (TAU * 1000.0 * out_frame as f64 / f64::from(self.rate)).sin())
                    as f32;
                s[0] += hum;
            }
            if matches!(self.fault, RefFault::SwapResampleChannels) && v.file_rate == 48_000 && self.rate == 44_100 {
                s = [s[1], s[0]];
            }
            if matches!(self.fault, RefFault::QuietHigh22k) && v.file_rate == 22_050 && self.rate == 44_100 {
                s = [s[0] * 0.95, s[1] * 0.95];
            }
            if matches!(self.fault, RefFault::SpurAt7kOn48to44) && v.file_rate == 48_000 && self.rate == 44_100 {
                // Non-mirrored false tone at 7 kHz (-80 dB) on right channel only.
                let spur = (10.0_f64.powf(-80.0 / 20.0)
                    * 0.9
                    * (TAU * 7000.0 * out_frame as f64 / f64::from(self.rate)).sin()) as f32;
                s[1] += spur;
            }
            s
        };

        if let RefFault::RightKickLateMs(delay_ms) = self.fault
            && v.file_rate == self.rate
        {
            let shift = (delay_ms * f64::from(self.rate) / 1000.0).round() as i64;
            let idx = (v.start_pos as i128 + dt) as i64 - shift;
            let mut one = [SILENCE];
            track.read(idx, &mut one);
            frame[1] = one[0][1];
        }

        let rise_k = out_frame.saturating_sub(v.rise_start) as usize;
        let mut gain = if rise_k < self.rise_s.len() {
            if matches!(self.fault, RefFault::SilentRise) { 0.0 } else { self.rise_s[rise_k] }
        } else {
            1.0
        };
        if let Some(fall_at) = v.fall_start {
            let fall_k = out_frame.saturating_sub(fall_at) as usize;
            if fall_k >= self.rise_f.len() {
                return SILENCE;
            }
            gain *= 1.0 - self.rise_f[fall_k];
        }
        [frame[0] * gain, frame[1] * gain]
    }
}

impl Deck for ReferenceDeck {
    fn press(&mut self, mut press: Stamped) -> Result<(), Stamped> {
        if self.queue_len >= ROOM {
            return Err(press);
        }
        if matches!(press.press, Press::Load(_)) && (self.free_slot().is_none() || !self.return_slot_available()) {
            return Err(press);
        }
        if matches!(self.fault, RefFault::SnapPlayToBlock) && matches!(press.press, Press::Play | Press::CueDown) {
            press.at = press.at.div_ceil(256) * 256;
        }
        if let RefFault::OtherRateLateStartMs(delay_ms) = self.fault
            && self.current_is_other_rate()
            && self.state != State::Playing
            && matches!(press.press, Press::Play | Press::CueDown)
        {
            press.at += frames_in(delay_ms, self.rate);
        }
        if press.at < self.last_at {
            press.at = self.last_at;
        }
        self.last_at = press.at;
        let idx = (self.queue_head + self.queue_len) % ROOM;
        self.queue[idx] = Some(press);
        self.queue_len += 1;
        Ok(())
    }

    fn render(&mut self, out: &mut [Frame]) {
        for slot in out.iter_mut() {
            while self.queue_len > 0 {
                let due = self.queue[self.queue_head].as_ref().is_some_and(|p| p.at <= self.frame);
                if !due {
                    break;
                }
                if let Some(stamped) = self.queue[self.queue_head].take() {
                    self.queue_head = (self.queue_head + 1) % ROOM;
                    self.queue_len -= 1;
                    self.apply_press(stamped);
                }
            }

            let mut mix = SILENCE;
            if let Some(v) = self.active {
                let s = self.sample_voice(&v, self.frame);
                mix[0] += s[0];
                mix[1] += s[1];
                if let Some(len) = self.track_len(v.slot) {
                    let next_pos = self.voice_pos_at(&v, self.frame + 1);
                    if next_pos >= len as f64 {
                        self.active = None;
                        self.position = len as f64;
                        self.state = State::Paused;
                    } else if (self.frame as i64 + 1) < v.origin {
                        self.position = if matches!(self.fault, RefFault::MovePosInRise) {
                            next_pos.max(0.0)
                        } else {
                            v.start_pos as f64
                        };
                    } else {
                        self.position = next_pos;
                    }
                }
            }

            let fall_len = self.f_frames();
            for i in 0..MAX_FALLS {
                if let Some(v) = self.falls[i] {
                    if let Some(fall_at) = v.fall_start
                        && self.frame >= fall_at + fall_len
                    {
                        self.falls[i] = None;
                        continue;
                    }
                    let s = self.sample_voice(&v, self.frame);
                    mix[0] += s[0];
                    mix[1] += s[1];
                }
            }

            if matches!(self.fault, RefFault::StopSoundAfter10s) && self.frame >= 10 * u64::from(self.rate) {
                mix = if self.frame.is_multiple_of(u64::from(self.rate)) { [1.0, 1.0] } else { SILENCE };
            }

            *slot = mix;
            self.frame += 1;
        }

        if matches!(self.fault, RefFault::LateOnFirstPlay)
            && self.state == State::Playing
            && !FIRST_PLAY_DONE.swap(true, Ordering::Relaxed)
        {
            let start = Instant::now();
            while start.elapsed() < Duration::from_millis(12) {
                std::hint::spin_loop();
            }
        }
        self.gc_slots();
    }

    fn status(&self) -> Status {
        let mut frame = self.frame;
        let mut position = self.position;
        if matches!(self.fault, RefFault::ClockOffByOne) {
            frame += 1;
            position += 1.0;
        }
        if matches!(self.fault, RefFault::OtherRatePosShift)
            && self.current_is_other_rate()
            && self.state == State::Playing
        {
            position += 50.0;
        }
        Status {
            frame,
            state: self.state,
            track: self.track_count,
            position,
            cue: self.cue,
            quantize: self.quantize,
            missing: self.missing,
        }
    }

    fn take_back(&mut self) -> Option<Loaded> {
        for slot in &mut self.returned {
            if let Some(loaded) = slot.take() {
                return Some(loaded);
            }
        }
        None
    }

    fn set_rate(&mut self, rate: u32) {
        let rate = rate.max(1);
        self.rate = rate;
        self.rise_s = rise(frames_in(START_MS, rate) as usize);
        self.rise_f = rise(frames_in(STOP_MS, rate) as usize);
        let (tables, scratch) = Self::build_tables(rate);
        self.tables = tables;
        self.scratch = scratch;
    }
}

fn find<'a>(rows: &'a [RealMeasurement], key: &str) -> &'a RealMeasurement {
    rows.iter().find(|m| m.key == key).unwrap_or_else(|| panic!("missing measure {key}"))
}

fn run_with_fault(skip_time: bool, fault: RefFault) -> Vec<RealMeasurement> {
    measure_real_deck(skip_time, &move |rate| match fault {
        RefFault::PanicInNew => panic!("boom in new"),
        RefFault::PanicOn96k if rate == 96_000 => panic!("boom at 96k"),
        _ => Box::new(ReferenceDeck::new(rate, fault)),
    })
}

#[test]
fn reference_deck_passes_every_real_measure() {
    let rows = run_with_fault(false, RefFault::None);
    for m in &rows {
        eprintln!("{:<18} {:<12} {:>15}  ok={}  {}", m.name, m.target, m.display, m.ok, m.note);
        if m.time_dependent {
            // Never judge machine speed inside `cargo test`; check only that the timing rows exist with a number.
            assert!(m.value.is_some(), "time row {} missing value", m.name);
        } else {
            assert!(m.ok, "reference deck failed {}: {} ({})", m.name, m.display, m.note);
        }
    }
    assert!(rows.iter().any(|m| m.key == "slow_pct"));
    assert!(rows.iter().any(|m| m.key == "silence_ratio"));
    assert!(rows.iter().any(|m| m.key == "ten_min_wrong"));
    assert!(rows.iter().any(|m| m.key == "false_notes_db"));
    assert!(rows.iter().any(|m| m.key == "high_notes_db"));
    assert!(rows.len() >= 17, "expected all step-1 measures, got {}", rows.len());
}

#[test]
fn panicking_deck_fails_each_measure_and_continues() {
    let all_panic = run_with_fault(true, RefFault::PanicInNew);
    assert!(all_panic.len() >= 14);
    for m in &all_panic {
        assert!(!m.ok, "{} should have failed on panic", m.name);
        assert!(m.note.contains("panicked"), "{}: unexpected note '{}'", m.name, m.note);
    }

    // Panicking only on 96 kHz cards fails measures that use 96 kHz while 44.1/48 kHz measures still pass.
    let partial = run_with_fault(true, RefFault::PanicOn96k);
    assert!(find(&partial, "exact_wrong").ok);
    assert!(find(&partial, "pos_frames").ok);
    assert!(find(&partial, "beat_ms").ok);
    assert!(!find(&partial, "click_db").ok);
    assert!(!find(&partial, "noise_db").ok);
    assert!(!find(&partial, "false_notes_db").ok);
    assert!(!find(&partial, "press_max_ms").ok);
    assert!(!find(&partial, "memory_mb").ok);
}

#[test]
fn catches_second_start_bug_and_blend_hole() {
    let second = run_with_fault(true, RefFault::SecondStartOffByOne);
    assert!(!find(&second, "exact_wrong").ok, "second middle start off by 1 frame was missed");

    let hole = run_with_fault(true, RefFault::SilentRise);
    assert!(!find(&hole, "exact_wrong").ok, "silence during 2 ms rise missed by Exact");
    assert!(!find(&hole, "click_db").ok, "silence during 2 ms rise missed by Clicks");
}

#[test]
fn catches_cue_attack_damage_and_late_cue_cut() {
    let fade_cue = run_with_fault(true, RefFault::FadeAtCue);
    assert!(!find(&fade_cue, "cue_attack_db").ok, "fade starting at cue point missed by Cue attack");
    assert!(!find(&fade_cue, "press_max_ms").ok, "fade starting at cue point missed by Press to sound");

    let late_cut = run_with_fault(true, RefFault::HardCutLateCue);
    assert!(!find(&late_cut, "click_db").ok, "hard cut starting at 10th Cue press was missed");
}

#[test]
fn catches_clock_drift_and_position_during_rise() {
    let bad_clock = run_with_fault(true, RefFault::ClockOffByOne);
    assert!(!find(&bad_clock, "pos_frames").ok, "clock + position both off by 1 was missed");

    let rise_pos = run_with_fault(true, RefFault::MovePosInRise);
    assert!(!find(&rise_pos, "pos_frames").ok, "position moving during 2 ms rise was missed");
}

#[test]
fn catches_one_sided_kick_noise_and_channel_swap() {
    let right_late = run_with_fault(true, RefFault::RightKickLateMs(0.15));
    assert!(!find(&right_late, "beat_ms").ok, "one-sided 0.15 ms late kick was missed");

    let left_hum = run_with_fault(true, RefFault::LeftHumOnResample);
    assert!(!find(&left_hum, "noise_db").ok, "one-sided -88 dB hum on 96k->44.1k was missed");

    let swapped = run_with_fault(true, RefFault::SwapResampleChannels);
    assert!(!find(&swapped, "noise_db").ok, "swapped L/R on 48k->44.1k was missed");
}

#[test]
fn catches_block_snapped_press_and_excess_memory() {
    let snapped = run_with_fault(true, RefFault::SnapPlayToBlock);
    assert!(!find(&snapped, "press_max_ms").ok, "block-snapped press delay was missed");

    let mem = run_with_fault(true, RefFault::ExtraMemoryMb(22));
    assert!(!find(&mem, "memory_mb").ok, "22 MB engine allocation was missed");
}

#[test]
fn catches_cross_rate_click_beat_position_and_press() {
    let cut = run_with_fault(true, RefFault::OtherRateCutStop);
    assert!(!find(&cut, "click_db").ok, "cross-rate hard-cut stop was missed by Clicks");

    let late = run_with_fault(true, RefFault::OtherRateLateStartMs(5.0));
    assert!(!find(&late, "beat_ms").ok, "cross-rate 5 ms late start was missed by Beat");
    assert!(!find(&late, "press_max_ms").ok, "cross-rate 5 ms late start was missed by Press to sound");

    let pos = run_with_fault(true, RefFault::OtherRatePosShift);
    assert!(!find(&pos, "pos_frames").ok, "cross-rate +50 frame position error was missed by Position");
}

#[test]
fn catches_false_notes_and_high_notes_faults() {
    let linear = run_with_fault(true, RefFault::LinearResample);
    assert!(!find(&linear, "false_notes_db").ok, "linear interpolation aliasing was missed by False notes");
    assert!(!find(&linear, "high_notes_db").ok, "linear interpolation roll-off was missed by High notes");

    let quiet_high = run_with_fault(true, RefFault::QuietHigh22k);
    assert!(!find(&quiet_high, "high_notes_db").ok, "-0.45 dB passband drop on 22.05->44.1k was missed");
    assert!(find(&quiet_high, "false_notes_db").ok, "pure scaling should not create false notes");

    let spur = run_with_fault(true, RefFault::SpurAt7kOn48to44);
    assert!(!find(&spur, "false_notes_db").ok, "non-mirrored -80 dB false note at 7 kHz was missed");
}

#[test]
fn catches_ten_minute_drop_and_first_use_late_block() {
    let dropped = run_with_fault(false, RefFault::StopSoundAfter10s);
    assert!(!find(&dropped, "ten_min_wrong").ok, "silence/ticks after 10 s missed by 10-min sound");

    FIRST_PLAY_DONE.store(false, Ordering::Relaxed);
    let late_first = run_with_fault(false, RefFault::LateOnFirstPlay);
    let slow = find(&late_first, "slow_pct");
    assert!(!slow.ok, "12 ms first-use late block passed Slowest block");
    assert!(slow.value.is_some_and(|pct| pct > 100.0), "expected >100%, got {:?}", slow.value);
}

#[test]
fn silence_vs_music_judge_is_deterministic() {
    let ok = evaluate_silence_vs_music(
        vec![6_000; 100],
        vec![20_000; 100],
        vec![2_000; 100],
        vec![6_200; 100],
        vec![19_000; 100],
    );
    assert!(ok.0, "clean silence failed: {ok:?}");

    let slow_sil = evaluate_silence_vs_music(
        vec![6_000; 100],
        vec![20_000; 100],
        vec![40_000; 100],
        vec![6_000; 100],
        vec![20_000; 100],
    );
    assert!(!slow_sil.0, "slow paused silence passed: {slow_sil:?}");
}

#[test]
fn open_file_measures_real_audio_and_handles_errors() {
    let sample = Path::new(env!("CARGO_MANIFEST_DIR")).join("../decode/tests/files/flac_48k.flac");
    let ok_rows = measure_open_file(&sample);
    assert_eq!(ok_rows.len(), 2);
    assert!(ok_rows[0].ok, "open_ready failed: {:?}", ok_rows[0]);
    assert!(ok_rows[1].info);

    let missing = Path::new(env!("CARGO_MANIFEST_DIR")).join("../decode/tests/files/does_not_exist.mp3");
    let err_rows = measure_open_file(&missing);
    assert!(!err_rows[0].ok);
    assert!(Baseline::load(&missing).is_ok());
}
