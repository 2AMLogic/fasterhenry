//! Validation of the mesh assembly and the port-impedance solve through the
//! public API.
//!
//! No reference numbers are hard-coded. Every expectation is either
//!
//! * a closed form of circuit theory evaluated in the test (series and
//!   parallel resistances, `R + jωL`, the 2 × 2 coupled-inductor system),
//!   with partial inductances taken straight from the kernels of
//!   [`fasterhenry::inductance`], which have their own validation;
//! * an identity (reciprocity, passivity, the low-frequency limit of a
//!   filament bundle, a split conductor equal to the whole one);
//! * a physical trend (skin effect, Lenz's law) asserted as an inequality; or
//! * an independent solution of the same mesh equations in their textbook
//!   form — the full system `M Z_b Mᵀ I_m = V_s` driven one port at a time,
//!   solved with `nalgebra`'s LU and inverted — written in this file.

use std::f64::consts::TAU;

use fasterhenry::{
    mutual_inductance, partial_inductance_matrix, self_inductance, solve, AxisGrading,
    Discretization, Filament, Geometry, GmresParams, GridSpacing, IterativeParams, IterativeSystem,
    MeshError, MeshSystem, Node, NodeId, PfftParams, Port, SegmentDef, SolveError, Solver,
    SolverChoice, Subdivision, SweepResult, DENSE_PATH_MAX_FILAMENTS,
};
use nalgebra::DMatrix;
use num_complex::Complex;

// The coupled structure is shared with `tests/pfft.rs`, which asserts the
// pFFT operator on the filaments this discretization produces; `COPPER`
// comes from there so the two cannot disagree about the conductor.
#[allow(dead_code)]
mod common;
use common::{coupled_structure, COPPER};

type C64 = Complex<f64>;

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

/// A geometry from node coordinates and `(a, b, width, height)` segments.
fn geometry(points: &[[f64; 3]], segments: &[(usize, usize, f64, f64)]) -> Geometry {
    let mut geometry = Geometry::new();
    for &point in points {
        geometry.add_node(Node::from(point)).unwrap();
    }
    for &(a, b, width, height) in segments {
        geometry
            .add_segment(SegmentDef::new(NodeId(a), NodeId(b), width, height, COPPER))
            .unwrap();
    }
    geometry
}

fn port(positive: usize, negative: usize) -> Port {
    Port::new(NodeId(positive), NodeId(negative))
}

/// The whole of segment `index` as one filament.
fn whole(geometry: &Geometry, index: usize) -> Filament {
    Filament::new(&geometry.segment(index).unwrap()).unwrap()
}

/// DC resistance `l / (σ·w·h)` of segment `index`.
fn dc_resistance(geometry: &Geometry, index: usize) -> f64 {
    let segment = geometry.segment(index).unwrap();
    segment.length() / (segment.sigma * segment.area())
}

fn relative(actual: f64, expected: f64) -> f64 {
    ((actual - expected) / expected).abs()
}

fn assert_close(actual: f64, expected: f64, tolerance: f64, what: &str) {
    assert!(
        relative(actual, expected) <= tolerance,
        "{what}: {actual:e} vs {expected:e}, relative error {:e} > {tolerance:e}",
        relative(actual, expected)
    );
}

/// `Z` from the mesh equations in their textbook form, sharing only the loop
/// basis, the filament resistances and the inductance kernels with the crate:
/// assemble the dense `M (R + jωL) Mᵀ`, drive each port loop in turn with
/// 1 V, solve for all loop currents with nalgebra's LU, collect the port
/// currents into the admittance matrix, and invert it.
fn textbook_impedance(system: &MeshSystem, frequency: f64) -> DMatrix<C64> {
    let omega = TAU * frequency;
    let inductance = partial_inductance_matrix(system.filaments()).unwrap();
    let resistance = system.filament_resistances();
    let branch = DMatrix::from_fn(inductance.nrows(), inductance.ncols(), |i, j| {
        let r = if i == j { resistance[i] } else { 0.0 };
        C64::new(r, omega * inductance[(i, j)])
    });
    let mesh = system.mesh();
    let mut incidence = DMatrix::from_element(mesh.loop_count(), mesh.branch_count(), C64::ZERO);
    for i in 0..mesh.loop_count() {
        for &(k, sign) in mesh.row(i) {
            incidence[(i, k)] = C64::new(sign, 0.0);
        }
    }
    let mesh_impedance = &incidence * branch * incidence.transpose();

    let (internal, ports) = (mesh.internal_count(), mesh.port_count());
    let mut sources = DMatrix::from_element(mesh.loop_count(), ports, C64::ZERO);
    for p in 0..ports {
        sources[(internal + p, p)] = C64::ONE;
    }
    let currents = mesh_impedance.lu().solve(&sources).expect("non-singular");
    let admittance = currents.rows(internal, ports).into_owned();
    admittance.try_inverse().expect("invertible admittance")
}

fn max_relative_difference(a: &DMatrix<C64>, b: &DMatrix<C64>) -> f64 {
    (a - b).norm() / b.norm()
}

// ---------------------------------------------------------------------------
// Acceptance: single conductor, two parallel conductors, DC limit
// ---------------------------------------------------------------------------

#[test]
fn single_filament_conductor_is_exactly_r_plus_jwl() {
    let geometry = geometry(
        &[[0.0, 0.0, 0.0], [10e-3, 0.0, 0.0]],
        &[(0, 1, 1e-3, 35e-6)],
    );
    let r = dc_resistance(&geometry, 0);
    let l = self_inductance(&whole(&geometry, 0));
    let frequencies = [0.0, 50.0, 1e3, 1e6, 2.4e9];
    let result = solve(
        &geometry,
        &[port(0, 1)],
        &Discretization::uniform(1, 1),
        &frequencies,
    )
    .unwrap();

    assert_eq!(result.provenance.counts.internal_meshes, 0);
    for (z, f) in result.impedance_ohm.iter().zip(frequencies) {
        assert_eq!(z.shape(), (1, 1));
        // No loop to solve: not a single rounding error is allowed.
        assert_eq!(z[(0, 0)], C64::new(r, TAU * f * l), "at {f} Hz");
    }
}

#[test]
fn two_parallel_conductors_match_the_coupled_two_by_two_system() {
    // Two different traces side by side, the second one running backwards.
    let geometry = geometry(
        &[
            [0.0, 0.0, 0.0],
            [8e-3, 0.0, 0.0],
            [9e-3, 0.4e-3, 0.0],
            [1e-3, 0.4e-3, 0.0],
        ],
        &[(0, 1, 0.2e-3, 35e-6), (2, 3, 0.1e-3, 35e-6)],
    );
    let (f0, f1) = (whole(&geometry, 0), whole(&geometry, 1));
    let (r0, r1) = (dc_resistance(&geometry, 0), dc_resistance(&geometry, 1));
    let (l0, l1) = (self_inductance(&f0), self_inductance(&f1));
    let m = mutual_inductance(&f0, &f1).unwrap();
    assert!(m < 0.0, "antiparallel traces couple negatively, got {m:e}");

    let frequencies = [0.0, 1e4, 1e8];
    let ports = [port(0, 1), port(2, 3)];
    let single = Discretization::uniform(1, 1);
    let result = solve(&geometry, &ports, &single, &frequencies).unwrap();
    for (z, f) in result.impedance_ohm.iter().zip(frequencies) {
        let w = TAU * f;
        assert_eq!(z[(0, 0)], C64::new(r0, w * l0));
        assert_eq!(z[(1, 1)], C64::new(r1, w * l1));
        assert_eq!(z[(0, 1)], C64::new(0.0, w * m));
        assert_eq!(z[(1, 0)], C64::new(0.0, w * m));
    }

    // Reversing a port reverses its current and its voltage: the transfer
    // impedances change sign, the self-impedances do not.
    let reversed = solve(&geometry, &[port(0, 1), port(3, 2)], &single, &[1e8]).unwrap();
    let (z, zr) = (&result.impedance_ohm[2], &reversed.impedance_ohm[0]);
    assert_eq!(zr[(0, 0)], z[(0, 0)]);
    assert_eq!(zr[(1, 1)], z[(1, 1)]);
    assert_eq!(zr[(0, 1)], -z[(0, 1)]);
    assert_eq!(zr[(1, 0)], -z[(1, 0)]);
}

