//! Accepted results in `engine/bench/baseline.json`, and regression checks with justified margins.

use deck_core::START_MS;
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Floor stored in JSON when a dB measure is exact silence (`-inf`), because JSON has no `-Infinity`.
pub const DB_ZERO_FLOOR: f64 = -200.0;

/// Stored baseline from the last accepted run.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Baseline {
    /// Processor model name of the machine that wrote the timing numbers.
    pub cpu: Option<String>,
    /// Flat map of metric keys to accepted numbers, kept sorted.
    pub values: BTreeMap<String, f64>,
}

/// How a new measurement compares with the accepted baseline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Comparison {
    /// No accepted value exists for this metric.
    NoBaseline,
    /// Metric depends on machine speed and the baseline came from a different processor.
    DifferentCpu,
    /// Equal, better, or within the allowed margin.
    Ok,
    /// Worse than the accepted value by more than the allowed margin.
    Worse,
}

impl Baseline {
    /// Default location of `engine/bench/baseline.json`, regardless of working directory.
    pub fn default_path() -> PathBuf {
        let candidates = [Path::new("bench/baseline.json"), Path::new("baseline.json")];
        for path in candidates {
            if path.exists() {
                return path.to_path_buf();
            }
        }
        Path::new(env!("CARGO_MANIFEST_DIR")).join("baseline.json")
    }

