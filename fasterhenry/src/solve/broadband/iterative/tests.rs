use super::super::tests::{assert_passive, two_port_geometry};
use super::*;
use crate::geometry::{Geometry, Node, SegmentDef};
use crate::gmres::GmresParams;
use crate::mesh::Port;
use crate::solve::Discretization;
use crate::IterativeParams;

fn two_port(params: &IterativeParams) -> IterativeSystem {
    let (g, ports) = two_port_geometry();
    IterativeSystem::assemble(&g, &ports, &Discretization::uniform(4, 3), params).unwrap()
}

fn error_at(system: &IterativeSystem, circuit: &ModeCircuit, frequency: f64) -> f64 {
    let z = system.impedance(frequency).unwrap();
    Sample { frequency, z }.error(circuit)
}

fn assert_symmetric_and_finite(circuit: &ModeCircuit) {
    for matrix in [circuit.resistance_matrix(), circuit.inductance_matrix()] {
        assert!(matrix.iter().all(|v| v.is_finite()));
        assert!(matrix.diagonal().iter().all(|&v| v >= 0.0));
        assert_eq!(matrix, matrix.transpose());
    }
}

/// 97 frequencies the reduction never sees, and DC for a band from it.
fn assert_within(
    system: &IterativeSystem,
    built: &BroadbandCircuit,
    (fmin, fmax): (f64, f64),
    bound: f64,
) {
    let low = fmin.max(1.0);
    let mut frequencies: Vec<f64> = (0..97)
        .map(|i| low * (fmax / low).powf((f64::from(i) + 0.618) / 97.0))
        .collect();
    if fmin == 0.0 {
        frequencies.push(0.0);
    }
    for f in frequencies {
        let error = error_at(system, &built.circuit, f);
        assert!(error <= 1.001 * bound, "{f:e} Hz: {error:e}");
    }
}

#[test]
fn the_circuit_meets_the_request_between_its_samples_and_is_passive() {
    let system = two_port(&IterativeParams::default());
    for (fmin, fmax, tolerance) in [(0.0, 1e8, 1e-3), (1e6, 1e9, 1e-5)] {
        let built = system.broadband_circuit(fmin, fmax, tolerance).unwrap();
        assert_eq!(built.band_hz, (fmin, fmax));
        assert_eq!(built.tolerance, tolerance);
        assert!(built.max_error.is_finite() && built.max_error <= tolerance);
        let kept = built.circuit.time_constants().len();
        assert!(kept <= built.total_modes);
        // A reduction, not the whole system.
        assert!(built.total_modes < system.counts().internal_meshes);
        assert_within(&system, &built, (fmin, fmax), tolerance);
        assert_symmetric_and_finite(&built.circuit);
        assert_passive(&built.circuit);
    }
}

#[test]
fn zero_and_sub_floor_tolerances_meet_the_floor() {
    let system = two_port(&IterativeParams::default());
    for tolerance in [0.0, 1e-13] {
        let built = system.broadband_circuit(0.0, 1e9, tolerance).unwrap();
        assert_eq!(built.tolerance, tolerance);
        assert!(built.max_error <= BROADBAND_ROUNDING_FLOOR);
        if tolerance == 0.0 {
            assert_eq!(built.circuit.time_constants().len(), built.total_modes);
        }
        assert_within(&system, &built, (0.0, 1e9), BROADBAND_ROUNDING_FLOOR);
        assert_symmetric_and_finite(&built.circuit);
        assert_passive(&built.circuit);
    }
}

#[test]
fn a_single_frequency_band_is_met() {
    let system = two_port(&IterativeParams::default());
    let built = system.broadband_circuit(1e7, 1e7, 1e-4).unwrap();
    assert!(error_at(&system, &built.circuit, 1e7) <= 1e-4);
}

#[test]
fn an_unmet_tolerance_is_an_error() {
    let system = two_port(&IterativeParams::default());
    // Too small a basis, and solves too loose for the request.
    let small = build(&system, (0.0, 1e9), 1e-5, 2, |f| system.impedance(f));
    let loose = two_port(&IterativeParams {
        gmres: GmresParams {
            tolerance: 1e-2,
            ..GmresParams::default()
        },
        ..IterativeParams::default()
    });
    for result in [small, loose.broadband_circuit(0.0, 1e9, 0.0)] {
        assert!(
            matches!(
                result,
                Err(BroadbandError::ToleranceNotMet { measured, .. }) if measured > 1e-5
            ),
            "{result:?}"
        );
    }
}

#[test]
fn a_failed_solve_in_either_phase_is_an_error() {
    let capped = two_port(&IterativeParams {
        gmres: GmresParams {
            max_iterations: 1,
            ..GmresParams::default()
        },
        ..IterativeParams::default()
    });
    assert!(matches!(
        capped.broadband_circuit(0.0, 1e9, 1e-3),
        Err(BroadbandError::Solve(SolveError::NotConverged { .. }))
    ));
    // The reduction converges; the qualification's reference solve does not.
    let system = two_port(&IterativeParams::default());
    let result = build(&system, (0.0, 1e9), 1e-3, 44, |f| capped.impedance(f));
    assert!(matches!(
        result,
        Err(BroadbandError::Solve(SolveError::NotConverged { .. }))
    ));
}