#[test]
fn dc_limit_is_the_resistive_network() {
    // A square ring of four equal bars, each 3 × 2 filaments, plus a lead.
    let side = 2e-3;
    let geometry = geometry(
        &[
            [0.0, 0.0, 0.0],
            [side, 0.0, 0.0],
            [side, side, 0.0],
            [0.0, side, 0.0],
            [-side, 0.0, 0.0],
        ],
        &[
            (0, 1, 1e-4, 5e-5),
            (1, 2, 1e-4, 5e-5),
            (3, 2, 1e-4, 5e-5),
            (0, 3, 1e-4, 5e-5),
            (4, 0, 2e-4, 5e-5),
        ],
    );
    let r = dc_resistance(&geometry, 0);
    let lead = dc_resistance(&geometry, 4);
    assert_close(lead, r / 2.0, 1e-15, "lead resistance");

    let ports = [port(0, 2), port(0, 1), port(4, 2)];
    let system = MeshSystem::assemble(&geometry, &ports, &Discretization::uniform(3, 2)).unwrap();
    // Four bundles of 6 (5 loops each), one lead bundle, one ring loop.
    assert_eq!(system.counts().internal_meshes, 5 * 5 + 1);
    let z = system.impedance(0.0).unwrap();
    assert!(
        z.iter().all(|entry| entry.im == 0.0),
        "DC impedance is real"
    );

    // Opposite corners: 2r ∥ 2r. Adjacent corners: r ∥ 3r. Through the lead.
    assert_close(z[(0, 0)].re, r, 1e-13, "opposite corners");
    assert_close(z[(1, 1)].re, 0.75 * r, 1e-13, "adjacent corners");
    assert_close(z[(2, 2)].re, lead + r, 1e-13, "lead plus ring");
    // Transfer resistances, by superposition on the ring: unit current from
    // node 0 to node 2 splits evenly, dropping r/2 across segment 0-1 …
    assert_close(z[(1, 0)].re, 0.5 * r, 1e-13, "transfer 0→1");
    // … and the lead carries no current unless port 2 drives it.
    assert_close(z[(2, 0)].re, r, 1e-13, "transfer 0→2");
    assert_close(z[(2, 1)].re, 0.5 * r, 1e-13, "transfer 1→2");
}

#[test]
fn bundle_is_the_bar_at_dc_and_shows_the_skin_effect() {
    let geometry = geometry(
        &[[0.0, 0.0, 0.0], [10e-3, 0.0, 0.0]],
        &[(0, 1, 1e-3, 35e-6)],
    );
    let frequencies = [0.0, 1.0, 1e3, 1e5, 1e6, 1e7, 1e8, 1e9];
    let result = solve(
        &geometry,
        &[port(0, 1)],
        &Discretization::uniform(9, 3),
        &frequencies,
    )
    .unwrap();
    assert_eq!(result.provenance.counts.filaments, 27);
    assert_eq!(result.provenance.counts.internal_meshes, 26);

    // DC: 27 equal filaments in parallel are the bar.
    let dc = result.impedance_ohm[0][(0, 0)];
    assert_close(dc.re, dc_resistance(&geometry, 0), 1e-13, "R at DC");
    assert_eq!(dc.im, 0.0);

    // Low frequency: the current is still uniform, and the mean of all
    // filament partial inductances is, by linearity of the Neumann integral,
    // the partial self-inductance of the undivided bar.
    let low = result.inductance(1).unwrap()[(0, 0)];
    assert_close(
        low,
        self_inductance(&whole(&geometry, 0)),
        1e-8,
        "L at 1 Hz",
    );

    // Rising frequency crowds the current to the edges: R rises and L falls,
    // monotonically.
    let resistance: Vec<f64> = (0..frequencies.len())
        .map(|k| result.resistance(k)[(0, 0)])
        .collect();
    let inductance: Vec<f64> = (1..frequencies.len())
        .map(|k| result.inductance(k).unwrap()[(0, 0)])
        .collect();
    assert!(
        resistance.windows(2).all(|w| w[1] >= w[0]),
        "R(f) = {resistance:?}"
    );
    assert!(
        inductance.windows(2).all(|w| w[1] <= w[0]),
        "L(f) = {inductance:?}"
    );
    assert!(resistance[7] > 1.5 * resistance[0], "R(f) = {resistance:?}");
    assert!(
        inductance[6] < 0.99 * inductance[0],
        "L(f) = {inductance:?}"
    );
    assert!(inductance[6] > 0.0);
}

// ---------------------------------------------------------------------------
// Series connections and loops
// ---------------------------------------------------------------------------

#[test]
fn two_collinear_segments_in_series_equal_the_single_long_one() {
    let (width, height) = (0.3e-3, 0.1e-3);
    let long = geometry(
        &[[0.0, 0.0, 0.0], [10e-3, 0.0, 0.0]],
        &[(0, 1, width, height)],
    );
    // Split unevenly, and with the second piece defined end to start.
    let split = geometry(
        &[[0.0, 0.0, 0.0], [3.5e-3, 0.0, 0.0], [10e-3, 0.0, 0.0]],
        &[(0, 1, width, height), (2, 1, width, height)],
    );
    let single = Discretization::uniform(1, 1);
    let frequencies = [0.0, 1e6];
    let z_long = solve(&long, &[port(0, 1)], &single, &frequencies).unwrap();
    let z_split = solve(&split, &[port(0, 2)], &single, &frequencies).unwrap();

    assert_close(
        z_split.impedance_ohm[0][(0, 0)].re,
        z_long.impedance_ohm[0][(0, 0)].re,
        1e-14,
        "series resistance",
    );
    // L₁ + L₂ + 2M of the pieces is the self-inductance of the whole, to the
    // accuracy of the kernels.
    assert_close(
        z_split.inductance(1).unwrap()[(0, 0)],
        z_long.inductance(1).unwrap()[(0, 0)],
        1e-8,
        "series inductance",
    );

    // With bundles the DC resistance is still that of the whole bar.
    let bundled = solve(
        &split,
        &[port(0, 2)],
        &Discretization::PerSegment(vec![Subdivision::new(3, 2), Subdivision::new(2, 2)]),
        &[0.0],
    )
    .unwrap();
    assert_eq!(bundled.provenance.counts.filaments, 10);
    assert_close(
        bundled.impedance_ohm[0][(0, 0)].re,
        z_long.impedance_ohm[0][(0, 0)].re,
        1e-13,
        "bundled series resistance",
    );
}

#[test]
fn rectangular_loop_is_the_signed_sum_of_its_partial_inductances() {
    // A 6 mm × 4 mm loop of 0.2 mm × 0.1 mm wire, open by a 0.2 mm gap at
    // the origin corner; the port is across the gap.
    let (a, b, gap) = (6e-3, 4e-3, 0.2e-3);
    let geometry = geometry(
        &[
            [0.0, 0.0, 0.0],
            [a, 0.0, 0.0],
            [a, b, 0.0],
            [0.0, b, 0.0],
            [0.0, gap, 0.0],
        ],
        &[
            (0, 1, 0.2e-3, 0.1e-3),
            (1, 2, 0.2e-3, 0.1e-3),
            (2, 3, 0.2e-3, 0.1e-3),
            (3, 4, 0.2e-3, 0.1e-3),
        ],
    );
    let frequency = 1e7;
    let result = solve(
        &geometry,
        &[port(0, 4)],
        &Discretization::uniform(1, 1),
        &[frequency],
    )
    .unwrap();

    // Independently: every side is traversed forwards, so the loop inductance
    // is ΣLᵢ + 2Σ_{i<j} Mᵢⱼ — the orientation is inside the kernel's sign.
    let sides: Vec<Filament> = (0..4).map(|i| whole(&geometry, i)).collect();
    let self_sum: f64 = sides.iter().map(self_inductance).sum();
    let mut mutual_sum = 0.0;
    for i in 0..4 {
        for j in i + 1..4 {
            let m = mutual_inductance(&sides[i], &sides[j]).unwrap();
            // Adjacent sides are perpendicular; opposite sides antiparallel.
            if (j - i) % 2 == 1 {
                assert_eq!(m, 0.0);
            } else {
                assert!(m < 0.0);
            }
            mutual_sum += 2.0 * m;
        }
    }
    let resistance: f64 = (0..4).map(|i| dc_resistance(&geometry, i)).sum();

    let z = result.impedance_ohm[0][(0, 0)];
    assert_close(z.re, resistance, 1e-14, "loop resistance");
    assert_close(
        z.im / (TAU * frequency),
        self_sum + mutual_sum,
        1e-13,
        "loop L",
    );
    // The return path cancels part of the flux: 0 < L_loop < ΣLᵢ.
    assert!(self_sum + mutual_sum > 0.0 && mutual_sum < 0.0);
}

