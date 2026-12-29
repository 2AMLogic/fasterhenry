//! SPICE subcircuit export of an impedance matrix — the lumped stamp a
//! tool expects from an extraction run.
//!
//! # Method
//!
//! A port-pair impedance matrix at one frequency, `Z = R + jωL`, is
//! stamped as one branch per port carrying
//!
//! * a series inductor `L_i = L_ii` for the inductive part, coupled to the
//!   other port inductors by `K_ij = L_ij / sqrt(L_ii L_jj)` mutuals
//!   (SPICE `K` elements), and
//! * one current-controlled voltage source per matrix entry, `H_i_j`,
//!   transimpedance `R_ij`, sensing port `j`'s 0 V current meter — the
//!   resistive part, which coupled inductors cannot represent.
//!
//! The partial-inductance matrix is positive semidefinite, so
//! `|K_ij| ≤ 1` holds mathematically; floating-point may land a hair
//! above 1, which is clamped to `±(1 − 1e-12)`. At DC (`f = 0`) the
//! inductors are undefined and the netlist is purely resistive (the
//! inductors become wires, the `K` lines are omitted).
//!
//! # Broadband export
//!
//! [`write_broadband_subckt`] writes the modal circuit of
//! [`fasterhenry::solve::broadband`] instead, valid over a band: port `j`'s
//! branch is its inductor, the port resistances (`H_j_k`) and the mode
//! resistances (`Hm_j_i`) in series with `vsense<j>`; mode `i` is a loop from
//! node `0` through `Rm<i>` (1 Ω), `Lm<i>` (`λ`), the sources `Hp_i_j` and
//! the meter `vmode<i>`; `K_j_k` couples ports, `Km_i_j` a mode to a port.
//! A mode without inductance has no `Lm` and no `Km`.
//!
//! Port `i` occupies external nodes `p<i>` (positive) and `n<i>`
//! (negative); current into `p<i>` is the positive port current. The
//! controlling meters are named `vsense<i>`.

use std::fmt::Write;
use std::path::Path;

use fasterhenry::{BroadbandCircuit, SweepResult};
use nalgebra::DMatrix;

/// The subcircuit name used when an input path has no usable file stem.
pub const FALLBACK_SUBCKT_NAME: &str = "fasterhenry";

/// The subcircuit name the CLI derives from an input path: the file stem,
/// with every character outside ASCII `[A-Za-z0-9_]` (whitespace, control
/// characters, punctuation including `.`, any non-ASCII character)
/// replaced by one `_`, so the result is always a single netlist token.
/// A stem that is missing or empty yields [`FALLBACK_SUBCKT_NAME`]. A stem
/// that is not valid UTF-8 is read lossily first, so the mapping stays
/// deterministic. Simple stems such as `spiral` pass through unchanged.
pub fn subckt_name_from_path(path: &Path) -> String {
    let name: String = path
        .file_stem()
        .map(|stem| stem.to_string_lossy())
        .unwrap_or_default()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if name.is_empty() {
        FALLBACK_SUBCKT_NAME.to_owned()
    } else {
        name
    }
}

/// Writes the subcircuit for `result` at frequency index `frequency`:
/// `.subckt <name>` … `.ends`. Returns the text.
pub fn write_spice_subckt(result: &SweepResult, frequency: usize, name: &str) -> String {
    let n = result.ports.len();
    let f = result.frequencies_hz[frequency];
    let z = &result.impedance_ohm[frequency];
    let omega = std::f64::consts::TAU * f;

    let resistance = |i: usize, j: usize| z[(i, j)].re;
    let inductance = |i: usize, j: usize| z[(i, j)].im / omega;

    let mut out = String::new();
    let ports: Vec<String> = (0..n).map(|i| format!("p{} n{}", i + 1, i + 1)).collect();
    let _ = writeln!(out, "* fasterhenry SPICE export: {name} at {f:.17e} Hz");
    let _ = writeln!(
        out,
        "* port current is positive into p<i>; Z from the R (H sources) and L (coupled inductors) stamps"
    );
    let _ = writeln!(out, ".subckt {name} {}", ports.join(" "));

    // One branch per port, all elements in series:
    //   p<i> -- L<i> -- H_i_1 -- H_i_2 -- … -- vsense<i> -- n<i>
    // The intermediate nodes exist only to chain the elements.
    for i in 0..n {
        let l = if f > 0.0 { inductance(i, i) } else { 0.0 };
        let _ = writeln!(out, "L{} p{} a{}_0 {:.17e}", i + 1, i + 1, i, l);
        let mut node = format!("a{}_0", i);
        for j in 0..n {
            let r = resistance(i, j);
            if r != 0.0 {
                let next = format!("a{}_{}", i, j + 1);
                let _ = writeln!(
                    out,
                    "H{}_{} {node} {next} vsense{} {:.17e}",
                    i + 1,
                    j + 1,
                    j + 1,
                    r
                );
                node = next;
            }
        }
        let _ = writeln!(out, "vsense{} {node} n{} 0", i + 1, i + 1);
    }

    // Mutual couplings between the port inductors.
    if f > 0.0 {
        for i in 0..n {
            for j in (i + 1)..n {
                let denominator = (inductance(i, i) * inductance(j, j)).sqrt();
                let coupling = (inductance(i, j) / denominator).clamp(-(1.0 - 1e-12), 1.0 - 1e-12);
                let _ = writeln!(
                    out,
                    "K{}_{} L{} L{} {:.17e}",
                    i + 1,
                    j + 1,
                    i + 1,
                    j + 1,
                    coupling
                );
            }
        }
    }

    let _ = writeln!(out, ".ends {name}");
    out
}

