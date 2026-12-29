//! Matrix-free port impedance extraction: GMRES on the precorrected-FFT
//! operator.
//!
//! [`IterativeSystem`] computes the same port impedance matrix as
//! [`MeshSystem`](crate::MeshSystem),
//!
//! ```text
//! Z(ω) = Z_pp − Z_pe · Z_ee⁻¹ · Z_ep ,     Z_xy = M_x (R + jωL) M_yᵀ ,
//! ```
//!
//! (see [`mod@crate::solve`] for the formulation), without ever forming the
//! partial-inductance matrix `L` or the dense internal-loop block `Z_ee`.
//! Instead:
//!
//! * `L·x` is the matrix-free [`PfftOperator`], whose near-field pairs are
//!   exact and whose far field is accurate to about `1e-7` at the default
//!   [`PfftParams`];
//! * the action of `Z_ee` on a vector of internal loop currents `x` is
//!   `M_e · (R·c + jω·L·c)` with `c = M_eᵀ·x` the branch currents: two
//!   sparse products with the loop basis, a diagonal, and one paired pFFT
//!   product ([`PfftOperator::apply_complex_with`]: `L` is real, so the real
//!   and imaginary parts of `c` share each FFT convolution), in buffers
//!   reused throughout one solve;
//! * `Z_ee⁻¹ · Z_ep` is solved column by column — one restarted
//!   [GMRES](crate::gmres) solve per port — with a Jacobi (diagonal)
//!   preconditioner;
//! * the port columns `Z_ep` and the block `Z_pp` need one pFFT product per
//!   port, done once at assembly, since `R` and `L` are frequency
//!   independent.
//!
//! Memory is therefore `O(n)` in the number of filaments — the operator, a
//! few branch vectors and `restart + 1` Krylov vectors of the internal loop
//! count — instead of the dense path's `O(n²)`, and each GMRES iteration
//! costs one paired pFFT product.
//!
//! # One GMRES solve per port
//!
//! GMRES solves one right-hand side at a time. The ports are solved one
//! after another, each from a zero initial guess; a block variant would
//! share one Krylov space between the ports, but ports are few, the pFFT
//! product is already parallel internally, and independent solves keep every
//! column's convergence test and failure report separate.
//!
//! # Accuracy
//!
//! Two approximations separate the result from the dense path: the pFFT
//! far field (see [`crate::pfft`]) and the GMRES tolerance (relative
//! residual [`GmresParams::tolerance`], `1e-10` by default). At the defaults
//! the result matches [`MeshSystem`](crate::MeshSystem) to far better than
//! `1e-4` relative on the crate's fixtures, which the tests check. The
//! result is symmetrized, `Z ← (Z + Zᵀ)/2`, since reciprocity holds exactly
//! and only the approximations break it.
//!
//! # The DC limit
//!
//! At `f = 0` the internal system is `M_e R M_eᵀ`: sparse, real, symmetric
//! positive definite, and independent of `L`. It is solved by GMRES in real
//! arithmetic without a single pFFT product, and the imaginary part of the
//! result is exactly zero — as for the dense path.
//!
//! # Scope
//!
//! Every pair of filaments is coupled; a [`Coupling`](crate::Coupling)
//! truncation is a dense-path feature. Which path to use for a given size
//! stays the caller's decision, with a default for callers that would rather
//! not choose: [`SolverChoice::Auto`](crate::SolverChoice::Auto) keeps
//! [`MeshSystem`](crate::MeshSystem) up to
//! [`DENSE_PATH_MAX_FILAMENTS`](crate::DENSE_PATH_MAX_FILAMENTS) filaments
//! and selects this path above it (measurements in `docs/benchmarks.md`).

use std::cell::RefCell;
use std::time::Instant;

use nalgebra::{ComplexField, DMatrix};
use num_complex::Complex;
use rayon::prelude::*;

