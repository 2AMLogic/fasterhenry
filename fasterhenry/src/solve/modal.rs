//! The numerics of the modal reduction of one connected block of the dense
//! internal-loop system. Private to [`mod@crate::solve`].
//!
//! For a block of the internal loops with its real matrices `R` (symmetric
//! positive definite) and `L` (symmetric positive semidefinite), the block's
//! share of the port impedance is `Z_ep(ω)ᵀ (R + jωL)⁻¹ Z_ep(ω)` with
//! `Z_ep(ω) = R_ep + jωL_ep`. The symmetric-definite reduction of the pencil
//! (Golub & Van Loan, *Matrix Computations*, 4th ed., §8.7) replaces the
//! frequency-dependent inverse by a fixed real basis:
//!
//! ```text
//! R = C Cᵀ,     A = C⁻¹ L C⁻ᵀ = Q Λ Qᵀ,     Λ = diag(λᵢ),  λᵢ ≥ 0,
//! (R + jωL)⁻¹ = C⁻ᵀ Q (I + jωΛ)⁻¹ Qᵀ C⁻¹,
//! ```
//!
//! so that, with the projections `U = Qᵀ C⁻¹ R_ep` and `W = Qᵀ C⁻¹ L_ep`,
//!
//! ```text
//! Z_ep(ω)ᵀ (R + jωL)⁻¹ Z_ep(ω) = S(ω)ᵀ (I + jωΛ)⁻¹ S(ω),     S(ω) = U + jωW,
//! ```
//!
//! an `O(m · p²)` sum at each frequency in place of an `O(m³)` factorization.
//! The eigenvalue `λᵢ` is the time constant of mode `i`: the term
//! `(1 + jωλᵢ)⁻¹` is the mode's admittance, resistive below `ω = 1/λᵢ` and
//! inductive above it. The sum is evaluated as its value at zero frequency
//! — taken from the direct LU, which rounds it at the level of the result
//! rather than of the cancelled terms ([`variation`]) — plus the change
//! since, so that the reduction is as accurate as the direct path near DC.
//! The internal loop currents of the block follow from the same basis,
//! `Z_ee⁻¹ Z_ep · I_p = B (I + jωΛ)⁻¹ S(ω) · I_p` with the back-transform
//! `B = C⁻ᵀ Q`, at `O(m² · p)` per frequency.
//!
//! # What is checked
//!
//! Every step is backward stable only for a symmetric-definite pencil, so the
//! reduction is *rejected* — and the caller keeps its direct LU path — when
//! the data does not behave like one ([`Rejection`]):
//!
//! * the Cholesky factorization of `R` fails (`R` not positive definite, or
//!   holding a non-finite entry);
//! * the bounded symmetric eigensolver does not converge within its
//!   iteration budget, or any of its outputs is not finite;
//! * an eigenvalue of `A` is significantly negative, where *significantly*
//!   is judged on the rounding scale of the computation:
//!   `λᵢ < −16 · m · eps · g · λ_max`, with `g = max cᵢᵢ / min cᵢᵢ` the
//!   dynamic range of the Cholesky factor's diagonal, a lower bound on the
//!   condition number that scales the rounding of the two triangular solves
//!   forming `A`. A negative eigenvalue inside that bound is rounding-level
//!   and is clamped to `0`, the value the pencil's positive semidefiniteness
//!   gives it exactly; `|1 + jωλ| ≥ 1` for real `λ` either way, so no
//!   evaluation divides by anything small.
//!
//! At evaluation, a non-finite result is likewise left to the caller's
//! direct path after assembly of the port impedance or current solution.

use nalgebra::linalg::{Cholesky, SymmetricEigen};
use nalgebra::DMatrix;
use num_complex::Complex;
use rayon::prelude::*;

/// Implicit-QR sweeps the eigensolver may spend in total, per unit of the
/// matrix order, before the reduction is rejected: the bound LAPACK's
/// `dsteqr` works with.
const EIGEN_ITERATIONS_PER_ORDER: usize = 30;

