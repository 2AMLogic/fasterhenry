//! The broadband circuit of the matrix-free system.
//!
//! # Method
//!
//! A multipoint moment-matching reduction by congruence, the block rational
//! Arnoldi method of I. M. Elfadel and D. D. Ling, "A block rational Arnoldi
//! algorithm for multipoint passive model-order reduction of multiport RLC
//! networks", *Proc. ICCAD*, 1997, which carries the passive projection of
//! PRIMA (A. Odabasioglu, M. Celik and L. T. Pileggi, *IEEE Trans. CAD* 17(8),
//! 1998) to several expansion points. With `R_ee = M_e R M_eᵀ`,
//! `L_ee = M_e L M_eᵀ`, the basis `V` of internal loop currents spans
//!
//! ```text
//! (R_ee + σ_k L_ee)⁻¹ (R_ep + σ_k L_ep)
//! ```
//!
//! over real shifts `σ_k ≥ 0`: zero, `2π` times the upper and lower edges of
//! the band, then the midpoints between them on a logarithmic scale, halving
//! the spacing level by level. (The lower edge is taken at least three decades
//! below the upper one, and at most eight.)
//! Each is one GMRES solve per port of a real symmetric positive definite
//! operator. The projected impedance equals the full one, with its first
//! derivative, at every shift (the system is symmetric), so the DC resistance
//! and low-frequency inductance are exact to the accuracy of the solves. `V`
//! is made orthonormal in the `R_ee` product, on the branch vectors, and
//! directions already in it are deflated.
//!
//! The eigendecomposition of `Vᵀ L_ee V` (the same code as one block of the
//! dense [`ModalReduction`](super::super::ModalReduction)) turns the projected
//! system into the circuit form of [`super`], and modes the band does not need
//! are left out by the same greedy static condensation.
//!
//! Only operator products and `V`, `L_ee V` (internal loops × basis size) are
//! held: neither `L` nor `L_ee` is formed. The basis is bounded by
//! [`MAX_BASIS`] and a memory budget; it can span every internal loop only
//! for a system small enough to have no more than that. Outside that budget,
//! for `p` ports, are the `p × p` qualification samples and, when modes are
//! left out, their accumulated error: `p (p + 1) / 2` complex numbers on each
//! selection point.
//!
//! # Passivity
//!
//! The projected matrices are `Tᵀ R T` and `Tᵀ L T` with `T = diag(I, V)`,
//! and condensing modes out is a further congruence, so the circuit is passive
//! whenever the mesh matrices are positive semidefinite on the range of `T`.
//! `R` is the exact sparse resistance. `L` here is the pFFT operator, which is
//! only approximately the (positive semidefinite) partial inductance and only
//! approximately symmetric, so the congruence argument does not by itself
//! cover it. A negative or non-finite diagonal entry is an error
//! ([`BroadbandError::InvalidDiagonal`]), checked before the coupling bounds
//! take its square root. The projected inductance is symmetrized, a time
//! constant negative beyond rounding is an error
//! ([`BroadbandError::ReductionRejected`]), and the smallest scaled
//! eigenvalues of the returned circuit's full `R` and `L` are computed: below
//! `−1e-9` it is not returned ([`BroadbandError::NotPassive`]). The guarantee
//! is that check, on the very matrices returned.
//!
//! # Qualification and sampling
//!
//! Shifts are added until the reduction changes by at most a quarter of the
//! target `max(tolerance, 1e-9)` on [`SELECTION_POINTS_PER_DECADE`] points per
//! decade (no solves: the reduced system is evaluated), or the basis cannot
//! grow. Modes are then chosen on those points to half the requested
//! tolerance, and the circuit is **qualified** against
//! [`IterativeSystem::impedance`], a separate complex GMRES solve that shares
//! only the operator with the reduction, at
//!
//! * both band edges `fmin` (DC included) and `fmax`, and
//! * [`CHECK_POINTS_PER_DECADE`] logarithmically spaced points per decade
//!   between them, down to `fmax · 1e-8` at the lowest.
//!
//! `max_error` is the largest error over exactly these samples, in the
//! measure of [`super`]; success means it is at most the target. A circuit
//! that fails gets further shifts. Frequencies between the samples are not
//! proven to be within the tolerance. The reference is the iterative
//! impedance, so neither the pFFT approximation nor the GMRES tolerance is
//! part of `max_error`.

use std::f64::consts::TAU;

use nalgebra::{DMatrix, DMatrixView, SymmetricEigen};
use num_complex::Complex;

