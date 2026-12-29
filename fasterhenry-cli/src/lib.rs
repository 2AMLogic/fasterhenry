//! The `fasterhenry` command-line front end: FastHenry-format `.inp` decks
//! (the public file format) or JSON problem documents in, JSON out.
//!
//! The binary logic lives in this library so the tests can drive it without
//! spawning a process; `src/main.rs` is a thin wrapper.
//!
//! A JSON problem document may declare a conductivity model — a run
//! temperature, and nanoscale size effects for copper, ruthenium and cobalt
//! — that replaces assigned segments' σ before the solve; see
//! [`materials`].

#![forbid(unsafe_code)]

pub mod cli;
pub mod inp;
pub mod mat;
pub mod materials;
pub mod outputs;
pub mod problem;
pub mod spice;
pub mod touchstone;

pub use problem::Problem;

use std::path::Path;

use fasterhenry::{
    BroadbandCircuit, CurrentSolution, Filament, IterativeParams, IterativeSystem, MeshSystem,
    ModalReduction, Solver, SolverChoice, SweepResult,
};
use num_complex::Complex;

/// Reads a problem from a file: `.inp`/`.fh` decks by extension, anything
/// else as a JSON problem document. Decks are read with the default
/// [`inp::ParseOptions`]; see [`read_inputs_with`].
pub fn read_inputs(path: &Path) -> Result<Problem, String> {
    read_inputs_with(path, inp::ParseOptions::default())
}

/// [`read_inputs`], reading a deck under `options` (for example
/// [`inp::ParseOptions::fasthenry_compat`]). JSON problem documents ignore
/// `options`.
///
/// Any deck parse warnings are discarded; see [`read_inputs_reporting_with`]
/// to receive them.
pub fn read_inputs_with(path: &Path, options: inp::ParseOptions) -> Result<Problem, String> {
    read_inputs_reporting_with(path, options).map(|(problem, _)| problem)
}

/// [`read_inputs`], returning the problem together with the deck's parse
/// warnings (see [`read_inputs_reporting_with`]).
pub fn read_inputs_reporting(path: &Path) -> Result<(Problem, Vec<String>), String> {
    read_inputs_reporting_with(path, inp::ParseOptions::default())
}

/// [`read_inputs_with`], returning the problem together with the deck's
/// parse warnings — each an [`inp::ParseWarning`] rendered as `line N:
/// <message>`, in deck order — the way [`run_reporting`] returns the
/// solve's warnings. A JSON problem document has none. Nothing is printed:
/// the binary prints them on stderr.
pub fn read_inputs_reporting_with(
    path: &Path,
    options: inp::ParseOptions,
) -> Result<(Problem, Vec<String>), String> {
    let text = std::fs::read_to_string(path)
        .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    match path.extension().and_then(|extension| extension.to_str()) {
        Some("inp") | Some("fh") => inp::parse_with_options_reporting(&text, options)
            .map(|(deck, warnings)| {
                (
                    Problem::from(deck),
                    warnings.iter().map(ToString::to_string).collect(),
                )
            })
            .map_err(|error| error.to_string()),
        _ => serde_json::from_str(&text)
            .map(|problem| (problem, Vec::new()))
            .map_err(|error| format!("invalid problem document: {error}")),
    }
}

/// Runs the sweep, discarding any coupling-truncation warnings. See
/// [`run_reporting`] to receive them.
pub fn run(problem: &Problem, frequency_override: Option<Vec<f64>>) -> Result<SweepResult, String> {
    run_reporting(problem, frequency_override).map(|(result, _)| result)
}

/// The solve path `choice` takes on `problem`: its filament count against
/// [`fasterhenry::DENSE_PATH_MAX_FILAMENTS`] when the choice is
/// [`SolverChoice::Auto`], the forced path otherwise.
///
/// The count includes meshed planes and uses the model's effective σ when the
/// problem declares one — a `skin_depth` discretization picks filament counts
/// from σ — so this refuses a model the solve would refuse.
///
/// A [`fasterhenry::Coupling`] that truncates something is a dense-path
/// feature — the matrix-free operator couples every pair — so `Auto` stays
/// dense for such a problem whatever its size, and an explicit
/// [`SolverChoice::Iterative`] is an error rather than a silently different
/// physical approximation.
pub fn solver_for(problem: &Problem, choice: SolverChoice) -> Result<Solver, String> {
    let (problem, _) = problem.resolved()?;
    solver_on(&problem, choice)
}