// ---------------------------------------------------------------------------
// Identities of the general solve
// ---------------------------------------------------------------------------

#[test]
fn schur_reduction_matches_the_textbook_mesh_solve() {
    let (geometry, ports, discretization) = coupled_structure();
    let system = MeshSystem::assemble(&geometry, &ports, &discretization).unwrap();
    // 41 filaments in 8 segments, plus the ring: more internal loops than
    // one panel of the blocked LU.
    assert_eq!(system.counts().internal_meshes, 41 - 8 + 1);
    for frequency in [1e3, 1e6, 1e9] {
        let z = system.impedance(frequency).unwrap();
        let reference = textbook_impedance(&system, frequency);
        let difference = max_relative_difference(&z, &reference);
        assert!(
            difference < 1e-10,
            "at {frequency} Hz the two solutions differ by {difference:e}"
        );
    }
}

#[test]
fn impedance_is_reciprocal_and_passive() {
    let (geometry, ports, discretization) = coupled_structure();
    let frequencies = [0.0, 1e4, 1e6, 1e8, 1e10];
    let result = solve(&geometry, &ports, &discretization, &frequencies).unwrap();
    for (k, z) in result.impedance_ohm.iter().enumerate() {
        let asymmetry = (z - z.transpose()).norm() / z.norm();
        assert!(asymmetry < 1e-12, "Z − Zᵀ = {asymmetry:e} at index {k}");

        // Passive: Re Z is positive definite. Inductive: so is Im Z for ω > 0.
        let resistance = result.resistance(k);
        let symmetric = (&resistance + resistance.transpose()) * 0.5;
        let eigenvalues = symmetric.symmetric_eigenvalues();
        assert!(eigenvalues.min() > 0.0, "Re Z eigenvalues {eigenvalues}");
        if let Some(inductance) = result.inductance(k) {
            let symmetric = (&inductance + inductance.transpose()) * 0.5;
            let eigenvalues = symmetric.symmetric_eigenvalues();
            assert!(eigenvalues.min() > 0.0, "Im Z/ω eigenvalues {eigenvalues}");
        }
    }
    // Ports on different conductors are coupled only magnetically.
    let dc = &result.impedance_ohm[0];
    assert_eq!(dc[(0, 1)], C64::ZERO);
    assert_eq!(dc[(0, 2)], C64::ZERO);
    assert!(result.impedance_ohm[3][(0, 1)].im.abs() > 0.0);
}

#[test]
fn floating_conductors_only_act_through_induced_currents() {
    let trace = [[0.0, 0.0, 0.0], [5e-3, 0.0, 0.0]];
    let alone = geometry(&trace, &[(0, 1, 0.2e-3, 0.1e-3)]);
    let single = Discretization::uniform(1, 1);
    let frequencies = [0.0, 1e9];
    let z_alone = solve(&alone, &[port(0, 1)], &single, &frequencies).unwrap();

    // An open single-filament bar has no loop to carry current: no effect
    // whatsoever, and no singular system either.
    let mut points = trace.to_vec();
    points.extend([[0.0, 0.5e-3, 0.0], [5e-3, 0.5e-3, 0.0]]);
    let with_bar = geometry(&points, &[(0, 1, 0.2e-3, 0.1e-3), (2, 3, 0.2e-3, 0.1e-3)]);
    let z_bar = solve(&with_bar, &[port(0, 1)], &single, &frequencies).unwrap();
    assert_eq!(z_bar.impedance_ohm, z_alone.impedance_ohm);

    // A closed ring next to the trace is a shorted secondary: invisible at DC,
    // and at high frequency its induced current opposes the flux (Lenz), so
    // the inductance seen at the port drops and the losses rise.
    let mut points = trace.to_vec();
    points.extend([
        [0.0, 0.4e-3, 0.0],
        [5e-3, 0.4e-3, 0.0],
        [5e-3, 2e-3, 0.0],
        [0.0, 2e-3, 0.0],
    ]);
    let with_ring = geometry(
        &points,
        &[
            (0, 1, 0.2e-3, 0.1e-3),
            (2, 3, 0.2e-3, 0.1e-3),
            (3, 4, 0.2e-3, 0.1e-3),
            (4, 5, 0.2e-3, 0.1e-3),
            (5, 2, 0.2e-3, 0.1e-3),
        ],
    );
    let z_ring = solve(&with_ring, &[port(0, 1)], &single, &frequencies).unwrap();
    assert_eq!(z_ring.provenance.counts.internal_meshes, 1);
    assert_eq!(z_ring.impedance_ohm[0], z_alone.impedance_ohm[0]);
    let (alone, ring) = (
        z_alone.impedance_ohm[1][(0, 0)],
        z_ring.impedance_ohm[1][(0, 0)],
    );
    assert!(ring.im < 0.95 * alone.im, "L: {} vs {}", ring.im, alone.im);
    assert!(ring.re > alone.re, "R: {} vs {}", ring.re, alone.re);

    // One shorted turn is a closed form too: Z = Z₁ − (jωM)² / Z₂.
    let sides: Vec<Filament> = (1..5).map(|i| whole(&with_ring, i)).collect();
    let primary = whole(&with_ring, 0);
    let w = TAU * frequencies[1];
    let mut ring_l = 0.0;
    for a in &sides {
        for b in &sides {
            ring_l += mutual_inductance(a, b).unwrap();
        }
    }
    let ring_r: f64 = (1..5).map(|i| dc_resistance(&with_ring, i)).sum();
    let coupling: f64 = sides
        .iter()
        .map(|s| mutual_inductance(&primary, s).unwrap())
        .sum();
    let jwm = C64::new(0.0, w * coupling);
    let expected = alone - jwm * jwm / C64::new(ring_r, w * ring_l);
    assert!(
        (ring - expected).norm() / expected.norm() < 1e-12,
        "{ring} vs {expected}"
    );
}

// ---------------------------------------------------------------------------
// Sweep API, errors, JSON
// ---------------------------------------------------------------------------

#[test]
fn sweep_preserves_order_and_equals_pointwise_evaluation() {
    let (geometry, ports, discretization) = coupled_structure();
    let system = MeshSystem::assemble(&geometry, &ports, &discretization).unwrap();
    let frequencies = [1e9, 0.0, 3e5, 1e9, 42.0];
    let result = system.sweep(&frequencies).unwrap();
    assert_eq!(result.frequencies_hz, frequencies);
    assert_eq!(result.ports, ports);
    for (z, &f) in result.impedance_ohm.iter().zip(&frequencies) {
        assert_eq!(z, &system.impedance(f).unwrap());
    }
    assert_eq!(result.impedance_ohm[0], result.impedance_ohm[3]);

    let empty = system.sweep(&[]).unwrap();
    assert!(empty.impedance_ohm.is_empty() && empty.frequencies_hz.is_empty());
}

