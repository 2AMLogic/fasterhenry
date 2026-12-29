//! Aperiodic grid-to-grid convolution with a translation-invariant kernel,
//! by zero-padded 3-D FFT.
//!
//! On an `N₀ × N₁ × N₂` grid, `φ(g) = Σ_h K(g − h) q(h)` is a linear
//! convolution whose kernel offsets span `(−Nₐ, Nₐ)` along each axis. On a
//! periodic grid of `Mₐ ≥ 2Nₐ − 1` points the offsets no longer alias, so the
//! circular convolution computed by FFT — forward transform, pointwise
//! product with the kernel's precomputed spectrum, inverse transform —
//! equals the linear one on the original grid.
//!
//! The kernel here is real and even, so its spectrum is real, and a real
//! convolution maps real sources to real potentials. Two real source
//! vectors are therefore convolved in one complex pass as `q₁ + i q₂`.
//!
//! # Pruning
//!
//! The sources are zero outside the leading `N₀ × N₁ × N₂` corner of the
//! padded grid, and the potentials are only wanted there. The 3-D transform
//! is done axis by axis — axis 2, then 1, then 0 forward; the reverse
//! inverse — so every 1-D transform whose input line is known to be zero,
//! or whose output is never read, is skipped: forward, only `N₀·N₁` of the
//! `M₀·M₁` axis-2 lines and `N₀` of the `M₀` axis-1 planes are transformed;
//! inverse, symmetrically. Only the axis-0 transforms run over the whole
//! padded grid, and those are fused with the product by the spectrum in one
//! cache-resident pass. That is a little over half the work of a full
//! padded 3-D FFT pair, and only `N₀` of the `M₀` planes are ever stored in
//! grid order.
//!
//! # Reuse
//!
//! Every buffer of a convolution lives in a caller-owned [`Workspace`]: the
//! planes, the axis-0 columns, and one plane-transpose and FFT scratch buffer
//! per thread of the rayon pool. A repeated convolution of the same size
//! therefore allocates none of them. Taking the workspace by `&mut` is what
//! keeps concurrent convolutions apart; the [`Convolver`] itself is immutable.

use std::sync::{Arc, Mutex, PoisonError};

use num_complex::Complex64;
use rayon::prelude::*;
use rustfft::{Fft, FftPlanner};

/// Complex values per parallel task in the line passes: small tasks cost
/// more in scheduling than they save.
const PARALLEL_CHUNK: usize = 1 << 14;
/// Axis-0 columns gathered per block, so the strided gather reads runs of
/// contiguous values instead of single ones.
const COLUMN_BLOCK: usize = 16;

/// Side of the square tiles of the plane transpose: 16 × 16 complex values
/// are 4 KiB read and 4 KiB written, so both tiles stay in the L1 cache.
const TRANSPOSE_BLOCK: usize = 16;

const ZERO: Complex64 = Complex64::new(0.0, 0.0);

/// The reusable buffers of a [`Convolver`].
#[derive(Debug, Default)]
pub(crate) struct Workspace {
    /// The `N₀` planes of `M₁ × M₂` points held in grid order.
    data: Vec<Complex64>,
    /// The padded grid as axis-0 columns.
    columns: Vec<Complex64>,
    /// One buffer per pool thread: a transposed plane, then FFT scratch.
    threads: Vec<Mutex<Vec<Complex64>>>,
    /// Convolution passes run with this workspace.
    #[cfg(test)]
    pub(crate) passes: usize,
}

/// Sets `buffer` to `len` values of unspecified content, allocating only when
/// it has to grow. The old allocation is freed first, and the new one is
/// requested zeroed (`vec!`), which for large buffers leaves the pages to be
/// first touched by the parallel passes that fill them.
pub(crate) fn resize<T: Clone + Default>(buffer: &mut Vec<T>, len: usize) {
    if buffer.capacity() < len {
        *buffer = Vec::new();
        *buffer = vec![T::default(); len];
    } else {
        buffer.resize(len, T::default());
    }
}

