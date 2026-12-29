//! The command-line definition (clap). Lives in the library so the tests
//! can validate it and the binary stays a thin wrapper.
//!
//! Two spellings reach the same sweep: the drop-in bare form
//! `fasterhenry <deck.inp>`, for scripts written against FastHenry, and the
//! explicit `fasterhenry run <deck.inp>` of 0.1. They take the same options
//! ([`RunArgs`]) and differ only in their default output — the bare form
//! always writes a [`DEFAULT_ZC_MAT`] file, `run` writes one only when
//! `--zc-mat` asks. [`Invocation`] is the parse of either.
//!
//! These types track the command line and are not a stable library API:
//! they may change (for example, gain a field) in a patch release whenever
//! the CLI gains an option.

use clap::{Args, CommandFactory, Parser, Subcommand, ValueEnum};
use fasterhenry::SolverChoice;
use num_complex::Complex;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

/// The file a bare invocation writes the impedance sweep to when `--zc-mat`
/// does not name another path: `Zc.mat` in the working directory.
pub const DEFAULT_ZC_MAT: &str = "Zc.mat";

const ABOUT: &str = "Clean-room PEEC inductance/resistance extractor";

/// Printed under the bare form's own `--help`, where `run` is the thing the
/// reader has not been told about yet.
const BARE_AFTER_HELP: &str = "\
`fasterhenry run <INPUT> [OPTIONS]` is the same command with the same options; \
it differs only in writing no Zc.mat unless --zc-mat asks for one.";

/// Printed under `fasterhenry help`, where the bare form is the thing the
/// reader has not been told about yet.
const SUBCOMMAND_AFTER_HELP: &str = "\
With no subcommand, `fasterhenry <INPUT> [OPTIONS]` runs the same sweep and \
writes ./Zc.mat by default, for scripts that call FastHenry today. Run \
`fasterhenry --help` for that form's options.";

/// The 0.1 command line: the explicit `run` subcommand.
#[derive(Parser)]
#[command(
    name = "fasterhenry",
    version,
    long_version = version(),
    about = ABOUT,
    after_help = SUBCOMMAND_AFTER_HELP,
    arg_required_else_help = true
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Subcommand)]
pub enum Command {
    /// Run a frequency sweep on a FastHenry .inp deck or a JSON problem document.
    #[command(verbatim_doc_comment)]
    Run(RunArgs),
}

/// The bare, FastHenry-style command line: the input and the options, with
/// no subcommand in front of them.
#[derive(Parser)]
#[command(
    name = "fasterhenry",
    version,
    long_version = version(),
    about = ABOUT,
    after_help = BARE_AFTER_HELP,
    arg_required_else_help = true
)]
pub struct BareCli {
    #[command(flatten)]
    pub args: RunArgs,
}

