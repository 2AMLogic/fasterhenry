//! Matrix-free partial-inductance products by the precorrected FFT (pFFT)
//! method.
//!
//! [`PfftOperator`] evaluates `y = L·x` for the partial-inductance matrix
//! `L` of a set of filaments — the matrix
//! [`partial_inductance_matrix`](crate::partial_inductance_matrix) builds
//! densely — in memory and time that grow as `O(n)` plus an
//! `O(G log G)` FFT over a grid of `G ∝ n` points, instead of `O(n²)`.
//! The method is the precorrected FFT of Phillips & White (*IEEE T-CAD* 16,
//! 1997), which accelerates the same `1/r` kernel that the multipole method
//! of Kamon, Tsuk & White (*IEEE T-MTT* 42, 1994) does; this is a clean-room
//! implementation from those papers.
//!
//! # The four pieces
//!
//! The partial inductance of two filaments is
//! `Lᵢⱼ = μ0/(4π) · (l̂ᵢ·l̂ⱼ) · (1/AᵢAⱼ) ∫_{Vᵢ}∫_{Vⱼ} dV dV'/|r − r'|`, so
//! `y = L·x` splits into three scalar potential problems, one per Cartesian
//! component `c` of the current direction:
//!
//! 1. **Grid.** A uniform grid of spacing `h` covers the filaments'
//!    bounding box (see [`GridSpacing`]).
//! 2. **Projection.** Each filament's uniform current density is replaced
//!    by weights `Wᵢ_g` on nearby grid points: a Gauss–Legendre rule over
//!    the filament's volume, each node interpolated onto its
//!    `(order + 1)³` Lagrange stencil (see
//!    [`PfftParams::interpolation_order`]). The grid sources are
//!    `q_c(g) = Σᵢ Wᵢ_g l̂ᵢ_c xᵢ`.
//! 3. **Far field.** The grid potentials `φ_c = K ⊛ q_c`, with
//!    `K(g − h) = 1/|r_g − r_h|`, are an aperiodic convolution done by
//!    zero-padded 3-D FFT (two real components per complex transform), and
//!    are interpolated back: `yᵢ ≈ μ0/(4π) Σ_c l̂ᵢ_c Σ_g Wᵢ_g φ_c(g)`.
//! 4. **Near-field precorrection.** For filament pairs closer than the
//!    near-field radius (see [`PfftParams::near_field_radius`]) the grid
//!    value is wrong — the interpolation cannot resolve `1/r` at short
//!    range. Their grid contribution is computed exactly as the FFT would
//!    and subtracted, and the exact partial inductance from
//!    [`mutual_inductance`](crate::mutual_inductance) is added instead, as
//!    one sparse matrix of corrections.
//!
//! Near pairs, including every self term, are therefore exactly as accurate
//! as the dense matrix; only well-separated pairs are approximated, with an
//! error that falls off as `(h/d)^(order+1)` with their separation `d`.
//!
//! # Accuracy and cost
//!
//! The three parameters of [`PfftParams`] trade accuracy against cost:
//!
//! | Parameter | Larger value | Accuracy | Cost |
//! |-----------|--------------|----------|------|
//! | [`interpolation_order`](PfftParams::interpolation_order) `p` | wider stencils | far-field error falls as `(h/d)^(p+1)` | projection weights and set-up grow as `(p+1)³`; the near-field radius must be at least the stencil width `p + 1` |
//! | [`near_field_radius`](PfftParams::near_field_radius) `k` (in cells) | more exact pairs | the nearest approximated pair is `k·h` away, so the error falls as `k^−(p+1)` | near pairs grow as `k³`, each costing one exact kernel evaluation at set-up and one multiply-add per product |
//! | grid density ([`GridSpacing`]) | smaller `h` | none at fixed `k`: accuracy depends on `h/d`, and `k` is in units of `h` | fewer near pairs and a cheaper set-up, a larger FFT per product |
//!
//! Measured on 1 000 random filaments (`parameter_study` in
//! `fasterhenry/tests/pfft.rs`), the norm-wise relative error of `L·x`
//! against the dense product is essentially independent of the grid
//! density and falls with `k` and `p`:
//!
//! | `k` \ `p` | 2 | 3 | 4 | 5 |
//! |-----------|------|------|------|------|
//! | 4 | 2e-4 | 1e-4 | – | – |
//! | 6 | 7e-5 | 3e-5 | 4e-6 | 1.4e-6 |
//! | 8 | 3e-5 | 1e-5 | 1e-6 | 2.5e-7 |
//!
//! The [`Default`] (`p = 5`, `k = 8`, 8 grid cells per filament) is the
//! cheapest setting in that table that meets the `1e-6` accuracy target
//! with a margin; the crate's tests check `1e-6` on random sets, the spiral
//! and coupled-structure fixtures, and flat and line-like geometries. For a
//! preconditioner or a first iterate, `p = 3`, `k = 6` is about three times
//! cheaper to set up at `3e-5`.
//!
//! # Complex products and reuse
//!
//! `L` is real, so `L·(a + i·b) = L·a + i·L·b`, and the real kernel spectrum
//! lets the two grid sources of a component share one complex convolution.
//! [`apply_complex_with`](PfftOperator::apply_complex_with) therefore does
//! one convolution per active component (1, 2 or 3), where two
//! [`apply`](PfftOperator::apply) calls do 2, 2 or 4, and walks the near
//! field and the projection tables once for both parts. It keeps its grid and
//! FFT buffers in a caller-owned [`PfftWorkspace`], so a repeated product
//! allocates only its result (and what rayon and the OS do internally).
//! [`workspace_bytes`](PfftOperator::workspace_bytes) sizes a fresh paired
//! product's buffers on the current pool. These are one complex grid per
//! active component, the `N₀` planes in grid order, the padded grid as
//! columns, and scratch for the parallel 1-D FFTs.
//! The plane transposes reuse column storage.
//! Nothing is retained in the operator; [`apply`](PfftOperator::apply) uses a
//! temporary workspace and frees it on return.
//!
//! Memory and each [`apply`](PfftOperator::apply) grow linearly with the
//! number of filaments at a fixed filament density: the projection and the
//! near field hold a bounded number of entries per filament, and the grid
//! has a fixed number of cells per filament. One caveat: the projection of
//! a filament is proportional to its length in grid cells, so a set with a
//! few filaments far longer than the rest drives the automatic grid spacing
//! down and the projection up; such filaments are best cut into shorter
//! pieces first.
//!
//! # Set-up cost
//!
//! [`new`](PfftOperator::new) is `O(n)` (issue #42), but its constant is
//! high next to one [`apply`](PfftOperator::apply) -- at 10 000 filaments
//! and the default parameters, set-up (about 20 s on a Linux CI-class host,
//! `RAYON_NUM_THREADS=4`) costs about as much as 300 products (each about
//! 65 ms; `cargo bench -p fasterhenry --bench pfft`). A phase-by-phase
//! profile at that size
//! (`cargo test --release -p fasterhenry --lib pfft::near::profile --
//! --ignored --nocapture`, issue #51) attributes it as:
//!
//! | Phase | Share of set-up |
//! |-------|-----------------|
//! | Projection (`grid::project_all`) | ~10% |
//! | Near-pair search (`near::near_pairs`) | ~5% |
//! | Precorrection: grid precorrection (`near::grid_interactions`) | ~75% |
//! | Precorrection: exact kernel (`inductance::evaluate`) | ~10% |
//! | FFT planning (`Convolver::new`) | <1% |
//!
//! Grid precorrection -- the local box potential summed per near pair to
//! subtract the grid's (wrong, at that range) approximation -- dominates,
//! by roughly 7-8× over the exact kernel evaluation it is paired with; the
//! #50 review's guess that the two split the cost evenly does not hold at
//! these parameters. `near::grid_interactions` already picks the cheaper of
//! two evaluations per row (a direct double sum, or a local dense
//! accumulation over the box spanned by a filament's near partners) and the
//! accumulation itself is a SIMD multiply-add (`near::axpy`, four lanes),
//! which is about 10-15% cheaper in aggregate set-up time than the
//! equivalent scalar loop -- measured with `cargo bench -p fasterhenry
//! --bench pfft -- --quick pfft_setup/10000` on the same host, both before
//! and after, since the effect is within run-to-run noise on a single
//! sample and needs the comparison.
//!
//! Two larger levers were considered and set aside for now, not because
//! they are wrong but because neither clearly pays off at the sizes and
//! parameters this crate ships by default:
//!
//! - **A small FFT for the local box potential**, in place of the direct
//!   accumulation. At the default `k = 8`, `p = 5`, a row's box is only
//!   about 20-25 cells per axis; an aperiodic (non-wrapping) FFT convolution
//!   needs the box roughly doubled per axis to pad against wraparound, so
//!   the padded volume is about 8× the box itself. At that scale the FFT's
//!   `O(N log N)` no longer clearly beats the current `O(source × box)`
//!   direct sum -- the two were within a small constant factor of each
//!   other by estimate. It would pay off at a much larger near-field
//!   radius or interpolation order than the defaults use.
//! - **Reusing precorrection entries across translated identical filament
//!   pairs.** `fasterhenry/benches/pfft.rs`'s filament clouds (and the
//!   crate's other accuracy fixtures) have continuously-varying lengths and
//!   cross-sections by construction, so no pair repeats exactly and a cache
//!   keyed on canonical pair geometry would never hit on them. It would
//!   help a literal regular mesh (e.g. a uniformly discretized ground
//!   plane) but that is not what the shipped benchmark measures, and adding
//!   a geometry-canonicalization cache is a real correctness surface
//!   (floating-point key stability) for an unverified win; left for a
//!   follow-up if a real workload shows the repetition.
//!
//! Given set-up is already `O(n)`, and [`PfftParams`] exposes the exact
//! knobs (grid density, `near_field_radius`, `interpolation_order`) that
//! trade set-up cost against accuracy directly (see the table above), the
//! existing cost is considered acceptable for #43 (GMRES needs one set-up
//! per solve, amortized over many products) and for the dense-vs-iterative
//! threshold of #44.
//!
//! # Scope
//!
//! This is the operator alone. [`IterativeSystem`](crate::IterativeSystem)
//! solves for the port impedance with GMRES on top of it; the default
//! [`MeshSystem`](crate::MeshSystem) still assembles `L` densely.