use crate::currents::{CurrentSolution, Layout};
use crate::filament::Filament;
use crate::geometry::Geometry;
use crate::gmres::{gmres, GmresOutcome, GmresParams};
use crate::inductance::{mutual_inductance, self_inductance, KernelError};
use crate::mesh::{MeshMatrix, Port};
use crate::pfft::{PfftOperator, PfftParams, PfftStats, PfftWorkspace};
use crate::result::{Counts, SweepResult};
use crate::solve::{
    check_frequency, complex_diagonal, complex_impedance, discretize_geometry, filament_resistance,
    solve_currents, CurrentsContext, Discretization, FrequencySweep, SolveError,
    SWEEP_MEMORY_BUDGET_BYTES,
};
use crate::stage::{in_phase, timed, Phase, Stage};

type C64 = Complex<f64>;

/// Loops of at most this many branches get the exact diagonal
/// `Σₐ Σ_b sₐ s_b L_ab` in the Jacobi preconditioner; longer loops (long
/// conductor loops through the spanning forest) use the sum of their
/// branches' self inductances, which bounds the cost of the preconditioner
/// at `O(n)` kernel evaluations. Either way the preconditioner only affects
/// the iteration count, never the answer.
pub const EXACT_DIAGONAL_MAX_LOOP_LENGTH: usize = 32;

/// Parameters of an [`IterativeSystem`]: the pFFT operator's accuracy and
/// GMRES's stopping rule.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct IterativeParams {
    /// The precorrected-FFT operator's parameters.
    pub pfft: PfftParams,
    /// GMRES's tolerance, restart length and iteration cap.
    pub gmres: GmresParams,
}

/// `Z(ω)` at one frequency with the GMRES outcome of every port's solve.
#[derive(Clone, Debug, PartialEq)]
pub struct IterativeSolution {
    /// The port impedance matrix, in ohms.
    pub impedance: DMatrix<C64>,
    /// One entry per port, in port order; empty when there are no internal
    /// loops (nothing is solved).
    pub gmres: Vec<GmresOutcome>,
}

/// The assembled, frequency-independent, matrix-free mesh system of a
/// geometry and its ports. See the [module documentation](self).
#[derive(Debug)]
pub struct IterativeSystem {
    ports: Vec<Port>,
    filaments: Vec<Filament>,
    resistances: Vec<f64>,
    mesh: MeshMatrix,
    operator: PfftOperator,
    gmres: GmresParams,
    /// `M R Mᵀ` and `M L Mᵀ` restricted to (internal × port) and
    /// (port × port) loops.
    r_ep: DMatrix<f64>,
    l_ep: DMatrix<f64>,
    r_pp: DMatrix<f64>,
    l_pp: DMatrix<f64>,
    /// Diagonals of `M_e R M_eᵀ` and (an approximation of) `M_e L M_eᵀ`,
    /// the Jacobi preconditioner.
    r_diag: Vec<f64>,
    l_diag: Vec<f64>,
    layout: Layout,
    counts: Counts,
    operator_seconds: f64,
    assembly_seconds: f64,
}

