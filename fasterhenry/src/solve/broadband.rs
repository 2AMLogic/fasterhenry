//! The modal reduction read as a lumped circuit, valid over a frequency
//! band.
//!
//! # The circuit
//!
//! [`ModalReduction`] gives the port impedance as
//!
//! ```text
//! Z(ω) = R_pp + jω L_pp − Σᵢ sᵢ sᵢᵀ / (1 + jωλᵢ),     sᵢ = uᵢ + jω wᵢ,
//! ```
//!
//! with `uᵢ`, `wᵢ` the rows of `U`, `W` (one entry per port). That is the
//! impedance seen at the ports of the circuit in which mode `i` is a closed
//! loop of resistance 1 Ω and self inductance `λᵢ`, coupled to port `j` by
//! the mutual resistance `U_ij` and the mutual inductance `W_ij`:
//!
//! ```text
//! R = ⎡ R_pp  Uᵀ ⎤     L = ⎡ L_pp  Wᵀ ⎤
//!     ⎣ U     I  ⎦         ⎣ W     Λ  ⎦
//! ```
//!
//! Both are congruences of the mesh matrices `M R_b Mᵀ` and `M L_b Mᵀ`, so
//! they are positive semidefinite.
//!
//! # Leaving modes out
//!
//! Simply opening the loop of a mode would raise the DC resistance by
//! `uᵢ uᵢᵀ`, however fast the mode is. A mode left out is instead held at
//! its low-frequency current `−uᵢᵀ I_p` (static condensation), which folds
//! it into the port terms:
//!
//! ```text
//! R' = R_pp − Σ_out uᵢ uᵢᵀ,     L' = L_pp − Σ_out (uᵢ wᵢᵀ + wᵢ uᵢᵀ − λᵢ uᵢ uᵢᵀ).
//! ```
//!
//! **Positive semidefiniteness.** Let `T` map the currents of the kept
//! circuit (ports and kept modes) to those of the full one: the identity on
//! the kept entries, and the row `−uᵢᵀ` on the port currents for each mode
//! left out. `T` has full column rank, and `R' = Tᵀ R T`, `L' = Tᵀ L T` (the
//! kept blocks `I`, `Λ`, `U`, `W` are unchanged, since `R` and `L` do not
//! couple one mode to another). A congruence preserves positive
//! semidefiniteness, so the kept circuit is passive whichever modes are left
//! out.
//!
//! Numerically, rounding aside: the smallest eigenvalue of `D^-½ M D^-½`,
//! `D` the diagonal of `M` = `R'` or `L'` (ones where it is zero), is at
//! least `−1e-9`; the tests check that bound.
//!
//! **Error.** Expanding both sides,
//!
//! ```text
//! Z'(ω) − Z(ω) = −Σ_out ω² vᵢ vᵢᵀ / (1 + jωλᵢ),     vᵢ = wᵢ − λᵢ uᵢ,
//! ```
//!
//! which vanishes like `ω²`: DC resistance and low-frequency inductance are
//! exact for every choice of modes. Each term grows with `ω`.
//!
//! # The error measure
//!
//! At one frequency the error of an impedance `Z'` against `Z` is
//! `max_{jk} |Z'_jk − Z_jk| / √(|Z_jj| |Z_kk|)`: for one port the relative
//! error of the complex impedance; for several, each entry on the scale of
//! its two driving points, so that a vanishing mutual does not make it
//! ill-defined. It bounds the error of the complex impedance, not of `R`
//! alone: where `ωL ≫ R` the relative error of `R` is larger.
//!
//! The band is sampled logarithmically. Modes are chosen on
//! [`SELECTION_POINTS_PER_DECADE`] points per decade against the reduction's
//! own impedance; the chosen circuit is then measured there and, on
//! [`CHECK_POINTS_PER_DECADE`] other points per decade, against
//! [`MeshSystem::impedance`], whose direct LU shares nothing with the
//! circuit. The reported error is the largest of all of these. Frequencies
//! between the samples are not proven to be within it; the error is a smooth
//! function of `log f` on the scale of the sampling.
//!
//! # The iterative path
//!
//! [`IterativeSystem::broadband_circuit`](crate::IterativeSystem::broadband_circuit)
//! builds the same kind of circuit, against
//! [`IterativeSystem::impedance`](crate::IterativeSystem::impedance) as the
//! reference, from the matrix-free system: a passive moment-matching
//! reduction on a Krylov basis, never forming the dense blocks. The method,
//! its sampling and how it keeps passivity with the approximate operator are
//! documented in `solve/broadband/iterative.rs` (private to the crate).