    /// Reads a baseline file. A missing file returns an empty baseline.
    pub fn load(path: &Path) -> Result<Baseline, String> {
        if !path.exists() {
            return Ok(Baseline::default());
        }
        let text = fs::read_to_string(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        let parsed: Value =
            serde_json::from_str(&text).map_err(|e| format!("invalid JSON in {}: {e}", path.display()))?;
        let obj = parsed.as_object().ok_or_else(|| format!("{} must hold a JSON object", path.display()))?;

        let mut baseline = Baseline::default();
        for (k, v) in obj {
            if k == "cpu" {
                if let Some(s) = v.as_str() {
                    baseline.cpu = Some(s.to_string());
                }
            } else if let Some(num) = v.as_f64() {
                baseline.values.insert(k.clone(), num);
            }
        }
        Ok(baseline)
    }

    /// Writes the baseline as a flat, sorted JSON object, one entry per line.
    pub fn save(&self, path: &Path) -> Result<(), String> {
        let mut map = Map::new();
        if let Some(cpu) = &self.cpu {
            map.insert("cpu".to_string(), Value::String(cpu.clone()));
        }
        for (key, &val) in &self.values {
            let clean = round_for_key(key, val);
            if let Some(num) = serde_json::Number::from_f64(clean) {
                map.insert(key.clone(), Value::Number(num));
            }
        }
        let mut text = serde_json::to_string_pretty(&Value::Object(map))
            .map_err(|e| format!("cannot format baseline JSON: {e}"))?;
        text.push('\n');
        fs::write(path, text).map_err(|e| format!("cannot write {}: {e}", path.display()))
    }

    /// Compares `current` against the stored value for `key`.
    pub fn compare(&self, key: &str, current: f64, time_dependent: bool, current_cpu: &str) -> Comparison {
        let Some(&accepted) = self.values.get(key) else {
            return Comparison::NoBaseline;
        };
        if time_dependent && self.cpu.as_deref() != Some(current_cpu) {
            return Comparison::DifferentCpu;
        }
        if is_worse(key, accepted, current) { Comparison::Worse } else { Comparison::Ok }
    }

    /// Whether the baseline has timing numbers from a different processor.
    pub fn has_different_cpu(&self, current_cpu: &str) -> bool {
        self.cpu.as_deref().is_some_and(|saved| saved != current_cpu)
    }
}

/// Converts a metric value to a clean finite number for `baseline.json`.
pub fn json_value(key: &str, value: f64) -> Option<f64> {
    if value.is_nan() {
        return None;
    }
    if value.is_infinite() {
        return if value.is_sign_negative() && key.ends_with("_db") { Some(DB_ZERO_FLOOR) } else { None };
    }
    Some(round_for_key(key, value))
}

fn round_digits(value: f64, digits: i32) -> f64 {
    let scale = 10.0_f64.powi(digits);
    let rounded = (value * scale).round() / scale;
    if rounded == 0.0 { 0.0 } else { rounded }
}

fn round_for_key(key: &str, value: f64) -> f64 {
    match key {
        "exact_wrong" | "ten_min_wrong" | "loop_laps_wrong" | "wheel_place_wrong" => round_digits(value, 0),
        "click_db"
        | "shape_db"
        | "cue_attack_db"
        | "noise_db"
        | "false_notes_db"
        | "loop_click_db"
        | "loop_first_shape_db"
        | "loop_shape_db"
        | "tempo_noise_db"
        | "tempo_false_db"
        | "tempo_click_db"
        | "tempo_loop_click_db"
        | "kl_first_kick_db"
        | "kl_switch_db"
        | "kl_loop_clk_db"
        | "wheel_false_db"
        | "wheel_click_db"
        | "jumps_shape_db"
        | "nudge_click_db" => round_digits(value.max(DB_ZERO_FLOOR), 1),
        "slow_us" | "kl_slow_us" | "wheel_slow_us" => round_digits(value, 1),
        "slow_pct" | "kl_slow_pct" | "wheel_slow_pct" => round_digits(value, 2),
        "beat_ms"
        | "level_db"
        | "high_notes_db"
        | "pos_frames"
        | "press_min_ms"
        | "press_max_ms"
        | "memory_mb"
        | "loop_first_beat_ms"
        | "loop_first_level_db"
        | "loop_beat_ms"
        | "loop_level_db"
        | "loop_pos_frames"
        | "tempo_high_db"
        | "tempo_moves_ms"
        | "tempo_loop_beat_ms"
        | "kl_beat_ms"
        | "kl_loop_beat_ms"
        | "wheel_pad_ms"
        | "wheel_pad_spread_ms"
        | "wheel_jog_ms"
        | "wheel_jog_spread_ms"
        | "wheel_scratch_ms"
        | "wheel_touches_ms" => round_digits(value, 3),
        "pitch_cents" | "kl_pitch_cents" | "loop_hold_db" => round_digits(value, 4),
        "speed_pct" | "tempo_speed_pct" => round_digits(value, 6),
        _ => round_digits(value, 4),
    }
}

/// Whether `current` got meaningfully worse than `accepted` for `key`.
///
/// Margins avoid tripping on harmless noise while catching real regressions:
/// - `exact_wrong`: 0 (deterministic; any wrong frame is a regression).
/// - `pos_frames`: +0.05 frames (deterministic; absorbs float rounding only).
/// - `*_db` (click, shape, cue attack, noise): +1.0 dB, ignoring shifts when both stay below -120 dB
///   (where 32-bit float rounding dominates and everything is at least 30 dB below the strictest target).
/// - `beat_ms`: +0.01 ms (the precision of `measure::kicks`).
/// - `level_db`: +0.01 dB (10% of the 0.1 dB limit).
/// - `pitch_cents`: +0.001 cents (above 1-second fit noise, well below the 0.0173 c speed limit).
/// - `speed_pct`: +0.0001% (10% of the 0.001% limit).
/// - `press_min_ms` / `press_max_ms`: +0.05 ms away from `START_MS` (5% of the 1 ms consistency target).
/// - `memory_mb`: +0.5 MB (2.5% of the 20 MB limit; ignores minor struct layout tweaks).
/// - `slow_us` / `slow_pct`: +15% relative plus a 5 us (0.10%) floor to absorb OS/clock jitter on the same CPU.
pub fn is_worse(key: &str, accepted: f64, current: f64) -> bool {
    if current.is_nan() {
        return true;
    }
    match key {
        "exact_wrong" | "ten_min_wrong" | "loop_laps_wrong" | "wheel_place_wrong" => current > accepted,
        "pos_frames" | "loop_pos_frames" | "slip_hour_frames" | "nudge_frames" => current > accepted + 0.05,
        "click_db"
        | "shape_db"
        | "cue_attack_db"
        | "noise_db"
        | "false_notes_db"
        | "loop_click_db"
        | "loop_first_shape_db"
        | "loop_shape_db"
        | "tempo_noise_db"
        | "tempo_false_db"
        | "tempo_click_db"
        | "tempo_loop_click_db"
        | "kl_first_kick_db"
        | "kl_switch_db"
        | "kl_loop_clk_db"
        | "wheel_false_db"
        | "wheel_click_db"
        | "jumps_shape_db"
        | "nudge_click_db" => {
            let a = accepted.max(DB_ZERO_FLOOR);
            let c = current.max(DB_ZERO_FLOOR);
            if a <= -120.0 && c <= -120.0 { false } else { c > a + 1.0 }
        }
        "beat_ms" | "loop_first_beat_ms" | "loop_beat_ms" | "tempo_moves_ms" | "tempo_loop_beat_ms"
        | "wheel_touches_ms" | "jumps_ms" | "jumps_level_db" => current > accepted + 0.01,
        "kl_beat_ms" | "kl_loop_beat_ms" | "wheel_scratch_ms" | "jumps_kl_ms" => current > accepted + 0.05,
        "wheel_pad_ms" | "wheel_jog_ms" => current > accepted + 0.25,
        "wheel_pad_spread_ms" | "wheel_jog_spread_ms" => current > accepted + 0.1,
        "level_db" | "high_notes_db" | "loop_first_level_db" | "loop_level_db" | "tempo_high_db" => {
            current > accepted + 0.01
        }
        "loop_hold_db" => current > accepted + 0.002,
        "pitch_cents" => current > accepted + 0.001,
        "kl_pitch_cents" => current > accepted + 0.05,
        "speed_pct" | "tempo_speed_pct" => current > accepted + 0.0001,
        "press_max_ms" => current > accepted + 0.05,
        "press_min_ms" => (current - START_MS).abs() > (accepted - START_MS).abs() + 0.05,
        "memory_mb" => current > accepted + 0.5,
        "slow_us" | "kl_slow_us" | "wheel_slow_us" => current > accepted * 1.15 + 5.0,
        "slow_pct" | "kl_slow_pct" | "wheel_slow_pct" => current > accepted * 1.15 + 0.10,
        _ => current > accepted * 1.05 + 1e-6,
    }
}

/// Reads the processor model name so timing numbers are only compared across the same kind of machine.
pub fn cpu_name() -> String {
    if let Some(name) = linux_cpu_name() {
        return name;
    }
    if let Some(name) = macos_cpu_name() {
        return name;
    }
    format!("{}/{}", std::env::consts::OS, std::env::consts::ARCH)
}

fn linux_cpu_name() -> Option<String> {
    let text = fs::read_to_string("/proc/cpuinfo").ok()?;
    for prefix in ["model name", "Model", "Hardware"] {
        for line in text.lines() {
            if let Some((key, val)) = line.split_once(':')
                && key.trim() == prefix
            {
                let clean = val.trim();
                if !clean.is_empty() {
                    return Some(clean.to_string());
                }
            }
        }
    }
    None
}

fn macos_cpu_name() -> Option<String> {
    if std::env::consts::OS != "macos" {
        return None;
    }
    let output = Command::new("sysctl").args(["-n", "machdep.cpu.brand_string"]).output().ok()?;
    if !output.status.success() {
        return None;
    }
    let name = String::from_utf8(output.stdout).ok()?;
    let clean = name.trim();
    if clean.is_empty() { None } else { Some(clean.to_string()) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn round_trip_sorted_one_per_line() {
        let nonce = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let path = std::env::temp_dir().join(format!("deck-bench-baseline-{nonce}.json"));

        let mut base = Baseline { cpu: Some("Test CPU 3.0GHz".to_string()), values: BTreeMap::new() };
        base.values.insert("slow_us".to_string(), 42.34);
        base.values.insert("beat_ms".to_string(), 0.0044);
        base.values.insert("click_db".to_string(), -114.26);

        base.save(&path).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        let loaded = Baseline::load(&path).unwrap();
        let _ = fs::remove_file(&path);

        assert_eq!(loaded.cpu.as_deref(), Some("Test CPU 3.0GHz"));
        assert_eq!(loaded.values.get("beat_ms"), Some(&0.004));
        assert_eq!(loaded.values.get("click_db"), Some(&-114.3));
        assert_eq!(loaded.values.get("slow_us"), Some(&42.3));

        // Sorted alphabetically, flat, one key per line.
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines[0], "{");
        assert!(lines[1].contains("\"beat_ms\""));
        assert!(lines[2].contains("\"click_db\""));
        assert!(lines[3].contains("\"cpu\""));
        assert!(lines[4].contains("\"slow_us\""));
        assert_eq!(lines[5], "}");
    }

    #[test]
    fn margins_and_cpu_gating() {
        let mut base = Baseline { cpu: Some("CPU A".to_string()), values: BTreeMap::new() };
        base.values.insert("click_db".to_string(), -100.0);
        base.values.insert("noise_db".to_string(), -135.0);
        base.values.insert("slow_us".to_string(), 40.0);
        base.values.insert("exact_wrong".to_string(), 0.0);

        // Non-time metric compares even across CPUs.
        assert_eq!(base.compare("click_db", -99.5, false, "CPU B"), Comparison::Ok);
        assert_eq!(base.compare("click_db", -98.5, false, "CPU B"), Comparison::Worse);

        // Deep quantization floor shifts below -120 dB are ignored.
        assert_eq!(base.compare("noise_db", -125.0, false, "CPU A"), Comparison::Ok);
        assert_eq!(base.compare("noise_db", -115.0, false, "CPU A"), Comparison::Worse);

        // Exact frames have zero margin.
        assert_eq!(base.compare("exact_wrong", 1.0, false, "CPU A"), Comparison::Worse);

        // Time metrics only compare when CPU matches.
        assert_eq!(base.compare("slow_us", 100.0, true, "CPU B"), Comparison::DifferentCpu);
        assert_eq!(base.compare("slow_us", 48.0, true, "CPU A"), Comparison::Ok);
        assert_eq!(base.compare("slow_us", 55.0, true, "CPU A"), Comparison::Worse);
    }

    #[test]
    fn cpu_name_is_non_empty() {
        assert!(!cpu_name().trim().is_empty());
    }
}
