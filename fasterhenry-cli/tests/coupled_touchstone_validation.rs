//! Read the actual two-port RI records in wire order and compare each
//! component with a power-wave conversion of the independent PyPEEC matrix.

#[path = "../../fasterhenry/tests/common/coupled.rs"]
mod coupled;

use coupled::{check, FREQUENCIES};
use fasterhenry_cli::touchstone::write_touchstone;
use nalgebra::Matrix2;
use num_complex::Complex64;

fn reference_s(z: &Matrix2<Complex64>, ohms: [f64; 2]) -> Matrix2<Complex64> {
    let a = Matrix2::from_fn(|i, j| z[(i, j)] / (ohms[i] * ohms[j]).sqrt());
    let identity = Matrix2::identity();
    (a - identity) * (a + identity).try_inverse().unwrap()
}

#[test]
fn coupled_touchstone_against_pypeec() {
    let Some(reference) = coupled::reference() else {
        return;
    };
    let result = coupled::dense_sweep();
    for (ohms, header) in [
        ([50.0, 50.0], "# Hz S RI R 50"),
        ([50.0, 75.0], "# Hz S RI R 50 75"),
    ] {
        let text = write_touchstone(&result, &ohms).unwrap();
        let mut lines = text.lines().filter(|line| !line.starts_with('!'));
        assert_eq!(lines.next(), Some(header));
        for (k, z) in reference.iter().enumerate() {
            let line = lines.next().expect("missing two-port record");
            let values: Vec<f64> = line
                .split_whitespace()
                .map(|v| v.parse().unwrap())
                .collect();
            assert_eq!(values.len(), 9);
            assert_eq!(values[0], FREQUENCIES[k]);
            let want = reference_s(z, ohms);
            for ((i, j), pair) in [(0, 0), (1, 0), (0, 1), (1, 1)]
                .into_iter()
                .zip(values[1..].chunks_exact(2))
            {
                let label = format!("{ohms:?} Ω {} Hz S{}{}", values[0], i + 1, j + 1);
                let w = want[(i, j)];
                // Reflections sit close to -1. Resolve the small real
                // departure from a short, as well as the tiny transmissions.
                let (offset, r_tol) = if i == j { (1.0, 0.015) } else { (0.0, 0.15) };
                check(
                    &format!("{label} real"),
                    pair[0] + offset,
                    w.re + offset,
                    r_tol,
                    1e-15,
                );
                check(&format!("{label} imaginary"), pair[1], w.im, 0.002, 1e-15);
                println!("{label}: ({:e}, {:e}), PyPEEC {w:e}", pair[0], pair[1]);
            }
        }
        assert!(lines.next().is_none(), "extra two-port data");
        println!("COUPLED S GATE PASSED ({ohms:?} Ω)");
    }
}
