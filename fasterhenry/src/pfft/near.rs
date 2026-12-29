//! Near-field pairs and their precorrection.
//!
//! A pair of filaments is *near* when a lower bound on the distance between
//! their volumes (the separating-axis gap of
//! [`neumann::separation`](crate::inductance::neumann::separation)) is below
//! the near-field radius. For those pairs the grid's approximation of the
//! partial inductance is inaccurate, so the operator stores
//!
//! ```text
//! Cᵢⱼ = L̃ᵢⱼ(exact kernel) − Lᵢⱼ(grid)
//! ```
//!
//! and adds `Σⱼ Cᵢⱼ xⱼ` to the far-field result: the grid contribution of a
//! near pair cancels to rounding error and the exact value takes its place.

use nalgebra::Vector3;
use rayon::prelude::*;
use wide::f64x4;

use super::grid::Projection;
use crate::filament::Filament;
use crate::inductance::neumann::{separation, Bar};
use crate::inductance::{evaluate, KernelError, MU0_OVER_4PI, ORTHOGONAL_COS};

/// Axis-aligned bounding box of a filament's volume.
fn bounds(bar: &Bar) -> (Vector3<f64>, Vector3<f64>) {
    let mut reach = Vector3::zeros();
    for k in 0..3 {
        reach += bar.axes[k].abs() * bar.half[k];
    }
    (bar.centre - reach, bar.centre + reach)
}

/// For each filament `i`, the non-orthogonal filaments `j ≥ i` (including `i`
/// itself) within `radius` of it, ascending.
pub(crate) fn near_pairs(filaments: &[Filament], radius: f64) -> Vec<Vec<u32>> {
    let n = filaments.len();
    if n == 0 {
        return Vec::new();
    }
    let bars: Vec<Bar> = filaments.iter().map(Bar::new).collect();
    let boxes: Vec<_> = bars.iter().map(bounds).collect();
    let mut lo = boxes[0].0;
    let mut hi = boxes[0].1;
    for (a, b) in &boxes {
        lo = lo.inf(a);
        hi = hi.sup(b);
    }
    // Uniform bins about the radius in size, coarsened if that would make
    // far more bins than filaments.
    let extent = hi - lo;
    let mut size = radius.max(extent.max() * 1e-9).max(f64::MIN_POSITIVE);
    let bin_dims = |size: f64| extent.map(|e| (e / size).floor() as usize + 1);
    while bin_dims(size).iter().product::<usize>() > 8 * n + 64 {
        size *= 1.5;
    }
    let dims = bin_dims(size);
    let cell = |x: f64, axis: usize| {
        (((x - lo[axis]) / size).floor().max(0.0) as usize).min(dims[axis] - 1)
    };
    let range = |a: &Vector3<f64>, b: &Vector3<f64>| {
        let first = [cell(a.x, 0), cell(a.y, 1), cell(a.z, 2)];
        let last = [cell(b.x, 0), cell(b.y, 1), cell(b.z, 2)];
        (first, last)
    };
    let mut bins: Vec<Vec<u32>> = vec![Vec::new(); dims.iter().product()];
    for (index, (a, b)) in boxes.iter().enumerate() {
        let (first, last) = range(a, b);
        for i in first[0]..=last[0] {
            for j in first[1]..=last[1] {
                for k in first[2]..=last[2] {
                    bins[(i * dims[1] + j) * dims[2] + k].push(index as u32);
                }
            }
        }
    }
    let grow = Vector3::repeat(radius);
    (0..n)
        .into_par_iter()
        .map(|index| {
            let direction = bars[index].axes[0];
            let (a, b) = &boxes[index];
            let (first, last) = range(&(a - grow), &(b + grow));
            let mut found = Vec::new();
            for i in first[0]..=last[0] {
                for j in first[1]..=last[1] {
                    for k in first[2]..=last[2] {
                        found.extend(
                            bins[(i * dims[1] + j) * dims[2] + k]
                                .iter()
                                .copied()
                                .filter(|&other| {
                                    let other = other as usize;
                                    other == index
                                        || (other > index
                                            && direction.dot(&bars[other].axes[0]).abs()
                                                >= ORTHOGONAL_COS)
                                }),
                        );
                    }
                }
            }
            found.sort_unstable();
            found.dedup();
            found.retain(|&other| {
                let other = other as usize;
                other == index || separation(&bars[index], &bars[other]) < radius
            });
            found
        })
        .collect()
}

/// The grid kernel `1/|r_g − r_h|` for an integer offset, with the
/// singular self term set to zero (it only ever enters near pairs, whose
/// grid contribution the precorrection removes).
pub(crate) fn grid_kernel(offset: [i64; 3], spacing: f64) -> f64 {
    let r2 = (offset[0] * offset[0] + offset[1] * offset[1] + offset[2] * offset[2]) as f64;
    if r2 == 0.0 {
        0.0
    } else {
        1.0 / (spacing * r2.sqrt())
    }
}

/// Near-field correction matrix in compressed sparse rows, both triangles.
#[derive(Clone, Debug, Default)]
pub(crate) struct NearField {
    pub(crate) offsets: Vec<usize>,
    pub(crate) columns: Vec<u32>,
    pub(crate) values: Vec<f64>,
}

/// [`grid_kernel`] tabulated over the integer offsets `|dₐ| ≤ reachₐ`,
/// `z` fastest, so that a run of offsets along `z` is a contiguous slice.
struct KernelTable {
    reach: [usize; 3],
    dims: [usize; 3],
    values: Vec<f64>,
}