/// `PerSegmentGraded` is the per-segment, per-axis generalisation of both
/// `PerSegment` (all ratios 1) and `Graded` (one shared ratio): in either
/// special case it must reproduce that discretization's impedance exactly.
#[test]
fn per_segment_graded_generalises_per_segment_and_graded() {
    let (geometry, ports, per_segment) = coupled_structure();
    let frequencies = [0.0, 1e6, 1e9];
    let Discretization::PerSegment(subdivisions) = &per_segment else {
        unreachable!("coupled_structure is per-segment")
    };
    let unit: Vec<AxisGrading> = subdivisions
        .iter()
        .copied()
        .map(AxisGrading::from)
        .collect();
    assert_eq!(
        solve(
            &geometry,
            &ports,
            &Discretization::PerSegmentGraded(unit),
            &frequencies
        )
        .unwrap()
        .impedance_ohm,
        solve(&geometry, &ports, &per_segment, &frequencies)
            .unwrap()
            .impedance_ohm,
    );

    let shared = vec![AxisGrading::new(3, 3, 2.0, 2.0); geometry.segment_count()];
    assert_eq!(
        solve(
            &geometry,
            &ports,
            &Discretization::PerSegmentGraded(shared),
            &frequencies
        )
        .unwrap()
        .impedance_ohm,
        solve(
            &geometry,
            &ports,
            &Discretization::graded(3, 3, 2.0),
            &frequencies
        )
        .unwrap()
        .impedance_ohm,
    );

    // Distinct ratios per axis are a different grid from either shared one.
    let mixed = vec![AxisGrading::new(3, 3, 2.0, 1.0); geometry.segment_count()];
    let mixed = solve(
        &geometry,
        &ports,
        &Discretization::PerSegmentGraded(mixed),
        &[1e9],
    )
    .unwrap();
    for ratio in [1.0, 2.0] {
        let shared = solve(
            &geometry,
            &ports,
            &Discretization::graded(3, 3, ratio),
            &[1e9],
        )
        .unwrap();
        assert_ne!(mixed.impedance_ohm, shared.impedance_ohm, "ratio {ratio}");
    }

    assert_eq!(
        solve(
            &geometry,
            &ports,
            &Discretization::PerSegmentGraded(vec![AxisGrading::from(Subdivision::SINGLE)]),
            &[1.0]
        ),
        Err(SolveError::Mesh(MeshError::SegmentCountMismatch {
            expected: geometry.segment_count(),
            got: 1
        }))
    );
    let mut bad = vec![AxisGrading::new(2, 2, 1.0, 1.0); geometry.segment_count()];
    bad[3].height_ratio = 0.5;
    assert!(matches!(
        solve(&geometry, &ports, &Discretization::PerSegmentGraded(bad), &[1.0]),
        Err(SolveError::InvalidGrading { reason }) if reason.contains("height")
    ));
}

#[test]
fn invalid_input_is_reported() {
    let geometry = geometry(
        &[[0.0, 0.0, 0.0], [1e-3, 0.0, 0.0], [2e-3, 0.0, 0.0]],
        &[(0, 1, 1e-4, 1e-4), (1, 2, 1e-4, 1e-4)],
    );
    let single = Discretization::uniform(1, 1);
    let ports = [port(0, 2)];

    for (index, bad) in [(1, -1.0), (1, f64::NAN), (1, f64::INFINITY)] {
        match solve(&geometry, &ports, &single, &[1.0, bad]) {
            Err(SolveError::InvalidFrequency { index: i, value }) => {
                assert_eq!(i, index);
                assert!(value.is_nan() || value == bad);
            }
            other => panic!("expected InvalidFrequency, got {other:?}"),
        }
    }
    assert!(matches!(
        solve(&geometry, &ports, &Discretization::uniform(2, 0), &[1.0]),
        Err(SolveError::Discretize { segment: 0, .. })
    ));
    assert_eq!(
        solve(
            &geometry,
            &ports,
            &Discretization::PerSegment(vec![Subdivision::SINGLE]),
            &[1.0]
        ),
        Err(SolveError::Mesh(MeshError::SegmentCountMismatch {
            expected: 2,
            got: 1
        }))
    );
    assert_eq!(
        solve(&geometry, &[], &single, &[1.0]),
        Err(SolveError::Mesh(MeshError::NoPorts))
    );
    assert_eq!(
        solve(&geometry, &[port(0, 3)], &single, &[1.0]),
        Err(SolveError::Mesh(MeshError::UnknownPortNode {
            port: 0,
            node: 3,
            node_count: 3
        }))
    );
    let message = solve(&geometry, &[port(1, 1)], &single, &[1.0])
        .unwrap_err()
        .to_string();
    assert!(message.contains("port 0"), "{message}");
}

#[test]
fn result_serializes_to_json_with_provenance() {
    let (geometry, ports, discretization) = coupled_structure();
    let frequencies = [0.0, 1e6, 1e9];
    let result = solve(&geometry, &ports, &discretization, &frequencies).unwrap();

    let json = serde_json::to_value(&result).unwrap();
    assert_eq!(json["schema_version"], 1);
    assert_eq!(
        json["provenance"]["fasterhenry_version"],
        fasterhenry::VERSION
    );
    let counts = &json["provenance"]["counts"];
    assert_eq!(counts["segments"], 8);
    assert_eq!(counts["nodes"], 11);
    assert_eq!(counts["ports"], 3);
    assert_eq!(counts["filaments"], 4 * 3 + 3 * 3 + 3 + 1 + 4 * 4);
    assert_eq!(
        counts["meshes"].as_u64().unwrap(),
        counts["internal_meshes"].as_u64().unwrap() + 3
    );
    for key in [
        "threads",
        "inductance_s",
        "assembly_s",
        "solve_s",
        "total_s",
    ] {
        assert!(json["provenance"]["timing"][key].is_number(), "{key}");
    }
    assert_eq!(json["frequencies_hz"], serde_json::json!([0.0, 1e6, 1e9]));
    assert_eq!(json["ports"][0]["name"], "A");
    assert_eq!(json["ports"][1]["positive"], 4);

    // impedance_ohm[k][i][j] = { re, im }, rows then columns.
    let matrices = json["impedance_ohm"].as_array().unwrap();
    assert_eq!(matrices.len(), 3);
    for (k, matrix) in matrices.iter().enumerate() {
        assert_eq!(matrix.as_array().unwrap().len(), 3);
        for i in 0..3 {
            assert_eq!(matrix[i].as_array().unwrap().len(), 3);
            for j in 0..3 {
                let z = result.impedance_ohm[k][(i, j)];
                assert_eq!(matrix[i][j]["re"].as_f64().unwrap(), z.re);
                assert_eq!(matrix[i][j]["im"].as_f64().unwrap(), z.im);
            }
        }
    }

    // Exact round trip through text.
    let text = serde_json::to_string_pretty(&result).unwrap();
    let back: SweepResult = serde_json::from_str(&text).unwrap();
    assert_eq!(back, result);

    // Without the timing block, a second run is identical bit for bit.
    let again = solve(&geometry, &ports, &discretization, &frequencies).unwrap();
    let (a, b) = (result.without_timing(), again.without_timing());
    assert_eq!(a, b);
    assert_eq!(
        serde_json::to_string(&a).unwrap(),
        serde_json::to_string(&b).unwrap()
    );
    assert!(serde_json::to_value(&a).unwrap()["provenance"]
        .get("timing")
        .is_none());

    // A matrix that is not square is rejected on the way in.
    let mut broken = json.clone();
    broken["impedance_ohm"][0][0].as_array_mut().unwrap().pop();
    assert!(serde_json::from_value::<SweepResult>(broken).is_err());
}

#[test]
fn filament_resistance_is_length_over_sigma_area() {
    let geometry = geometry(
        &[[0.0, 0.0, 0.0], [0.0, 0.0, 7e-3]],
        &[(0, 1, 0.3e-3, 0.2e-3)],
    );
    let system =
        MeshSystem::assemble(&geometry, &[port(0, 1)], &Discretization::uniform(3, 4)).unwrap();
    assert_eq!(system.filaments().len(), 12);
    for (filament, &r) in system.filaments().iter().zip(system.filament_resistances()) {
        assert_eq!(r, fasterhenry::filament_resistance(filament));
        assert_close(r, 7e-3 / (COPPER * 0.1e-3 * 0.05e-3), 1e-14, "R filament");
    }
}

// ---------------------------------------------------------------------------
// Iterative path: GMRES on the pFFT operator against the dense solve
// ---------------------------------------------------------------------------

/// Tolerance of the iterative path against the dense one (issue #43).
const ITERATIVE_TOLERANCE: f64 = 1e-4;

