//! `fasterhenry` — clean-room PEEC inductance/resistance extraction.
//!
//! Run a sweep with `fasterhenry <deck.inp | problem.json>`, which writes a
//! `Zc.mat` in the working directory the way a FastHenry run does, or with
//! the explicit `fasterhenry run <deck.inp | problem.json>`, which writes
//! one only when `--zc-mat` asks for it. See `--help`.

#![forbid(unsafe_code)]

use fasterhenry_cli::cli::{parse_excitation, Invocation, RunArgs};
use fasterhenry_cli::inp::{decade_sweep, ParseOptions};
use fasterhenry_cli::outputs::{validate_destinations, Destination};
use fasterhenry_cli::spice::{
    broadband_summary, subckt_name_from_path, write_broadband_subckt, write_spice_subckt,
};
use fasterhenry_cli::touchstone::{
    frequency_order, parse_references, port_references, write_touchstone, DEFAULT_REFERENCE_OHM,
};
use fasterhenry_cli::{
    broadband_circuit, check_excitation, read_inputs_reporting_with, run_reporting_with,
    run_with_currents_excitation, solver_for,
};

/// `--spice-tol` when it is not given.
const DEFAULT_SPICE_TOLERANCE: f64 = 1e-3;

fn main() -> anyhow::Result<()> {
    let invocation = Invocation::parse();
    // The one difference between the two forms: a bare invocation always
    // writes a Zc.mat, `run` only when asked.
    let zc_mat = invocation.zc_mat().map(std::path::Path::to_path_buf);
    let RunArgs {
        input,
        freq,
        zc_mat: zc_mat_flag,
        json,
        spice,
        spice_freq,
        spice_broadband,
        spice_band,
        spice_tol,
        currents,
        excitation,
        touchstone,
        touchstone_z0,
        solver,
        fasthenry_compat,
    } = invocation.into_args();

    // Before anything is read, solved or written: no output may be the
    // input, and no two outputs may be one file (issue #175).
    let zc_mat_role = if zc_mat_flag.is_some() {
        "--zc-mat"
    } else {
        "default Zc.mat"
    };
    let destinations: Vec<Destination<'_>> = [
        ("--json", json.as_deref()),
        (zc_mat_role, zc_mat.as_deref()),
        ("--spice", spice.as_deref()),
        ("--spice-broadband", spice_broadband.as_deref()),
        ("--currents", currents.as_deref()),
        ("--touchstone", touchstone.as_deref()),
    ]
    .into_iter()
    .filter_map(|(role, path)| path.map(|path| Destination { role, path }))
    .collect();
    validate_destinations(&input, &destinations).map_err(|m| anyhow::anyhow!("{m}"))?;

    // The excitation is only what the filament currents are solved for, so
    // it is nothing without them; its text is parsed before any input is
    // read, and its port count is checked before opening the currents CSV.
    let excitation = match (&excitation, &currents) {
        (Some(spec), Some(_)) => {
            Some(parse_excitation(spec).map_err(|m| anyhow::anyhow!("--excitation: {m}"))?)
        }
        (Some(_), None) => anyhow::bail!(
            "--excitation needs --currents <OUT_CSV>: it is the excitation the filament currents \
             are solved for"
        ),
        (None, _) => None,
    };

    let references = match (&touchstone_z0, &touchstone) {
        (Some(spec), Some(_)) => {
            parse_references(spec).map_err(|m| anyhow::anyhow!("--touchstone-z0: {m}"))?
        }
        (Some(_), None) => anyhow::bail!(
            "--touchstone-z0 needs --touchstone <OUT_SNP>: it is the reference impedance of \
             that file"
        ),
        (None, _) => vec![DEFAULT_REFERENCE_OHM],
    };

    let options = ParseOptions { fasthenry_compat };
    let (problem, parse_warnings) =
        read_inputs_reporting_with(&input, options).map_err(|m| anyhow::anyhow!("{m}"))?;
    // A clause the deck states but that cannot touch the mesh (a hole or
    // contact wholly off its plane) is accepted, and said so on stderr.
    for warning in &parse_warnings {
        eprintln!("warning: {warning}");
    }
    let override_frequencies = match &freq {
        Some(values) => Some(decade_frequencies(values[0], values[1], values[2])?),
        None => None,
    };
    let choice = solver.into();
    let (problem, conductivity) = problem.resolved().map_err(|m| anyhow::anyhow!("{m}"))?;
    // Say so when the run leaves the default dense path: the two
    // paths differ in their approximations, so which one produced
    // the JSON on stdout is worth a line on stderr.
    if solver_for(&problem, choice).map_err(|m| anyhow::anyhow!("{m}"))?
        == fasterhenry::Solver::Iterative
    {
        eprintln!("solver: iterative (matrix-free precorrected-FFT + GMRES)");
    }
    // Also before the sweep and any output: what only Touchstone refuses, a
    // no ports, a reference list of the wrong length or a repeated frequency.
    let touchstone = match touchstone {
        Some(path) => {
            if problem.ports.is_empty() {
                anyhow::bail!("--touchstone: the problem has no ports");
            }
            let references = port_references(&references, problem.ports.len())
                .map_err(|m| anyhow::anyhow!("--touchstone-z0: {m}"))?;
            frequency_order(
                override_frequencies
                    .as_deref()
                    .unwrap_or(&problem.frequencies_hz),
            )
            .map_err(|m| anyhow::anyhow!("--touchstone: {m}"))?;
            Some((path, references))
        }
        None => None,
    };
    // Before the sweep and before any output is opened: a system without a
    // broadband circuit is an error that leaves nothing half written.
    let broadband = match (&spice_broadband, &spice_band) {
        (Some(path), Some(band)) => {
            let built = broadband_circuit(
                &problem,
                choice,
                (band[0], band[1]),
                spice_tol.unwrap_or(DEFAULT_SPICE_TOLERANCE),
            )
            .map_err(|m| anyhow::anyhow!("--spice-broadband: {m}"))?;
            eprintln!("spice broadband: {}", broadband_summary(&built));
            Some((path, built))
        }
        _ => None,
    };
    let (result, warnings, currents_block) = match &currents {
        Some(path) => {
            if let Some(phasors) = &excitation {
                check_excitation(phasors, problem.ports.len())
                    .map_err(|m| anyhow::anyhow!("{m}"))?;
            }
            let file = std::fs::File::create(path)
                .map_err(|e| anyhow::anyhow!("cannot write {}: {e}", path.display()))?;
            let mut writer = std::io::BufWriter::new(file);
            let (result, warnings, block) = run_with_currents_excitation(
                &problem,
                override_frequencies,
                choice,
                excitation.as_deref(),
                &mut writer,
            )
            .map_err(|m| anyhow::anyhow!("{m}"))?;
            (result, warnings, Some(block))
        }
        None => {
            let (result, warnings) = run_reporting_with(&problem, override_frequencies, choice)
                .map_err(|m| anyhow::anyhow!("{m}"))?;
            (result, warnings, None)
        }
    };
    // Truncation is a physical approximation; say so on stderr, so it
    // never hides inside the JSON on stdout.
    for warning in &warnings {
        eprintln!("warning: {warning}");
    }
    // Each block is additive: the result's own keys and `schema_version`
    // are untouched, and a run with neither serializes the result directly.
    let serialized = match currents_block {
        Some(block) => {
            let mut value = serde_json::to_value(&result)?;
            value["currents"] = block;
            if let Some(report) = &conductivity {
                value["conductivity"] = serde_json::to_value(report)?;
            }
            serde_json::to_string_pretty(&value)?
        }
        None => match &conductivity {
            Some(report) => {
                let mut value = serde_json::to_value(&result)?;
                value["conductivity"] = serde_json::to_value(report)?;
                serde_json::to_string_pretty(&value)?
            }
            None => serde_json::to_string_pretty(&result)?,
        },
    };

    match json {
        Some(path) => std::fs::write(&path, serialized)?,
        None => println!("{serialized}"),
    }
    if let Some(path) = &zc_mat {
        let file = std::fs::File::create(path)?;
        let mut writer = std::io::BufWriter::new(file);
        fasterhenry_cli::mat::write_zc_mat(&mut writer, &result)
            .map_err(|error| anyhow::anyhow!("cannot write {}: {error}", path.display()))?;
        // A small result can sit entirely in the buffer, and dropping a
        // `BufWriter` discards a failed final write; drain it explicitly.
        std::io::Write::flush(&mut writer)
            .map_err(|error| anyhow::anyhow!("cannot write {}: {error}", path.display()))?;
    }
    if let Some(path) = &spice {
        let index = match spice_freq {
            Some(hz) => result
                .frequencies_hz
                .iter()
                .position(|&f| f == hz)
                .ok_or_else(|| {
                    anyhow::anyhow!(
                        "--spice-freq {hz:e} Hz is not one of the sweep's frequencies ({})",
                        result
                            .frequencies_hz
                            .iter()
                            .map(|f| format!("{f:e}"))
                            .collect::<Vec<_>>()
                            .join(", ")
                    )
                })?,
            None => result.frequencies_hz.len() - 1,
        };
        let name = subckt_name_from_path(&input);
        std::fs::write(path, write_spice_subckt(&result, index, &name))?;
    }
    if let Some((path, built)) = &broadband {
        let name = subckt_name_from_path(&input);
        std::fs::write(path, write_broadband_subckt(built, &name))?;
    }
    // Last, so that a sweep with no S matrix still leaves its other outputs.
    // The text is complete before the file is touched.
    if let Some((path, references)) = &touchstone {
        let text = write_touchstone(&result, references)
            .map_err(|m| anyhow::anyhow!("--touchstone: {m}"))?;
        std::fs::write(path, text)
            .map_err(|error| anyhow::anyhow!("cannot write {}: {error}", path.display()))?;
    }
    Ok(())
}

/// The `--freq` override; the same documented decade sampling as `.freq`
/// (`NDEC` may be fractional, but must be > 0).
fn decade_frequencies(fmin: f64, fmax: f64, ndec: f64) -> anyhow::Result<Vec<f64>> {
    decade_sweep(fmin, fmax, ndec).map_err(|message| anyhow::anyhow!("--freq: {message}"))
}
