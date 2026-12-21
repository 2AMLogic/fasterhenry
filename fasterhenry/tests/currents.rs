//! Validation of the filament-current output ([`fasterhenry::currents`]).
//!
//! Oracles: a straight bar at DC carries a uniform `|J| = I/A`; at high
//! frequency a wide slab follows the textbook profile
//! `J(z) = I·k·cosh(kz) / (2w·sinh(kt/2))`, `k = (1+j)/δ` (the same slab
//! model `skin_effect_validation.rs` uses for the impedance); the dissipated
//! power matches the power delivered at the ports; and the dense and
//! matrix-free paths agree.

use num_complex::Complex;

use fasterhenry::{
    skin_depth, unit_excitation, CurrentSolution, Discretization, Geometry, GmresParams,
    IterativeParams, IterativeSystem, MeshSystem, Node, Port, SegmentDef, SolveError,
};

type C64 = Complex<f64>;

const COPPER: f64 = 5.8e7;

fn bar(length: f64, width: f64, height: f64) -> (Geometry, Vec<Port>) {
    let mut g = Geometry::new();
    let a = g.add_node(Node::new(0.0, 0.0, 0.0)).unwrap();
    let b = g.add_node(Node::new(length, 0.0, 0.0)).unwrap();
    g.add_segment(SegmentDef::new(a, b, width, height, COPPER))
        .unwrap();
    (g, vec![Port::new(a, b)])
}

/// A closed square ring of four segments with the port across the first
/// one, so the conductor has an internal loop.
fn ring() -> (Geometry, Vec<Port>) {
    let mut g = Geometry::new();
    let s = 5e-3;
    let n: Vec<_> = [(0.0, 0.0), (s, 0.0), (s, s), (0.0, s)]
        .iter()
        .map(|&(x, y)| g.add_node(Node::new(x, y, 0.0)).unwrap())
        .collect();
    for i in 0..4 {
        g.add_segment(SegmentDef::new(n[i], n[(i + 1) % 4], 1e-3, 0.5e-3, COPPER))
            .unwrap();
    }
    (g, vec![Port::new(n[0], n[1])])
}

fn max_diff(a: &CurrentSolution, b: &CurrentSolution) -> f64 {
    let scale = a
        .filaments
        .iter()
        .map(|f| f.current.norm())
        .fold(0.0, f64::max);
    a.filaments
        .iter()
        .zip(&b.filaments)
        .map(|(x, y)| (x.current - y.current).norm())
        .fold(0.0, f64::max)
        / scale
}

#[test]
fn bar_at_dc_has_uniform_density() {
    let (g, ports) = bar(10e-3, 1e-3, 35e-6);
    let d = Discretization::uniform(5, 3);
    let area = 1e-3 * 35e-6;
    let i = C64::new(2.0, 0.0);
    let dense = MeshSystem::assemble(&g, &ports, &d).unwrap();
    let iter = IterativeSystem::assemble(&g, &ports, &d, &IterativeParams::default()).unwrap();
    for sol in [
        dense.currents(0.0, &[i]).unwrap(),
        iter.currents(0.0, &[i]).unwrap(),
    ] {
        assert_eq!(sol.filaments.len(), 15);
        for f in &sol.filaments {
            assert!((f.current_density - 2.0 / area).abs() < 1e-6 * 2.0 / area);
            assert!(f.current.im.abs() < 1e-12);
        }
        assert!((sol.segments[0].current - i).norm() < 1e-9);
        assert_eq!(sol.conductors.len(), 1);
        assert!((sol.conductors[0].peak_current_density - 2.0 / area).abs() < 1e-6 * 2.0 / area);
        // Power ½ I² R with R = l/(σA): peak-phasor convention.
        let r = 10e-3 / (COPPER * area);
        assert!((sol.power_balance.dissipated_w - 0.5 * 4.0 * r).abs() < 1e-9 * r);
        assert!(sol.power_balance.relative_residual < 1e-9);
    }
}