impl IterativeSystem {
    /// Discretizes `geometry`, builds the loop basis for `ports` and the
    /// pFFT operator of the filaments, and precomputes the port columns and
    /// the preconditioner.
    ///
    /// # Errors
    ///
    /// As [`MeshSystem::assemble`](crate::MeshSystem::assemble), plus
    /// [`SolveError::Pfft`] if the operator cannot be built from
    /// `params.pfft`.
    pub fn assemble(
        geometry: &Geometry,
        ports: &[Port],
        discretization: &Discretization,
        params: &IterativeParams,
    ) -> Result<Self, SolveError> {
        let start = Instant::now();
        let (filaments, mesh, layout, resistances) = timed(Stage::Geometry, || {
            let (filaments, per_segment) = discretize_geometry(geometry, discretization)?;
            let (mesh, layout) = Layout::build_with_mesh(geometry, &per_segment, ports)?;
            let resistances: Vec<f64> = filaments.iter().map(filament_resistance).collect();
            Ok::<_, SolveError>((filaments, mesh, layout, resistances))
        })?;

        let operator_start = Instant::now();
        let operator = PfftOperator::new(&filaments, &params.pfft)?;
        let operator_seconds = operator_start.elapsed().as_secs_f64();

        let (internal, port_count) = (mesh.internal_count(), mesh.port_count());
        let branches = filaments.len();
        let mut r_ep = DMatrix::zeros(internal, port_count);
        let mut l_ep = DMatrix::zeros(internal, port_count);
        let mut r_pp = DMatrix::zeros(port_count, port_count);
        let mut l_pp = DMatrix::zeros(port_count, port_count);
        for p in 0..port_count {
            let mut current = vec![0.0; branches];
            for &(branch, sign) in mesh.row(internal + p) {
                current[branch] += sign;
            }
            let flux = operator.apply(&current);
            let (r_column, l_column) = timed(Stage::LoopBasis, || {
                let drop: Vec<f64> = current
                    .iter()
                    .zip(&resistances)
                    .map(|(c, r)| c * r)
                    .collect();
                (
                    gather(&mesh, mesh.loop_count(), &drop),
                    gather(&mesh, mesh.loop_count(), &flux),
                )
            });
            r_ep.column_mut(p).copy_from_slice(&r_column[..internal]);
            l_ep.column_mut(p).copy_from_slice(&l_column[..internal]);
            r_pp.column_mut(p).copy_from_slice(&r_column[internal..]);
            l_pp.column_mut(p).copy_from_slice(&l_column[internal..]);
        }
        // Symmetric in exact arithmetic; make it so to the last bit.
        let r_pp = (&r_pp + r_pp.transpose()) * 0.5;
        let l_pp = (&l_pp + l_pp.transpose()) * 0.5;

        let diagonals: Vec<(f64, f64)> = timed(Stage::Diagonals, || {
            (0..internal)
                .into_par_iter()
                .map(|i| {
                    let row = mesh.row(i);
                    let r: f64 = row.iter().map(|&(branch, _)| resistances[branch]).sum();
                    loop_inductance(&filaments, row).map(|l| (r, l))
                })
                .collect::<Result<_, KernelError>>()
        })?;
        let (r_diag, l_diag) = diagonals.into_iter().unzip();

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
            mesh,
            operator,
            gmres: params.gmres,
            r_ep,
            l_ep,
            r_pp,
            l_pp,
            r_diag,
            l_diag,
            layout,
            counts,
            operator_seconds,
            assembly_seconds: start.elapsed().as_secs_f64(),
        })
    }

    /// Every filament (branch), segment by segment.
    pub fn filaments(&self) -> &[Filament] {
        &self.filaments
    }

    /// The loop basis.
    pub fn mesh(&self) -> &MeshMatrix {
        &self.mesh
    }

    /// Problem size: nodes, segments, filaments, meshes, ports.
    pub fn counts(&self) -> Counts {
        self.counts
    }

    /// Sizes of the pFFT operator.
    pub fn operator_stats(&self) -> PfftStats {
        self.operator.stats()
    }

    /// The port impedance matrix `Z(ω)`, in ohms, at `frequency` hertz; the
    /// iterative counterpart of
    /// [`MeshSystem::impedance`](crate::MeshSystem::impedance).
    ///
    /// # Errors
    ///
    /// [`SolveError::InvalidFrequency`] for a negative or non-finite
    /// frequency (reported with index 0), [`SolveError::NotConverged`] if a
    /// GMRES solve misses its tolerance, [`SolveError::Singular`] if the
    /// result is not finite.
    pub fn impedance(&self, frequency: f64) -> Result<DMatrix<C64>, SolveError> {
        self.solve(frequency).map(|solution| solution.impedance)
    }

    /// As [`impedance`](Self::impedance), also returning how every port's
    /// GMRES solve went.
    ///
    /// # Errors
    ///
    /// As [`impedance`](Self::impedance).
    pub fn solve(&self, frequency: f64) -> Result<IterativeSolution, SolveError> {
        check_frequency(0, frequency)?;
        let (z, outcomes) = if frequency == 0.0 {
            let (z, outcomes) = schur_complement_gmres(
                &self.r_ep,
                &self.r_pp,
                |x| self.apply_dc(x),
                &self.r_diag,
                &self.gmres,
                frequency,
            )?;
            (z.map(|re| C64::new(re, 0.0)), outcomes)
        } else {
            let omega = std::f64::consts::TAU * frequency;
            let complex = |r, l| complex_impedance(r, l, omega);
            let workspace = RefCell::new(PfftWorkspace::default());
            let diagonal = complex_diagonal(&self.r_diag, &self.l_diag, omega);
            schur_complement_gmres(
                &complex(&self.r_ep, &self.l_ep),
                &complex(&self.r_pp, &self.l_pp),
                |x| self.apply_ac(&mut workspace.borrow_mut(), omega, x),
                &diagonal,
                &self.gmres,
                frequency,
            )?
        };
        let z = (&z + z.transpose()).map(|e| e * 0.5);
        if z.iter().all(|e| e.re.is_finite() && e.im.is_finite()) {
            #[cfg(test)]
            crate::stage::record_gmres_iterations(&outcomes);
            Ok(IterativeSolution {
                impedance: z,
                gmres: outcomes,
            })
        } else {
            Err(SolveError::Singular { frequency })
        }
    }

    /// Filament currents for the port-current phasors `excitation` (one per
    /// port, amperes) at `frequency` hertz; the iterative counterpart of
    /// [`MeshSystem::currents`](crate::MeshSystem::currents).
    ///
    /// The internal loop currents `−Z_ee⁻¹·Z_ep·I_p` come from one
    /// Jacobi-preconditioned GMRES solve on the pFFT operator. The power
    /// balance of the result is accurate to a small multiple of the GMRES
    /// tolerance (see [`crate::currents`]).
    ///
    /// # Errors
    ///
    /// As [`impedance`](Self::impedance), plus
    /// [`SolveError::InvalidExcitation`].
    pub fn currents(
        &self,
        frequency: f64,
        excitation: &[C64],
    ) -> Result<CurrentSolution, SolveError> {
        let workspace = RefCell::new(PfftWorkspace::default());
        solve_currents(
            &CurrentsContext {
                layout: &self.layout,
                filaments: &self.filaments,
                resistances: &self.resistances,
                mesh: &self.mesh,
                r_ep: &self.r_ep,
                l_ep: &self.l_ep,
                r_pp: &self.r_pp,
                l_pp: &self.l_pp,
            },
            frequency,
            excitation,
            |omega, rhs| {
                let (x, _) = solve_internal_gmres(
                    rhs,
                    |x| {
                        if frequency == 0.0 {
                            self.apply_dc(x)
                        } else {
                            self.apply_ac(&mut workspace.borrow_mut(), omega, x)
                        }
                    },
                    &complex_diagonal(&self.r_diag, &self.l_diag, omega),
                    &self.gmres,
                    frequency,
                )?;
                Ok(x)
            },
        )
    }

    /// Estimated working bytes per concurrent AC solve on the current Rayon
    /// pool: the port blocks of the mesh matrix and the Schur complement, the
    /// Krylov basis, Hessenberg matrix and work vectors at GMRES's effective
    /// restart length, branch vectors, and one fresh pFFT workspace. The
    /// shared operator and the results a sweep retains are separate. The
    /// count saturates at `usize::MAX`.
    pub fn solve_workspace_bytes(&self) -> usize {
        solve_bytes(self.counts, &self.gmres, self.operator.workspace_bytes())
    }

    /// The port blocks of the mesh matrices, `(R_pp, L_pp, R_ep, L_ep)`, for
    /// the [broadband circuit](crate::solve::broadband).
    pub(crate) fn port_blocks(
        &self,
    ) -> (&DMatrix<f64>, &DMatrix<f64>, &DMatrix<f64>, &DMatrix<f64>) {
        (&self.r_pp, &self.l_pp, &self.r_ep, &self.l_ep)
    }

    /// `(M_e (R + σL) M_eᵀ)⁻¹ · rhs` for a real `shift` `σ ≥ 0` in rad/s,
    /// one GMRES solve per column of `rhs`, for the broadband reduction's
    /// Krylov basis. A column that does not converge is reported with its
    /// index in place of a port, and `σ/2π` in place of the frequency.
    pub(crate) fn solve_shifted_columns(
        &self,
        shift: f64,
        rhs: &DMatrix<f64>,
    ) -> Result<DMatrix<f64>, SolveError> {
        let diagonal: Vec<f64> = self
            .r_diag
            .iter()
            .zip(&self.l_diag)
            .map(|(r, l)| r + shift * l)
            .collect();
        solve_internal_gmres(
            rhs,
            |x| {
                if shift == 0.0 {
                    return self.apply_dc(x);
                }
                let current = self.scatter(x);
                let mut drop = self.operator.apply(&current);
                for ((d, c), r) in drop.iter_mut().zip(&current).zip(&self.resistances) {
                    *d = r * c + shift * *d;
                }
                gather(&self.mesh, x.len(), &drop)
            },
            &diagonal,
            &self.gmres,
            shift / std::f64::consts::TAU,
        )
        .map(|(solved, _)| solved)
    }

    /// `√R · M_eᵀ · x`, the branch currents of the internal loop currents `x`
    /// weighted so that their Euclidean product is that of `M_e R M_eᵀ`.
    pub(crate) fn resistive_branches(&self, x: &[f64]) -> Vec<f64> {
        let mut branch = self.scatter(x);
        for (b, r) in branch.iter_mut().zip(&self.resistances) {
            *b *= r.sqrt();
        }
        branch
    }

    /// `M_e L M_eᵀ · X`, with `L` the pFFT operator, over the real columns
    /// of `X`: two columns to one paired product
    /// ([`PfftOperator::apply_complex_with`]), in the caller's workspace.
    pub(crate) fn apply_inductance(
        &self,
        workspace: &mut PfftWorkspace,
        x: &DMatrix<f64>,
    ) -> DMatrix<f64> {
        let (m, n) = x.shape();
        let mut product = DMatrix::zeros(m, n);
        for c in (0..n).step_by(2) {
            let branch = |k: usize| -> Vec<f64> {
                timed(Stage::LoopBasis, || {
                    self.scatter(&x.as_slice()[k * m..][..m])
                })
            };
            let mut current: Vec<C64> = branch(c).into_iter().map(|re| C64::new(re, 0.0)).collect();
            let alone = c + 1 == n;
            if !alone {
                for (v, im) in current.iter_mut().zip(branch(c + 1)) {
                    v.im = im;
                }
            }
            let flux = self.operator.apply_complex_with(workspace, &current);
            let loops = timed(Stage::LoopBasis, || gather(&self.mesh, m, &flux));
            for (i, z) in loops.into_iter().enumerate() {
                product[(i, c)] = z.re;
                if !alone {
                    product[(i, c + 1)] = z.im;
                }
            }
        }
        product
    }

    /// `Z(ω)` at every one of `frequencies` (hertz), with provenance; the
    /// iterative counterpart of [`MeshSystem::sweep`](crate::MeshSystem::sweep).
    ///
    /// Frequencies are solved concurrently, as many at a time as fit a
    /// fixed memory budget; each is an independent deterministic
    /// computation, so the result does not depend on the number of threads.
    /// `Provenance::timing.inductance_s` reports the time spent building the
    /// pFFT operator.
    ///
    /// # Errors
    ///
    /// As [`impedance`](Self::impedance); the first failing frequency in list
    /// order is reported.
    pub fn sweep(&self, frequencies: &[f64]) -> Result<SweepResult, SolveError> {
        let concurrent = (SWEEP_MEMORY_BUDGET_BYTES / self.solve_workspace_bytes().max(1)).max(1);
        FrequencySweep::new(frequencies)?.evaluate(
            &self.ports,
            self.counts,
            concurrent,
            self.operator_seconds,
            self.assembly_seconds,
            |frequency| self.impedance(frequency),
        )
    }

    /// Branch currents `M_eᵀ·x` of internal loop currents `x`.
    fn scatter<T: ComplexField<RealField = f64> + Copy>(&self, x: &[T]) -> Vec<T> {
        let mut branch = vec![T::zero(); self.filaments.len()];
        for (i, &xi) in x.iter().enumerate() {
            for &(b, sign) in self.mesh.row(i) {
                branch[b] += xi.scale(sign);
            }
        }
        branch
    }

    /// `M_e R M_eᵀ · x`.
    fn apply_dc<T: ComplexField<RealField = f64> + Copy>(&self, x: &[T]) -> Vec<T> {
        let mut drop = self.scatter(x);
        for (d, &r) in drop.iter_mut().zip(&self.resistances) {
            *d = d.scale(r);
        }
        gather(&self.mesh, x.len(), &drop)
    }

    /// `M_e (R + jωL) M_eᵀ · x`, with `L` the pFFT operator.
    fn apply_ac(&self, workspace: &mut PfftWorkspace, omega: f64, x: &[C64]) -> Vec<C64> {
        let current = timed(Stage::LoopBasis, || self.scatter(x));
        let flux = self.operator.apply_complex_with(workspace, &current);
        timed(Stage::LoopBasis, || {
            let drop: Vec<C64> = current
                .iter()
                .zip(&flux)
                .zip(&self.resistances)
                .map(|((c, f), &r)| C64::new(r * c.re - omega * f.im, r * c.im + omega * f.re))
                .collect();
            gather(&self.mesh, x.len(), &drop)
        })
    }
}