/// Rounding-level negativity tolerance, in units of `m · eps · g · λ_max`
/// (see the [module documentation](self)): about one rounding per order of
/// the two triangular solves that form the pencil and of the eigensolve.
const NEGATIVE_EIGENVALUE_ROUNDS: f64 = 16.0;

/// Why a block was not reduced. Each is a fallback condition: the block is
/// solved by the direct path instead.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Rejection {
    /// `R` did not factorize as `C Cᵀ`: not positive definite, or holding a
    /// non-finite entry.
    Cholesky,
    /// A factor, the pencil, an eigenvalue or an eigenvector was not finite.
    NonFinite,
    /// The eigensolver exhausted its iteration budget.
    EigenSolver,
    /// An eigenvalue of the pencil is negative beyond the rounding scale;
    /// the value is `λ / λ_max`.
    NegativeEigenvalue(f64),
}

impl std::fmt::Display for Rejection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Cholesky => write!(f, "the reduced resistance is not positive definite"),
            Self::NonFinite => write!(f, "a value of the reduction is not finite"),
            Self::EigenSolver => write!(f, "the eigensolver did not converge"),
            Self::NegativeEigenvalue(ratio) => write!(
                f,
                "a time constant is negative beyond rounding ({ratio:e} of the largest): the \
                 inductance is not positive semidefinite on the reduced basis"
            ),
        }
    }
}

/// Workspace estimates beyond the assembled mesh, in bytes. Reserve all final
/// blocks first so that parallel preparation and a subsequent direct fallback
/// can each fit alongside them.
pub(super) struct ReductionBudget {
    pub retained_bytes: usize,
    pub concurrent_blocks: usize,
}

impl ReductionBudget {
    pub(super) fn new(
        block_sizes: impl Iterator<Item = usize>,
        ports: usize,
        with_back_transform: bool,
        direct_bytes: usize,
        budget: usize,
    ) -> Option<Self> {
        // Count in u128 so estimates for allocated matrices also work on wasm32.
        let p = ports as u128;
        let block_header = std::mem::size_of::<super::ReducedBlock<'_>>() as u128;
        let mut retained = 0u128;
        let mut largest_scratch = 0u128;
        for size in block_sizes {
            let m = size as u128;
            // Eigenvalues, U and W, DC port matrix, optional back-transform.
            let elements = m + 2 * m * p + p * p + u128::from(with_back_transform) * m * m;
            retained += 8 * elements + block_header;
            // Extracted blocks, factors and transposes, the pencil, eigensolver
            // and parallel triangular-solve work arrays, plus the staged block.
            let work_elements = 8 * m * m + 6 * m * p + 4 * m + p * p;
            largest_scratch = largest_scratch.max(8 * work_elements + block_header);
        }
        let retained_bytes = usize::try_from(retained).ok()?;
        let free = budget.checked_sub(retained_bytes)?;
        let scratch = usize::try_from(largest_scratch).ok()?;
        if scratch != 0 && scratch.max(direct_bytes) > free {
            return None;
        }
        Some(Self {
            retained_bytes,
            concurrent_blocks: (free / scratch.max(1)).max(1),
        })
    }
}

/// One block's real, frequency-independent reduction.
#[derive(Debug)]
pub(super) struct BlockReduction {
    /// The clamped eigenvalues of `A`, in seconds, in the eigensolver's order.
    eigenvalues: Vec<f64>,
    /// `Qᵀ C⁻¹ R_ep`: `m × p`.
    u: DMatrix<f64>,
    /// `Qᵀ C⁻¹ L_ep`: `m × p`.
    w: DMatrix<f64>,
    /// `C⁻ᵀ Q` (`m × m`), the back-transform to internal loop currents;
    /// absent when the caller only evaluates impedances.
    back: Option<DMatrix<f64>>,
    /// The block's Schur complement at zero frequency,
    /// `R_epᵀ R⁻¹ R_ep` (`p × p`), by the direct path's own LU.
    dc: DMatrix<f64>,
}