#[test]
fn wide_slab_follows_the_skin_effect_profile() {
    let (length, width, t) = (100e-3, 40e-3, 200e-6);
    let delta = t / 4.0;
    let f = 1.0 / (std::f64::consts::PI * fasterhenry::MU0 * COPPER * delta * delta);
    assert!((skin_depth(f, COPPER) - delta).abs() < 1e-12);
    let (g, ports) = bar(length, width, t);
    let sys = MeshSystem::assemble(&g, &ports, &Discretization::uniform(1, 40)).unwrap();
    let sol = sys.currents(f, &unit_excitation(1)).unwrap();
    let k = C64::new(1.0, 1.0) / delta;
    let surface = (k / (2.0 * width) * (k * (0.5 * t)).tanh().inv()).norm();
    let profile = |z: f64| (k / (2.0 * width) * (k * z).cosh() / (k * (0.5 * t)).sinh()).norm();
    let mut worst: f64 = 0.0;
    for fil in &sol.filaments {
        // Centre of the bar is z = 0.
        worst = worst.max((fil.current_density - profile(fil.location[2])).abs() / surface);
    }
    assert!(worst < 0.05, "worst profile error {worst:.3e} of surface J");
    // The hottest filament is an outermost one, and its density is the analytic one at its centroid.
    let peak = sol.conductors[0];
    assert!(peak.location[2].abs() > 0.45 * t);
    assert!((peak.peak_current_density - profile(peak.location[2])).abs() < 0.05 * surface);
    // Current crowds: peak well above the uniform I/A.
    assert!(peak.peak_current_density > 2.0 / (width * t));
    assert!(sol.power_balance.relative_residual < 1e-8);
}

#[test]
fn power_balance_and_path_agreement_on_a_ring() {
    let (g, ports) = ring();
    let d = Discretization::uniform(3, 2);
    let dense = MeshSystem::assemble(&g, &ports, &d).unwrap();
    let iter = IterativeSystem::assemble(&g, &ports, &d, &IterativeParams::default()).unwrap();
    let ex = unit_excitation(1);
    for f in [0.0, 1e5, 1e8] {
        let a = dense.currents(f, &ex).unwrap();
        let b = iter.currents(f, &ex).unwrap();
        assert!(a.power_balance.relative_residual < 1e-9, "{f}");
        assert!(b.power_balance.relative_residual < 1e-7, "{f}");
        assert!(max_diff(&a, &b) < 1e-5, "{f}: {}", max_diff(&a, &b));
        // KCL: the direct path n0→n1 plus the way round (n0→n3→n2→n1, which is
        // segment 1 traversed backwards) carry the port current together.
        let through_port = a.segments[0].current;
        let around = a.segments[1].current;
        assert!((through_port - around - ex[0]).norm() < 1e-9);
        assert_eq!(a.segments.len(), 4);
        assert_eq!(a.conductors.len(), 1);
    }
    // The input power equals ½ Re(Z) |I|².
    let z = dense.impedance(1e8).unwrap()[(0, 0)];
    let a = dense.currents(1e8, &ex).unwrap();
    assert!((a.power_balance.input_w - 0.5 * z.re).abs() < 1e-9 * z.re);
}

#[test]
fn complex_dc_excitation_on_a_ring_agrees_across_paths() {
    let (g, ports) = ring();
    let d = Discretization::uniform(3, 2);
    let dense = MeshSystem::assemble(&g, &ports, &d).unwrap();
    let iter = IterativeSystem::assemble(&g, &ports, &d, &IterativeParams::default()).unwrap();
    let ex = [C64::new(3.0, -2.0)];
    let a = dense.currents(0.0, &ex).unwrap();
    let b = iter.currents(0.0, &ex).unwrap();
    assert!(a.filaments.iter().all(|f| f.current.im != 0.0));
    for sol in [&a, &b] {
        for f in &sol.filaments {
            let out_of_phase = f.current.im * ex[0].re - f.current.re * ex[0].im;
            assert!(
                out_of_phase.abs() < 1e-9 * ex[0].norm_sqr(),
                "{out_of_phase:e}"
            );
        }
        assert!(sol.power_balance.relative_residual < 1e-7);
    }
    assert!(max_diff(&a, &b) < 1e-8, "{}", max_diff(&a, &b));
}

#[test]
fn iterative_currents_report_a_gmres_solve_out_of_iterations() {
    let (g, ports) = ring();
    let d = Discretization::uniform(3, 2);
    let starved = IterativeParams {
        gmres: GmresParams {
            max_iterations: 1,
            ..GmresParams::default()
        },
        ..IterativeParams::default()
    };
    let iter = IterativeSystem::assemble(&g, &ports, &d, &starved).unwrap();
    for f in [0.0, 1e8] {
        match iter.currents(f, &unit_excitation(1)) {
            Err(SolveError::NotConverged {
                frequency,
                port,
                iterations,
                relative_residual,
            }) => {
                assert_eq!(frequency, f);
                assert_eq!(port, 0);
                assert_eq!(iterations, 1);
                assert!(relative_residual > GmresParams::default().tolerance);
            }
            other => panic!("expected NotConverged at {f} Hz, got {other:?}"),
        }
    }
}

