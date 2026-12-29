//! Assembly of the PEEC mesh system and its solution for the port impedance
//! matrix `Z(ω)`.
//!
//! # Formulation
//!
//! Following Kamon, Tsuk & White (IEEE T-MTT 1994, §II.B): with one branch per
//! filament, the branch voltages and currents obey `v = Z_b · I`, where
//!
//! ```text
//! Z_b = R + jωL,   R = diag(lₖ / (σₖ·Aₖ)),   L = partial-inductance matrix.
//! ```
//!
//! Writing the branch currents in terms of loop currents, `I = Mᵀ·I_m` with
//! the loop basis `M` of [`crate::mesh`], Kirchhoff's voltage law around every
//! loop gives the mesh system
//!
//! ```text
//! (M · Z_b · Mᵀ) · I_m = V_s ,
//! ```
//!
//! where `V_s` is zero for the internal loops and the port voltage for each
//! port loop. Partitioning the loops into internal (`e`) and port (`p`),
//!
//! ```text
//! ⎡ Z_ee  Z_ep ⎤ ⎡ I_e ⎤   ⎡ 0   ⎤
//! ⎣ Z_pe  Z_pp ⎦ ⎣ I_p ⎦ = ⎣ V_p ⎦      ⇒      V_p = Z(ω) · I_p ,
//!
//! Z(ω) = Z_pp − Z_pe · Z_ee⁻¹ · Z_ep .
//! ```
//!
//! That Schur complement *is* the port impedance matrix, so one dense LU
//! factorization of `Z_ee` ([`crate::dense::lu_solve`]: partial pivoting,
//! blocked and parallel) and one solve with a right-hand side per port is
//! all a frequency costs. It is algebraically identical to exciting one port
//! at a time and inverting the resulting admittance matrix, without the
//! second inversion. When there are no internal loops — every segment a
//! single filament, no closed rings — `Z(ω) = Z_pp` and nothing is solved.
//!
//! [`IterativeSystem`](crate::IterativeSystem) is the matrix-free
//! alternative for large problems: the same Schur complement, with
//! `Z_ee⁻¹·Z_ep` solved by GMRES on the precorrected-FFT operator instead of
//! by dense LU. [`MeshSystem`] remains the default up to
//! [`DENSE_PATH_MAX_FILAMENTS`] filaments — the size threshold
//! [`SolverChoice::Auto`] switches on, measured in `docs/benchmarks.md`.
//!
//! `Z_ee` is never singular for a valid geometry: `R` is positive definite and
//! `L` positive semidefinite, so the Hermitian part of `M_e (R + jωL) M_eᵀ` is
//! positive definite for independent loops, at every `ω ≥ 0`. In particular a
//! floating conductor without a port is harmless — it only adds internal
//! loops, in which eddy currents are induced.
//!
//! # Frequency independence and the DC limit
//!
//! `M R Mᵀ` and `M L Mᵀ` are real, frequency independent, and assembled once
//! by [`MeshSystem::assemble`] (the `O(b²)` kernel evaluations dominate);
//! each frequency then only forms `R_m + jωL_m` and factorizes it. At exactly
//! `f = 0` the system is solved in real arithmetic from `M R Mᵀ` alone, so the
//! result is the resistive network's, with an imaginary part of exactly zero
//! and no division by `ω` anywhere.
//!
//! # Connected blocks
//!
//! The internal loops are partitioned once, at assembly, into the connected
//! components of the graph in which two loops are adjacent when they share
//! neither a zero resistance nor a zero inductance entry — the blocks of the
//! internal system after a permutation. Orthogonal segments do not couple
//! (`crate::inductance`), so a planar Manhattan geometry splits into its
//! `x`-directed and `y`-directed loops, and a [`Coupling`] truncation can
//! split further. Each block is factored on its own, `O(Σ m_b³)` instead of
//! `O((Σ m_b)³)`, with the same answer up to rounding; the number of blocks
//! is [`MeshSystem::internal_loop_components`]. The split is exact: an entry
//! is a coupling only if it is nonzero, never if it is merely small.
//!
//! # Multi-frequency sweeps: the modal reduction
//!
//! Both matrices of a block being real and fixed, a sweep of `N_f`
//! frequencies repeats the same `O(m³)` work on `Z_ee(ω)` `N_f` times where
//! one real, frequency-independent decomposition suffices
//! ([`MeshSystem::reduce`]): the symmetric-definite reduction of the pencil
//! `(R_ee, L_ee)` (Golub & Van Loan, 4th ed., §8.7), `R_ee = C Cᵀ` and
//! `C⁻¹ L_ee C⁻ᵀ = Q Λ Qᵀ`, after which
//!
//! ```text
//! Z(ω) = Z_pp(ω) − Σᵢ (uᵢ + jω wᵢ)ᵀ (uᵢ + jω wᵢ) / (1 + jω λᵢ),
//! ```
//!
//! with `uᵢ`, `wᵢ` the rows of `Qᵀ C⁻¹ R_ep` and `Qᵀ C⁻¹ L_ep`: `O(m · p²)`
//! per frequency, and `O(m² · p)` for the internal loop currents
//! (`--currents`) through the retained back-transform. [`MeshSystem::sweep`]
//! prepares the reduction when the list holds at least
//! [`MODAL_CROSSOVER_FREQUENCIES`] nonzero frequencies — below it `N_f`
//! factorizations are cheaper than the eigensolve — and keeps the direct
//! path below that, at zero frequency, and whenever the reduction is
//! rejected or evaluates to a non-finite value. A block is rejected when its
//! `R_ee` does not factorize as `C Cᵀ`, when the bounded eigensolve runs
//! out of iterations, when an eigenvalue of the pencil is negative beyond
//! the rounding scale of the computation (a rounding-level negative one is
//! clamped to zero), or when any value along the way is not finite — the
//! conditions under which the reduction's stability argument does not
//! hold; the direct path is then the answer, not an error. The two paths
//! agree to rounding on the crate's fixtures (`fasterhenry/tests/solve.rs`);
//! cancellation in the port impedance or input power also triggers direct
//! evaluation at the affected frequency. Preparation reserves space for
//! retained matrices, temporary work arrays and direct fallback. Selection
//! and results are independent of the thread count.
//!
//! # Units and conventions
//!
//! SI: geometry in metres, conductivity in S/m, frequencies in **hertz**
//! (`ω = 2πf`), impedances in ohms. Port orientation is documented in
//! [`crate::mesh`]; `Z` is symmetric (reciprocity) up to rounding.

use std::f64::consts::TAU;
use std::time::Instant;

use nalgebra::{ComplexField, DMatrix};
use num_complex::Complex;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::coupling::{Coupling, CouplingError, TruncationWarning};
use crate::currents::{assemble_solution, CurrentSolution, Layout};
use crate::dense::lu_solve;
use crate::filament::{
    discretize, discretize_graded_per_axis, graded_surface_extent, DiscretizeError, Filament,
};
use crate::geometry::{Geometry, Segment};
use crate::inductance::{
    partial_inductance_matrix, partial_inductance_matrix_masked, KernelError, MU0,
};
use crate::mesh::{MeshError, MeshMatrix, Port};
use crate::pfft::PfftError;
use crate::result::{Counts, Provenance, SweepResult, Timing};

pub mod broadband;
mod modal;
use modal::{reduce_block, BlockReduction, ReductionBudget};

/// Working memory the frequency sweep may spend on concurrent factorizations
/// before it reduces the number of frequencies solved at once.
pub(crate) const SWEEP_MEMORY_BUDGET_BYTES: usize = 2 << 30;

/// Number of nonzero frequencies from which a dense sweep
/// ([`MeshSystem::sweep`]) prepares the modal reduction
/// ([`MeshSystem::reduce`]) instead of factorizing `Z_ee` afresh at every
/// frequency.
///
/// The reduction costs one real Cholesky factorization, two real
/// triangular solves and one real symmetric eigensolve per connected block,
/// the eigensolve dominating: the same `O(m³)` as one factorization with a
/// larger constant and, unlike the direct path's LU, none of the thread
/// pool. It pays once a sweep has enough frequencies to amortize it.
/// Measured by `fasterhenry/benches/solve.rs` as the intersection of the
/// direct and the modal sweep times over 500–2 500 internal loops of the
/// serpentine (two blocks): the reduction costs 5–9 single LUs on the
/// measuring host's 16 threads and the paths cross at `N_f ≈ 10` at every
/// size; the table, host and thread count are in `docs/benchmarks.md`.
///
/// The threshold is that 10 rounded up, to leave margin for hosts with more
/// threads than the measuring one — the direct LU gets faster with the
/// pool, the reduction does not, so the crossover rises with the thread
/// count, roughly doubling on 32 — while a host with fewer threads crosses
/// lower and gains more. It is a constant on purpose: the thread count is
/// not an input to the choice, so a sweep's result does not depend on it
/// (the two paths round differently).
pub const MODAL_CROSSOVER_FREQUENCIES: usize = 16;

/// Largest filament count at which [`SolverChoice::Auto`] keeps the dense
/// path ([`MeshSystem`]); above it the matrix-free
/// [`IterativeSystem`](crate::IterativeSystem) is selected instead.
///
/// The dense path holds the `n × n` partial-inductance matrix (`8n²` bytes)
/// and factorizes the complex internal-loop block (`16m²` bytes for `m`
/// internal loops, twice over while it does), so its working set grows
/// quadratically where the pFFT operator and GMRES's Krylov basis grow
/// linearly. Measured end to end — assembly plus a one-frequency sweep, by
/// `fasterhenry/benches/scaling.rs`, on the square-meander fixture, one
/// thread; hardware, date and the full table in `docs/benchmarks.md`.
/// Measured 2026-12-29 on an AWS `m6i.4xlarge`, median of three runs:
///
/// | filaments | dense | iterative | dense working set |
/// |---|---|---|---|
/// | 960 | 0.53 s | 0.43 s | 0.02 GB |
/// | 2 400 | 3.44 s | 1.10 s | 0.15 GB |
/// | 4 760 | 18.9 s | 2.23 s | 0.6 GB |
/// | 9 800 | 137 s | 4.71 s | 2.5 GB |
/// | 29 928 | not attempted | 14.6 s | 23 GB |
/// | 99 224 | not attempted | 47.6 s | 256 GB |
///
/// The two paths are level at 960 filaments (within the repeat spread) and the
/// iterative one is faster from 2 400 up, so the table does not bracket a
/// wall-clock crossover. This threshold deliberately sits well above it: it
/// marks where the dense path stops being *tractable*, not where it stops
/// being fastest. The dense path evaluates every pair exactly, while the
/// iterative one approximates the far field (about `1e-6` on `L·x`, under
/// `1e-4` on `Z`), and its advantage is geometry-dependent — a set with a few
/// filaments much longer than the rest drives the pFFT grid spacing down and
/// its projection cost up, moving the crossover to larger sizes. Staying dense
/// to 10 000 filaments keeps the exact path for every problem where it is
/// affordable on any geometry (its working set is still a couple of gigabytes
/// there; at 29 928 filaments it is 23 GB). The price of that conservatism is
/// visible in the table — a default run at 9 800 filaments is the slow column —
/// and one flag wide: `--solver iterative` takes the other path at any size.
///
/// It is a default for callers that do not want to choose
/// ([`SolverChoice::Auto`]), never a limit: [`SolverChoice::Dense`] and
/// [`SolverChoice::Iterative`] force either path at any size.
pub const DENSE_PATH_MAX_FILAMENTS: usize = 10_000;