/// [`solver_for`]'s decision after [`Problem::resolved`].
fn solver_on(problem: &Problem, choice: SolverChoice) -> Result<Solver, String> {
    let filaments = problem
        .discretization
        .filament_count(&problem.geometry)
        .map_err(|error| error.to_string())?;
    let solver = choice.resolve(filaments);
    if problem.coupling.is_all_pairs() {
        return Ok(solver);
    }
    match choice {
        SolverChoice::Iterative => Err(
            "--solver iterative cannot honour a .couples truncation: the matrix-free operator \
             couples every pair of filaments. Drop the truncation or use --solver dense."
                .to_string(),
        ),
        // Truncation is the user's own approximation; keep it.
        SolverChoice::Auto | SolverChoice::Dense => Ok(Solver::Dense),
    }
}

/// Runs the sweep and returns it together with the assembly's
/// coupling-truncation warnings — the group pairs whose mutual inductance
/// `.couples` dropped even though they are closer than one extent apart, in
/// the order [`fasterhenry::MeshSystem::truncation_warnings`] reports them.
/// The list is empty unless the problem truncates something.
///
/// `frequency_override`, when given, replaces the problem's frequencies (the
/// CLI's `--freq fmin fmax ndec`).
///
/// The solve path is [`SolverChoice::Auto`]'s; see [`run_reporting_with`] to
/// force one.
pub fn run_reporting(
    problem: &Problem,
    frequency_override: Option<Vec<f64>>,
) -> Result<(SweepResult, Vec<String>), String> {
    run_reporting_with(problem, frequency_override, SolverChoice::Auto)
}

/// [`run_reporting`] on a chosen solve path (the CLI's `--solver`).
///
/// [`SolverChoice::Auto`] keeps the dense path
/// ([`MeshSystem`]) at or below [`fasterhenry::DENSE_PATH_MAX_FILAMENTS`]
/// filaments and takes the matrix-free pFFT + GMRES path
/// ([`IterativeSystem`]) above it — see [`solver_for`]. The iterative path
/// reports no coupling-truncation warnings because it does not truncate:
/// its warning list is always empty.
pub fn run_reporting_with(
    problem: &Problem,
    frequency_override: Option<Vec<f64>>,
    choice: SolverChoice,
) -> Result<(SweepResult, Vec<String>), String> {
    let (frequencies, system, warnings) = prepared(problem, frequency_override, choice)?;
    let result = match &system {
        AssembledSystem::Dense(s) => s.sweep(&frequencies),
        AssembledSystem::Iterative(s) => s.sweep(&frequencies),
    }
    .map_err(|error| error.to_string())?;
    Ok((result, warnings))
}

/// The assembled system of whichever solve path was chosen: the dense
/// [`MeshSystem`] or the matrix-free [`IterativeSystem`], behind one
/// dispatch for the sweep, the currents and the truncation warnings.
///
/// The CLI's run entry points and the Workbench both solve through it, so
/// the two front ends take the same path for a problem and drive each path
/// the same way. Built by [`assemble_system`].
pub enum AssembledSystem {
    /// The dense path: the full partial-inductance matrix.
    Dense(Box<MeshSystem>),
    /// The iterative path: the matrix-free pFFT operator, solved by GMRES.
    Iterative(Box<IterativeSystem>),
}

impl AssembledSystem {
    /// The solve path this is.
    pub fn solver(&self) -> Solver {
        match self {
            Self::Dense(_) => Solver::Dense,
            Self::Iterative(_) => Solver::Iterative,
        }
    }

    /// The discretized filaments, segment by segment, in the order every
    /// [`CurrentSolution`] from [`SweepCurrents::currents`] lists its rows.
    pub fn filaments(&self) -> &[Filament] {
        match self {
            Self::Dense(s) => s.filaments(),
            Self::Iterative(s) => s.filaments(),
        }
    }

