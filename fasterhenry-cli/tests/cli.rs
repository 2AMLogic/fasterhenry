//! The two command-line entry points, driven as a process: the drop-in bare
//! form (`fasterhenry deck.inp`, which writes `./Zc.mat`) and the explicit
//! `fasterhenry run deck.inp` of 0.1 (which does not). Everything else about
//! the sweep is covered in-process by `roundtrip.rs`; these tests are about
//! argument parsing, the default output path, and what an unrecognized flag
//! does.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// The binary under test, built by cargo for this integration test.
const BINARY: &str = env!("CARGO_BIN_EXE_fasterhenry");

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data")
        .join(name)
}

/// An empty directory of this test's own, so a `Zc.mat` written relative to
/// the working directory is unambiguous.
fn scratch(name: &str) -> PathBuf {
    let directory =
        std::env::temp_dir().join(format!("fasterhenry-cli-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&directory);
    std::fs::create_dir_all(&directory).expect("scratch directory");
    directory
}

/// Runs the binary in `directory` with `args`.
fn fasterhenry(directory: &Path, args: &[&str]) -> Output {
    Command::new(BINARY)
        .args(args)
        .current_dir(directory)
        .output()
        .expect("the binary runs")
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// `fasterhenry <deck>` — no subcommand, no `--zc-mat` — writes `Zc.mat` in
/// the working directory, byte for byte what `run --zc-mat` writes, and the
/// JSON result still goes to stdout.
#[test]
fn bare_invocation_writes_zc_mat_like_the_run_subcommand() {
    let directory = scratch("bare-writes-zc-mat");
    let deck = fixture("spiral.inp");
    let deck = deck.to_str().unwrap();

    let bare = fasterhenry(&directory, &[deck]);
    assert!(bare.status.success(), "{}", stderr(&bare));
    let written = directory.join("Zc.mat");
    assert!(
        written.is_file(),
        "a bare invocation must write ./Zc.mat without being asked"
    );

    // The same sweep through the 0.1 form, asked for explicitly.
    let asked = fasterhenry(&directory, &["run", deck, "--zc-mat", "asked.mat"]);
    assert!(asked.status.success(), "{}", stderr(&asked));
    assert_eq!(
        std::fs::read(&written).unwrap(),
        std::fs::read(directory.join("asked.mat")).unwrap(),
        "the bare default and --zc-mat must write the same file"
    );

    // The documented variables are in there: `freqs` and one `Zc_k` per
    // frequency of the deck's four-point sweep. (`roundtrip.rs` owns the
    // byte layout; this only checks the names reached the file.)
    let bytes = std::fs::read(&written).unwrap();
    for name in [
        &b"freqs"[..],
        &b"Zc_1"[..],
        &b"Zc_2"[..],
        &b"Zc_3"[..],
        &b"Zc_4"[..],
    ] {
        assert!(
            bytes.windows(name.len()).any(|window| window == name),
            "{} missing from Zc.mat",
            String::from_utf8_lossy(name)
        );
    }

    // stdout is still the JSON result, as it is for `run`.
    let json: serde_json::Value = serde_json::from_slice(&bare.stdout).expect("stdout is JSON");
    assert_eq!(json["frequencies_hz"].as_array().unwrap().len(), 4);

    std::fs::remove_dir_all(&directory).unwrap();
}

/// A bare invocation takes a JSON problem document as readily as a deck, and
/// the spiral is the same problem in both — so it writes the same `Zc.mat`.
#[test]
fn bare_invocation_accepts_a_json_problem_document() {
    let directory = scratch("bare-json-document");
    let document = fixture("spiral.json");
    let output = fasterhenry(&directory, &[document.to_str().unwrap()]);
    assert!(output.status.success(), "{}", stderr(&output));
    let from_document = std::fs::read(directory.join("Zc.mat")).expect("Zc.mat written");

    let deck = fixture("spiral.inp");
    let output = fasterhenry(&directory, &[deck.to_str().unwrap()]);
    assert!(output.status.success(), "{}", stderr(&output));
    assert_eq!(
        from_document,
        std::fs::read(directory.join("Zc.mat")).unwrap(),
        "the deck and the document are the same problem (see roundtrip.rs)"
    );

    std::fs::remove_dir_all(&directory).unwrap();
}

/// `--zc-mat` still chooses the path in the bare form; the default only
/// applies when nothing was said.
#[test]
fn zc_mat_overrides_the_bare_default_path() {
    let directory = scratch("bare-zc-mat-override");
    let deck = fixture("spiral.inp");
    let output = fasterhenry(
        &directory,
        &[deck.to_str().unwrap(), "--zc-mat", "elsewhere.mat"],
    );
    assert!(output.status.success(), "{}", stderr(&output));
    assert!(directory.join("elsewhere.mat").is_file());
    assert!(
        !directory.join("Zc.mat").exists(),
        "--zc-mat replaces the default, it does not add to it"
    );
    std::fs::remove_dir_all(&directory).unwrap();
}

/// The 0.1 surface is unchanged: `fasterhenry run <deck>` writes JSON to
/// stdout and nothing else — no `Zc.mat` appears unless `--zc-mat` asks.
#[test]
fn run_subcommand_writes_no_zc_mat_unless_asked() {
    let directory = scratch("run-is-unchanged");
    let deck = fixture("spiral.inp");
    let output = fasterhenry(&directory, &["run", deck.to_str().unwrap()]);
    assert!(output.status.success(), "{}", stderr(&output));
    assert!(
        !directory.join("Zc.mat").exists(),
        "`run` must not start writing Zc.mat on its own"
    );
    assert_eq!(
        std::fs::read_dir(&directory).unwrap().count(),
        0,
        "`run` wrote a file it did not write in 0.1"
    );
    let json: serde_json::Value = serde_json::from_slice(&output.stdout).expect("stdout is JSON");
    assert_eq!(json["frequencies_hz"].as_array().unwrap().len(), 4);

    let asked = fasterhenry(
        &directory,
        &["run", deck.to_str().unwrap(), "--zc-mat", "Zc.mat"],
    );
    assert!(asked.status.success(), "{}", stderr(&asked));
    assert!(directory.join("Zc.mat").is_file());

    std::fs::remove_dir_all(&directory).unwrap();
}

/// Nothing is silently ignored on either path: an unrecognized option or an
/// extra positional is an error that names the offending argument, and no
/// sweep runs.
#[test]
fn unrecognized_arguments_are_errors_naming_them() {
    let directory = scratch("unrecognized-arguments");
    let deck = fixture("spiral.inp");
    let deck = deck.to_str().unwrap();

    for args in [
        vec![deck, "--bogus"],
        vec!["--bogus", deck],
        vec![deck, "--bogus=1"],
        vec![deck, "extra-positional"],
        vec!["run", deck, "--bogus"],
    ] {
        let output = fasterhenry(&directory, &args);
        assert!(
            !output.status.success(),
            "{args:?} should have been rejected"
        );
        let message = stderr(&output);
        let named = if args.contains(&"extra-positional") {
            "extra-positional"
        } else {
            "--bogus"
        };
        assert!(
            message.contains(named),
            "the error should name {named}: {message}"
        );
        assert!(output.stdout.is_empty(), "no sweep should have run");
    }
    assert!(!directory.join("Zc.mat").exists(), "no output on an error");

    // A deck that is simply missing is a plain error too, not a usage dump.
    let output = fasterhenry(&directory, &["no-such-deck.inp"]);
    assert!(!output.status.success());
    assert!(stderr(&output).contains("no-such-deck.inp"));

    std::fs::remove_dir_all(&directory).unwrap();
}

/// `--solver` (issue #44) reaches both forms, and a forced iterative run
/// still announces itself on stderr.
#[test]
fn solver_override_reaches_both_forms() {
    let directory = scratch("solver-override");
    let deck = fixture("spiral.inp");
    let deck = deck.to_str().unwrap();
    let one_frequency = ["--freq", "1e6", "1e6", "1"];

    for form in [vec![deck], vec!["run", deck]] {
        for (choice, announces) in [("dense", false), ("iterative", true)] {
            let mut args = form.clone();
            args.extend_from_slice(&["--solver", choice]);
            args.extend_from_slice(&one_frequency);
            let output = fasterhenry(&directory, &args);
            assert!(output.status.success(), "{}", stderr(&output));
            assert_eq!(
                stderr(&output).contains("solver: iterative"),
                announces,
                "--solver {choice} in {form:?}: {}",
                stderr(&output)
            );
        }
    }
    std::fs::remove_dir_all(&directory).unwrap();
}

/// Both forms answer `--version` and `--help`, and `fasterhenry help` still
/// lists the `run` subcommand.
#[test]
fn help_and_version_describe_both_forms() {
    let directory = scratch("help-and-version");

    let version = fasterhenry(&directory, &["--version"]);
    assert!(version.status.success());
    let text = String::from_utf8_lossy(&version.stdout).into_owned();
    assert!(text.starts_with("fasterhenry "), "{text}");

    // The bare form's help is the option list, and it points at `run`.
    let help = fasterhenry(&directory, &["--help"]);
    assert!(help.status.success());
    let text = String::from_utf8_lossy(&help.stdout).into_owned();
    assert!(
        text.contains("Usage: fasterhenry [OPTIONS] <INPUT>"),
        "{text}"
    );
    assert!(text.contains("fasterhenry run <INPUT>"), "{text}");

    // `help` keeps the 0.1 subcommand listing, and points back at the bare
    // form.
    let help = fasterhenry(&directory, &["help"]);
    assert!(help.status.success());
    let text = String::from_utf8_lossy(&help.stdout).into_owned();
    assert!(text.contains("run "), "{text}");
    assert!(text.contains("./Zc.mat"), "{text}");

    // And no arguments at all is still help (on stderr, as clap's
    // `arg_required_else_help` writes it), not a sweep.
    let nothing = fasterhenry(&directory, &[]);
    assert!(!nothing.status.success());
    assert!(
        stderr(&nothing).contains("Usage: fasterhenry [OPTIONS] <INPUT>"),
        "{}",
        stderr(&nothing)
    );

    std::fs::remove_dir_all(&directory).unwrap();
}

/// The parse itself, without a process: the first argument picks the form,
/// and only the bare one defaults `--zc-mat`.
#[test]
fn the_first_argument_picks_the_form() {
    use fasterhenry_cli::cli::{Invocation, DEFAULT_ZC_MAT};

    let bare = Invocation::try_parse_from(["fasterhenry", "deck.inp"]).unwrap();
    assert!(matches!(bare, Invocation::Bare(_)));
    assert_eq!(bare.args().input, Path::new("deck.inp"));
    assert_eq!(bare.zc_mat(), Some(Path::new(DEFAULT_ZC_MAT)));

    let run = Invocation::try_parse_from(["fasterhenry", "run", "deck.inp"]).unwrap();
    assert!(matches!(run, Invocation::Run(_)));
    assert_eq!(run.args().input, Path::new("deck.inp"));
    assert_eq!(run.zc_mat(), None, "`run` keeps --zc-mat opt-in");

    // An option before the input is still the bare form.
    let bare =
        Invocation::try_parse_from(["fasterhenry", "--solver", "dense", "deck.inp"]).unwrap();
    assert!(matches!(bare, Invocation::Bare(_)));

    // `--zc-mat` wins over the bare default in either form.
    for form in [
        vec!["fasterhenry", "deck.inp", "--zc-mat", "given.mat"],
        vec!["fasterhenry", "run", "deck.inp", "--zc-mat", "given.mat"],
    ] {
        let invocation = Invocation::try_parse_from(form).unwrap();
        assert_eq!(invocation.zc_mat(), Some(Path::new("given.mat")));
    }

    // An unrecognized option is a parse error either way.
    for form in [
        vec!["fasterhenry", "deck.inp", "--bogus"],
        vec!["fasterhenry", "run", "deck.inp", "--bogus"],
    ] {
        let error = Invocation::try_parse_from(form).unwrap_err();
        assert!(error.to_string().contains("--bogus"), "{error}");
    }
}

/// A deck whose `hole point` lies wholly outside its ground plane still
/// solves (issue #105): the run succeeds, stdout is the very JSON result the
/// deck without the clause produces, and stderr carries one `warning:` line
/// naming the clause, the plane and the clause's own physical line.
#[test]
fn a_hole_off_its_plane_solves_with_a_line_numbered_warning() {
    let directory = scratch("hole-off-plane-warning");
    let original = std::fs::read_to_string(fixture("plane_fasthenry.inp")).unwrap();
    // The fixture's `G` statement starts on line 19; its `hole rect` clause
    // is the continuation on line 21. Add a point far off the plane on a
    // continuation line of its own right after it, which is line 22.
    let anchor = "+ hole rect (0.5, 4.5, 0, 1.5, 5.5, 0)\n";
    assert!(original.contains(anchor), "fixture changed");
    let line = original[..original.find(anchor).unwrap()].lines().count() + 2;
    assert_eq!(line, 22);
    let warned = original.replace(anchor, &format!("{anchor}+ hole point (50, 3, 0)\n"));
    std::fs::write(directory.join("plain.inp"), &original).unwrap();
    std::fs::write(directory.join("warned.inp"), &warned).unwrap();

    let plain = fasterhenry(&directory, &["run", "plain.inp"]);
    assert!(plain.status.success(), "{}", stderr(&plain));
    assert!(
        !stderr(&plain).contains("warning:"),
        "the unchanged deck warns about nothing: {}",
        stderr(&plain)
    );

    let output = fasterhenry(&directory, &["run", "warned.inp"]);
    assert!(output.status.success(), "{}", stderr(&output));
    // Byte-identical but for the wall-clock timings.
    let result = |stdout: &[u8]| {
        let mut json: serde_json::Value = serde_json::from_slice(stdout).expect("stdout is JSON");
        json["provenance"]
            .as_object_mut()
            .expect("provenance")
            .remove("timing");
        json
    };
    assert_eq!(
        result(&output.stdout),
        result(&plain.stdout),
        "a hole that removes nothing must not change the result"
    );
    let text = stderr(&output);
    let warnings: Vec<&str> = text
        .lines()
        .filter(|line| line.starts_with("warning:"))
        .collect();
    assert_eq!(warnings.len(), 1, "{text}");
    let warning = warnings[0];
    assert!(
        warning.starts_with(&format!("warning: line {line}: ")),
        "{warning}"
    );
    assert!(warning.contains("'hole point'"), "{warning}");
    assert!(warning.contains("ground plane 'Gplane'"), "{warning}");
}

/// A one-frequency copy of the spiral deck in `directory`, for the
/// destination-collision tests: returns its path and its bytes.
fn deck_in(directory: &Path, name: &str) -> (PathBuf, Vec<u8>) {
    let bytes = std::fs::read(fixture("spiral.inp")).unwrap();
    let path = directory.join(name);
    std::fs::write(&path, &bytes).unwrap();
    (path, bytes)
}

/// The run was refused before it touched anything: nonzero exit, nothing on
/// stdout, and a diagnostic naming every `needle`.
fn assert_refused(output: &Output, needles: &[&str]) {
    assert!(!output.status.success(), "should have been refused");
    assert!(output.stdout.is_empty(), "no sweep should have run");
    let message = stderr(output);
    for needle in needles {
        assert!(message.contains(needle), "missing {needle:?}: {message}");
    }
}

const ONE_FREQUENCY: [&str; 4] = ["--freq", "1e6", "1e6", "1"];

/// Every output flag pointed at the input deck itself — directly, through
/// `.` components, and (on unix) through a symlink or a hard link — is
/// refused before anything is written, with both roles and paths named, and
/// the deck's bytes survive (issue #175).
#[test]
fn an_output_that_is_the_input_is_refused() {
    let directory = scratch("output-is-input");
    std::fs::create_dir(directory.join("sub")).unwrap();
    let (deck, original) = deck_in(&directory, "deck.inp");
    let mut aliases = vec![
        "deck.inp".to_string(),
        "./deck.inp".to_string(),
        "sub/../deck.inp".to_string(),
        deck.to_str().unwrap().to_string(),
    ];
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink("deck.inp", directory.join("symlink.inp")).unwrap();
        std::fs::hard_link(&deck, directory.join("hardlink.inp")).unwrap();
        aliases.push("symlink.inp".to_string());
        aliases.push("hardlink.inp".to_string());
    }
    for alias in &aliases {
        for flag in ["--json", "--zc-mat", "--spice"] {
            for form in [vec!["deck.inp"], vec!["run", "deck.inp"]] {
                let mut args = form.clone();
                args.extend_from_slice(&[flag, alias]);
                args.extend_from_slice(&ONE_FREQUENCY);
                let output = fasterhenry(&directory, &args);
                assert_refused(&output, &[flag, alias, "input", "deck.inp"]);
                assert_eq!(
                    std::fs::read(&deck).unwrap(),
                    original,
                    "{args:?} changed the deck"
                );
                assert!(
                    !directory.join("Zc.mat").exists(),
                    "{args:?} wrote Zc.mat before refusing"
                );
            }
        }
    }
    std::fs::remove_dir_all(&directory).unwrap();
}

/// A bare invocation's implicit `./Zc.mat` counts: a deck (or JSON document)
/// named `Zc.mat` in the working directory is refused, as is another output
/// flag pointed at `Zc.mat` (issue #175).
#[test]
fn the_implicit_zc_mat_collides_like_an_explicit_one() {
    let directory = scratch("implicit-zc-mat");
    let document = std::fs::read(fixture("spiral.json")).unwrap();
    std::fs::write(directory.join("Zc.mat"), &document).unwrap();
    let output = fasterhenry(&directory, &["Zc.mat"]);
    assert_refused(&output, &["default Zc.mat", "input"]);
    assert_eq!(std::fs::read(directory.join("Zc.mat")).unwrap(), document);
    // `run` writes no Zc.mat, so the same input is fine there.
    let output = fasterhenry(&directory, &["run", "Zc.mat"]);
    assert!(output.status.success(), "{}", stderr(&output));
    assert_eq!(std::fs::read(directory.join("Zc.mat")).unwrap(), document);
    std::fs::remove_file(directory.join("Zc.mat")).unwrap();

    let (_, _) = deck_in(&directory, "deck.inp");
    for (flag, alias) in [("--json", "Zc.mat"), ("--spice", "./Zc.mat")] {
        let mut args = vec!["deck.inp", flag, alias];
        args.extend_from_slice(&ONE_FREQUENCY);
        let output = fasterhenry(&directory, &args);
        assert_refused(&output, &["default Zc.mat", flag, alias]);
        assert!(!directory.join("Zc.mat").exists());
    }
    std::fs::remove_dir_all(&directory).unwrap();
}

/// Two output flags naming one file — directly, through `.` components, or
/// (on unix) through a symlink or hard link to an existing file — are
/// refused before either is written; an existing file at the shared path
/// keeps its bytes (issue #175).
#[test]
fn two_outputs_naming_one_file_are_refused() {
    let directory = scratch("two-outputs-one-file");
    std::fs::create_dir(directory.join("sub")).unwrap();
    deck_in(&directory, "deck.inp");
    let existing = b"previous contents".to_vec();
    std::fs::write(directory.join("out"), &existing).unwrap();
    let mut pairs = vec![
        ("out", "out"),
        ("out", "./out"),
        ("out", "sub/../out"),
        ("new", "./sub/../new"),
    ];
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink("out", directory.join("symlink")).unwrap();
        std::os::unix::fs::symlink("new", directory.join("dangling")).unwrap();
        std::fs::hard_link(directory.join("out"), directory.join("hardlink")).unwrap();
        pairs.push(("out", "symlink"));
        pairs.push(("out", "hardlink"));
        pairs.push(("new", "dangling"));
    }
    for (first, second) in pairs {
        for (first_flag, second_flag) in [
            ("--json", "--zc-mat"),
            ("--json", "--spice"),
            ("--zc-mat", "--spice"),
        ] {
            let mut args = vec!["run", "deck.inp", first_flag, first, second_flag, second];
            args.extend_from_slice(&ONE_FREQUENCY);
            let output = fasterhenry(&directory, &args);
            assert_refused(
                &output,
                &[first_flag, first, second_flag, second, "same file"],
            );
            assert_eq!(std::fs::read(directory.join("out")).unwrap(), existing);
            assert!(!directory.join("new").exists(), "{args:?} wrote new");
        }
    }
    std::fs::remove_dir_all(&directory).unwrap();
}

/// Distinct destinations all get written, and an unrelated existing output
/// file is still replaced, as it always was (issue #175).
#[test]
fn distinct_outputs_are_written_and_replace_unrelated_files() {
    let directory = scratch("distinct-outputs");
    let (deck, original) = deck_in(&directory, "deck.inp");
    std::fs::create_dir(directory.join("sub")).unwrap();
    for name in ["out.json", "sub/out.cir", "Zc.mat"] {
        std::fs::write(directory.join(name), b"stale").unwrap();
    }
    let mut args = vec!["deck.inp", "--json", "./out.json", "--spice", "sub/out.cir"];
    args.extend_from_slice(&ONE_FREQUENCY);
    let output = fasterhenry(&directory, &args);
    assert!(output.status.success(), "{}", stderr(&output));
    for name in ["out.json", "sub/out.cir", "Zc.mat"] {
        assert_ne!(
            std::fs::read(directory.join(name)).unwrap(),
            b"stale",
            "{name} was not replaced"
        );
    }
    let json: serde_json::Value =
        serde_json::from_slice(&std::fs::read(directory.join("out.json")).unwrap()).unwrap();
    assert_eq!(json["frequencies_hz"].as_array().unwrap().len(), 1);
    assert_eq!(std::fs::read(&deck).unwrap(), original);
    std::fs::remove_dir_all(&directory).unwrap();
}

/// Runs `--spice` on a copy of the spiral fixture renamed to `file_name`
/// and returns the exported netlist.
fn spice_export_of_renamed_spiral(scratch_name: &str, file_name: &str) -> String {
    let directory = scratch(scratch_name);
    let deck = directory.join(file_name);
    std::fs::copy(fixture("spiral.inp"), &deck).expect("copy the fixture");
    let netlist = directory.join("out.cir");
    let output = Command::new(BINARY)
        .arg("run")
        .arg(&deck)
        .arg("--freq")
        .args(["1e6", "1e6", "1"])
        .arg("--spice")
        .arg(&netlist)
        .current_dir(&directory)
        .output()
        .expect("the binary runs");
    assert!(output.status.success(), "{}", stderr(&output));
    std::fs::read_to_string(&netlist).expect("the netlist is written")
}

/// The `.subckt` and `.ends` lines of a one-port export, asserting each
/// directive appears exactly once and names `expected` as a single token.
fn assert_single_subckt(text: &str, expected: &str) {
    let subckt: Vec<&str> = text
        .lines()
        .filter(|line| line.starts_with(".subckt"))
        .collect();
    let ends: Vec<&str> = text
        .lines()
        .filter(|line| line.starts_with(".ends"))
        .collect();
    assert_eq!(subckt, vec![format!(".subckt {expected} p1 n1")], "{text}");
    assert_eq!(ends, vec![format!(".ends {expected}")], "{text}");
    // The comment header carries the name too and stays one line.
    assert_eq!(
        text.lines().filter(|line| line.starts_with('*')).count(),
        2,
        "{text}"
    );
    // The impedance stamp is intact.
    assert!(text.contains("L1 p1 a0_0 "), "{text}");
    assert!(text.contains("H1_1 a0_0 a0_1 vsense1 "), "{text}");
    assert!(text.contains("vsense1 a0_1 n1 0"), "{text}");
}

/// A plain stem passes through unchanged.
#[test]
fn spice_subckt_name_keeps_a_simple_stem() {
    let text = spice_export_of_renamed_spiral("spice-simple", "spiral.inp");
    assert_single_subckt(&text, "spiral");
}

/// Spaces, punctuation and Unicode in the file name collapse into one
/// `[A-Za-z0-9_]` token, the same on `.subckt` and `.ends`.
#[test]
fn spice_subckt_name_normalizes_unsafe_file_names() {
    for (index, (file_name, expected)) in [
        ("my coil.inp", "my_coil"),
        ("v1.2-final(x).inp", "v1_2_final_x_"),
        ("bobine\u{e9}.inp", "bobine_"),
        ("\u{7dda}\u{5708}.inp", "__"),
    ]
    .into_iter()
    .enumerate()
    {
        let text = spice_export_of_renamed_spiral(&format!("spice-unsafe-{index}"), file_name);
        assert_single_subckt(&text, expected);
    }
}

/// Tabs and newlines in the file name cannot add tokens or netlist lines,
/// so filename text cannot inject directives.
#[cfg(unix)]
#[test]
fn spice_subckt_name_neutralizes_control_characters() {
    for (index, (file_name, expected)) in [
        ("a\tb.inp", "a_b"),
        ("x\n.ends\n.subckt evil.inp", "x__ends__subckt_evil"),
    ]
    .into_iter()
    .enumerate()
    {
        let text = spice_export_of_renamed_spiral(&format!("spice-control-{index}"), file_name);
        assert_single_subckt(&text, expected);
    }
}

/// `segwid1=` on a nonuniform plane (issue #155) is a line-numbered error
/// natively and is ignored with a line-numbered warning under
/// `--fasthenry-compat`; `segwid1=` above the cell spacing on a uniform plane
/// solves with a line-numbered warning.
#[test]
fn segwid_reaches_the_executable_with_line_numbered_diagnostics() {
    let directory = scratch("segwid-diagnostics");
    let deck = |plane_tail: &str| {
        format!(
            "\
.units mm
.default sigma=5.8e4
Gp x1=0 y1=0 z1=0 x2=10 y2=0 z2=0 x3=10 y3=10 z3=0
+ thick=0.04 {plane_tail}
Nt x=5 y=5 z=0.5
Nb x=5 y=5 z=0
Ev Nt Nb w=0.2 h=0.2
.external Nt Nb
.freq fmin=1 fmax=1 ndec=1
.end
"
        )
    };
    std::fs::write(
        directory.join("nonuniform.inp"),
        deck("seg1=4 seg2=4 segwid1=0.5 file=NONE"),
    )
    .unwrap();
    std::fs::write(directory.join("wide.inp"), deck("seg1=4 seg2=4 segwid2=9")).unwrap();

    let native = fasterhenry(&directory, &["run", "nonuniform.inp"]);
    assert!(!native.status.success());
    let text = stderr(&native);
    assert!(
        text.contains("line 4") && text.contains("'segwid1'"),
        "{text}"
    );

    let compat = fasterhenry(&directory, &["run", "--fasthenry-compat", "nonuniform.inp"]);
    assert!(compat.status.success(), "{}", stderr(&compat));
    let text = stderr(&compat);
    assert!(
        text.lines()
            .any(|l| l.starts_with("warning: line 4: ") && l.contains("'segwid1' is ignored")),
        "{text}"
    );

    let wide = fasterhenry(&directory, &["run", "wide.inp"]);
    assert!(wide.status.success(), "{}", stderr(&wide));
    let text = stderr(&wide);
    assert!(
        text.lines()
            .any(|l| l.starts_with("warning: line 4: ") && l.contains("segment separation")),
        "{text}"
    );
}

/// A MAT result small enough to sit entirely in the `BufWriter` fails only
/// at the final drain. `/dev/full` opens fine (so `File::create` succeeds)
/// and rejects every write with ENOSPC; before the explicit flush the error
/// was lost when the writer was dropped and the CLI exited 0.
#[cfg(target_os = "linux")]
#[test]
fn a_failing_final_mat_drain_is_a_nonzero_exit_naming_the_path() {
    let device = Path::new("/dev/full");
    if !device.exists() {
        return;
    }
    // The destination opens for writing, so any failure is not at create.
    std::fs::OpenOptions::new()
        .write(true)
        .open(device)
        .expect("/dev/full opens for writing");

    let directory = scratch("mat-drain-failure");
    let deck = fixture("spiral.inp");
    let output = fasterhenry(
        &directory,
        &["run", deck.to_str().unwrap(), "--zc-mat", "/dev/full"],
    );
    let message = stderr(&output);
    assert!(!output.status.success(), "must exit nonzero: {message}");
    assert!(message.contains("/dev/full"), "names the path: {message}");
    assert!(
        message.contains("cannot write") && !message.contains("cannot create"),
        "fails at the write, not at create: {message}"
    );
}

/// `--currents` streams one CSV row per filament per frequency, adds an
/// additive `currents` block to the JSON, and leaves every existing key of
/// the result (and `Zc.mat`) as it is without the flag.
#[test]
fn currents_flag_writes_csv_and_json_block_without_changing_other_outputs() {
    let directory = scratch("currents-flag");
    let deck = fixture("spiral.inp");
    let deck = deck.to_str().unwrap();

    let plain = fasterhenry(&directory, &["run", deck, "--zc-mat", "plain.mat"]);
    assert!(plain.status.success(), "{}", stderr(&plain));
    let with = fasterhenry(
        &directory,
        &["run", deck, "--zc-mat", "with.mat", "--currents", "i.csv"],
    );
    assert!(with.status.success(), "{}", stderr(&with));
    assert_eq!(
        std::fs::read(directory.join("plain.mat")).unwrap(),
        std::fs::read(directory.join("with.mat")).unwrap()
    );

    let mut plain_json: serde_json::Value = serde_json::from_slice(&plain.stdout).unwrap();
    let mut with_json: serde_json::Value = serde_json::from_slice(&with.stdout).unwrap();
    assert!(plain_json.get("currents").is_none());
    let block = with_json
        .as_object_mut()
        .unwrap()
        .remove("currents")
        .unwrap();
    // Timing is wall-clock; everything else is identical.
    for json in [&mut plain_json, &mut with_json] {
        json["provenance"]["timing"] = serde_json::Value::Null;
    }
    assert_eq!(plain_json, with_json);

    let csv = std::fs::read_to_string(directory.join("i.csv")).unwrap();
    let mut lines = csv.lines();
    assert_eq!(lines.next().unwrap(), fasterhenry_cli::CURRENTS_CSV_HEADER);
    let rows: Vec<&str> = lines.collect();
    let filaments = plain_json["provenance"]["counts"]["filaments"]
        .as_u64()
        .unwrap() as usize;
    let frequencies = plain_json["frequencies_hz"].as_array().unwrap().len();
    assert_eq!(rows.len(), filaments * frequencies);
    assert!(rows.iter().all(|r| r.split(',').count() == 12));

    // The CSV's peak density agrees with the JSON block's, per frequency.
    let by_frequency = block["by_frequency"].as_array().unwrap();
    assert_eq!(by_frequency.len(), frequencies);
    for (index, entry) in by_frequency.iter().enumerate() {
        let peak_json = entry["conductors"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["peak_current_density"].as_f64().unwrap())
            .fold(0.0, f64::max);
        let peak_csv = rows[index * filaments..(index + 1) * filaments]
            .iter()
            .map(|r| r.split(',').nth(10).unwrap().parse::<f64>().unwrap())
            .fold(0.0, f64::max);
        assert!(
            (peak_json - peak_csv).abs() <= 1e-9 * peak_csv,
            "{peak_json} {peak_csv}"
        );
        assert!(
            entry["power_balance"]["relative_residual"]
                .as_f64()
                .unwrap()
                < 1e-8
        );
    }
}

/// The filament currents of a `--currents` CSV, per frequency: the
/// `(re, im)` phasors in amperes, in row order.
fn filament_currents(csv: &str) -> Vec<Vec<(f64, f64)>> {
    let mut by_frequency: Vec<(&str, Vec<(f64, f64)>)> = Vec::new();
    for row in csv.lines().skip(1) {
        let columns: Vec<&str> = row.split(',').collect();
        let current = (columns[7].parse().unwrap(), columns[8].parse().unwrap());
        match by_frequency.last_mut() {
            Some((frequency, rows)) if *frequency == columns[0] => rows.push(current),
            _ => by_frequency.push((columns[0], vec![current])),
        }
    }
    by_frequency.into_iter().map(|(_, rows)| rows).collect()
}

/// `½ Re(Iᴴ Z I)` from the result's `impedance_ohm` at frequency `index`:
/// the power the ports deliver for `excitation`.
fn delivered_power(json: &serde_json::Value, index: usize, excitation: &[(f64, f64)]) -> f64 {
    let rows = json["impedance_ohm"][index].as_array().unwrap();
    let z = |i: usize, j: usize| {
        (
            rows[i][j]["re"].as_f64().unwrap(),
            rows[i][j]["im"].as_f64().unwrap(),
        )
    };
    excitation
        .iter()
        .enumerate()
        .map(|(i, port_i)| {
            let (mut vr, mut vi) = (0.0, 0.0);
            for (j, port_j) in excitation.iter().enumerate() {
                let (zr, zim) = z(i, j);
                vr += zr * port_j.0 - zim * port_j.1;
                vi += zim * port_j.0 + zr * port_j.1;
            }
            0.5 * (port_i.0 * vr + port_i.1 * vi)
        })
        .sum()
}

/// The largest distance, in amperes, between two filament current
/// distributions of the same layout.
fn separation(a: &[Vec<(f64, f64)>], b: &[Vec<(f64, f64)>]) -> f64 {
    a.iter()
        .flatten()
        .zip(b.iter().flatten())
        .map(|(a, b)| ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt())
        .fold(0.0, f64::max)
}

/// Issue #500: `--excitation` names the port currents `--currents` solves
/// for, on both invocation forms and both solve paths. The default is the
/// unit excitation, echoed as `[re, im]` pairs; differential, common-mode,
/// port-2-only and quadrature phasors each give their own distribution —
/// exactly the linear combination of the per-port ones — and the power the
/// ports deliver through the sweep's own `Z` is the power the currents
/// dissipate. The sweep itself, and `Zc.mat`, do not depend on the
/// excitation.
#[test]
fn excitation_selects_the_port_currents_on_both_forms_and_paths() {
    type Combine = fn((f64, f64), (f64, f64)) -> (f64, f64);
    fn differential(p1: (f64, f64), p2: (f64, f64)) -> (f64, f64) {
        (p1.0 - p2.0, p1.1 - p2.1)
    }
    fn common(p1: (f64, f64), p2: (f64, f64)) -> (f64, f64) {
        (p1.0 + p2.0, p1.1 + p2.1)
    }
    fn port2_only(_: (f64, f64), p2: (f64, f64)) -> (f64, f64) {
        p2
    }
    fn quadrature(p1: (f64, f64), p2: (f64, f64)) -> (f64, f64) {
        (p1.0 - p2.1, p1.1 + p2.0)
    }
    let cases: [(&str, [[f64; 2]; 2], Combine); 4] = [
        ("1,-1", [[1.0, 0.0], [-1.0, 0.0]], differential),
        ("1,1", [[1.0, 0.0], [1.0, 0.0]], common),
        ("0,1", [[0.0, 0.0], [1.0, 0.0]], port2_only),
        ("1,0+1j", [[1.0, 0.0], [0.0, 1.0]], quadrature),
    ];

    let directory = scratch("excitation");
    let deck = fixture("twobar.inp");
    let deck = deck.to_str().unwrap();
    let bare: &[&str] = &[deck];
    let subcommand: &[&str] = &["run", deck];

    for solver in ["dense", "iterative"] {
        let run = |form: &[&str], excitation: Option<&str>| {
            let mut args: Vec<&str> = form.to_vec();
            args.extend_from_slice(&["--solver", solver, "--currents", "i.csv"]);
            if let Some(spec) = excitation {
                args.extend_from_slice(&["--excitation", spec]);
            }
            let output = fasterhenry(&directory, &args);
            assert!(
                output.status.success(),
                "{solver} {form:?} {excitation:?}: {}",
                stderr(&output)
            );
            let json: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
            let csv = std::fs::read_to_string(directory.join("i.csv")).unwrap();
            (json, filament_currents(&csv))
        };

        // The default is the unit excitation, and both forms agree.
        let (default_json, port1) = run(bare, None);
        assert_eq!(
            default_json["currents"]["excitation"],
            serde_json::json!([[1.0, 0.0], [0.0, 0.0]]),
            "{solver}"
        );
        let (_, port2) = run(bare, Some("0,1"));
        let (run_json, run_currents) = run(subcommand, Some("1,-1"));
        let (bare_json, bare_currents) = run(bare, Some("1,-1"));
        assert_eq!(run_json["currents"], bare_json["currents"], "{solver}");
        assert_eq!(run_currents, bare_currents, "{solver}");

        let mut seen = vec![port1.clone()];
        for (spec, echo, combine) in cases {
            let (json, currents) = run(bare, Some(spec));
            assert_eq!(
                json["currents"]["excitation"],
                serde_json::json!(echo),
                "{solver}: {spec}"
            );
            assert_eq!(currents.len(), port1.len(), "{solver}: {spec}");
            // The distribution is the per-port ones combined as the
            // excitation says — sign, order and phase included.
            let mut gap = 0.0_f64;
            for ((rows, p1), p2) in currents.iter().zip(&port1).zip(&port2) {
                assert_eq!(rows.len(), p1.len(), "{solver}: {spec}");
                for ((current, a), b) in rows.iter().zip(p1).zip(p2) {
                    let expected = combine(*a, *b);
                    gap = gap
                        .max((current.0 - expected.0).abs())
                        .max((current.1 - expected.1).abs());
                }
            }
            assert!(
                gap < 1e-8,
                "{solver}: {spec} deviates from its linear combination by {gap:e}"
            );
            // And so it is a distribution of its own.
            for other in &seen {
                assert!(
                    separation(&currents, other) > 1e-3,
                    "{solver}: {spec} repeats another excitation's distribution"
                );
            }
            seen.push(currents);

            // Power balance: what the ports deliver through Z is what the
            // filaments dissipate.
            let excitation: Vec<(f64, f64)> = echo.iter().map(|[re, im]| (*re, *im)).collect();
            for (index, entry) in json["currents"]["by_frequency"]
                .as_array()
                .unwrap()
                .iter()
                .enumerate()
            {
                let dissipated = entry["power_balance"]["dissipated_w"].as_f64().unwrap();
                let delivered = delivered_power(&json, index, &excitation);
                assert!(
                    (delivered - dissipated).abs() <= 1e-9 * dissipated,
                    "{solver}: {spec} at {} Hz: {delivered} vs {dissipated}",
                    json["frequencies_hz"][index]
                );
                assert!(
                    entry["power_balance"]["relative_residual"]
                        .as_f64()
                        .unwrap()
                        < 1e-9,
                    "{solver}: {spec}: {entry}"
                );
            }
            // The sweep does not depend on the excitation.
            assert_eq!(
                json["impedance_ohm"], default_json["impedance_ohm"],
                "{solver}: {spec}"
            );
        }
    }

    // Nor does `Zc.mat`.
    let plain = fasterhenry(
        &directory,
        &[deck, "--solver", "iterative", "--zc-mat", "plain.mat"],
    );
    assert!(plain.status.success(), "{}", stderr(&plain));
    let excited = fasterhenry(
        &directory,
        &[
            deck,
            "--solver",
            "iterative",
            "--zc-mat",
            "excited.mat",
            "--currents",
            "i.csv",
            "--excitation",
            "1,0+1j",
        ],
    );
    assert!(excited.status.success(), "{}", stderr(&excited));
    assert_eq!(
        std::fs::read(directory.join("plain.mat")).unwrap(),
        std::fs::read(directory.join("excited.mat")).unwrap()
    );
    std::fs::remove_dir_all(&directory).unwrap();
}

/// `--excitation` fails cleanly — non-zero exit, the diagnostic on stderr,
/// no result on stdout — when there is no `--currents` for it to excite,
/// or when it is not one finite phasor per port. Each diagnostic names
/// `--excitation` and what is wrong.
#[test]
fn invalid_excitations_are_named_errors() {
    let directory = scratch("excitation-refused");
    let deck = fixture("twobar.inp");
    let deck = deck.to_str().unwrap();
    let csv = directory.join("i.csv");
    let valid = fasterhenry(
        &directory,
        &["run", deck, "--currents", "i.csv", "--excitation", "-1,1"],
    );
    assert!(valid.status.success(), "{}", stderr(&valid));
    let original_csv = std::fs::read(&csv).unwrap();
    assert!(!original_csv.is_empty());

    for (args, named) in [
        // Without --currents, on both forms: the missing flag is named.
        (
            vec![deck, "--excitation", "1,-1"],
            "--excitation needs --currents",
        ),
        (
            vec!["run", deck, "--excitation", "1,-1"],
            "--excitation needs --currents",
        ),
        // Wrong port count: expected and supplied, too few and too many.
        (
            vec!["run", deck, "--currents", "i.csv", "--excitation", "1"],
            "1 entry, but the problem has 2 ports",
        ),
        (
            vec![deck, "--currents", "i.csv", "--excitation", "1,0,0"],
            "3 entries, but the problem has 2 ports",
        ),
        // Non-finite components.
        (
            vec!["run", deck, "--currents", "i.csv", "--excitation", "1,nan"],
            "entry 2: 'nan' is not a finite phasor",
        ),
        (
            vec!["run", deck, "--currents", "i.csv", "--excitation", "inf,1"],
            "entry 1: 'inf' is not a finite phasor",
        ),
        // Malformed tokens.
        (
            vec!["run", deck, "--currents", "i.csv", "--excitation", "1,abc"],
            "entry 2: 'abc' is not a phasor",
        ),
        (
            vec!["run", deck, "--currents", "i.csv", "--excitation", "1;2"],
            "entry 1: '1;2' is not a phasor",
        ),
        (
            vec!["run", deck, "--currents", "i.csv", "--excitation", "1,2j3"],
            "entry 2: '2j3' is not a phasor",
        ),
        (
            vec!["run", deck, "--currents", "i.csv", "--excitation", "1,"],
            "entry 2: '' is not a phasor",
        ),
    ] {
        let output = fasterhenry(&directory, &args);
        assert!(
            !output.status.success(),
            "{args:?} should have been refused, got {}",
            stderr(&output)
        );
        let message = stderr(&output);
        assert!(
            message.contains("--excitation") && message.contains(named),
            "{args:?}: {message}"
        );
        assert!(
            output.stdout.is_empty(),
            "{args:?}: no result on a refused run"
        );
        assert!(
            std::fs::read(&csv).unwrap() == original_csv,
            "{args:?}: refusal changed the existing currents CSV"
        );
    }

    // A portless problem has nothing to excite, whatever the phasors.
    let mut problem = fasterhenry_cli::read_inputs(&fixture("twobar.inp")).unwrap();
    problem.ports.clear();
    let document = directory.join("noports.json");
    std::fs::write(&document, serde_json::to_string(&problem).unwrap()).unwrap();
    let output = fasterhenry(
        &directory,
        &[
            "run",
            document.to_str().unwrap(),
            "--currents",
            "i.csv",
            "--excitation",
            "1",
        ],
    );
    assert!(!output.status.success(), "{}", stderr(&output));
    let message = stderr(&output);
    assert!(
        message.contains("--excitation") && message.contains("no ports"),
        "{message}"
    );
    assert!(output.stdout.is_empty());
    assert!(
        std::fs::read(&csv).unwrap() == original_csv,
        "portless problem changed the existing currents CSV"
    );
    std::fs::remove_dir_all(&directory).unwrap();
}

/// Issue #295: a run with a conductivity model adds an additive
/// `conductivity` object to its JSON — one entry per assigned segment with
/// the model, its assumptions and the inputs, and the effective σ the segment
/// was solved with — on stdout and in `--json`, beside the `currents` block
/// when that is asked for too. The echo equals the library's report, and a
/// control with the echoed σ solved as a plain constant reproduces the
/// modeled impedances. A run without a model still prints the plain result:
/// no `conductivity` key, and nothing else moved.
#[test]
fn conductivity_model_is_echoed_in_the_json_result() {
    let directory = scratch("conductivity-echo");
    let mut document = serde_json::json!({
        "geometry": {
            "nodes": [{ "x": 0.0, "y": 0.0, "z": 0.0 }, { "x": 1e-5, "y": 0.0, "z": 0.0 }],
            "segments": [
                { "a": 0, "b": 1, "width": 68e-9, "height": 45e-9, "sigma": 5.8e7 }
            ]
        },
        "ports": [{ "positive": 0, "negative": 1 }],
        "discretization": { "uniform": { "nw": 3, "nh": 2 } },
        "frequencies_hz": [0.0, 1e9],
        "conductivity": {
            "temperature_k": 358.15,
            "reference_temperature_k": 293.15,
            "size_effects": true,
            "segments": [{ "material": "cu", "alpha_per_k": 0.003947 }]
        }
    });
    let write = |name: &str, document: &serde_json::Value| {
        let path = directory.join(name);
        std::fs::write(&path, document.to_string()).unwrap();
        path.to_str().unwrap().to_owned()
    };
    let wire = write("wire.json", &document);

    let modeled = fasterhenry(&directory, &["run", &wire]);
    assert!(modeled.status.success(), "{}", stderr(&modeled));
    let stdout: serde_json::Value = serde_json::from_slice(&modeled.stdout).unwrap();
    assert_eq!(stdout["schema_version"], 1);
    let to_file = fasterhenry(&directory, &["run", &wire, "--json", "out.json"]);
    assert!(to_file.status.success(), "{}", stderr(&to_file));
    assert!(
        to_file.stdout.is_empty(),
        "--json redirects the result from stdout"
    );
    let file: serde_json::Value =
        serde_json::from_slice(&std::fs::read(directory.join("out.json")).unwrap()).unwrap();
    let mut stdout_untimed = stdout.clone();
    stdout_untimed["provenance"]["timing"] = serde_json::Value::Null;
    let mut file_untimed = file;
    file_untimed["provenance"]["timing"] = serde_json::Value::Null;
    assert_eq!(
        stdout_untimed, file_untimed,
        "--json writes what stdout prints"
    );

    // The echo is the library's report, to the last digit.
    let problem: fasterhenry_cli::Problem = serde_json::from_value(document.clone()).unwrap();
    let report = fasterhenry_cli::materials::effective_conductivity(&problem)
        .unwrap()
        .unwrap();
    let echo = stdout["conductivity"]
        .as_object()
        .expect("the conductivity echo");
    assert_eq!(echo.len(), 5, "{echo:?}");
    assert_eq!(
        stdout["conductivity"],
        serde_json::to_value(&report).unwrap()
    );
    assert_eq!(
        stdout["conductivity"]["segments"][0]["model"],
        "chawla_eq6_wire"
    );
    let sigma = report.segments[0].effective_sigma_s_per_m;
    assert!(sigma < 5.8e7);

    // The same line as a plain constant with the echoed σ solves identically.
    document["geometry"]["segments"][0]["sigma"] = serde_json::json!(sigma);
    document.as_object_mut().unwrap().remove("conductivity");
    let control = fasterhenry(&directory, &["run", &write("control.json", &document)]);
    assert!(control.status.success(), "{}", stderr(&control));
    let mut control_json: serde_json::Value = serde_json::from_slice(&control.stdout).unwrap();
    assert!(
        control_json.get("conductivity").is_none(),
        "a run without a model prints no `conductivity` key"
    );
    let keys: Vec<&str> = control_json
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(
        keys,
        [
            "frequencies_hz",
            "impedance_ohm",
            "ports",
            "provenance",
            "schema_version"
        ],
        "the plain result's keys are exactly what they were"
    );
    let mut modeled_json = stdout.clone();
    modeled_json.as_object_mut().unwrap().remove("conductivity");
    for json in [&mut modeled_json, &mut control_json] {
        json["provenance"]["timing"] = serde_json::Value::Null;
    }
    assert_eq!(
        modeled_json, control_json,
        "the echoed σ is the σ that was solved"
    );

    // The block composes with `--currents`.
    let both = fasterhenry(&directory, &["run", &wire, "--currents", "i.csv"]);
    assert!(both.status.success(), "{}", stderr(&both));
    let both: serde_json::Value = serde_json::from_slice(&both.stdout).unwrap();
    assert!(both["currents"].is_object());
    assert_eq!(both["conductivity"], stdout["conductivity"]);

    std::fs::remove_dir_all(&directory).unwrap();
}

#[test]
fn plane_and_modeled_vias_match_the_echoed_sigma() {
    let directory = scratch("plane-conductivity");
    let solve = |doc: &serde_json::Value| {
        std::fs::write(directory.join("plane.json"), doc.to_string()).unwrap();
        let output = fasterhenry(
            &directory,
            &["run", "plane.json", "--currents", "plane.csv"],
        );
        assert!(output.status.success(), "{}", stderr(&output));
        let mut result: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        result["provenance"]["timing"] = serde_json::Value::Null;
        result
    };
    let mut doc: serde_json::Value = serde_json::from_str(include_str!("data/plane.json")).unwrap();
    doc["conductivity"] = serde_json::json!({
        "temperature_k": 358.15, "reference_temperature_k": 293.15,
        "segments": [{"material": "cu", "alpha_per_k": 0.003947}, null]
    });
    doc["discretization"] = serde_json::json!({"per_segment": [{"nw":2,"nh":1},{"nw":1,"nh":1}]});
    doc["coupling"] =
        serde_json::json!({"segment_groups": ["vias","vias"], "couples": [["vias",""]]});
    let mut modeled = solve(&doc);
    let report = modeled
        .as_object_mut()
        .unwrap()
        .remove("conductivity")
        .unwrap();
    assert_eq!(report["segments"].as_array().unwrap().len(), 1);
    let sigma = &report["segments"][0]["effective_sigma_s_per_m"];
    assert!(sigma.as_f64().unwrap() < 5.8e7);
    assert_eq!(modeled["provenance"]["counts"]["filaments"], 39);
    doc["geometry"]["segments"][0]["sigma"] = sigma.clone();
    doc.as_object_mut().unwrap().remove("conductivity");
    assert_eq!(modeled, solve(&doc));
    std::fs::remove_dir_all(directory).unwrap();
}

/// Issue #295: a model the solve refuses is a named error on stderr with a
/// nonzero exit and no result on stdout — here a Cu wire narrower than the
/// mean free path, and an unknown material at parse time.
#[test]
fn an_invalid_conductivity_model_is_a_named_error() {
    let directory = scratch("conductivity-refused");
    let mut document = serde_json::json!({
        "geometry": {
            "nodes": [{ "x": 0.0, "y": 0.0, "z": 0.0 }, { "x": 1e-5, "y": 0.0, "z": 0.0 }],
            "segments": [
                { "a": 0, "b": 1, "width": 30e-9, "height": 45e-9, "sigma": 5.8e7 }
            ]
        },
        "ports": [{ "positive": 0, "negative": 1 }],
        "discretization": { "uniform": { "nw": 3, "nh": 2 } },
        "frequencies_hz": [0.0],
        "conductivity": {
            "temperature_k": 293.15,
            "reference_temperature_k": 293.15,
            "size_effects": true,
            "segments": [{ "material": "cu" }]
        }
    });
    for (width, material, named) in [
        (30e-9, "cu", "mean free path"),
        (68e-9, "au", "unknown variant `au`"),
    ] {
        document["geometry"]["segments"][0]["width"] = serde_json::json!(width);
        document["conductivity"]["segments"][0]["material"] = serde_json::json!(material);
        let path = directory.join("wire.json");
        std::fs::write(&path, document.to_string()).unwrap();
        let output = fasterhenry(&directory, &["run", path.to_str().unwrap()]);
        assert!(
            !output.status.success(),
            "must exit nonzero: {}",
            stderr(&output)
        );
        assert!(stderr(&output).contains(named), "{}", stderr(&output));
        assert!(output.stdout.is_empty(), "no result on a refused run");
    }
    std::fs::remove_dir_all(&directory).unwrap();
}

/// A two-segment line — 10 µm each, 68 nm × 45 nm — whose segments are
/// assigned `materials` in order, run at 400 K from a 300 K reference. The σ
/// and α of each segment are arbitrary inputs, not any metal's values: the
/// model holds no coefficient, and no parameter at all for aluminum or
/// tungsten.
fn two_metal_document(materials: [&str; 2], size_effects: bool) -> serde_json::Value {
    serde_json::json!({
        "geometry": {
            "nodes": [
                { "x": 0.0, "y": 0.0, "z": 0.0 },
                { "x": 1e-5, "y": 0.0, "z": 0.0 },
                { "x": 2e-5, "y": 0.0, "z": 0.0 }
            ],
            "segments": [
                { "a": 0, "b": 1, "width": 68e-9, "height": 45e-9, "sigma": 3.0e7 },
                { "a": 1, "b": 2, "width": 68e-9, "height": 45e-9, "sigma": 2.0e7 }
            ]
        },
        "ports": [{ "positive": 0, "negative": 2 }],
        "discretization": { "uniform": { "nw": 3, "nh": 2 } },
        "frequencies_hz": [0.0, 1e9],
        "conductivity": {
            "temperature_k": 400.0,
            "reference_temperature_k": 300.0,
            "size_effects": size_effects,
            "segments": [
                { "material": materials[0], "alpha_per_k": 0.004 },
                { "material": materials[1], "alpha_per_k": 0.005 }
            ]
        }
    })
}

/// Issue #477: aluminum and tungsten are declarable. The temperature rule
/// reads only a segment's σ and the user's α, so a document naming them
/// solves, and each segment's echo names its own metal beside
/// `σeff = σ / (1 + α (T − Tref))`. Naming a sourced metal in their place
/// changes that one echoed field and not a digit else, of the report or of
/// the result.
#[test]
fn aluminum_and_tungsten_solve_with_the_temperature_rule() {
    let directory = scratch("conductivity-al-w");
    let solve = |document: &serde_json::Value| {
        let path = directory.join("line.json");
        std::fs::write(&path, document.to_string()).unwrap();
        let output = fasterhenry(&directory, &["run", path.to_str().unwrap()]);
        assert!(output.status.success(), "{}", stderr(&output));
        let mut result: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        result["provenance"]["timing"] = serde_json::Value::Null;
        result
    };

    let modeled = solve(&two_metal_document(["al", "w"], false));
    let echo = modeled["conductivity"]["segments"].as_array().unwrap();
    assert_eq!(echo.len(), 2);
    for (entry, (metal, sigma, alpha)) in
        echo.iter().zip([("al", 3.0e7, 0.004), ("w", 2.0e7, 0.005)])
    {
        assert_eq!(entry["material"], metal);
        assert_eq!(entry["model"], "bulk");
        assert_eq!(entry["reference_sigma_s_per_m"], sigma);
        assert_eq!(entry["alpha_per_k"], alpha);
        assert!(
            entry.get("mean_free_path_m").is_none(),
            "no scattering input was applied to `{metal}`"
        );
        let expected: f64 = sigma / (1.0 + alpha * (400.0 - 300.0));
        let effective = entry["effective_sigma_s_per_m"].as_f64().unwrap();
        assert!(
            ((effective - expected) / expected).abs() < 1e-12,
            "{metal}: {effective:e} vs {expected:e}"
        );
    }

    for sourced in ["cu", "ru", "co"] {
        let mut expected = modeled.clone();
        for entry in expected["conductivity"]["segments"].as_array_mut().unwrap() {
            entry["material"] = serde_json::json!(sourced);
        }
        assert_eq!(
            solve(&two_metal_document([sourced, sourced], false)),
            expected,
            "`{sourced}` in place of `al` and `w` changes only the echoed name"
        );
    }
    std::fs::remove_dir_all(&directory).unwrap();
}

/// Issue #477: no mean free path or scattering parameter has been read from
/// a publication for aluminum or tungsten, so `size_effects` on such a
/// segment is a refusal naming the metal and what is missing — a nonzero
/// exit, nothing on stdout and no output file — never a solve with another
/// metal's parameters. The copper segment beside it would have modeled.
#[test]
fn a_size_effect_without_sourced_parameters_is_a_named_error() {
    let directory = scratch("conductivity-unsourced");
    for (materials, segment, metal) in [(["al", "cu"], 0, "aluminum"), (["cu", "w"], 1, "tungsten")]
    {
        let path = directory.join("line.json");
        std::fs::write(&path, two_metal_document(materials, true).to_string()).unwrap();
        let output = fasterhenry(
            &directory,
            &[
                "run",
                path.to_str().unwrap(),
                "--json",
                "out.json",
                "--currents",
                "i.csv",
            ],
        );
        assert!(
            !output.status.success(),
            "must exit nonzero: {}",
            stderr(&output)
        );
        let message = stderr(&output);
        for named in [
            format!("segment {segment}"),
            metal.to_owned(),
            "size_effects".to_owned(),
            "mean free path".to_owned(),
            "scattering parameters".to_owned(),
        ] {
            assert!(message.contains(&named), "`{named}` is not in: {message}");
        }
        assert!(output.stdout.is_empty(), "no result on a refused run");
        for written in ["out.json", "i.csv"] {
            assert!(
                !directory.join(written).exists(),
                "`{written}` was written by a refused run"
            );
        }
    }
    std::fs::remove_dir_all(&directory).unwrap();
}

/// The README's pasted `$ fasterhenry --help` block is the crates.io page's
/// only in-page option reference, so it is pinned here to the command's real
/// rendered long help: when an `#[arg]` doc comment changes, this fails on
/// the first differing line until the paste is updated to match. Trailing
/// whitespace is stripped from both sides before comparing — the real output
/// carries trailing spaces on one blank line that the README (which has none
/// anywhere) rightly omits.
#[test]
fn readme_help_block_matches_rendered_long_help() {
    use clap::CommandFactory;

    let readme = include_str!("../README.md");
    let lines: Vec<&str> = readme.lines().collect();
    let marker = lines
        .iter()
        .position(|&line| line == "$ fasterhenry --help")
        .expect("README should contain a `$ fasterhenry --help` block");
    let block: Vec<&str> = lines[marker + 1..]
        .iter()
        .take_while(|&&line| line != "```")
        .copied()
        .collect();
    assert!(
        !block.is_empty(),
        "README's `$ fasterhenry --help` block is empty; was its fence moved?"
    );

    let rendered: Vec<String> = fasterhenry_cli::cli::BareCli::command()
        .render_long_help()
        .to_string()
        .lines()
        .map(str::to_string)
        .collect();

    assert_eq!(
        block.len(),
        rendered.len(),
        "README help block is {} lines but the rendered long help is {}",
        block.len(),
        rendered.len()
    );
    for (offset, (pasted, real)) in block.iter().zip(&rendered).enumerate() {
        assert_eq!(
            pasted.trim_end(),
            real.trim_end(),
            "README help block line {} (README line {}) differs:\n  pasted: {pasted:?}\n  real:   {real:?}",
            offset + 1,
            marker + 2 + offset
        );
    }
}

#[test]
fn a_broadband_export_leaves_the_single_frequency_one_unchanged() {
    let directory = scratch("spice-broadband");
    let input = fixture("spiral.inp");
    let input = input.to_str().unwrap();
    let run = |solver, extra: &[&str]| {
        let mut args = vec![
            "run", input, "--solver", solver, "--json", "out.json", "--spice", "one.cir",
        ];
        args.extend_from_slice(extra);
        let output = fasterhenry(&directory, &args);
        assert!(output.status.success(), "{}", stderr(&output));
        (
            std::fs::read(directory.join("one.cir")).unwrap(),
            stderr(&output),
        )
    };
    for solver in ["auto", "iterative"] {
        let (alone, _) = run(solver, &[]);
        let (beside, report) = run(
            solver,
            &["--spice-broadband", "band.cir", "--spice-band", "0", "1e9"],
        );
        assert_eq!(alone, beside);
        let netlist = std::fs::read_to_string(directory.join("band.cir")).unwrap();
        let summary = report
            .lines()
            .find_map(|line| line.strip_prefix("spice broadband: "))
            .unwrap();
        assert!(summary.starts_with("kept "));
        assert!(summary.contains(" modes; band 0e0 to 1e9 Hz; largest relative error "));
        assert!(summary.ends_with("(requested 1e-3)"));
        assert!(netlist
            .lines()
            .any(|line| line.strip_prefix("* ") == Some(summary)));
        if solver == "auto" {
            assert!(summary.contains(" of 40 modes;"));
        }
        assert!(netlist.contains("\n.subckt spiral p1 n1\n"), "{netlist}");
        assert!(netlist.ends_with(".ends spiral\n"), "{netlist}");
    }
}

#[test]
fn a_broadband_export_that_cannot_be_built_is_an_error_and_writes_nothing() {
    let directory = scratch("spice-broadband-refused");
    let input = fixture("spiral.inp");
    let input = input.to_str().unwrap();
    let base = ["run", input, "--json", "out.json"];
    // Stress the iterative reduction across a band wider than its shift
    // grid. It misses this tight (but valid) tolerance.
    let band = [
        "--spice-broadband",
        "band.cir",
        "--spice-band",
        "1e6",
        "1e17",
    ];
    for (extra, needle) in [
        (
            &["--solver", "iterative", "--spice-tol", "1e-9"][..],
            "not the requested 1e-9",
        ),
        (&["--spice-tol=-1"][..], "invalid tolerance"),
    ] {
        let args: Vec<&str> = base.iter().chain(&band).chain(extra).copied().collect();
        assert_refused(
            &fasterhenry(&directory, &args),
            &["--spice-broadband", needle],
        );
    }
    // The new output is a destination like the others.
    let (_, before) = deck_in(&directory, "deck.inp");
    let output = fasterhenry(
        &directory,
        &[
            "run",
            "deck.inp",
            "--spice-broadband",
            "deck.inp",
            "--spice-band",
            "0",
            "1e9",
        ],
    );
    assert_refused(&output, &["--spice-broadband", "is the input"]);
    assert_eq!(std::fs::read(directory.join("deck.inp")).unwrap(), before);
    for extra in [&band[..2], &band[2..]] {
        let args: Vec<&str> = base.iter().chain(extra).copied().collect();
        assert!(!fasterhenry(&directory, &args).status.success());
    }
    assert!(!directory.join("out.json").exists());
    assert!(!directory.join("band.cir").exists());
}

// Generate the same square meander used to benchmark the solver crossover.
#[path = "../../fasterhenry/benches/support.rs"]
#[allow(dead_code)]
mod scaling_fixture;

#[test]
#[ignore = "large broadband export; see docs/output-formats.md for the release-mode command"]
fn auto_exports_a_broadband_meander_above_the_dense_limit() {
    let (geometry, port) = scaling_fixture::meander(50);
    let problem = serde_json::json!({
        "geometry": geometry,
        "ports": [port],
        "discretization": fasterhenry::Discretization::uniform(
            scaling_fixture::SUBDIVISION_NW, scaling_fixture::SUBDIVISION_NH
        ),
        "frequencies_hz": [1e7, 1e8, 1e9],
    });
    let directory = scratch("broadband-meander");
    std::fs::write(directory.join("meander.json"), problem.to_string()).unwrap();
    let output = fasterhenry(
        &directory,
        &[
            "run",
            "meander.json",
            "--json",
            "sweep.json",
            "--spice-broadband",
            "band.cir",
            "--spice-band",
            "1e7",
            "1e9",
            "--spice-tol",
            "1e-4",
        ],
    );
    let report = stderr(&output);
    assert!(output.status.success(), "{report}");
    let sweep: fasterhenry::SweepResult =
        serde_json::from_slice(&std::fs::read(directory.join("sweep.json")).unwrap()).unwrap();
    assert_eq!(sweep.provenance.counts.filaments, 10_200);
    assert!(report.contains("solver: iterative"), "{report}");
    let circuit = std::fs::read_to_string(directory.join("band.cir")).unwrap();
    assert!(circuit.ends_with(".ends meander\n"));
    eprintln!("Fixture: {}\n{report}", directory.display());
}

/// Three parallel bars, one port each: the smallest problem whose
/// Touchstone rows are written one per line.
const THREE_BARS: &str = "tests/data/threebar.inp";

/// A parsed Version 1.x Touchstone file.
struct Touchstone {
    option_line: String,
    /// Each frequency with its `n × n` matrix.
    points: Vec<(f64, nalgebra::DMatrix<num_complex::Complex<f64>>)>,
}

fn read_touchstone(path: &Path, n: usize) -> Touchstone {
    let text = std::fs::read_to_string(path).unwrap();
    let mut lines = text.lines().skip_while(|line| line.starts_with('!'));
    let option_line = lines.next().unwrap().to_string();
    let numbers: Vec<f64> = lines
        .flat_map(str::split_whitespace)
        .map(|token| token.parse().unwrap())
        .collect();
    let points = numbers
        .chunks(1 + 2 * n * n)
        .map(|chunk| {
            let entries = chunk[1..]
                .chunks(2)
                .map(|pair| num_complex::Complex::new(pair[0], pair[1]));
            let s = if n == 2 {
                nalgebra::DMatrix::from_iterator(n, n, entries)
            } else {
                nalgebra::DMatrix::from_row_iterator(n, n, entries)
            };
            (chunk[0], s)
        })
        .collect();
    Touchstone {
        option_line,
        points,
    }
}

/// `Z = F (I + S)(I - S)⁻¹ F` of every point of the file matches the JSON
/// `impedance_ohm` at that frequency, and the frequencies strictly increase.
fn assert_recovers_impedance(file: &Touchstone, references: &[f64], json: &serde_json::Value) {
    let n = references.len();
    let frequencies = json["frequencies_hz"].as_array().unwrap();
    assert_eq!(file.points.len(), frequencies.len());
    assert!(file.points.windows(2).all(|pair| pair[0].0 < pair[1].0));
    let identity = nalgebra::DMatrix::<num_complex::Complex<f64>>::identity(n, n);
    let f = nalgebra::DMatrix::from_fn(n, n, |i, j| {
        let value = if i == j { references[i].sqrt() } else { 0.0 };
        num_complex::Complex::new(value, 0.0)
    });
    for (frequency, s) in &file.points {
        let index = frequencies
            .iter()
            .position(|value| value.as_f64() == Some(*frequency))
            .expect("a frequency of the sweep");
        let rows = &json["impedance_ohm"][index];
        let z = nalgebra::DMatrix::from_fn(n, n, |i, j| {
            let entry = &rows[i][j];
            let part = |key: &str| entry[key].as_f64().unwrap();
            num_complex::Complex::new(part("re"), part("im"))
        });
        let back = &f * (&identity + s) * (&identity - s).try_inverse().unwrap() * &f;
        let error = (back - &z).norm() / z.norm();
        assert!(error < 1e-11, "{frequency:e} Hz: {error:e}");
    }
}

/// `--touchstone` on both forms, for one, two and three ports, with the
/// default, a single and a per-port reference, from an unsorted sweep that
/// includes DC.
#[test]
fn touchstone_recovers_the_impedance_sweep() {
    let directory = scratch("touchstone-round-trip");
    for (deck, n) in [
        (fixture("spiral.inp"), 1),
        (fixture("twobar.inp"), 2),
        (
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(THREE_BARS),
            3,
        ),
    ] {
        // The deck as a document with a DC, out-of-order sweep.
        let mut problem = fasterhenry_cli::read_inputs(&deck).unwrap();
        problem.frequencies_hz = vec![1e9, 0.0, 1e6, 1e8];
        std::fs::write(
            directory.join("problem.json"),
            serde_json::to_string(&problem).unwrap(),
        )
        .unwrap();
        let per_port: Vec<f64> = (0..n).map(|port| 50.0 + 25.0 * port as f64).collect();
        let list = per_port
            .iter()
            .map(f64::to_string)
            .collect::<Vec<_>>()
            .join(",");
        let each = if n == 1 {
            "50".to_string()
        } else {
            per_port
                .iter()
                .map(f64::to_string)
                .collect::<Vec<_>>()
                .join(" ")
        };
        for (z0, references, option_line) in [
            (None, vec![50.0; n], "# Hz S RI R 50".to_string()),
            (Some("12.5"), vec![12.5; n], "# Hz S RI R 12.5".to_string()),
            (
                Some(list.as_str()),
                per_port.clone(),
                format!("# Hz S RI R {each}"),
            ),
        ] {
            for form in [&[][..], &["run"][..]] {
                let name = format!("out.s{n}p");
                let mut args = form.to_vec();
                args.extend_from_slice(&["problem.json", "--touchstone", &name]);
                if let Some(z0) = z0 {
                    args.extend_from_slice(&["--touchstone-z0", z0]);
                }
                let output = fasterhenry(&directory, &args);
                assert!(output.status.success(), "{}", stderr(&output));
                let json: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
                let file = read_touchstone(&directory.join(&name), n);
                assert_eq!(file.option_line, option_line);
                assert_eq!(file.points[0].0, 0.0, "DC comes first");
                assert_recovers_impedance(&file, &references, &json);
            }
        }
    }
    std::fs::remove_dir_all(&directory).unwrap();
}

/// A reference far below the port impedance is an open circuit's `S = 1`, not
/// an overflow.
#[test]
fn touchstone_accepts_a_tiny_reference() {
    let directory = scratch("touchstone-tiny-reference");
    let deck = fixture("spiral.json");
    let output = fasterhenry(
        &directory,
        &[
            "run",
            deck.to_str().unwrap(),
            "--touchstone",
            "out.s1p",
            "--touchstone-z0",
            "1e-160",
        ],
    );
    assert!(output.status.success(), "{}", stderr(&output));
    let file = read_touchstone(&directory.join("out.s1p"), 1);
    assert!(!file.points.is_empty());
    for (frequency, s) in &file.points {
        assert!((s[(0, 0)] - 1.0).norm() < 1e-12, "{frequency:e} Hz: {s}");
    }
    std::fs::remove_dir_all(&directory).unwrap();
}

#[test]
fn touchstone_refuses_an_unresolved_three_port_mode() {
    let directory = scratch("touchstone-dependent-ports");
    // The third port spans both segments. Z annihilates [1, 1, -1], so S
    // must reflect that mode with coefficient -1 even at these impedances.
    let deck = ".units m
.default z=0 y=0 w=1 h=1 sigma=7e-18
na x=0
nb x=1
nc x=2
e1 na nb
e2 nb nc
.external na nb P1
.external nb nc P2
.external na nc P3
.freq fmin=0 fmax=0 ndec=1
.end";
    std::fs::write(directory.join("chain.inp"), deck).unwrap();
    let path = directory.join("chain.s3p");
    std::fs::write(&path, "previous sweep").unwrap();
    let export = |reference: &[&str]| {
        let mut args = vec!["run", "chain.inp", "--touchstone", "chain.s3p"];
        args.extend_from_slice(reference);
        fasterhenry(&directory, &args)
    };
    for reference in [&[][..], &["--touchstone-z0", "500"]] {
        let output = export(reference);
        assert!(!output.status.success());
        let message = stderr(&output);
        assert!(
            message.contains("ill-conditioned") && message.contains("0e0 Hz"),
            "{message}"
        );
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "previous sweep");
    }

    // A reference near the segment impedance resolves the same mode.
    let output = export(&["--touchstone-z0", "1e17"]);
    assert!(output.status.success(), "{}", stderr(&output));
    let file = read_touchstone(&path, 3);
    let s = &file.points[0].1;
    for i in 0..3 {
        let v_i = if i == 2 { -1.0 } else { 1.0 };
        assert!(
            (s[(i, 0)] + s[(i, 1)] - s[(i, 2)] + v_i).norm() < 1e-12,
            "{s}"
        );
    }
    std::fs::remove_dir_all(&directory).unwrap();
}

