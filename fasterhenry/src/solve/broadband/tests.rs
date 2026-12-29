use super::*;
use crate::geometry::{Geometry, Node, SegmentDef};
use crate::mesh::Port;
use crate::solve::Discretization;
use nalgebra::SymmetricEigen;

const COPPER: f64 = 5.8e7;

/// The bound the module documentation states on the scaled eigenvalues.
const PSD_ROUNDING: f64 = 1e-9;

/// Two ports: a Manhattan chain (two blocks: x and y bundles) and a bar
/// beside it.
fn two_port() -> MeshSystem {
    let (g, ports) = two_port_geometry();
    MeshSystem::assemble(&g, &ports, &Discretization::uniform(4, 3)).unwrap()
}

/// The geometry and ports of [`two_port`].
pub(super) fn two_port_geometry() -> (Geometry, [Port; 2]) {
    let mut g = Geometry::new();
    let mut add = |x: f64, y: f64| g.add_node(Node::new(x, y, 0.0)).unwrap();
    let nodes = [
        add(0.0, 0.0),
        add(2e-3, 0.0),
        add(2e-3, 3e-4),
        add(0.0, 3e-4),
        add(0.0, -4e-4),
        add(2e-3, -4e-4),
    ];
    for (a, b) in [(0, 1), (1, 2), (2, 3), (4, 5)] {
        g.add_segment(SegmentDef::new(nodes[a], nodes[b], 1e-4, 35e-6, COPPER))
            .unwrap();
    }
    let ports = [Port::new(nodes[0], nodes[3]), Port::new(nodes[4], nodes[5])];
    (g, ports)
}

fn error_at(system: &MeshSystem, circuit: &ModeCircuit, frequency: f64) -> f64 {
    let z = system.impedance(frequency).unwrap();
    Sample { frequency, z }.error(circuit)
}

fn smallest_scaled_eigenvalue(m: &DMatrix<f64>) -> f64 {
    let d: Vec<f64> = m
        .diagonal()
        .iter()
        .map(|&v| if v > 0.0 { v.sqrt().recip() } else { 1.0 })
        .collect();
    let scaled = DMatrix::from_fn(m.nrows(), m.ncols(), |i, j| d[i] * m[(i, j)] * d[j]);
    SymmetricEigen::new(scaled).eigenvalues.min()
}

pub(super) fn assert_passive(circuit: &ModeCircuit) {
    for (name, matrix) in [
        ("R", circuit.resistance_matrix()),
        ("L", circuit.inductance_matrix()),
    ] {
        let smallest = smallest_scaled_eigenvalue(&matrix);
        assert!(smallest >= -PSD_ROUNDING, "{name}: {smallest:e}");
    }
}

#[test]
fn every_mode_reproduces_the_direct_impedance() {
    let system = two_port();
    let circuit = system.reduce().unwrap().mode_circuit().unwrap();
    assert_eq!(
        circuit.time_constants().len(),
        system.counts().internal_meshes
    );
    let mut frequencies = vec![0.0];
    frequencies.extend((0..13).map(|i| 1e3 * 10f64.powf(0.53 * f64::from(i))));
    for f in frequencies {
        let error = error_at(&system, &circuit, f);
        assert!(error <= 1e-9, "{f:e} Hz: {error:e}");
    }
    assert_passive(&circuit);
    let kept = system.broadband_circuit(0.0, 1e9, 0.0).unwrap();
    assert_eq!(kept.circuit.time_constants().len(), kept.total_modes);
    assert!(kept.max_error <= BROADBAND_ROUNDING_FLOOR);
}

#[test]
fn a_cut_circuit_stays_within_the_request_between_its_samples() {
    let system = two_port();
    for (fmin, fmax, tolerance) in [(0.0, 1e8, 1e-3), (1e5, 1e9, 1e-2), (1e6, 1e9, 1e-5)] {
        let built = system.broadband_circuit(fmin, fmax, tolerance).unwrap();
        let kept = built.circuit.time_constants().len();
        assert!(
            kept < built.total_modes,
            "nothing left out at {tolerance:e}"
        );
        assert!(built.max_error <= tolerance);
        let low = fmin.max(1.0);
        // Irrational steps: none of these chose a mode.
        for i in 0..97 {
            let f = low * (fmax / low).powf((f64::from(i) + 0.618) / 97.0);
            let error = error_at(&system, &built.circuit, f);
            assert!(error <= tolerance * 1.001, "{f:e} Hz: {error:e}");
        }
        assert_passive(&built.circuit);
        // DC is exact however many modes are out.
        assert!(error_at(&system, &built.circuit, 0.0) <= 1e-9);
    }
}

/// Negative control: one frequency's `R + jωL`, the circuit without modes
/// that the single-frequency SPICE stamp is, fails the same measure.
#[test]
fn a_single_frequency_stamp_fails_the_band() {
    let system = two_port();
    let f = 1e9;
    let z = system.impedance(f).unwrap();
    let stamp = ModeCircuit {
        port_resistance: z.map(|v| v.re),
        port_inductance: z.map(|v| v.im / (TAU * f)),
        time_constants: Vec::new(),
        coupling_resistance: DMatrix::zeros(0, 2),
        coupling_inductance: DMatrix::zeros(0, 2),
    };
    assert!(error_at(&system, &stamp, f) <= 1e-12);
    assert!(error_at(&system, &stamp, 1e5) > 1e-2);
}

#[test]
fn a_mode_without_inductance_has_no_coupling_inductance() {
    let system = two_port();
    let mut reduction = system.reduce().unwrap();
    let total = Modes::of(&reduction).time_constants.len();
    // A rounding-level and an exactly zero time constant in one block.
    reduction.blocks[0].reduction.set_eigenvalue(0, 0.0);
    reduction.blocks[0].reduction.set_eigenvalue(1, 1e-30);
    let circuit = reduction.mode_circuit().unwrap();
    assert_eq!(circuit.time_constants().len(), total);
    for i in [0, 1] {
        assert_eq!(circuit.time_constants()[i], 0.0);
        assert!(circuit
            .coupling_inductance()
            .row(i)
            .iter()
            .all(|&w| w == 0.0));
    }
    assert!(circuit
        .impedance(1e9)
        .iter()
        .all(|z| z.re.is_finite() && z.im.is_finite()));
}

#[test]
fn bad_requests_and_rejected_reductions_are_errors() {
    let mut system = two_port();
    for (fmin, fmax) in [(-1.0, 1.0), (2.0, 1.0), (0.0, 0.0), (0.0, f64::INFINITY)] {
        assert!(matches!(
            system.broadband_circuit(fmin, fmax, 1e-3),
            Err(BroadbandError::InvalidBand(..))
        ));
    }
    assert!(matches!(
        system.broadband_circuit(0.0, 1e9, f64::NAN),
        Err(BroadbandError::InvalidTolerance(_))
    ));
    system.r_ee[(0, 0)] = -1.0;
    assert!(matches!(
        system.broadband_circuit(0.0, 1e9, 1e-3),
        Err(BroadbandError::NoReduction)
    ));
}