use std::f64::consts::TAU;

use nalgebra::DMatrix;
use num_complex::Complex;

use super::{MeshSystem, ModalReduction, SolveError};

/// Samples per decade on which modes are chosen.
pub const SELECTION_POINTS_PER_DECADE: usize = 50;

/// Samples per decade, between the selection points, at which the chosen
/// circuit is measured against the direct solve (each costs one LU).
pub const CHECK_POINTS_PER_DECADE: usize = 8;

/// The error that rounding alone may reach: a requested tolerance below this
/// is met if the measured error is below this.
pub const BROADBAND_ROUNDING_FLOOR: f64 = 1e-9;

/// Time constants at or below this many `m · eps` of the slowest one are
/// rounding, and are taken as zero: a resistive loop with no inductance.
const ZERO_TIME_CONSTANT_ROUNDS: f64 = 16.0;

/// The largest coupling coefficient a circuit holds; rounding can put an
/// exact `|k| ≤ 1` a hair above 1.
const MAX_COUPLING: f64 = 1.0 - 1e-12;

/// A band from DC is sampled logarithmically down to this fraction of its
/// upper edge.
const LOWEST_SAMPLE: f64 = 1e-12;

/// A modal circuit: the ports' own `R` and `L`, and one 1 Ω loop per mode
/// coupled to them (see the [module documentation](self)). Built by
/// [`ModalReduction::mode_circuit`] or [`MeshSystem::broadband_circuit`].
#[derive(Clone, Debug)]
pub struct ModeCircuit {
    port_resistance: DMatrix<f64>,
    port_inductance: DMatrix<f64>,
    time_constants: Vec<f64>,
    coupling_resistance: DMatrix<f64>,
    coupling_inductance: DMatrix<f64>,
}

impl ModeCircuit {
    /// Number of ports.
    pub fn ports(&self) -> usize {
        self.port_resistance.nrows()
    }

    /// The ports' resistance matrix (`p × p`), ohms.
    pub fn port_resistance(&self) -> &DMatrix<f64> {
        &self.port_resistance
    }

    /// The ports' inductance matrix (`p × p`), henries.
    pub fn port_inductance(&self) -> &DMatrix<f64> {
        &self.port_inductance
    }

    /// Each mode's self inductance `λ` in henries — its time constant in
    /// seconds, the loop resistance being 1 Ω. Zero for a mode without
    /// inductance, whose mutual inductances are then zero too.
    pub fn time_constants(&self) -> &[f64] {
        &self.time_constants
    }

    /// `U` (`m × p`): mutual resistance of mode `i` and port `j`, ohms.
    pub fn coupling_resistance(&self) -> &DMatrix<f64> {
        &self.coupling_resistance
    }

    /// `W` (`m × p`): mutual inductance of mode `i` and port `j`, henries.
    pub fn coupling_inductance(&self) -> &DMatrix<f64> {
        &self.coupling_inductance
    }

    /// The full `(p + m)` resistance matrix, ports first.
    pub fn resistance_matrix(&self) -> DMatrix<f64> {
        self.full(&self.port_resistance, &self.coupling_resistance, |_| 1.0)
    }

    /// The full `(p + m)` inductance matrix, ports first.
    pub fn inductance_matrix(&self) -> DMatrix<f64> {
        self.full(&self.port_inductance, &self.coupling_inductance, |i| {
            self.time_constants[i]
        })
    }

    fn full(
        &self,
        ports: &DMatrix<f64>,
        coupling: &DMatrix<f64>,
        mode: impl Fn(usize) -> f64,
    ) -> DMatrix<f64> {
        let (m, p) = (self.time_constants.len(), self.ports());
        DMatrix::from_fn(p + m, p + m, |a, b| match (a < p, b < p) {
            (true, true) => ports[(a, b)],
            (false, true) => coupling[(a - p, b)],
            (true, false) => coupling[(b - p, a)],
            (false, false) if a == b => mode(a - p),
            (false, false) => 0.0,
        })
    }