use super::super::{modal, SolveError, SWEEP_MEMORY_BUDGET_BYTES};
use super::{
    band_samples, check_diagonal, BroadbandCircuit, BroadbandError, ModeCircuit, Modes, Sample,
    Scale, BROADBAND_ROUNDING_FLOOR, CHECK_POINTS_PER_DECADE, SELECTION_POINTS_PER_DECADE,
};
use crate::pfft::PfftWorkspace;
use crate::IterativeSystem;

/// The most basis vectors a reduction holds: the dense eigenproblems of this
/// order are the largest it solves.
const MAX_BASIS: usize = 2000;

/// Halvings of the logarithmic shift spacing before the shifts run out
/// (`2^6 + 2` of them, DC included).
const SHIFT_LEVELS: u32 = 6;

/// Shifts and qualification samples go down to this fraction of the band's
/// upper edge; below it the circuit's DC value and slope, both exact, decide.
const LOWEST_FRACTION: f64 = 1e-8;

/// The shifts span at least from this fraction of the upper edge to the edge,
/// however narrow the band.
const NARROWEST_FRACTION: f64 = 1e-3;

/// A new vector whose part outside the basis is smaller than this fraction of
/// it is deflated: the solves do not resolve it.
const DEFLATION: f64 = 1e-8;

/// The real shifts, rad/s, in the order they are used.
fn shifts(fmin: f64, fmax: f64) -> Vec<f64> {
    // A real shift only matches the response near its own frequency on the
    // imaginary axis: a narrow band needs shifts from below it too.
    let low = fmin
        .max(fmax * LOWEST_FRACTION)
        .min(fmax * NARROWEST_FRACTION)
        // Both products underflow to zero for a tiny `fmax`.
        .max(f64::MIN_POSITIVE)
        .min(fmax);
    let mut shifts = vec![0.0, TAU * fmax, TAU * low];
    for level in 1..=SHIFT_LEVELS {
        let parts = 1u32 << level;
        shifts.extend(
            (1..parts)
                .step_by(2)
                .map(|i| TAU * low * (fmax / low).powf(f64::from(i) / f64::from(parts))),
        );
    }
    shifts
}

/// The largest basis for `internal` loops and `branches` filaments: `V`,
/// `L_ee V` and the weighted branch vectors, and some sixteen square work
/// matrices of the basis order, within the budget.
fn capacity(internal: usize, branches: usize) -> usize {
    let column = 8.0 * (2.0 * internal as f64 + branches as f64);
    let square = 8.0 * 16.0;
    let budget = SWEEP_MEMORY_BUDGET_BYTES as f64;
    let fits = ((column * column + 4.0 * square * budget).sqrt() - column) / (2.0 * square);
    (fits as usize).min(MAX_BASIS).min(internal)
}

/// An `R_ee`-orthonormal basis of internal loop currents.
struct Basis {
    internal: usize,
    capacity: usize,
    /// `V`, column by column.
    v: Vec<f64>,
    /// `L_ee V`, column by column.
    lv: Vec<f64>,
    /// `√R M_eᵀ V`: orthonormal in the Euclidean product.
    q: Vec<Vec<f64>>,
}

impl Basis {
    fn len(&self) -> usize {
        self.q.len()
    }

    /// Adds the directions of `solved` not yet in the basis.
    fn extend(
        &mut self,
        system: &IterativeSystem,
        workspace: &mut PfftWorkspace,
        solved: &DMatrix<f64>,
    ) {
        let first = self.len();
        for column in solved.column_iter() {
            if self.len() == self.capacity {
                break;
            }
            let mut x = column.as_slice().to_vec();
            let mut q = system.resistive_branches(&x);
            let before = norm(&q);
            // Gram-Schmidt twice. `q` is recomputed from `x` before the
            // second pass and before it is kept: updated alongside `x` it
            // drifts from `√R M_eᵀ x` by the rounding that cancellation
            // magnifies, more with every vector built on the last.
            for _ in 0..2 {
                for (k, basis) in self.q.iter().enumerate() {
                    let overlap: f64 = q.iter().zip(basis).map(|(a, b)| a * b).sum();
                    for (q, b) in q.iter_mut().zip(basis) {
                        *q -= overlap * b;
                    }
                    let v = &self.v[k * self.internal..][..self.internal];
                    for (x, v) in x.iter_mut().zip(v) {
                        *x -= overlap * v;
                    }
                }
                q = system.resistive_branches(&x);
            }
            let after = norm(&q);
            if !(after.is_finite() && after > DEFLATION * before) {
                continue;
            }
            self.v.extend(x.iter().map(|x| x / after));
            self.q.push(q.into_iter().map(|q| q / after).collect());
        }
        let added = self.len() - first;
        if added > 0 {
            let new =
                DMatrix::from_column_slice(self.internal, added, &self.v[first * self.internal..]);
            let product = system.apply_inductance(workspace, &new);
            self.lv.extend_from_slice(product.as_slice());
        }
    }

