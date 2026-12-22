use super::RATE;
use std::f64::consts::TAU;
use std::path::Path;

pub struct Music {
    pub name: &'static str,
    pub samples: Vec<f32>,
    pub start: usize,
    pub beat: f64,
}

fn sound(seconds: f64, mut f: impl FnMut(f64) -> f64) -> Vec<f32> {
    (0..(seconds * RATE).round() as usize).map(|i| f(i as f64 / RATE) as f32).collect()
}

// The drawing reuses the same hat and clap on every beat. Fix their noise for repeatable comparisons.
fn noise() -> impl FnMut() -> f64 {
    let mut seed = 41_u32;
    move || {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        f64::from(seed) * (2.0 / 4294967296.0) - 1.0
    }
}

fn drawing() -> Music {
    let beat = RATE * 60.0 / 124.0;
    let mut samples = vec![0.0; (128.0 * beat).round() as usize];
    let mut add = |note: &[f32], step, gain: f64| {
        let start = (f64::from(step) * beat / 4.0).round() as usize;
        for (x, y) in samples[start..].iter_mut().zip(note) {
            *x = (f64::from(*x) + f64::from(*y) * gain) as f32;
        }
    };
    let mut random = noise();
    let kick = sound(0.3, |t| {
        (TAU * (48.0 * t + 5.2 * (1.0 - (-32.0 * t).exp()))).sin() * (-11.0 * t).exp() * ((0.3 - t) * 40.0).min(1.0)
    });
    let hat = sound(0.06, |t| random() * (-70.0 * t).exp());
    let clap = sound(0.16, |t| random() * (-26.0 * t).exp());
    let tone = |hz: f64, seconds, fall: f64, parts| {
        sound(seconds, |t| {
            let v = (1..=parts).map(|n| (TAU * hz * f64::from(n) * t).sin() / f64::from(n * n)).sum::<f64>();
            v * (-t * fall).exp() * (t * 300.0).min((seconds - t) * 60.0).min(1.0)
        })
    };
    let chords = [[220.0, 261.63, 329.63, 392.0], [174.61, 220.0, 261.63, 329.63]]
        .map(|chord| chord.map(|hz| tone(hz, 0.42, 5.0, 5)));
    let bass = tone(55.0, 0.2, 7.0, 4);
    let lead = [659.26, 783.99, 587.33, 523.25].map(|hz| tone(hz, 0.5, 4.0, 3));
    for bar in 0..32 {
        let quiet = (16..20).contains(&bar);
        for i in 0..16 {
            let at = bar * 16 + i;
            if i % 4 == 0 && !quiet {
                add(&kick, at, 0.62);
            }
            if i % 4 == 2 {
                add(&hat, at, 0.16);
            }
            if i % 8 == 4 && bar >= 4 {
                add(&clap, at, 0.13);
            }
            if [2, 3, 6, 10, 11, 14].contains(&i) && bar >= 8 && !quiet {
                add(&bass, at, 0.22);
            }
            if [3, 6, 11, 14].contains(&i) {
                for note in &chords[(bar as usize % 4) / 2] {
                    add(note, at, 0.085);
                }
            }
        }
        for (n, i) in [0, 5, 8, 13].into_iter().enumerate() {
            add(&lead[(n + bar as usize) % 4], bar * 16 + i, 0.1);
        }
    }
    Music { name: "drawing", samples, start: (36.0 * beat).round() as usize, beat }
}

pub fn tracks(folder: Option<&Path>) -> std::io::Result<Vec<Music>> {
    let mut music = vec![drawing()];
    let sine = |cycles: f64| (TAU * cycles).sin();
    let pad = |t| (sine(164.81 * t) + sine(246.94 * t) + sine(329.9 * t) + sine(330.7 * t)) * 0.2;
    let voice = |t| {
        let cycles = 190.0 * t + 1.7 * t * t + 0.13 * sine(5.1 * t);
        (sine(cycles) + 0.4 * sine(3.0 * cycles) + 0.3 * sine(5.0 * cycles) + 0.1 * sine(11.0 * cycles)) * 0.42
    };
    let drum = |t: f64| {
        let age = t % 0.5;
        sine(51.0 * age + 4.0 * (1.0 - (-40.0 * age).exp())) * (-4.5 * age).exp() * ((0.5 - age) * 60.0).min(1.0)
    };
    let mut random = noise();
    for (name, samples) in [
        ("bass", sound(12.0, |t| 0.75 * sine(55.0 * t + 0.25))),
        ("pad", sound(12.0, pad)),
        ("voice", sound(12.0, voice)),
        ("kick", sound(12.0, drum)),
        (
            "mix",
            sound(12.0, |t| {
                let duck = 1.0 - 0.95 * (-9.0 * (t % 0.5)).exp();
                let hat = random() * (-75.0 * (t % 0.25)).exp();
                0.58 * drum(t) + 0.11 * hat + duck * (0.21 * pad(t) + 0.19 * voice(t) + 0.31 * sine(55.0 * t))
            }),
        ),
        ("break", sound(12.0, |t| 0.025 * pad(t) * (0.65 + 0.35 * sine(0.35 * t)) + 0.006 * sine(987.77 * t))),
    ] {
        music.push(Music { name, samples, start: (2.0 * RATE) as usize, beat: RATE / 2.0 });
    }
    if let Some(folder) = folder {
        for (name, bpm, seconds) in [("funk", 105.0, 11.506), ("electronica", 150.0, 41.223), ("edm", 128.0, 45.022)] {
            let bytes = std::fs::read(folder.join(format!("{name}.f32")))?;
            let (words, tail) = bytes.as_chunks::<4>();
            let samples: Vec<_> = words.iter().map(|&b| f32::from_le_bytes(b)).collect();
            let beat = 60.0 * RATE / bpm;
            let start = (seconds * RATE).round() as usize;
            if !tail.is_empty()
                || samples.len() < start + (16.0 * beat).ceil() as usize + super::frames(300)
                || samples.iter().any(|x| !x.is_finite())
            {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    format!("Expected the full {name}.f32 recording in mono, 44100 Hz"),
                ));
            }
            music.push(Music { name, samples, start, beat });
        }
    }
    Ok(music)
}