/// Runs `f` on the calling thread's buffer. `f` must not enter rayon: the
/// buffer is locked, and a stolen task could ask for it again.
fn with_thread_buffer<R>(
    threads: &[Mutex<Vec<Complex64>>],
    f: impl FnOnce(&mut [Complex64]) -> R,
) -> R {
    let slot = rayon::current_thread_index().unwrap_or(0) % threads.len();
    f(&mut threads[slot].lock().unwrap_or_else(PoisonError::into_inner))
}

/// A planned convolution on a fixed grid.
pub(crate) struct Convolver {
    dims: [usize; 3],
    padded: [usize; 3],
    /// Real spectrum of the kernel on the padded grid, in axis-0-column
    /// order (index `c·M₀ + i` for column `c = j·M₂ + k`), including the
    /// `1/M` normalization of the inverse transform.
    spectrum: Vec<f64>,
    forward: [Arc<dyn Fft<f64>>; 3],
    inverse: [Arc<dyn Fft<f64>>; 3],
}

impl std::fmt::Debug for Convolver {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Convolver")
            .field("dims", &self.dims)
            .field("padded", &self.padded)
            .finish_non_exhaustive()
    }
}

/// Smallest `2^a 3^b 5^c` at or above `n` — sizes on which FFTs are fast.
pub(crate) fn smooth_size(n: usize) -> usize {
    let mut m = n.max(1);
    loop {
        let mut r = m;
        for p in [2, 3, 5] {
            while r % p == 0 {
                r /= p;
            }
        }
        if r == 1 {
            return m;
        }
        m += 1;
    }
}

/// Padded size along one axis for aperiodic convolution on `n` points.
pub(crate) fn padded_size(n: usize) -> usize {
    smooth_size(2 * n - 1)
}

impl Convolver {
    /// Plans the convolution of grids of `dims` points with `kernel`, a
    /// function of the integer offset `g − h`. `kernel` must be even in
    /// every component of the offset.
    pub(crate) fn new(dims: [usize; 3], kernel: impl Fn([i64; 3]) -> f64 + Sync) -> Self {
        let padded = dims.map(padded_size);
        let mut planner = FftPlanner::new();
        let forward = padded.map(|m| planner.plan_fft_forward(m));
        let inverse = padded.map(|m| planner.plan_fft_inverse(m));
        let mut convolver = Self {
            dims,
            padded,
            spectrum: Vec::new(),
            forward,
            inverse,
        };

        // The kernel on the padded grid, wrapped: offset `d` sits at `d` for
        // `d ≥ 0` and at `M + d` for `d < 0`; offsets beyond `±(N − 1)` never
        // occur between grid points and stay zero.
        let offset = |k: usize, axis: usize| -> Option<i64> {
            let (n, m) = (dims[axis], padded[axis]);
            if k < n {
                Some(k as i64)
            } else if k + n > m {
                Some(k as i64 - m as i64)
            } else {
                None
            }
        };
        let [m0, m1, m2] = padded;
        let mut data = vec![ZERO; m0 * m1 * m2];
        data.par_chunks_mut(m1 * m2)
            .enumerate()
            .for_each(|(i, slab)| {
                let Some(di) = offset(i, 0) else { return };
                for (rest, value) in slab.iter_mut().enumerate() {
                    let (j, k) = (rest / m2, rest % m2);
                    if let (Some(dj), Some(dk)) = (offset(j, 1), offset(k, 2)) {
                        *value = Complex64::new(kernel([di, dj, dk]), 0.0);
                    }
                }
            });
        // The full (unpruned) forward transform of the kernel.
        let mut threads = Vec::new();
        convolver.prepare_threads(&mut threads);
        convolver.planes(&mut data, m1, false, &threads);
        let mut columns = vec![ZERO; m0 * m1 * m2];
        convolver.gather(&data, &mut columns);
        drop(data);
        lines(&mut columns, m0, &convolver.forward[0]);
        let scale = 1.0 / (m0 * m1 * m2) as f64;
        // An even real kernel has a real spectrum; the imaginary parts are
        // rounding error and are dropped.
        convolver.spectrum = columns.iter().map(|z| z.re * scale).collect();
        convolver
    }