mod fft;
mod grid;
mod near;
mod tables;

use std::iter::Sum;
use std::ops::{AddAssign, Mul};

use nalgebra::Vector3;
use num_complex::Complex64;
use rayon::prelude::*;
use thiserror::Error;

use crate::filament::Filament;
use crate::inductance::{KernelError, MU0_OVER_4PI};
use crate::stage::{timed, Stage};
use fft::Convolver;
use grid::Grid;
use near::NearField;

/// Largest padded FFT grid the operator will allocate, in points (each a
/// 16-byte complex number, several buffers of which exist at once).
pub const MAX_FFT_POINTS: usize = 1 << 26;

/// Filaments per parallel task in the per-filament passes of
/// [`PfftOperator::apply`].
const MIN_ROWS_PER_TASK: usize = 64;

/// How the grid spacing `h` is chosen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GridSpacing {
    /// `h` such that the filaments' bounding box holds about
    /// `cells_per_filament · n` grid cells (axes thinner than `h` count as
    /// one cell). The near-field radius being fixed in cells, this keeps the
    /// number of near pairs per filament roughly constant as `n` grows,
    /// which is what makes the operator scale as `O(n)`. Larger values mean
    /// a finer grid: fewer near pairs, a larger FFT.
    Auto {
        /// Target grid cells per filament.
        cells_per_filament: f64,
    },
    /// A fixed spacing, in metres.
    Fixed(f64),
}