/// The input and options both forms take.
#[derive(Args, Debug)]
pub struct RunArgs {
    /// Input: `.inp`/`.fh` deck, or a JSON problem document (any other
    /// extension).
    pub input: PathBuf,
    /// Override the deck's sweep: min Hz, max Hz, points per decade
    /// (decade-sampled, log-spaced; NDEC may be fractional but must be > 0;
    /// FMIN == FMAX runs one frequency).
    #[arg(
        long,
        value_names = ["FMIN_HZ", "FMAX_HZ", "NDEC"],
        num_args = 3,
        allow_hyphen_values = false
    )]
    pub freq: Option<Vec<f64>>,
    /// Write the JSON result to this file instead of stdout.
    #[arg(long, value_name = "OUT_JSON")]
    pub json: Option<PathBuf>,
    /// Write the impedance sweep as a binary MAT v4 `Zc.mat`-format
    /// file: `Zc_1 … Zc_K` (complex, ohms) and `freqs` (Hz). A bare
    /// invocation writes `./Zc.mat` without this flag.
    #[arg(long, value_name = "OUT_MAT")]
    pub zc_mat: Option<PathBuf>,
    /// Write a SPICE subcircuit at one frequency (coupled inductors
    /// for L, H sources for R).
    #[arg(long, value_name = "OUT_CIR")]
    pub spice: Option<PathBuf>,
    /// The frequency for `--spice`, in hertz; default: the last one.
    #[arg(long, value_name = "HZ")]
    pub spice_freq: Option<f64>,
    /// Write a broadband SPICE subcircuit from the modal reduction, valid
    /// over `--spice-band` within `--spice-tol`. Dense solver only; limits
    /// are in `docs/output-formats.md`.
    #[arg(long, value_name = "OUT_CIR", requires = "spice_band")]
    pub spice_broadband: Option<PathBuf>,
    /// The band of `--spice-broadband`: lower and upper edge, hertz.
    #[arg(
        long,
        value_names = ["FMIN_HZ", "FMAX_HZ"],
        num_args = 2,
        requires = "spice_broadband"
    )]
    pub spice_band: Option<Vec<f64>>,
    /// The largest relative impedance error `--spice-broadband` may make
    /// over its band; 0 keeps every mode. Default: 1e-3.
    #[arg(long, value_name = "REL", requires = "spice_broadband")]
    pub spice_tol: Option<f64>,
    /// Write the filament currents as CSV (one row per filament per
    /// frequency, streamed) for 1 A into port 1 with the other ports open,
    /// or for the port currents `--excitation` gives, and add a `currents`
    /// block (power balance, per-segment sums, per-conductor peak current
    /// density) to the JSON result. Columns, units and the power
    /// convention are in `docs/output-formats.md`.
    #[arg(long, value_name = "OUT_CSV")]
    pub currents: Option<PathBuf>,
    /// The port currents `--currents` solves for: one peak phasor per
    /// port, in amperes, in port order. An entry is a real literal (`1`,
    /// `-1`, `2.5e-3`), rectangular `re+imj` / `re-imj` (`0+1j`, `1-2j`)
    /// or pure imaginary `imj` (`1j`); `1,-1` is differential and `1,1`
    /// common mode. Default: 1 A into port 1, the other ports open
    #[arg(long, value_name = "PHASORS", allow_hyphen_values = true)]
    pub excitation: Option<String>,
    /// Write the sweep as a Touchstone S-parameter file (`.sNp`, N = the
    /// port count), real/imaginary pairs in increasing frequency order. A
    /// sweep that repeats a frequency is refused.
    #[arg(long, value_name = "OUT_SNP")]
    pub touchstone: Option<PathBuf>,
    /// The reference impedance of `--touchstone`, in ohms: one value for
    /// all ports, or a comma-separated list with one per port, in port
    /// order. Default: 50
    #[arg(long, value_name = "OHMS", allow_hyphen_values = true)]
    pub touchstone_z0: Option<String>,
    /// Which solve path to use. `auto` keeps the dense path up to
    /// `fasterhenry::DENSE_PATH_MAX_FILAMENTS` filaments and switches to
    /// the matrix-free precorrected-FFT + GMRES path above it; `dense`
    /// and `iterative` force one. A deck that truncates coupling
    /// (`.couples`) is dense-only.
    #[arg(long, value_enum, default_value_t = SolverArg::Auto)]
    pub solver: SolverArg,
    /// Read a `.inp`/`.fh` deck's first line as an always-ignored title,
    /// as the public FastHenry format does, for third-party decks whose
    /// line 1 is prose. Off by default: line 1 is parsed like any other
    /// and `.title <text>` sets the title. A later `.title` is still
    /// honored in this mode. Also gives a segment or ground plane with no
    /// conductivity FastHenry's copper default (5.8e7 S/m), with a warning,
    /// and turns a `.equiv` of a node with itself into a warning.
    #[arg(long)]
    pub fasthenry_compat: bool,
}

/// Which of the two entry points a command line named.
#[derive(Debug)]
pub enum Invocation {
    /// `fasterhenry <deck>`: the drop-in form, which writes
    /// [`DEFAULT_ZC_MAT`] unless `--zc-mat` names another path.
    Bare(RunArgs),
    /// `fasterhenry run <deck>`: the 0.1 form, where `--zc-mat` is opt-in.
    Run(RunArgs),
}

impl Invocation {
    /// Parses this process's own command line, exiting with clap's usage
    /// message on an unrecognized flag or a missing input — the behaviour of
    /// [`Parser::parse`].
    pub fn parse() -> Self {
        Self::try_parse_from(std::env::args_os()).unwrap_or_else(|error| error.exit())
    }

