//! WebAssembly (`wasm32-wasip1`) JSON request/response solver for the
//! `fasterhenry.org/workbench/` interactive PEEC & 3-D current-crowding
//! instrument.
//!
//! Pure safe Rust (`#![forbid(unsafe_code)]`), reusing `fasterhenry` and
//! `fasterhenry-cli` directly in memory with zero additional third-party
//! crates.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

use std::path::Path;
use std::time::Instant;

use fasterhenry::{
    unit_excitation, ConductorPeak, Counts, Port, PowerBalance, Solver, SolverChoice, VERSION,
};
use fasterhenry_cli::inp::{self, ParseOptions};
use fasterhenry_cli::materials::{Conductivity, ConductivityReport};
use fasterhenry_cli::spice::{subckt_name_from_path, write_spice_subckt, FALLBACK_SUBCKT_NAME};
use fasterhenry_cli::{assemble_system, currents_block, currents_frequency_summary, Problem};
use num_complex::Complex;
use serde::{Deserialize, Serialize};

/// Default upper bound on filament count for interactive browser solves.
pub const DEFAULT_MAX_FILAMENTS: usize = 4_000;

/// One in-memory PEEC extraction and 3-D current-density solve request.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct SolveRequest {
    /// FastHenry-format `.inp` deck text. Mutually exclusive with `problem`.
    #[serde(default)]
    pub deck: Option<String>,
    /// JSON `Problem` document. Mutually exclusive with `deck`.
    #[serde(default)]
    pub problem: Option<Problem>,
    /// Optional conductivity model (temperature + nanoscale Cu/Ru/Co surface
    /// and grain-boundary scattering), applied even when the geometry comes
    /// from `deck`.
    #[serde(default)]
    pub conductivity: Option<Conductivity>,
    /// Optional frequency list (Hz) overriding the deck's `.freq` sweep.
    #[serde(default)]
    pub frequencies_hz: Option<Vec<f64>>,
    /// Optional port-current excitation phasors `[re, im]` in amperes.
    /// Defaults to `unit_excitation(ports)` (1 A into port 1, others open).
    #[serde(default)]
    pub excitation: Option<Vec<[f64; 2]>>,
    /// Parse `.inp` decks under `--fasthenry-compat` rules.
    #[serde(default)]
    pub fasthenry_compat: bool,
    /// Solver path (`auto`, `dense`, or `iterative`).
    #[serde(default)]
    pub solver: SolverChoice,
    /// Subcircuit identifier for SPICE `.subckt` generation.
    #[serde(default)]
    pub subckt_name: Option<String>,
    /// Maximum filaments allowed for an interactive browser run.
    #[serde(default)]
    pub max_filaments: Option<usize>,
}

/// Oriented 3-D rectangular box of one discretized PEEC filament, in SI metres.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct FilamentBox {
    /// Start point of the filament centreline (metres).
    pub start: [f32; 3],
    /// End point of the filament centreline (metres).
    pub end: [f32; 3],
    /// Unit vector along the cross-section width.
    pub width_dir: [f32; 3],
    /// Unit vector along the cross-section height.
    pub height_dir: [f32; 3],
    /// Cross-section width (metres).
    pub width: f32,
    /// Cross-section height (metres).
    pub height: f32,
    /// Parent segment index.
    pub segment: u32,
    /// Connected-component conductor index.
    pub conductor: u32,
}

/// Stage wall-clock timings in milliseconds.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct TimingMs {
    /// Partial-inductance matrix or pFFT operator setup time (ms).
    pub inductance_ms: f64,
    /// Total mesh assembly time including inductance setup (ms).
    pub assembly_ms: f64,
    /// Multi-frequency impedance sweep time (ms).
    pub sweep_ms: f64,
    /// Per-filament current density solve time across all frequencies (ms).
    pub currents_ms: f64,
    /// End-to-end solve wall time (ms).
    pub total_ms: f64,
}