/// Which of the two solve paths runs.
///
/// Deliberately exhaustive (unlike the crate's error enums and
/// [`Discretization`]): a new solve path is an architectural change, and
/// code that dispatches on the path — such as deciding which features a path
/// can honour — should fail to compile until it has decided for the new one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Solver {
    /// [`MeshSystem`]: dense assembly of `L` and a dense LU of `Z_ee`.
    Dense,
    /// [`IterativeSystem`](crate::IterativeSystem): GMRES on the
    /// precorrected-FFT operator, matrix-free.
    Iterative,
}

impl std::fmt::Display for Solver {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Dense => "dense",
            Self::Iterative => "iterative",
        })
    }
}

/// Which solve path a caller wants, before the problem size is known.
///
/// [`Auto`](Self::Auto) — the default — resolves to [`Solver::Dense`] at or
/// below [`DENSE_PATH_MAX_FILAMENTS`] filaments and to
/// [`Solver::Iterative`] above it; the other two variants force a path.
///
/// Deliberately exhaustive, for the same reason as [`Solver`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SolverChoice {
    /// Pick from the filament count and [`DENSE_PATH_MAX_FILAMENTS`].
    #[default]
    Auto,
    /// Always [`MeshSystem`].
    Dense,
    /// Always [`IterativeSystem`](crate::IterativeSystem).
    Iterative,
}

impl SolverChoice {
    /// The path this choice takes for a problem of `filaments` filaments.
    pub const fn resolve(self, filaments: usize) -> Solver {
        match self {
            Self::Dense => Solver::Dense,
            Self::Iterative => Solver::Iterative,
            Self::Auto if filaments <= DENSE_PATH_MAX_FILAMENTS => Solver::Dense,
            Self::Auto => Solver::Iterative,
        }
    }
}

/// Number of filaments across a segment's width (`nw`) and height (`nh`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Subdivision {
    /// Filaments across the width.
    pub nw: usize,
    /// Filaments across the height.
    pub nh: usize,
}

impl Subdivision {
    /// `nw` filaments across the width and `nh` across the height.
    pub const fn new(nw: usize, nh: usize) -> Self {
        Self { nw, nh }
    }

    /// One filament per segment: uniform current density, no skin effect.
    pub const SINGLE: Self = Self::new(1, 1);
}

/// An `nw × nh` grid graded geometrically toward the conductor surfaces:
/// each filament is `ratio` times the extent of its neighbour one step
/// nearer the surface (see [`crate::filament::discretize_graded`]).
///
/// Supported grids at `ratio == 1.0` equal the uniform grid bit for bit.
/// Assembly rejects grids outside [`discretize_graded`](crate::filament::discretize_graded)'s scale-aware
/// numerical limits, reporting the segment, axis, counts and ratio.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Grading {
    /// Filaments across the width.
    pub nw: usize,
    /// Filaments across the height.
    pub nh: usize,
    /// Ratio of adjacent filament extents, coarsening inward; at least 1.
    pub ratio: f64,
}

impl Grading {
    /// `nw × nh` filaments graded inward by `ratio`.
    pub const fn new(nw: usize, nh: usize, ratio: f64) -> Self {
        Self { nw, nh, ratio }
    }

    fn validate(&self) -> Result<(), SolveError> {
        if self.ratio.is_finite() && self.ratio >= 1.0 {
            Ok(())
        } else {
            Err(SolveError::InvalidGrading {
                reason: format!(
                    "the grading ratio must be finite and at least 1, got {}",
                    self.ratio
                ),
            })
        }
    }
}

/// One segment's `nw × nh` grid with an independent grading ratio along
/// each cross-section axis (see
/// [`crate::filament::discretize_graded_per_axis`]): each filament across
/// the width is `width_ratio` times the extent of its neighbour one step
/// nearer the surface, and likewise across the height at `height_ratio`.
///
/// Both ratios at `1.0` is the uniform [`Subdivision`] of the same counts,
/// bit for bit; equal ratios are the [`Grading`] of that ratio.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AxisGrading {
    /// Filaments across the width.
    pub nw: usize,
    /// Filaments across the height.
    pub nh: usize,
    /// Ratio of adjacent filament widths, coarsening inward; at least 1.
    pub width_ratio: f64,
    /// Ratio of adjacent filament heights, coarsening inward; at least 1.
    pub height_ratio: f64,
}

impl AxisGrading {
    /// `nw × nh` filaments, graded inward by `width_ratio` across the width
    /// and by `height_ratio` across the height.
    pub const fn new(nw: usize, nh: usize, width_ratio: f64, height_ratio: f64) -> Self {
        Self {
            nw,
            nh,
            width_ratio,
            height_ratio,
        }
    }

    fn validate(&self) -> Result<(), SolveError> {
        for (axis, ratio) in [("width", self.width_ratio), ("height", self.height_ratio)] {
            if !(ratio.is_finite() && ratio >= 1.0) {
                return Err(SolveError::InvalidGrading {
                    reason: format!(
                        "the {axis} grading ratio must be finite and at least 1, got {ratio}"
                    ),
                });
            }
        }
        Ok(())
    }
}

impl From<Subdivision> for AxisGrading {
    fn from(subdivision: Subdivision) -> Self {
        Self::new(subdivision.nw, subdivision.nh, 1.0, 1.0)
    }
}

/// A graded grid whose filament counts are chosen per segment from the skin
/// depth at a frequency of interest.
///
/// For each segment and each cross-section axis, the count is the smallest
/// one whose *surface* filament is at most `target_skin_depths · δ` thick,
/// where `δ = 1/√(π·f·μ0·σ)` is the skin depth of that segment's material at
/// `frequency_hz` ([`skin_depth`]). The count stops at `max_per_axis` even if
/// the surface filament remains thicker than the target. Because grading buys resolution
/// geometrically, that count grows only logarithmically as the frequency
/// rises, where a uniform grid's grows as `√f`.
///
/// `max_per_axis` caps the result, so a very high frequency degrades to a
/// merely-fine grid instead of an unaffordable one. At `f = 0` the skin
/// depth is infinite and every segment is a single filament.
///
/// The cap controls cost, not numerical safety. After counts are selected,
/// assembly applies [`discretize_graded`](crate::filament::discretize_graded)'s scale-aware limits and returns
/// [`SolveError::Discretize`] with the segment, axis and selected grid if it
/// is unusable. It does not silently replace the selected grid with a coarser
/// one when the requested resolution is numerically unsafe.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SkinDepthGrading {
    /// The frequency whose skin depth the grid must resolve, in hertz.
    pub frequency_hz: f64,
    /// Thickness of the surface filaments, in skin depths. Values below 1
    /// resolve the profile within the skin; `0.5` is a reasonable default.
    pub target_skin_depths: f64,
    /// Ratio of adjacent filament extents, coarsening inward; at least 1.
    pub ratio: f64,
    /// Upper bound on the filament count along each axis.
    pub max_per_axis: usize,
}

impl SkinDepthGrading {
    /// Cap used by [`SkinDepthGrading::new`]: 32 filaments per axis, i.e. up
    /// to 1024 per segment.
    pub const DEFAULT_MAX_PER_AXIS: usize = 32;

    /// Surface filaments `target_skin_depths` skin depths thick at
    /// `frequency_hz`, graded inward by `ratio`, capped at
    /// [`DEFAULT_MAX_PER_AXIS`](Self::DEFAULT_MAX_PER_AXIS).
    pub const fn new(frequency_hz: f64, target_skin_depths: f64, ratio: f64) -> Self {
        Self {
            frequency_hz,
            target_skin_depths,
            ratio,
            max_per_axis: Self::DEFAULT_MAX_PER_AXIS,
        }
    }

    /// The same, with an explicit cap on the filaments per axis.
    pub const fn with_max_per_axis(mut self, max_per_axis: usize) -> Self {
        self.max_per_axis = max_per_axis;
        self
    }

    fn validate(&self) -> Result<(), SolveError> {
        let invalid = |reason: String| Err(SolveError::InvalidGrading { reason });
        if !(self.ratio.is_finite() && self.ratio >= 1.0) {
            return invalid(format!(
                "the grading ratio must be finite and at least 1, got {}",
                self.ratio
            ));
        }
        if !(self.target_skin_depths.is_finite() && self.target_skin_depths > 0.0) {
            return invalid(format!(
                "target_skin_depths must be finite and positive, got {}",
                self.target_skin_depths
            ));
        }
        if !(self.frequency_hz.is_finite() && self.frequency_hz >= 0.0) {
            return invalid(format!(
                "frequency_hz must be finite and non-negative, got {}",
                self.frequency_hz
            ));
        }
        if self.max_per_axis == 0 {
            return invalid("max_per_axis must be at least 1".to_owned());
        }
        Ok(())
    }

    /// Smallest filament count whose surface cell is within the target, or
    /// `max_per_axis` when the cap is reached first. Assumes
    /// [`validate`](Self::validate) has passed.
    fn count_for(&self, extent: f64, sigma: f64) -> usize {
        let target = self.target_skin_depths * skin_depth(self.frequency_hz, sigma);
        if target.is_infinite() || extent <= target {
            return 1;
        }
        for count in 2..=self.max_per_axis {
            match graded_surface_extent(extent, count, self.ratio) {
                Ok(surface) if surface <= target => return count,
                // The progression overflowed: no larger count can help.
                Err(_) => return count - 1,
                Ok(_) => {}
            }
        }
        self.max_per_axis
    }

    fn grid(&self, segment: &Segment) -> AxisGrading {
        AxisGrading::new(
            self.count_for(segment.width, segment.sigma),
            self.count_for(segment.height, segment.sigma),
            self.ratio,
            self.ratio,
        )
    }
}

/// How the segments of a geometry are cut into filaments.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum Discretization {
    /// The same uniform subdivision for every segment.
    Uniform(Subdivision),
    /// One uniform subdivision per segment, in segment order.
    PerSegment(Vec<Subdivision>),
    /// The same surface-graded grid for every segment.
    Graded(Grading),
    /// A surface-graded grid whose counts follow the skin depth at a
    /// frequency of interest, segment by segment.
    SkinDepth(SkinDepthGrading),
    /// One grid per segment, in segment order, each with its own counts and
    /// its own grading ratio along each axis — the per-segment counterpart
    /// of [`Graded`](Self::Graded), as a deck with per-segment `rw`/`rh`
    /// needs.
    PerSegmentGraded(Vec<AxisGrading>),
}

impl Discretization {
    /// The same `nw × nh` subdivision for every segment.
    pub const fn uniform(nw: usize, nh: usize) -> Self {
        Self::Uniform(Subdivision::new(nw, nh))
    }

    /// The same `nw × nh` grid for every segment, graded inward by `ratio`.
    pub const fn graded(nw: usize, nh: usize, ratio: f64) -> Self {
        Self::Graded(Grading::new(nw, nh, ratio))
    }

    /// Filament counts chosen per segment to put surface filaments within
    /// `target_skin_depths` skin depths at `frequency_hz`, graded inward by
    /// `ratio`, subject to the per-axis cap. See [`SkinDepthGrading`].
    pub const fn skin_depth(frequency_hz: f64, target_skin_depths: f64, ratio: f64) -> Self {
        Self::SkinDepth(SkinDepthGrading::new(
            frequency_hz,
            target_skin_depths,
            ratio,
        ))
    }