    /// Coupling-truncation warnings; always empty for the iterative path.
    pub fn warnings(&self) -> Vec<String> {
        match self {
            Self::Dense(system) => system
                .truncation_warnings()
                .iter()
                .map(ToString::to_string)
                .collect(),
            Self::Iterative(_) => Vec::new(),
        }
    }

    /// Sweeps the impedances and returns a handle for solving currents on
    /// this system. A long dense sweep can prepare a [`ModalReduction`]
    /// which the handle reuses for current solves.
    pub fn sweep_for_currents(
        &self,
        frequencies: &[f64],
    ) -> Result<(SweepResult, SweepCurrents<'_>), String> {
        let (result, reduction) = match self {
            Self::Dense(s) => s.sweep_for_currents(frequencies),
            Self::Iterative(s) => s.sweep(frequencies).map(|result| (result, None)),
        }
        .map_err(|error| error.to_string())?;
        Ok((
            result,
            SweepCurrents {
                system: self,
                reduction,
            },
        ))
    }
}

/// Current solves for the system borrowed by [`AssembledSystem::sweep_for_currents`].
/// The handle keeps any modal reduction paired with the system that prepared it.
pub struct SweepCurrents<'a> {
    system: &'a AssembledSystem,
    reduction: Option<ModalReduction<'a>>,
}

impl SweepCurrents<'_> {
    /// Currents at `frequency` hertz for the given port-current excitation
    /// (one peak phasor per port, in port order). Use
    /// [`fasterhenry::unit_excitation`] for 1 A into port 1 with the other
    /// ports open. Reuses the sweep's reduction when available, with the
    /// dense solver's direct fallback.
    pub fn currents(
        &self,
        frequency: f64,
        excitation: &[Complex<f64>],
    ) -> Result<CurrentSolution, String> {
        match (&self.reduction, self.system) {
            (Some(reduction), _) => reduction.currents(frequency, excitation),
            (None, AssembledSystem::Dense(system)) => system.currents(frequency, excitation),
            (None, AssembledSystem::Iterative(system)) => system.currents(frequency, excitation),
        }
        .map_err(|error| error.to_string())
    }
}

/// Assembles `problem` for the solve path `choice` resolves to ([`solver_for`]'s
/// decision, carried out): the system behind every run entry point.
///
/// A caller that needs the conductivity report or a filament count first
/// can pass the result of [`Problem::resolved`] directly.
pub fn assemble_system(problem: &Problem, choice: SolverChoice) -> Result<AssembledSystem, String> {
    let (problem, _) = problem.resolved()?;
    if solver_on(&problem, choice)? == Solver::Iterative {
        IterativeSystem::assemble(
            &problem.geometry,
            &problem.ports,
            &problem.discretization,
            &IterativeParams::default(),
        )
        .map(|system| AssembledSystem::Iterative(Box::new(system)))
    } else {
        MeshSystem::assemble_with_coupling(
            &problem.geometry,
            &problem.ports,
            &problem.discretization,
            &problem.coupling,
        )
        .map(|system| AssembledSystem::Dense(Box::new(system)))
    }
    .map_err(|error| error.to_string())
}

/// The broadband modal circuit of `problem` over `band_hz` within
/// `tolerance` ([`MeshSystem::broadband_circuit`]), for
/// `--spice-broadband`. Assembles its own system.
///
/// # Errors
///
/// A message: the problem does not assemble, it takes the matrix-free path
/// (which has no modal reduction), or the circuit cannot be built.
pub fn broadband_circuit(
    problem: &Problem,
    choice: SolverChoice,
    band_hz: (f64, f64),
    tolerance: f64,
) -> Result<BroadbandCircuit, String> {
    let no_matrix_free = "the matrix-free (iterative) solve path has no modal reduction; use the \
                          dense path (--solver dense) if the problem is small enough for it";
    if solver_for(problem, choice)? == Solver::Iterative {
        return Err(no_matrix_free.to_string());
    }
    match assemble_system(problem, choice)? {
        AssembledSystem::Dense(system) => system
            .broadband_circuit(band_hz.0, band_hz.1, tolerance)
            .map_err(|error| error.to_string()),
        AssembledSystem::Iterative(_) => Err(no_matrix_free.to_string()),
    }
}