/// Reduces one connected block: `r_ee` and `l_ee` its `m × m` internal
/// blocks, `r_ep` and `l_ep` its `m × p` couplings to the ports.
pub(super) fn reduce_block(
    r_ee: DMatrix<f64>,
    l_ee: &DMatrix<f64>,
    r_ep: &DMatrix<f64>,
    l_ep: &DMatrix<f64>,
    with_back_transform: bool,
) -> Result<BlockReduction, Rejection> {
    let iterations = EIGEN_ITERATIONS_PER_ORDER.saturating_mul(r_ee.nrows());
    reduce_block_within(r_ee, l_ee, r_ep, l_ep, with_back_transform, iterations)
}

/// [`reduce_block`] with an explicit iteration budget for the eigensolver.
fn reduce_block_within(
    r_ee: DMatrix<f64>,
    l_ee: &DMatrix<f64>,
    r_ep: &DMatrix<f64>,
    l_ep: &DMatrix<f64>,
    with_back_transform: bool,
    iterations: usize,
) -> Result<BlockReduction, Rejection> {
    let m = r_ee.nrows();
    let dc = crate::dense::lu_solve(r_ee.clone(), r_ep)
        .map(|solved| r_ep.transpose() * solved)
        .ok_or(Rejection::Cholesky)?;
    let c = Cholesky::new(r_ee).ok_or(Rejection::Cholesky)?.unpack();
    if !c.iter().all(|v| v.is_finite()) {
        return Err(Rejection::NonFinite);
    }
    let c_t = c.transpose();
    let (largest, smallest) = c
        .diagonal()
        .iter()
        .fold((0.0_f64, f64::INFINITY), |(hi, lo), &v| {
            (hi.max(v), lo.min(v))
        });
    let growth = largest / smallest;

    let a = pencil(&c_t, l_ee);
    if !a.iter().all(|v| v.is_finite()) {
        return Err(Rejection::NonFinite);
    }
    let eigen =
        SymmetricEigen::try_new(a, f64::EPSILON, iterations).ok_or(Rejection::EigenSolver)?;
    let q = eigen.eigenvectors;
    if !q.iter().all(|v| v.is_finite()) {
        return Err(Rejection::NonFinite);
    }

    let computed: Vec<f64> = eigen.eigenvalues.as_slice().to_vec();
    let scale = computed
        .iter()
        .fold(0.0_f64, |scale, &v| scale.max(v.abs()));
    let tolerance = NEGATIVE_EIGENVALUE_ROUNDS * m as f64 * f64::EPSILON * growth * scale;
    let mut eigenvalues = Vec::with_capacity(m);
    for &lambda in &computed {
        if !lambda.is_finite() {
            return Err(Rejection::NonFinite);
        }
        if lambda < -tolerance {
            let ratio = lambda / if scale > 0.0 { scale } else { 1.0 };
            return Err(Rejection::NegativeEigenvalue(ratio));
        }
        eigenvalues.push(lambda.max(0.0));
    }

    let u = q.transpose() * solve_lower(&c_t, r_ep.clone());
    let w = q.transpose() * solve_lower(&c_t, l_ep.clone());
    let back = with_back_transform.then(|| solve_transpose(&c, q));
    if ![&u, &w, &dc]
        .into_iter()
        .chain(back.iter())
        .all(|matrix| matrix.iter().all(|v| v.is_finite()))
    {
        return Err(Rejection::NonFinite);
    }
    Ok(BlockReduction {
        eigenvalues,
        u,
        w,
        back,
        dc,
    })
}

/// `C⁻¹ L C⁻ᵀ`, the inductance in the basis that makes the resistance the
/// identity. Only the symmetry of the exact result is used: the two solves
/// round differently, so the two triangles are averaged.
fn pencil(c_t: &DMatrix<f64>, l: &DMatrix<f64>) -> DMatrix<f64> {
    let m = c_t.nrows();
    let y = solve_lower(c_t, l.clone());
    let a_t = solve_lower(c_t, y.transpose());
    DMatrix::from_fn(m, m, |i, j| 0.5 * (a_t[(j, i)] + a_t[(i, j)]))
}