/// The accuracy-versus-cost parameters of a [`PfftOperator`]. See the
/// [module documentation](self) for the trade-off.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PfftParams {
    /// Grid spacing. Default: [`GridSpacing::Auto`] with
    /// [`DEFAULT_CELLS_PER_FILAMENT`].
    pub grid_spacing: GridSpacing,
    /// Radius, in grid spacings, below which a pair of filaments is
    /// evaluated exactly: pairs whose volumes are closer than
    /// `near_field_radius · h` are precorrected. It must be at least
    /// `interpolation_order + 1`, the width of a stencil, for the far field
    /// to converge at all. Default: [`DEFAULT_NEAR_FIELD_RADIUS`].
    pub near_field_radius: f64,
    /// Degree `p` of the Lagrange interpolation onto the grid, `p + 1`
    /// points per axis (`1` is trilinear). Far-field error falls as
    /// `(h/d)^(p+1)`. Default: [`DEFAULT_INTERPOLATION_ORDER`].
    pub interpolation_order: usize,
}

/// Default `cells_per_filament` of [`GridSpacing::Auto`]. Accuracy hardly
/// depends on it (see the [module documentation](self)); 8 balances the
/// set-up cost of the near field against the size of the FFT.
pub const DEFAULT_CELLS_PER_FILAMENT: f64 = 8.0;
/// Default [`PfftParams::near_field_radius`], in grid spacings.
pub const DEFAULT_NEAR_FIELD_RADIUS: f64 = 8.0;
/// Default [`PfftParams::interpolation_order`]: quintic, 216-point stencils.
pub const DEFAULT_INTERPOLATION_ORDER: usize = 5;

impl Default for PfftParams {
    /// About `2.5e-7` relative error in `L·x` on random filament sets; see
    /// the [module documentation](self).
    fn default() -> Self {
        Self {
            grid_spacing: GridSpacing::Auto {
                cells_per_filament: DEFAULT_CELLS_PER_FILAMENT,
            },
            near_field_radius: DEFAULT_NEAR_FIELD_RADIUS,
            interpolation_order: DEFAULT_INTERPOLATION_ORDER,
        }
    }
}

/// Why a [`PfftOperator`] could not be built.
#[derive(Clone, Debug, PartialEq, Error)]
#[non_exhaustive]
pub enum PfftError {
    /// A near-field pair's exact partial inductance could not be computed.
    #[error(transparent)]
    Kernel(#[from] KernelError),
    /// A parameter is out of range.
    #[error("invalid pFFT parameter: {0}")]
    InvalidParameter(&'static str),
    /// The grid would exceed [`MAX_FFT_POINTS`]; use a coarser spacing.
    #[error("pFFT grid of {points} padded points exceeds the limit of {limit}")]
    GridTooLarge {
        /// Padded FFT grid points the parameters asked for.
        points: usize,
        /// [`MAX_FFT_POINTS`].
        limit: usize,
    },
}

/// Sizes of a [`PfftOperator`], for diagnostics and scaling measurements.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PfftStats {
    /// Number of filaments.
    pub filaments: usize,
    /// Grid spacing `h`, in metres.
    pub grid_spacing: f64,
    /// Grid points along each axis.
    pub grid_dims: [usize; 3],
    /// Zero-padded FFT grid points along each axis.
    pub fft_dims: [usize; 3],
    /// Stored projection weights, over all filaments.
    pub projection_entries: usize,
    /// Stored near-field corrections (both triangles, self terms once).
    pub near_entries: usize,
    /// Approximate heap memory held by the operator, in bytes.
    pub memory_bytes: usize,
}

/// The reusable grid and FFT buffers of repeated operator products; see
/// [`PfftOperator::apply_complex_with`].
///
/// The first nonempty product sizes the buffers. Each retains its largest
/// capacity across calls, including calls with smaller or empty operators
/// or different Rayon pools. Dropping the workspace releases the buffers.
/// Each concurrent product borrows its own workspace exclusively.
#[derive(Debug, Default)]
pub struct PfftWorkspace {
    fft: fft::Workspace,
    /// One grid per pass. Its sources are replaced by their potentials.
    potentials: Vec<Complex64>,
}

/// A matrix-free partial-inductance operator: [`apply`](Self::apply)
/// computes `L·x` without forming `L`. See the [module documentation](self).
///
/// # Example
///
/// ```
/// use fasterhenry::pfft::{PfftOperator, PfftParams};
/// use fasterhenry::{discretize, partial_inductance_matrix, Node, Segment};
///
/// let trace = Segment::new(
///     Node::new(0.0, 0.0, 0.0),
///     Node::new(1e-3, 0.0, 0.0),
///     20e-6,
///     10e-6,
///     5.8e7,
/// );
/// let filaments = discretize(&trace, 4, 2)?;
/// let op = PfftOperator::new(&filaments, &PfftParams::default())?;
/// let x = vec![1.0; filaments.len()];
/// let y = op.apply(&x);
/// let dense = partial_inductance_matrix(&filaments)? * nalgebra::DVector::from_vec(x);
/// for (a, b) in y.iter().zip(dense.iter()) {
///     assert!((a - b).abs() <= 1e-9 * b.abs());
/// }
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Debug)]
pub struct PfftOperator {
    n: usize,
    grid: Option<Grid>,
    directions: Vec<[f64; 3]>,
    /// Projection weights, per filament (CSR).
    projection_offsets: Vec<usize>,
    projection_index: Vec<u32>,
    projection_weight: Vec<f64>,
    /// The same weights per grid point (the transpose, CSR), for a
    /// race-free parallel scatter.
    spread_offsets: Vec<usize>,
    spread_filament: Vec<u32>,
    spread_weight: Vec<f64>,
    /// Cartesian components carried by some filament's direction.
    components: Vec<usize>,
    near: NearField,
    convolver: Option<Convolver>,
}