/// [`IterativeSystem::solve_workspace_bytes`] for a problem of `counts`
/// whose pFFT workspace takes `workspace` bytes.
fn solve_bytes(counts: Counts, gmres: &GmresParams, workspace: usize) -> usize {
    let (internal, ports) = (counts.internal_meshes, counts.ports);
    let complex = |entries: usize| entries.saturating_mul(std::mem::size_of::<C64>());
    // `ep`, `ee⁻¹·ep` and `epᵀ` are live together, as are three port-by-port
    // matrices (in the Schur complement and again in the symmetrization).
    let port_blocks = complex(
        internal
            .saturating_add(ports)
            .saturating_mul(ports)
            .saturating_mul(3),
    );
    let restart = gmres.effective_restart(internal);
    // `restart + 1` basis vectors and three work vectors, and the diagonal.
    let vectors = complex(restart.saturating_add(4).saturating_mul(internal));
    // Column `j` of the Hessenberg matrix holds `j + 2` entries.
    let hessenberg = complex(restart.saturating_mul(restart.saturating_add(3)) / 2);
    // Four complex branch vectors.
    let branches = complex(counts.filaments.saturating_mul(4));
    [port_blocks, vectors, hessenberg, branches, workspace]
        .into_iter()
        .fold(0, usize::saturating_add)
}