    /// Points of the padded grid.
    pub(crate) fn padded_len(&self) -> usize {
        self.padded.iter().product()
    }

    /// Dimensions of the padded grid.
    pub(crate) fn padded_dims(&self) -> [usize; 3] {
        self.padded
    }

    /// Longest scratch any of the planned transforms asks for.
    fn scratch_len(&self) -> usize {
        self.forward
            .iter()
            .chain(&self.inverse)
            .map(|plan| plan.get_inplace_scratch_len())
            .max()
            .unwrap_or(0)
    }

    /// Length of one thread's buffer: a plane and the FFT scratch.
    fn thread_buffer_len(&self) -> usize {
        self.padded[1] * self.padded[2] + self.scratch_len()
    }

    /// One buffer for every thread of the current pool.
    fn prepare_threads(&self, threads: &mut Vec<Mutex<Vec<Complex64>>>) {
        threads.resize_with(rayon::current_num_threads().max(1), Mutex::default);
        let len = self.thread_buffer_len();
        for buffer in threads {
            resize(
                buffer.get_mut().unwrap_or_else(PoisonError::into_inner),
                len,
            );
        }
    }

    /// Bytes a [`Workspace`] holds after a convolution on the current pool.
    pub(crate) fn workspace_bytes(&self) -> usize {
        let [m0, m1, m2] = self.padded;
        let values = self.dims[0] * m1 * m2
            + m0 * m1 * m2
            + rayon::current_num_threads().max(1) * self.thread_buffer_len();
        values * std::mem::size_of::<Complex64>()
    }

    /// Convolves the complex grid `source` (indexed like the unpadded grid,
    /// `k` fastest) with the kernel into `potential`. The kernel being real,
    /// the real and imaginary channels are convolved independently.
    pub(crate) fn convolve_complex(
        &self,
        workspace: &mut Workspace,
        source: &[Complex64],
        potential: &mut [Complex64],
    ) {
        let [_, n1, n2] = self.dims;
        let [_, m1, m2] = self.padded;
        self.transform(workspace, |first, line| {
            line.copy_from_slice(&source[first..first + n2]);
        });
        let data = &workspace.data;
        potential
            .par_chunks_mut(n1 * n2)
            .enumerate()
            .for_each(|(i, slab)| {
                for (j, line) in slab.chunks_mut(n2).enumerate() {
                    let at = (i * m1 + j) * m2;
                    line.copy_from_slice(&data[at..at + n2]);
                }
            });
    }