impl PfftOperator {
    /// Builds the operator for `filaments`.
    ///
    /// Set-up evaluates the exact partial inductance of every near-field
    /// pair (in parallel), so it costs about as much as that many entries of
    /// the dense matrix; each [`apply`](Self::apply) afterwards is cheap.
    ///
    /// # Errors
    ///
    /// [`PfftError::InvalidParameter`] for a non-positive or non-finite
    /// spacing, a zero interpolation order, or a near-field radius smaller
    /// than the stencil; [`PfftError::GridTooLarge`] if the grid would exceed
    /// [`MAX_FFT_POINTS`]; [`PfftError::Kernel`] as for
    /// [`partial_inductance_matrix`](crate::partial_inductance_matrix).
    pub fn new(filaments: &[Filament], params: &PfftParams) -> Result<Self, PfftError> {
        let order = params.interpolation_order;
        if order == 0 {
            return Err(PfftError::InvalidParameter(
                "interpolation_order must be at least 1",
            ));
        }
        // Written so that NaN fails: it is neither finite nor comparable.
        let radius_ok =
            params.near_field_radius.is_finite() && params.near_field_radius >= (order + 1) as f64;
        if !radius_ok {
            return Err(PfftError::InvalidParameter(
                "near_field_radius must be finite and at least interpolation_order + 1",
            ));
        }
        match params.grid_spacing {
            GridSpacing::Auto { cells_per_filament }
                if !(cells_per_filament > 0.0 && cells_per_filament.is_finite()) =>
            {
                return Err(PfftError::InvalidParameter(
                    "cells_per_filament must be positive and finite",
                ));
            }
            GridSpacing::Fixed(h) if !(h > 0.0 && h.is_finite()) => {
                return Err(PfftError::InvalidParameter(
                    "grid spacing must be positive and finite",
                ));
            }
            _ => {}
        }
        let n = filaments.len();
        if n == 0 {
            return Ok(Self::empty());
        }

        let (lo, hi) = bounding_box(filaments);
        let spacing = match params.grid_spacing {
            GridSpacing::Fixed(h) => h,
            GridSpacing::Auto { cells_per_filament } => {
                auto_spacing(hi - lo, cells_per_filament * n as f64)
            }
        };
        let grid = Grid::new(lo, hi, spacing, order + 1);
        let padded: usize = grid.dims.iter().map(|&d| fft::padded_size(d)).product();
        if padded > MAX_FFT_POINTS || grid.len() > u32::MAX as usize {
            return Err(PfftError::GridTooLarge {
                points: padded,
                limit: MAX_FFT_POINTS,
            });
        }
        let radius = params.near_field_radius * spacing;

        let projections = timed(Stage::Projection, || {
            grid::project_all(&grid, filaments, radius)
        });
        let pairs = timed(Stage::NearPairs, || near::near_pairs(filaments, radius));
        let near = timed(Stage::Precorrection, || {
            near::precorrect(filaments, grid.spacing, &projections, &pairs)
        })?;

        let (projection, spread) = timed(Stage::Tables, || {
            let projection = tables::by_filament(&grid, projections);
            let spread = tables::by_point(&projection, grid.len());
            (projection, spread)
        });

        let directions: Vec<[f64; 3]> = filaments
            .iter()
            .map(|f| {
                let d = f.direction();
                [d.x, d.y, d.z]
            })
            .collect();
        let components = (0..3)
            .filter(|&c| directions.iter().any(|d| d[c] != 0.0))
            .collect();
        let h = grid.spacing;
        let convolver = timed(Stage::KernelTransform, || {
            Convolver::new(grid.dims, |d| near::grid_kernel(d, h))
        });

        Ok(Self {
            n,
            grid: Some(grid),
            directions,
            projection_offsets: projection.offsets,
            projection_index: projection.columns,
            projection_weight: projection.weights,
            spread_offsets: spread.offsets,
            spread_filament: spread.columns,
            spread_weight: spread.weights,
            components,
            near,
            convolver: Some(convolver),
        })
    }

    fn empty() -> Self {
        Self {
            n: 0,
            grid: None,
            directions: Vec::new(),
            projection_offsets: vec![0],
            projection_index: Vec::new(),
            projection_weight: Vec::new(),
            spread_offsets: vec![0],
            spread_filament: Vec::new(),
            spread_weight: Vec::new(),
            components: Vec::new(),
            near: NearField {
                offsets: vec![0],
                ..NearField::default()
            },
            convolver: None,
        }
    }