#[test]
fn multi_port_excitation_and_single_filament_segments() {
    let mut g = Geometry::new();
    let n: Vec<_> = (0..4)
        .map(|i| g.add_node(Node::new(i as f64 * 1e-3, 0.0, 0.0)).unwrap())
        .collect();
    g.add_segment(SegmentDef::new(n[0], n[1], 1e-4, 1e-4, COPPER))
        .unwrap();
    g.add_segment(SegmentDef::new(n[2], n[3], 1e-4, 1e-4, COPPER))
        .unwrap();
    let ports = vec![Port::new(n[0], n[1]), Port::new(n[2], n[3])];
    let d = Discretization::uniform(1, 1);
    let sys = MeshSystem::assemble(&g, &ports, &d).unwrap();
    let ex = [C64::new(1.0, 0.0), C64::new(0.0, 0.5)];
    // No internal loops: the filament currents are the port currents.
    let sol = sys.currents(1e6, &ex).unwrap();
    assert!((sol.filaments[0].current - ex[0]).norm() < 1e-12);
    assert!((sol.filaments[1].current - ex[1]).norm() < 1e-12);
    assert_eq!(sol.conductors.len(), 2);
    assert!(sol.power_balance.relative_residual < 1e-9);
    let iter = IterativeSystem::assemble(&g, &ports, &d, &IterativeParams::default()).unwrap();
    let sol2 = iter.currents(1e6, &ex).unwrap();
    assert!(max_diff(&sol, &sol2) < 1e-12);
}

#[test]
fn conductor_ids_follow_first_segment_order_on_both_paths() {
    let mut g = Geometry::new();
    let n: Vec<_> = (0..6)
        .map(|i| g.add_node(Node::new(i as f64 * 1e-3, 0.0, 0.0)).unwrap())
        .collect();
    // Node 0 is isolated. The chain 3–4–5 has the first segment, but the
    // mesh visits the disconnected bar 1–2 first when scanning nodes.
    for (a, b) in [(3, 4), (1, 2), (4, 5)] {
        g.add_segment(SegmentDef::new(n[a], n[b], 1e-4, 1e-4, COPPER))
            .unwrap();
    }
    let ports = [Port::new(n[3], n[5])];
    let d = Discretization::uniform(2, 1);
    let dense = MeshSystem::assemble(&g, &ports, &d).unwrap();
    let iter = IterativeSystem::assemble(&g, &ports, &d, &IterativeParams::default()).unwrap();
    let excitation = unit_excitation(1);
    for sol in [
        dense.currents(0.0, &excitation).unwrap(),
        iter.currents(0.0, &excitation).unwrap(),
    ] {
        assert_eq!(sol.conductors.len(), 2);
        assert_eq!(
            sol.segments.iter().map(|s| s.conductor).collect::<Vec<_>>(),
            [0, 1, 0]
        );
        assert_eq!(
            sol.filaments
                .iter()
                .map(|f| f.conductor)
                .collect::<Vec<_>>(),
            [0, 0, 1, 1, 0, 0]
        );
    }
}

fn rejects_bad_inputs(solve: impl Fn(f64, &[C64]) -> Result<CurrentSolution, SolveError>) {
    assert!(matches!(
        solve(0.0, &[]),
        Err(SolveError::InvalidExcitation { .. })
    ));
    assert!(matches!(
        solve(-1.0, &unit_excitation(1)),
        Err(SolveError::InvalidFrequency { .. })
    ));
    assert!(matches!(
        solve(0.0, &[C64::new(f64::NAN, 0.0)]),
        Err(SolveError::InvalidExcitation { .. })
    ));
}

#[test]
fn bad_inputs_are_rejected() {
    let (g, ports) = bar(1e-3, 1e-4, 1e-4);
    let d = Discretization::uniform(1, 1);
    let dense = MeshSystem::assemble(&g, &ports, &d).unwrap();
    let iter = IterativeSystem::assemble(&g, &ports, &d, &IterativeParams::default()).unwrap();
    rejects_bad_inputs(|frequency, excitation| dense.currents(frequency, excitation));
    rejects_bad_inputs(|frequency, excitation| iter.currents(frequency, excitation));
}

// ---------------------------------------------------------------------------
// Currents through the modal reduction (#509)
// ---------------------------------------------------------------------------

/// The coupled three-port structure of `tests/solve.rs`.
#[allow(dead_code)]
mod common;

/// Relative error accepted between the modal and the direct path.
const MODAL_TOLERANCE: f64 = 1e-11;

/// Relative norm of `a − b` over the filament currents, scaled by the
/// largest reference current.
fn current_error(a: &CurrentSolution, b: &CurrentSolution) -> f64 {
    (a.filaments
        .iter()
        .zip(&b.filaments)
        .map(|(x, y)| (x.current - y.current).norm())
        .map(|d| d * d)
        .sum::<f64>()
        / b.filaments
            .iter()
            .map(|f| f.current.norm_sqr())
            .sum::<f64>())
    .sqrt()
}