    /// The impedance at the ports of this circuit, ohms, at `frequency`
    /// hertz: what a circuit simulator computes from it.
    pub fn impedance(&self, frequency: f64) -> DMatrix<Complex<f64>> {
        let omega = TAU * frequency;
        let (u, w) = (&self.coupling_resistance, &self.coupling_inductance);
        let mut z = DMatrix::from_fn(self.ports(), self.ports(), |j, k| {
            Complex::new(
                self.port_resistance[(j, k)],
                omega * self.port_inductance[(j, k)],
            )
        });
        for (i, &lambda) in self.time_constants.iter().enumerate() {
            // `inv` squares the magnitude, which overflows to an admittance
            // of zero at a huge frequency.
            let admittance = Complex::new(1.0, omega * lambda).finv();
            for k in 0..self.ports() {
                let s_k = Complex::new(u[(i, k)], omega * w[(i, k)]) * admittance;
                for j in 0..self.ports() {
                    z[(j, k)] -= Complex::new(u[(i, j)], omega * w[(i, j)]) * s_k;
                }
            }
        }
        z
    }
}

/// A [`ModeCircuit`] cut down to what a band needs, with what was measured.
#[derive(Clone, Debug)]
pub struct BroadbandCircuit {
    /// The kept circuit.
    pub circuit: ModeCircuit,
    /// Modes before any was left out: of the full reduction on the dense
    /// path; on the iterative path, the size of its Krylov basis (see
    /// [`IterativeSystem::broadband_circuit`](crate::IterativeSystem::broadband_circuit)).
    pub total_modes: usize,
    /// The band, hertz: lower and upper edge.
    pub band_hz: (f64, f64),
    /// The requested error.
    pub tolerance: f64,
    /// The largest measured error over the band (the measure and the
    /// sampling are the [module documentation](self)'s).
    pub max_error: f64,
}

/// Why no broadband circuit was built.
#[derive(Debug, thiserror::Error)]
pub enum BroadbandError {
    /// The band is not `0 ≤ fmin ≤ fmax`, `fmax > 0`, finite.
    #[error("invalid band {0:e} to {1:e} Hz: need finite 0 <= fmin <= fmax and fmax > 0")]
    InvalidBand(f64, f64),
    /// The tolerance is negative or not finite.
    #[error("invalid tolerance {0:e}: need a finite number >= 0")]
    InvalidTolerance(f64),
    /// [`MeshSystem::reduce`] returned no reduction.
    #[error(
        "the modal reduction is not available for this system (it exceeds the memory budget \
         or fails its numerical checks), so there is no broadband circuit"
    )]
    NoReduction,
    /// Even the complete reduction misses the request: rounding limits the
    /// dense path; on the iterative path the accuracy of its solves does, or
    /// its basis reached the memory budget.
    #[error(
        "the circuit reaches an error of {measured:e} over the band, not the requested \
         {tolerance:e}: the reduction's own accuracy limits it"
    )]
    ToleranceNotMet {
        /// The measured error.
        measured: f64,
        /// The requested one.
        tolerance: f64,
    },
    /// The iterative reduction failed one of its numerical checks, so there
    /// is no fallback: the system is not a symmetric-definite pencil on its
    /// Krylov basis. The dense path would keep its direct LU instead.
    #[error(
        "the iterative reduction failed its numerical checks ({reason}), so there is no \
         broadband circuit"
    )]
    ReductionRejected {
        /// The check that failed, and the value it found.
        reason: String,
    },
    /// A circuit that would not be passive is not returned: the smallest
    /// scaled eigenvalue of its `R` or `L` (the measure of the
    /// [module documentation](self)) is below `−BROADBAND_ROUNDING_FLOOR`.
    #[error(
        "the circuit's {matrix} matrix is not positive semidefinite to rounding (smallest \
         scaled eigenvalue {smallest:e}), so it is not returned"
    )]
    NotPassive {
        /// Which matrix.
        matrix: &'static str,
        /// Its smallest scaled eigenvalue.
        smallest: f64,
    },
    /// A diagonal entry of the circuit's `R` or `L` is negative or not
    /// finite, so it is not returned and no coupling can be bounded by it. An
    /// approximate inductance operator can produce a negative self inductance.
    #[error(
        "the circuit's {matrix} matrix has the diagonal entry {value:e} at index {index}, \
         not a finite number >= 0, so it is not returned"
    )]
    InvalidDiagonal {
        /// Which matrix.
        matrix: &'static str,
        /// The row and column, ports first.
        index: usize,
        /// The entry.
        value: f64,
    },
    /// A reference solve failed.
    #[error(transparent)]
    Solve(#[from] SolveError),
}

