use fasterhenry::{unit_excitation, CurrentSolution, MeshSystem};
use num_complex::Complex64 as C64;

/// Relative error accepted between the modal and the direct path.
const MODAL_TOLERANCE: f64 = 1e-11;

/// Relative Euclidean norm over the filament-current vector.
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

pub fn assert_modal_currents_match(
    what: &str,
    system: &MeshSystem,
    ports: usize,
    frequencies: &[f64],
) {
    let reduced = system.reduce().expect(what);
    let mut worst = 0.0f64;
    for excitation in [unit_excitation(ports), quadrature(ports)] {
        for &frequency in frequencies {
            let direct = system.currents(frequency, &excitation).unwrap();
            let modal = reduced.currents(frequency, &excitation).unwrap();
            let error = current_error(&modal, &direct);
            if frequency == 0.0 {
                assert_eq!(error, 0.0);
                assert_eq!(modal.power_balance.input_w, direct.power_balance.input_w);
            }
            worst = worst.max(error);
            assert!(
                error <= MODAL_TOLERANCE,
                "{what}, {frequency:e} Hz: filament currents {error:e}"
            );
            assert_eq!(modal.excitation, direct.excitation);
            let segment_difference: f64 = modal
                .segments
                .iter()
                .zip(&direct.segments)
                .map(|(a, b)| (a.current - b.current).norm_sqr())
                .sum();
            let segment_reference: f64 = direct.segments.iter().map(|s| s.current.norm_sqr()).sum();
            assert!(
                segment_difference.sqrt() <= MODAL_TOLERANCE * segment_reference.sqrt(),
                "{what}, {frequency:e} Hz: segment currents"
            );
            let (a, b) = (modal.power_balance, direct.power_balance);
            assert!(
                (a.dissipated_w - b.dissipated_w).abs() <= MODAL_TOLERANCE * b.dissipated_w.abs(),
                "{what}, {frequency:e} Hz: dissipated {a:?} vs {b:?}"
            );
            assert!(
                (a.input_w - b.input_w).abs() <= MODAL_TOLERANCE * b.input_w.abs(),
                "{what}, {frequency:e} Hz: input {a:?} vs {b:?}"
            );
            let i = nalgebra::DVector::from_column_slice(&excitation);
            let expected_v = system.impedance(frequency).unwrap() * &i;
            let actual_v = reduced.impedance(frequency).unwrap() * i;
            assert!(
                (actual_v - &expected_v).norm() <= MODAL_TOLERANCE * expected_v.norm(),
                "{what}, {frequency:e} Hz: port voltages"
            );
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
