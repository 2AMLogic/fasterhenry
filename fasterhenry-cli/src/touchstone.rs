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

/// Parses a `--touchstone-z0` value: one positive finite reference impedance
/// in ohms, or a comma-separated list of them in port order. The list's
/// length is checked against the problem by [`port_references`].
pub fn parse_references(spec: &str) -> Result<Vec<f64>, String> {
    spec.split(',')
        .enumerate()
        .map(|(index, entry)| {
            let text = entry.trim();
            match text.parse::<f64>() {
                Ok(ohms) if ohms.is_finite() && ohms > 0.0 => Ok(ohms),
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

/// The indices of `frequencies_hz` in increasing frequency order, or an
/// error naming a repeated frequency, which a Touchstone file cannot hold.
pub fn frequency_order(frequencies_hz: &[f64]) -> Result<Vec<usize>, String> {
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

/// `S` of the impedance matrix `z` for the per-port references
/// `references`, or `None` when it is singular or not finite.
fn s_parameters(z: &DMatrix<Complex<f64>>, references: &[f64]) -> Option<DMatrix<Complex<f64>>> {
    // With R = diag(Z0_i), S = F X F⁻¹ where (Z + R) X = Z − R. Solving in
    // ohms keeps an exact cancellation in Z + R exact, which dividing by
    // √Z0 · √Z0 first would round away.
    let mut sum = z.clone();
    let mut difference = z.clone();
    for (i, &z0) in references.iter().enumerate() {
        sum[(i, i)] += z0;
        difference[(i, i)] -= z0;
    }
    // Complex division squares the divisor's magnitude, so bring each row of
    // Z + R near one. That leaves X unchanged, and a power of two adds no
    // rounding.
    for i in 0..references.len() {
        let largest = sum.row(i).iter().fold(0.0_f64, |largest, entry| {
            largest.max(entry.re.abs()).max(entry.im.abs())
        });
        if largest > 0.0 && largest.is_finite() {
            let exponent = largest.log2().floor().clamp(-1022.0, 1022.0) as i32;
            let scale = 2.0_f64.powi(-exponent);
            sum.row_mut(i).apply(|entry| *entry *= scale);
            difference.row_mut(i).apply(|entry| *entry *= scale);
        }
    }
    let mut s = sum.lu().solve(&difference)?;
    for i in 0..s.nrows() {
        for j in 0..s.ncols() {
            s[(i, j)] *= references[i].sqrt() / references[j].sqrt();
        }
    }
    s.iter()
        .all(|entry| entry.re.is_finite() && entry.im.is_finite())
        .then_some(s)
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
/// A message: the references do not match the ports, the sweep repeats a
/// frequency, or `S` is singular or not finite at some frequency.
pub fn write_touchstone(result: &SweepResult, references: &[f64]) -> Result<String, String> {
    let n = result.ports.len();
    if n == 0 || references.len() != n {
        return Err(format!(
            "{} reference impedances for {n} ports",
            references.len()
        ));
    }
    let order = frequency_order(&result.frequencies_hz)?;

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
            .ok_or_else(|| format!("the S matrix is singular or not finite at {frequency:e} Hz"))?;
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
        assert!(s_parameters(&one(-64.0), &[64.0]).is_none());
        assert!(s_parameters(&one(f64::NAN), &[50.0]).is_none());
        assert!(s_parameters(&one(f64::INFINITY), &[50.0]).is_none());
        let matched = s_parameters(&one(50.0), &[50.0]).unwrap();
        assert!(matched[(0, 0)].norm() < 1e-15);
    }

    #[test]
    fn an_exact_cancellation_is_singular_at_the_default_reference() {
        // √50 · √50 is not 50 in f64.
        let z = DMatrix::from_element(1, 1, Complex::new(-DEFAULT_REFERENCE_OHM, 0.0));
        assert!(s_parameters(&z, &[DEFAULT_REFERENCE_OHM]).is_none());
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

    #[test]
    fn a_port_label_cannot_leave_its_comment_line() {
        assert_eq!(
            comment_text("a\n# Hz\r\tb\u{2028}é"),
            "a_# Hz__b__".to_string()
        );
    }
}