/// `pp − epᵀ · ee⁻¹ · ep`, with `ee⁻¹ · ep` from
/// [`solve_internal_gmres`]. The transpose is plain, not conjugated: the mesh
/// impedance matrix is complex symmetric.
fn schur_complement_gmres<T>(
    ep: &DMatrix<T>,
    pp: &DMatrix<T>,
    apply_ee: impl Fn(&[T]) -> Vec<T>,
    diagonal: &[T],
    params: &GmresParams,
    frequency: f64,
) -> Result<(DMatrix<T>, Vec<GmresOutcome>), SolveError>
where
    T: ComplexField<RealField = f64> + Copy,
{
    let (solved, outcomes) = solve_internal_gmres(ep, apply_ee, diagonal, params, frequency)?;
    Ok((pp - ep.transpose() * solved, outcomes))
}

/// `Z_ee⁻¹ · rhs` by one Jacobi-preconditioned GMRES solve per column of
/// `rhs`, with `apply_ee` the product of `Z_ee` and `diagonal` its diagonal
/// (the preconditioner). A right-hand side without rows has nothing to solve:
/// the solution is empty and so is the outcome list.
fn solve_internal_gmres<T>(
    rhs: &DMatrix<T>,
    apply_ee: impl Fn(&[T]) -> Vec<T>,
    diagonal: &[T],
    params: &GmresParams,
    frequency: f64,
) -> Result<(DMatrix<T>, Vec<GmresOutcome>), SolveError>
where
    T: ComplexField<RealField = f64> + Copy,
{
    let internal = rhs.nrows();
    let mut solved = DMatrix::zeros(internal, rhs.ncols());
    if internal == 0 {
        return Ok((solved, Vec::new()));
    }
    let mut outcomes = Vec::with_capacity(rhs.ncols());
    for (port, (b, x)) in rhs
        .as_slice()
        .chunks(internal)
        .zip(solved.as_mut_slice().chunks_mut(internal))
        .enumerate()
    {
        let precondition = |v: &[T]| {
            timed(Stage::Precondition, || {
                v.iter().zip(diagonal).map(|(&v, &d)| v / d).collect()
            })
        };
        let outcome = in_phase(Phase::Iteration, || {
            gmres(&apply_ee, precondition, b, x, params)
        });
        if !outcome.converged {
            return Err(SolveError::NotConverged {
                frequency,
                port,
                iterations: outcome.iterations,
                relative_residual: outcome.relative_residual,
            });
        }
        outcomes.push(outcome);
    }
    Ok((solved, outcomes))
}