/// The frequency list, assembled system and truncation warnings that every
/// solve entry point needs, behind the two input guards every one of them
/// owes the user.
///
/// `frequency_override`, when given, replaces the problem's frequencies (the
/// CLI's `--freq fmin fmax ndec`). An empty frequency list or an empty port
/// list is reported here, by name, instead of surfacing as an obscure
/// failure out of the assembly or an empty sweep.
///
/// The problem's conductivity model
/// ([`materials`](crate::materials)) is applied here, once, before the
/// assembly: both solve paths and the `--currents` path assemble the same
/// effective σ, and a model the solve refuses is refused here.
///
/// [`run_reporting_with`], [`run_with_currents`] and
/// [`run_with_currents_excitation`] all start here, so `fasterhenry run`,
/// `fasterhenry run --currents` and a run with `--excitation` cannot
/// disagree about which problems they accept or what they say when they
/// refuse one — the same reason [`mod@fasterhenry::solve`] holds the sweep
/// itself in one place for both solver paths (issue #368).
fn prepared(
    problem: &Problem,
    frequency_override: Option<Vec<f64>>,
    choice: SolverChoice,
) -> Result<(Vec<f64>, AssembledSystem, Vec<String>), String> {
    let frequencies = frequency_override.unwrap_or_else(|| problem.frequencies_hz.clone());
    if frequencies.is_empty() {
        return Err(
            "no frequencies: give .freq in the deck, frequencies_hz in the document, or --freq"
                .to_string(),
        );
    }
    if problem.ports.is_empty() {
        return Err("no ports: give .external in the deck or ports in the document".to_string());
    }
    let system = assemble_system(problem, choice)?;
    let warnings = system.warnings();
    Ok((frequencies, system, warnings))
}

/// The header row of the `--currents` CSV.
pub const CURRENTS_CSV_HEADER: &str = "frequency_hz,filament,segment,conductor,x_m,y_m,z_m,\
current_re_a,current_im_a,current_abs_a,j_abs_a_per_m2,power_w";

/// [`run_reporting_with`] that also computes the filament currents at every
/// frequency (excitation: 1 A into port 1, the other ports open) and streams
/// them to `csv`, one row per filament per frequency, holding only one
/// frequency's rows in memory at a time. Returns the sweep, the truncation
/// warnings and the `currents` JSON block (per-frequency power balance,
/// per-segment sums and per-conductor peak `|J|`; no per-filament table).
/// Columns, units and conventions: `docs/output-formats.md`.
///
/// [`run_with_currents_excitation`] with its default excitation; see there
/// for any other.
pub fn run_with_currents(
    problem: &Problem,
    frequency_override: Option<Vec<f64>>,
    choice: SolverChoice,
    csv: &mut dyn std::io::Write,
) -> Result<(SweepResult, Vec<String>, serde_json::Value), String> {
    run_with_currents_excitation(problem, frequency_override, choice, None, csv)
}