/// Writes the broadband subcircuit `.subckt <name>` … `.ends` for `built`
/// (see the [module documentation](self)). Returns the text.
pub fn write_broadband_subckt(built: &BroadbandCircuit, name: &str) -> String {
    let circuit = &built.circuit;
    let mut out = format!(
        "* fasterhenry broadband SPICE export: {name}\n* {}\n\
         * error: max |dZ_jk| / sqrt(|Z_jj Z_kk|) of the complex impedance, sampled over the band\n",
        broadband_summary(built)
    );
    write_modal_subckt(
        &mut out,
        name,
        &Stamp {
            r: circuit.port_resistance(),
            l: circuit.port_inductance(),
            u: circuit.coupling_resistance(),
            w: circuit.coupling_inductance(),
            lambda: circuit.time_constants(),
        },
    );
    out
}

/// The matrices of a [`ModeCircuit`](fasterhenry::ModeCircuit).
struct Stamp<'a> {
    r: &'a DMatrix<f64>,
    l: &'a DMatrix<f64>,
    u: &'a DMatrix<f64>,
    w: &'a DMatrix<f64>,
    lambda: &'a [f64],
}

fn write_modal_subckt(out: &mut String, name: &str, stamp: &Stamp<'_>) {
    let &Stamp { r, l, u, w, lambda } = stamp;
    let n = r.nrows();
    let ports: Vec<String> = (0..n).map(|i| format!("p{} n{}", i + 1, i + 1)).collect();
    let _ = writeln!(out, ".subckt {name} {}", ports.join(" "));

    for j in 0..n {
        let _ = writeln!(out, "L{} p{} a{j}_0 {:.17e}", j + 1, j + 1, l[(j, j)]);
        let mut chain = Chain::new(out, format!("a{j}_"));
        for k in 0..n {
            chain.source(
                &format!("H_{}_{}", j + 1, k + 1),
                &format!("vsense{}", k + 1),
                r[(j, k)],
            );
        }
        for i in 0..lambda.len() {
            chain.source(
                &format!("Hm_{}_{}", j + 1, i + 1),
                &format!("vmode{}", i + 1),
                u[(i, j)],
            );
        }
        let node = chain.node();
        let _ = writeln!(out, "vsense{} {node} n{} 0", j + 1, j + 1);
    }

    for (i, &lambda) in lambda.iter().enumerate() {
        let mode = i + 1;
        let _ = writeln!(out, "Rm{mode} 0 b{i}_0 1");
        let mut chain = Chain::new(out, format!("b{i}_"));
        if lambda > 0.0 {
            let next = chain.next_node();
            let _ = writeln!(chain.out, "Lm{mode} b{i}_0 {next} {lambda:.17e}");
        }
        for j in 0..n {
            chain.source(
                &format!("Hp_{mode}_{}", j + 1),
                &format!("vsense{}", j + 1),
                u[(i, j)],
            );
        }
        let node = chain.node();
        let _ = writeln!(out, "vmode{mode} {node} 0 0");
    }

    let mut couple = |element: String, a: String, b: String, mutual: f64, product: f64| {
        if mutual != 0.0 {
            let k = mutual / product.sqrt();
            let _ = writeln!(out, "{element} {a} {b} {k:.17e}");
        }
    };
    for j in 0..n {
        for k in (j + 1)..n {
            couple(
                format!("K_{}_{}", j + 1, k + 1),
                format!("L{}", j + 1),
                format!("L{}", k + 1),
                l[(j, k)],
                l[(j, j)] * l[(k, k)],
            );
        }
    }
    for (i, &lambda) in lambda.iter().enumerate() {
        for j in 0..n {
            couple(
                format!("Km_{}_{}", i + 1, j + 1),
                format!("Lm{}", i + 1),
                format!("L{}", j + 1),
                w[(i, j)],
                lambda * l[(j, j)],
            );
        }
    }

    let _ = writeln!(out, ".ends {name}");
}