    /// Keeps the grids on `geometry` and assigns `subdivision` to each of
    /// `additional` segments appended to it. Skin-depth grids are resolved
    /// using the original segments' conductivities.
    ///
    /// # Errors
    ///
    /// As for [`Self::filament_count`] on the original geometry.
    pub fn with_appended_segments(
        &self,
        geometry: &Geometry,
        additional: usize,
        subdivision: Subdivision,
    ) -> Result<Self, SolveError> {
        let count = geometry.segment_count();
        self.validate(count)?;
        let uniform = |mut list: Vec<Subdivision>| {
            list.resize(count + additional, subdivision);
            Self::PerSegment(list)
        };
        let graded = |mut list: Vec<AxisGrading>| {
            list.resize(count + additional, subdivision.into());
            Self::PerSegmentGraded(list)
        };
        Ok(match self {
            Self::Uniform(s) => uniform(vec![*s; count]),
            Self::PerSegment(list) => uniform(list.clone()),
            Self::Graded(g) => graded(vec![AxisGrading::new(g.nw, g.nh, g.ratio, g.ratio); count]),
            Self::PerSegmentGraded(list) => graded(list.clone()),
            Self::SkinDepth(g) => graded(geometry.segments().map(|s| g.grid(&s)).collect()),
        })
    }

    /// How many filaments this discretization cuts `geometry` into, without
    /// cutting it: the sum of `nw·nh` over the segments.
    ///
    /// Cheap (one pass over the segments), so a front end can size the
    /// problem — and pick a solve path with
    /// [`SolverChoice::resolve`] — before paying for assembly.
    ///
    /// # Errors
    ///
    /// [`SolveError::InvalidGrading`] for an out-of-range grading parameter
    /// and [`SolveError::Mesh`] for a per-segment discretization of the wrong
    /// length, exactly as assembly would report them.
    pub fn filament_count(&self, geometry: &Geometry) -> Result<usize, SolveError> {
        let segment_count = geometry.segment_count();
        self.validate(segment_count)?;
        if segment_count == 0 {
            return Ok(0);
        }
        Ok(match self {
            Self::Uniform(s) => segment_count * (s.nw * s.nh),
            Self::PerSegment(list) => list.iter().map(|s| s.nw * s.nh).sum(),
            Self::PerSegmentGraded(list) => list.iter().map(|g| g.nw * g.nh).sum(),
            Self::Graded(g) => segment_count * (g.nw * g.nh),
            Self::SkinDepth(g) => geometry
                .segments()
                .map(|s| {
                    let grid = g.grid(&s);
                    grid.nw * grid.nh
                })
                .sum(),
        })
    }

    /// The upfront checks shared by [`Self::filament_count`] and assembly.
    fn validate(&self, segment_count: usize) -> Result<(), SolveError> {
        let mismatch = |got: usize| {
            SolveError::Mesh(MeshError::SegmentCountMismatch {
                expected: segment_count,
                got,
            })
        };
        match self {
            Self::Uniform(_) => Ok(()),
            Self::PerSegment(list) if list.len() == segment_count => Ok(()),
            Self::PerSegment(list) => Err(mismatch(list.len())),
            Self::PerSegmentGraded(list) if list.len() == segment_count => {
                list.iter().try_for_each(AxisGrading::validate)
            }
            Self::PerSegmentGraded(list) => Err(mismatch(list.len())),
            Self::Graded(g) => g.validate(),
            Self::SkinDepth(g) => g.validate(),
        }
    }
}

/// Skin depth `δ = 1/√(π·f·μ0·σ)` in metres, for a frequency `f` in hertz and
/// a conductivity `sigma` in S/m — the `1/e` depth of the exponential decay
/// of a field diffusing into a good conductor.
///
/// Infinite at `f = 0`, where the current fills the conductor.
pub fn skin_depth(frequency_hz: f64, sigma: f64) -> f64 {
    1.0 / (std::f64::consts::PI * frequency_hz * MU0 * sigma).sqrt()
}

