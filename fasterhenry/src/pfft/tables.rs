//! The projection weights as two sparse tables: by filament, and by grid
//! point (the transpose).
//!
//! Both are what a serial pass over the filaments would write, at any pool
//! size. The filament table is filled in place, each filament owning its
//! rows. For the transpose, the grid points are cut into contiguous ranges,
//! one per worker, each owning the output of its points; a worker walks all
//! filaments in order and takes the entries that fall in its range. A
//! filament's entries ascend by grid point, so those are one run of them,
//! found by bisection.

use rayon::prelude::*;

use super::grid::{Grid, Projection};

/// Entries grouped into rows: row `r` is `offsets[r]..offsets[r + 1]` of
/// `columns` and `weights`.
pub(super) struct Table {
    pub(super) offsets: Vec<usize>,
    pub(super) columns: Vec<u32>,
    pub(super) weights: Vec<f64>,
}

/// The weights per filament, each row ascending by grid point.
pub(super) fn by_filament(grid: &Grid, projections: Vec<Projection>) -> Table {
    let mut offsets = Vec::with_capacity(projections.len() + 1);
    offsets.push(0);
    let mut entries = 0;
    offsets.extend(projections.iter().map(|p| {
        entries += p.entries.len();
        entries
    }));
    let mut columns = vec![0u32; entries];
    let mut weights = vec![0.0; entries];
    // Consuming the projections frees each one on the worker that read it.
    projections
        .into_par_iter()
        .zip(split_at_offsets(&mut columns, &offsets))
        .zip(split_at_offsets(&mut weights, &offsets))
        .for_each(|((p, columns), weights)| {
            for ((&(point, w), column), weight) in p.entries.iter().zip(columns).zip(weights) {
                *column = grid.index(point.map(|c| c as usize)) as u32;
                *weight = w;
            }
        });
    Table {
        offsets,
        columns,
        weights,
    }
}

/// The transpose of `table`, whose rows ascend strictly by column: the
/// weights per grid point, each row ascending by filament.
pub(super) fn by_point(table: &Table, points: usize) -> Table {
    let workers = rayon::current_num_threads();
    let mut offsets = vec![0usize; points + 1];
    // Entries per point, one position late, then their running sum.
    let width = points.div_ceil(workers).max(1);
    offsets[1..]
        .par_chunks_mut(width)
        .enumerate()
        .for_each(|(chunk, counts)| {
            let first = chunk * width;
            for_each_run(table, first..first + counts.len(), |_, run| {
                for &point in &table.columns[run] {
                    counts[point as usize - first] += 1;
                }
            });
        });
    for point in 0..points {
        offsets[point + 1] += offsets[point];
    }

    // Ranges of points holding about the same number of entries.
    let entries = table.columns.len();
    let cuts: Vec<usize> = (0..=workers)
        .map(|k| match k {
            0 => 0,
            k if k == workers => points,
            k => offsets.partition_point(|&o| o < entries * k / workers),
        })
        .collect();
    let bounds: Vec<usize> = cuts.iter().map(|&point| offsets[point]).collect();
    let mut columns = vec![0u32; entries];
    let mut weights = vec![0.0; entries];
    // Each point's offset serves as its write position, and so ends up at
    // the offset of the next point.
    split_at_offsets(&mut offsets[..points], &cuts)
        .into_par_iter()
        .zip(split_at_offsets(&mut columns, &bounds))
        .zip(split_at_offsets(&mut weights, &bounds))
        .enumerate()
        .for_each(|(k, ((next, columns), weights))| {
            let (first, base) = (cuts[k], bounds[k]);
            for_each_run(table, first..cuts[k + 1], |filament, run| {
                for (&point, &w) in table.columns[run.clone()].iter().zip(&table.weights[run]) {
                    let at = &mut next[point as usize - first];
                    columns[*at - base] = filament as u32;
                    weights[*at - base] = w;
                    *at += 1;
                }
            });
        });
    offsets.copy_within(..points, 1);
    offsets[0] = 0;
    Table {
        offsets,
        columns,
        weights,
    }
}

/// Calls `visit(row, run)` for every row of `table`, in order, with a
/// nonempty run of entries whose columns lie in `range`.
fn for_each_run(
    table: &Table,
    range: std::ops::Range<usize>,
    mut visit: impl FnMut(usize, std::ops::Range<usize>),
) {
    for (row, ends) in table.offsets.windows(2).enumerate() {
        let columns = &table.columns[ends[0]..ends[1]];
        let (Some(&low), Some(&high)) = (columns.first(), columns.last()) else {
            continue;
        };
        if low as usize >= range.end || (high as usize) < range.start {
            continue;
        }
        let start = columns.partition_point(|&c| (c as usize) < range.start);
        let end = columns.partition_point(|&c| (c as usize) < range.end);
        if start < end {
            visit(row, ends[0] + start..ends[0] + end);
        }
    }
}

/// Splits `values` at the ascending `offsets`, which run from 0 to its
/// length.
fn split_at_offsets<'a, T>(mut values: &'a mut [T], offsets: &[usize]) -> Vec<&'a mut [T]> {
    offsets
        .windows(2)
        .map(|ends| {
            let (head, tail) = std::mem::take(&mut values).split_at_mut(ends[1] - ends[0]);
            values = tail;
            head
        })
        .collect()
}