impl KernelTable {
    fn new(reach: [usize; 3], spacing: f64) -> Self {
        let dims = reach.map(|r| 2 * r + 1);
        let mut values = vec![0.0; dims.iter().product()];
        values
            .par_chunks_mut(dims[1] * dims[2])
            .enumerate()
            .for_each(|(x, plane)| {
                let dx = x as i64 - reach[0] as i64;
                for (rest, value) in plane.iter_mut().enumerate() {
                    let dy = (rest / dims[2]) as i64 - reach[1] as i64;
                    let dz = (rest % dims[2]) as i64 - reach[2] as i64;
                    *value = grid_kernel([dx, dy, dz], spacing);
                }
            });
        Self {
            reach,
            dims,
            values,
        }
    }

    /// Index of offset `d`, which must be within reach.
    fn index(&self, d: [i64; 3]) -> usize {
        let at = |a: usize| (d[a] + self.reach[a] as i64) as usize;
        (at(0) * self.dims[1] + at(1)) * self.dims[2] + at(2)
    }
}

/// `row[k] += wg * kernel[k]` for every `k`, four lanes at a time (`wg4` is
/// `wg` broadcast, passed in rather than recomputed per call since callers
/// invoke this once per box row -- `by` times per source point).
///
/// # Panics
///
/// If `row.len() != kernel.len()`.
#[inline]
fn axpy(row: &mut [f64], kernel: &[f64], wg: f64, wg4: f64x4) {
    assert_eq!(row.len(), kernel.len());
    let mut k_chunks = kernel.chunks_exact(4);
    let mut r_chunks = row.chunks_exact_mut(4);
    while let (Some(kc), Some(rc)) = (k_chunks.next(), r_chunks.next()) {
        let k4 = f64x4::new(kc.try_into().unwrap());
        let r4 = f64x4::new((&*rc).try_into().unwrap());
        rc.copy_from_slice(&wg4.mul_add(k4, r4).to_array());
    }
    for (value, &k) in r_chunks
        .into_remainder()
        .iter_mut()
        .zip(k_chunks.remainder())
    {
        *value += wg * k;
    }
}

/// Inclusive grid coordinate bounds `(lo, hi)` of a partner projection box.
type GridBox = ([usize; 3], [usize; 3]);

/// Inclusive grid box spanned by the projections of `partners`.
fn partner_box(partners: &[u32], projections: &[Projection]) -> GridBox {
    let mut lo = [usize::MAX; 3];
    let mut hi = [0usize; 3];
    for &j in partners {
        let p = &projections[j as usize];
        for axis in 0..3 {
            lo[axis] = lo[axis].min(p.lo[axis]);
            hi[axis] = hi[axis].max(p.hi[axis]);
        }
    }
    (lo, hi)
}

/// Each row's partner projection box `(lo, hi)` (unused for empty rows) and the
/// [`KernelTable`] sized to cover every grid offset between a filament's
/// projection and its partners' box.
fn partner_boxes_and_table(
    projections: &[Projection],
    pairs: &[Vec<u32>],
    spacing: f64,
) -> (Vec<GridBox>, KernelTable) {
    let boxes: Vec<GridBox> = pairs
        .par_iter()
        .map(|partners| {
            if partners.is_empty() {
                ([0; 3], [0; 3])
            } else {
                partner_box(partners, projections)
            }
        })
        .collect();
    // Every grid offset the precorrection evaluates lies between a point of
    // a filament's projection and a point of its partners' box.
    let reach = boxes
        .par_iter()
        .enumerate()
        .filter(|&(i, _)| !pairs[i].is_empty())
        .map(|(i, &(lo, hi))| {
            let own = &projections[i];
            [0, 1, 2].map(|a| (hi[a] - own.lo[a].min(hi[a])).max(own.hi[a] - lo[a].min(own.hi[a])))
        })
        .reduce(|| [0; 3], |a, b| [0, 1, 2].map(|k| a[k].max(b[k])));
    let table = KernelTable::new(reach, spacing);
    (boxes, table)
}

/// Largest entrywise deviation from a rank-1 product, relative to the
/// largest weight, at which a projection counts as separable. The projection
/// quadrature leaves rounding residuals of up to about `6e-15` on
/// axis-aligned filaments; a tilted filament misses by many orders of
/// magnitude more.
const SEPARABLE_TOLERANCE: f64 = 1e-13;

/// The 1-D factors of a separable projection:
/// `W(lo + [i, j, k]) = x[i] · y[j] · z[k]` over the box `[lo, hi]`.
struct Factors {
    x: Vec<f64>,
    y: Vec<f64>,
    z: Vec<f64>,
}

impl Factors {
    /// The factors of `projection`, if its entries fill its bounding box and
    /// are a rank-1 outer product to within [`SEPARABLE_TOLERANCE`]. That is
    /// the case for a filament whose length and cross-section axes are all
    /// Cartesian axes.
    fn of(projection: &Projection) -> Option<Self> {
        let Projection { entries, lo, hi } = projection;
        if entries.is_empty() {
            return None;
        }
        let [nx, ny, nz] = [0, 1, 2].map(|a| hi[a] - lo[a] + 1);
        // Sorted and duplicate-free inside the box, so a full count means
        // entry `(i, j, k)` of the box is at `(i ny + j) nz + k`.
        if entries.len() != nx * ny * nz {
            return None;
        }
        let at = |i: usize, j: usize, k: usize| entries[(i * ny + j) * nz + k].1;
        let (pivot, peak) = entries
            .iter()
            .map(|&(_, w)| w)
            .enumerate()
            .max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))?;
        if peak == 0.0 {
            return None;
        }
        // The three lines through the largest weight.
        let (pi, pj, pk) = (pivot / (ny * nz), pivot / nz % ny, pivot % nz);
        let x: Vec<f64> = (0..nx).map(|i| at(i, pj, pk)).collect();
        let y: Vec<f64> = (0..ny).map(|j| at(pi, j, pk) / peak).collect();
        let z: Vec<f64> = (0..nz).map(|k| at(pi, pj, k) / peak).collect();
        let bound = SEPARABLE_TOLERANCE * peak.abs();
        let rank_one = entries.iter().enumerate().all(|(index, &(_, w))| {
            let (i, j, k) = (index / (ny * nz), index / nz % ny, index % nz);
            (w - x[i] * y[j] * z[k]).abs() <= bound
        });
        rank_one.then_some(Self { x, y, z })
    }
}