#[test]
fn touchstone_writer_requires_positive_finite_references() {
    let problem = fasterhenry_cli::read_inputs(&fixture("twobar.inp")).unwrap();
    let sweep = fasterhenry_cli::run(&problem, Some(vec![0.0])).unwrap();
    for bad in [0.0, -0.0, -1.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let error =
            fasterhenry_cli::touchstone::write_touchstone(&sweep, &[50.0, bad]).unwrap_err();
        assert!(
            error.contains("port 2") && error.contains("positive finite"),
            "{error}"
        );
    }
}

#[test]
fn touchstone_writer_requires_one_port_sized_matrix_per_frequency() {
    use fasterhenry_cli::touchstone::write_touchstone;

    let problem = fasterhenry_cli::read_inputs(&fixture("twobar.inp")).unwrap();
    let mut sweep = fasterhenry_cli::run(&problem, Some(vec![0.0, 1e6])).unwrap();
    let references = [50.0, 50.0];
    let second = sweep.impedance_ohm.pop().unwrap();
    let error = write_touchstone(&sweep, &references).unwrap_err();
    assert!(error.contains("2 frequencies"), "{error}");

    sweep.impedance_ohm.push(second.clone());
    sweep.impedance_ohm.push(second);
    let error = write_touchstone(&sweep, &references).unwrap_err();
    assert!(error.contains("2 frequencies"), "{error}");
    sweep.impedance_ohm.pop();

    for (rows, cols) in [(1, 1), (3, 3), (2, 1), (1, 2)] {
        sweep.impedance_ohm[1] = nalgebra::DMatrix::zeros(rows, cols);
        let error = write_touchstone(&sweep, &references).unwrap_err();
        assert!(
            error.contains("1e6 Hz") && error.contains(&format!("{rows}x{cols}")),
            "{error}"
        );
    }
}