/// Per-frequency impedance matrix, filament current distribution, and SPICE stamp.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct FrequencyFrame {
    /// Frequency in hertz.
    pub frequency_hz: f64,
    /// Port impedance matrix `Z(ω)` (`n_ports × n_ports` of `[re, im]` ohms).
    pub z_ohm: Vec<Vec<[f64; 2]>>,
    /// Port input power vs summed filament dissipation.
    pub power_balance: PowerBalance,
    /// Peak `|J|` per conductor at this frequency.
    pub conductors: Vec<ConductorPeak>,
    /// Current density magnitude `|J|` (`A/m²`) for each filament.
    pub j_abs: Vec<f32>,
    /// Real part of phasor current (`A`) along each filament (`start -> end`).
    pub i_re: Vec<f32>,
    /// Imaginary part of phasor current (`A`) along each filament.
    pub i_im: Vec<f32>,
    /// Time-average dissipated power (`W`) in each filament.
    pub power_w: Vec<f32>,
    /// Exact `ngspice`-compatible lumped `.subckt` stamp at this frequency.
    pub spice_subckt: String,
}

/// Successful extraction payload returned to the browser Web Worker.
#[derive(Clone, Debug, Serialize)]
pub struct SolvePayload {
    /// Engine crate version.
    pub version: &'static str,
    /// Solver path that ran (`dense` or `iterative`).
    pub solver: Solver,
    /// Problem dimensions (nodes, segments, filaments, loops, ports).
    pub counts: Counts,
    /// Stage timings in milliseconds.
    pub timing_ms: TimingMs,
    /// Non-fatal deck parse or coupling-truncation warnings.
    pub warnings: Vec<String>,
    /// Resolved conductivity report when a temperature/nanoscale model ran.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub conductivity_report: Option<ConductivityReport>,
    /// Port definitions.
    pub ports: Vec<Port>,
    /// Solved frequencies in hertz.
    pub frequencies_hz: Vec<f64>,
    /// 3-D filament boxes in `filaments()` order.
    pub filaments: Vec<FilamentBox>,
    /// Per-frequency impedance, `|J|` field, power balance, and `.subckt`.
    pub by_frequency: Vec<FrequencyFrame>,
    /// Canonical `fasterhenry` CLI JSON document for 1-click export.
    pub cli_json: serde_json::Value,
}

/// Envelope returned on stdout for every solve invocation.
#[derive(Clone, Debug, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum SolveResponse {
    /// Extraction succeeded.
    Ok(Box<SolvePayload>),
    /// Input or solver error with a human-readable diagnostic.
    Error {
        /// Diagnostic message.
        error: String,
    },
}

/// Executes a [`SolveRequest`] completely in memory and returns a JSON-ready
/// [`SolveResponse`].
pub fn solve_request(req: SolveRequest) -> SolveResponse {
    match run_inner(req) {
        Ok(payload) => SolveResponse::Ok(Box::new(payload)),
        Err(error) => SolveResponse::Error { error },
    }
}

/// Parses a JSON [`SolveRequest`] string and serializes the [`SolveResponse`].
pub fn solve_json_str(input: &str) -> String {
    let response = match serde_json::from_str::<SolveRequest>(input) {
        Ok(req) => solve_request(req),
        Err(err) => SolveResponse::Error {
            error: format!("invalid workbench request JSON: {err}"),
        },
    };
    serde_json::to_string(&response).unwrap_or_else(|err| {
        format!(
            "{{\"status\":\"error\",\"error\":\"serialization failure: {}\"}}",
            err
        )
    })
}