/// [`Factors::of`] every projection.
fn factorize(projections: &[Projection]) -> Vec<Option<Factors>> {
    projections.par_iter().map(Factors::of).collect()
}

/// Work arrays of [`grid_interactions`], reused from row to row by each
/// worker.
#[derive(Default)]
struct Scratch {
    /// The kernel contracted with the source's `z` weights.
    t1: Vec<f64>,
    /// `t1` contracted with the source's `y` weights.
    t2: Vec<f64>,
    /// The potential of the source over the partner box.
    psi: Vec<f64>,
}

/// Computes the precorrected near-field matrix.
pub(crate) fn precorrect(
    filaments: &[Filament],
    spacing: f64,
    projections: &[Projection],
    near: &[Vec<u32>],
) -> Result<NearField, KernelError> {
    let n = filaments.len();
    let (boxes, table) = partner_boxes_and_table(projections, near, spacing);
    let factors = factorize(projections);

    let upper: Vec<Vec<(u32, f64)>> = (0..n)
        .into_par_iter()
        .map_init(Scratch::default, |scratch, i| {
            row(
                i,
                filaments,
                projections,
                &factors,
                &near[i],
                boxes[i],
                &table,
                scratch,
            )
        })
        .collect::<Result<_, _>>()?;
    // Mirror the upper triangle into full rows.
    let mut counts = vec![0usize; n];
    for (i, entries) in upper.iter().enumerate() {
        for &(j, _) in entries {
            counts[i] += 1;
            if j as usize != i {
                counts[j as usize] += 1;
            }
        }
    }
    let mut offsets = Vec::with_capacity(n + 1);
    offsets.push(0);
    for count in &counts {
        offsets.push(offsets.last().unwrap() + count);
    }
    let total = *offsets.last().unwrap();
    let mut columns = vec![0u32; total];
    let mut values = vec![0.0; total];
    let mut fill = offsets[..n].to_vec();
    for (i, entries) in upper.iter().enumerate() {
        for &(j, value) in entries {
            let j = j as usize;
            columns[fill[i]] = j as u32;
            values[fill[i]] = value;
            fill[i] += 1;
            if j != i {
                columns[fill[j]] = i as u32;
                values[fill[j]] = value;
                fill[j] += 1;
            }
        }
    }
    Ok(NearField {
        offsets,
        columns,
        values,
    })
}

/// Correction entries `(j, Cᵢⱼ)` of row `i` for its near partners `j ≥ i`.
#[allow(clippy::too_many_arguments)]
fn row(
    i: usize,
    filaments: &[Filament],
    projections: &[Projection],
    factors: &[Option<Factors>],
    partners: &[u32],
    box_bounds: GridBox,
    table: &KernelTable,
    scratch: &mut Scratch,
) -> Result<Vec<(u32, f64)>, KernelError> {
    if partners.is_empty() {
        return Ok(Vec::new());
    }
    let fi = &filaments[i];
    let grid_values = grid_interactions(
        i,
        partners,
        box_bounds,
        projections,
        factors,
        table,
        scratch,
    );
    partners
        .iter()
        .zip(grid_values)
        .map(|(&j, approx)| {
            let j_usize = j as usize;
            let fj = &filaments[j_usize];
            let exact = evaluate(fi, fj, true).map_err(|e| e.at(i, j_usize))?.value;
            let cos = fi.direction().dot(&fj.direction());
            Ok((j, exact - MU0_OVER_4PI * cos * approx))
        })
        .collect()
}

/// `Σ_g Σ_h W_ig W_jh K(g − h)` for every partner `j`, by whichever of three
/// schemes takes the fewest multiply-adds: the direct double sum, or the
/// potential `ψ = K ⊛ Wᵢ` of `i`'s projection over the box spanned by the
/// partners' projections followed by one inner product per partner, with `ψ`
/// accumulated either one source point at a time or, for a separable source
/// (see [`Factors`]), by three successive 1-D contractions.
fn grid_interactions(
    i: usize,
    partners: &[u32],
    (lo, hi): GridBox,
    projections: &[Projection],
    factors: &[Option<Factors>],
    table: &KernelTable,
    scratch: &mut Scratch,
) -> Vec<f64> {
    let source = &projections[i];
    let box_dims = [0, 1, 2].map(|a| hi[a] - lo[a] + 1);
    let box_len: usize = box_dims.iter().product();
    let partner_entries: usize = partners
        .iter()
        .map(|&j| projections[j as usize].entries.len())
        .sum();
    let direct_cost = source.entries.len() * partner_entries;
    let dense_cost = source.entries.len() * box_len + partner_entries;
    let separable = factors[i].as_ref().map(|f| {
        let [bx, by, bz] = box_dims;
        let (sx, sy, sz) = (f.x.len(), f.y.len(), f.z.len());
        let cost = sz * (bx + sx - 1) * (by + sy - 1) * bz
            + sy * (bx + sx - 1) * by * bz
            + sx * box_len
            + partner_entries;
        (f, cost)
    });
    let box_cost = separable.map_or(dense_cost, |(_, cost)| cost.min(dense_cost));

    if direct_cost <= box_cost {
        return direct_sums(&source.entries, partners, projections, table);
    }
    match separable {
        Some((f, cost)) if cost < dense_cost => {
            separable_potential(f, source, (lo, hi), table, scratch);
        }
        _ => dense_potential(&source.entries, (lo, hi), table, &mut scratch.psi),
    }
    partners
        .iter()
        .map(|&j| {
            let j = j as usize;
            inner_product(
                &projections[j],
                factors[j].as_ref(),
                &scratch.psi,
                lo,
                box_dims,
            )
        })
        .collect()
}