    /// Number of filaments, the dimension of `L`.
    pub fn len(&self) -> usize {
        self.n
    }

    /// Whether the operator acts on no filaments at all.
    pub fn is_empty(&self) -> bool {
        self.n == 0
    }

    /// `y = L·x`, in henries times the units of `x`.
    ///
    /// # Panics
    ///
    /// If `x.len()` differs from [`len`](Self::len).
    pub fn apply(&self, x: &[f64]) -> Vec<f64> {
        self.assert_dimension(x.len());
        let mut y = timed(Stage::NearProduct, || self.near_field(x));
        // The components are convolved two at a time, as the real and
        // imaginary channels of one pass.
        self.add_far_field(
            &mut PfftWorkspace::default(),
            &mut y,
            self.components.len().div_ceil(2),
            |pass, i, w| {
                let channel = |lane: usize| {
                    self.components
                        .get(2 * pass + lane)
                        .map_or(0.0, |&c| w * self.directions[i][c] * x[i])
                };
                Complex64::new(channel(0), channel(1))
            },
            |pass, i, sum, far| {
                *far += self.directions[i][self.components[2 * pass]] * sum.re;
                if let Some(&c) = self.components.get(2 * pass + 1) {
                    *far += self.directions[i][c] * sum.im;
                }
            },
        );
        y
    }

    /// `y = L·x` for complex `x`, reusing the buffers of `workspace`.
    ///
    /// Equal to [`apply`](Self::apply) of the real and imaginary parts to
    /// within rounding (not bit for bit), with about half the work: one
    /// convolution per active direction component. See the
    /// [module documentation](self#complex-products-and-reuse).
    ///
    /// # Panics
    ///
    /// If `x.len()` differs from [`len`](Self::len).
    pub fn apply_complex_with(
        &self,
        workspace: &mut PfftWorkspace,
        x: &[Complex64],
    ) -> Vec<Complex64> {
        self.assert_dimension(x.len());
        let mut y = timed(Stage::NearProductPair, || self.near_field(x));
        self.add_far_field(
            workspace,
            &mut y,
            self.components.len(),
            |pass, i, w| {
                let d = self.directions[i][self.components[pass]];
                Complex64::new(w * d * x[i].re, w * d * x[i].im)
            },
            |pass, i, sum, far| *far += sum * self.directions[i][self.components[pass]],
        );
        y
    }

    fn assert_dimension(&self, len: usize) {
        assert_eq!(
            len, self.n,
            "pFFT operator of dimension {} applied to a vector of length {len}",
            self.n,
        );
    }

    /// Adds the grid part of a product to `y`, in `passes` convolutions of
    /// two real channels each. `charge(pass, i, w)` is what filament `i`
    /// deposits on a grid point it has weight `w` on; `collect(pass, i, φ,
    /// far)` adds the potential `φ` interpolated at filament `i` to its
    /// far-field sum.
    fn add_far_field<T>(
        &self,
        workspace: &mut PfftWorkspace,
        y: &mut [T],
        passes: usize,
        charge: impl Fn(usize, usize, f64) -> Complex64 + Sync,
        collect: impl Fn(usize, usize, Complex64, &mut T) + Sync,
    ) where
        T: Copy + Default + Send + AddAssign + Mul<f64, Output = T>,
    {
        let (Some(grid), Some(convolver)) = (&self.grid, &self.convolver) else {
            return;
        };
        let points = grid.len();
        let PfftWorkspace { fft, potentials } = workspace;
        fft::resize(potentials, passes * points);
        for (pass, potential) in potentials.chunks_mut(points).enumerate() {
            timed(Stage::Spread, || {
                self.spread(potential, |i, w| charge(pass, i, w));
            });
            timed(Stage::Convolve, || {
                convolver.convolve_complex(fft, potential);
            });
        }
        timed(Stage::Interpolate, || {
            y.par_iter_mut()
                .enumerate()
                .with_min_len(MIN_ROWS_PER_TASK)
                .for_each(|(i, yi)| {
                    let range = self.projection_offsets[i]..self.projection_offsets[i + 1];
                    let mut far = T::default();
                    for (pass, phi) in potentials.chunks(points).enumerate() {
                        let mut sum = Complex64::default();
                        for (&g, &w) in self.projection_index[range.clone()]
                            .iter()
                            .zip(&self.projection_weight[range.clone()])
                        {
                            sum += w * phi[g as usize];
                        }
                        collect(pass, i, sum, &mut far);
                    }
                    *yi += far * MU0_OVER_4PI;
                });
        });
    }

    /// `q(g) = Σᵢ charge(i, Wᵢ_g)` over the filaments with weight on `g`.
    fn spread(&self, q: &mut [Complex64], charge: impl Fn(usize, f64) -> Complex64 + Sync) {
        q.par_iter_mut()
            .enumerate()
            .with_min_len(16 * MIN_ROWS_PER_TASK)
            .for_each(|(g, value)| {
                let range = self.spread_offsets[g]..self.spread_offsets[g + 1];
                *value = self.spread_filament[range.clone()]
                    .iter()
                    .zip(&self.spread_weight[range])
                    .map(|(&i, &w)| charge(i as usize, w))
                    .sum();
            });
    }

