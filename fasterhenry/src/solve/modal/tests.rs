use num_complex::Complex;

use super::*;

type C64 = Complex<f64>;

/// Deterministic pseudo-random numbers in `[-1, 1)` (SplitMix64), so no
/// test here depends on a seed library.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut bits = self.0;
        bits = (bits ^ (bits >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        bits = (bits ^ (bits >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        bits ^= bits >> 31;
        ((bits >> 11) as f64) / ((1u64 << 53) as f64) * 2.0 - 1.0
    }

    fn symmetric(&mut self, n: usize) -> DMatrix<f64> {
        let a = DMatrix::from_fn(n, n, |_, _| self.next());
        let a = &a * a.transpose();
        DMatrix::from_fn(n, n, |i, j| 0.5 * (a[(i, j)] + a[(j, i)]))
    }
}

/// A well-conditioned symmetric-definite pencil with a dynamic range in
/// both matrices: `R = XᵀX + D`, `L = YᵀY`.
fn pencil_matrices(
    n: usize,
    p: usize,
    seed: u64,
) -> (DMatrix<f64>, DMatrix<f64>, DMatrix<f64>, DMatrix<f64>) {
    let mut rng = Rng(seed);
    let mut r = rng.symmetric(n);
    for i in 0..n {
        r[(i, i)] += 10f64.powi(i as i32 % 6 - 3);
    }
    let l = rng.symmetric(n);
    let r_ep = DMatrix::from_fn(n, p, |_, _| rng.next());
    let l_ep = DMatrix::from_fn(n, p, |_, _| rng.next());
    (r, l, r_ep, l_ep)
}

/// `epᵀ (R + jωL)⁻¹ ep` by the crate's own blocked LU.
fn direct(r: &DMatrix<f64>, l: &DMatrix<f64>, ep: &DMatrix<C64>, omega: f64) -> DMatrix<C64> {
    let z_ee = DMatrix::from_fn(r.nrows(), r.nrows(), |i, j| {
        C64::new(r[(i, j)], omega * l[(i, j)])
    });
    let solved = crate::dense::lu_solve(z_ee, ep).expect("non-singular");
    ep.transpose() * solved
}

const OMEGA: f64 = 2.0e7;

fn complex(r: &DMatrix<f64>, l: &DMatrix<f64>, omega: f64) -> DMatrix<C64> {
    r.zip_map(l, |r, l| C64::new(r, omega * l))
}

fn relative(a: &DMatrix<C64>, b: &DMatrix<C64>) -> f64 {
    (a - b).norm() / b.norm()
}

#[test]
fn forward_substitution_matches_nalgebra() {
    let mut rng = Rng(7);
    for n in [1, 2, 7, 40] {
        let mut c = rng.symmetric(n);
        for i in 0..n {
            c[(i, i)] += 5.0;
        }
        let c = DMatrix::from_fn(n, n, |i, j| if i >= j { c[(i, j)] } else { 0.0 });
        let b = DMatrix::from_fn(n, 3 * RHS_BLOCK + 5, |_, _| rng.next());
        let expected = c.clone().solve_lower_triangular(&b).expect("invertible");
        assert_close(&solve_lower(&c.transpose(), b.clone()), &expected, n);
        let expected_t = c
            .transpose()
            .solve_upper_triangular(&b)
            .expect("invertible");
        assert_close(&solve_transpose(&c, b.clone()), &expected_t, n);
    }
}

fn assert_close(actual: &DMatrix<f64>, expected: &DMatrix<f64>, n: usize) {
    assert_eq!(actual.shape(), expected.shape());
    for (a, e) in actual.iter().zip(expected.iter()) {
        assert!(
            (a - e).abs() <= 4.0 * f64::EPSILON * e.abs().max(1.0),
            "{n}: {a:e} vs {e:e}"
        );
    }
}

#[test]
fn the_reduction_reproduces_the_direct_solve() {
    for n in [1, 2, 3, 12, 60] {
        let (r, l, r_ep, l_ep) = pencil_matrices(n, 3, n as u64 + 100);
        let reduced = reduce_block(r.clone(), &l, &r_ep, &l_ep, true).expect("reduced");
        assert_eq!(reduced.eigenvalues.len(), n);
        assert!(reduced.eigenvalues.iter().all(|&v| v >= 0.0));
        for omega in [1e-3, 1.0, 1e5, OMEGA, 1e13] {
            let ep = complex(&r_ep, &l_ep, omega);
            let expected = direct(&r, &l, &ep, omega);
            let mut z = DMatrix::zeros(3, 3);
            reduced.subtract_schur_complement(omega, &mut z);
            assert!(
                relative(&(-&z), &expected) < 1e-12,
                "n = {n}, ω = {omega:e}: {}",
                relative(&(-&z), &expected)
            );
            // One column at a time, as the currents path uses it.
            let x: Vec<C64> = (0..3)
                .map(|k| C64::new(k as f64 + 0.5, -(k as f64)))
                .collect();
            let rhs = ep * DMatrix::from_column_slice(3, 1, &x);
            let expected = crate::dense::lu_solve(
                DMatrix::from_fn(n, n, |i, j| C64::new(r[(i, j)], omega * l[(i, j)])),
                &rhs,
            )
            .expect("non-singular");
            let mut out = vec![C64::ZERO; n];
            assert!(reduced.solve_modal(omega, &x, &mut out));
            let actual = DMatrix::from_column_slice(n, 1, &out);
            assert!(
                relative(&actual, &expected) < 1e-12,
                "currents, n = {n}, ω = {omega:e}: {}",
                relative(&actual, &expected)
            );
        }
        // Without the back-transform there are no currents to recover.
        let bare = reduce_block(r, &l, &r_ep, &l_ep, false).expect("reduced");
        assert!(bare.back.is_none());
        assert!(!bare.solve_modal(OMEGA, &[C64::ONE; 3], &mut vec![C64::ZERO; n]));
    }
}

#[test]
fn an_indefinite_resistance_is_rejected() {
    let r = DMatrix::from_row_slice(2, 2, &[1.0, 0.0, 0.0, -1.0]);
    let (l, ep) = (DMatrix::identity(2, 2), DMatrix::zeros(2, 1));
    assert_eq!(
        reduce_block(r, &l, &ep, &ep, false).unwrap_err(),
        Rejection::Cholesky
    );
    // A non-finite resistance does not factorize either.
    let r = DMatrix::from_row_slice(2, 2, &[1.0, f64::NAN, f64::NAN, 1.0]);
    assert_eq!(
        reduce_block(r, &l, &ep, &ep, false).unwrap_err(),
        Rejection::Cholesky
    );
}

#[test]
fn a_significantly_negative_eigenvalue_is_rejected() {
    // R the identity, so the pencil is L itself: one negative eigenvalue.
    let r = DMatrix::identity(3, 3);
    let l = DMatrix::from_row_slice(3, 3, &[1.0, 0.0, 0.0, 0.0, 2.0, 0.0, 0.0, 0.0, -3.0]);
    let ep = DMatrix::zeros(3, 1);
    match reduce_block(r, &l, &ep, &ep, false) {
        Err(Rejection::NegativeEigenvalue(ratio)) => {
            assert!((ratio + 1.0).abs() < 1e-12, "{ratio}")
        }
        other => panic!("expected a negative eigenvalue, got {other:?}"),
    }
}

#[test]
fn a_rank_deficient_inductance_is_reduced_with_nonnegative_eigenvalues() {
    // L = x xᵀ: one eigenvalue, the rest exactly zero up to rounding, where a
    // rounding-level negative one is clamped rather than rejected. The
    // couplings here are not those of a mesh (nothing makes them small for a
    // null mode), so the pencil's 1e17 spread of time constants shows in the
    // accuracy: the eigensolver's absolute error of eps·λ_max on a zero
    // eigenvalue is a relative error of eps·λ_max/λ_i on that mode. The direct
    // solve of the same pencil at this ω is no more accurate — its condition
    // number is of the same 1e7 — so the bound is the direct path's own.
    let n = 8;
    let x = DMatrix::from_fn(n, 1, |i, _| (i as f64 - 3.5) * 0.3);
    let l = &x * x.transpose();
    let r = DMatrix::identity(n, n) * 4.0;
    let ep = DMatrix::from_fn(n, 2, |i, j| (i + 2 * j) as f64);
    let reduced = reduce_block(r.clone(), &l, &ep, &ep, true).expect("reduced");
    assert!(reduced.eigenvalues.iter().all(|&v| v >= 0.0));
    let expected = direct(&r, &l, &complex(&ep, &ep, OMEGA), OMEGA);
    let mut z = DMatrix::zeros(2, 2);
    reduced.subtract_schur_complement(OMEGA, &mut z);
    assert!(
        relative(&(-&z), &expected) < 1e-9,
        "{}",
        relative(&(-&z), &expected)
    );
}

#[test]
fn an_eigensolver_out_of_iterations_is_rejected() {
    let (r, l, r_ep, l_ep) = pencil_matrices(12, 2, 7);
    assert_eq!(
        reduce_block_within(r, &l, &r_ep, &l_ep, false, 1).unwrap_err(),
        Rejection::EigenSolver
    );
}

#[test]
fn a_non_finite_inductance_is_rejected() {
    let (r, mut l, r_ep, l_ep) = pencil_matrices(4, 1, 7);
    l[(2, 2)] = f64::INFINITY;
    assert_eq!(
        reduce_block(r, &l, &r_ep, &l_ep, false).unwrap_err(),
        Rejection::NonFinite
    );
}

#[test]
fn reduction_budget_limits_scratch_retained_storage_and_fallback() {
    let plan = |sizes: &[usize], ports, back, direct, budget| {
        ReductionBudget::new(sizes.iter().copied(), ports, back, direct, budget)
    };
    let gib2 = super::super::SWEEP_MEMORY_BUDGET_BYTES;
    assert!(plan(&[8000], 1, false, 32 * 8001 * 8001, gib2).is_none());
    assert!(plan(&[1; 1024], 512, false, 0, gib2).is_none());

    let sizes = [12, 12];
    let roomy = plan(&sizes, 2, true, 0, 100_000).unwrap();
    assert!(roomy.concurrent_blocks >= 2);
    let tight = plan(&sizes, 2, true, 0, roomy.retained_bytes + 16_000).unwrap();
    assert_eq!(tight.concurrent_blocks, 1);
    assert!(plan(&sizes, 2, true, 16_001, tight.retained_bytes + 16_000).is_none());
    let bare = plan(&sizes, 2, false, 0, 100_000).unwrap();
    assert_eq!(roomy.retained_bytes - bare.retained_bytes, 2 * 8 * 12 * 12);
}