/// Why an impedance extraction failed.
#[derive(Clone, Debug, PartialEq, Error)]
#[non_exhaustive]
pub enum SolveError {
    /// A segment could not be cut into filaments.
    #[error("segment {segment}: {source}")]
    Discretize {
        /// Index of the offending segment.
        segment: usize,
        /// The underlying error.
        source: DiscretizeError,
    },
    /// A partial inductance could not be evaluated; the indices in the error
    /// are filament (branch) indices.
    #[error(transparent)]
    Kernel(#[from] KernelError),
    /// The ports or the discretization do not fit the geometry.
    #[error(transparent)]
    Mesh(#[from] MeshError),
    /// A [`Grading`] or [`SkinDepthGrading`] parameter is out of range.
    #[error("invalid grading: {reason}")]
    InvalidGrading {
        /// Which parameter was wrong, and what it was.
        reason: String,
    },
    /// The [`Coupling`] does not fit the geometry.
    #[error(transparent)]
    Coupling(#[from] CouplingError),
    /// The port-current excitation has the wrong length or a non-finite entry.
    #[error("excitation must have one finite entry per port ({expected}), got {got} entries")]
    InvalidExcitation {
        /// Number of ports.
        expected: usize,
        /// Entries supplied.
        got: usize,
    },
    /// A frequency is negative or not finite.
    #[error("frequency {index} is {value} Hz; frequencies must be finite and non-negative")]
    InvalidFrequency {
        /// Position in the frequency list.
        index: usize,
        /// The offending value.
        value: f64,
    },
    /// The mesh system could not be solved at this frequency: the
    /// factorization hit a zero pivot or produced a non-finite impedance.
    /// A valid geometry never does; see the [module documentation](self).
    #[error("the mesh system is singular or ill-conditioned at {frequency} Hz")]
    Singular {
        /// The frequency, in hertz.
        frequency: f64,
    },
    /// The precorrected-FFT operator of an
    /// [`IterativeSystem`](crate::iterative::IterativeSystem) could not be
    /// built.
    #[error(transparent)]
    Pfft(#[from] PfftError),
    /// GMRES did not reach its tolerance within its iteration budget in an
    /// [`IterativeSystem`](crate::iterative::IterativeSystem) solve.
    #[error(
        "GMRES did not converge at {frequency} Hz for port {port}: relative residual \
         {relative_residual:e} after {iterations} iterations"
    )]
    NotConverged {
        /// The frequency, in hertz.
        frequency: f64,
        /// Index of the port whose right-hand side failed to converge.
        port: usize,
        /// Products with `Z_ee` spent.
        iterations: usize,
        /// The relative residual reached.
        relative_residual: f64,
    },
}

/// The assembled, frequency-independent mesh system of a geometry and its
/// ports. Assemble once, then evaluate [`impedance`](Self::impedance) or
/// [`sweep`](Self::sweep) at as many frequencies as needed.
#[derive(Clone, Debug)]
pub struct MeshSystem {
    ports: Vec<Port>,
    filaments: Vec<Filament>,
    resistances: Vec<f64>,
    mesh: MeshMatrix,
    /// `M R Mᵀ` and `M L Mᵀ`, partitioned into internal (`e`) and port (`p`)
    /// loops. The `pe` blocks are the transposes of the `ep` blocks.
    r_ee: DMatrix<f64>,
    r_ep: DMatrix<f64>,
    r_pp: DMatrix<f64>,
    l_ee: DMatrix<f64>,
    l_ep: DMatrix<f64>,
    l_pp: DMatrix<f64>,
    /// The connected components of the internal loops under the coupling
    /// graph of the `ee` blocks: for each, its internal loop indices in
    /// increasing order, the components in increasing order of their first
    /// loop. Blocks are factored independently.
    components: Vec<Vec<usize>>,
    layout: Layout,
    counts: Counts,
    truncation_warnings: Vec<TruncationWarning>,
    inductance_seconds: f64,
    assembly_seconds: f64,
}

impl MeshSystem {
    /// Discretizes `geometry`, evaluates every filament's resistance
    /// `l / (σ·A)` and the partial-inductance matrix, builds the loop basis
    /// for `ports`, and reduces both to mesh quantities.
    ///
    /// # Errors
    ///
    /// * [`SolveError::Discretize`] for a zero `nw` or `nh`, or graded cells
    ///   outside [`discretize_graded`](crate::filament::discretize_graded)'s numerical limits;
    /// * [`SolveError::InvalidGrading`] for an out-of-range grading
    ///   parameter;
    /// * [`SolveError::Mesh`] for ports that do not fit the geometry (none
    ///   given, unknown or repeated node, terminals on different conductors)
    ///   or a per-segment discretization of the wrong length;
    /// * [`SolveError::Kernel`] from the inductance kernels, which can only
    ///   happen for overlapping parallel segments whose cross-sections are
    ///   rotated against each other.
    pub fn assemble(
        geometry: &Geometry,
        ports: &[Port],
        discretization: &Discretization,
    ) -> Result<Self, SolveError> {
        Self::assemble_with_coupling(geometry, ports, discretization, &Coupling::all_pairs())
    }

    /// [`assemble`](Self::assemble) with the mutual inductance of uncoupled
    /// conductor groups truncated to zero.
    ///
    /// Pairs of filaments whose segments sit in two groups the [`Coupling`]
    /// does not couple are never handed to a kernel, which is where the
    /// saving is. [`Coupling::all_pairs`] — what [`assemble`](Self::assemble)
    /// passes — truncates nothing and costs nothing. Groups that are close
    /// enough for the approximation to be doubtful are reported by
    /// [`truncation_warnings`](Self::truncation_warnings); see
    /// [`crate::coupling`] for when it is safe.
    ///
    /// # Errors
    ///
    /// As [`assemble`](Self::assemble), plus [`SolveError::Coupling`] when
    /// the coupling does not fit the geometry.
    pub fn assemble_with_coupling(
        geometry: &Geometry,
        ports: &[Port],
        discretization: &Discretization,
        coupling: &Coupling,
    ) -> Result<Self, SolveError> {
        let start = Instant::now();
        // Validate the coupling against the geometry before paying for
        // anything, so a typo in a group name costs nothing.
        let (truncation_warnings, resolved) = coupling.resolve_with_warnings(geometry)?;
        let (filaments, per_segment) = discretize_geometry(geometry, discretization)?;
        // Validate the ports before paying for the inductance matrix.
        let (mesh, layout) = Layout::build_with_mesh(geometry, &per_segment, ports)?;

        let resistances: Vec<f64> = filaments.iter().map(filament_resistance).collect();

        let inductance_start = Instant::now();
        let inductance = match resolved {
            Some(groups) => {
                partial_inductance_matrix_masked(&filaments, &groups.into_pair_mask(&per_segment))?
            }
            None => partial_inductance_matrix(&filaments)?,
        };
        let inductance_seconds = inductance_start.elapsed().as_secs_f64();

        let branches = filaments.len();
        let (l_ee, l_ep, l_pp) = congruence(&mesh, branches, |branch, sign, row| {
            // `L` is symmetric: its column `branch` is its row `branch`.
            for (slot, value) in row.iter_mut().zip(inductance.column(branch).iter()) {
                *slot += sign * value;
            }
        });
        drop(inductance);
        let (r_ee, r_ep, r_pp) = congruence(&mesh, branches, |branch, sign, row| {
            row[branch] += sign * resistances[branch];
        });
        let components = connected_components(&r_ee, &l_ee);

        let (internal, port_count) = (mesh.internal_count(), mesh.port_count());
        let counts = Counts {
            nodes: geometry.nodes().len(),
            segments: geometry.segment_count(),
            filaments: branches,
            meshes: mesh.loop_count(),
            internal_meshes: internal,
            ports: port_count,
        };
        Ok(Self {
            ports: ports.to_vec(),
            filaments,
            resistances,
            r_ee,
            r_ep,
            r_pp,
            l_ee,
            l_ep,
            l_pp,
            components,
            layout,
            mesh,
            counts,
            truncation_warnings,
            inductance_seconds,
            assembly_seconds: start.elapsed().as_secs_f64(),
        })
    }

    /// Every filament (branch), segment by segment.
    pub fn filaments(&self) -> &[Filament] {
        &self.filaments
    }

    /// DC resistance `l / (σ·A)` of every filament, in ohms, in the order of
    /// [`filaments`](Self::filaments).
    pub fn filament_resistances(&self) -> &[f64] {
        &self.resistances
    }

    /// The loop basis.
    pub fn mesh(&self) -> &MeshMatrix {
        &self.mesh
    }

    /// Problem size: nodes, segments, filaments, meshes, ports.
    pub fn counts(&self) -> Counts {
        self.counts
    }

    /// Truncated group pairs that are too close for the approximation to be
    /// obviously justified — empty unless
    /// [`assemble_with_coupling`](Self::assemble_with_coupling) truncated
    /// something. Front ends should show these to the user.
    pub fn truncation_warnings(&self) -> &[TruncationWarning] {
        &self.truncation_warnings
    }

    /// Number of connected blocks the internal loops form under their
    /// coupling (see the [module documentation](self)): each is factored on
    /// its own. Zero when there are no internal loops.
    pub fn internal_loop_components(&self) -> usize {
        self.components.len()
    }

    /// The port impedance matrix `Z(ω)`, in ohms, at `frequency` hertz
    /// (`ω = 2πf`): entry `(i, j)` is the voltage across port `i` per unit
    /// current into port `j` with every other port open.
    ///
    /// The direct path: `Z_ee(ω)` is factorized by LU, block by block. It is
    /// the reference the modal path ([`reduce`](Self::reduce)) is checked
    /// against, and what that path falls back on.
    ///
    /// # Errors
    ///
    /// [`SolveError::InvalidFrequency`] for a negative or non-finite
    /// frequency (reported with index 0), [`SolveError::Singular`] if the
    /// factorization breaks down.
    pub fn impedance(&self, frequency: f64) -> Result<DMatrix<Complex<f64>>, SolveError> {
        check_frequency(0, frequency)?;
        self.impedance_direct(frequency)
    }

    /// [`impedance`](Self::impedance) without the frequency check, for
    /// callers that have validated it.
    fn impedance_direct(&self, frequency: f64) -> Result<DMatrix<Complex<f64>>, SolveError> {
        let singular = SolveError::Singular { frequency };
        let z = if self.counts.internal_meshes == 0 {
            if frequency == 0.0 {
                self.r_pp.clone().map(|re| Complex::new(re, 0.0))
            } else {
                complex_impedance(&self.r_pp, &self.l_pp, TAU * frequency)
            }
        } else if frequency == 0.0 {
            let solved = self
                .solve_blocks(|indices| square_block(&self.r_ee, indices), &self.r_ep)
                .ok_or(singular.clone())?;
            (self.r_pp.clone() - self.r_ep.transpose() * solved).map(|re| Complex::new(re, 0.0))
        } else {
            let omega = TAU * frequency;
            let ep = complex_impedance(&self.r_ep, &self.l_ep, omega);
            let solved = self
                .solve_blocks(
                    |indices| complex_block(&self.r_ee, &self.l_ee, indices, omega),
                    &ep,
                )
                .ok_or(singular.clone())?;
            complex_impedance(&self.r_pp, &self.l_pp, omega) - ep.transpose() * solved
        };
        if z.iter()
            .all(|entry| entry.re.is_finite() && entry.im.is_finite())
        {
            Ok(z)
        } else {
            Err(singular)
        }
    }

    /// Filament currents for the port-current phasors `excitation` (one per
    /// port, amperes) at `frequency` hertz.
    ///
    /// Reuses the loop system [`impedance`](Self::impedance) solves: the
    /// internal loop currents are `−Z_ee⁻¹·Z_ep·I_p`, mapped to filaments
    /// through the loop basis. Conventions, units and the power balance are
    /// documented in [`crate::currents`]. Use [`crate::unit_excitation`] for
    /// 1 A into port 1 with the other ports open.
    ///
    /// # Errors
    ///
    /// [`SolveError::InvalidFrequency`], [`SolveError::InvalidExcitation`]
    /// for a wrong-length or non-finite excitation, [`SolveError::Singular`].
    pub fn currents(
        &self,
        frequency: f64,
        excitation: &[Complex<f64>],
    ) -> Result<CurrentSolution, SolveError> {
        solve_currents(
            &self.currents_context(),
            frequency,
            excitation,
            |omega, rhs| {
                self.solve_internal(omega, rhs)
                    .ok_or(SolveError::Singular { frequency })
            },
        )
    }

    /// `Z(ω)` at every one of `frequencies` (hertz), with provenance.
    ///
    /// At [`MODAL_CROSSOVER_FREQUENCIES`] nonzero frequencies the sweep starts
    /// attempting modal reduction. Preparation counts toward `solve_s`. Short
    /// sweeps, DC, rejected preparations and frequencies with excessive
    /// cancellation or non-finite results use [`Self::impedance`]'s direct LU.
    ///
    /// Frequencies are solved concurrently on the `rayon` thread pool, as many
    /// at a time as fit a fixed memory budget; every frequency is an
    /// independent deterministic computation, so the impedances do not depend
    /// on the number of threads.
    ///
    /// # Errors
    ///
    /// As [`impedance`](Self::impedance); the first failing frequency in list
    /// order is reported.
    pub fn sweep(&self, frequencies: &[f64]) -> Result<SweepResult, SolveError> {
        self.sweep_preparing(frequencies, || self.reduce_blocks(false))
            .map(|(result, _)| result)
    }

    /// Sweeps the impedances and returns the selected reduction for subsequent
    /// current solves. Validation, preparation (including a rejected attempt),
    /// and impedance evaluation all contribute to the sweep's solve time.
    /// A `None` handle means to call [`Self::currents`] directly.
    ///
    /// # Errors
    ///
    /// As [`Self::sweep`].
    pub fn sweep_for_currents(
        &self,
        frequencies: &[f64],
    ) -> Result<(SweepResult, Option<ModalReduction<'_>>), SolveError> {
        self.sweep_preparing(frequencies, || self.reduce())
    }

    fn sweep_preparing<'a>(
        &'a self,
        frequencies: &[f64],
        prepare: impl FnOnce() -> Option<ModalReduction<'a>>,
    ) -> Result<(SweepResult, Option<ModalReduction<'a>>), SolveError> {
        let sweep = FrequencySweep::new(frequencies)?;
        let reduction = if selects_modal_reduction(frequencies, self.counts.internal_meshes) {
            prepare()
        } else {
            None
        };
        let result = self.evaluate_sweep(sweep, reduction.as_ref())?;
        Ok((result, reduction))
    }

    /// [`sweep`](Self::sweep) on the direct path at every frequency, whatever
    /// their number: the repeated-LU reference the modal sweep is measured
    /// and checked against.
    ///
    /// # Errors
    ///
    /// As [`sweep`](Self::sweep).
    pub fn sweep_direct(&self, frequencies: &[f64]) -> Result<SweepResult, SolveError> {
        self.evaluate_sweep(FrequencySweep::new(frequencies)?, None)
    }

    fn evaluate_sweep(
        &self,
        sweep: FrequencySweep<'_>,
        reduction: Option<&ModalReduction<'_>>,
    ) -> Result<SweepResult, SolveError> {
        let retained = reduction.map_or(0, |r| r.retained_bytes);
        let available = SWEEP_MEMORY_BUDGET_BYTES - retained;
        // Each frequency may need the direct LU, including during a modal sweep.
        let concurrent = (available / self.direct_work_bytes().max(1)).max(1);
        let blocks = reduction.map(|r| r.blocks.as_slice());
        sweep.evaluate(
            &self.ports,
            self.counts,
            concurrent,
            self.inductance_seconds,
            self.assembly_seconds,
            |frequency| self.impedance_reduced(blocks, frequency),
        )
    }

    fn direct_work_bytes(&self) -> usize {
        // Complex factorization, right-hand sides, port matrices and scratch.
        let order = self
            .counts
            .internal_meshes
            .saturating_add(self.counts.ports);
        order.saturating_mul(order).saturating_mul(32)
    }

    /// The modal reduction of this system: prepared once, it evaluates
    /// `Z(ω)` and the filament currents at any number of frequencies without
    /// another factorization at frequencies that pass the accuracy checks.
    /// Returns `None` if the preparation exceeds the memory budget or fails
    /// the numerical checks. A system without internal loops reduces
    /// to nothing and evaluates `Z(ω) = Z_pp(ω)`.
    ///
    /// Each block retains two port projections, a DC port matrix, eigenvalues,
    /// and (for currents) a back-transform. Preparation is limited by the sweep
    /// memory budget and leaves space for direct fallback. Explicit preparation
    /// happens here, outside the timing of [`ModalReduction::sweep`].
    pub fn reduce(&self) -> Option<ModalReduction<'_>> {
        self.reduce_blocks(true)
    }