/// One port-current phasor per port, the `k`-th `k + 1 + (k + 1)j` scaled by
/// the port count: nontrivial, complex, different in every port.
fn quadrature(ports: usize) -> Vec<C64> {
    (0..ports)
        .map(|k| C64::new(k as f64 + 1.0, -((k as f64 + 1.0) / ports as f64)))
        .collect()
}

fn assert_modal_currents_match(what: &str, system: &MeshSystem, ports: usize, frequencies: &[f64]) {
    let reduced = system.reduce().expect(what);
    let mut worst = 0.0f64;
    for excitation in [unit_excitation(ports), quadrature(ports)] {
        for &frequency in frequencies {
            let direct = system.currents(frequency, &excitation).unwrap();
            let modal = reduced.currents(frequency, &excitation).unwrap();
            let error = current_error(&modal, &direct);
            worst = worst.max(error);
            assert!(
                error <= MODAL_TOLERANCE,
                "{what}, {frequency:e} Hz: filament currents {error:e}"
            );
            assert_eq!(modal.excitation, direct.excitation);
            for (a, b) in modal.segments.iter().zip(&direct.segments) {
                let scale = direct
                    .segments
                    .iter()
                    .map(|s| s.current.norm_sqr())
                    .sum::<f64>()
                    .sqrt();
                assert!(
                    (a.current - b.current).norm() <= MODAL_TOLERANCE * scale,
                    "{what}, {frequency:e} Hz: segment currents"
                );
            }
            // Power, against nonzero references; and the power balance holds
            // on the modal solution as on the direct one. The dissipated
            // power is a sum of squares and holds to the tolerance; the input
            // power `½ Re(Iᴴ V)` is, for a complex excitation, a difference
            // of terms as large as `|I| |V|` — at 1 THz on the bar, 4e4 V
            // cancelling to 3 mV — and both paths round it at their level:
            // 1e-9, the tolerance the direct path's own power check holds.
            let (a, b) = (modal.power_balance, direct.power_balance);
            if b.dissipated_w > 0.0 {
                assert!(
                    (a.dissipated_w - b.dissipated_w).abs() <= MODAL_TOLERANCE * b.dissipated_w,
                    "{what}, {frequency:e} Hz: dissipated {a_dissipated:e} vs {reference:e}",
                    a_dissipated = a.dissipated_w,
                    reference = b.dissipated_w
                );
            }
            if b.input_w.abs() > 0.0 {
                assert!(
                    (a.input_w - b.input_w).abs() <= 1e-9 * b.input_w.abs(),
                    "{what}, {frequency:e} Hz: input {a_input:e} vs {reference:e}",
                    a_input = a.input_w,
                    reference = b.input_w
                );
            }
            // The power balance holds to the direct path's own 1e-9 bound;
            // where the direct path itself exceeds it (1 THz with a complex
            // excitation: the input power of either path rounds at the level
            // of the cancelled terms) the modal residual is within 2x of it.
            let residual = a.relative_residual;
            assert!(
                residual < 1e-9 || residual <= 2.0 * b.relative_residual,
                "{what}, {frequency:e} Hz: {residual:e} vs {direct_res:e}",
                direct_res = b.relative_residual
            );
        }
    }
    println!("{what}: worst filament-current error {worst:e}");
}

#[test]
fn modal_currents_match_the_direct_path() {
    let frequencies = [0.0, 1e-3, 1e5, 1e8, 1e9, 1e12];
    {
        let (g, ports) = bar(10e-3, 1e-3, 35e-6);
        let sys = MeshSystem::assemble(&g, &ports, &Discretization::uniform(5, 3)).unwrap();
        assert_modal_currents_match("bar", &sys, 1, &frequencies);
    }
    {
        let (g, ports) = ring();
        let sys = MeshSystem::assemble(&g, &ports, &Discretization::uniform(3, 2)).unwrap();
        assert_modal_currents_match("ring", &sys, 1, &frequencies);
    }
    {
        // Three ports on coupled conductors: a nontrivial complex multiport
        // excitation drives every port at once.
        let (g, ports, d) = common::coupled_structure();
        let sys = MeshSystem::assemble(&g, &ports, &d).unwrap();
        assert_modal_currents_match("coupled structure", &sys, ports.len(), &frequencies);
    }
}

#[test]
fn modal_currents_reject_bad_inputs_like_the_direct_path() {
    let (g, ports) = bar(1e-3, 1e-4, 1e-4);
    let d = Discretization::uniform(2, 2);
    let system = MeshSystem::assemble(&g, &ports, &d).unwrap();
    let reduced = system.reduce().unwrap();
    rejects_bad_inputs(|frequency, excitation| reduced.currents(frequency, excitation));
}
