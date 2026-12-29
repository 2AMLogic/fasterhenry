//! Touchstone (`.sNp`) S-parameter writer for impedance sweeps, written from
//! the published IBIS Touchstone 2.1 specification (its rules for Version
//! 1.0 and 1.1 files).
//!
//! With `F = diag(√Z0_i)` and `Ẑ = F⁻¹ Z F⁻¹`, the matrix written at each
//! frequency is `S = (Ẑ − I)(Ẑ + I)⁻¹`.
//!
//! The option line is `# Hz S RI R <z0>` when every port has the same
//! reference (Version 1.0) and `# Hz S RI R <z0_1> … <z0_N>` when they
//! differ (Version 1.1). Data lines are in strictly increasing frequency
//! order: a sweep given in another order is sorted here, and one that repeats
//! a frequency is refused.

use std::fmt::Write;

use fasterhenry::SweepResult;
use nalgebra::DMatrix;
use num_complex::Complex;

/// The reference impedance of every port when none is given, in ohms.
pub const DEFAULT_REFERENCE_OHM: f64 = 50.0;

/// The most `re im` pairs on one data line of a file with three or more
/// ports.
const PAIRS_PER_LINE: usize = 4;

fn valid_reference(ohms: f64) -> bool {
    ohms.is_finite() && ohms > 0.0
}

/// Parses a `--touchstone-z0` value: one positive finite reference impedance
/// in ohms, or a comma-separated list of them in port order. The list's
/// length is checked against the problem by [`port_references`].
pub fn parse_references(spec: &str) -> Result<Vec<f64>, String> {
    spec.split(',')
        .enumerate()
        .map(|(index, entry)| {
            let text = entry.trim();
            match text.parse::<f64>() {
                Ok(ohms) if valid_reference(ohms) => Ok(ohms),
                _ => Err(format!(
                    "entry {}: '{text}' is not a reference impedance: expected a positive \
                     finite number of ohms",
                    index + 1
                )),
            }
        })
        .collect()
}

/// One reference impedance per port: a single value applies to all `ports`,
/// otherwise there must be exactly one per port.
pub fn port_references(values: &[f64], ports: usize) -> Result<Vec<f64>, String> {
    match values {
        [all] => Ok(vec![*all; ports]),
        _ if values.len() == ports => Ok(values.to_vec()),
        _ => Err(format!(
            "{} reference impedances, but the problem has {ports} port{}: give one value for \
             all ports, or one per port in port order",
            values.len(),
            if ports == 1 { "" } else { "s" }
        )),
    }
}

/// The indices of `frequencies_hz` in increasing frequency order.
/// Rejects non-finite, negative or repeated frequencies. DC is allowed.
pub fn frequency_order(frequencies_hz: &[f64]) -> Result<Vec<usize>, String> {
    for (index, &frequency) in frequencies_hz.iter().enumerate() {
        if !frequency.is_finite() || frequency < 0.0 {
            return Err(format!(
                "frequency {} is {frequency:e} Hz: expected a finite non-negative frequency",
                index + 1
            ));
        }
    }
    let mut order: Vec<usize> = (0..frequencies_hz.len()).collect();
    order.sort_by(|&a, &b| frequencies_hz[a].total_cmp(&frequencies_hz[b]));
    match order
        .windows(2)
        .find(|pair| frequencies_hz[pair[0]] == frequencies_hz[pair[1]])
    {
        Some(pair) => Err(format!(
            "the sweep repeats the frequency {:e} Hz: Touchstone data must be in strictly \
             increasing frequency order",
            frequencies_hz[pair[0]]
        )),
        None => Ok(order),
    }
}

/// Induced matrix 1-norm (largest absolute column sum).
fn one_norm(matrix: &DMatrix<Complex<f64>>) -> f64 {
    matrix
        .column_iter()
        .map(|column| column.iter().map(|z| z.norm()).sum())
        .fold(0.0, f64::max)
}