    /// The precorrection product `C·x`.
    fn near_field<T>(&self, x: &[T]) -> Vec<T>
    where
        T: Copy + Send + Sync + Sum + Mul<f64, Output = T>,
    {
        let near = &self.near;
        (0..self.n)
            .into_par_iter()
            .with_min_len(MIN_ROWS_PER_TASK)
            .map(|i| {
                let range = near.offsets[i]..near.offsets[i + 1];
                near.columns[range.clone()]
                    .iter()
                    .zip(&near.values[range])
                    .map(|(&j, &c)| x[j as usize] * c)
                    .sum()
            })
            .collect()
    }

    /// Bytes of numerical buffers a fresh [`PfftWorkspace`] needs for
    /// [`apply_complex_with`](Self::apply_complex_with) on the current Rayon
    /// pool. This excludes the returned vector and allocation bookkeeping.
    /// A reused workspace can retain larger buffers from earlier calls until
    /// it is dropped, even when this operator is empty and reports zero.
    pub fn workspace_bytes(&self) -> usize {
        let (Some(grid), Some(convolver)) = (&self.grid, &self.convolver) else {
            return 0;
        };
        self.components.len() * grid.len() * std::mem::size_of::<Complex64>()
            + convolver.workspace_bytes()
    }

    /// Sizes of the operator.
    pub fn stats(&self) -> PfftStats {
        let (grid_spacing, grid_dims, grid_points) = self
            .grid
            .as_ref()
            .map_or((0.0, [0; 3], 0), |g| (g.spacing, g.dims, g.len()));
        let (fft_dims, fft_points) = self
            .convolver
            .as_ref()
            .map_or(([0; 3], 0), |c| (c.padded_dims(), c.padded_len()));
        let projection_entries = self.projection_index.len();
        let near_entries = self.near.columns.len();
        let usize_bytes = std::mem::size_of::<usize>();
        let memory_bytes = projection_entries * 2 * (4 + 8)
            + (self.n + 1 + grid_points + 1) * usize_bytes
            + near_entries * (4 + 8)
            + (self.n + 1) * usize_bytes
            + self.n * 3 * 8
            + fft_points * 8;
        PfftStats {
            filaments: self.n,
            grid_spacing,
            grid_dims,
            fft_dims,
            projection_entries,
            near_entries,
            memory_bytes,
        }
    }
}

/// Axis-aligned bounding box of every filament's volume.
fn bounding_box(filaments: &[Filament]) -> (Vector3<f64>, Vector3<f64>) {
    let mut lo = Vector3::repeat(f64::INFINITY);
    let mut hi = Vector3::repeat(f64::NEG_INFINITY);
    for f in filaments {
        let reach = 0.5 * (f.width() * f.width_dir().abs() + f.height() * f.height_dir().abs());
        for end in [f.start(), f.end()] {
            lo = lo.inf(&(end - reach));
            hi = hi.sup(&(end + reach));
        }
    }
    (lo, hi)
}