impl ModalReduction<'_> {
    /// The whole reduction as a circuit, every mode kept: a copy in the
    /// form of the [module documentation](self).
    ///
    /// # Errors
    ///
    /// [`BroadbandError::InvalidDiagonal`] if a port's self inductance is
    /// negative or not finite. It is that of a whole loop, so positive
    /// filament self inductances do not rule this out: nearly coincident
    /// conductors can produce it.
    pub fn mode_circuit(&self) -> Result<ModeCircuit, BroadbandError> {
        let system = self.system;
        let modes = Modes::of(self);
        // With every mode kept the port inductance is `L_pp` itself.
        modes.keep(&system.l_pp, &vec![true; modes.time_constants.len()])
    }
}

/// The modes of all blocks, side by side.
struct Modes {
    /// `R_pp − Uᵀ U` over all modes, from the direct LU of each block.
    dc_resistance: DMatrix<f64>,
    time_constants: Vec<f64>,
    u: DMatrix<f64>,
    w: DMatrix<f64>,
}

impl Modes {
    /// The modes of a complete reduction in the circuit's form: the DC port
    /// resistance `R_pp − Σ uᵢ uᵢᵀ` taken from a direct solve rather than
    /// from the sum, and the time constants rounding puts at zero made
    /// exactly zero, with their mutual inductances.
    fn new(
        dc_resistance: DMatrix<f64>,
        mut time_constants: Vec<f64>,
        u: DMatrix<f64>,
        mut w: DMatrix<f64>,
    ) -> Self {
        let dc_resistance = (&dc_resistance + dc_resistance.transpose()) * 0.5;
        let m = time_constants.len();
        let slowest = time_constants.iter().fold(0.0_f64, |a, &b| a.max(b));
        let rounding = ZERO_TIME_CONSTANT_ROUNDS * m as f64 * f64::EPSILON * slowest;
        for (i, lambda) in time_constants.iter_mut().enumerate() {
            if *lambda <= rounding {
                *lambda = 0.0;
                w.row_mut(i).fill(0.0);
            }
        }
        Self {
            dc_resistance,
            time_constants,
            u,
            w,
        }
    }

    fn of(reduction: &ModalReduction<'_>) -> Self {
        let system = reduction.system;
        let p = system.counts.ports;
        let m = system.counts.internal_meshes;
        let mut dc_resistance = system.r_pp.clone();
        let mut time_constants = Vec::with_capacity(m);
        let mut u = DMatrix::zeros(m, p);
        let mut w = DMatrix::zeros(m, p);
        for block in &reduction.blocks {
            let (eigenvalues, block_u, block_w, dc) = block.reduction.parts();
            let first = time_constants.len();
            dc_resistance -= dc;
            u.rows_mut(first, eigenvalues.len()).copy_from(block_u);
            w.rows_mut(first, eigenvalues.len()).copy_from(block_w);
            time_constants.extend_from_slice(eigenvalues);
        }
        Modes::new(dc_resistance, time_constants, u, w)
    }

    /// The circuit with the modes marked in `kept`, the rest condensed into
    /// the port terms. `R'` is built up from the DC resistance, which rounds
    /// at the level of the result rather than of the cancelled terms.
    ///
    /// # Errors
    ///
    /// [`BroadbandError::InvalidDiagonal`] if a port's self inductance, after
    /// condensation, is negative or not finite: the coupling bounds are its
    /// square roots.
    fn keep(&self, l_pp: &DMatrix<f64>, kept: &[bool]) -> Result<ModeCircuit, BroadbandError> {
        let p = l_pp.nrows();
        let mut r = self.dc_resistance.clone();
        let mut l = l_pp.clone();
        for (i, &keep) in kept.iter().enumerate() {
            let lambda = self.time_constants[i];
            for k in 0..p {
                for j in 0..p {
                    let (u_j, u_k) = (self.u[(i, j)], self.u[(i, k)]);
                    if keep {
                        r[(j, k)] += u_j * u_k;
                    } else {
                        let (w_j, w_k) = (self.w[(i, j)], self.w[(i, k)]);
                        l[(j, k)] -= u_j * w_k + w_j * u_k - lambda * (u_j * u_k);
                    }
                }
            }
        }
        let l = (&l + l.transpose()) * 0.5;
        check_diagonal("inductance", &l)?;
        let rows: Vec<usize> = (0..kept.len()).filter(|&i| kept[i]).collect();
        let time_constants: Vec<f64> = rows.iter().map(|&i| self.time_constants[i]).collect();
        let u = DMatrix::from_fn(rows.len(), p, |a, j| self.u[(rows[a], j)]);
        let mut w = DMatrix::from_fn(rows.len(), p, |a, j| self.w[(rows[a], j)]);
        // Hold every coupling coefficient inside |k| < 1.
        for (a, &lambda) in time_constants.iter().enumerate() {
            for j in 0..p {
                let bound = MAX_COUPLING * (lambda * l[(j, j)]).sqrt();
                w[(a, j)] = w[(a, j)].clamp(-bound, bound);
            }
        }
        let l = DMatrix::from_fn(p, p, |j, k| {
            if j == k {
                l[(j, k)]
            } else {
                let bound = MAX_COUPLING * (l[(j, j)] * l[(k, k)]).sqrt();
                l[(j, k)].clamp(-bound, bound)
            }
        });
        Ok(ModeCircuit {
            port_resistance: r,
            port_inductance: l,
            time_constants,
            coupling_resistance: u,
            coupling_inductance: w,
        })
    }