#[test]
fn touchstone_writer_requires_finite_non_negative_frequencies() {
    use fasterhenry_cli::touchstone::write_touchstone;

    let problem = fasterhenry_cli::read_inputs(&fixture("twobar.inp")).unwrap();
    let mut sweep = fasterhenry_cli::run(&problem, Some(vec![1e6, -0.0])).unwrap();
    let references = [50.0, 50.0];
    let text = write_touchstone(&sweep, &references).unwrap();
    assert!(text.lines().any(|line| line.starts_with("0e0 ")));

    for bad in [-100.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        sweep.frequencies_hz[1] = bad;
        let error = write_touchstone(&sweep, &references).unwrap_err();
        assert!(
            error.contains("frequency") && error.contains("finite"),
            "{error}"
        );
    }
}

/// A refused `--touchstone` request fails before any output is created or
/// truncated.
#[test]
fn touchstone_refusals_leave_every_output_alone() {
    let directory = scratch("touchstone-refusals");
    let (deck_path, deck_bytes) = deck_in(&directory, "deck.inp");
    let deck = deck_path.to_str().unwrap();
    let mut problem = fasterhenry_cli::read_inputs(&deck_path).unwrap();
    problem.frequencies_hz = vec![1e6, 1e9, 1e6];
    std::fs::write(
        directory.join("repeated.json"),
        serde_json::to_string(&problem).unwrap(),
    )
    .unwrap();
    problem.ports.clear();
    std::fs::write(
        directory.join("noports.json"),
        serde_json::to_string(&problem).unwrap(),
    )
    .unwrap();
    std::fs::write(directory.join("old.s1p"), "old touchstone").unwrap();
    std::fs::write(directory.join("old.csv"), "old currents").unwrap();

    let refused = |input: &str, extra: &[&str], needles: &[&str]| {
        for form in [&[][..], &["run"][..]] {
            let mut args = form.to_vec();
            args.extend_from_slice(&[input, "--currents", "old.csv", "--json", "out.json"]);
            args.extend_from_slice(extra);
            let output = fasterhenry(&directory, &args);
            assert_refused(&output, needles);
            for (name, content) in [("old.s1p", "old touchstone"), ("old.csv", "old currents")] {
                assert_eq!(
                    std::fs::read_to_string(directory.join(name)).unwrap(),
                    content,
                    "{args:?} changed {name}"
                );
            }
            assert!(!directory.join("out.json").exists(), "{args:?}");
            assert!(!directory.join("Zc.mat").exists(), "{args:?}");
        }
    };
    for z0 in ["abc", "0", "-50", "nan", "inf", "50,", "50,75"] {
        refused(
            deck,
            &["--touchstone", "old.s1p", "--touchstone-z0", z0],
            &["--touchstone-z0"],
        );
    }
    refused(deck, &["--touchstone-z0", "50"], &["needs --touchstone"]);
    refused(
        "repeated.json",
        &["--touchstone", "old.s1p"],
        &["--touchstone", "repeats"],
    );
    for extra in [&[][..], &["--touchstone-z0", "50,75"][..]] {
        let mut args = vec!["--touchstone", "old.s1p"];
        args.extend_from_slice(extra);
        refused("noports.json", &args, &["--touchstone", "no ports"]);
    }
    refused(deck, &["--touchstone", deck], &["--touchstone", "input"]);
    refused(
        deck,
        &["--touchstone", "old.csv"],
        &["--currents", "--touchstone", "same file"],
    );
    assert_eq!(std::fs::read(&deck_path).unwrap(), deck_bytes);
    std::fs::remove_dir_all(&directory).unwrap();
}