/// The spacing `h` for which `Π_a max(extent_a / h, 1) = cells`: the box
/// holds about `cells` cells, an axis thinner than `h` counting as one.
fn auto_spacing(extent: Vector3<f64>, cells: f64) -> f64 {
    let largest = extent.max();
    let count = |h: f64| extent.iter().map(|&e| (e / h).max(1.0)).product::<f64>();
    if cells <= 1.0 || largest <= 0.0 {
        return largest.max(f64::MIN_POSITIVE);
    }
    // `count` is continuous and decreasing in h; bisect in log space.
    let (mut small, mut large) = (largest / cells, largest);
    for _ in 0..200 {
        let mid = (small * large).sqrt();
        if count(mid) > cells {
            small = mid;
        } else {
            large = mid;
        }
    }
    large
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::{Node, Segment};

    fn two_pass_spread(op: &PfftOperator) -> (Vec<usize>, Vec<u32>, Vec<f64>) {
        let points = op.grid.as_ref().unwrap().len();
        let mut counts = vec![0usize; points];
        for &g in &op.projection_index {
            counts[g as usize] += 1;
        }
        let mut offsets = Vec::with_capacity(points + 1);
        offsets.push(0);
        for &count in &counts {
            offsets.push(offsets.last().unwrap() + count);
        }
        let mut fill = offsets[..points].to_vec();
        let mut filament = vec![0u32; op.projection_index.len()];
        let mut weight = vec![0.0; op.projection_index.len()];
        for i in 0..op.n {
            for slot in op.projection_offsets[i]..op.projection_offsets[i + 1] {
                let at = &mut fill[op.projection_index[slot] as usize];
                filament[*at] = i as u32;
                weight[*at] = op.projection_weight[slot];
                *at += 1;
            }
        }
        (offsets, filament, weight)
    }

    fn spread_fixture() -> Vec<Filament> {
        let sigma = 5.8e7;
        let trace = Segment::new(
            Node::new(0.0, 0.0, 0.0),
            Node::new(1e-3, 0.0, 0.0),
            20e-6,
            10e-6,
            sigma,
        );
        let post = Segment::new(
            Node::new(0.5e-3, 0.3e-3, 0.0),
            Node::new(0.5e-3, 0.3e-3, 0.4e-3),
            20e-6,
            10e-6,
            sigma,
        );
        let skew = Segment::new(
            Node::new(1.2e-3, 0.1e-3, 0.2e-3),
            Node::new(1.6e-3, 0.5e-3, 0.2e-3),
            20e-6,
            10e-6,
            sigma,
        );
        let mut filaments = Vec::new();
        for (segment, nw, nh) in [(trace, 4, 2), (post, 1, 3), (skew, 3, 1)] {
            filaments.extend(crate::discretize(&segment, nw, nh).unwrap());
        }
        filaments
    }

    #[test]
    fn spread_tables_match_the_two_pass_construction() {
        let filaments = spread_fixture();
        let params = [
            PfftParams::default(),
            PfftParams {
                grid_spacing: GridSpacing::Fixed(50e-6),
                ..PfftParams::default()
            },
            PfftParams {
                interpolation_order: 1,
                ..PfftParams::default()
            },
            PfftParams {
                grid_spacing: GridSpacing::Fixed(50e-6),
                near_field_radius: 4.0,
                interpolation_order: 3,
            },
        ];
        for params in &params {
            let op = PfftOperator::new(&filaments, params).unwrap();
            let (offsets, filament, weight) = two_pass_spread(&op);
            let points = op.grid.as_ref().unwrap().len();
            let empty = offsets.windows(2).filter(|w| w[0] == w[1]).count();
            assert!(empty > 0, "{params:?}: no empty rows");
            assert!(empty < points, "{params:?}: no populated rows");
            assert_eq!(op.spread_offsets, offsets, "{params:?}");
            assert_eq!(op.spread_filament, filament, "{params:?}");
            assert_eq!(
                op.spread_weight
                    .iter()
                    .map(|w| w.to_bits())
                    .collect::<Vec<_>>(),
                weight.iter().map(|w| w.to_bits()).collect::<Vec<_>>(),
                "{params:?}"
            );
        }
    }

    /// Projection and spread tables, each as offsets, columns and weight bits.
    type Tables = [(Vec<usize>, Vec<u32>, Vec<u64>); 2];

    /// Both tables by one serial pass over the filaments.
    fn serial_tables(filaments: &[Filament], params: &PfftParams, grid: &Grid) -> Tables {
        let radius = params.near_field_radius * grid.spacing;
        let mut projection = (vec![0], Vec::new(), Vec::new());
        let mut rows = vec![Vec::new(); grid.len()];
        for (i, p) in grid::project_all(grid, filaments, radius)
            .iter()
            .enumerate()
        {
            for &(point, w) in &p.entries {
                let g = grid.index(point.map(|c| c as usize));
                projection.1.push(g as u32);
                projection.2.push(w.to_bits());
                rows[g].push((i as u32, w.to_bits()));
            }
            projection.0.push(projection.1.len());
        }
        let mut spread = (vec![0], Vec::new(), Vec::new());
        for row in rows {
            for (i, w) in row {
                spread.1.push(i);
                spread.2.push(w);
            }
            spread.0.push(spread.1.len());
        }
        [projection, spread]
    }

    #[test]
    fn tables_match_serial_construction_at_every_pool_size() {
        let bits = |weights: &[f64]| weights.iter().map(|w| w.to_bits()).collect::<Vec<_>>();
        let fixture = spread_fixture();
        // One filament leaves most workers without work in the first table.
        for filaments in [&fixture[..], &fixture[..1]] {
            for params in [
                PfftParams::default(),
                PfftParams {
                    grid_spacing: GridSpacing::Fixed(50e-6),
                    ..PfftParams::default()
                },
                PfftParams {
                    interpolation_order: 1,
                    ..PfftParams::default()
                },
            ] {
                let grid = PfftOperator::new(filaments, &params).unwrap().grid.unwrap();
                let serial = serial_tables(filaments, &params, &grid);
                let rows = || serial[1].0.windows(2).map(|w| w[1] - w[0]);
                assert!(rows().any(|len| len == 0), "no empty rows");
                assert!(
                    filaments.len() == 1 || rows().any(|len| len > 1),
                    "no shared grid points"
                );
                // The last pool has more workers than there are filaments.
                for threads in [1, 2, 3, 4, 8, 61] {
                    let pool = rayon::ThreadPoolBuilder::new()
                        .num_threads(threads)
                        .build()
                        .unwrap();
                    let op = pool.install(|| PfftOperator::new(filaments, &params).unwrap());
                    let tables = [
                        (
                            op.projection_offsets,
                            op.projection_index,
                            bits(&op.projection_weight),
                        ),
                        (
                            op.spread_offsets,
                            op.spread_filament,
                            bits(&op.spread_weight),
                        ),
                    ];
                    assert!(tables == serial, "{threads} threads, {params:?}");
                }
            }
        }
    }

    #[test]
    fn auto_spacing_hits_the_cell_count_for_flat_and_solid_boxes() {
        let cube = auto_spacing(Vector3::new(1.0, 1.0, 1.0), 1000.0);
        assert!((cube - 0.1).abs() < 1e-9);
        // A planar box: the thin axis counts as one cell.
        let plate = auto_spacing(Vector3::new(1.0, 4.0, 1e-6), 400.0);
        assert!((plate - 0.1).abs() < 1e-9);
        // A line: all along the long axis.
        let line = auto_spacing(Vector3::new(2.0, 1e-5, 1e-5), 100.0);
        assert!((line - 0.02).abs() < 1e-9);
        assert_eq!(auto_spacing(Vector3::new(1.0, 0.5, 0.2), 0.5), 1.0);
    }

    /// Filaments along the first `axes` coordinate axes, so exactly that
    /// many direction components are active.
    fn axis_fixture(axes: usize) -> Vec<Filament> {
        let ends = [
            ([0.0, 0.0, 0.0], [1e-3, 0.0, 0.0]),
            ([0.2e-3, 0.1e-3, 0.0], [0.2e-3, 0.9e-3, 0.0]),
            ([0.7e-3, 0.3e-3, 0.0], [0.7e-3, 0.3e-3, 0.4e-3]),
        ];
        let mut filaments = Vec::new();
        for (a, b) in &ends[..axes] {
            let segment = Segment::new(
                Node::new(a[0], a[1], a[2]),
                Node::new(b[0], b[1], b[2]),
                20e-6,
                10e-6,
                5.8e7,
            );
            filaments.extend(crate::discretize(&segment, 4, 3).unwrap());
        }
        filaments
    }

    /// Mixed-sign, unequal real and imaginary sources.
    fn complex_input(n: usize, seed: usize) -> Vec<Complex64> {
        (0..n)
            .map(|i| {
                Complex64::new(
                    ((i * 37 + seed) % 11) as f64 - 5.0,
                    (((i * 13 + seed) % 7) as f64 - 2.5) * 1e-2,
                )
            })
            .collect()
    }

    /// The paired product against two independent real products.
    fn check_pair(op: &PfftOperator, workspace: &mut PfftWorkspace, x: &[Complex64]) {
        let re = op.apply(&x.iter().map(|z| z.re).collect::<Vec<_>>());
        let im = op.apply(&x.iter().map(|z| z.im).collect::<Vec<_>>());
        let y = op.apply_complex_with(workspace, x);
        assert_eq!(y.len(), x.len());
        let norm = |v: &[f64]| v.iter().map(|v| v * v).sum::<f64>().sqrt();
        let difference = |channel: fn(&Complex64) -> f64, want: &[f64]| {
            let d: Vec<f64> = y.iter().zip(want).map(|(y, w)| channel(y) - w).collect();
            norm(&d)
        };
        let combined = norm(&re).hypot(norm(&im));
        if combined == 0.0 {
            assert!(y.iter().all(|y| y.re == 0.0 && y.im == 0.0));
            return;
        }
        for (error, reference) in [
            (difference(|z| z.re, &re), norm(&re)),
            (difference(|z| z.im, &im), norm(&im)),
        ] {
            // A zero channel is measured against the pair.
            let reference = if reference == 0.0 {
                combined
            } else {
                reference
            };
            assert!(error <= 1e-13 * reference, "{error:e} vs {reference:e}");
        }
    }

    #[test]
    fn paired_product_equals_two_real_products() {
        // One workspace across operators of different sizes.
        let mut workspace = PfftWorkspace::default();
        for axes in [3, 1, 2, 3] {
            let op = PfftOperator::new(&axis_fixture(axes), &PfftParams::default()).unwrap();
            assert_eq!(op.components.len(), axes);
            let x = complex_input(op.len(), 0);
            let real_only: Vec<_> = x.iter().map(|z| Complex64::new(z.re, 0.0)).collect();
            let imaginary_only: Vec<_> = x.iter().map(|z| Complex64::new(0.0, z.im)).collect();
            let zero = vec![Complex64::default(); op.len()];
            for x in [&x, &real_only, &zero, &imaginary_only, &x] {
                let before = workspace.fft.passes;
                check_pair(&op, &mut workspace, x);
                // One pass per component, both channels together.
                assert_eq!(workspace.fft.passes - before, axes);
            }
        }
    }

    #[test]
    fn repeated_paired_products_reuse_the_workspace() {
        let op = PfftOperator::new(&axis_fixture(3), &PfftParams::default()).unwrap();
        let mut workspace = PfftWorkspace::default();
        let grid_buffer = |w: &PfftWorkspace| (w.potentials.as_ptr(), w.potentials.capacity());
        op.apply_complex_with(&mut workspace, &complex_input(op.len(), 0));
        let warm = grid_buffer(&workspace);
        let grid_bytes = std::mem::size_of::<Complex64>() * warm.1;
        let convolver = op.convolver.as_ref().unwrap();
        assert_eq!(
            op.workspace_bytes(),
            grid_bytes + convolver.workspace_bytes()
        );
        for seed in 1..4 {
            op.apply_complex_with(&mut workspace, &complex_input(op.len(), seed));
            assert_eq!(grid_buffer(&workspace), warm);
        }
    }

    #[test]
    fn concurrent_products_on_a_shared_operator_match_serial_ones() {
        let op = PfftOperator::new(&axis_fixture(3), &PfftParams::default()).unwrap();
        let inputs: Vec<_> = (0..16).map(|seed| complex_input(op.len(), seed)).collect();
        let serial: Vec<_> = inputs
            .iter()
            .map(|x| op.apply_complex_with(&mut PfftWorkspace::default(), x))
            .collect();
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(4)
            .build()
            .unwrap();
        for _ in 0..3 {
            let concurrent: Vec<_> = pool.install(|| {
                inputs
                    .par_iter()
                    .map_init(PfftWorkspace::default, |w, x| op.apply_complex_with(w, x))
                    .collect()
            });
            assert_eq!(concurrent, serial);
        }
    }

    #[test]
    fn empty_operator_takes_empty_complex_vectors() {
        let op = PfftOperator::new(&[], &PfftParams::default()).unwrap();
        let mut workspace = PfftWorkspace::default();
        assert!(op.apply_complex_with(&mut workspace, &[]).is_empty());
        assert_eq!(op.workspace_bytes(), 0);

        let populated = PfftOperator::new(&axis_fixture(1), &PfftParams::default()).unwrap();
        populated.apply_complex_with(&mut workspace, &complex_input(populated.len(), 0));
        let capacity = workspace.potentials.capacity();
        assert!(capacity > 0);
        assert!(op.apply_complex_with(&mut workspace, &[]).is_empty());
        assert_eq!(workspace.potentials.capacity(), capacity);
    }
}
