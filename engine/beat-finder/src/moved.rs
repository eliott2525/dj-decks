//! Is it the same rhythm on the same grid, from the first beat to the last?
//!
//! A piece that is cut out moves all beats after it, and people who play without a click change their tempo all the time.
//! Then no grid fits the whole track. So we cut the track into blocks of 16 beats, and compare the rhythm of each block
//! with the usual rhythm of the track.

use crate::grid::{Line, Starts};

/// A beat has this many places.
const PLACES: usize = 32;
/// Beats in a block.
const BLOCK: usize = 16;
/// A block with the usual rhythm is more like it than this, from -1 to 1. Most are above 0.7.
const ALIKE: f64 = 0.4;
/// When the blocks in a row that aren't alike miss this much together, that is a doubt. The worst of 664 right
/// grids had 0.8.
const STRANGE: f64 = 0.9;
/// The rhythm has moved when the last blocks, or the first ones, fit this much better at another place, all together.
/// Right grids stay below 1.5. Parts with only a bass or hats between the beats are the ones that come close.
const MOVED: f64 = 2.0;
/// The shortest part that can move, in blocks.
const SHORTEST: usize = 3;

type Rhythm = [f64; PLACES];

struct Block {
    /// How loud its drums are, compared with a usual block. At most 1.
    loud: f64,
    /// How much it is like the usual rhythm, for each number of places that it may have moved.
    alike: Rhythm,
}

/// How much speaks against one grid for the whole track. At 1, that is a doubt.
pub fn doubt(bands: &[Starts], line: Line) -> f64 {
    let blocks = blocks(bands, line);
    strange(&blocks) / STRANGE + moved(&blocks) / MOVED
}

fn blocks(bands: &[Starts], line: Line) -> Vec<Block> {
    let steps = bands.first().map_or(0, Starts::steps);
    let count = (((steps as f64 - line.first) / line.gap).max(0.0) as usize / BLOCK).max(1);
    // One list for each band, with the rhythm of each block. Every band counts the same, or the loudest one would decide.
    let rhythms: Vec<Vec<Rhythm>> = bands
        .iter()
        .map(|band| {
            let mut all: Vec<Rhythm> = (0..count).map(|block| rhythm(band, line, block * BLOCK)).collect();
            let power = all.iter().flatten().map(|x| x * x).sum::<f64>() / count as f64;
            all.iter_mut().flatten().for_each(|x| *x /= power.sqrt().max(1e-12));
            all
        })
        .collect();
    let mut blocks = compare(&rhythms, &(0..count).collect::<Vec<_>>());
    // After a cut in the middle, the usual rhythm is a mix of two places. So we take it again from the better half of the
    // blocks, and once more.
    for _ in 0..2 {
        let fits = |i: usize| blocks[i].alike[0] * blocks[i].loud;
        let mut best: Vec<usize> = (0..count).collect();
        best.sort_by(|a, b| fits(*b).total_cmp(&fits(*a)));
        best.truncate(count.div_ceil(2));
        blocks = compare(&rhythms, &best);
    }
    blocks
}

/// How strongly drums start at each place of a beat, for 16 beats together. The average is 0.
fn rhythm(band: &Starts, line: Line, first: usize) -> Rhythm {
    let step = line.gap / PLACES as f64;
    let mut sum = [0.0; PLACES];
    for beat in first..first + BLOCK {
        for (i, to) in sum.iter_mut().enumerate() {
            let from = line.at(beat) + (i as f64 - 0.5) * step;
            *to += f64::from(band.strongest(from, from + step));
        }
    }
    let average = sum.iter().sum::<f64>() / PLACES as f64;
    sum.map(|x| x - average)
}

/// Compares every block with these blocks together.
fn compare(rhythms: &[Vec<Rhythm>], usual: &[usize]) -> Vec<Block> {
    let size = |list: &[Rhythm]| list.iter().flatten().map(|x| x * x).sum::<f64>().sqrt().max(1e-9);
    let usual: Vec<Rhythm> = rhythms
        .iter()
        .map(|band| std::array::from_fn(|i| usual.iter().map(|block| band[*block][i]).sum::<f64>()))
        .collect();
    let count = rhythms.first().map_or(0, Vec::len);
    let blocks: Vec<Vec<Rhythm>> = (0..count).map(|i| rhythms.iter().map(|band| band[i]).collect()).collect();
    let mut sizes: Vec<f64> = blocks.iter().map(|b| size(b)).collect();
    let alike = |block: &[Rhythm], by: usize| {
        let one = |(b, u): (&Rhythm, &Rhythm)| (0..PLACES).map(|i| b[(i + by) % PLACES] * u[i]).sum::<f64>();
        block.iter().zip(&usual).map(one).sum::<f64>() / size(block) / size(&usual)
    };
    let alike: Vec<Rhythm> = blocks.iter().map(|b| std::array::from_fn(|by| alike(b, by))).collect();
    let loud = sizes.clone();
    sizes.sort_by(f64::total_cmp);
    let middle = sizes.get(count / 2).copied().unwrap_or(1.0);
    loud.iter().zip(alike).map(|(size, alike)| Block { loud: (size / middle).min(1.0), alike }).collect()
}

/// How much the blocks in the worst part of the track miss, all together.
fn strange(blocks: &[Block]) -> f64 {
    let (mut worst, mut sum) = (0.0_f64, 0.0_f64);
    for block in blocks {
        sum = (sum + (ALIKE - block.alike[0]) * block.loud).max(0.0);
        worst = worst.max(sum);
    }
    worst
}

/// How much better the blocks up to one end of the track fit at another place than on the grid, all together.
fn moved(blocks: &[Block]) -> f64 {
    fn from_here<'a>(blocks: impl Iterator<Item = &'a Block>) -> f64 {
        let mut sums = [0.0; PLACES];
        let mut most = 0.0_f64;
        for (i, block) in blocks.enumerate() {
            for (sum, alike) in sums.iter_mut().zip(block.alike) {
                *sum += (alike - block.alike[0]) * block.loud;
            }
            // The two places beside the grid are still the grid.
            if i + 1 >= SHORTEST {
                most = sums[2..PLACES - 1].iter().fold(most, |a, b| a.max(*b));
            }
        }
        most
    }
    from_here(blocks.iter()).max(from_here(blocks.iter().rev()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const BEAT: usize = 500;

    /// A kick on each beat, and something softer after a quarter of it. `cut` takes out these steps.
    fn drums(cut: std::ops::Range<usize>) -> Starts {
        let mut sound = vec![0.0; 300 * BEAT];
        for beat in 0..300 {
            for (at, loud) in [(0, 1.0), (BEAT / 4, 0.5)] {
                sound[beat * BEAT + at..][..50].fill(loud);
            }
        }
        sound.drain(cut);
        Starts::of(&sound)
    }

    #[test]
    fn a_piece_that_is_cut_out_is_a_doubt() {
        let line = Line { first: 0.0, gap: BEAT as f64 };
        let whole = doubt(&[drums(0..0)], line);
        assert!(whole < 0.1, "{whole}");
        // Half a beat, and a quarter. Four whole beats change nothing.
        for (steps, moves) in [(BEAT / 2, true), (BEAT / 4, true), (4 * BEAT, false)] {
            let cut = doubt(&[drums(100_250..100_250 + steps)], line);
            assert_eq!(cut > 1.0, moves, "{steps} steps: {cut}");
        }
    }
}