/// [`run_reporting_with`] that also computes the filament currents at every
/// frequency for the port-current excitation `excitation`, and streams them
/// to `csv` as [`run_with_currents`] does. Returns the sweep, the truncation
/// warnings and the `currents` JSON block ([`currents_block`]), whose
/// `excitation` is the phasor applied, as `[re, im]` pairs in port order.
/// Columns, units and conventions: `docs/output-formats.md`.
///
/// `excitation` is one peak phasor per port, in amperes and in port order —
/// the CLI's `--excitation`. `None` is [`fasterhenry::unit_excitation`]: 1 A
/// into port 1 with the other ports open. An explicit excitation is
/// validated before anything is assembled or written — one finite phasor
/// per port, a named error otherwise — so a refused one leaves `csv`
/// untouched. The sweep and the warnings do not depend on the excitation;
/// only the CSV and the `currents` block do.
///
/// On the dense path a sweep long enough to amortize it
/// ([`fasterhenry::MODAL_CROSSOVER_FREQUENCIES`] nonzero frequencies) is
/// prepared once, as a [`fasterhenry::ModalReduction`], and both the
/// impedances and the currents are evaluated through it: one real reduction
/// of the internal-loop system in place of a complex LU per frequency for
/// the sweep and another per frequency for the currents.
pub fn run_with_currents_excitation(
    problem: &Problem,
    frequency_override: Option<Vec<f64>>,
    choice: SolverChoice,
    excitation: Option<&[Complex<f64>]>,
    csv: &mut dyn std::io::Write,
) -> Result<(SweepResult, Vec<String>, serde_json::Value), String> {
    let ports = problem.ports.len();
    let excitation = match excitation {
        Some(phasors) => {
            check_excitation(phasors, ports)?;
            phasors.to_vec()
        }
        None => fasterhenry::unit_excitation(ports),
    };
    let (frequencies, system, warnings) = prepared(problem, frequency_override, choice)?;
    let (result, sweep_currents) = system.sweep_for_currents(&frequencies)?;
    let io = |error: std::io::Error| format!("cannot write currents CSV: {error}");
    writeln!(csv, "{CURRENTS_CSV_HEADER}").map_err(io)?;
    let mut blocks = Vec::with_capacity(frequencies.len());
    for &frequency in &frequencies {
        let solution = sweep_currents.currents(frequency, &excitation)?;
        for f in &solution.filaments {
            writeln!(
                csv,
                "{:e},{},{},{},{:e},{:e},{:e},{:e},{:e},{:e},{:e},{:e}",
                frequency,
                f.filament,
                f.segment,
                f.conductor,
                f.location[0],
                f.location[1],
                f.location[2],
                f.current.re,
                f.current.im,
                f.current.norm(),
                f.current_density,
                f.power_w
            )
            .map_err(io)?;
        }
        blocks.push(currents_frequency_summary(&solution));
    }
    csv.flush().map_err(io)?;
    let block = currents_block(&excitation, blocks);
    Ok((result, warnings, block))
}

/// One frequency's entry of the `by_frequency` array of the `currents`
/// JSON block: the frequency, the power balance, the per-conductor peak
/// `|J|` and the per-segment sums of one solved [`CurrentSolution`], in
/// place of its per-filament table. Keys, units and conventions:
/// `docs/output-formats.md`.
///
/// The solution is borrowed, not consumed, so a caller can still move its
/// conductor data into an output of its own; the Workbench's visualization
/// frame does.
pub fn currents_frequency_summary(solution: &CurrentSolution) -> serde_json::Value {
    serde_json::json!({
        "frequency_hz": solution.frequency_hz,
        "power_balance": solution.power_balance,
        "conductors": solution.conductors,
        "segments": solution.segments,
    })
}

/// The `currents` JSON block of [`run_with_currents_excitation`]:
/// `excitation`, the phasor applied as one `[re, im]` pair per port in port
/// order; `power_convention`; and `by_frequency`, the
/// [`currents_frequency_summary`] of every solved frequency, in sweep
/// order. Keys, units and conventions: `docs/output-formats.md`.
///
/// The CLI and the Workbench's export both take the block from here, so
/// they cannot drift apart.
pub fn currents_block(
    excitation: &[Complex<f64>],
    by_frequency: Vec<serde_json::Value>,
) -> serde_json::Value {
    serde_json::json!({
        "excitation": excitation.iter().map(|p| [p.re, p.im]).collect::<Vec<_>>(),
        "power_convention": "time-average, peak phasors: P = 0.5*|I|^2*R",
        "by_frequency": by_frequency,
    })
}

