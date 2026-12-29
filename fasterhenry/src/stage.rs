//! Stage hooks for the solve profile (issue #527).
//!
//! The matrix-free path wraps each of its stages in [`timed`] and labels the
//! products by [`Phase`] with [`in_phase`]. Outside this crate's own unit
//! tests both are `#[inline(always)]` pass-throughs that call the closure and
//! nothing else, so a normal build reads no clock. Under `cfg(test)` they
//! record into the recorder of the current thread, if one is installed; only
//! the threads of the profiler's own rayon pool have one (see `stage/profile.rs`).
//!
//! Only leaf work is wrapped: no [`timed`] region contains another.

/// What a timed region does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stage {
    /// Discretization, loop basis and branch resistances.
    Geometry,
    /// Near-pair search.
    NearPairs,
    /// Projection of the filaments onto the grid.
    Projection,
    /// Exact near-field entries minus their grid part.
    Precorrection,
    /// The projection and spreading tables.
    Tables,
    /// Transform of the grid kernel.
    KernelTransform,
    /// The Jacobi preconditioner's loop diagonals.
    Diagonals,
    /// The near-field sparse product of one real operator product.
    NearProduct,
    /// The near-field sparse product of one paired (complex) operator
    /// product: the same row of the profile, counted as two real products.
    NearProductPair,
    /// Spreading filament currents onto the grid.
    Spread,
    /// The FFT convolution.
    Convolve,
    /// Interpolating grid potentials back to the filaments.
    Interpolate,
    /// The loop-basis scatter and gather around the operator.
    LoopBasis,
    /// Applying the Jacobi preconditioner.
    Precondition,
    /// GMRES's own vector work.
    VectorWork,
}

/// Which part of the run a region belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(not(test), allow(dead_code))] // `Setup` is only the recorder's default.
pub(crate) enum Phase {
    /// Assembly, including the port columns' operator products.
    Setup,
    /// GMRES's initial and per-cycle true-residual products.
    Residual,
    /// The Arnoldi iterations and the rest of the GMRES solve.
    Iteration,
}

/// Runs `f`, a region of `stage`.
#[cfg(not(test))]
#[inline(always)]
pub(crate) fn timed<T>(_stage: Stage, f: impl FnOnce() -> T) -> T {
    f()
}

/// Runs `f` with its regions belonging to `phase`.
#[cfg(not(test))]
#[inline(always)]
pub(crate) fn in_phase<T>(_phase: Phase, f: impl FnOnce() -> T) -> T {
    f()
}

#[cfg(test)]
pub(crate) use profile::{in_phase, record_gmres_iterations, timed};

#[cfg(test)]
mod profile;
