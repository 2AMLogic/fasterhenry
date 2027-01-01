# fasterhenry-cli

Command-line front end for [`fasterhenry`](https://crates.io/crates/fasterhenry),
a clean-room, MIT-licensed Rust engine for **PEEC** (partial-element equivalent
circuit) extraction of resistance and inductance of 3-D conductor geometries.

This crate installs a binary named **`fasterhenry`** (the crate is
`fasterhenry-cli`; the library crate owns the `fasterhenry` package name).

> **Status: 0.2, early release.** Following semver for `0.x`, a minor release
> (`0.2`, `0.3`, …) may change the command-line interface; patch releases
> stay compatible.

## Install

```bash
cargo install fasterhenry-cli
```

## Usage

One deck, two spellings of the same command:

```bash
fasterhenry deck.inp            # writes ./Zc.mat, as a FastHenry run does
fasterhenry run deck.inp        # writes a Zc.mat only when --zc-mat asks
```

Both take the same options and produce the same JSON on stdout; they differ
only in that default output (see
[Migrating from FastHenry](#migrating-from-fasthenry)).

```text
$ fasterhenry --help
Clean-room PEEC inductance/resistance extractor

Usage: fasterhenry [OPTIONS] <INPUT>

Arguments:
  <INPUT>
          Input: `.inp`/`.fh` deck, or a JSON problem document (any other extension)

Options:
      --freq <FMIN_HZ> <FMAX_HZ> <NDEC>
          Override the deck's sweep: min Hz, max Hz, points per decade (decade-sampled, log-spaced; NDEC may be fractional but must be > 0; FMIN == FMAX runs one frequency)

      --json <OUT_JSON>
          Write the JSON result to this file instead of stdout

      --zc-mat <OUT_MAT>
          Write the impedance sweep as a binary MAT v4 `Zc.mat`-format file: `Zc_1 … Zc_K` (complex, ohms) and `freqs` (Hz). A bare invocation writes `./Zc.mat` without this flag

      --spice <OUT_CIR>
          Write a SPICE subcircuit at one frequency (coupled inductors for L, H sources for R)

      --spice-freq <HZ>
          The frequency for `--spice`, in hertz; default: the last one

      --spice-broadband <OUT_CIR>
          Write a broadband SPICE subcircuit over `--spice-band` using the selected solver. See `docs/output-formats.md` for limits

      --spice-band <FMIN_HZ> <FMAX_HZ>
          The band of `--spice-broadband`: lower and upper edge, hertz

      --spice-tol <REL>
          Maximum sampled relative impedance error for `--spice-broadband` (default 1e-3). Zero keeps all modes of the reduction and requests the 1e-9 error floor

      --currents <OUT_CSV>
          Write the filament currents as CSV (one row per filament per frequency, streamed) for 1 A into port 1 with the other ports open, or for the port currents `--excitation` gives, and add a `currents` block (power balance, per-segment sums, per-conductor peak current density) to the JSON result. Columns, units and the power convention are in `docs/output-formats.md`

      --excitation <PHASORS>
          The port currents `--currents` solves for: one peak phasor per port, in amperes, in port order. An entry is a real literal (`1`, `-1`, `2.5e-3`), rectangular `re+imj` / `re-imj` (`0+1j`, `1-2j`) or pure imaginary `imj` (`1j`); `1,-1` is differential and `1,1` common mode. Default: 1 A into port 1, the other ports open

      --touchstone <OUT_SNP>
          Write the sweep as a Touchstone S-parameter file (`.sNp`, N = the port count), real/imaginary pairs in increasing frequency order. A sweep that repeats a frequency is refused

      --touchstone-z0 <OHMS>
          The reference impedance of `--touchstone`, in ohms: one value for all ports, or a comma-separated list with one per port, in port order. Default: 50

      --solver <SOLVER>
          Which solve path to use. `auto` keeps the dense path up to `fasterhenry::DENSE_PATH_MAX_FILAMENTS` filaments and switches to the matrix-free precorrected-FFT + GMRES path above it; `dense` and `iterative` force one. A deck that truncates coupling (`.couples`) is dense-only

          Possible values:
          - auto:      Dense below the built-in filament threshold, matrix-free above it
          - dense:     Always the dense path
          - iterative: Always the matrix-free pFFT + GMRES path

          [default: auto]

      --fasthenry-compat
          Read a `.inp`/`.fh` deck's first line as an always-ignored title, as the public FastHenry format does, for third-party decks whose line 1 is prose. Off by default: line 1 is parsed like any other and `.title <text>` sets the title. A later `.title` is still honored in this mode. Also gives a segment or ground plane with no conductivity FastHenry's copper default (5.8e7 S/m), with a warning, and turns a `.equiv` of a node with itself into a warning

  -h, --help
          Print help (see a summary with '-h')

  -V, --version
          Print version

`fasterhenry run <INPUT> [OPTIONS]` is the same command with the same options; it differs only in writing no Zc.mat unless --zc-mat asks for one.
```

`fasterhenry run --help` prints the same option list under
`Usage: fasterhenry run [OPTIONS] <INPUT>`, and `fasterhenry help` lists the
subcommands.

## Migrating from FastHenry

A script that calls FastHenry today usually names the deck and nothing else,
then reads the `Zc.mat` the run left in the working directory. `fasterhenry`
answers that shape directly:

```bash
fasterhenry deck.inp        # ./Zc.mat is written, whether or not you ask
```

- **The input** is the deck's path — `.inp` or `.fh` by extension, or a JSON
  problem document (see below). It may be given before or after the options
  (`fasterhenry --solver dense deck.inp` works).
- **`./Zc.mat`** is written by this bare form even without `--zc-mat`: same
  MAT level-4 layout FastHenry writes (`Zc_1 … Zc_K`, complex ohms, plus
  `freqs`), readable by `scipy.io.loadmat` and MATLAB/Octave. Pass
  `--zc-mat <path>` to put it somewhere else — the flag replaces the default,
  it does not add a second file.
- **The JSON result** still goes to stdout (`--json <path>` to a file
  instead), so a migrating script may ignore it or start using it.
- **`fasterhenry run <deck>`** is the same command with the same options and
  the 0.1 behaviour: it writes a `Zc.mat` only when `--zc-mat` asks for one.
  Existing invocations keep working unchanged.

What is *not* claimed: FastHenry's own command-line options are not
reimplemented, and this project does not consult that program's source or
manuals (see [`CONTRIBUTING.md`](https://github.com/2AMLogic/fasterhenry/blob/main/CONTRIBUTING.md)).
The policy is instead that nothing is silently ignored — any option or extra
argument this CLI does not define is an error naming it, so a flag your script
passes today is reported rather than quietly dropped:

```text
$ fasterhenry deck.inp -S 10
error: unexpected argument '-S' found
```

Translate such a flag into the equivalent option above (or into a deck
directive) rather than expecting it to be honored. One naming corner: the
first argument is read as a subcommand name when it is exactly one
(`run`, `help`), so a deck literally named `run` needs `fasterhenry run run`
or a qualified path such as `./run`.

`--solver auto` (the default) is a size threshold, not a limit: the dense
path up to 10 000 filaments, GMRES on the precorrected-FFT operator above
it, with the crossover measured and justified in
[`docs/benchmarks.md`](https://github.com/2AMLogic/fasterhenry/blob/main/docs/benchmarks.md).
A run that leaves the dense path says so on stderr, so which path produced
the JSON on stdout is never ambiguous.

`--version` prints the crate version and the source revision stamped at
build time (`fasterhenry <version> (git: <git describe>)`, or `(git: unknown)`
when built outside a repository, e.g. from a crates.io tarball).

The deck reader covers a subset of the public FastHenry `.inp` format:
`.units`, `.default`, `N` nodes, `E` segments (with `nwinc`/`nhinc`
filament counts, `rw`/`rh` filament grading ratios toward the surfaces, and
a `wx`/`wy`/`wz` width direction), `.external` ports, `.freq`, `.equiv`, `G`
ground planes with holes and contact refinement, `.couples` coupling
truncation, and
`.end`. Anything outside it is rejected with a line-numbered error rather
than guessed at; `src/inp.rs` documents the exact syntax and semantics
(note that `.units` is mandatory — one of `km`, `m`, `cm`, `mm`, `um`, `in`
or `mils` — and conductivity is given as `sigma` or resistivity as `rho`,
both per deck unit, but not both on one line).
[`docs/fasthenry-compat.md`](https://github.com/2AMLogic/fasterhenry/blob/main/docs/fasthenry-compat.md)
is the field-by-field compatibility table against the public format
description: every directive, supported / differs / deferred, with the
reason. The JSON problem document is the library's own (validated) types;
`src/problem.rs` documents it.

### Ground planes: two `G` grammars

A ground plane may be declared either in FastHenry's corner-point syntax or
in this crate's own shorthand, and one deck may mix them freely — the two
are told apart by the shape of the first token after the plane's name, not
by a deck-wide mode. Both build the same plane, so `.hole`, `.contact`,
`.equiv` and endpoint landing behave identically whichever form declared
it.

```text
* FastHenry corner-point form: three corners, thickness, cells per edge,
* with in-plane nodes, holes and contacts declared on the statement.
Gplane x1=0 y1=0 z1=0 x2=10 y2=0 z2=0 x3=10 y3=6 z3=0
+ thick=0.035 seg1=5 seg2=3 sigma=5.8e4
+ hole rect (0.5, 4.5, 0, 1.5, 5.5, 0)
+ contact rect (5, 3, 0, 2, 2, 1, 1)
+ Nland1 (1, 1, 0)

* The same plane in this crate's shorthand — which names the plane's TOP
* surface where the corner-point form names its mid-thickness surface.
Gplane 0 0 0.0175 10 6 0.0175 0.035 nx=5 ny=3
.hole Gplane 0.5 4.5 1.5 5.5
.contact Gplane 4 2 6 4
```

`contact rect` is the one clause with two spellings, told apart by value
count: the documented seven values above — the rectangle's centre, its full
widths about that centre, and the largest cell wanted inside it, the shape
of argument list every other `contact` shape uses — or six, `(x1, y1, z1,
x2, y2, z2)`, two opposite corners as `hole rect` spells them, refined to
2 × 2 cells. The example's `contact rect (5, 3, 0, 2, 2, 1, 1)` and
`contact rect (4, 2, 0, 6, 4, 0)` are the same region (see
`docs/fasthenry-compat.md`).

In-plane nodes (`N<name> (x, y, z)`) are ordinary deck nodes that belong to
their plane: reference one from a segment or `.external`, or join it to a
segment's node with `.equiv`, and the connection lands on the nearest cell
of *that* plane whichever side `.equiv` named first.

`seg1`/`seg2` become the background cell counts of this engine's own
cell-centre PEEC mesh (the `nx`/`ny` of the shorthand form), so equal
counts mean equal resolution rather than an identical node set. Both forms
take the plane's conductivity as either `sigma=` or its reciprocal `rho=` on
the statement itself, alongside `nhinc=` — naming both on one statement,
continuation lines included, is a line-numbered error, and naming neither
falls back to the `.default` conductivity (and, under `--fasthenry-compat`,
to copper). Every other documented plane
parameter is either mapped or **rejected by name** with the statement's line
number — `rh`, a named hierarchy `file=` (`file=NONE`
is accepted), `contact circle` and a diagonal `contact trace` (see
`docs/fasthenry-compat.md` for the full list). Nothing on a `G` statement is silently ignored.
`tests/data/plane_fasthenry.inp` and `tests/data/plane_extension.inp` are
the same problem in the two syntaxes, and a test requires them to produce
the same `Z(ω)`.

Results are written as JSON with provenance (version, counts, timing).
Three further outputs are optional:

- `--zc-mat out.mat` — the sweep as a MATLAB level-4 binary file in the
  layout of FastHenry's `Zc.mat` (`Zc_1 … Zc_K`, complex ohms, plus
  `freqs`), readable by `scipy.io.loadmat` and MATLAB/Octave. A bare
  invocation writes `./Zc.mat` without being asked; under `run` the flag is
  the only way to get one.
- `--spice out.cir [--spice-freq HZ]` — a SPICE subcircuit at one
  frequency (default: the last): coupled inductors for `L`, current-
  controlled sources for `R`.
- `--spice-broadband out.cir --spice-band FMIN FMAX [--spice-tol REL]` — a
  subcircuit for AC sweeps and transient runs. Both solvers check its
  relative impedance error at samples across the band (default tolerance
  `1e-3`, rounding floor `1e-9`). Above 10,000 filaments the default
  solver builds and checks the circuit with matrix-free solves unless
  coupling truncation requires dense assembly.
- `--currents out.csv` — the per-filament currents the solve already
  determines, for 1 A into port 1 with every other port open, at every
  frequency of the sweep: a streamed CSV with one row per filament per
  frequency carrying the complex phasor current, the current density and
  the dissipated power. It also adds an additive `currents` block (power
  balance, per-segment sums, per-conductor peak current density) to the
  JSON result; `schema_version` stays 1.
- `--currents out.csv --excitation 1,-1` — the same, for any multi-port
  current excitation: one peak phasor per port in port order, in amperes,
  each a real literal or rectangular (`0+1j`), so a return conductor's
  crowding can be inspected under differential, common-mode, port-2-only
  or quadrature excitation. The phasor applied is echoed in the `currents`
  block. Needs `--currents`.

- `--touchstone out.s2p [--touchstone-z0 OHMS]` — the sweep as a
  Touchstone S-parameter file (`.sNp`, N = the port count; name it so,
  readers take the port count from the extension). The reference impedance
  is 50 ohms, another single value, or a comma-separated list with one per
  port in port order (`50,75`). Differing per-port references use the
  Version 1.1 option line, which fewer readers accept than 1.0. Data lines
  are in increasing frequency order whatever the sweep's order; a repeated
  frequency is refused. `--touchstone-z0` needs `--touchstone`.

No output may name the input file, and no two outputs may name the same
file — counting relative and `./`/`../` spellings, symlinks and (on unix)
hard links as the same file. Such a run is refused before anything is
written, with both paths in the message. An unrelated existing file at an
output path is replaced.

These output formats are specified in
[`docs/output-formats.md`](https://github.com/2AMLogic/fasterhenry/blob/main/docs/output-formats.md).

## Conductivity model

A segment's `sigma` is one bulk conductivity at one temperature. Two effects
change the conductivity a real interconnect is solved with: its operating
temperature, and — in lines whose width or thickness approach the electron
mean free path — surface and grain-boundary scattering. A JSON problem
document can declare an optional `conductivity` section for both, with its
schema in
[`docs/input-format.md`](https://github.com/2AMLogic/fasterhenry/blob/main/docs/input-format.md);
a deck cannot, so every deck solves with the σ it declares. The model is
opt-in and exact when it changes nothing: with size effects off at the
reference temperature, and for every segment assigned `null`, the declared σ
is what the solve uses, bit for bit.

```json
{
  "geometry": { "nodes": [ … ], "segments": [ … ] },
  "conductivity": {
    "temperature_k": 358.15,
    "reference_temperature_k": 293.15,
    "size_effects": true,
    "segments": [{ "material": "cu", "alpha_per_k": 0.003947 }]
  },
  "ports": [ … ],
  "discretization": { … },
  "frequencies_hz": [ … ]
}
```

### What is solved

For each assigned segment, with `σ` its declared conductivity in S/m and
`Tref` its `reference_temperature_k`:

1. `σ` **is** the bulk conductivity at `Tref`, whatever material is named:
   `ρbulk(Tref) = 1/σ`. The published bulk resistivities below are
   references for documentation and fixtures; the solve never reads them.
2. **Temperature.** `ρbulk(T) = (1/σ) · [1 + α (T − Tref)]`, with `α` the
   segment's `alpha_per_k` in K⁻¹. It is an input — there is no built-in
   table of coefficients — and it is required whenever `temperature_k`
   differs from `reference_temperature_k`.
3. **Size**, only with `"size_effects": true`. The material's expression
   gives `ρsize(Tref) = F · ρbulk(Tref)` from the segment's width and
   height, and the excess is added **once**:
   `ρeff(T) = ρbulk(T) + ρsize(Tref) − ρbulk(Tref)`. This is the
   *fixed-excess* approximation: the size-induced excess is not scaled with
   temperature, which holds near room temperature.
4. `σeff = 1/ρeff` replaces the declared σ **before** the segment is
   discretized and assembled — once, in shared preparation, on the dense
   path, the iterative path and with `--currents`.

### Materials and where their parameters come from

Every value below was read from the publication cited with it.

| `material` | expression | λ at room temperature | p | R, D | published bulk ρ at room temperature |
|---|---|---|---|---|---|
| `cu` | Chawla et al. Eq. (6), a rectangular wire | 39 nm | 0 | R = 0.30, D = 115 nm | 1.71 µΩ·cm |
| `ru` | diffuse-surface Fuchs–Sondheimer film (Chawla et al. Eq. (1), p₁ = p₂ = 0) | 6.7 nm | 0 | — | 7.6 µΩ·cm, basal plane |
| `co` | the same film expression | 19.5 nm | 0 | — | 5.6 µΩ·cm, basal plane |
| `al`, `w` | none: temperature only | — | — | — | — |

**Cu wires.** J. S. Chawla, F. Gstrein, K. P. O'Brien, J. S. Clarke and D.
Gall, *Electron scattering at surfaces and grain boundaries in Cu thin films
and wires*, [Phys. Rev. B 84, 235423
(2011)](https://doi.org/10.1103/PhysRevB.84.235423), Eqs. (5)–(6) and §4.4:

```text
ρ/ρ0 = 1 + (3/8)(1 − p) λ (1/w + 1/h) + (3/2) α (1 + D/w),   α = (λ/D) R/(1 − R)
```

`w` is the lateral linewidth and `h` the film thickness: the **conducting
cross-section after any liner or barrier is accounted for**. The first term
is Dingle's rectangular-wire surface term (Eq. (5)), the second the
Mayadas–Shatzkes grain term carrying the paper's semi-empirical `D/w`
correction for narrow wires, where a grain boundary can span the whole
line. Both `w` and `h` must **exceed λ = 39 nm**; a `cu` segment that does
not is an error, never an extrapolation. `R = 0.30` and `D = 115 nm` are the
paper's **small-grain** wire sample (§4.4, fitted with p = 0): properties of
that sample, not of copper in general. Against that sample's measurements
in Fig. 5 (298 K, 45 nm thick) the expression gives 3.64 against 3.62 µΩ·cm
at 68 nm width and 2.84 against 2.95 µΩ·cm at 340 nm — 0.5 % and 3.8 %.

**Ru and Co films.** E. Milosevic, S. Kerdsongpanya and D. Gall, *The
Resistivity Size Effect in Epitaxial Ru(0001) and Co(0001) Layers*, IEEE
Nanotechnology Symposium 2018, pp. 1–5
([NSF PAR 10089436](https://par.nsf.gov/biblio/10089436)); the expression is
Chawla et al., Eq. (1) with completely diffuse surfaces:

```text
σ/σ0 = 1 − (3/(2κ)) ∫₁^∞ (1/t³ − 1/t⁵)(1 − e^(−κt)) dt,   κ = h/λ
```

The segment's height is the film thickness and the transport is in the
(0001) basal plane, the orientation the λ values were fitted for. It is a
**wide-film** approximation: sidewall and grain-boundary scattering are
neglected, as they were negligible in the epitaxial single-crystal films the
fit describes — so it suits a blanket film or a wide line, not a narrow one.
For a thick film the relative resistivity excess approaches `3/(8κ)`; for a
thin one `σ/σ0` approaches `(3/4) κ ln(1/κ)`.

**Temperature.** NBS Circular 31, *Copper Wire Tables* (4th edition),
[§§1.1–1.2 and appendix 2](https://nvlpubs.nist.gov/nistpubs/Legacy/circ/nbscircular31e4.pdf):
the volume resistivity of standard annealed copper is 1.7241 µΩ·cm at 20 °C
and follows `ρ(T) = ρ20 [1 + (α20 + γ)(T − 20 °C)]` with the coefficient
0.003 947 /K at 20 °C, which gives 1.5880 µΩ·cm at 0 °C — the coefficient in
the example above. `alpha_per_k` is always the user's to supply for the
metal at hand: there is no built-in coefficient table.

**Aluminum and tungsten.** `al` and `w` can be assigned, and carry no
parameter. Steps 1 and 2 of *What is solved* read only the segment's σ and
its `alpha_per_k`, so a segment assigned either is solved with
`σ / (1 + α (T − Tref))` and the result echoes its own metal. No
publication with a mean free path or scattering parameters for them has
been read, so `"size_effects": true` on such a segment is an error naming
the metal and what is missing; it is never solved with another metal's λ.
Those parameters and a built-in coefficient table are deferred until
readable sources exist for them (this repository's issue #477 records the
sources tried).

The result JSON of a modeled run echoes every one of these inputs and the
effective σ in an additive `conductivity` object, specified in
[`docs/output-formats.md`](https://github.com/2AMLogic/fasterhenry/blob/main/docs/output-formats.md).

## License

MIT — see `LICENSE`. Changes are recorded in `CHANGELOG.md`. Source and issues:
<https://github.com/2AMLogic/fasterhenry>.