    /// The projected system in the circuit's mode form.
    fn modes(&self, system: &IterativeSystem) -> Result<Modes, BroadbandError> {
        let (r_pp, _, r_ep, l_ep) = system.port_blocks();
        let (m, k, p) = (self.internal, self.len(), r_pp.nrows());
        if k == 0 {
            return Ok(Modes::new(
                r_pp.clone(),
                Vec::new(),
                DMatrix::zeros(0, p),
                DMatrix::zeros(0, p),
            ));
        }
        let v = DMatrixView::from_slice(&self.v, m, k);
        let lv = DMatrixView::from_slice(&self.lv, m, k);
        // The identity to rounding; the reduction uses it as computed.
        let r = DMatrix::from_fn(k, k, |i, j| {
            self.q[i].iter().zip(&self.q[j]).map(|(a, b)| a * b).sum()
        });
        let l = v.tr_mul(&lv);
        let l = (&l + l.transpose()) * 0.5;
        let reduction = modal::reduce_block(r, &l, &v.tr_mul(r_ep), &v.tr_mul(l_ep), false)
            .map_err(|rejection| BroadbandError::ReductionRejected {
                reason: rejection.to_string(),
            })?;
        let (eigenvalues, u, w, dc) = reduction.parts();
        Ok(Modes::new(
            r_pp - dc,
            eigenvalues.to_vec(),
            u.clone(),
            w.clone(),
        ))
    }
}

fn norm(x: &[f64]) -> f64 {
    x.iter().map(|x| x * x).sum::<f64>().sqrt()
}

/// Errors unless `R` and `L` of `circuit` are positive semidefinite to the
/// rounding floor.
fn check_passive(circuit: &ModeCircuit) -> Result<(), BroadbandError> {
    for (name, matrix) in [
        ("resistance", circuit.resistance_matrix()),
        ("inductance", circuit.inductance_matrix()),
    ] {
        check_diagonal(name, &matrix)?;
        let n = matrix.nrows();
        let d: Vec<f64> = (0..n)
            .map(|i| match matrix[(i, i)] {
                v if v > 0.0 => v.sqrt().recip(),
                _ => 1.0,
            })
            .collect();
        let scaled = DMatrix::from_fn(n, n, |i, j| d[i] * matrix[(i, j)] * d[j]);
        let smallest = if scaled.iter().all(|v| v.is_finite()) {
            SymmetricEigen::try_new(scaled, f64::EPSILON, 30 * n.max(1))
                .map_or(f64::NAN, |eigen| eigen.eigenvalues.min())
        } else {
            f64::NAN
        };
        if smallest.is_nan() || smallest < -BROADBAND_ROUNDING_FLOOR {
            return Err(BroadbandError::NotPassive {
                matrix: name,
                smallest,
            });
        }
    }
    Ok(())
}

impl IterativeSystem {
    /// The modal circuit that reproduces
    /// [`impedance`](Self::impedance) from `fmin` to `fmax` hertz within
    /// `tolerance`, built without any dense assembly: the matrix-free
    /// counterpart of
    /// [`MeshSystem::broadband_circuit`](crate::MeshSystem::broadband_circuit).
    /// The method, the sampled frequencies and the passivity check are
    /// described in the source module `solve/broadband/iterative.rs`.
    ///
    /// The kept modes number `circuit.time_constants().len()`;
    /// [`total_modes`](BroadbandCircuit::total_modes) is the size of the
    /// Krylov basis they were chosen from — the modes of the *reduced* system,
    /// at most (and usually far fewer than) the internal loops.
    ///
    /// Success means `max_error <= max(tolerance, BROADBAND_ROUNDING_FLOOR)`.
    /// A tolerance of zero, or below the floor, therefore asks for the floor;
    /// zero additionally keeps every mode of the basis (not, as on the dense
    /// path, every mode of the system). If the floor cannot be reached the
    /// call is an error. A GMRES tolerance looser than the request typically
    /// cannot meet it.
    ///
    /// # Errors
    ///
    /// [`BroadbandError`]; a GMRES solve that misses its tolerance, in the
    /// reduction or the qualification, is [`BroadbandError::Solve`]. No
    /// circuit is returned on any error.
    pub fn broadband_circuit(
        &self,
        fmin: f64,
        fmax: f64,
        tolerance: f64,
    ) -> Result<BroadbandCircuit, BroadbandError> {
        let internal = self.counts().internal_meshes;
        let capacity = capacity(internal, self.filaments().len());
        build(self, (fmin, fmax), tolerance, capacity, |f| {
            self.impedance(f)
        })
    }
}