    /// Chooses the modes the samples behind `scales` need: greedily leaves
    /// out, smallest first, every mode whose addition to those already out
    /// keeps the error `Σ_out −ω² vᵢ vᵢᵀ / (1 + jωλᵢ)` within `tolerance` at
    /// every sample. A zero tolerance keeps everything.
    fn choose(&self, scales: &[Scale], tolerance: f64) -> Vec<bool> {
        let m = self.time_constants.len();
        let p = self.u.ncols();
        let mut kept = vec![true; m];
        if tolerance == 0.0 {
            return kept;
        }
        let term = |i: usize, scale: &Scale, j: usize, k: usize| {
            let omega = TAU * scale.frequency;
            let lambda = self.time_constants[i];
            let v = |j: usize| omega * (self.w[(i, j)] - lambda * self.u[(i, j)]);
            -Complex::new(1.0, omega * lambda).inv() * (v(j) * v(k))
        };
        let size: Vec<f64> = (0..m)
            .map(|i| {
                let mut largest = 0.0_f64;
                for scale in scales {
                    for j in 0..p {
                        // A rank-one term: its largest scaled entry is diagonal.
                        largest = largest.max(term(i, scale, j, j).norm() / scale.entry(j, j));
                    }
                }
                largest
            })
            .collect();
        let mut order: Vec<usize> = (0..m).collect();
        order.sort_by(|&a, &b| size[a].total_cmp(&size[b]));
        // The terms are symmetric: the upper triangle is enough.
        let entries: Vec<(usize, usize)> =
            (0..p).flat_map(|j| (j..p).map(move |k| (j, k))).collect();
        // The error of the modes left out so far, sample by sample; not
        // allocated unless some mode is small enough to leave out.
        let mut total: Vec<Complex<f64>> = Vec::new();
        for i in order {
            // Also false for a NaN size.
            let small = size[i] <= 2.0 * tolerance;
            if !small {
                continue;
            }
            total.resize(scales.len() * entries.len(), Complex::ZERO);
            let fits = scales
                .iter()
                .zip(total.chunks(entries.len()))
                .all(|(scale, total)| {
                    entries.iter().zip(total).all(|(&(j, k), &total)| {
                        (total + term(i, scale, j, k)).norm() <= tolerance * scale.entry(j, k)
                    })
                });
            if fits {
                for (scale, total) in scales.iter().zip(total.chunks_mut(entries.len())) {
                    for (&(j, k), total) in entries.iter().zip(total) {
                        *total += term(i, scale, j, k);
                    }
                }
                kept[i] = false;
            }
        }
        kept
    }
}

/// Errors unless every diagonal entry of `matrix` is a finite number `>= 0`.
fn check_diagonal(name: &'static str, matrix: &DMatrix<f64>) -> Result<(), BroadbandError> {
    match matrix
        .diagonal()
        .iter()
        .enumerate()
        .find(|(_, &value)| !(value >= 0.0 && value.is_finite()))
    {
        Some((index, &value)) => Err(BroadbandError::InvalidDiagonal {
            matrix: name,
            index,
            value,
        }),
        None => Ok(()),
    }
}

/// A frequency and the driving-point magnitudes `|Z_jj|` of the reference
/// there: all that the error measure takes from it, in `p` rather than `p²`
/// numbers a sample.
struct Scale {
    frequency: f64,
    driving_points: Vec<f64>,
}

impl Scale {
    /// `√(|Z_jj| |Z_kk|)`, the scale of entry `(j, k)`. The roots are taken
    /// first: the product of two finite magnitudes can overflow, and any
    /// error divided by infinity is zero.
    fn entry(&self, j: usize, k: usize) -> f64 {
        self.driving_points[j].sqrt() * self.driving_points[k].sqrt()
    }
}