fn run_inner(req: SolveRequest) -> Result<SolvePayload, String> {
    let total_start = Instant::now();
    let mut warnings = Vec::new();

    let mut problem = match (req.deck, req.problem) {
        (Some(deck_text), None) => {
            let options = ParseOptions {
                fasthenry_compat: req.fasthenry_compat,
            };
            let (deck, parse_warnings) = inp::parse_with_options_reporting(&deck_text, options)
                .map_err(|e| e.to_string())?;
            warnings.extend(parse_warnings.iter().map(ToString::to_string));
            Problem::from(deck)
        }
        (None, Some(problem)) => problem,
        (Some(_), Some(_)) => {
            return Err("provide either `deck` or `problem`, not both".to_string());
        }
        (None, None) => {
            return Err("request is missing `deck` or `problem`".to_string());
        }
    };

    if let Some(conductivity) = req.conductivity {
        problem.conductivity = Some(conductivity);
    }

    let frequencies = req
        .frequencies_hz
        .unwrap_or_else(|| problem.frequencies_hz.clone());
    if frequencies.is_empty() {
        return Err(
            "no frequencies: add a `.freq` line to the deck or specify sweep frequencies"
                .to_string(),
        );
    }
    if problem.ports.is_empty() {
        return Err("no ports: add at least one `.external` port to the deck".to_string());
    }

    // Counted before the planes are built: a few bytes of JSON can ask for
    // more bars than the module has memory for.
    let filament_count = problem.resolved_filament_count()?;
    let max_filaments = req.max_filaments.unwrap_or(DEFAULT_MAX_FILAMENTS);
    if filament_count > max_filaments {
        return Err(format!(
            "geometry discretizes to {filament_count} filaments, exceeding the browser interactive \
             cap of {max_filaments} filaments; reduce nwinc/nhinc or plane mesh counts, or run \
             `fasterhenry` natively"
        ));
    }

    let (problem, conductivity_report) = problem.resolved()?;
    let system = assemble_system(&problem, req.solver)?;

    warnings.extend(system.warnings());
    // One reduction serves the sweep and the currents of a long dense sweep.
    let (sweep_result, sweep_currents) = system.sweep_for_currents(&frequencies)?;

    let n_ports = problem.ports.len();
    let excitation: Vec<Complex<f64>> = match req.excitation {
        Some(raw) => {
            if raw.len() != n_ports {
                return Err(format!(
                    "excitation has {} entries, but geometry declares {n_ports} port(s)",
                    raw.len()
                ));
            }
            raw.into_iter()
                .map(|[re, im]| Complex::new(re, im))
                .collect()
        }
        None => unit_excitation(n_ports),
    };

    let subckt_name = req
        .subckt_name
        .as_deref()
        .map(|s| subckt_name_from_path(Path::new(&format!("{s}.inp"))))
        .unwrap_or_else(|| FALLBACK_SUBCKT_NAME.to_owned());

    let currents_start = Instant::now();
    let raw_filaments = system.filaments();
    let mut filament_boxes = Vec::with_capacity(raw_filaments.len());
    let mut by_frequency = Vec::with_capacity(frequencies.len());
    let mut cli_currents_blocks = Vec::with_capacity(frequencies.len());

    for (k, &freq) in frequencies.iter().enumerate() {
        let sol = sweep_currents.currents(freq, &excitation)?;
        if k == 0 {
            for (f_geom, f_cur) in raw_filaments.iter().zip(&sol.filaments) {
                let s = f_geom.start();
                let e = f_geom.end();
                let wd = f_geom.width_dir();
                let hd = f_geom.height_dir();
                filament_boxes.push(FilamentBox {
                    start: [s.x as f32, s.y as f32, s.z as f32],
                    end: [e.x as f32, e.y as f32, e.z as f32],
                    width_dir: [wd.x as f32, wd.y as f32, wd.z as f32],
                    height_dir: [hd.x as f32, hd.y as f32, hd.z as f32],
                    width: f_geom.width() as f32,
                    height: f_geom.height() as f32,
                    segment: f_cur.segment as u32,
                    conductor: f_cur.conductor as u32,
                });
            }
        }

        let z_mat = &sweep_result.impedance_ohm[k];
        let mut z_ohm = Vec::with_capacity(n_ports);
        for r in 0..n_ports {
            let mut row = Vec::with_capacity(n_ports);
            for c in 0..n_ports {
                let entry = z_mat[(r, c)];
                row.push([entry.re, entry.im]);
            }
            z_ohm.push(row);
        }

        let mut j_abs = Vec::with_capacity(sol.filaments.len());
        let mut i_re = Vec::with_capacity(sol.filaments.len());
        let mut i_im = Vec::with_capacity(sol.filaments.len());
        let mut power_w = Vec::with_capacity(sol.filaments.len());
        for fc in &sol.filaments {
            j_abs.push(fc.current_density as f32);
            i_re.push(fc.current.re as f32);
            i_im.push(fc.current.im as f32);
            power_w.push(fc.power_w as f32);
        }

        cli_currents_blocks.push(currents_frequency_summary(&sol));

        let spice_subckt = write_spice_subckt(&sweep_result, k, &subckt_name);
        by_frequency.push(FrequencyFrame {
            frequency_hz: freq,
            z_ohm,
            power_balance: sol.power_balance,
            conductors: sol.conductors,
            j_abs,
            i_re,
            i_im,
            power_w,
            spice_subckt,
        });
    }
    let currents_ms = currents_start.elapsed().as_secs_f64() * 1e3;

    let mut cli_json = serde_json::to_value(&sweep_result).map_err(|e| e.to_string())?;
    if let Some(obj) = cli_json.as_object_mut() {
        obj.insert(
            "currents".to_owned(),
            currents_block(&excitation, cli_currents_blocks),
        );
        if let Some(ref report) = conductivity_report {
            obj.insert(
                "conductivity".to_owned(),
                serde_json::to_value(report).map_err(|e| e.to_string())?,
            );
        }
    }

    let (inductance_ms, assembly_ms, sweep_ms) = match sweep_result.provenance.timing {
        Some(t) => (t.inductance_s * 1e3, t.assembly_s * 1e3, t.solve_s * 1e3),
        None => (0.0, 0.0, 0.0),
    };
    let timing_ms = TimingMs {
        inductance_ms,
        assembly_ms,
        sweep_ms,
        currents_ms,
        total_ms: total_start.elapsed().as_secs_f64() * 1e3,
    };

    Ok(SolvePayload {
        version: VERSION,
        solver: system.solver(),
        counts: sweep_result.provenance.counts,
        timing_ms,
        warnings,
        conductivity_report,
        ports: sweep_result.ports,
        frequencies_hz: sweep_result.frequencies_hz,
        filaments: filament_boxes,
        by_frequency,
        cli_json,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use fasterhenry_cli::materials::{Assignment, Material};

    #[test]
    fn json_problem_meshes_planes_before_the_browser_cap() {
        let problem: serde_json::Value =
            serde_json::from_str(include_str!("../../fasterhenry-cli/tests/data/plane.json"))
                .unwrap();
        let solve = |cap| {
            let request = serde_json::json!({"problem": problem, "max_filaments": cap});
            serde_json::from_str::<serde_json::Value>(&solve_json_str(&request.to_string()))
                .unwrap()
        };
        let refused = solve(37);
        assert!(
            refused["error"].as_str().unwrap().contains("38 filaments"),
            "{refused}"
        );
        let solved = solve(38);
        assert_eq!(solved["status"], "ok", "{solved}");
        assert_eq!(solved["counts"]["segments"], 38);
        assert_eq!(solved["filaments"].as_array().unwrap().len(), 38);
    }

    #[test]
    fn oversized_plane_is_refused_before_it_is_built() {
        let mut problem: serde_json::Value =
            serde_json::from_str(include_str!("../../fasterhenry-cli/tests/data/plane.json"))
                .unwrap();
        problem["planes"][0]["nx"] = 400.into();
        problem["planes"][0]["ny"] = 400.into();
        // Only expansion can report this, so the cap error below shows that
        // the planes were never expanded.
        problem["plane_connections"][0]["equipotential"] = 7.into();
        let request = serde_json::json!({ "problem": problem });
        let response: serde_json::Value =
            serde_json::from_str(&solve_json_str(&request.to_string())).unwrap();
        let error = response["error"].as_str().unwrap();
        assert!(error.contains("browser interactive cap"), "{error}");
    }

    /// The `currents` block is the CLI's, for either path and either
    /// excitation — and whether the dense sweep is short enough to stay on
    /// the direct path or long enough to prepare the modal reduction (issue
    /// #509), which both front ends do once, for the impedances and the
    /// currents together.
    #[test]
    fn cli_json_exports_numeric_excitation_pairs_in_port_order() {
        let deck = include_str!("../../fasterhenry-cli/tests/data/twobar.inp");
        let problem = Problem::from(inp::parse(deck).unwrap());
        let quadrature = [[1.0, 0.0], [0.0, 1.0]];
        let long: Vec<f64> = (0..fasterhenry::MODAL_CROSSOVER_FREQUENCIES + 4)
            .map(|k| 10f64.powi(k as i32 / 2) * if k % 2 == 1 { 3.0 } else { 1.0 })
            .collect();
        for frequencies in [vec![1e6, 1e8, 1e9], long] {
            for (excitation, expected) in [
                (Some(quadrature.to_vec()), quadrature),
                (None, [[1.0, 0.0], [0.0, 0.0]]),
            ] {
                let phasors = excitation.as_ref().map(|pairs| {
                    pairs
                        .iter()
                        .map(|&[re, im]| Complex::new(re, im))
                        .collect::<Vec<_>>()
                });
                for solver in [SolverChoice::Dense, SolverChoice::Iterative] {
                    let resp = solve_request(SolveRequest {
                        deck: Some(deck.to_owned()),
                        frequencies_hz: Some(frequencies.clone()),
                        excitation: excitation.clone(),
                        solver,
                        ..SolveRequest::default()
                    });
                    let SolveResponse::Ok(payload) = resp else {
                        panic!("expected Ok, got {resp:?}");
                    };
                    assert_eq!(
                        payload.cli_json["currents"]["excitation"],
                        serde_json::json!(expected)
                    );
                    let (_, _, cli_block) = fasterhenry_cli::run_with_currents_excitation(
                        &problem,
                        Some(frequencies.clone()),
                        solver,
                        phasors.as_deref(),
                        &mut Vec::new(),
                    )
                    .unwrap();
                    assert_eq!(
                        cli_block["by_frequency"].as_array().unwrap().len(),
                        frequencies.len()
                    );
                    assert_eq!(
                        payload.cli_json["currents"], cli_block,
                        "{solver:?}, excitation {excitation:?}, {frequencies:?}"
                    );
                }
            }
        }
    }

    /// Two traces one extent apart whose `.couples` drops their mutual
    /// term: a dense-path problem, which says so, and one the iterative
    /// path refuses.
    fn truncating_deck() -> &'static str {
        "\
.units mm
.default sigma=5.8e4 z=0 w=0.2 h=0.035
na1 x=0 y=0
na2 x=10 y=0
nb1 x=0 y=1
nb2 x=10 y=1
ea na1 na2 group=left
eb nb1 nb2 group=right
.external na1 na2 A
.external nb1 nb2 B
.couples left
.freq fmin=1e9 fmax=1e9 ndec=1
.end
"
    }

    /// The solve paths are the CLI's: a truncating deck runs dense and
    /// reports the truncation warning the CLI reports, and asking for the
    /// iterative path is refused in the CLI's words.
    #[test]
    fn truncation_warns_on_the_dense_path_and_refuses_the_iterative_one() {
        let deck = truncating_deck();
        let problem = Problem::from(inp::parse(deck).unwrap());
        let SolveResponse::Ok(payload) = solve_request(SolveRequest {
            deck: Some(deck.to_owned()),
            ..SolveRequest::default()
        }) else {
            panic!("expected Ok");
        };
        assert_eq!(payload.solver, Solver::Dense);
        let (_, cli_warnings) = fasterhenry_cli::run_reporting(&problem, None).unwrap();
        assert_eq!(cli_warnings.len(), 1, "{cli_warnings:?}");
        assert_eq!(payload.warnings, cli_warnings);

        let SolveResponse::Error { error } = solve_request(SolveRequest {
            deck: Some(deck.to_owned()),
            solver: SolverChoice::Iterative,
            ..SolveRequest::default()
        }) else {
            panic!("expected Error");
        };
        assert_eq!(
            error,
            fasterhenry_cli::solver_for(&problem, SolverChoice::Iterative).unwrap_err()
        );
    }

    /// The browser cap is checked before anything is assembled: a request
    /// over its cap is refused in the cap's words even when its solve path
    /// would be refused too, since that path is chosen inside the assembly
    /// the cap precedes.
    #[test]
    fn browser_cap_rejects_an_oversized_request_before_assembly() {
        let SolveResponse::Error { error } = solve_request(SolveRequest {
            deck: Some(truncating_deck().to_owned()),
            solver: SolverChoice::Iterative,
            max_filaments: Some(1),
            ..SolveRequest::default()
        }) else {
            panic!("expected Error");
        };
        assert!(
            error.contains("exceeding the browser interactive cap of 1"),
            "{error}"
        );
        assert!(!error.contains(".couples"), "{error}");
    }

    #[test]
    fn solves_two_turn_spiral_and_emits_filaments_and_spice() {
        let deck = include_str!("../../fasterhenry-cli/tests/data/spiral.inp");
        let resp = solve_request(SolveRequest {
            deck: Some(deck.to_owned()),
            frequencies_hz: Some(vec![1e6, 1e9]),
            subckt_name: Some("spiral".to_owned()),
            ..SolveRequest::default()
        });
        let SolveResponse::Ok(payload) = resp else {
            panic!("expected Ok, got {resp:?}");
        };
        assert_eq!(payload.counts.filaments, 48);
        assert_eq!(payload.filaments.len(), 48);
        assert_eq!(payload.by_frequency.len(), 2);
        let f0 = &payload.by_frequency[0];
        let f1 = &payload.by_frequency[1];
        assert!(
            f1.z_ohm[0][0][0] > f0.z_ohm[0][0][0],
            "skin effect raises R"
        );
        assert!(f0.power_balance.relative_residual < 1e-9);
        assert!(f1.spice_subckt.contains(".subckt spiral p1 n1"));
        assert_eq!(f1.j_abs.len(), 48);
    }

    #[test]
    fn differential_busbar_excitation_and_nanoscale_cu_conductivity_work() {
        let deck = "\
.units um
.default sigma=5.8e1 nwinc=3 nhinc=2
n1 x=0 y=0 z=0
n2 x=50 y=0 z=0
e1 n1 n2 w=0.068 h=0.045
.external n1 n2 line
.freq fmin=1e8 fmax=1e10 ndec=1
.end
";
        let resp = solve_request(SolveRequest {
            deck: Some(deck.to_owned()),
            conductivity: Some(Conductivity {
                temperature_k: 358.15,
                reference_temperature_k: 293.15,
                size_effects: true,
                segments: vec![Some(Assignment {
                    material: Material::Cu,
                    alpha_per_k: Some(0.003_947),
                })],
            }),
            ..SolveRequest::default()
        });
        let SolveResponse::Ok(payload) = resp else {
            panic!("expected Ok, got {resp:?}");
        };
        let report = payload
            .conductivity_report
            .expect("conductivity report present");
        assert!(
            report.segments[0].size_resistivity_ratio > 2.0,
            "68x45 nm Cu wire has >2x Chawla size resistivity ratio"
        );
    }

    #[test]
    fn slotted_plane_has_higher_loop_inductance_than_solid_plane() {
        let mk = |with_hole: bool| {
            let hole = if with_hole {
                ".hole Gp 4.6 0.0 5.4 6.8\n"
            } else {
                ""
            };
            format!(
                "\
.units mm
.default sigma=5.8e4
Gp 0 0 0.0175 10 8 0.0175 0.035 nx=20 ny=16
{hole}.contact Gp 0.5 1.0 1.5 2.0
.contact Gp 8.5 1.0 9.5 2.0
Np x=1 y=1.5 z=0.18
Nn x=1 y=1.5 z=0
Nt2 x=9 y=1.5 z=0.18
Nl2 x=9 y=1.5 z=0
Etrace Np Nt2 w=0.28 h=0.035 nwinc=3 nhinc=2
Evia2 Nt2 Nl2 w=0.2 h=0.2
.external Np Nn loop
.freq fmin=1e8 fmax=1e9 ndec=1
.end
"
            )
        };
        let solid = match solve_request(SolveRequest {
            deck: Some(mk(false)),
            ..SolveRequest::default()
        }) {
            SolveResponse::Ok(p) => p,
            SolveResponse::Error { error } => panic!("solid failed: {error}"),
        };
        let slotted = match solve_request(SolveRequest {
            deck: Some(mk(true)),
            ..SolveRequest::default()
        }) {
            SolveResponse::Ok(p) => p,
            SolveResponse::Error { error } => panic!("slotted failed: {error}"),
        };
        let omega = std::f64::consts::TAU * 1e9;
        let l_solid_nh = solid.by_frequency[1].z_ohm[0][0][1] / omega * 1e9;
        let l_slotted_nh = slotted.by_frequency[1].z_ohm[0][0][1] / omega * 1e9;
        eprintln!("plane loop L @ 1 GHz: solid={l_solid_nh:.3} nH, slotted={l_slotted_nh:.3} nH");
        assert!(
            l_slotted_nh > l_solid_nh * 1.4,
            "expected slot detour inductance jump: solid={l_solid_nh:.2} nH, slotted={l_slotted_nh:.2} nH"
        );
    }
}