fn s_parameters(
    z: &DMatrix<Complex<f64>>,
    references: &[f64],
) -> Result<DMatrix<Complex<f64>>, &'static str> {
    // S = I − 2 G A⁻¹ G, with A = D (Z + R) D and G = D sqrt(R).
    // D_ii = 1/sqrt(scale_i), where scale_i bounds both diagonal operands
    // even when their sum in ohms would overflow.
    let n = references.len();
    let scales: Vec<_> = (0..n)
        .map(|i| {
            references[i]
                .max(z[(i, i)].re.abs())
                .max(z[(i, i)].im.abs())
        })
        .collect();
    let roots: Vec<_> = scales.iter().map(|scale| scale.sqrt()).collect();
    let a = DMatrix::from_fn(n, n, |i, j| {
        let entry = z[(i, j)];
        if i == j {
            let scale = scales[i];
            let r = references[i];
            let re = if entry.re < 0.0 {
                // Opposite signs can safely cancel in ohms before rounding.
                (entry.re + r) / scale
            } else {
                entry.re / scale + r / scale
            };
            return Complex::new(re, entry.im / scale);
        }
        let scale = roots[i] * roots[j];
        if scale < f64::MIN_POSITIVE {
            // Both roots are small. Keep the digits of their product that a
            // subnormal divisor would lose.
            entry / roots[i] / roots[j]
        } else {
            entry / scale
        }
    });
    if a.iter().any(|z| !z.is_finite()) {
        return Err("the scaled impedance is not finite");
    }

    let norm = one_norm(&a);
    let mut s = a
        .lu()
        .try_inverse()
        .ok_or("Z + R is singular or ill-conditioned")?;
    // Rounding at order n·eps can be amplified by κ₁(A). Require the
    // estimate to retain at least half the significant digits of f64.
    let estimated_error = (n as f64 * f64::EPSILON) * norm * one_norm(&s);
    if estimated_error > f64::EPSILON.sqrt() {
        return Err("Z + R is too ill-conditioned for a reliable Touchstone conversion");
    }

    let factors: Vec<f64> = references
        .iter()
        .zip(roots)
        .map(|(z0, root)| z0.sqrt() / root)
        .collect();
    for i in 0..n {
        for j in 0..n {
            // The larger factor first: the smaller may underflow on its own.
            let larger = factors[i].max(factors[j]);
            let smaller = factors[i].min(factors[j]);
            let product = s[(i, j)] * (-2.0 * larger) * smaller;
            s[(i, j)] = if i == j { product + 1.0 } else { product };
        }
    }
    if s.iter().all(|entry| entry.is_finite()) {
        Ok(s)
    } else {
        Err("the S matrix is not finite")
    }
}

/// Appends one frequency's data lines. Two ports are one line in the order
/// `S11 S21 S12 S22`; otherwise the matrix is row-major, each row starting a
/// new line of at most [`PAIRS_PER_LINE`] pairs, and the frequency leads the
/// first line only.
fn write_block(text: &mut String, frequency_hz: f64, s: &DMatrix<Complex<f64>>) {
    let n = s.nrows();
    let rows: Vec<Vec<Complex<f64>>> = if n == 2 {
        // Column-major, and on one line: the format's two-port exception.
        vec![s.iter().copied().collect()]
    } else {
        s.row_iter()
            .map(|row| row.iter().copied().collect())
            .collect()
    };
    // Adding zero turns a `-0` frequency into `0`.
    let _ = write!(text, "{:e}", frequency_hz + 0.0);
    for (row_index, row) in rows.iter().enumerate() {
        for (line_index, line) in row.chunks(PAIRS_PER_LINE).enumerate() {
            // A continuation line is indented; `{:e}` round-trips exactly.
            if row_index > 0 || line_index > 0 {
                text.push_str("\n ");
            }
            for entry in line {
                let _ = write!(text, " {:e} {:e}", entry.re, entry.im);
            }
        }
    }
    text.push('\n');
}