    /// Attempts [`Self::reduce`] for a system with internal loops and at least
    /// [`MODAL_CROSSOVER_FREQUENCIES`] nonzero frequencies. To include
    /// preparation in a sweep's reported timing, use [`Self::sweep_for_currents`].
    pub fn reduce_for(&self, frequencies: &[f64]) -> Option<ModalReduction<'_>> {
        if selects_modal_reduction(frequencies, self.counts.internal_meshes) {
            self.reduce()
        } else {
            None
        }
    }

    fn reduce_blocks(&self, with_back_transform: bool) -> Option<ModalReduction<'_>> {
        let budget = ReductionBudget::new(
            self.components.iter().map(Vec::len),
            self.counts.ports,
            with_back_transform,
            self.direct_work_bytes(),
            SWEEP_MEMORY_BUDGET_BYTES,
        )?;
        let mut blocks = Vec::with_capacity(self.components.len());
        for batch in self.components.chunks(budget.concurrent_blocks) {
            let prepared: Option<Vec<_>> = batch
                .par_iter()
                .map(|indices| {
                    let reduction = reduce_block(
                        square_block(&self.r_ee, indices),
                        &square_block(&self.l_ee, indices),
                        &row_block(&self.r_ep, indices),
                        &row_block(&self.l_ep, indices),
                        with_back_transform,
                    )
                    .ok()?;
                    Some(ReducedBlock { indices, reduction })
                })
                .collect();
            blocks.extend(prepared?);
        }
        Some(ModalReduction {
            system: self,
            blocks,
            retained_bytes: budget.retained_bytes,
        })
    }

    /// `Z(ω)` through the reduction, on the direct path at zero frequency
    /// and wherever cancellation or a non-finite value prevents modal evaluation.
    fn impedance_reduced(
        &self,
        blocks: Option<&[ReducedBlock<'_>]>,
        frequency: f64,
    ) -> Result<DMatrix<Complex<f64>>, SolveError> {
        if frequency == 0.0 {
            return self.impedance_direct(frequency);
        }
        match blocks.and_then(|blocks| self.modal_impedance(blocks, frequency)) {
            Some(z) => Ok(z),
            None => self.impedance_direct(frequency),
        }
    }

    /// `Z_pp(ω) − Σ_b S_b(ω)ᵀ (I + jωΛ_b)⁻¹ S_b(ω)`: `None` if any block's
    /// contribution is non-finite or driving-point cancellation is too large.
    fn modal_impedance(
        &self,
        blocks: &[ReducedBlock<'_>],
        frequency: f64,
    ) -> Option<DMatrix<Complex<f64>>> {
        let omega = TAU * frequency;
        let mut z = complex_impedance(&self.r_pp, &self.l_pp, omega);
        for block in blocks {
            block.reduction.subtract_schur_complement(omega, &mut z);
        }
        // A tiny driving-point impedance can lose significant digits in the
        // subtraction of the unreduced port term and the internal response.
        let resolved = (0..self.counts.ports).all(|i| {
            let port_scale = self.r_pp[(i, i)].hypot(omega * self.l_pp[(i, i)]);
            resolves_difference(port_scale, z[(i, i)].norm())
        });
        (resolved && z.iter().all(|v| v.is_finite())).then_some(z)
    }

    /// The internal loop currents `Z_ee⁻¹ · Z_ep · x` at `omega` through the
    /// reduction, for the port-current column `x`; `None` if not finite.
    fn modal_internal(
        &self,
        blocks: &[ReducedBlock<'_>],
        omega: f64,
        x: &[Complex<f64>],
    ) -> Option<DMatrix<Complex<f64>>> {
        let mut internal = DMatrix::zeros(self.counts.internal_meshes, 1);
        for block in blocks {
            let mut scratch = vec![Complex::ZERO; block.indices.len()];
            if !block.reduction.solve_modal(omega, x, &mut scratch) {
                return None;
            }
            for (&index, value) in block.indices.iter().zip(scratch) {
                internal[(index, 0)] = value;
            }
        }
        Some(internal)
    }

    /// `Z_ee⁻¹ · rhs`, one LU factorization per connected block, the blocks
    /// in parallel; `None` if a block is exactly singular. `block` builds the
    /// block's `Z_ee` (the real `R_ee` at zero frequency).
    fn solve_blocks<T>(
        &self,
        block: impl Fn(&[usize]) -> DMatrix<T> + Sync,
        rhs: &DMatrix<T>,
    ) -> Option<DMatrix<T>>
    where
        T: ComplexField + Copy + Send + Sync,
    {
        let mut solved = DMatrix::zeros(rhs.nrows(), rhs.ncols());
        let blocks: Vec<Option<DMatrix<T>>> = self
            .components
            .par_iter()
            .map(|indices| {
                let b = DMatrix::from_fn(indices.len(), rhs.ncols(), |a, j| rhs[(indices[a], j)]);
                lu_solve(block(indices), &b)
            })
            .collect();
        for (indices, x) in self.components.iter().zip(blocks) {
            let x = x?;
            for (a, &index) in indices.iter().enumerate() {
                for j in 0..x.ncols() {
                    solved[(index, j)] = x[(a, j)];
                }
            }
        }
        Some(solved)
    }

    /// `Z_ee⁻¹ · rhs` on the direct path at `omega`.
    fn solve_internal(
        &self,
        omega: f64,
        rhs: &DMatrix<Complex<f64>>,
    ) -> Option<DMatrix<Complex<f64>>> {
        self.solve_blocks(
            |indices| complex_block(&self.r_ee, &self.l_ee, indices, omega),
            rhs,
        )
    }

    fn currents_context(&self) -> CurrentsContext<'_> {
        CurrentsContext {
            layout: &self.layout,
            filaments: &self.filaments,
            resistances: &self.resistances,
            mesh: &self.mesh,
            r_ep: &self.r_ep,
            l_ep: &self.l_ep,
            r_pp: &self.r_pp,
            l_pp: &self.l_pp,
        }
    }
}

/// One connected block of the internal loops with its modal reduction.
#[derive(Debug)]
struct ReducedBlock<'a> {
    /// The block's internal loop indices, in increasing order.
    indices: &'a [usize],
    reduction: BlockReduction,
}

/// A [`MeshSystem`] reduced once for evaluation at many frequencies:
/// [`MeshSystem::reduce`] builds it, and it borrows the system.
///
/// The impedance is [`impedance`](Self::impedance) as
/// [`MeshSystem::impedance`] computes it, up to rounding, at `O(m · p²)` per
/// frequency instead of an `O(m³)` factorization; the currents
/// ([`currents`](Self::currents)) cost `O(m² · p)`. Zero frequency and any
/// frequency with excessive cancellation or a non-finite result take the
/// system's direct path.
#[derive(Debug)]
pub struct ModalReduction<'a> {
    system: &'a MeshSystem,
    blocks: Vec<ReducedBlock<'a>>,
    retained_bytes: usize,
}

impl<'a> ModalReduction<'a> {
    /// The port impedance matrix `Z(ω)`, in ohms, at `frequency` hertz; as
    /// [`MeshSystem::impedance`], evaluated from the reduction.
    ///
    /// # Errors
    ///
    /// As [`MeshSystem::impedance`].
    pub fn impedance(&self, frequency: f64) -> Result<DMatrix<Complex<f64>>, SolveError> {
        check_frequency(0, frequency)?;
        self.system.impedance_reduced(Some(&self.blocks), frequency)
    }

    /// Filament currents for the port-current phasors `excitation` (one per
    /// port, amperes) at `frequency` hertz; as [`MeshSystem::currents`], the
    /// internal loop currents through the reduction's back-transform.
    ///
    /// # Errors
    ///
    /// As [`MeshSystem::currents`].
    pub fn currents(
        &self,
        frequency: f64,
        excitation: &[Complex<f64>],
    ) -> Result<CurrentSolution, SolveError> {
        let system = self.system;
        if frequency == 0.0 {
            return system.currents(frequency, excitation);
        }
        let modal = solve_currents(
            &system.currents_context(),
            frequency,
            excitation,
            |omega, _| {
                system
                    .modal_internal(&self.blocks, omega, excitation)
                    .ok_or(SolveError::Singular { frequency })
            },
        );
        match modal {
            Ok(solution) => {
                // For passive R and L, |A_ij| <= sqrt(A_ii A_jj). Bound the
                // unreduced apparent power before taking the small real part
                // of Iᴴ V. Strong cancellation needs the reference solve.
                let omega = TAU * frequency;
                let scale: f64 = excitation
                    .iter()
                    .enumerate()
                    .map(|(i, current)| {
                        current.norm() * (system.r_pp[(i, i)] + omega * system.l_pp[(i, i)]).sqrt()
                    })
                    .sum();
                if resolves_difference(0.5 * scale * scale, solution.power_balance.input_w.abs()) {
                    return Ok(solution);
                }
            }
            Err(SolveError::Singular { .. }) => (),
            Err(error) => return Err(error),
        }
        system.currents(frequency, excitation)
    }

    /// `Z(ω)` at every one of `frequencies` (hertz), with provenance: as
    /// [`MeshSystem::sweep`], every nonzero frequency through this
    /// reduction. The reduction is already prepared, so `solve_s` covers
    /// evaluation only; [`MeshSystem::sweep`] prepares its own and reports
    /// that time as well.
    ///
    /// # Errors
    ///
    /// As [`MeshSystem::sweep`].
    pub fn sweep(&self, frequencies: &[f64]) -> Result<SweepResult, SolveError> {
        self.system
            .evaluate_sweep(FrequencySweep::new(frequencies)?, Some(self))
    }
}

/// Screen cancellation against the required modal/direct relative agreement.
/// Allow a margin for rounding in the projections, accumulation and subtraction.
fn resolves_difference(scale: f64, result: f64) -> bool {
    const RELATIVE_TOLERANCE: f64 = 1e-11;
    const ROUNDING_MARGIN: f64 = 32.0 * f64::EPSILON;
    scale.is_finite()
        && result.is_finite()
        && ROUNDING_MARGIN * scale <= RELATIVE_TOLERANCE * result
}

/// Whether a sweep of `frequencies` on a system of `internal_meshes` internal
/// loops prepares the modal reduction: enough nonzero frequencies to amortize
/// it, and a factorization to save.
fn selects_modal_reduction(frequencies: &[f64], internal_meshes: usize) -> bool {
    internal_meshes > 0
        && frequencies
            .iter()
            .filter(|&&frequency| frequency != 0.0)
            .count()
            >= MODAL_CROSSOVER_FREQUENCIES
}

/// The connected components of `m` nodes under the coupling of two symmetric
/// matrices: `i` and `j` are adjacent when either entry `(i, j)` is nonzero.
/// Each component's indices in increasing order, the components in
/// increasing order of their first index.
fn connected_components(first: &DMatrix<f64>, second: &DMatrix<f64>) -> Vec<Vec<usize>> {
    let m = first.nrows();
    // Union-find with the smaller index always the root, so a component's
    // root is its first loop; paths are compressed as they are walked.
    let mut parent: Vec<usize> = (0..m).collect();
    let find = |parent: &mut [usize], start: usize| {
        let mut root = start;
        while parent[root] != root {
            root = parent[root];
        }
        let mut node = start;
        while parent[node] != root {
            let next = parent[node];
            parent[node] = root;
            node = next;
        }
        root
    };
    for j in 1..m {
        let (a, b) = (first.column(j), second.column(j));
        for i in 0..j {
            if a[i] != 0.0 || b[i] != 0.0 {
                let (ri, rj) = (find(&mut parent, i), find(&mut parent, j));
                match ri.cmp(&rj) {
                    std::cmp::Ordering::Less => parent[rj] = ri,
                    std::cmp::Ordering::Greater => parent[ri] = rj,
                    std::cmp::Ordering::Equal => {}
                }
            }
        }
    }
    let mut groups: Vec<Vec<usize>> = vec![Vec::new(); m];
    for i in 0..m {
        groups[find(&mut parent, i)].push(i);
    }
    groups
        .into_iter()
        .filter(|group| !group.is_empty())
        .collect()
}

/// The square sub-matrix of `matrix` on the rows and columns `indices`.
fn square_block(matrix: &DMatrix<f64>, indices: &[usize]) -> DMatrix<f64> {
    DMatrix::from_fn(indices.len(), indices.len(), |a, b| {
        matrix[(indices[a], indices[b])]
    })
}

/// The rows `indices` of `matrix`, all its columns.
fn row_block(matrix: &DMatrix<f64>, indices: &[usize]) -> DMatrix<f64> {
    DMatrix::from_fn(indices.len(), matrix.ncols(), |a, j| {
        matrix[(indices[a], j)]
    })
}

/// `R + jωL` on the square sub-matrix of rows and columns `indices`, built
/// straight from the real blocks.
fn complex_block(
    r: &DMatrix<f64>,
    l: &DMatrix<f64>,
    indices: &[usize],
    omega: f64,
) -> DMatrix<Complex<f64>> {
    DMatrix::from_fn(indices.len(), indices.len(), |a, b| {
        let (i, j) = (indices[a], indices[b]);
        Complex::new(r[(i, j)], omega * l[(i, j)])
    })
}

/// Extracts the port impedance matrix of `geometry` at every one of
/// `frequencies` (hertz): [`MeshSystem::assemble`] followed by
/// [`MeshSystem::sweep`].
///
/// # Errors
///
/// As those two.
///
/// # Example
///
/// ```
/// use fasterhenry::{solve, Discretization, Geometry, Node, Port, SegmentDef};
///
/// // A 10 mm × 1 mm × 35 µm copper trace, 5 × 2 filaments.
/// let mut geometry = Geometry::new();
/// let a = geometry.add_node(Node::new(0.0, 0.0, 0.0))?;
/// let b = geometry.add_node(Node::new(10e-3, 0.0, 0.0))?;
/// geometry.add_segment(SegmentDef::new(a, b, 1e-3, 35e-6, 5.8e7))?;
///
/// let result = solve(
///     &geometry,
///     &[Port::new(a, b)],
///     &Discretization::uniform(5, 2),
///     &[0.0, 1e6, 1e9],
/// )?;
///
/// // At DC the trace is its resistance l / (σ·w·h) …
/// let dc = result.impedance_ohm[0][(0, 0)];
/// assert!((dc.re - 10e-3 / (5.8e7 * 1e-3 * 35e-6)).abs() < 1e-12 * dc.re);
/// assert_eq!(dc.im, 0.0);
/// // … and the skin effect raises it with frequency.
/// assert!(result.impedance_ohm[2][(0, 0)].re > dc.re);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub fn solve(
    geometry: &Geometry,
    ports: &[Port],
    discretization: &Discretization,
    frequencies: &[f64],
) -> Result<SweepResult, SolveError> {
    MeshSystem::assemble(geometry, ports, discretization)?.sweep(frequencies)
}

