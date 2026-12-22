use super::{Blend, DRAWING, HARD, Music, RATE, SECOND, SIDE, WINNER, stereo};
use std::path::Path;

// K weighting at 44.1 kHz. Average 400 ms blocks starting every 100 ms as in BS.1770.
fn loudness(samples: &[f32]) -> f64 {
    let mut y: Vec<_> = samples.iter().map(|&x| f64::from(x)).collect();
    for [b0, b1, b2, a1, a2] in [
        [1.53084123005, -2.65097999515, 1.16907907992, -1.66365511326, 0.71259542807],
        [1.0, -2.0, 1.0, -1.98916967363, 0.98919903579],
    ] {
        let (mut u, mut v) = (0.0, 0.0);
        for x in &mut y {
            let out = b0 * *x + u;
            u = b1 * *x - a1 * out + v;
            v = b2 * *x - a2 * out;
            *x = out;
        }
    }
    let blocks: Vec<_> =
        y.windows(17640).step_by(4410).map(|w| w.iter().map(|x| x * x).sum::<f64>() / w.len() as f64).collect();
    let mean = blocks.iter().sum::<f64>() / blocks.len() as f64;
    // Our clips have no quiet sections to exclude from the average.
    assert!(blocks.iter().all(|&power| power > mean * 0.1));
    mean.sqrt()
}

fn excerpt(song: &Music, blend: Option<Blend>, late: usize) -> Vec<f32> {
    let length = song.beat.round() as usize;
    let start = song.start;
    let mut y = song.samples[start - SIDE..start + 6 * length + SIDE].to_vec();
    if let Some(blend) = blend {
        for lap in 1..=6 {
            let delay = if lap == 1 { late } else { 0 };
            let new = start + delay;
            let old = new + length;
            let joined =
                blend.apply(&song.samples[old - SIDE..old + SIDE], &song.samples[new - SIDE..new + SIDE], delay != 0);
            let at = lap * length + delay;
            y[at..at + 2 * SIDE].copy_from_slice(&joined);
            if lap < 6 {
                y[at + 2 * SIDE..(lap + 1) * length].copy_from_slice(&song.samples[new + SIDE..start + length - SIDE]);
            }
        }
    }
    for i in 0..441 {
        let scale = i as f32 / 441.0;
        y[i] *= scale;
        let last = y.len() - 1 - i;
        y[last] *= scale;
    }
    y
}

pub fn write(folder: &Path, music: &[Music]) -> std::io::Result<()> {
    std::fs::create_dir_all(folder)?;
    for song in &music[..7] {
        for (case, late) in [("lap", 0), ("late", 2646)] {
            for (name, blend) in [
                ("winner", Some(WINNER)),
                ("second", Some(SECOND)),
                ("drawing", Some(DRAWING)),
                ("hard", Some(HARD)),
                ("straight", None),
            ] {
                let mut y = excerpt(song, blend, late);
                let scale = (0.05 / loudness(&y)) as f32;
                for x in &mut y {
                    *x *= scale;
                }
                assert!(y.iter().all(|x| x.abs() < 1.0));
                let path = folder.join(format!("{}-{case}-{name}.wav", song.name));
                deck_bench::run::save(&stereo(&y), RATE as u32, &path)?;
            }
        }
    }
    Ok(())
}

#[test]
fn only_the_first_return_waits_for_a_late_press() {
    let n = 22050;
    let song = Music { name: "test", samples: (0..8 * n).map(|i| i as f32).collect(), start: n, beat: n as f64 };
    let late = super::frames(60);
    let y = excerpt(&song, Some(WINNER), late);
    let first = SIDE + n;
    assert_eq!(y[first + late - 1], song.samples[2 * n + late - 1]);
    let after = late + super::frames(WINNER.ms);
    assert_eq!(y[first + after], song.samples[n + after]);
    for lap in 2..=6 {
        assert_eq!(y[SIDE + lap * n], song.samples[n]);
    }
}