/// The direct double sum `Σ_g Σ_h W_ig W_jh K(g − h)` for every partner `j`.
fn direct_sums(
    source: &[([u32; 3], f64)],
    partners: &[u32],
    projections: &[Projection],
    table: &KernelTable,
) -> Vec<f64> {
    partners
        .iter()
        .map(|&j| {
            projections[j as usize]
                .entries
                .iter()
                .map(|&(h, wh)| {
                    let potential: f64 = source
                        .iter()
                        .map(|&(g, wg)| {
                            let offset = [
                                h[0] as i64 - g[0] as i64,
                                h[1] as i64 - g[1] as i64,
                                h[2] as i64 - g[2] as i64,
                            ];
                            wg * table.values[table.index(offset)]
                        })
                        .sum();
                    wh * potential
                })
                .sum()
        })
        .collect()
}

/// `ψ = K ⊛ Wᵢ` over the box, one source point at a time: each (x, y) row of
/// the box takes a contiguous run of the table, a SIMD multiply-add (see
/// [`axpy`]). `table.index` is inlined and hoisted here rather than called
/// per (x, y): for a fixed source point and x, consecutive y advance the
/// table index by exactly `dims[2]` (issue #51 profiling found the naive
/// per-(x, y) `table.index` call plus a scalar accumulate loop cost about as
/// much as the FFT precorrection it belongs to; both parts of that are
/// addressed here).
fn dense_potential(
    source: &[([u32; 3], f64)],
    (lo, hi): GridBox,
    table: &KernelTable,
    psi: &mut Vec<f64>,
) {
    let [bx, by, bz] = [0, 1, 2].map(|a| hi[a] - lo[a] + 1);
    let (dims1, dims2) = (table.dims[1], table.dims[2]);
    let [r0, r1, r2] = table.reach.map(|r| r as i64);
    psi.clear();
    psi.resize(bx * by * bz, 0.0);
    for &(g, wg) in source {
        let wg4 = f64x4::splat(wg);
        let at0_base = r0 - g[0] as i64;
        let at1_0 = (lo[1] as i64 - g[1] as i64 + r1) as usize;
        let at2 = (lo[2] as i64 - g[2] as i64 + r2) as usize;
        for x in 0..bx {
            let at0 = (lo[0] + x) as i64 + at0_base;
            let mut start = (at0 as usize * dims1 + at1_0) * dims2 + at2;
            for y in 0..by {
                let kernel = &table.values[start..start + bz];
                let row = &mut psi[(x * by + y) * bz..(x * by + y + 1) * bz];
                axpy(row, kernel, wg, wg4);
                start += dims2;
            }
        }
    }
}

/// `ψ = K ⊛ (wx ⊗ wy ⊗ wz)` over the box, one axis at a time. With `S` the
/// source box and `B` the partner box, `t1` holds
/// `Σ_gz wz(gz) K(dx, dy, hz − gz)` over the `x` and `y` offsets the later
/// passes need (`B + S − 1` of them along each), `t2` then contracts `dy`
/// against `wy`, and `ψ` contracts `dx` against `wx`. Every pass is a SIMD
/// multiply-add over contiguous runs.
fn separable_potential(
    factors: &Factors,
    source: &Projection,
    (lo, hi): GridBox,
    table: &KernelTable,
    Scratch { t1, t2, psi }: &mut Scratch,
) {
    let [bx, by, bz] = [0, 1, 2].map(|a| hi[a] - lo[a] + 1);
    let (sx, sy) = (factors.x.len(), factors.y.len());
    let (ex, ey) = (bx + sx - 1, by + sy - 1);
    let plane = by * bz;

    // Smallest x and y offsets (box minus source), and the z offset from the
    // source's first plane to the box's.
    let dx0 = lo[0] as i64 - source.hi[0] as i64;
    let dy0 = lo[1] as i64 - source.hi[1] as i64;
    let dz0 = lo[2] as i64 - source.lo[2] as i64;

    t1.clear();
    t1.resize(ex * ey * bz, 0.0);
    for (index, row) in t1.chunks_exact_mut(bz).enumerate() {
        let (x, y) = (index / ey, index % ey);
        let first = table.index([dx0 + x as i64, dy0 + y as i64, dz0]);
        for (k, &w) in factors.z.iter().enumerate() {
            // Source plane `k` is `k` offsets further down the table.
            let start = first - k;
            axpy(row, &table.values[start..start + bz], w, f64x4::splat(w));
        }
    }

    t2.clear();
    t2.resize(ex * plane, 0.0);
    for (out, input) in t2.chunks_exact_mut(plane).zip(t1.chunks_exact(ey * bz)) {
        for (j, &w) in factors.y.iter().enumerate() {
            let start = (sy - 1 - j) * bz;
            axpy(out, &input[start..start + plane], w, f64x4::splat(w));
        }
    }

    psi.clear();
    psi.resize(bx * plane, 0.0);
    for (x, out) in psi.chunks_exact_mut(plane).enumerate() {
        for (i, &w) in factors.x.iter().enumerate() {
            let start = (x + sx - 1 - i) * plane;
            axpy(out, &t2[start..start + plane], w, f64x4::splat(w));
        }
    }
}