/// Right-hand sides solved per block in [`solve_lower`]: wide enough for the
/// row-wise updates to vectorize and to amortize a pass over `c`.
const RHS_BLOCK: usize = 64;

/// `C⁻¹ · b` for the lower-triangular `c`, given its transpose `c_t` (row `i`
/// of `c` is the contiguous slice `c_t[i·m..i·m + m]`), overwriting `b`:
/// one row-oriented forward substitution per column,
/// `x_i = (b_i − Σ_{j<i} c_{ij} x_j) / c_{ii}`, the form with a
/// componentwise backward error. The column-oriented form is as stable in
/// the norm but not component by component. Columns are solved in blocks of
/// [`RHS_BLOCK`], the blocks in parallel; within a column the arithmetic is
/// a fixed sequence, so the result does not depend on the number of threads.
fn solve_lower(c_t: &DMatrix<f64>, mut x: DMatrix<f64>) -> DMatrix<f64> {
    let m = x.nrows();
    let c_t = c_t.as_slice();
    x.as_mut_slice()
        .par_chunks_mut(m * RHS_BLOCK)
        .for_each(|chunk| {
            let columns = chunk.len() / m;
            // The block's solution, row-major: row `j` is read `m − j` times.
            let mut rows = vec![0.0; m * columns];
            for i in 0..m {
                let row = &c_t[i * m..i * m + i];
                let (done, todo) = rows.split_at_mut(i * columns);
                let acc = &mut todo[..columns];
                for (k, acc) in acc.iter_mut().enumerate() {
                    *acc = chunk[k * m + i];
                }
                for (j, &c_ij) in row.iter().enumerate() {
                    let x_j = &done[j * columns..(j + 1) * columns];
                    for (acc, &x) in acc.iter_mut().zip(x_j) {
                        *acc -= c_ij * x;
                    }
                }
                let diagonal = c_t[i * m + i];
                for acc in acc.iter_mut() {
                    *acc /= diagonal;
                }
            }
            for k in 0..columns {
                for i in 0..m {
                    chunk[k * m + i] = rows[i * columns + k];
                }
            }
        });
    x
}

/// `C⁻ᵀ · b` for the lower-triangular `c`: `Cᵀ X = B`, overwriting `b`: one
/// back substitution per column, in parallel over the columns; the mirror
/// image of [`solve_lower`], in the same row-oriented form.
fn solve_transpose(c: &DMatrix<f64>, mut x: DMatrix<f64>) -> DMatrix<f64> {
    let m = c.nrows();
    let c = c.as_slice();
    x.as_mut_slice()
        .par_chunks_mut(m)
        .for_each(|column| back_substitute(c, column));
    x
}

/// Back substitution of `Cᵀ x = x` in place: `x_k ← (x_k − Σ_{i>k} c_{ik}
/// x_i) / c_kk`, the column `k` of `c` below its diagonal read contiguously.
fn back_substitute(c: &[f64], x: &mut [f64]) {
    let m = x.len();
    for k in (0..m).rev() {
        let column = &c[k * m..(k + 1) * m];
        let mut sum = x[k];
        for (xi, &cik) in x[k + 1..].iter().zip(&column[k + 1..]) {
            sum -= cik * xi;
        }
        x[k] = sum / column[k];
    }
}

/// Entry `(j, k)` of the block's Schur complement at `omega`, less its
/// entry at zero frequency, divided by the mode's admittance
/// `(1 + jωλ)⁻¹`: `jω (uⱼ w_k + wⱼ u_k − λ uⱼ u_k) − ω² wⱼ w_k`, i.e.
/// `(uⱼ + jω wⱼ)(u_k + jω w_k) − (1 + jωλ) uⱼ u_k`.
///
/// Evaluating the complement as *its DC value plus this change* is what
/// keeps the reduction accurate near DC. The DC value itself is a difference
/// of numbers as large as `R_pp`: for a bundle of thin filaments the port
/// loop's resistance exceeds the bundle's by four orders of magnitude or
/// more, and the modal sum of the DC terms, each of that size, rounds at
/// `eps · R_pp` — an `eps · R_pp / R_dc` relative error, `1e-10` on the
/// crate's skin-depth-graded fixture. The direct LU reaches `eps · R_dc`
/// there and supplies the value; the change since DC is a sum of terms that
/// vanish with `ω`, so it rounds in proportion to what it computes.
#[inline]
fn variation(omega: f64, lambda: f64, u_j: f64, u_k: f64, w_j: f64, w_k: f64) -> Complex<f64> {
    Complex::new(
        -omega * omega * w_j * w_k,
        omega * (u_j * w_k + w_j * u_k - lambda * u_j * u_k),
    )
}