fn assert_iterative_matches_dense(
    what: &str,
    dense: &MeshSystem,
    iterative: &IterativeSystem,
    frequencies: &[f64],
) {
    for &frequency in frequencies {
        let expected = dense.impedance(frequency).unwrap();
        let solution = iterative.solve(frequency).unwrap();
        let difference = max_relative_difference(&solution.impedance, &expected);
        let iterations: Vec<usize> = solution.gmres.iter().map(|o| o.iterations).collect();
        println!("{what} at {frequency:e} Hz: difference {difference:e}, GMRES iterations {iterations:?}");
        assert!(
            difference < ITERATIVE_TOLERANCE,
            "{what} at {frequency} Hz: iterative and dense differ by {difference:e}"
        );
        for (port, outcome) in solution.gmres.iter().enumerate() {
            assert!(outcome.converged, "{what}, port {port}: {outcome:?}");
        }
    }
}

#[test]
fn iterative_path_matches_the_dense_path_on_the_coupled_structure() {
    let (geometry, ports, discretization) = coupled_structure();
    let dense = MeshSystem::assemble(&geometry, &ports, &discretization).unwrap();
    let frequencies = [0.0, 1e3, 1e6, 1e9, 1e10];
    let iterative = IterativeSystem::assemble(
        &geometry,
        &ports,
        &discretization,
        &IterativeParams::default(),
    )
    .unwrap();
    assert_eq!(iterative.counts(), dense.counts());
    assert_iterative_matches_dense("default grid", &dense, &iterative, &frequencies);

    // A fine grid puts most filament pairs on the FFT far field.
    let fine = IterativeParams {
        pfft: PfftParams {
            grid_spacing: GridSpacing::Fixed(0.1e-3),
            ..PfftParams::default()
        },
        ..IterativeParams::default()
    };
    let iterative = IterativeSystem::assemble(&geometry, &ports, &discretization, &fine).unwrap();
    let stats = iterative.operator_stats();
    let n = stats.filaments;
    assert!(
        stats.near_entries < n * n / 2,
        "{} of {} pairs are near: the far field is barely exercised",
        stats.near_entries,
        n * n
    );
    assert_iterative_matches_dense("0.1 mm grid", &dense, &iterative, &[1e6, 1e10]);
}

#[test]
fn iterative_dc_is_real_and_matches_the_dense_path() {
    let (geometry, ports, discretization) = coupled_structure();
    let dense = MeshSystem::assemble(&geometry, &ports, &discretization).unwrap();
    let iterative = IterativeSystem::assemble(
        &geometry,
        &ports,
        &discretization,
        &IterativeParams::default(),
    )
    .unwrap();
    let z = iterative.impedance(0.0).unwrap();
    assert!(z.iter().all(|e| e.im == 0.0), "imaginary part at DC: {z}");
    let expected = dense.impedance(0.0).unwrap();
    // No pFFT approximation enters at DC: only the GMRES tolerance.
    assert!(max_relative_difference(&z, &expected) < 1e-8);
    // Galvanically separate ports stay exactly uncoupled.
    assert_eq!(z[(0, 1)], C64::ZERO);
    assert_eq!(z[(0, 2)], C64::ZERO);
}

#[test]
fn iterative_path_handles_floating_conductors_without_ports() {
    let trace = [[0.0, 0.0, 0.0], [5e-3, 0.0, 0.0]];
    let single = Discretization::uniform(1, 1);
    let params = IterativeParams::default();

    // An open floating bar adds no loop at all: nothing to solve.
    let mut points = trace.to_vec();
    points.extend([[0.0, 0.5e-3, 0.0], [5e-3, 0.5e-3, 0.0]]);
    let with_bar = geometry(&points, &[(0, 1, 0.2e-3, 0.1e-3), (2, 3, 0.2e-3, 0.1e-3)]);
    let iterative = IterativeSystem::assemble(&with_bar, &[port(0, 1)], &single, &params).unwrap();
    assert_eq!(iterative.counts().internal_meshes, 0);
    let dense = MeshSystem::assemble(&with_bar, &[port(0, 1)], &single).unwrap();
    for frequency in [0.0, 1e9] {
        let solution = iterative.solve(frequency).unwrap();
        assert!(solution.gmres.is_empty());
        let difference =
            max_relative_difference(&solution.impedance, &dense.impedance(frequency).unwrap());
        assert!(difference < 1e-9, "{difference:e} at {frequency} Hz");
    }

    // A floating closed ring, finely cut, is internal loops only: eddy
    // currents, a never-singular Z_ee, and the dense answer.
    let mut points = trace.to_vec();
    points.extend([
        [0.0, 0.4e-3, 0.0],
        [5e-3, 0.4e-3, 0.0],
        [5e-3, 2e-3, 0.0],
        [0.0, 2e-3, 0.0],
    ]);
    let with_ring = geometry(
        &points,
        &[
            (0, 1, 0.2e-3, 0.1e-3),
            (2, 3, 0.2e-3, 0.1e-3),
            (3, 4, 0.2e-3, 0.1e-3),
            (4, 5, 0.2e-3, 0.1e-3),
            (5, 2, 0.2e-3, 0.1e-3),
        ],
    );
    let fine = Discretization::uniform(3, 2);
    let dense = MeshSystem::assemble(&with_ring, &[port(0, 1)], &fine).unwrap();
    let iterative = IterativeSystem::assemble(&with_ring, &[port(0, 1)], &fine, &params).unwrap();
    assert_eq!(iterative.counts().internal_meshes, 5 * 5 + 1);
    assert_iterative_matches_dense("trace and ring", &dense, &iterative, &[0.0, 1e6, 1e9]);
}

#[test]
fn iterative_sweep_is_deterministic_and_equals_pointwise_evaluation() {
    let (geometry, ports, discretization) = coupled_structure();
    let params = IterativeParams::default();
    let system = IterativeSystem::assemble(&geometry, &ports, &discretization, &params).unwrap();
    let frequencies = [1e9, 0.0, 1e9];
    let result = system.sweep(&frequencies).unwrap();
    assert_eq!(result.frequencies_hz, frequencies);
    assert_eq!(result.ports, ports);
    for (z, &f) in result.impedance_ohm.iter().zip(&frequencies) {
        assert_eq!(z, &system.impedance(f).unwrap());
    }
    assert_eq!(result.impedance_ohm[0], result.impedance_ohm[2]);
    // Reciprocity holds exactly: the result is symmetrized.
    for z in &result.impedance_ohm {
        assert_eq!(z, &z.transpose());
    }
    // A second, independently assembled system gives the same bits.
    let again = IterativeSystem::assemble(&geometry, &ports, &discretization, &params).unwrap();
    assert_eq!(
        again.sweep(&frequencies).unwrap().without_timing(),
        result.without_timing()
    );
}

/// The iterative path is a deterministic function of its input, whatever
/// the size of the thread pool it runs on (issue #44): GMRES has no random
/// or time-dependent input, the loop-basis products are indexed reductions
/// in a fixed order, and the pFFT convolution is a fixed sequence of
/// transforms. Nothing here is a tolerance on physics — it is the tolerance
/// on *repeatability*, and it is far inside the solver's own `1e-10`
/// stopping tolerance.
#[test]
fn iterative_impedance_does_not_depend_on_the_thread_count() {
    let (geometry, ports, discretization) = coupled_structure();
    let params = IterativeParams::default();
    let frequencies = [0.0, 1e6, 1e9];

    let run = |threads: usize| {
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .build()
            .unwrap();
        pool.install(|| {
            let system =
                IterativeSystem::assemble(&geometry, &ports, &discretization, &params).unwrap();
            let solutions: Vec<_> = frequencies
                .iter()
                .map(|&f| system.solve(f).unwrap())
                .collect();
            (
                system.sweep(&frequencies).unwrap().without_timing(),
                solutions,
            )
        })
    };

    let (single_sweep, single) = run(1);
    for threads in [2, 4, 8] {
        let (sweep, solutions) = run(threads);
        assert_eq!(
            sweep, single_sweep,
            "the sweep differs between 1 and {threads} threads"
        );
        for ((solution, reference), &frequency) in solutions.iter().zip(&single).zip(&frequencies) {
            let difference = max_relative_difference(&solution.impedance, &reference.impedance);
            println!(
                "{frequency:e} Hz on {threads} threads: difference {difference:e}, \
                 GMRES iterations {:?} vs {:?}",
                solution
                    .gmres
                    .iter()
                    .map(|o| o.iterations)
                    .collect::<Vec<_>>(),
                reference
                    .gmres
                    .iter()
                    .map(|o| o.iterations)
                    .collect::<Vec<_>>(),
            );
            assert!(
                difference < 1e-12,
                "Z({frequency:e} Hz) moved by {difference:e} between 1 and {threads} threads"
            );
            // Convergence itself must not depend on the thread count either.
            assert_eq!(solution.gmres, reference.gmres);
        }
    }
}