    /// [`Invocation::parse`] over an explicit argument list (program name
    /// first), returning clap's error instead of exiting the process.
    ///
    /// The first argument decides which form this is: a subcommand name of
    /// [`Cli`] (`run`, `help`) selects the 0.1 command line, anything else —
    /// a path, an option, or nothing at all — the bare one. So an option may
    /// precede the input (`fasterhenry --solver dense deck.inp`), and an
    /// unrecognized one is rejected by name either way. An input file whose
    /// own name is a subcommand name needs the subcommand form
    /// (`fasterhenry run run`) or a qualified path (`./run`).
    pub fn try_parse_from<I, T>(args: I) -> Result<Self, clap::Error>
    where
        I: IntoIterator<Item = T>,
        T: Into<OsString> + Clone,
    {
        let args: Vec<OsString> = args.into_iter().map(Into::into).collect();
        match args.get(1) {
            Some(first) if names_a_subcommand(first) => match Cli::try_parse_from(args)?.command {
                Command::Run(args) => Ok(Self::Run(args)),
            },
            _ => Ok(Self::Bare(BareCli::try_parse_from(args)?.args)),
        }
    }

    /// The input and options, whichever form supplied them.
    pub fn args(&self) -> &RunArgs {
        match self {
            Self::Bare(args) | Self::Run(args) => args,
        }
    }

    /// [`Invocation::args`], consuming the invocation. Take
    /// [`Invocation::zc_mat`] first: the default this form implies is not
    /// recoverable from the options alone.
    pub fn into_args(self) -> RunArgs {
        match self {
            Self::Bare(args) | Self::Run(args) => args,
        }
    }

    /// The MAT v4 file this invocation writes, if any: `--zc-mat`'s path, or
    /// [`DEFAULT_ZC_MAT`] for a bare invocation that gave none.
    pub fn zc_mat(&self) -> Option<&Path> {
        match self {
            Self::Bare(args) => Some(
                args.zc_mat
                    .as_deref()
                    .unwrap_or_else(|| Path::new(DEFAULT_ZC_MAT)),
            ),
            Self::Run(args) => args.zc_mat.as_deref(),
        }
    }
}

/// Whether `argument` is the name (or an alias) of one of [`Cli`]'s
/// subcommands, asked of clap itself so the two cannot drift apart.
fn names_a_subcommand(argument: &OsStr) -> bool {
    let mut command = Cli::command();
    // `help` joins the tree only once the command is built.
    command.build();
    let named = command.get_subcommands().any(|subcommand| {
        std::iter::once(subcommand.get_name())
            .chain(subcommand.get_all_aliases())
            .any(|name| argument == OsStr::new(name))
    });
    named
}

/// The `--solver` values, mapped onto [`SolverChoice`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, ValueEnum)]
pub enum SolverArg {
    /// Dense below the built-in filament threshold, matrix-free above it.
    #[default]
    Auto,
    /// Always the dense path.
    Dense,
    /// Always the matrix-free pFFT + GMRES path.
    Iterative,
}

impl From<SolverArg> for SolverChoice {
    fn from(arg: SolverArg) -> Self {
        match arg {
            SolverArg::Auto => Self::Auto,
            SolverArg::Dense => Self::Dense,
            SolverArg::Iterative => Self::Iterative,
        }
    }
}

/// The `--version` string: crate version plus the source revision stamped
/// by `build.rs` (`git describe`, or `unknown` without a repository).
/// Leaked once: clap's version wants a `&'static str`.
pub fn version() -> &'static str {
    Box::leak(
        format!(
            "{} (git: {})",
            env!("CARGO_PKG_VERSION"),
            option_env!("FASTERHENRY_GIT_DESCRIBE").unwrap_or("unknown")
        )
        .into_boxed_str(),
    )
}

/// Parses an `--excitation` value: comma-separated per-port peak phasors
/// in amperes, in port order. An entry is a real literal (`1`, `-1`,
/// `2.5e-3`), rectangular `re+imj` / `re-imj` (`0+1j`, `1-2j`) or pure
/// imaginary `imj` (`1j`, `-2.5e-3j`); whitespace around an entry is
/// ignored. `nan`, `inf` and anything else are errors naming the entry.
pub fn parse_excitation(spec: &str) -> Result<Vec<Complex<f64>>, String> {
    spec.split(',')
        .enumerate()
        .map(|(index, entry)| {
            parse_phasor(entry).map_err(|message| format!("entry {}: {message}", index + 1))
        })
        .collect()
}