/// DC resistance of a filament, `R = l / (σ·A)`, in ohms.
pub fn filament_resistance(filament: &Filament) -> f64 {
    filament.length() / (filament.sigma() * filament.area())
}

/// Every segment of `geometry` cut into filaments, segment by segment, with
/// the number of filaments of each segment.
pub(crate) fn discretize_geometry(
    geometry: &Geometry,
    discretization: &Discretization,
) -> Result<(Vec<Filament>, Vec<usize>), SolveError> {
    discretization.validate(geometry.segment_count())?;
    let mut filaments = Vec::new();
    let mut per_segment = Vec::with_capacity(geometry.segment_count());
    for (index, segment) in geometry.segments().enumerate() {
        let bundle = match discretization {
            Discretization::Uniform(s) => discretize(&segment, s.nw, s.nh),
            Discretization::PerSegment(list) => {
                discretize(&segment, list[index].nw, list[index].nh)
            }
            Discretization::Graded(g) => {
                discretize_graded_per_axis(&segment, g.nw, g.nh, g.ratio, g.ratio)
            }
            Discretization::PerSegmentGraded(list) => {
                let g = &list[index];
                discretize_graded_per_axis(&segment, g.nw, g.nh, g.width_ratio, g.height_ratio)
            }
            Discretization::SkinDepth(g) => {
                let grid = g.grid(&segment);
                discretize_graded_per_axis(&segment, grid.nw, grid.nh, g.ratio, g.ratio)
            }
        }
        .map_err(|source| SolveError::Discretize {
            segment: index,
            source,
        })?;
        per_segment.push(bundle.len());
        filaments.extend(bundle);
    }
    Ok((filaments, per_segment))
}

fn check_excitation(ports: usize, excitation: &[Complex<f64>]) -> Result<(), SolveError> {
    if excitation.len() == ports
        && excitation
            .iter()
            .all(|e| e.re.is_finite() && e.im.is_finite())
    {
        Ok(())
    } else {
        Err(SolveError::InvalidExcitation {
            expected: ports,
            got: excitation.len(),
        })
    }
}

pub(crate) fn check_frequency(index: usize, value: f64) -> Result<(), SolveError> {
    if value.is_finite() && value >= 0.0 {
        Ok(())
    } else {
        Err(SolveError::InvalidFrequency { index, value })
    }
}

/// `R + jωL` as a complex matrix: entry `(i, j)` is
/// `r[(i, j)] + j·ω·l[(i, j)]`. Both solver paths build their complex mesh
/// blocks this way.
pub(crate) fn complex_impedance(
    r: &DMatrix<f64>,
    l: &DMatrix<f64>,
    omega: f64,
) -> DMatrix<Complex<f64>> {
    r.zip_map(l, |r, l| Complex::new(r, omega * l))
}

/// `R + jωL` for the stored diagonal only — element `i` is
/// `r[i] + j·ω·l[i]` — as the Jacobi preconditioner wants it.
pub(crate) fn complex_diagonal(r: &[f64], l: &[f64], omega: f64) -> Vec<Complex<f64>> {
    r.iter()
        .zip(l)
        .map(|(&r, &l)| Complex::new(r, omega * l))
        .collect()
}

/// A frequency list validated before preparation, with the start of its solve timer.
pub(crate) struct FrequencySweep<'a> {
    frequencies: &'a [f64],
    start: Instant,
}

impl<'a> FrequencySweep<'a> {
    pub(crate) fn new(frequencies: &'a [f64]) -> Result<Self, SolveError> {
        let start = Instant::now();
        for (index, &frequency) in frequencies.iter().enumerate() {
            check_frequency(index, frequency)?;
        }
        Ok(Self { frequencies, start })
    }

    pub(crate) fn evaluate(
        self,
        ports: &[Port],
        counts: Counts,
        concurrent: usize,
        inductance_seconds: f64,
        assembly_seconds: f64,
        impedance_at: impl Fn(f64) -> Result<DMatrix<Complex<f64>>, SolveError> + Sync,
    ) -> Result<SweepResult, SolveError> {
        let Self { frequencies, start } = self;
        let mut impedance = Vec::with_capacity(frequencies.len());
        for chunk in frequencies.chunks(concurrent) {
            let solved: Vec<_> = chunk.par_iter().map(|&f| impedance_at(f)).collect();
            for z in solved {
                impedance.push(z?);
            }
        }
        let solve_seconds = start.elapsed().as_secs_f64();
        Ok(SweepResult {
            schema_version: SweepResult::SCHEMA_VERSION,
            ports: ports.to_vec(),
            frequencies_hz: frequencies.to_vec(),
            impedance_ohm: impedance,
            provenance: Provenance {
                fasterhenry_version: crate::VERSION.to_owned(),
                counts,
                timing: Some(Timing {
                    threads: rayon::current_num_threads(),
                    inductance_s: inductance_seconds,
                    assembly_s: assembly_seconds,
                    solve_s: solve_seconds,
                    total_s: assembly_seconds + solve_seconds,
                }),
            },
        })
    }
}

/// The shared inputs of the two `currents` implementations: the fields
/// [`MeshSystem`] and [`IterativeSystem`](crate::IterativeSystem) hold in
/// common, borrowed for one solve.
pub(crate) struct CurrentsContext<'a> {
    pub(crate) layout: &'a Layout,
    pub(crate) filaments: &'a [Filament],
    pub(crate) resistances: &'a [f64],
    pub(crate) mesh: &'a MeshMatrix,
    pub(crate) r_ep: &'a DMatrix<f64>,
    pub(crate) l_ep: &'a DMatrix<f64>,
    pub(crate) r_pp: &'a DMatrix<f64>,
    pub(crate) l_pp: &'a DMatrix<f64>,
}

/// The solve envelope both `currents` implementations share: validate the
/// inputs, build the port-coupled blocks `Z_ep`/`Z_pp`, hand the right-hand
/// side `Z_ep·I_p` to `solve_internal` (a dense LU solve for
/// [`MeshSystem`], one GMRES solve for
/// [`IterativeSystem`](crate::IterativeSystem)), negate its result into the
/// internal loop currents `−Z_ee⁻¹·Z_ep·I_p`, form the port voltages
/// `V_p = Z_pp·I_p + Z_epᵀ·I_e`, and package the
/// [`CurrentSolution`](crate::currents::CurrentSolution). When the mesh has
/// no internal loops nothing is solved.
///
/// # Errors
///
/// [`SolveError::InvalidFrequency`], [`SolveError::InvalidExcitation`] for a
/// wrong-length or non-finite excitation, otherwise whatever `solve_internal`
/// returns, plus [`SolveError::Singular`] for a non-finite result.
pub(crate) fn solve_currents(
    ctx: &CurrentsContext<'_>,
    frequency: f64,
    excitation: &[Complex<f64>],
    solve_internal: impl FnOnce(
        f64,
        &DMatrix<Complex<f64>>,
    ) -> Result<DMatrix<Complex<f64>>, SolveError>,
) -> Result<CurrentSolution, SolveError> {
    check_frequency(0, frequency)?;
    check_excitation(ctx.mesh.port_count(), excitation)?;
    let singular = SolveError::Singular { frequency };
    let omega = std::f64::consts::TAU * frequency;
    let complex = |r, l| complex_impedance(r, l, omega);
    let (ep, pp) = (complex(ctx.r_ep, ctx.l_ep), complex(ctx.r_pp, ctx.l_pp));
    let current = DMatrix::from_column_slice(excitation.len(), 1, excitation);
    let internal = if ctx.mesh.internal_count() == 0 {
        DMatrix::zeros(0, 1)
    } else {
        -solve_internal(omega, &(&ep * &current))?
    };
    let voltage = &pp * &current + ep.transpose() * &internal;
    if internal
        .iter()
        .chain(voltage.iter())
        .any(|e| !(e.re.is_finite() && e.im.is_finite()))
    {
        return Err(singular);
    }
    Ok(assemble_solution(
        ctx.layout,
        ctx.filaments,
        ctx.resistances,
        ctx.mesh,
        frequency,
        excitation,
        internal.as_slice(),
        voltage.as_slice(),
    ))
}

/// `pp − epᵀ · ee⁻¹ · ep` by one LU factorization with partial pivoting of
/// the whole internal block; `None` if `ee` is exactly singular. The
/// transpose is plain, not conjugated: the mesh impedance matrix is complex
/// *symmetric*. The monolithic reference the blockwise direct path and the
/// modal path are checked against in the crate's tests.
#[cfg(test)]
fn schur_complement<T: ComplexField + Copy + Send + Sync>(
    ee: DMatrix<T>,
    ep: &DMatrix<T>,
    pp: DMatrix<T>,
) -> Option<DMatrix<T>> {
    if ee.is_empty() {
        return Some(pp);
    }
    let solved = lu_solve(ee, ep)?;
    Some(pp - ep.transpose() * solved)
}

/// The congruence `M · B · Mᵀ` of a symmetric branch matrix `B` with the loop
/// basis, as its loop partitions `(ee, ep, pp)`: `ee` the internal–internal
/// block, `ep` the internal–port block with one row per internal loop and one
/// column per port, and `pp` the port–port block.
/// `accumulate(branch, sign, row)` must add `sign ·` (row `branch` of `B`) to
/// `row`.
///
/// The blocks are built in place, without a full-loop intermediate: row `i`
/// of `M · B` is formed once per internal loop and serves both `ee` and `ep`.
/// Only the upper triangle of each square block is computed and then
/// mirrored, so those blocks are symmetric to the last bit.
fn congruence(
    mesh: &MeshMatrix,
    branches: usize,
    accumulate: impl Fn(usize, f64, &mut [f64]) + Sync,
) -> (DMatrix<f64>, DMatrix<f64>, DMatrix<f64>) {
    let internal = mesh.internal_count();
    let ports = mesh.port_count();
    if mesh.loop_count() == 0 || branches == 0 {
        return (
            DMatrix::zeros(internal, internal),
            DMatrix::zeros(internal, ports),
            DMatrix::zeros(ports, ports),
        );
    }
    // Row `i` of `M · B`, then its products with rows `j ≥ i` of `M`.
    let dot = |product: &[f64], row: &[(usize, f64)]| -> f64 {
        row.iter()
            .map(|&(branch, sign)| sign * product[branch])
            .sum()
    };
    let mut ee = vec![0.0; internal * internal];
    let mut ep = vec![0.0; internal * ports];
    let mut pp = vec![0.0; ports * ports];
    let init = || vec![0.0; branches];
    if internal > 0 {
        let fill = |product: &mut [f64], i: usize, ee_row: &mut [f64], ep_row: &mut [f64]| {
            product.fill(0.0);
            for &(branch, sign) in mesh.row(i) {
                accumulate(branch, sign, product);
            }
            for (j, slot) in ee_row.iter_mut().enumerate().skip(i) {
                *slot = dot(product, mesh.row(j));
            }
            for (p, slot) in ep_row.iter_mut().enumerate() {
                *slot = dot(product, mesh.row(internal + p));
            }
        };
        if ports > 0 {
            ee.par_chunks_mut(internal)
                .zip(ep.par_chunks_mut(ports))
                .enumerate()
                .for_each_init(init, |product, (i, (ee_row, ep_row))| {
                    fill(product, i, ee_row, ep_row)
                });
        } else {
            ee.par_chunks_mut(internal)
                .enumerate()
                .for_each_init(init, |product, (i, ee_row)| {
                    fill(product, i, ee_row, &mut [])
                });
        }
    }
    if ports > 0 {
        pp.par_chunks_mut(ports)
            .enumerate()
            .for_each_init(init, |product, (p, out)| {
                product.fill(0.0);
                for &(branch, sign) in mesh.row(internal + p) {
                    accumulate(branch, sign, product);
                }
                for (q, slot) in out.iter_mut().enumerate().skip(p) {
                    *slot = dot(product, mesh.row(internal + q));
                }
            });
    }
    for (buf, n) in [(&mut ee, internal), (&mut pp, ports)] {
        // Mirror the upper triangle into the lower triangle in place; a
        // symmetric matrix has identical row-major and column-major storage,
        // so `from_vec` can take the buffer over.
        for i in 0..n {
            for j in (i + 1)..n {
                buf[j * n + i] = buf[i * n + j];
            }
        }
    }
    (
        DMatrix::from_vec(internal, internal, ee),
        DMatrix::from_row_slice(internal, ports, &ep),
        DMatrix::from_vec(ports, ports, pp),
    )
}