/// A port label as comment text: anything but printable ASCII (the
/// specification's character set), line breaks included, becomes `_`.
fn comment_text(label: &str) -> String {
    label
        .chars()
        .map(|c| if matches!(c, ' '..='~') { c } else { '_' })
        .collect()
}

/// The Touchstone file of `result` for the per-port references `references`
/// (one per port, see [`port_references`]).
///
/// # Errors
///
/// Returns an error for an invalid reference value or count, a non-finite,
/// negative or repeated frequency, or a singular, ill-conditioned or
/// non-finite conversion. Each frequency must have one impedance matrix
/// with one row and column per port.
pub fn write_touchstone(result: &SweepResult, references: &[f64]) -> Result<String, String> {
    let n = result.ports.len();
    if n == 0 || references.len() != n {
        return Err(format!(
            "{} reference impedances for {n} ports",
            references.len()
        ));
    }
    if let Some(port) = references.iter().position(|&z0| !valid_reference(z0)) {
        return Err(format!(
            "reference impedance for port {} must be a positive finite number of ohms",
            port + 1
        ));
    }
    let order = frequency_order(&result.frequencies_hz)?;
    let frequencies = result.frequencies_hz.len();
    let matrices = result.impedance_ohm.len();
    if matrices != frequencies {
        return Err(format!(
            "the sweep has {frequencies} frequencies and {matrices} impedance matrices: \
             expected one matrix per frequency"
        ));
    }
    for (frequency, matrix) in result.frequencies_hz.iter().zip(&result.impedance_ohm) {
        let (rows, cols) = matrix.shape();
        if (rows, cols) != (n, n) {
            return Err(format!(
                "impedance matrix at {frequency:e} Hz is {rows}x{cols}: expected {n}x{n} \
                 for {n} ports"
            ));
        }
    }

    let mut text = String::new();
    let _ = writeln!(text, "! fasterhenry {}", env!("CARGO_PKG_VERSION"));
    let _ = writeln!(
        text,
        "! S-parameters as real/imaginary pairs; frequency in Hz, reference impedance in ohms"
    );
    for (index, port) in result.ports.iter().enumerate() {
        let label = port.name.as_deref().unwrap_or("");
        let _ = writeln!(text, "! Port[{}] = {}", index + 1, comment_text(label));
    }
    text.push_str("# Hz S RI R");
    let uniform = references.iter().all(|&z0| z0 == references[0]);
    for z0 in &references[..if uniform { 1 } else { n }] {
        let _ = write!(text, " {z0}");
    }
    text.push('\n');

    for index in order {
        let frequency = result.frequencies_hz[index];
        let s = s_parameters(&result.impedance_ohm[index], references)
            .map_err(|error| format!("{error} at {frequency:e} Hz"))?;
        write_block(&mut text, frequency, &s);
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An `n × n` matrix whose entry `(i, j)` (from 1) is `10i + j` with the
    /// imaginary part its negative, so every position is distinct and no
    /// transpose goes unnoticed.
    fn labelled(n: usize) -> DMatrix<Complex<f64>> {
        DMatrix::from_fn(n, n, |i, j| {
            let value = (10 * (i + 1) + j + 1) as f64;
            Complex::new(value, -value)
        })
    }

    /// The data lines of one block as the entry labels on each, checking the
    /// frequency leads the first line only and every pair is `v -v`.
    fn layout(n: usize) -> Vec<Vec<u32>> {
        let mut text = String::new();
        write_block(&mut text, 2.5e9, &labelled(n));
        text.lines()
            .enumerate()
            .map(|(line, text)| {
                let mut numbers: Vec<f64> = text
                    .split_whitespace()
                    .map(|token| token.parse().unwrap())
                    .collect();
                if line == 0 {
                    assert_eq!(numbers.remove(0), 2.5e9);
                }
                numbers
                    .chunks(2)
                    .map(|pair| {
                        assert_eq!(pair[1], -pair[0], "{text}");
                        pair[0] as u32
                    })
                    .collect()
            })
            .collect()
    }

    #[test]
    fn value_order_and_line_wrapping() {
        assert_eq!(layout(1), [vec![11]]);
        assert_eq!(layout(2), [vec![11, 21, 12, 22]]);
        assert_eq!(
            layout(3),
            [vec![11, 12, 13], vec![21, 22, 23], vec![31, 32, 33]]
        );
        assert_eq!(
            layout(5),
            [
                vec![11, 12, 13, 14],
                vec![15],
                vec![21, 22, 23, 24],
                vec![25],
                vec![31, 32, 33, 34],
                vec![35],
                vec![41, 42, 43, 44],
                vec![45],
                vec![51, 52, 53, 54],
                vec![55],
            ]
        );
    }

    #[test]
    fn references_are_parsed_and_counted() {
        assert_eq!(parse_references(" 50 , 75.5").unwrap(), [50.0, 75.5]);
        for spec in ["", "0", "-50", "nan", "inf", "1e999", "50,", "50;75", "5 0"] {
            assert!(parse_references(spec).is_err(), "{spec:?}");
        }
        assert_eq!(port_references(&[75.0], 3).unwrap(), [75.0; 3]);
        assert_eq!(port_references(&[50.0, 75.0], 2).unwrap(), [50.0, 75.0]);
        assert!(port_references(&[50.0, 75.0], 3).is_err());
        assert!(port_references(&[50.0, 75.0], 1).is_err());
    }

    #[test]
    fn frequencies_are_ordered_and_repeats_refused() {
        assert_eq!(frequency_order(&[1e9, 0.0, 1e6]).unwrap(), [1, 2, 0]);
        for repeated in [&[1e6, 1e9, 1e6][..], &[0.0, -0.0]] {
            let error = frequency_order(repeated).unwrap_err();
            assert!(error.contains("repeats"), "{error}");
        }
    }

    #[test]
    fn singular_and_non_finite_matrices_have_no_s_parameters() {
        let one = |re: f64| DMatrix::from_element(1, 1, Complex::new(re, 0.0));
        // Z = -Z0 makes Ẑ + I zero.
        assert!(s_parameters(&one(-64.0), &[64.0]).is_err());
        assert!(s_parameters(&one(f64::NAN), &[50.0]).is_err());
        assert!(s_parameters(&one(f64::INFINITY), &[50.0]).is_err());
        let matched = s_parameters(&one(50.0), &[50.0]).unwrap();
        assert!(matched[(0, 0)].norm() < 1e-15);
    }

    #[test]
    fn an_exact_cancellation_is_singular_at_the_default_reference() {
        // √50 · √50 is not 50 in f64.
        let z = DMatrix::from_element(1, 1, Complex::new(-DEFAULT_REFERENCE_OHM, 0.0));
        assert!(s_parameters(&z, &[DEFAULT_REFERENCE_OHM]).is_err());
    }

    #[test]
    fn a_matched_port_has_zero_reflection_across_the_impedance_range() {
        for r in [f64::from_bits(1), 50.0, 1e308, f64::MAX] {
            let z = DMatrix::from_element(1, 1, Complex::new(r, 0.0));
            let s = s_parameters(&z, &[r]).unwrap();
            assert_eq!(s[(0, 0)], Complex::new(0.0, 0.0), "{r:e}");
        }
    }

    #[test]
    fn scaling_all_impedances_preserves_the_two_port_conversion() {
        // Z = [[1, 1], [1, 3]], R = diag(1, 2), det(Z + R) = 9 in
        // units of u. This includes a subnormal mutual impedance and a
        // diagonal whose sum overflows in ohms.
        for u in [f64::from_bits(1), 1.0, 5e307] {
            let z = DMatrix::from_row_slice(2, 2, &[u, u, u, 3.0 * u]).map(Complex::from);
            let s = s_parameters(&z, &[u, 2.0 * u]).unwrap();
            let mutual = 2.0 * 2.0_f64.sqrt() / 9.0;
            let expected = DMatrix::from_row_slice(2, 2, &[-1.0 / 9.0, mutual, mutual, 1.0 / 9.0]);
            assert!((s - expected.map(Complex::from)).norm() < 1e-14, "{u:e}");
        }
    }

    #[test]
    fn extreme_references_do_not_overflow_the_solve() {
        let z = DMatrix::from_element(1, 1, Complex::new(0.05, 0.09));
        for (z0, limit) in [(1e-160, 1.0), (1e-300, 1.0), (1e160, -1.0), (1e300, -1.0)] {
            let s = s_parameters(&z, &[z0]).unwrap();
            assert!((s[(0, 0)] - limit).norm() < 1e-12, "{z0:e}: {s}");
        }
        // A short at one port and an open at the other, both nearly ideal.
        let z = DMatrix::from_fn(2, 2, |i, j| {
            Complex::new(if i == j { 0.05 } else { 0.01 }, 0.09)
        });
        let s = s_parameters(&z, &[1e-160, 1e160]).unwrap();
        assert!((s[(0, 0)] - 1.0).norm() < 1e-12, "{s}");
        assert!((s[(1, 1)] + 1.0).norm() < 1e-12, "{s}");
        assert!(s[(0, 1)].norm() < 1e-12 && s[(1, 0)].norm() < 1e-12, "{s}");
    }

    fn coupled() -> DMatrix<Complex<f64>> {
        DMatrix::from_fn(2, 2, |i, j| {
            if i == j {
                Complex::new(0.05, 0.09)
            } else {
                Complex::new(0.01, 0.03)
            }
        })
    }

    #[test]
    fn mixed_references_keep_transmission_in_both_directions() {
        let z = coupled();
        for [r1, r2] in [[1e-40, 50.0], [50.0, 1e-40], [1e-40, 1e40], [50.0, 75.0]] {
            let det = (z[(0, 0)] + r1) * (z[(1, 1)] + r2) - z[(0, 1)] * z[(1, 0)];
            let expected = z[(1, 0)] / det * (2.0 * r1.sqrt() * r2.sqrt());
            let s = s_parameters(&z, &[r1, r2]).unwrap();
            for entry in [s[(1, 0)], s[(0, 1)]] {
                assert!(
                    (entry - expected).norm() <= 1e-12 * expected.norm(),
                    "{r1:e}, {r2:e}: {entry} != {expected}"
                );
            }
        }
    }

    #[test]
    fn references_at_opposite_ends_of_the_range_stay_finite() {
        let z = coupled();
        let (huge, tiny) = (1e308_f64, 1e-320_f64);
        // The limit of the two-port expression as R1 → ∞ and R2 → 0.
        let expected = z[(1, 0)] / z[(1, 1)] * (2.0 * (tiny.sqrt() / huge.sqrt()));
        for (references, open, short) in [([huge, tiny], 0, 1), ([tiny, huge], 1, 0)] {
            let s = s_parameters(&z, &references).unwrap();
            assert!((s[(open, open)] + 1.0).norm() < 1e-12, "{s}");
            assert!((s[(short, short)] - 1.0).norm() < 1e-12, "{s}");
            for entry in [s[(1, 0)], s[(0, 1)]] {
                // Both are subnormal, so only some digits survive.
                assert!((entry - expected).norm() <= 1e-6 * expected.norm(), "{s}");
            }
        }
        // Both references huge: the transmission is 2 Z21 / R.
        let s = s_parameters(&z, &[huge, huge]).unwrap();
        let expected = z[(1, 0)] / huge * 2.0;
        assert!(
            (s[(1, 0)] - expected).norm() <= 1e-6 * expected.norm(),
            "{s}"
        );
    }

    #[test]
    fn a_port_label_cannot_leave_its_comment_line() {
        assert_eq!(
            comment_text("a\n# Hz\r\tb\u{2028}é"),
            "a_# Hz__b__".to_string()
        );
    }
}