/// `(1 + jx)⁻¹` as `(1 − jx) / (1 + x²)`: a real denominator keeps the
/// result's relative accuracy at every `x`.
fn admittance(x: f64) -> Complex<f64> {
    let denominator = 1.0 + x * x;
    Complex::new(1.0 / denominator, -x / denominator)
}

impl BlockReduction {
    /// The eigenvalues, `U`, `W` and the DC port matrix, read-only, for
    /// [the modal circuit](super::broadband).
    pub(super) fn parts(&self) -> (&[f64], &DMatrix<f64>, &DMatrix<f64>, &DMatrix<f64>) {
        (&self.eigenvalues, &self.u, &self.w, &self.dc)
    }

    /// Overwrites one eigenvalue, for tests of the degenerate modes.
    #[cfg(test)]
    pub(super) fn set_eigenvalue(&mut self, i: usize, value: f64) {
        self.eigenvalues[i] = value;
    }

    /// Subtracts the block's share of `Z_pe · Z_ee⁻¹ · Z_ep` at `omega` from
    /// `z` (`p × p`), in two parts: its value at zero frequency from the
    /// direct path, then the change since, as a sum of small terms — see
    /// [`variation`]. The caller checks the final port matrix.
    pub(super) fn subtract_schur_complement(&self, omega: f64, z: &mut DMatrix<Complex<f64>>) {
        let (m, p) = (self.u.nrows(), self.u.ncols());
        for k in 0..p {
            for j in 0..p {
                let mut sum = Complex::ZERO;
                for i in 0..m {
                    sum += admittance(omega * self.eigenvalues[i])
                        * variation(
                            omega,
                            self.eigenvalues[i],
                            self.u[(i, j)],
                            self.u[(i, k)],
                            self.w[(i, j)],
                            self.w[(i, k)],
                        );
                }
                z[(j, k)] -= Complex::new(self.dc[(j, k)], 0.0);
                z[(j, k)] -= sum;
            }
        }
    }

    /// Writes the block's share of `Z_ee⁻¹ · Z_ep · x` at `omega` for the
    /// port-current column `x` (one entry per port) into `out`, the block's
    /// internal loop currents in its own order: `B (I + jωΛ)⁻¹ S(ω) x`.
    /// `false` if the result is not finite; needs the back-transform.
    pub(super) fn solve_modal(
        &self,
        omega: f64,
        x: &[Complex<f64>],
        out: &mut [Complex<f64>],
    ) -> bool {
        let Some(back) = &self.back else {
            return false;
        };
        let (m, p) = (self.u.nrows(), self.u.ncols());
        debug_assert_eq!(out.len(), m);
        debug_assert_eq!(x.len(), p);
        let (u, w, b) = (self.u.as_slice(), self.w.as_slice(), back.as_slice());
        let mut y = vec![Complex::ZERO; m];
        for (i, y) in y.iter_mut().enumerate() {
            let mut s_i = Complex::ZERO;
            for j in 0..p {
                s_i += Complex::new(u[j * m + i], omega * w[j * m + i]) * x[j];
            }
            *y = admittance(omega * self.eigenvalues[i]) * s_i;
        }
        out.fill(Complex::ZERO);
        for (k, &yk) in y.iter().enumerate() {
            for (o, &bka) in out.iter_mut().zip(&b[k * m..(k + 1) * m]) {
                *o += bka * yk;
            }
        }
        out.iter().all(|v| v.is_finite())
    }
}

#[cfg(test)]
mod tests;
