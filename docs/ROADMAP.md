# Roadmap

`fasterhenry` is a clean-room, MIT-licensed Rust PEEC engine for resistance and
inductance extraction, built to replace FastHenry in existing flows.

Status as of 2026-12-30, `main` at [`b5b570602de9`](https://github.com/2AMLogic/fasterhenry/commit/b5b570602de9bc4984b56fbe1f0c55428cbf223c).

The Guide regenerates [`WORK_PLAN.md`](../WORK_PLAN.md) from the tracker.
This roadmap records what has shipped and what evidence the open work still needs.

## Where it stands

- **Engine.** The filament model supports uniform, surface-graded and
  skin-depth-graded subdivision. Ground planes support holes, graded contact
  regions and equipotential patches. By default the CLI switches from a
  dense complex solve to precorrected FFT and GMRES above 10,000 filaments
  unless the deck truncates coupling. For long multi-frequency sweeps the
  dense solver reuses one
  [modal reduction](benchmarks.md#multi-frequency-sweeps-repeated-lu-against-the-modal-reduction)
  across frequencies (#509).
- **Input.** Alongside `.inp` decks, the CLI reads JSON problems (#351).
  A JSON problem can combine [ground planes](input-format.md#planes) (#526)
  with [conductivity models](input-format.md#conductivity) for copper,
  ruthenium and cobalt (#295).
- **Output.** [Touchstone export](output-formats.md#--touchstone-outsnp---touchstone-z0-ohms--s-parameters)
  writes the port S-parameters across a sweep (#560).
  [Broadband SPICE export](output-formats.md#--spice-broadband-outcir---spice-band-fmin-fmax---spice-tol-rel)
  produces a subcircuit over a specified band from either the dense modal
  reduction (#525) or a projection of the matrix-free system (#574, #576).
  [`--currents`](output-formats.md#--currents-outcsv---excitation-phasors--filament-currents)
  reports per-filament currents, current density and dissipated power with a
  power-balance check (#294). `--excitation` sets a complex current phasor
  for each port (#500).
- **Validation.** CI checks agreement with PyPEEC, the Greenhouse closed forms
  and the skin-effect and ground-plane references. The
  [coupled two-port test](validation.md#coupled-two-port-impedance-and-touchstone)
  checks both solvers' impedance matrices and the exported Touchstone values
  against PyPEEC (#575). The SPICE export is checked in ngspice against the
  JSON impedance (#267).
- **Benchmarks.** The [committed Criterion table](benchmarks.md#committed-criterion-bench-suite)
  records assembly and solve measurements regenerated on 2026-12-08.
  `perf_smoke` checks wall time and the iterative solver's model memory.
- **Per-thread speed of the iterative path.** The December 29 profile (#573)
  includes the factorized grid projection (#559), separable SIMD near-field
  precorrection (#566) and paired FFT convolutions with workspace reuse (#565).
  The workload was assembly plus a single 1 MHz solve for square meanders
  of 9,800 to 29,928 filaments on EC2 `m7i.4xlarge`. Near-field precorrection
  took the most time on one thread and FFT convolution on 16. The
  December 26 comparison used `m6i.4xlarge`, so timing changes reflect both
  code and hardware. The [stage profile](benchmarks.md#where-the-iterative-path-spends-its-time)
  gives the workload, hardware and timings. Reproduce it with
  `cargo test --locked --release -p fasterhenry --lib -- --ignored --nocapture solve_stage_profile`.
- **Releases.** GitHub published [v0.2.0](https://github.com/2AMLogic/fasterhenry/releases/tag/v0.2.0)
  on 2026-12-09 and [v0.2.1](https://github.com/2AMLogic/fasterhenry/releases/tag/v0.2.1)
  on 2026-12-24. The [workspace version](../Cargo.toml) is 0.2.1.
- **Examples.** The [dense two-port extraction](../fasterhenry/examples/two_port.rs)
  and [`IterativeSystem` run](../fasterhenry/examples/iterative.rs) are
  runnable library examples that build in CI (#352).
- **Refinement study.** The [1 THz filament-refinement study](validation.md#high-frequency-refinement-issue-353)
  bounds the contribution of this engine's discretization to the worst
  impedance disagreement in the corpus (#353).
- **Site.** The fasterhenry.org redesign (#243, #303) shipped its
  [landing page](../site/pages/index.html) (#311). The site builds the
  benchmark and validation pages from the same documents linked above.

## Now

The real-deck corpus comparison (#74) is the last open child of the drop-in
replacement epic (#76). Deck compatibility (#69 to #72), the drop-in CLI
(#73) and the license gate (#75) have landed. The
[last recorded corpus run](benchmarks.md#fasthenry-example-corpus-74) parsed
4 of 19 decks at `9f4ecd8`. The operator's local rerun will establish coverage
after the subsequent parser fixes. For each deck, record the parse result,
impedance agreement and timing where both tools run, and file any remaining
gaps. The [compatibility audit](fasthenry-compat.md) records support by field.

## Next

- **Record a successful oracle smoke run (#186).** The runner and the fix for
  the first failed dispatch have landed. A maintainer can rerun the
  [workflow](../.github/workflows/fasthenry-oracle.yml) on the default smoke
  deck, record the build identity and results, and pin `source_sha256` from
  the artifact.
- **Measure nonuniform-plane node placement (#187).** Once #186 supplies the
  smoke result, use the oracle to test whether `contact equiv_rect` places
  nodes at cell corners or centres. Record the measurement in the
  [compatibility audit](fasthenry-compat.md).

## Later

- **Stored nonuniform-plane hierarchies.** The deck reader accepts `file=NONE`
  and rejects a named hierarchy file (#122). The corpus rerun can show whether
  a deck that succeeds in FastHenry needs a stored hierarchy.
- **Conductivity data.** The JSON model accepts aluminum and tungsten for
  temperature scaling with a user-supplied coefficient. Their size effects
  and built-in temperature coefficients depend on the parameter sources
  recorded in #477.

## Blocked and waiting

| Item | What clears the wait |
|---|---|
| [#74 real-deck corpus comparison](https://github.com/2AMLogic/fasterhenry/issues/74) | An operator reruns the corpus locally with FastHenry and posts the measurements. |
| [#76 drop-in replacement epic](https://github.com/2AMLogic/fasterhenry/issues/76) | Completion of its remaining child, #74. |
| [#186 oracle smoke run](https://github.com/2AMLogic/fasterhenry/issues/186) | A maintainer dispatches the workflow and obtains a successful smoke artifact. |
| [#187 node placement](https://github.com/2AMLogic/fasterhenry/issues/187) | The verified oracle smoke run from #186. |
| Al/W size-effect parameters and built-in temperature coefficients ([#477](https://github.com/2AMLogic/fasterhenry/issues/477) records the sources tried) | A readable published source for each value, with units, reference temperature, metal phase and applicable microstructure. |
| [#172 Auditor CLI validation](https://github.com/2AMLogic/fasterhenry/issues/172) | A Rust toolchain on the auditor runner or a CLI artifact matched to the audited revision with a provenance check. |

## Not planned

- Any code derived from FastHenry or FastCap, or their example decks in this
  repository (README "Clean-room rule", `CONTRIBUTING.md`).
- `hole user1` to `user7` (#99), `contact circle` (#109), and a native-mode
  diagonal `contact trace` (#110): recorded decisions in
  `fasthenry-compat.md`.
- BLAS, LAPACK, C or copyleft dependencies (README "Stack" and "License").