    /// One convolution pass. `load(first, line)` writes the `N₂` sources of
    /// the grid line starting at grid index `first`; the potential of grid
    /// point `(i, j, k)` is left at `workspace.data[(i·M₁ + j)·M₂ + k]`.
    fn transform(&self, workspace: &mut Workspace, load: impl Fn(usize, &mut [Complex64]) + Sync) {
        let [n0, n1, n2] = self.dims;
        let [m0, m1, m2] = self.padded;
        let Workspace {
            data,
            columns,
            threads,
            ..
        } = workspace;
        #[cfg(test)]
        {
            workspace.passes += 1;
        }
        // Only the first N₀ planes are ever non-zero in grid order.
        resize(data, n0 * m1 * m2);
        resize(columns, m0 * m1 * m2);
        self.prepare_threads(threads);
        data.par_chunks_mut(m1 * m2)
            .enumerate()
            .for_each(|(i, slab)| {
                // The padding is read by the forward transforms, and holds
                // whatever the previous pass left there.
                slab.fill(ZERO);
                for j in 0..n1 {
                    load((i * n1 + j) * n2, &mut slab[j * m2..j * m2 + n2]);
                }
            });
        self.planes(data, n1, false, threads);
        self.gather(data, columns);
        // Axis 0 forward, the spectrum product and axis 0 inverse, a batch of
        // columns at a time while it is in cache.
        let batch = m0 * (PARALLEL_CHUNK / m0).max(1);
        let (forward, inverse) = (&self.forward[0], &self.inverse[0]);
        columns
            .par_chunks_mut(batch)
            .zip(self.spectrum.par_chunks(batch))
            .for_each(|(chunk, spectrum)| {
                with_thread_buffer(threads, |scratch| {
                    forward.process_with_scratch(chunk, scratch);
                    chunk.iter_mut().zip(spectrum).for_each(|(z, &s)| *z *= s);
                    inverse.process_with_scratch(chunk, scratch);
                });
            });
        self.scatter(columns, data);
        self.planes(data, n1, true, threads);
    }

    /// Convolves `first` and, if given, `second` with the kernel. Both are
    /// indexed like the unpadded grid (`k` fastest). Returns the two
    /// potentials; the second is empty when `second` is `None`.
    #[cfg(test)]
    pub(crate) fn convolve(
        &self,
        workspace: &mut Workspace,
        first: &[f64],
        second: Option<&[f64]>,
    ) -> (Vec<f64>, Vec<f64>) {
        let source: Vec<Complex64> = first
            .iter()
            .enumerate()
            .map(|(g, &re)| Complex64::new(re, second.map_or(0.0, |s| s[g])))
            .collect();
        let mut potential = vec![ZERO; source.len()];
        self.convolve_complex(workspace, &source, &mut potential);
        let out_first = potential.iter().map(|z| z.re).collect();
        let out_second = if second.is_some() {
            potential.iter().map(|z| z.im).collect()
        } else {
            Vec::new()
        };
        (out_first, out_second)
    }

    /// Axes 2 and 1 of the transform, plane by plane, over the planes in
    /// `data` (each `M₁ × M₂`). Only the first `rows` axis-2 lines of each
    /// plane are transformed: forward, the others are zero; inverse, they
    /// are not needed. Forward does axis 2 then 1, inverse 1 then 2.
    fn planes(
        &self,
        data: &mut [Complex64],
        rows: usize,
        inverse: bool,
        threads: &[Mutex<Vec<Complex64>>],
    ) {
        let [_, m1, m2] = self.padded;
        let plans = if inverse {
            &self.inverse
        } else {
            &self.forward
        };
        data.par_chunks_mut(m1 * m2).for_each(|plane| {
            with_thread_buffer(threads, |buffer| {
                let (transposed, scratch) = buffer.split_at_mut(m1 * m2);
                let axis2 = |plane: &mut [Complex64], scratch: &mut [Complex64]| {
                    if m2 > 1 {
                        plans[2].process_with_scratch(&mut plane[..rows * m2], scratch);
                    }
                };
                if !inverse {
                    axis2(plane, scratch);
                }
                if m1 > 1 {
                    transpose(plane, transposed, m1, m2);
                    plans[1].process_with_scratch(transposed, scratch);
                    transpose(transposed, plane, m2, m1);
                }
                if inverse {
                    axis2(plane, scratch);
                }
            });
        });
    }

    /// The axis-0 lines of the padded grid as contiguous columns
    /// (`columns[c·M₀ + i] = data[i·M₁M₂ + c]`), zero beyond the planes held
    /// in `data`.
    fn gather(&self, data: &[Complex64], columns: &mut [Complex64]) {
        let [m0, m1, m2] = self.padded;
        let stride = m1 * m2;
        let planes = data.len() / stride;
        columns
            .par_chunks_mut(COLUMN_BLOCK * m0)
            .enumerate()
            .for_each(|(block, out)| {
                let first = block * COLUMN_BLOCK;
                let width = out.len() / m0;
                for i in 0..planes {
                    let row = &data[i * stride + first..i * stride + first + width];
                    for (b, &value) in row.iter().enumerate() {
                        out[b * m0 + i] = value;
                    }
                }
                for column in out.chunks_mut(m0) {
                    column[planes..].fill(ZERO);
                }
            });
    }