/// Checks an explicit port-current excitation against a problem's `ports`:
/// one finite phasor per port. The messages name `--excitation`, the flag
/// that carries an excitation, and say what to give instead.
pub fn check_excitation(excitation: &[Complex<f64>], ports: usize) -> Result<(), String> {
    if ports == 0 {
        return Err(
            "--excitation: the problem has no ports: give .external in the deck or ports in the document"
                .to_string(),
        );
    }
    if excitation.len() != ports {
        return Err(format!(
            "--excitation: {} {}, but the problem has {ports} port{}: give one phasor per port, \
             in port order",
            excitation.len(),
            if excitation.len() == 1 {
                "entry"
            } else {
                "entries"
            },
            if ports == 1 { "" } else { "s" }
        ));
    }
    match excitation
        .iter()
        .position(|phasor| !(phasor.re.is_finite() && phasor.im.is_finite()))
    {
        Some(index) => Err(format!(
            "--excitation: entry {} is not finite: each component must be a finite number of \
             amperes",
            index + 1
        )),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::{Complex, Problem, SweepResult};

    #[test]
    fn cli_definition_is_valid() {
        use clap::CommandFactory;
        crate::cli::Cli::command().debug_assert();
        crate::cli::BareCli::command().debug_assert();
    }

    /// The reporting read path returns a deck's parse warnings as `line N:
    /// …` strings alongside the very problem the plain path returns, whose
    /// signatures are unchanged (issue #105).
    #[test]
    fn read_inputs_reporting_returns_parse_warnings() {
        use crate::{read_inputs, read_inputs_reporting, read_inputs_with, Problem};
        use std::path::Path;

        let directory = std::env::temp_dir().join(format!(
            "fasterhenry-cli-lib-{}-reporting",
            std::process::id()
        ));
        std::fs::create_dir_all(&directory).unwrap();
        let path = directory.join("deck.inp");
        std::fs::write(
            &path,
            "\
.units mm
.default sigma=5.8e4
Gp x1=0 y1=0 z1=0 x2=10 y2=0 z2=0 x3=10 y3=6 z3=0
+ thick=0.04 seg1=5 seg2=3
+ hole point (50, 3, 0)
Nt x=5 y=3 z=0.5
Nb x=5 y=3 z=0
Ev Nt Nb w=0.2 h=0.2
.external Nt Nb
.freq fmin=1 fmax=1 ndec=1
.end
",
        )
        .unwrap();
        let plain: fn(&Path) -> Result<Problem, String> = read_inputs;
        let with: fn(&Path, crate::inp::ParseOptions) -> Result<Problem, String> = read_inputs_with;
        let (problem, warnings) = read_inputs_reporting(&path).unwrap();
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(
            warnings[0].starts_with("line 5: 'hole point'"),
            "{warnings:?}"
        );
        assert_eq!(plain(&path).unwrap(), problem);
        assert_eq!(with(&path, Default::default()).unwrap(), problem);
        let _ = std::fs::remove_dir_all(&directory);
    }

    /// The two-port coupled-conductor fixture of the CLI's integration
    /// tests: two parallel bars, one port each.
    fn twobar() -> Problem {
        let fixture =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/twobar.inp");
        crate::read_inputs(&fixture).unwrap()
    }

    #[test]
    fn sweep_currents_stay_with_their_assembled_mesh() {
        use crate::{assemble_system, SolverChoice};
        use fasterhenry::{unit_excitation, Discretization, MODAL_CROSSOVER_FREQUENCIES};

        let mut problem = twobar();
        let fine = assemble_system(&problem, SolverChoice::Dense).unwrap();
        let frequencies: Vec<f64> = (1..=MODAL_CROSSOVER_FREQUENCIES)
            .map(|step| step as f64 * 1e6)
            .collect();
        let (_, fine_currents) = fine.sweep_for_currents(&frequencies).unwrap();
        assert!(fine_currents.reduction.is_some());

        problem.discretization = Discretization::uniform(1, 2);
        let excitation = unit_excitation(problem.ports.len());
        for choice in [SolverChoice::Dense, SolverChoice::Iterative] {
            let coarse = assemble_system(&problem, choice).unwrap();
            let (_, coarse_currents) = coarse.sweep_for_currents(&frequencies).unwrap();
            for (sweep_currents, expected_count) in [(&fine_currents, 12), (&coarse_currents, 4)] {
                let solution = sweep_currents
                    .currents(frequencies[0], &excitation)
                    .unwrap();
                assert_eq!(solution.filaments.len(), expected_count, "{choice:?}");
            }
        }
    }

    /// `½ Re(Iᴴ Z I)` from the sweep's own impedance matrix at frequency
    /// `index`: the power the ports deliver for `excitation`.
    fn delivered_power(result: &SweepResult, index: usize, excitation: &[Complex<f64>]) -> f64 {
        let omega = std::f64::consts::TAU * result.frequencies_hz[index];
        let resistance = result.resistance(index);
        let inductance = result.inductance(index).unwrap();
        let impedance =
            |i: usize, j: usize| Complex::new(resistance[(i, j)], omega * inductance[(i, j)]);
        excitation
            .iter()
            .enumerate()
            .map(|(i, port_i)| {
                let voltage: Complex<f64> = excitation
                    .iter()
                    .enumerate()
                    .map(|(j, port_j)| impedance(i, j) * port_j)
                    .sum();
                0.5 * (port_i.conj() * voltage).re
            })
            .sum()
    }

    /// An explicit excitation reaches both solve paths and is echoed as the
    /// phasor applied; the power it delivers through the sweep's own `Z`
    /// is the power its filament currents dissipate, on the dense and the
    /// GMRES path alike, and no multi-port distribution is the default one
    /// (issue #500).
    #[test]
    fn explicit_excitation_reaches_both_paths_and_balances_against_z() {
        use crate::{run_with_currents_excitation, SolverChoice};

        let problem = twobar();
        let c = |re: f64, im: f64| Complex::new(re, im);
        for choice in [SolverChoice::Dense, SolverChoice::Iterative] {
            let run = |excitation: Option<&[Complex<f64>]>| {
                let mut csv = Vec::new();
                let (result, _, block) =
                    run_with_currents_excitation(&problem, None, choice, excitation, &mut csv)
                        .unwrap();
                (result, block, String::from_utf8(csv).unwrap())
            };
            let (_, default_block, default_csv) = run(None);
            assert_eq!(
                default_block["excitation"],
                serde_json::json!([[1.0, 0.0], [0.0, 0.0]]),
                "{choice:?}"
            );
            for excitation in [
                [c(1.0, 0.0), c(-1.0, 0.0)],
                [c(1.0, 0.0), c(1.0, 0.0)],
                [c(0.0, 0.0), c(1.0, 0.0)],
                [c(1.0, 0.0), c(0.0, 1.0)],
            ] {
                let (result, block, csv) = run(Some(&excitation));
                let echo: Vec<[f64; 2]> = excitation.iter().map(|p| [p.re, p.im]).collect();
                assert_eq!(block["excitation"], serde_json::json!(echo), "{choice:?}");
                assert_ne!(csv, default_csv, "{choice:?}: {excitation:?}");
                for (index, entry) in block["by_frequency"].as_array().unwrap().iter().enumerate() {
                    let balance = &entry["power_balance"];
                    let dissipated = balance["dissipated_w"].as_f64().unwrap();
                    let delivered = delivered_power(&result, index, &excitation);
                    assert!(
                        (delivered - dissipated).abs() <= 1e-9 * dissipated,
                        "{choice:?}: {excitation:?} at {} Hz: {delivered} vs {dissipated}",
                        result.frequencies_hz[index]
                    );
                    assert!(
                        balance["relative_residual"].as_f64().unwrap() < 1e-9,
                        "{choice:?}: {excitation:?}: {balance}"
                    );
                }
            }
        }
    }

    /// A dense `--currents` sweep long enough to amortize the modal
    /// reduction (issue #509) prepares it once for the impedances and the
    /// currents, and both agree with the direct per-frequency solves: the
    /// sweep to `1e-11`, every CSV row's current likewise, and the power
    /// balance holds. A short sweep keeps the direct path bit for bit.
    #[test]
    fn a_long_dense_currents_sweep_goes_through_the_modal_reduction() {
        use crate::{run_with_currents_excitation, SolverChoice};
        use fasterhenry::{MeshSystem, MODAL_CROSSOVER_FREQUENCIES};
        let problem = twobar();
        let direct = MeshSystem::assemble_with_coupling(
            &problem.geometry,
            &problem.ports,
            &problem.discretization,
            &problem.coupling,
        )
        .unwrap();
        assert_eq!(direct.counts().internal_meshes, 10);
        let long: Vec<f64> = (0..MODAL_CROSSOVER_FREQUENCIES + 4)
            .map(|k| 10f64.powi(k as i32 / 2) * if k % 2 == 1 { 3.0 } else { 1.0 })
            .collect();
        let short = [1e6, 1e9];
        for frequencies in [&long[..], &short[..]] {
            let mut csv = Vec::new();
            let (result, _, block) = run_with_currents_excitation(
                &problem,
                Some(frequencies.to_vec()),
                SolverChoice::Dense,
                Some(&[Complex::new(1.0, 0.0), Complex::new(0.0, 0.5)]),
                &mut csv,
            )
            .unwrap();
            assert_eq!(result.frequencies_hz, frequencies);
            assert!(direct.reduce_for(frequencies).is_some() == (frequencies.len() == long.len()));
            let excitation = [Complex::new(1.0, 0.0), Complex::new(0.0, 0.5)];
            for (index, &frequency) in frequencies.iter().enumerate() {
                let z = &result.impedance_ohm[index];
                let reference = direct.impedance(frequency).unwrap();
                if frequencies.len() == short.len() {
                    assert_eq!(z, &reference, "{frequency:e} Hz: the direct path");
                } else {
                    let error = (z - &reference).norm() / reference.norm();
                    assert!(error <= 1e-11, "{frequency:e} Hz: {error:e}");
                }
                let solution = direct.currents(frequency, &excitation).unwrap();
                let balance = &block["by_frequency"][index]["power_balance"];
                assert!(
                    (balance["dissipated_w"].as_f64().unwrap()
                        - solution.power_balance.dissipated_w)
                        .abs()
                        <= 1e-9 * solution.power_balance.dissipated_w
                );
                assert!(balance["relative_residual"].as_f64().unwrap() < 1e-9);
            }
            // Every CSV row carries its filament's current from the same solve.
            let text = String::from_utf8(csv).unwrap();
            let rows: Vec<&str> = text.lines().skip(1).collect();
            assert_eq!(rows.len(), frequencies.len() * direct.filaments().len());
            for (rows, &frequency) in rows.chunks(direct.filaments().len()).zip(frequencies) {
                let solution = direct.currents(frequency, &excitation).unwrap();
                for row in rows {
                    let columns: Vec<&str> = row.split(',').collect();
                    assert_eq!(columns[0].parse::<f64>().unwrap(), frequency);
                    let filament = &solution.filaments[columns[1].parse::<usize>().unwrap()];
                    let current = Complex::new(
                        columns[7].parse::<f64>().unwrap(),
                        columns[8].parse::<f64>().unwrap(),
                    );
                    assert!(
                        (current - filament.current).norm() <= 1e-11 * filament.current.norm(),
                        "{row}"
                    );
                }
            }
        }
    }

    /// An explicit excitation is validated before anything is assembled or
    /// written: a wrong length is reported with both counts, a non-finite
    /// entry by position and a portless problem by name, each leaving the
    /// CSV sink untouched. [`run_with_currents`] is the default excitation.
    #[test]
    fn explicit_excitation_is_validated_before_assembly() {
        use crate::{run_with_currents, run_with_currents_excitation, SolverChoice};

        let c = |re: f64, im: f64| Complex::new(re, im);
        let mut problem = twobar();
        let refused = |problem: &Problem, excitation: &[Complex<f64>]| {
            let mut csv = Vec::new();
            let error = run_with_currents_excitation(
                problem,
                None,
                SolverChoice::Dense,
                Some(excitation),
                &mut csv,
            )
            .expect_err("a wrong excitation cannot be solved");
            assert!(csv.is_empty(), "guard fires before the CSV header: {error}");
            error
        };

        let error = refused(&problem, &[c(1.0, 0.0)]);
        assert!(
            error.contains("--excitation")
                && error.contains("1 entry")
                && error.contains("2 ports"),
            "{error}"
        );
        let error = refused(&problem, &[c(1.0, 0.0), c(0.0, f64::INFINITY)]);
        assert!(
            error.contains("--excitation") && error.contains("entry 2") && error.contains("finite"),
            "{error}"
        );
        problem.ports.clear();
        let error = refused(&problem, &[c(1.0, 0.0)]);
        assert!(error.contains("no ports"), "{error}");

        let problem = twobar();
        let (plain, _, plain_block) =
            run_with_currents(&problem, None, SolverChoice::Auto, &mut Vec::new()).unwrap();
        let (default, _, default_block) =
            run_with_currents_excitation(&problem, None, SolverChoice::Auto, None, &mut Vec::new())
                .unwrap();
        assert_eq!(plain.without_timing(), default.without_timing());
        assert_eq!(plain_block, default_block);
    }
}