/// Repeating the same solve on the same system reproduces `Z(ω)` bit for
/// bit, so a second run of a deck can be diffed against the first.
#[test]
fn repeated_iterative_solves_are_bit_identical() {
    let (geometry, ports, discretization) = coupled_structure();
    let system = IterativeSystem::assemble(
        &geometry,
        &ports,
        &discretization,
        &IterativeParams::default(),
    )
    .unwrap();
    for frequency in [0.0, 1e6, 1e9] {
        let first = system.solve(frequency).unwrap();
        for _ in 0..3 {
            assert_eq!(system.solve(frequency).unwrap(), first);
        }
    }
}

/// Frequencies solved concurrently on one system, as a sweep does, give the
/// serial results bit for bit: no solve sees another's pFFT workspace.
#[test]
fn concurrent_iterative_solves_match_serial_ones() {
    let (geometry, ports, discretization) = coupled_structure();
    let system = IterativeSystem::assemble(
        &geometry,
        &ports,
        &discretization,
        &IterativeParams::default(),
    )
    .unwrap();
    let frequencies = [1e5, 1e6, 1e7, 1e8, 1e9, 3e9, 1e10, 2e10];
    let serial: Vec<_> = frequencies
        .iter()
        .map(|&f| system.impedance(f).unwrap())
        .collect();
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(4)
        .build()
        .unwrap();
    for _ in 0..3 {
        let swept = pool.install(|| system.sweep(&frequencies).unwrap());
        assert_eq!(swept.impedance_ohm, serial);
    }
}

// ---------------------------------------------------------------------------
// Choosing a path: the dense/iterative size threshold
// ---------------------------------------------------------------------------

#[test]
fn filament_count_predicts_what_assembly_produces() {
    let (geometry, ports, per_segment) = coupled_structure();
    let graded_per_segment = Discretization::PerSegmentGraded(vec![
        AxisGrading::new(3, 2, 1.5, 1.0);
        geometry.segment_count()
    ]);
    let cases = [
        per_segment,
        graded_per_segment,
        Discretization::uniform(3, 2),
        Discretization::graded(3, 2, 1.5),
        Discretization::skin_depth(1e9, 0.5, 2.0),
    ];
    for discretization in cases {
        let counted = discretization.filament_count(&geometry).unwrap();
        let assembled = MeshSystem::assemble(&geometry, &ports, &discretization)
            .unwrap()
            .counts()
            .filaments;
        assert_eq!(counted, assembled, "{discretization:?}");
    }
}

#[test]
fn filament_count_of_an_empty_geometry_is_zero() {
    let empty = geometry(&[], &[]);
    for discretization in [
        Discretization::uniform(3, 2),
        Discretization::graded(3, 2, 1.5),
        Discretization::uniform(usize::MAX, 2),
        Discretization::graded(usize::MAX, 2, 1.5),
    ] {
        assert_eq!(discretization.filament_count(&empty).unwrap(), 0);
    }
}

#[test]
fn filament_count_validates_grading_even_for_an_empty_geometry() {
    let empty = geometry(&[], &[]);
    assert!(matches!(
        Discretization::graded(usize::MAX, 2, 0.5).filament_count(&empty),
        Err(SolveError::InvalidGrading { .. })
    ));
}

#[test]
fn per_segment_graded_validates_every_grading_before_cutting() {
    let (geometry, ports, _) = coupled_structure();
    let mut list = vec![AxisGrading::new(1, 1, 1.0, 1.0); geometry.segment_count()];
    *list.last_mut().unwrap() = AxisGrading::new(2, 2, 0.0, 1.0);
    let bad = Discretization::PerSegmentGraded(list);
    assert!(matches!(
        bad.filament_count(&geometry),
        Err(SolveError::InvalidGrading { .. })
    ));
    assert!(matches!(
        MeshSystem::assemble(&geometry, &ports, &bad),
        Err(SolveError::InvalidGrading { .. })
    ));
}

#[test]
fn a_per_segment_discretization_of_the_wrong_length_is_reported_before_assembly() {
    let (geometry, _, _) = coupled_structure();
    let wrong = Discretization::PerSegment(vec![Subdivision::SINGLE; 3]);
    assert!(matches!(
        wrong.filament_count(&geometry),
        Err(SolveError::Mesh(MeshError::SegmentCountMismatch { .. }))
    ));
}

/// The threshold is the size at which `Auto` hands over, and the fixture
/// above — a few hundred filaments — is far below it, so the default path
/// for an ordinary problem is the dense one.
#[test]
fn auto_keeps_a_small_problem_on_the_dense_path() {
    let (geometry, _, discretization) = coupled_structure();
    let filaments = discretization.filament_count(&geometry).unwrap();
    assert!(filaments < DENSE_PATH_MAX_FILAMENTS);
    assert_eq!(SolverChoice::Auto.resolve(filaments), Solver::Dense);
    assert_eq!(
        SolverChoice::Auto.resolve(DENSE_PATH_MAX_FILAMENTS + 1),
        Solver::Iterative
    );
}

#[test]
fn iterative_errors_are_reported() {
    let (geometry, ports, discretization) = coupled_structure();
    let starved = IterativeParams {
        gmres: GmresParams {
            tolerance: 1e-12,
            restart: 2,
            max_iterations: 2,
        },
        ..IterativeParams::default()
    };
    let system = IterativeSystem::assemble(&geometry, &ports, &discretization, &starved).unwrap();
    match system.impedance(1e6) {
        Err(SolveError::NotConverged {
            frequency,
            port,
            iterations,
            relative_residual,
        }) => {
            assert_eq!(frequency, 1e6);
            assert_eq!(port, 0);
            assert_eq!(iterations, 2);
            assert!(relative_residual > 1e-12);
        }
        other => panic!("expected NotConverged, got {other:?}"),
    }
    assert_eq!(
        system.impedance(-1.0),
        Err(SolveError::InvalidFrequency {
            index: 0,
            value: -1.0
        })
    );
    assert!(matches!(
        system.sweep(&[1e3, f64::NAN]),
        Err(SolveError::InvalidFrequency { index: 1, .. })
    ));
    let bad = IterativeParams {
        pfft: PfftParams {
            interpolation_order: 0,
            ..PfftParams::default()
        },
        ..IterativeParams::default()
    };
    assert!(matches!(
        IterativeSystem::assemble(&geometry, &ports, &discretization, &bad),
        Err(SolveError::Pfft(_))
    ));
}