    /// The inverse of [`gather`](Self::gather), for the planes `data` holds.
    fn scatter(&self, columns: &[Complex64], data: &mut [Complex64]) {
        let [m0, m1, m2] = self.padded;
        let stride = m1 * m2;
        // A few planes per task, so each column's consecutive entries are
        // read together.
        const PLANES_PER_TASK: usize = 4;
        data.par_chunks_mut(PLANES_PER_TASK * stride)
            .enumerate()
            .for_each(|(task, out)| {
                let first = task * PLANES_PER_TASK;
                let planes = out.len() / stride;
                for c in 0..stride {
                    let column = &columns[c * m0 + first..c * m0 + first + planes];
                    for (p, &value) in column.iter().enumerate() {
                        out[p * stride + c] = value;
                    }
                }
            });
    }
}

/// Transforms every contiguous line of length `len` in `data`, in parallel.
fn lines(data: &mut [Complex64], len: usize, plan: &Arc<dyn Fft<f64>>) {
    // Batches of lines amortize the scratch buffer and rayon's overhead.
    let batch = len * (PARALLEL_CHUNK / len).max(1);
    data.par_chunks_mut(batch).for_each_init(
        || vec![ZERO; plan.get_inplace_scratch_len()],
        |scratch, chunk| plan.process_with_scratch(chunk, scratch),
    );
}