/// A frequency and the reference impedance there.
struct Sample {
    frequency: f64,
    z: DMatrix<Complex<f64>>,
}

impl Sample {
    /// The scales of the error measure here.
    fn scale(&self) -> Scale {
        Scale {
            frequency: self.frequency,
            driving_points: self.z.diagonal().iter().map(|z| z.norm()).collect(),
        }
    }

    /// The error of `circuit` here.
    fn error(&self, circuit: &ModeCircuit) -> f64 {
        let z = circuit.impedance(self.frequency);
        let scale = self.scale();
        let mut largest = 0.0_f64;
        for k in 0..circuit.ports() {
            for j in 0..circuit.ports() {
                let error = (z[(j, k)] - self.z[(j, k)]).norm() / scale.entry(j, k);
                // `max` would drop a NaN.
                largest = if error.is_nan() {
                    f64::INFINITY
                } else {
                    largest.max(error)
                };
            }
        }
        largest
    }
}

/// `fmin`, `fmax` and the logarithmic points between them, `per_decade` to a
/// decade; `offset` in `[0, 1)` shifts the interior points by that fraction
/// of a step.
fn band_samples(fmin: f64, fmax: f64, per_decade: usize, offset: f64) -> Vec<f64> {
    // `fmax * LOWEST_SAMPLE` underflows to zero for a tiny `fmax`, and the
    // number of decades down to zero is infinite. The smallest subnormal, not
    // `MIN_POSITIVE`: a whole band can lie below the smallest normal number.
    let low = fmin.max(fmax * LOWEST_SAMPLE).max(f64::from_bits(1));
    let decades = (fmax / low).log10();
    let steps = (decades * per_decade as f64).ceil() as usize;
    let mut samples = vec![fmin];
    for i in 0..steps {
        let f = low * 10f64.powf(decades * (i as f64 + offset) / steps as f64);
        if f > fmin && f < fmax {
            samples.push(f);
        }
    }
    if fmax > fmin {
        samples.push(fmax);
    }
    samples
}

impl MeshSystem {
    /// The modal circuit that reproduces this system's port impedance from
    /// `fmin` to `fmax` hertz within `tolerance`, with as few modes as the
    /// greedy choice of the [module documentation](self) finds; a zero
    /// tolerance keeps every mode.
    ///
    /// # Errors
    ///
    /// [`BroadbandError`]. There is no fallback to a single-frequency stamp.
    pub fn broadband_circuit(
        &self,
        fmin: f64,
        fmax: f64,
        tolerance: f64,
    ) -> Result<BroadbandCircuit, BroadbandError> {
        if !(fmin >= 0.0 && fmin <= fmax && fmax > 0.0 && fmax.is_finite()) {
            return Err(BroadbandError::InvalidBand(fmin, fmax));
        }
        if !(tolerance >= 0.0 && tolerance.is_finite()) {
            return Err(BroadbandError::InvalidTolerance(tolerance));
        }
        // No back-transform: the circuit needs no internal loop currents.
        let reduction = self
            .reduce_blocks(false)
            .ok_or(BroadbandError::NoReduction)?;
        let modes = Modes::of(&reduction);
        let samples = band_samples(fmin, fmax, SELECTION_POINTS_PER_DECADE, 0.0)
            .into_iter()
            .map(|frequency| {
                reduction
                    .impedance(frequency)
                    .map(|z| Sample { frequency, z })
            })
            .collect::<Result<Vec<_>, _>>()?;
        let scales: Vec<Scale> = samples.iter().map(Sample::scale).collect();
        let kept = modes.choose(&scales, tolerance);
        let circuit = modes.keep(&self.l_pp, &kept)?;
        let mut max_error = samples
            .iter()
            .fold(0.0_f64, |e, sample| e.max(sample.error(&circuit)));
        for frequency in band_samples(fmin, fmax, CHECK_POINTS_PER_DECADE, 0.37) {
            let z = self.impedance(frequency)?;
            max_error = max_error.max(Sample { frequency, z }.error(&circuit));
        }
        if max_error > tolerance.max(BROADBAND_ROUNDING_FLOOR) {
            return Err(BroadbandError::ToleranceNotMet {
                measured: max_error,
                tolerance,
            });
        }
        Ok(BroadbandCircuit {
            circuit,
            total_modes: modes.time_constants.len(),
            band_hz: (fmin, fmax),
            tolerance,
            max_error,
        })
    }
}

#[cfg(test)]
mod tests;

mod iterative;