/// The modes kept, the band and the largest error over it, in one line: the
/// netlist header's and stderr's.
pub fn broadband_summary(built: &BroadbandCircuit) -> String {
    format!(
        "kept {} of {} modes; band {:e} to {:e} Hz; largest relative error {:.3e} \
         (requested {:e})",
        built.circuit.time_constants().len(),
        built.total_modes,
        built.band_hz.0,
        built.band_hz.1,
        built.max_error,
        built.tolerance
    )
}

/// Elements in series, on the nodes `<prefix>0`, `<prefix>1`, ….
struct Chain<'a> {
    out: &'a mut String,
    prefix: String,
    last: usize,
}

impl<'a> Chain<'a> {
    fn new(out: &'a mut String, prefix: String) -> Self {
        Self {
            out,
            prefix,
            last: 0,
        }
    }

    fn node(&self) -> String {
        format!("{}{}", self.prefix, self.last)
    }

    fn next_node(&mut self) -> String {
        self.last += 1;
        self.node()
    }

    /// A current-controlled voltage source; none for a zero transimpedance.
    fn source(&mut self, element: &str, meter: &str, ohms: f64) {
        if ohms != 0.0 {
            let from = self.node();
            let to = self.next_node();
            let _ = writeln!(self.out, "{element} {from} {to} {meter} {ohms:.17e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name(path: &str) -> String {
        subckt_name_from_path(Path::new(path))
    }

    #[test]
    fn simple_stems_are_unchanged() {
        assert_eq!(name("spiral.inp"), "spiral");
        assert_eq!(name("dir/two_turn_2.json"), "two_turn_2");
    }

    #[test]
    fn unsafe_characters_become_underscores() {
        assert_eq!(name("my coil.inp"), "my_coil");
        assert_eq!(name("a\tb\nc.inp"), "a_b_c");
        assert_eq!(name("v1.2-final(x).inp"), "v1_2_final_x_");
        assert_eq!(name("bobine\u{e9}.inp"), "bobine_");
        assert_eq!(name("\u{7dda}\u{5708}.inp"), "__");
        assert_eq!(name("x\n.ends\n.subckt evil.inp"), "x__ends__subckt_evil");
    }

    /// A mode without inductance is a resistive loop: no `Lm`, and no `Km`
    /// naming the inductor that is not there.
    #[test]
    fn a_mode_without_inductance_writes_no_inductor_and_no_coupling() {
        let matrix = |rows, v: &[f64]| DMatrix::from_row_slice(rows, 1, v);
        let mut out = String::new();
        write_modal_subckt(
            &mut out,
            "zero",
            &Stamp {
                r: &matrix(1, &[2.0]),
                l: &matrix(1, &[1e-9]),
                u: &matrix(2, &[0.5, 0.25]),
                w: &matrix(2, &[0.0, 1e-10]),
                lambda: &[0.0, 1e-10],
            },
        );
        assert!(
            out.contains("Rm1 0 b0_0 1\nHp_1_1 b0_0 b0_1 vsense1 "),
            "{out}"
        );
        assert!(out.contains("vmode1 b0_1 0 0\n"), "{out}");
        assert!(!out.contains("Lm1 ") && !out.contains("Km_1_"), "{out}");
        assert!(
            out.contains("Lm2 ") && out.contains("Km_2_1 Lm2 L1 "),
            "{out}"
        );
        assert!(!out.contains("inf") && !out.contains("NaN"), "{out}");
    }

    #[test]
    fn missing_stem_falls_back() {
        assert_eq!(name(""), FALLBACK_SUBCKT_NAME);
        assert_eq!(name("/"), FALLBACK_SUBCKT_NAME);
        assert_eq!(name(".."), FALLBACK_SUBCKT_NAME);
    }
}