/// `to` (`cols × rows`) = transpose of `from` (`rows × cols`), row-major.
fn transpose(from: &[Complex64], to: &mut [Complex64], rows: usize, cols: usize) {
    for r0 in (0..rows).step_by(TRANSPOSE_BLOCK) {
        let r1 = rows.min(r0 + TRANSPOSE_BLOCK);
        for c0 in (0..cols).step_by(TRANSPOSE_BLOCK) {
            let c1 = cols.min(c0 + TRANSPOSE_BLOCK);
            for r in r0..r1 {
                for (c, &value) in (c0..c1).zip(&from[r * cols + c0..r * cols + c1]) {
                    to[c * rows + r] = value;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smooth_sizes() {
        assert_eq!(smooth_size(1), 1);
        assert_eq!(smooth_size(7), 8);
        assert_eq!(smooth_size(11), 12);
        assert_eq!(smooth_size(49), 50);
        assert_eq!(padded_size(1), 1);
        assert_eq!(padded_size(4), 8);
    }

    /// Repeated convolutions in one workspace, against the direct sum:
    /// changing data, paired and single input, and zeros after non-zeros.
    fn direct_sum_check(workspace: &mut Workspace, dims: [usize; 3]) {
        let kernel = |d: [i64; 3]| {
            let r2 = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]) as f64;
            if r2 == 0.0 {
                3.0
            } else {
                1.0 / r2.sqrt()
            }
        };
        let conv = Convolver::new(dims, kernel);
        let len = dims.iter().product::<usize>();
        let a: Vec<f64> = (0..len).map(|i| ((i * 37) % 11) as f64 - 5.0).collect();
        let b: Vec<f64> = (0..len).map(|i| ((i * 13) % 7) as f64 * 0.5).collect();
        let c: Vec<f64> = (0..len).map(|i| ((i * 5) % 9) as f64 - 2.0).collect();
        let zero = vec![0.0; len];
        let point = |i: usize| {
            let k = i % dims[2];
            let rest = i / dims[2];
            [(rest / dims[1]) as i64, (rest % dims[1]) as i64, k as i64]
        };
        let direct = |q: &[f64]| -> Vec<f64> {
            (0..len)
                .map(|g| {
                    (0..len)
                        .map(|h| {
                            let (pg, ph) = (point(g), point(h));
                            kernel([pg[0] - ph[0], pg[1] - ph[1], pg[2] - ph[2]]) * q[h]
                        })
                        .sum()
                })
                .collect()
        };
        let mut check = |first: &[f64], second: Option<&[f64]>| {
            let (pa, pb) = conv.convolve(workspace, first, second);
            let mut pairs = vec![(pa, direct(first))];
            match second {
                Some(second) => pairs.push((pb, direct(second))),
                None => assert!(pb.is_empty()),
            }
            for (got, want) in pairs {
                for (g, w) in got.iter().zip(want) {
                    assert!((g - w).abs() < 1e-12 * w.abs().max(1.0), "{dims:?}");
                }
            }
        };
        check(&a, Some(&b));
        check(&a, None);
        check(&c, Some(&a));
        check(&b, None);
        check(&zero, Some(&zero));
        check(&a, Some(&b));
        check(&zero, None);
        check(&c, Some(&zero));
    }

    #[test]
    fn fft_convolution_equals_direct_sum() {
        // Flat, thin and single-point axes, a grid with more axis-0 columns
        // than one gather block, and multi-block 3-D grids whose padded
        // planes cross a transpose block boundary along both axes, exactly
        // and partially. One workspace serves them all, growing and
        // shrinking.
        let mut workspace = Workspace::default();
        for dims in [
            [5, 1, 7],
            [1, 1, 1],
            [1, 6, 1],
            [3, 4, 5],
            [7, 5, 6],
            [3, 11, 13],
            [2, 9, 8],
            [4, 1, 20],
            [2, 19, 1],
            [3, 4, 5],
        ] {
            direct_sum_check(&mut workspace, dims);
        }
    }

    #[test]
    fn transpose_handles_rectangles_and_partial_blocks() {
        let b = TRANSPOSE_BLOCK;
        for (rows, cols) in [
            (1, 1),
            (1, b + 1),
            (b, b),
            (b + 1, b - 1),
            (2 * b, 3 * b),
            (b + 3, 2 * b + 5),
        ] {
            let from: Vec<Complex64> = (0..rows * cols)
                .map(|i| Complex64::new(i as f64, -(i as f64)))
                .collect();
            let mut to = vec![ZERO; rows * cols];
            transpose(&from, &mut to, rows, cols);
            for r in 0..rows {
                for c in 0..cols {
                    assert_eq!(to[c * rows + r], from[r * cols + c], "{rows}×{cols}");
                }
            }
        }
    }

    #[test]
    fn a_warmed_up_workspace_is_not_reallocated() {
        let conv = Convolver::new([6, 10, 12], |_| 1.0);
        let mut workspace = Workspace::default();
        let source = vec![Complex64::new(1.0, -1.0); 6 * 10 * 12];
        let mut potential = vec![ZERO; source.len()];
        let buffers = |w: &mut Workspace| {
            let mut out = vec![
                (w.data.as_ptr(), w.data.capacity()),
                (w.columns.as_ptr(), w.columns.capacity()),
            ];
            for thread in &mut w.threads {
                let buffer = thread.get_mut().unwrap();
                out.push((buffer.as_ptr(), buffer.capacity()));
            }
            out
        };
        conv.convolve_complex(&mut workspace, &source, &mut potential);
        let warm = buffers(&mut workspace);
        let held: usize = warm.iter().map(|b| b.1).sum();
        assert_eq!(held * 16, conv.workspace_bytes());
        for _ in 0..3 {
            conv.convolve_complex(&mut workspace, &source, &mut potential);
            assert_eq!(buffers(&mut workspace), warm);
        }
        assert_eq!(workspace.passes, 4);
    }
}