#[cfg(test)]
mod solver_choice_tests {
    use super::*;

    #[test]
    fn auto_switches_paths_at_the_threshold() {
        let auto = SolverChoice::default();
        assert_eq!(auto, SolverChoice::Auto);
        assert_eq!(auto.resolve(0), Solver::Dense);
        assert_eq!(auto.resolve(DENSE_PATH_MAX_FILAMENTS), Solver::Dense);
        assert_eq!(
            auto.resolve(DENSE_PATH_MAX_FILAMENTS + 1),
            Solver::Iterative
        );
    }

    #[test]
    fn an_explicit_choice_ignores_the_threshold() {
        for filaments in [1, DENSE_PATH_MAX_FILAMENTS, 10 * DENSE_PATH_MAX_FILAMENTS] {
            assert_eq!(SolverChoice::Dense.resolve(filaments), Solver::Dense);
            assert_eq!(
                SolverChoice::Iterative.resolve(filaments),
                Solver::Iterative
            );
        }
    }

    #[test]
    fn paths_print_as_their_command_line_names() {
        assert_eq!(Solver::Dense.to_string(), "dense");
        assert_eq!(Solver::Iterative.to_string(), "iterative");
    }
}

#[cfg(test)]
mod bridge_tests {
    use super::*;
    use crate::geometry::{Geometry, Node, NodeId, SegmentDef};
    use crate::mesh::Port;

    /// Trace in parallel with a via–plane–via return path: the topology
    /// that caught the loop-partition bug. Plain resistors at DC; the
    /// answer is the parallel combination, independent of the forest.
    #[test]
    fn bridge_topology_dc_parallel() {
        let sigma = 5.8e7;
        let (w, t) = (0.2e-3, 35e-6);
        let mut g = Geometry::new();
        // Node/segment order matters for the forest: plane first (the
        // ground-plane builder's order), trace second, vias last.
        let n1 = NodeId(g.add_node(Node::new(2.5e-3, 0.0, -t / 2.0)).unwrap().0);
        let n2 = NodeId(g.add_node(Node::new(7.5e-3, 0.0, -t / 2.0)).unwrap().0);
        let a = NodeId(g.add_node(Node::new(2.5e-3, 0.0, 0.5e-3)).unwrap().0);
        let b = NodeId(g.add_node(Node::new(7.5e-3, 0.0, 0.5e-3)).unwrap().0);
        g.add_segment(SegmentDef::new(n1, n2, 2.0e-3, t, sigma))
            .unwrap(); // plane bar
        g.add_segment(SegmentDef::new(a, b, w, t, sigma)).unwrap(); // trace
        g.add_segment(SegmentDef::new(a, n1, w, t, sigma)).unwrap(); // via a
        g.add_segment(SegmentDef::new(b, n2, w, t, sigma)).unwrap(); // via b
        let ports = vec![Port::new(a, b)];
        let d = Discretization::PerSegment(vec![Subdivision::SINGLE; 4]);
        let system = MeshSystem::assemble(&g, &ports, &d).unwrap();
        println!(
            "r_ee {}\nr_ep {}\nr_pp {}",
            system.r_ee, system.r_ep, system.r_pp
        );
        let r_trace = 5.0e-3 / (sigma * w * t);
        let r_path = 2.0 * 0.5175e-3 / (sigma * w * t) + 5.0e-3 / (sigma * 2.0e-3 * t);
        let parallel = r_trace * r_path / (r_trace + r_path);
        let z = system.impedance(0.0).unwrap();
        println!(
            "Z = {:.9e}, parallel {parallel:.9e}, trace {r_trace:.9e}",
            z[(0, 0)].re
        );
        assert!(
            (z[(0, 0)].re - parallel).abs() < 1e-6 * parallel,
            "bridge DC {} vs parallel {}",
            z[(0, 0)].re,
            parallel
        );
    }
}

#[cfg(test)]
mod congruence_tests {
    use super::*;
    use crate::geometry::{Node, NodeId, SegmentDef};

    const COPPER: f64 = 5.8e7;

    /// The 1 mm square ring 0-1-2-3-0.
    fn ring() -> (Geometry, [NodeId; 4]) {
        let mut g = Geometry::new();
        let nodes = [
            g.add_node(Node::from([0.0, 0.0, 0.0])).unwrap(),
            g.add_node(Node::from([1e-3, 0.0, 0.0])).unwrap(),
            g.add_node(Node::from([1e-3, 1e-3, 0.0])).unwrap(),
            g.add_node(Node::from([0.0, 1e-3, 0.0])).unwrap(),
        ];
        for (a, b) in [(0, 1), (1, 2), (2, 3), (0, 3)] {
            g.add_segment(SegmentDef::new(nodes[a], nodes[b], 1e-4, 1e-4, COPPER))
                .unwrap();
        }
        (g, nodes)
    }

    /// Ports across the ring's diagonal and across one corner, so the two
    /// port loops differ.
    fn ports(nodes: [NodeId; 4]) -> Vec<Port> {
        vec![Port::new(nodes[0], nodes[2]), Port::new(nodes[1], nodes[2])]
    }

    /// `congruence` as it was before it was partitioned: the full
    /// `M · B · Mᵀ` through a full-loop upper triangle, then mirrored.
    fn full_congruence(
        mesh: &MeshMatrix,
        branches: usize,
        accumulate: impl Fn(usize, f64, &mut [f64]) + Sync,
    ) -> DMatrix<f64> {
        let loops = mesh.loop_count();
        if loops == 0 || branches == 0 {
            return DMatrix::zeros(loops, loops);
        }
        let mut upper = vec![0.0; loops * loops];
        upper.par_chunks_mut(loops).enumerate().for_each_init(
            || vec![0.0; branches],
            |product, (i, out)| {
                product.fill(0.0);
                for &(branch, sign) in mesh.row(i) {
                    accumulate(branch, sign, product);
                }
                for (j, slot) in out.iter_mut().enumerate().skip(i) {
                    *slot = mesh
                        .row(j)
                        .iter()
                        .map(|&(branch, sign)| sign * product[branch])
                        .sum();
                }
            },
        );
        DMatrix::from_fn(loops, loops, |i, j| upper[i.min(j) * loops + i.max(j)])
    }

    fn block(m: &DMatrix<f64>, r0: usize, c0: usize, rows: usize, cols: usize) -> DMatrix<f64> {
        m.view((r0, c0), (rows, cols)).into_owned()
    }

    fn assert_same_bits(actual: &DMatrix<f64>, expected: &DMatrix<f64>, what: &str) {
        assert_eq!(actual.shape(), expected.shape(), "{what}: shape");
        for (a, e) in actual.iter().zip(expected.iter()) {
            assert_eq!(a.to_bits(), e.to_bits(), "{what}: {a:e} vs {e:e}");
        }
    }

    fn assert_symmetric(m: &DMatrix<f64>, what: &str) {
        assert_eq!(m.nrows(), m.ncols(), "{what}: not square");
        for i in 0..m.nrows() {
            for j in 0..i {
                assert_eq!(
                    m[(i, j)].to_bits(),
                    m[(j, i)].to_bits(),
                    "{what}: ({i}, {j})"
                );
            }
        }
    }

    /// A symmetric branch matrix with rounding in every entry.
    fn branch_entry(a: usize, b: usize) -> f64 {
        0.3 * ((a + 1) * (b + 1)) as f64 + 1.0 / (a * a + b * b + 1) as f64
    }

    fn synthetic() -> impl Fn(usize, f64, &mut [f64]) + Sync {
        |branch, sign, row| {
            for (k, slot) in row.iter_mut().enumerate() {
                *slot += sign * branch_entry(branch, k);
            }
        }
    }

    fn assert_all_zero(blocks: [&DMatrix<f64>; 3]) {
        for m in blocks {
            assert!(m.iter().all(|v| v.to_bits() == 0), "{m:.3e}");
        }
    }

    #[test]
    fn assembled_blocks_are_the_full_congruences_bit_for_bit() {
        let (g, nodes) = ring();
        let d = Discretization::PerSegment(vec![
            Subdivision::new(2, 1),
            Subdivision::SINGLE,
            Subdivision::new(2, 1),
            Subdivision::SINGLE,
        ]);
        let system = MeshSystem::assemble(&g, &ports(nodes), &d).unwrap();
        let mesh = system.mesh();
        let (internal, port_count) = (mesh.internal_count(), mesh.port_count());
        assert_eq!((internal, port_count), (3, 2));
        let branches = system.filaments().len();
        let inductance = partial_inductance_matrix(system.filaments()).unwrap();
        let resistance = system.filament_resistances();
        let l = full_congruence(mesh, branches, |branch, sign, row| {
            for (slot, value) in row.iter_mut().zip(inductance.column(branch).iter()) {
                *slot += sign * value;
            }
        });
        let r = full_congruence(mesh, branches, |branch, sign, row| {
            row[branch] += sign * resistance[branch];
        });
        for (what, actual, expected) in [
            ("r_ee", &system.r_ee, block(&r, 0, 0, internal, internal)),
            (
                "r_ep",
                &system.r_ep,
                block(&r, 0, internal, internal, port_count),
            ),
            (
                "r_pp",
                &system.r_pp,
                block(&r, internal, internal, port_count, port_count),
            ),
            ("l_ee", &system.l_ee, block(&l, 0, 0, internal, internal)),
            (
                "l_ep",
                &system.l_ep,
                block(&l, 0, internal, internal, port_count),
            ),
            (
                "l_pp",
                &system.l_pp,
                block(&l, internal, internal, port_count, port_count),
            ),
        ] {
            assert_same_bits(actual, &expected, what);
            if what.ends_with("ee") || what.ends_with("pp") {
                assert_symmetric(actual, what);
            }
        }
    }