/// `Discretization` is `#[non_exhaustive]` at the enum level only, so code
/// outside the crate can still build every variant directly — the attribute
/// restricts exhaustive matching, not construction. If a variant ever gains
/// its own `#[non_exhaustive]`, this stops compiling.
#[test]
fn every_discretization_variant_is_constructible_downstream() {
    use fasterhenry::{Grading, SkinDepthGrading};

    let variants = [
        Discretization::Uniform(Subdivision::new(2, 3)),
        Discretization::PerSegment(vec![Subdivision::SINGLE]),
        Discretization::Graded(Grading::new(3, 3, 2.0)),
        Discretization::SkinDepth(SkinDepthGrading::new(1e6, 1.0, 2.0)),
        Discretization::PerSegmentGraded(vec![AxisGrading::new(3, 3, 2.0, 1.0)]),
    ];
    let geometry = geometry(&[[0.0, 0.0, 0.0], [1e-3, 0.0, 0.0]], &[(0, 1, 1e-4, 1e-4)]);
    for variant in &variants {
        assert!(
            variant.filament_count(&geometry).unwrap() >= 1,
            "{variant:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// The modal reduction of a multi-frequency sweep, and connected blocks (#509)
// ---------------------------------------------------------------------------

// The serpentine of the bench suite: an orthogonal (Manhattan) fixture whose
// x-directed and y-directed loops do not couple.
#[allow(dead_code)]
#[path = "../benches/support.rs"]
mod support;
use support::serpentine;

/// Relative Frobenius error accepted between the modal and the direct path.
const MODAL_TOLERANCE: f64 = 1e-11;

/// DC, DC-adjacent, through 1 THz: where the two paths are compared.
const MODAL_FREQUENCIES: [f64; 6] = [0.0, 1e-3, 1e3, 1e6, 1e9, 1e12];

/// A copper bar with a bundled cross-section, one port across it.
fn bundled_bar(discretization: Discretization) -> (Geometry, Vec<Port>, Discretization) {
    (
        geometry(
            &[[0.0, 0.0, 0.0], [10e-3, 0.0, 0.0]],
            &[(0, 1, 1e-3, 35e-6)],
        ),
        vec![port(0, 1)],
        discretization,
    )
}

/// A driven trace beside a floating, finely cut closed ring: eddy currents
/// in a conductor no port touches (the fixture of
/// `floating_conductors_only_act_through_induced_currents`).
fn trace_and_ring() -> (Geometry, Vec<Port>, Discretization) {
    let geometry = geometry(
        &[
            [0.0, 0.0, 0.0],
            [5e-3, 0.0, 0.0],
            [0.0, 0.4e-3, 0.0],
            [5e-3, 0.4e-3, 0.0],
            [5e-3, 2e-3, 0.0],
            [0.0, 2e-3, 0.0],
        ],
        &[
            (0, 1, 0.2e-3, 0.1e-3),
            (2, 3, 0.2e-3, 0.1e-3),
            (3, 4, 0.2e-3, 0.1e-3),
            (4, 5, 0.2e-3, 0.1e-3),
            (5, 2, 0.2e-3, 0.1e-3),
        ],
    );
    (geometry, vec![port(0, 1)], Discretization::uniform(3, 2))
}

/// Two bundled bars at a right angle, sharing a node and nothing else: an
/// `L` with no closed conductor loop.
fn bent_bars() -> (Geometry, Vec<Port>, Discretization) {
    (
        geometry(
            &[[0.0, 0.0, 0.0], [2e-3, 0.0, 0.0], [2e-3, 2e-3, 0.0]],
            &[(0, 1, 0.1e-3, 0.1e-3), (1, 2, 0.1e-3, 0.1e-3)],
        ),
        vec![port(0, 2)],
        Discretization::uniform(3, 3),
    )
}

/// The five fixture types of the acceptance criteria, by name.
fn modal_fixtures() -> Vec<(String, Geometry, Vec<Port>, Discretization)> {
    let (geometry, ports, discretization) = coupled_structure();
    let (serpentine_geometry, serpentine_port) = serpentine(12);
    vec![
        (
            "single-port bar",
            bundled_bar(Discretization::uniform(5, 3)),
        ),
        (
            "multi-port coupled structure",
            (geometry, ports, discretization),
        ),
        ("graded bar", bundled_bar(Discretization::graded(6, 4, 2.0))),
        (
            "skin-depth-graded bar",
            bundled_bar(Discretization::skin_depth(1e9, 0.5, 2.0)),
        ),
        ("floating eddy ring", trace_and_ring()),
        (
            "serpentine",
            (
                serpentine_geometry,
                vec![serpentine_port],
                Discretization::uniform(2, 2),
            ),
        ),
    ]
    .into_iter()
    .map(|(what, fixture)| (what.to_owned(), fixture.0, fixture.1, fixture.2))
    .collect()
}

#[test]
fn modal_reduction_matches_the_direct_path_at_every_frequency() {
    for (what, geometry, ports, discretization) in modal_fixtures() {
        let system = MeshSystem::assemble(&geometry, &ports, &discretization).unwrap();
        assert!(system.counts().internal_meshes > 0, "{what}");
        let reduced = system.reduce().expect(what.as_str());
        let mut worst = 0.0f64;
        for frequency in MODAL_FREQUENCIES {
            let direct = system.impedance(frequency).unwrap();
            let modal = reduced.impedance(frequency).unwrap();
            if frequency == 0.0 {
                // Zero frequency takes the real path through either handle.
                assert_eq!(modal, direct, "{what} at DC");
                assert!(modal.iter().all(|z| z.im == 0.0), "{what} at DC");
                continue;
            }
            let difference = max_relative_difference(&modal, &direct);
            worst = worst.max(difference);
            assert!(
                difference <= MODAL_TOLERANCE,
                "{what} at {frequency:e} Hz: {difference:e}"
            );
            // Reciprocal, and passive: Re Z positive definite.
            let asymmetry = (&modal - modal.transpose()).norm() / modal.norm();
            assert!(
                asymmetry < 1e-12,
                "{what} at {frequency:e} Hz: {asymmetry:e}"
            );
            let re = DMatrix::from_fn(modal.nrows(), modal.ncols(), |i, j| modal[(i, j)].re);
            let symmetric = (&re + re.transpose()) * 0.5;
            let eigenvalues = symmetric.symmetric_eigenvalues();
            assert!(
                eigenvalues.min() > 0.0,
                "{what} at {frequency:e} Hz: {eigenvalues}"
            );
        }
        println!(
            "{what}: {} internal loops, {} blocks, worst relative error {worst:e}",
            system.counts().internal_meshes,
            system.internal_loop_components()
        );
    }
}

#[test]
fn modal_currents_beside_a_floating_ring_match_direct() {
    let (geometry, ports, discretization) = trace_and_ring();
    let system = MeshSystem::assemble(&geometry, &ports, &discretization).unwrap();
    common::modal_currents::assert_modal_currents_match(
        "floating ring",
        &system,
        ports.len(),
        &MODAL_FREQUENCIES,
    );
}

#[test]
fn dense_graded_bar_sweep_matches_direct_between_decades() {
    let (geometry, ports, discretization) = bundled_bar(Discretization::skin_depth(1e9, 0.5, 2.0));
    let system = MeshSystem::assemble(&geometry, &ports, &discretization).unwrap();
    let frequencies: Vec<_> = (0..=300)
        .map(|k| 10f64.powf(-3.0 + f64::from(k) / 20.0))
        .collect();
    let automatic = system.sweep(&frequencies).unwrap();
    let direct = system.sweep_direct(&frequencies).unwrap();
    let (frequency, worst) = frequencies
        .iter()
        .zip(automatic.impedance_ohm.iter().zip(&direct.impedance_ohm))
        .map(|(&f, (a, b))| (f, max_relative_difference(a, b)))
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .unwrap();
    println!("graded bar, 301 points: worst {worst:e} at {frequency:e} Hz");
    assert!(worst <= MODAL_TOLERANCE, "{frequency:e} Hz: {worst:e}");
}

#[test]
fn modal_sweep_equals_its_pointwise_evaluation_and_keeps_the_list() {
    let (geometry, ports, discretization) = coupled_structure();
    let system = MeshSystem::assemble(&geometry, &ports, &discretization).unwrap();
    let reduced = system.reduce().unwrap();
    let frequencies = [1e12, 1e-3, 0.0, 42.0, 1e9, 1e12, 0.0];
    let result = reduced.sweep(&frequencies).unwrap();
    assert_eq!(result.frequencies_hz, frequencies);
    assert_eq!(result.ports, ports);
    for (z, &f) in result.impedance_ohm.iter().zip(&frequencies) {
        assert_eq!(z, &reduced.impedance(f).unwrap());
    }
    // Duplicate points are bit for bit equal, and DC exactly real.
    assert_eq!(result.impedance_ohm[0], result.impedance_ohm[5]);
    assert_eq!(result.impedance_ohm[2], result.impedance_ohm[6]);
    assert_eq!(result.impedance_ohm[2][(1, 2)].im, 0.0);
    let empty = reduced.sweep(&[]).unwrap();
    assert!(empty.impedance_ohm.is_empty());
    assert!(matches!(
        reduced.sweep(&[1e9, 0.0, -1.0]),
        Err(SolveError::InvalidFrequency {
            index: 2,
            value: -1.0
        })
    ));
    assert!(matches!(
        system.sweep(&[
            1e9,
            0.0,
            f64::NAN,
            1e9,
            1e9,
            1e9,
            1e9,
            1e9,
            1e9,
            1e9,
            1e9,
            1e9,
            1e9,
            1e9,
            1e9,
            1e9,
            1e9,
            1e9
        ]),
        Err(SolveError::InvalidFrequency { index: 2, .. })
    ));
}

/// Above the crossover the automatic sweep *is* the modal sweep (bit for
/// bit: the same reduction, the same evaluation), below it the direct one;
/// the direct sweep is the pointwise direct solve whatever the list.
#[test]
fn the_automatic_sweep_switches_paths_at_the_crossover() {
    use fasterhenry::MODAL_CROSSOVER_FREQUENCIES;
    const _: () = assert!(MODAL_CROSSOVER_FREQUENCIES >= 2);
    let (geometry, ports, discretization) = coupled_structure();
    let system = MeshSystem::assemble(&geometry, &ports, &discretization).unwrap();

    let long = vec![1e9; MODAL_CROSSOVER_FREQUENCIES];
    let mut mixed = vec![1e6; MODAL_CROSSOVER_FREQUENCIES - 1];
    mixed.push(1e9);
    for list in [&long, &mixed] {
        assert!(system.reduce_for(list).is_some());
        let automatic = system.sweep(list).unwrap().without_timing();
        assert_eq!(
            automatic,
            system
                .reduce()
                .unwrap()
                .sweep(list)
                .unwrap()
                .without_timing(),
            "the automatic sweep did not take the modal path"
        );
    }

    let mut short = vec![1e9; MODAL_CROSSOVER_FREQUENCIES - 1];
    short.push(0.0);
    short.insert(0, 0.0);
    assert!(
        system.reduce_for(&short).is_none(),
        "zero frequencies do not count"
    );
    let below = system.sweep(&short).unwrap();
    assert_eq!(below.frequencies_hz, short);
    for (z, &f) in below.impedance_ohm.iter().zip(&short) {
        assert_eq!(
            z,
            &system.impedance(f).unwrap(),
            "the sweep left the direct path"
        );
    }
    assert!(system
        .reduce_for(&[0.0; 4 * MODAL_CROSSOVER_FREQUENCIES])
        .is_none());
    assert!(system.reduce_for(&[]).is_none());

    // The direct sweep is the reference at any length, and differs from the
    // modal one in the last bits only.
    let direct = system.sweep_direct(&long).unwrap().without_timing();
    for (z, &f) in direct.impedance_ohm.iter().zip(&long) {
        assert_eq!(z, &system.impedance(f).unwrap());
    }
    let modal = system.reduce().unwrap().sweep(&long).unwrap();
    for (a, b) in modal.impedance_ohm.iter().zip(&direct.impedance_ohm) {
        assert!(max_relative_difference(a, b) <= MODAL_TOLERANCE);
    }
}

#[test]
fn a_system_without_internal_loops_reduces_to_nothing() {
    let geometry = geometry(
        &[[0.0, 0.0, 0.0], [10e-3, 0.0, 0.0]],
        &[(0, 1, 1e-3, 35e-6)],
    );
    let ports = vec![port(0, 1)];
    let system = MeshSystem::assemble(&geometry, &ports, &Discretization::uniform(1, 1)).unwrap();
    assert_eq!(system.counts().internal_meshes, 0);
    assert_eq!(system.internal_loop_components(), 0);
    let reduced = system.reduce().unwrap();
    let frequencies = [0.0, 1e6, 1e9];
    let result = reduced.sweep(&frequencies).unwrap();
    for (z, &f) in result.impedance_ohm.iter().zip(&frequencies) {
        assert_eq!(z, &system.impedance(f).unwrap());
    }
    assert!(system.reduce_for(&frequencies.repeat(10)).is_none());
    assert!(matches!(
        reduced.impedance(f64::MAX),
        Err(SolveError::Singular { .. })
    ));
}

#[test]
fn orthogonal_loops_form_blocks_and_coupled_loops_do_not() {
    // The serpentine's bars and jogs are perpendicular: two blocks.
    let (geometry, serpentine_port) = serpentine(20);
    let ports = vec![serpentine_port];
    let system = MeshSystem::assemble(&geometry, &ports, &Discretization::uniform(2, 2)).unwrap();
    assert_eq!(system.counts().internal_meshes, 20 * 2 * 3);
    assert_eq!(system.internal_loop_components(), 2);

    // The bent bars share a node only: still two blocks.
    let (geometry, ports, discretization) = bent_bars();
    let bent = MeshSystem::assemble(&geometry, &ports, &discretization).unwrap();
    assert_eq!(bent.internal_loop_components(), 2);

    // A conductor loop runs through bars in both directions and couples
    // every loop to every other; and a floating ring is magnetically coupled
    // to the driven trace's bundle loops.
    let (geometry, ports, discretization) = coupled_structure();
    let coupled = MeshSystem::assemble(&geometry, &ports, &discretization).unwrap();
    assert_eq!(coupled.internal_loop_components(), 1);
    let (geometry, ports, discretization) = trace_and_ring();
    let ring = MeshSystem::assemble(&geometry, &ports, &discretization).unwrap();
    assert_eq!(ring.internal_loop_components(), 1);
}

/// Blockwise against the monolithic textbook solve: the two-block serpentine
/// through the blockwise direct path and through the blockwise modal
/// reduction, both against the full mesh equations solved in one piece.
#[test]
fn blockwise_solves_match_the_monolithic_textbook_solve() {
    let (geometry, serpentine_port) = serpentine(20);
    let ports = vec![serpentine_port];
    let system = MeshSystem::assemble(&geometry, &ports, &Discretization::uniform(2, 2)).unwrap();
    assert_eq!(system.internal_loop_components(), 2);
    let reduced = system.reduce().unwrap();
    for frequency in [1e3, 1e6, 1e9, 1e12] {
        let reference = textbook_impedance(&system, frequency);
        let direct = system.impedance(frequency).unwrap();
        let modal = reduced.impedance(frequency).unwrap();
        let (a, b) = (
            max_relative_difference(&direct, &reference),
            max_relative_difference(&modal, &reference),
        );
        println!("{frequency:e} Hz: blockwise direct {a:e}, blockwise modal {b:e} vs monolithic");
        assert!(a <= MODAL_TOLERANCE, "{a:e} at {frequency:e} Hz");
        assert!(b <= MODAL_TOLERANCE, "{b:e} at {frequency:e} Hz");
    }
}

/// The reduction and its evaluation are the same computation whatever the
/// thread pool they run on: blocks, columns and frequencies are split across
/// threads but every sum keeps its order.
#[test]
fn modal_sweep_does_not_depend_on_the_thread_count() {
    use fasterhenry::MODAL_CROSSOVER_FREQUENCIES;
    let (geometry, serpentine_port) = serpentine(20);
    let ports = vec![serpentine_port];
    let discretization = Discretization::uniform(2, 2);
    let mut frequencies = [1e-3, 1e6, 1e9, 1e12].repeat(6);
    frequencies.push(0.0);
    assert!(frequencies.len() > MODAL_CROSSOVER_FREQUENCIES);

    let run = |threads: usize| {
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .build()
            .unwrap();
        pool.install(|| {
            let system = MeshSystem::assemble(&geometry, &ports, &discretization).unwrap();
            (
                system.sweep(&frequencies).unwrap().without_timing(),
                system
                    .reduce()
                    .unwrap()
                    .sweep(&frequencies)
                    .unwrap()
                    .without_timing(),
            )
        })
    };
    let (single_sweep, single_modal) = run(1);
    for threads in [2, 4] {
        let (sweep, modal) = run(threads);
        assert_eq!(
            sweep, single_sweep,
            "the sweep differs between 1 and {threads} threads"
        );
        assert_eq!(
            modal, single_modal,
            "the modal sweep differs between 1 and {threads} threads"
        );
    }
}