#[test]
fn bad_requests_are_errors() {
    let system = two_port(&IterativeParams::default());
    for (fmin, fmax) in [(-1.0, 1.0), (2.0, 1.0), (0.0, 0.0), (0.0, f64::INFINITY)] {
        assert!(matches!(
            system.broadband_circuit(fmin, fmax, 1e-3),
            Err(BroadbandError::InvalidBand(..))
        ));
    }
    for tolerance in [-1.0, f64::NAN, f64::INFINITY] {
        assert!(matches!(
            system.broadband_circuit(0.0, 1e9, tolerance),
            Err(BroadbandError::InvalidTolerance(_))
        ));
    }
}

#[test]
fn a_system_without_internal_loops_is_its_port_terms() {
    let (g, ports) = two_port_geometry();
    let system = IterativeSystem::assemble(
        &g,
        &ports,
        &Discretization::uniform(1, 1),
        &IterativeParams::default(),
    )
    .unwrap();
    assert_eq!(system.counts().internal_meshes, 0);
    let built = system.broadband_circuit(0.0, 1e9, 1e-6).unwrap();
    assert_eq!(built.total_modes, 0);
    assert_within(&system, &built, (0.0, 1e9), 1e-6);
}

#[test]
fn an_indefinite_circuit_is_rejected() {
    // A coupling stronger than the two inductances allow.
    let circuit = ModeCircuit {
        port_resistance: DMatrix::identity(1, 1),
        port_inductance: DMatrix::identity(1, 1),
        time_constants: vec![1.0],
        coupling_resistance: DMatrix::zeros(1, 1),
        coupling_inductance: DMatrix::from_element(1, 1, 2.0),
    };
    assert!(matches!(
        check_passive(&circuit),
        Err(BroadbandError::NotPassive {
            matrix: "inductance",
            ..
        })
    ));
}

/// Two nearly coincident bars, the second turned: the pFFT operator gives the
/// first port a negative self inductance.
fn overlapping_bars(second_port: bool) -> IterativeSystem {
    let mut g = Geometry::new();
    let (y, z) = (9.171732125782492e-6, 3.2101062436738713e-6);
    let nodes = [(0.0, 0.0, 0.0), (1e-3, 0.0, 0.0), (0.0, y, z), (1e-3, y, z)]
        .map(|(x, y, z)| g.add_node(Node::new(x, y, z)).unwrap());
    let bar = |a: usize, b: usize| SegmentDef::new(nodes[a], nodes[b], 1e-4, 3.5e-5, 5.8e7);
    g.add_segment(bar(0, 1)).unwrap();
    let angle = 1e-4_f64;
    let turned = bar(2, 3).with_width_dir([0.0, angle.cos(), angle.sin()]);
    g.add_segment(turned).unwrap();
    g.add_tie(nodes[1], nodes[3]).unwrap();
    let mut ports = vec![Port::new(nodes[0], nodes[2])];
    if second_port {
        ports.push(Port::new(nodes[0], nodes[1]));
    }
    IterativeSystem::assemble(
        &g,
        &ports,
        &Discretization::uniform(1, 1),
        &IterativeParams::default(),
    )
    .unwrap()
}

#[test]
fn a_negative_self_inductance_is_an_error() {
    for second_port in [false, true] {
        let result = overlapping_bars(second_port).broadband_circuit(1.0, 1.0, 1e-5);
        assert!(
            matches!(
                result,
                Err(BroadbandError::InvalidDiagonal {
                    matrix: "inductance",
                    index: 0,
                    value,
                }) if value < 0.0
            ),
            "{result:?}"
        );
    }
}

#[test]
fn a_negative_diagonal_is_not_passive_at_any_magnitude() {
    let circuit = ModeCircuit {
        port_resistance: DMatrix::identity(1, 1),
        port_inductance: DMatrix::from_element(1, 1, -5e-12),
        time_constants: Vec::new(),
        coupling_resistance: DMatrix::zeros(0, 1),
        coupling_inductance: DMatrix::zeros(0, 1),
    };
    assert!(matches!(
        check_passive(&circuit),
        Err(BroadbandError::InvalidDiagonal { .. })
    ));
}

#[test]
fn a_band_whose_lower_sampling_edge_underflows_is_met() {
    let system = two_port(&IterativeParams::default());
    for (fmin, fmax) in [(0.0, 1e-315), (0.0, 1e-300), (1e-320, 1e-315)] {
        let built = system.broadband_circuit(fmin, fmax, 1e-5).unwrap();
        assert!(built.max_error <= 1e-5);
        assert_symmetric_and_finite(&built.circuit);
    }
    assert!(shifts(0.0, 1e-315).iter().all(|s| s.is_finite()));
}
