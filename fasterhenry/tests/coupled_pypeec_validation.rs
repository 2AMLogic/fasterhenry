//! Both solutions of the coupled-bar fixture against independent 1 A
//! excitations. Compare components separately to resolve AC mutual resistance.

#[path = "common/coupled.rs"]
mod coupled;

use coupled::{check, FREQUENCIES};
use fasterhenry::{IterativeParams, IterativeSystem, SweepResult};
use nalgebra::Matrix2;
use num_complex::Complex64;
use std::f64::consts::TAU;

fn compare(solver: &str, result: SweepResult, reference: &[Matrix2<Complex64>; 3]) {
    assert_eq!(result.frequencies_hz, FREQUENCIES);
    assert_eq!(result.impedance_ohm.len(), reference.len());
    for (k, (&frequency, want)) in FREQUENCIES.iter().zip(reference).enumerate() {
        let z = &result.impedance_ohm[k];
        assert_eq!(z.shape(), (2, 2));
        for i in 0..2 {
            for j in 0..2 {
                let label = format!("{solver} {frequency} Hz Z{}{}", i + 1, j + 1);
                let a = z[(i, j)];
                let b = want[(i, j)];
                let r_tol = if i != j {
                    0.06
                } else if k == 2 {
                    0.015
                } else {
                    1e-6
                };
                check(&format!("{label} real"), a.re, b.re, r_tol, 1e-14);
                check(&format!("{label} imaginary"), a.im, b.im, 0.002, 1e-14);
                println!("{label}: {a:e} Ω, PyPEEC {b:e} Ω");
            }
        }

        for (a, b) in [(z[(1, 0)], z[(0, 1)]), (want[(1, 0)], want[(0, 1)])] {
            check("reciprocity (real)", a.re, b.re, 1e-6, 1e-14);
            check("reciprocity (imaginary)", a.im, b.im, 1e-6, 1e-14);
        }
        if frequency > 0.0 {
            let mutual = want[(1, 0)].im / (TAU * frequency);
            assert!(mutual < 0.0, "oppositely oriented bars have negative M");
            check(
                "signed M (H)",
                result.inductance(k).unwrap()[(1, 0)],
                mutual,
                0.002,
                0.0,
            );
        }
    }
    println!("COUPLED Z GATE PASSED ({solver})");
}

#[test]
fn coupled_impedance_against_pypeec() {
    let Some(reference) = coupled::reference() else {
        return;
    };
    compare("dense", coupled::dense_sweep(), &reference);
    let (geometry, ports, grid) = coupled::fixture();
    let system =
        IterativeSystem::assemble(&geometry, &ports, &grid, &IterativeParams::default()).unwrap();
    compare("iterative", system.sweep(&FREQUENCIES).unwrap(), &reference);
}