/// `Σ_k a[k] b[k]`, four lanes at a time.
#[inline]
fn dot(a: &[f64], b: &[f64]) -> f64 {
    assert_eq!(a.len(), b.len());
    let mut a_chunks = a.chunks_exact(4);
    let mut b_chunks = b.chunks_exact(4);
    let mut lanes = f64x4::ZERO;
    while let (Some(ac), Some(bc)) = (a_chunks.next(), b_chunks.next()) {
        let a4 = f64x4::new(ac.try_into().unwrap());
        let b4 = f64x4::new(bc.try_into().unwrap());
        lanes = a4.mul_add(b4, lanes);
    }
    let tail: f64 = a_chunks
        .remainder()
        .iter()
        .zip(b_chunks.remainder())
        .map(|(x, y)| x * y)
        .sum();
    lanes.reduce_add() + tail
}

/// `Σ_h W_j(h) ψ(h)` for `ψ` tabulated over the box at `lo` of size
/// `box_dims`, which holds `partner`'s projection. A separable partner
/// contracts its `z` weights against contiguous runs of `ψ`.
fn inner_product(
    partner: &Projection,
    factors: Option<&Factors>,
    psi: &[f64],
    lo: [usize; 3],
    [_, by, bz]: [usize; 3],
) -> f64 {
    let Some(f) = factors else {
        return partner
            .entries
            .iter()
            .map(|&(h, wh)| {
                let local = ((h[0] as usize - lo[0]) * by + (h[1] as usize - lo[1])) * bz
                    + (h[2] as usize - lo[2]);
                wh * psi[local]
            })
            .sum();
    };
    let [x0, y0, z0] = [0, 1, 2].map(|a| partner.lo[a] - lo[a]);
    let mut total = 0.0;
    for (i, &wx) in f.x.iter().enumerate() {
        let mut plane = 0.0;
        for (j, &wy) in f.y.iter().enumerate() {
            let start = ((x0 + i) * by + y0 + j) * bz + z0;
            plane += wy * dot(&f.z, &psi[start..start + f.z.len()]);
        }
        total += wx * plane;
    }
    total
}

/// The random-filament draw sequence `profile::cloud` runs on, shared
/// with `fasterhenry/benches/support.rs` — see `cloud_draws.rs`'s module
/// docs for the arrangement. `#[cfg(test)]`-gated so the published library
/// gains no new items; the file itself ships, because the manifest's
/// `include` packages `src/**/*.rs`.
#[cfg(test)]
#[path = "cloud_draws.rs"]
mod cloud_draws;

/// Manual, phase-by-phase profiling of `PfftOperator::new`'s set-up cost
/// (issue #51). Not run by `cargo test`; the phases mirror `PfftOperator::new`
/// and `precorrect` exactly (rather than sampling with an external profiler)
/// so that the "grid precorrection" and "exact kernel" costs -- interleaved
/// row by row inside `precorrect` -- can be attributed separately. Run with:
///
/// ```text
/// cargo test --release -p fasterhenry --lib pfft::near::profile -- --ignored --nocapture
/// ```
///
/// `FASTERHENRY_PROFILE_N` overrides the filament count (default 10 000) and
/// `FASTERHENRY_PROFILE_WORKLOAD` the geometry: `cloud` (axis-aligned random
/// filaments, the default), `mesh` (a regular x/y ground-plane mesh) or
/// `tilted` (random directions, so no projection is separable).
#[cfg(test)]
mod profile {
    use std::time::{Duration, Instant};

    use super::*;
    use crate::filament::Filament;
    use crate::geometry::{Node, Segment};
    use crate::pfft::fft as fft_mod;
    use crate::pfft::grid as grid_mod;
    use crate::pfft::{auto_spacing, bounding_box, GridSpacing, PfftParams};

    /// `n` random axis-aligned filaments at constant density (400 per
    /// 1 000 mm³), from a fixed sequence so every run sees the same
    /// geometry.
    ///
    /// The draw sequence — LCG, seed 11, draw order and the `n^(1/3)`
    /// density rule — lives in `cloud_draws.rs`, the one file this
    /// profile and `support::cloud` in `fasterhenry/benches/support.rs`
    /// both read (issue #372), so the numbers this profile prints stay
    /// comparable to the set-up-cost table in `fasterhenry/src/pfft/mod.rs`
    /// and to the `pfft_setup` bench by construction.
    fn cloud(n: usize, aligned: bool) -> Vec<Filament> {
        cloud_draws::bars(n, cloud_draws::cloud_side(n), aligned, 11)
            .into_iter()
            .map(|bar| {
                Filament::new(&Segment::new(
                    Node::from(bar.a),
                    Node::from(bar.b),
                    bar.width,
                    bar.height,
                    cloud_draws::COPPER,
                ))
                .expect("valid segment")
            })
            .collect()
    }