/// `M_{0..loops} · v` for a branch vector `v`: the first `loops` loops.
fn gather<T: ComplexField<RealField = f64> + Copy>(
    mesh: &MeshMatrix,
    loops: usize,
    v: &[T],
) -> Vec<T> {
    (0..loops)
        .into_par_iter()
        .with_min_len(256)
        .map(|i| {
            mesh.row(i)
                .iter()
                .fold(T::zero(), |sum, &(b, sign)| sum + v[b].scale(sign))
        })
        .collect()
}

/// `Σₐ Σ_b sₐ s_b L_ab` over the branches of one loop — the loop's
/// diagonal entry of `M L Mᵀ` — or, for loops longer than
/// [`EXACT_DIAGONAL_MAX_LOOP_LENGTH`], the sum of the self terms alone.
fn loop_inductance(filaments: &[Filament], row: &[(usize, f64)]) -> Result<f64, KernelError> {
    let own: f64 = row
        .iter()
        .map(|&(branch, _)| self_inductance(&filaments[branch]))
        .sum();
    if row.len() > EXACT_DIAGONAL_MAX_LOOP_LENGTH {
        return Ok(own);
    }
    let mut mutual = 0.0;
    for (k, &(a, sign_a)) in row.iter().enumerate() {
        for &(b, sign_b) in &row[k + 1..] {
            let m = mutual_inductance(&filaments[a], &filaments[b]).map_err(|e| e.at(a, b))?;
            mutual += sign_a * sign_b * m;
        }
    }
    Ok(own + 2.0 * mutual)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(internal_meshes: usize, ports: usize, restart: usize) -> usize {
        let counts = Counts {
            nodes: 0,
            segments: 0,
            filaments: 100,
            meshes: internal_meshes + ports,
            internal_meshes,
            ports,
        };
        let params = GmresParams {
            restart,
            ..GmresParams::default()
        };
        solve_bytes(counts, &params, 1000)
    }

    #[test]
    fn solve_estimate_uses_the_effective_restart() {
        for restart in [32, 1_000_000, usize::MAX] {
            assert_eq!(bytes(31, 1, restart), bytes(31, 1, 31));
        }
        assert_eq!(bytes(31, 1, 0), bytes(31, 1, 1));
        assert!(bytes(31, 1, 30) < bytes(31, 1, 31));
        // No internal loops: no Krylov space, only ports, branches and FFT.
        assert_eq!(bytes(0, 2, usize::MAX), 16 * (3 * 4 + 400) + 1000);
    }

    #[test]
    fn solve_estimate_saturates() {
        assert_eq!(bytes(usize::MAX / 2, 1, usize::MAX), usize::MAX);
        assert_eq!(bytes(1, usize::MAX / 2, 1), usize::MAX);
    }
}