/// One entry of an `--excitation` value; see [`parse_excitation`].
fn parse_phasor(entry: &str) -> Result<Complex<f64>, String> {
    let text = entry.trim();
    let malformed = || {
        format!(
            "'{text}' is not a phasor: expected a real such as -1 or 2.5e-3, \
             or rectangular such as 0+1j, 1-2j or 1j"
        )
    };
    let (real, imaginary) = match text.strip_suffix(['j', 'J']) {
        Some(body) => match split_real_imaginary(body) {
            Some(at) => (&body[..at], &body[at..]),
            // Pure imaginary: the entry's sign belongs to the imaginary part.
            None => ("0", body),
        },
        None => (text, "0"),
    };
    let component = |part: &str| part.trim().parse::<f64>().map_err(|_| malformed());
    let phasor = Complex::new(component(real)?, component(imaginary)?);
    if phasor.re.is_finite() && phasor.im.is_finite() {
        Ok(phasor)
    } else {
        Err(format!(
            "'{text}' is not a finite phasor: each component must be a finite number of amperes"
        ))
    }
}

/// Where the body of a `j`-suffixed entry (the `j` removed) splits into its
/// real and imaginary parts: the first `+` or `-` that neither leads the
/// entry nor signs an exponent. `None` for a pure imaginary entry.
fn split_real_imaginary(body: &str) -> Option<usize> {
    let bytes = body.as_bytes();
    (1..bytes.len())
        .find(|&at| matches!(bytes[at], b'+' | b'-') && !matches!(bytes[at - 1], b'e' | b'E'))
}

#[cfg(test)]
mod tests {
    use super::parse_excitation;
    use num_complex::Complex;

    fn c(re: f64, im: f64) -> Complex<f64> {
        Complex::new(re, im)
    }

    #[test]
    fn real_entries_including_signed_and_exponent_forms() {
        assert_eq!(
            parse_excitation("1,-1").unwrap(),
            vec![c(1.0, 0.0), c(-1.0, 0.0)]
        );
        assert_eq!(
            parse_excitation("-1,1").unwrap(),
            vec![c(-1.0, 0.0), c(1.0, 0.0)]
        );
        assert_eq!(
            parse_excitation(" 0 , 2.5e-3 ").unwrap(),
            vec![c(0.0, 0.0), c(2.5e-3, 0.0)]
        );
        assert_eq!(parse_excitation("+1.5").unwrap(), vec![c(1.5, 0.0)]);
        assert_eq!(
            parse_excitation(".5,-.5").unwrap(),
            vec![c(0.5, 0.0), c(-0.5, 0.0)]
        );
    }

    #[test]
    fn rectangular_and_pure_imaginary_entries() {
        assert_eq!(
            parse_excitation("1,0+1j").unwrap(),
            vec![c(1.0, 0.0), c(0.0, 1.0)]
        );
        assert_eq!(
            parse_excitation("1-2j,1+2J").unwrap(),
            vec![c(1.0, -2.0), c(1.0, 2.0)]
        );
        assert_eq!(parse_excitation("-1-1j").unwrap(), vec![c(-1.0, -1.0)]);
        // An exponent's sign is not the split.
        assert_eq!(
            parse_excitation("1.5e-3-2.5e-3j,1e+3+2j").unwrap(),
            vec![c(1.5e-3, -2.5e-3), c(1e3, 2.0)]
        );
        assert_eq!(
            parse_excitation("1j,-2.5e-3j,1e-3j").unwrap(),
            vec![c(0.0, 1.0), c(0.0, -2.5e-3), c(0.0, 1e-3)]
        );
    }

    #[test]
    fn malformed_entries_name_their_position() {
        for (spec, entry) in [
            ("1,abc", "entry 2"),
            ("1,2j3", "entry 2"),
            ("1;2", "entry 1"),
            ("1,", "entry 2"),
            ("", "entry 1"),
            ("1,+", "entry 2"),
            ("1,+j", "entry 2"),
            ("j", "entry 1"),
            ("1,1+2i", "entry 2"),
        ] {
            let error = parse_excitation(spec).unwrap_err();
            assert!(error.starts_with(entry), "{spec:?}: {error}");
            assert!(error.contains("not a phasor"), "{spec:?}: {error}");
        }
    }

    #[test]
    fn non_finite_entries_are_refused_by_name() {
        for (spec, named) in [
            ("1,nan", "'nan'"),
            ("inf,1", "'inf'"),
            ("-Infinity,1", "'-Infinity'"),
            ("1,NANj", "'NANj'"),
            ("1,0+infj", "'0+infj'"),
            ("1e308,1e309", "'1e309'"),
        ] {
            let error = parse_excitation(spec).unwrap_err();
            assert!(error.contains("not a finite phasor"), "{spec:?}: {error}");
            assert!(error.contains(named), "{spec:?}: {error}");
        }
    }
}