    /// About `n` filaments of a square single-layer mesh with equal pitch
    /// along x and y.
    fn mesh(n: usize) -> Vec<Filament> {
        let cells = ((n as f64 / 2.0).sqrt().round() as usize).max(1);
        let pitch = 1e-3;
        let node = |i: usize, j: usize| Node::new(i as f64 * pitch, j as f64 * pitch, 0.0);
        let mut filaments = Vec::new();
        for i in 0..=cells {
            for j in 0..cells {
                for (a, b) in [(node(j, i), node(j + 1, i)), (node(i, j), node(i, j + 1))] {
                    let segment = Segment::new(a, b, 0.5 * pitch, 35e-6, cloud_draws::COPPER);
                    filaments.push(Filament::new(&segment).expect("valid segment"));
                }
            }
        }
        filaments
    }

    #[test]
    #[ignore]
    fn setup_phase_breakdown() {
        let n: usize = std::env::var("FASTERHENRY_PROFILE_N")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(10_000);
        let params = PfftParams::default();
        let order = params.interpolation_order;
        let workload = std::env::var("FASTERHENRY_PROFILE_WORKLOAD").unwrap_or("cloud".into());
        let filaments = match workload.as_str() {
            "cloud" => cloud(n, true),
            "mesh" => mesh(n),
            "tilted" => cloud(n, false),
            other => panic!("unknown FASTERHENRY_PROFILE_WORKLOAD {other}"),
        };
        let n = filaments.len();

        let t = Instant::now();
        let (lo, hi) = bounding_box(&filaments);
        let spacing = match params.grid_spacing {
            GridSpacing::Fixed(h) => h,
            GridSpacing::Auto { cells_per_filament } => {
                auto_spacing(hi - lo, cells_per_filament * n as f64)
            }
        };
        let grid = grid_mod::Grid::new(lo, hi, spacing, order + 1);
        let bbox_time = t.elapsed();
        let radius = params.near_field_radius * spacing;

        let t = Instant::now();
        let projections = grid_mod::project_all(&grid, &filaments, radius);
        let projection_time = t.elapsed();

        let t = Instant::now();
        let pairs = near_pairs(&filaments, radius);
        let near_pair_time = t.elapsed();

        // From here on, mirrors `precorrect` step by step.
        let t = Instant::now();
        let (boxes, table) = partner_boxes_and_table(&projections, &pairs, grid.spacing);
        let reach_table_time = t.elapsed();

        let t = Instant::now();
        let factors = factorize(&projections);
        let factorize_time = t.elapsed();

        // Size of `table` versus each row's own local box (its span, not the
        // global worst case `reach` is sized to): if rows typically use only
        // a small slice of `table`, the table itself stays cache-resident
        // (ruling out "table too big to cache" as the row loop's cost
        // driver -- it was checked and ruled out this way; see the module
        // documentation).
        let mut box_lens: Vec<usize> = (0..n)
            .into_par_iter()
            .filter(|&i| !pairs[i].is_empty())
            .map(|i| {
                let (lo, hi) = boxes[i];
                [0, 1, 2].map(|a| hi[a] - lo[a] + 1).iter().product()
            })
            .collect();
        box_lens.sort_unstable();
        let mean = box_lens.iter().sum::<usize>() as f64 / box_lens.len().max(1) as f64;
        eprintln!(
            "  table.dims {:?} ({} cells, {:.1} MB); row box_len: min {} p50 {} p90 {} max {} mean {mean:.0}",
            table.dims,
            table.values.len(),
            table.values.len() as f64 * 8.0 / 1e6,
            box_lens.first().copied().unwrap_or(0),
            box_lens.get(box_lens.len() / 2).copied().unwrap_or(0),
            box_lens.get(box_lens.len() * 9 / 10).copied().unwrap_or(0),
            box_lens.last().copied().unwrap_or(0),
        );

        // The row loop, with `grid_interactions` (grid precorrection) and
        // `evaluate` (exact near-pair kernel) timed separately per row and
        // summed as core-nanoseconds across the parallel rows -- a self-time
        // attribution, not wall time (rows run concurrently), but the right
        // quantity to compare the two against each other. `checksum` is
        // printed so neither call is optimized away.
        let t = Instant::now();
        let (grid_ns, kernel_ns, checksum) = (0..n)
            .into_par_iter()
            .filter(|&i| !pairs[i].is_empty())
            .fold(
                || (0u64, 0u64, 0.0f64, Scratch::default()),
                |(g, k, sum, mut scratch), i| {
                    let tg = Instant::now();
                    let approx = grid_interactions(
                        i,
                        &pairs[i],
                        boxes[i],
                        &projections,
                        &factors,
                        &table,
                        &mut scratch,
                    );
                    let g = g + tg.elapsed().as_nanos() as u64;

                    let fi = &filaments[i];
                    let tk = Instant::now();
                    let mut exact_sum = 0.0;
                    for &j in &pairs[i] {
                        let fj = &filaments[j as usize];
                        exact_sum += evaluate(fi, fj, true).expect("evaluable pair").value;
                    }
                    let k = k + tk.elapsed().as_nanos() as u64;

                    (g, k, sum + exact_sum + approx.iter().sum::<f64>(), scratch)
                },
            )
            .map(|(g, k, sum, _)| (g, k, sum))
            .reduce(|| (0, 0, 0.0), |a, b| (a.0 + b.0, a.1 + b.1, a.2 + b.2));
        let row_loop_wall_time = t.elapsed();

        let t = Instant::now();
        let h = grid.spacing;
        let convolver = fft_mod::Convolver::new(grid.dims, |d| grid_kernel(d, h));
        let fft_planning_time = t.elapsed();

        // Cross-check: the real, unmodified `precorrect` call, for comparison
        // against reach_table + row_loop above.
        let t = Instant::now();
        let near = precorrect(&filaments, grid.spacing, &projections, &pairs).expect("precorrects");
        let real_precorrect_time = t.elapsed();

        let grid_core_time = Duration::from_nanos(grid_ns);
        let kernel_core_time = Duration::from_nanos(kernel_ns);
        eprintln!("pFFT set-up phase breakdown, {workload}, n = {n} (default params):");
        eprintln!(
            "  separable projections {}/{n}",
            factors.iter().filter(|f| f.is_some()).count()
        );
        eprintln!(
            "  grid dims {:?}, padded {:?}",
            grid.dims,
            convolver.padded_dims()
        );
        eprintln!(
            "  near entries {} ({:.1}/filament), projection entries {} ({:.1}/filament)",
            near.columns.len(),
            near.columns.len() as f64 / n as f64,
            projections.iter().map(|p| p.entries.len()).sum::<usize>(),
            projections.iter().map(|p| p.entries.len()).sum::<usize>() as f64 / n as f64,
        );
        eprintln!("  bounding box + grid init         {bbox_time:>10.2?}");
        eprintln!("  projection (grid::project_all)   {projection_time:>10.2?}");
        eprintln!("  near-pair search (near_pairs)     {near_pair_time:>10.2?}");
        eprintln!("  precorrection, of which:");
        eprintln!("    reach + kernel table build       {reach_table_time:>10.2?}");
        eprintln!("    separable-factor detection       {factorize_time:>10.2?}");
        eprintln!("    row loop, wall time              {row_loop_wall_time:>10.2?}");
        eprintln!("      grid precorrection, core-time   {grid_core_time:>10.2?}");
        eprintln!("      exact kernel eval, core-time     {kernel_core_time:>10.2?}");
        eprintln!("    (cross-check) real precorrect() {real_precorrect_time:>10.2?}");
        eprintln!("  FFT planning (Convolver::new)    {fft_planning_time:>10.2?}");
        let measured_total =
            bbox_time + projection_time + near_pair_time + real_precorrect_time + fft_planning_time;
        eprintln!("  measured total (excl. final CSR arrays in PfftOperator::new) {measured_total:>10.2?}");
        eprintln!("  checksum (ignore): {checksum:e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::{Node, Segment};
    use crate::pfft::grid::{project_all, Grid};

    fn filament(a: [f64; 3], b: [f64; 3]) -> Filament {
        Filament::new(&Segment::new(
            Node::from(a),
            Node::from(b),
            1e-4,
            1e-4,
            cloud_draws::COPPER,
        ))
        .expect("valid segment")
    }

    #[test]
    fn near_pairs_excludes_orthogonal_and_keeps_self_and_non_orthogonal() {
        let filaments = vec![
            filament([0.0, 0.0, 0.0], [1e-3, 0.0, 0.0]),  // 0: +x
            filament([0.0, 0.0, 0.0], [0.0, 1e-3, 0.0]),  // 1: +y (orthogonal to 0, 2, 3)
            filament([0.0, 0.0, 0.0], [0.0, 0.0, 1e-3]),  // 2: +z (orthogonal to 0, 1, 3, 4)
            filament([1e-3, 0.0, 0.0], [0.0, 0.0, 0.0]),  // 3: -x (antiparallel to 0)
            filament([0.0, 0.0, 0.0], [1e-3, 1e-3, 0.0]), // 4: +x+y (45° to 0, 1, 3; orthogonal to 2)
            filament([1.0, 0.0, 0.0], [1.0 + 1e-3, 0.0, 0.0]), // 5: +x, outside radius
        ];

        let pairs = near_pairs(&filaments, 1e-2);

        assert_eq!(
            pairs,
            vec![
                vec![0, 3, 4],
                vec![1, 4],
                vec![2],
                vec![3, 4],
                vec![4],
                vec![5],
            ]
        );
    }

    #[test]
    fn near_pairs_cosine_threshold_is_inclusive() {
        let f_ref = filament([0.0, 0.0, 0.0], [1.0, 0.0, 0.0]);
        let f_below = filament([0.0, 0.0, 0.0], [0.5 * ORTHOGONAL_COS, 1.0, 0.0]);
        let f_exact = filament([0.0, 0.0, 0.0], [ORTHOGONAL_COS, 1.0, 0.0]);
        let f_above = filament([0.0, 0.0, 0.0], [2.0 * ORTHOGONAL_COS, 1.0, 0.0]);

        assert!(f_ref.direction().dot(&f_below.direction()).abs() < ORTHOGONAL_COS);
        assert_eq!(
            f_ref.direction().dot(&f_exact.direction()).abs(),
            ORTHOGONAL_COS
        );
        assert!(f_ref.direction().dot(&f_above.direction()).abs() > ORTHOGONAL_COS);

        let pairs = near_pairs(&[f_ref, f_below, f_exact, f_above], 1.0);

        assert_eq!(pairs[0], vec![0, 2, 3]);
    }

    fn bar(a: [f64; 3], b: [f64; 3], width: f64, height: f64) -> Filament {
        Filament::new(&Segment::new(
            Node::from(a),
            Node::from(b),
            width,
            height,
            cloud_draws::COPPER,
        ))
        .expect("valid segment")
    }

    const SPACING: f64 = 0.5e-3;

    /// Filaments along all six axis directions (of varying, off-grid lengths
    /// and cross-sections), a regular x/y mesh, and multi-cell long and wide
    /// bars.
    fn aligned_set() -> Vec<Filament> {
        let mut filaments = Vec::new();
        for (index, axis) in (0..24).map(|i| (i, i % 6)) {
            let t = index as f64;
            let a = [
                (t * 0.731).sin() * 3e-3,
                (t * 1.377).cos() * 2e-3,
                (t * 0.523).sin() * 1e-3,
            ];
            let mut b = a;
            b[axis / 2] += if axis % 2 == 0 { 1.0 } else { -1.0 } * (0.2e-3 + 0.07e-3 * t);
            filaments.push(bar(a, b, 0.1e-3 + 0.01e-3 * t, 0.05e-3));
        }
        for i in 0..4 {
            for j in 0..3 {
                let (u, v) = (j as f64 * 1e-3, i as f64 * 1e-3);
                filaments.push(bar([u, v, 0.0], [u + 1e-3, v, 0.0], 0.5e-3, 35e-6));
                filaments.push(bar([v, u, 0.0], [v, u + 1e-3, 0.0], 0.5e-3, 35e-6));
            }
        }
        filaments.push(bar(
            [-5e-3, 0.3e-3, 0.2e-3],
            [6e-3, 0.3e-3, 0.2e-3],
            0.1e-3,
            0.1e-3,
        ));
        filaments.push(bar(
            [0.0, -1e-3, 0.4e-3],
            [2e-3, -1e-3, 0.4e-3],
            1.7e-3,
            1.2e-3,
        ));
        filaments
    }

    fn tilted_set() -> Vec<Filament> {
        (0..8)
            .map(|i| {
                let t = i as f64;
                let a = [(t * 0.9).cos() * 2e-3, (t * 0.4).sin() * 2e-3, t * 0.1e-3];
                let b = [a[0] + 0.9e-3, a[1] + 0.2e-3 * (t + 1.0), a[2] + 0.15e-3];
                bar(a, b, 0.2e-3, 0.1e-3)
            })
            .collect()
    }

    fn project(filaments: &[Filament]) -> Vec<Projection> {
        let mut lo = Vector3::repeat(f64::INFINITY);
        let mut hi = Vector3::repeat(f64::NEG_INFINITY);
        for f in filaments {
            let (a, b) = bounds(&Bar::new(f));
            lo = lo.inf(&a);
            hi = hi.sup(&b);
        }
        let grid = Grid::new(lo, hi, SPACING, 6);
        project_all(&grid, filaments, 8.0 * SPACING)
    }

    #[test]
    fn axis_aligned_projections_are_separable_and_tilted_ones_are_not() {
        let aligned = factorize(&project(&aligned_set()));
        assert!(aligned.iter().all(Option::is_some));
        let tilted = factorize(&project(&tilted_set()));
        assert!(tilted.iter().all(Option::is_none));
        // A rotated cross-section breaks separability on its own.
        let rotated = Filament::new(
            &Segment::new(
                Node::new(0.0, 0.0, 0.0),
                Node::new(1e-3, 0.0, 0.0),
                0.4e-3,
                0.1e-3,
                cloud_draws::COPPER,
            )
            .with_width_dir([0.0, 1.0, 1.0]),
        )
        .expect("valid segment");
        assert!(factorize(&project(&[rotated]))[0].is_none());
    }

    /// Partner lists of each row: every filament (a large shared box), and a
    /// few neighbours (small, asymmetric boxes).
    fn partner_lists(n: usize, i: usize) -> [Vec<u32>; 3] {
        let all = (0..n as u32).collect();
        let few = [i, (i + 1) % n, (i + 7) % n].map(|j| j as u32).to_vec();
        [all, few, vec![i as u32]]
    }

    fn assert_close(approx: &[f64], exact: &[f64], what: &str) {
        assert_eq!(approx.len(), exact.len());
        for (a, e) in approx.iter().zip(exact) {
            assert!(
                (a - e).abs() <= 1e-13 * e.abs().max(1e-30),
                "{what}: {a:e} vs {e:e}"
            );
        }
    }

    #[test]
    fn grid_interactions_agree_with_the_direct_double_sum() {
        let mut mixed = aligned_set();
        mixed.extend(tilted_set());
        let n = mixed.len();
        let projections = project(&mixed);
        let factors = factorize(&projections);
        let pairs: Vec<Vec<u32>> = (0..n).map(|_| (0..n as u32).collect()).collect();
        let (_, table) = partner_boxes_and_table(&projections, &pairs, SPACING);
        let mut scratch = Scratch::default();
        for i in 0..n {
            for partners in partner_lists(n, i) {
                let bounds = partner_box(&partners, &projections);
                let exact = direct_sums(&projections[i].entries, &partners, &projections, &table);
                // Whatever scheme the cost estimate picks.
                let chosen = grid_interactions(
                    i,
                    &partners,
                    bounds,
                    &projections,
                    &factors,
                    &table,
                    &mut scratch,
                );
                assert_close(&chosen, &exact, "chosen");
                // And each box scheme regardless of cost, with scratch left
                // over from the previous row.
                let box_sums = |psi: &[f64]| -> Vec<f64> {
                    let (lo, hi) = bounds;
                    let dims = [0, 1, 2].map(|a| hi[a] - lo[a] + 1);
                    partners
                        .iter()
                        .map(|&j| {
                            let j = j as usize;
                            inner_product(&projections[j], factors[j].as_ref(), psi, lo, dims)
                        })
                        .collect()
                };
                dense_potential(&projections[i].entries, bounds, &table, &mut scratch.psi);
                assert_close(&box_sums(&scratch.psi), &exact, "dense");
                if let Some(f) = &factors[i] {
                    separable_potential(f, &projections[i], bounds, &table, &mut scratch);
                    assert_close(&box_sums(&scratch.psi), &exact, "separable");
                }
            }
        }
    }
}