/// [`IterativeSystem::broadband_circuit`] with the basis bounded by
/// `capacity` and the qualification's `reference` given.
fn build(
    system: &IterativeSystem,
    (fmin, fmax): (f64, f64),
    tolerance: f64,
    capacity: usize,
    reference: impl Fn(f64) -> Result<DMatrix<Complex<f64>>, SolveError>,
) -> Result<BroadbandCircuit, BroadbandError> {
    if !(fmin >= 0.0 && fmin <= fmax && fmax > 0.0 && fmax.is_finite()) {
        return Err(BroadbandError::InvalidBand(fmin, fmax));
    }
    if !(tolerance >= 0.0 && tolerance.is_finite()) {
        return Err(BroadbandError::InvalidTolerance(tolerance));
    }
    let target = tolerance.max(BROADBAND_ROUNDING_FLOOR);
    let (_, l_pp, r_ep, l_ep) = system.port_blocks();
    let internal = r_ep.nrows();
    let frequencies = band_samples(fmin, fmax, SELECTION_POINTS_PER_DECADE, 0.0);

    let mut basis = Basis {
        internal,
        capacity,
        v: Vec::new(),
        lv: Vec::new(),
        q: Vec::new(),
    };
    let mut workspace = PfftWorkspace::default();
    // The previous reduction, compared on the selection points.
    let mut previous: Option<ModeCircuit> = None;
    // The qualification samples, solved when first needed.
    let mut qualification: Option<Vec<Sample>> = None;
    let shifts = shifts(fmin, fmax);
    for (step, &shift) in shifts.iter().enumerate() {
        if basis.len() < capacity {
            let rhs = r_ep + l_ep * shift;
            let solved = system.solve_shifted_columns(shift, &rhs)?;
            basis.extend(system, &mut workspace, &solved);
        }
        // With no basis after DC and the upper edge, more shifts may still
        // find one; only a full basis or the last shift is final.
        let last = basis.len() == capacity || step + 1 == shifts.len();

        let modes = basis.modes(system)?;
        let every = vec![true; modes.time_constants.len()];
        let full = modes.keep(l_pp, &every)?;
        // One port matrix at a time: a grid of them does not fit for many
        // ports.
        let sample = |circuit: &ModeCircuit, frequency: f64| Sample {
            frequency,
            z: circuit.impedance(frequency),
        };
        let settled = previous.as_ref().is_some_and(|previous| {
            frequencies
                .iter()
                .all(|&f| sample(previous, f).error(&full) <= 0.25 * target)
        });
        if !(settled || last) {
            previous = Some(full);
            continue;
        }

        if qualification.is_none() {
            qualification = Some(qualification_samples(fmin, fmax, &reference)?);
        }
        let worst = |circuit: &ModeCircuit| {
            qualification
                .iter()
                .flatten()
                .fold(0.0_f64, |e, sample| e.max(sample.error(circuit)))
        };
        let scales: Vec<Scale> = frequencies
            .iter()
            .map(|&f| sample(&full, f).scale())
            .collect();
        let mut circuit = modes.keep(l_pp, &modes.choose(&scales, 0.5 * tolerance))?;
        let mut max_error = worst(&circuit);
        if max_error > target && last {
            circuit = full.clone();
            max_error = worst(&circuit);
        }
        if max_error <= target {
            check_passive(&circuit)?;
            return Ok(BroadbandCircuit {
                circuit,
                total_modes: modes.time_constants.len(),
                band_hz: (fmin, fmax),
                tolerance,
                max_error,
            });
        }
        if last {
            return Err(BroadbandError::ToleranceNotMet {
                measured: max_error,
                tolerance,
            });
        }
        previous = Some(full);
    }
    unreachable!("the last shift returns")
}

/// The reference impedance at the qualification frequencies of the
/// [module documentation](self).
fn qualification_samples(
    fmin: f64,
    fmax: f64,
    reference: &impl Fn(f64) -> Result<DMatrix<Complex<f64>>, SolveError>,
) -> Result<Vec<Sample>, SolveError> {
    let low = fmin.max(fmax * LOWEST_FRACTION);
    let mut frequencies = band_samples(low, fmax, CHECK_POINTS_PER_DECADE, 0.37);
    if fmin < low {
        frequencies.push(fmin);
    }
    frequencies
        .into_iter()
        .map(|frequency| reference(frequency).map(|z| Sample { frequency, z }))
        .collect()
}

#[cfg(test)]
mod tests;