    #[test]
    fn blocks_are_the_full_congruence_bit_for_bit() {
        let (g, nodes) = ring();
        let mesh = MeshMatrix::build(&g, &[2, 1, 2, 1], &ports(nodes)).unwrap();
        let (internal, port_count) = (mesh.internal_count(), mesh.port_count());
        assert_eq!((internal, port_count), (3, 2));
        let (ee, ep, pp) = congruence(&mesh, mesh.branch_count(), synthetic());
        let full = full_congruence(&mesh, mesh.branch_count(), synthetic());
        assert_eq!(ee.shape(), (3, 3));
        assert_eq!(ep.shape(), (3, 2));
        assert_eq!(pp.shape(), (2, 2));
        assert_same_bits(&ee, &block(&full, 0, 0, internal, internal), "ee");
        assert_same_bits(&ep, &block(&full, 0, internal, internal, port_count), "ep");
        assert_same_bits(
            &pp,
            &block(&full, internal, internal, port_count, port_count),
            "pp",
        );
        assert_symmetric(&ee, "ee");
        assert_symmetric(&pp, "pp");
    }

    #[test]
    fn a_port_only_basis_leaves_the_internal_blocks_empty() {
        let mut g = Geometry::new();
        let nodes = [
            g.add_node(Node::from([0.0, 0.0, 0.0])).unwrap(),
            g.add_node(Node::from([1e-3, 0.0, 0.0])).unwrap(),
            g.add_node(Node::from([2e-3, 0.0, 0.0])).unwrap(),
        ];
        for (a, b) in [(0, 1), (1, 2)] {
            g.add_segment(SegmentDef::new(nodes[a], nodes[b], 1e-4, 1e-4, COPPER))
                .unwrap();
        }
        let ports = vec![Port::new(nodes[0], nodes[2]), Port::new(nodes[1], nodes[2])];
        let mesh = MeshMatrix::build(&g, &[1, 1], &ports).unwrap();
        assert_eq!((mesh.internal_count(), mesh.port_count()), (0, 2));
        let (ee, ep, pp) = congruence(&mesh, mesh.branch_count(), synthetic());
        let full = full_congruence(&mesh, mesh.branch_count(), synthetic());
        assert_eq!(ee.shape(), (0, 0));
        assert_eq!(ep.shape(), (0, 2));
        assert_eq!(pp.shape(), (2, 2));
        assert_same_bits(&pp, &full, "pp");
        assert_symmetric(&pp, "pp");
    }

    #[test]
    fn a_basis_without_ports_leaves_the_port_blocks_empty() {
        let (g, nodes) = ring();
        let with_ports = MeshMatrix::build(&g, &[2, 1, 2, 1], &ports(nodes)).unwrap();
        let internal = with_ports.internal_count();
        let rows = (0..internal).map(|i| with_ports.row(i).to_vec()).collect();
        let mesh = MeshMatrix::from_rows(rows, with_ports.branch_count(), internal);
        assert_eq!((mesh.internal_count(), mesh.port_count()), (3, 0));
        let (ee, ep, pp) = congruence(&mesh, mesh.branch_count(), synthetic());
        let full = full_congruence(&with_ports, with_ports.branch_count(), synthetic());
        assert_eq!(ee.shape(), (3, 3));
        assert_eq!(ep.shape(), (3, 0));
        assert_eq!(pp.shape(), (0, 0));
        assert_same_bits(&ee, &block(&full, 0, 0, 3, 3), "ee");
        assert_symmetric(&ee, "ee");
    }

    #[test]
    fn no_branches_gives_zero_blocks() {
        let (g, nodes) = ring();
        let mesh = MeshMatrix::build(&g, &[2, 1, 2, 1], &ports(nodes)).unwrap();
        let (ee, ep, pp) = congruence(&mesh, 0, synthetic());
        assert_eq!(ee.shape(), (3, 3));
        assert_eq!(ep.shape(), (3, 2));
        assert_eq!(pp.shape(), (2, 2));
        assert_all_zero([&ee, &ep, &pp]);
    }

    #[test]
    fn an_empty_basis_gives_empty_blocks() {
        let mesh = MeshMatrix::from_rows(vec![], 0, 0);
        let (ee, ep, pp) = congruence(&mesh, 4, synthetic());
        assert_eq!(ee.shape(), (0, 0));
        assert_eq!(ep.shape(), (0, 0));
        assert_eq!(pp.shape(), (0, 0));
    }
}

#[cfg(test)]
mod block_tests {
    use super::*;
    use crate::geometry::{Node, SegmentDef};

    const COPPER: f64 = 5.8e7;

    /// A Manhattan chain: `bars` x-directed bars joined by y-directed jogs,
    /// each segment a 3 × 2 bundle, one port across the chain. Its bundle
    /// loops split into an x block and a y block.
    fn manhattan(bars: usize) -> (MeshSystem, usize) {
        let mut g = Geometry::new();
        let mut nodes = Vec::new();
        let (length, pitch) = (1e-3, 50e-6);
        nodes.push(g.add_node(Node::new(0.0, 0.0, 0.0)).unwrap());
        for bar in 0..bars {
            let y = bar as f64 * pitch;
            let x_far = if bar % 2 == 0 { length } else { 0.0 };
            for (x, y) in [(x_far, y), (x_far, y + pitch)] {
                nodes.push(g.add_node(Node::new(x, y, 0.0)).unwrap());
            }
        }
        for pair in nodes.windows(2) {
            g.add_segment(SegmentDef::new(pair[0], pair[1], 20e-6, 10e-6, COPPER))
                .unwrap();
        }
        let ports = vec![Port::new(nodes[0], *nodes.last().unwrap())];
        let system = MeshSystem::assemble(&g, &ports, &Discretization::uniform(3, 2)).unwrap();
        let segments = g.segment_count();
        (system, segments)
    }

    fn relative(a: &DMatrix<Complex<f64>>, b: &DMatrix<Complex<f64>>) -> f64 {
        (a - b).norm() / b.norm()
    }

    #[test]
    fn connected_components_follow_nonzero_coupling() {
        let dense = DMatrix::from_element(4, 4, 1.0);
        let zero = DMatrix::zeros(4, 4);
        assert_eq!(connected_components(&dense, &zero), vec![vec![0, 1, 2, 3]]);
        assert_eq!(
            connected_components(&zero, &zero),
            vec![vec![0], vec![1], vec![2], vec![3]]
        );
        // Block diagonal 2 + 2, stated out of order: groups by first index.
        let mut m = DMatrix::zeros(4, 4);
        for (i, j) in [(0, 1), (1, 0), (2, 3), (3, 2)] {
            m[(i, j)] = 1.0;
        }
        assert_eq!(
            connected_components(&m, &zero),
            vec![vec![0, 1], vec![2, 3]]
        );
        // A single nonzero entry in either matrix joins the groups: 2 joins
        // 0 through the inductance only.
        let mut l = DMatrix::zeros(4, 4);
        l[(2, 0)] = 1e-30;
        l[(0, 2)] = 1e-30;
        assert_eq!(connected_components(&m, &l), vec![vec![0, 1, 2, 3]]);
        assert!(connected_components(&DMatrix::zeros(0, 0), &DMatrix::zeros(0, 0)).is_empty());
    }

    /// The blockwise direct path against the monolithic LU of the whole
    /// internal system, and the blockwise modal reduction against a monolithic
    /// reduction of the same system: the same answers to rounding.
    #[test]
    fn blocks_match_the_monolithic_solves() {
        let (system, segments) = manhattan(6);
        let m = system.counts().internal_meshes;
        assert_eq!(m, segments * 5);
        assert_eq!(system.internal_loop_components(), 2);
        let blockwise = system.reduce().expect("reduces");
        let monolithic = reduce_block(
            system.r_ee.clone(),
            &system.l_ee,
            &system.r_ep,
            &system.l_ep,
            true,
        )
        .expect("reduces in one piece");
        for frequency in [1e-3, 1e6, 1e9, 1e12] {
            let omega = TAU * frequency;
            let reference = schur_complement(
                complex_impedance(&system.r_ee, &system.l_ee, omega),
                &complex_impedance(&system.r_ep, &system.l_ep, omega),
                complex_impedance(&system.r_pp, &system.l_pp, omega),
            )
            .unwrap();
            let direct = system.impedance(frequency).unwrap();
            let error = relative(&direct, &reference);
            println!("direct blockwise vs monolithic at {frequency:e} Hz: {error:e}");
            assert!(error <= 1e-13, "{error:e}");

            let mut one_piece = complex_impedance(&system.r_pp, &system.l_pp, omega);
            monolithic.subtract_schur_complement(omega, &mut one_piece);
            let modal = blockwise.impedance(frequency).unwrap();
            let error = relative(&modal, &one_piece);
            println!("modal blockwise vs monolithic at {frequency:e} Hz: {error:e}");
            assert!(error <= 1e-13, "{error:e}");
            assert!(relative(&modal, &direct) <= 1e-13);

            // And the internal loop currents, blockwise against one piece.
            let x = [Complex::new(0.5, -0.25)];
            let internal_blockwise = system.modal_internal(&blockwise.blocks, omega, &x).unwrap();
            let mut out = vec![Complex::ZERO; m];
            assert!(monolithic.solve_modal(omega, &x, &mut out));
            let one_piece = DMatrix::from_column_slice(m, 1, &out);
            assert!(relative(&internal_blockwise, &one_piece) <= 1e-13);
        }
        // At DC both are the real solve.
        let dc = system.impedance(0.0).unwrap();
        let reference = schur_complement(system.r_ee.clone(), &system.r_ep, system.r_pp.clone())
            .unwrap()
            .map(|re| Complex::new(re, 0.0));
        assert!(relative(&dc, &reference) <= 1e-13);
        assert_eq!(blockwise.impedance(0.0).unwrap(), dc);
    }

    #[test]
    fn current_sweep_validates_before_preparing_and_times_the_attempt() {
        let (system, _) = manhattan(6);
        let mut frequencies = vec![1e6; MODAL_CROSSOVER_FREQUENCIES];
        frequencies.push(f64::NAN);
        assert!(matches!(
            system.sweep_preparing(&frequencies, || panic!("prepared an invalid sweep")),
            Err(SolveError::InvalidFrequency {
                index: MODAL_CROSSOVER_FREQUENCIES,
                ..
            })
        ));
        frequencies.pop();
        let mut elapsed = None;
        let (result, reduction) = system
            .sweep_preparing(&frequencies, || {
                let start = Instant::now();
                let reduction = system.reduce();
                elapsed = Some(start.elapsed().as_secs_f64());
                reduction
            })
            .unwrap();
        assert!(reduction.is_some());
        let timing = result.provenance.timing.unwrap();
        assert!(timing.solve_s >= elapsed.unwrap());
        assert_eq!(timing.total_s, timing.assembly_s + timing.solve_s);
    }

    /// A rejected reduction — here a resistance block made indefinite — sends
    /// the automatic sweep back to the direct path, result unchanged.
    #[test]
    fn a_rejected_reduction_falls_back_to_the_direct_sweep() {
        let (mut system, _) = manhattan(6);
        system.r_ee[(0, 0)] = -system.r_ee[(0, 0)].abs();
        assert!(system.reduce().is_none());
        let frequencies = vec![1e9; MODAL_CROSSOVER_FREQUENCIES];
        assert!(system.reduce_for(&frequencies).is_none());
        let (result, handle) = system.sweep_for_currents(&frequencies).unwrap();
        assert!(handle.is_none());
        let automatic = system.sweep(&frequencies).unwrap().without_timing();
        assert_eq!(result.without_timing(), automatic);
        assert_eq!(
            automatic,
            system.sweep_direct(&frequencies).unwrap().without_timing()
        );
        for (z, &f) in automatic.impedance_ohm.iter().zip(&frequencies) {
            assert_eq!(z, &system.impedance(f).unwrap());
        }
    }
}
