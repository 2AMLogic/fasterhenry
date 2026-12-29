# Validation

The measured agreement between `fasterhenry` and its independent
references, for the M0 milestone. Regenerate everything with:

```bash
python3 -m venv /tmp/pypeec-venv && /tmp/pypeec-venv/bin/pip install pypeec==5.8.0
/tmp/pypeec-venv/bin/python tools/pypeec_reference.py --out tools/pypeec_reference.json
cargo test -p fasterhenry --test spiral_validation -- --nocapture
```

CI reruns the same steps on the Linux legs (the reference is regenerated
there, never committed) and asserts the test did not take its skip path.

### How CI asserts a gate actually ran

Every PyPEEC- or reference-backed gate in this document prints a **positive
marker on stdout** once its comparison has completed and passed —
`SPIRAL GATE PASSED`, `SLOT GATE PASSED`, `CONTACT GATE PASSED`,
`CROSS-SECTION GATE PASSED`, `COUPLED Z GATE PASSED`, and
`COUPLED S GATE PASSED` — and the CI step counts occurrences of that
marker against an exact expected number. § "High-frequency refinement
(issue #353)" follows the same convention (`REFINEMENT GATE PASSED`) even
though it is backed by no external reference: a gate that is `#[ignore]`d
and run by one dedicated step can silently stop running for its own
reasons. One helper does every count,
`tools/assert-gate-ran.sh <log> <marker> <expected-count> <label>`, which
fails the step on a mismatch *and* on a log it could not read: an absent log
is "not verified", never "zero markers, therefore compare". Two details make
counting necessary rather than decorative (#59):

- **The reference path passed to a test must be absolute.** `cargo test`
  runs an integration test with its *package* directory as the cwd, so a
  workspace-relative `target/pypeec_plane.json` resolves under
  `fasterhenry/` and never exists. CI passes
  `"$GITHUB_WORKSPACE/target/..."` for every `FASTERHENRY_*_REFERENCE`
  variable.
- **Skip reasons go to stderr.** They are `eprintln!`, so a step that pipes
  only stdout into its log (`cargo test … | tee log`) and then greps for
  `SKIPPED` searches text the message never entered — a check that cannot
  fail. Counting the positive marker is what fails the step instead, and it
  is the only mechanism that does; CI still folds stderr in with
  `2>&1 | tee`, so the skip reason reaches the log a human reads afterwards.

Between them, the relative path and the invisible skip meant the spiral and
slot gates took their "reference absent" path on every CI run from their
introduction until #59, while the job stayed green.

### How a gate asserts it compared the *same* problem (issue #369)

A marker proves a comparison ran. It does not prove the two sides compared
the same geometry — and every fixture gated here is stated **twice**, in two
languages: once by the Rust constants the engine meshes
(`fasterhenry/tests/common/mod.rs`, `fasterhenry/tests/plane_validation.rs`),
once in `tools/pypeec_reference.py`. The copy is deliberate: the reference
has to stay an independent discretization and solve, so it cannot import the
Rust fixture.

Until #369 the agreement between those two statements was asserted in prose
only, and nothing read it. The reference JSON carried no geometry at all, so
an edit to either copy — a pitch, a landing, a thickness, a conductivity, or
`--voxel-um` — left a gate comparing two *different* problems at a 2–5.5 %
tolerance, and it kept passing until the drift happened to exceed it. A
15 → 16 µm pitch edit on the spiral, for instance, moves L by 1.39 % and so
passes the 2 % bound while the two sides describe different spirals.

What is shared is therefore the geometry **statement**, as data. Every
reference JSON carries a `geometry` object naming the parameters that run
actually solved (`fixture_geometry` in `tools/pypeec_reference.py`), and
each gate checks it against the constants used to build its mesh **before**
comparing a single impedance. A drift then fails
naming the field that moved, rather than surfacing — if at all — as an
impedance deviation:

```
the "contact" reference solved landings_m[1][0] = 1e-3, the Rust fixture
uses 1.0125e-3: the two definitions have drifted apart, so comparing their
impedances compares two different problems
```

The same check covers the declared `fixture` (so neither half of the
slotted/solid or far/near pair can stand in for the other — `slot_count`
distinguishes the plane pair) and the declared `freq_ac_hz` (L is extracted
at that frequency on both sides). For the contact fixtures it also verifies
every landing centre really is a voxel centre of the grid the reference
declares in `voxel_size_um` — the one claim those constants used to make in
a comment that nothing checked. `fixture`, `voxel_size_um` and `freq_ac_hz`
were all written by the script and read by nothing before #369.

Two places keep the mechanism itself honest: the
`reference_geometry_gate` tests in `fasterhenry/tests/spiral_validation.rs`
assert that each way of disagreeing fails and names what disagreed, and
`the_references_in_place_describe_these_fixtures` in
`fasterhenry/tests/plane_validation.rs` runs the geometry check on whatever
references are present without paying for a solve, so a drift is reported in
a debug build too and not only by the release-mode gates.

## Fixture

The 2-turn square spiral klayout-tools validates its MoM PEEC against
(`docs/design/mom-validation.md` §5 in that repository), so numbers are
comparable across the two projects: starting side 60 µm, 15 µm pitch
growth per turn — segment centreline lengths 60, 60, 75, 75, 90, 90,
105, 105 µm — 2 × 2 µm copper cross-section (σ = 5.8e7 S/m), port closing
the spiral from its end back to its start. The engine uses 4 × 4
filaments per segment; klayout-tools used 1 µm filament size (2 × 2).

## Measured (2026-09-20, `fasterhenry` post-#18, pypeec 5.8.0)

| quantity | fasterhenry | PyPEEC 5.8.0 | Greenhouse | Mohan m-W | klt MoM PEEC (reference) |
|---|---|---|---|---|---|
| L (1 kHz) | **0.637460 nH** | 0.634505 nH | 0.638215 nH | 0.515 nH | 0.637718 nH |
| R (DC) | 2.844828 Ω | 2.816871 Ω | — | — | — |

| comparison | stated tolerance | measured |
|---|---|---|
| L vs PyPEEC | 2 % | **0.47 %** |
| L vs Greenhouse | 5 % | **0.12 %** |
| R vs PyPEEC (sanity band) | 25 % | 0.99 % |
| R vs analytic series sum | 0.5 % | < 0.1 % |

Mohan's modified-Wheeler estimate is reported but not asserted: at
−19 % it sits at the edge of its ±20 % accuracy class for a spiral this
small, which is the expected behaviour of a current-sheet expression
here, not a defect of the engine.

## Oracles

- **PyPEEC 5.8.0** (`pip install pypeec==5.8.0`, MPL-2.0, Thomas Guillod /
  Dartmouth): a fully independent voxel quasi-magnetostatic solve.
  `tools/pypeec_reference.py` builds the spiral as a 1 µm voxel structure
  (2 648 conductor voxels, grid 107 × 107 × 2), drives a 1 A current
  source across the terminals at DC and 1 kHz, and writes the terminal
  impedance as JSON. The difference against the filament model is dominated
  by the voxelization of the corners and the terminal pads.
- **Greenhouse segment summation** (in `tests/spiral_validation.rs`,
  sharing no code with the production kernels): Rosa/Greenhouse
  rectangular self terms plus the exact parallel-filament mutual — the
  closed form of the double line integral — signed by relative winding
  direction; perpendicular segments do not couple. Verified against
  numerical quadrature and against klayout-tools' independent
  implementation of the same method (which measures 0.638065 nH for this
  fixture, 0.02 % from ours).
- **Mohan modified-Wheeler** (same test file, reported only):
  `L = K₁ µ₀ n² d_avg / (1 + K₂ ρ)`, square constants `K₁ = 2.34`,
  `K₂ = 2.75`, `d_out`/`d_in` measured from the metal extents.
- **Analytic DC resistance**: the series sum `l_k / (σ w t)` over the
  eight segments.


## Coupled two-port impedance and Touchstone

The two copper bars have a 128 µm terminal separation, widths of 8 and
12 µm, an 8 µm thickness, a 2 µm edge gap, and σ = 5.8 × 10⁷ S/m.
In µm, port 1 runs from positive (0, 4, 4) to negative (128, 4, 4)
and port 2 from positive (128, 16, 4) to negative (0, 16, 4).
Their unequal widths distinguish the drive columns. Their opposing
polarities give negative mutual inductance.

PyPEEC 5.8.0 uses 20,640 conductor voxels on a 129 × 22 × 8 grid of
1 µm cubes. The terminal planes pass through the centres of the end
slices, so their separation stays fixed when refining the pitch. At each
frequency PyPEEC independently drives (1, 0) A and (0, 1) A. Each
negative pad fixes its conductor's voltage reference. A zero-current
source with zero shunt admittance leaves the idle port open. The generator
checks the solve status and both pads' net currents before writing each
column of signed positive-minus-negative voltages.

| Frequency | Copper skin depth | PyPEEC Re Z11 / Re Z22 | PyPEEC Re Z21 | PyPEEC M21 |
|---|---:|---:|---:|---:|
| DC | ∞ | 34.483 / 22.989 mΩ | 0 | — |
| 250 kHz | 132.17 µm | 34.483 / 22.989 mΩ | 0.2053 nΩ | −55.709 pH |
| 250 MHz | 4.180 µm | 38.854 / 25.777 mΩ | 0.31877 mΩ | −55.683 pH |

Both Rust solvers use the same skin-depth grading over the entire sweep.
At 250 MHz the surface-cell target is 0.25 skin depths, the inward ratio
is 1.25, and the cap is 32 per axis. This gives 7 × 7 and 8 × 7
filaments (105 total). The CLI test parses the writer's real/imaginary
pairs in S11, S21, S12, S22 order. It computes the reference from PyPEEC
using Aᵢⱼ = Zᵢⱼ / √(RᵢRⱼ) and S = (A − I)(A + I)⁻¹.

The following are maximum absolute relative errors across the applicable
ports and frequencies, measured against the 1 µm voxel reference.

| Impedance comparison | Dense | Iterative | Bound |
|---|---:|---:|---:|
| Real self at DC and 250 kHz | 2.00 × 10⁻⁷ % | 2.00 × 10⁻⁷ % | 0.0001 % |
| Real self at 250 MHz | 0.130 % | 0.130 % | 1.5 % |
| Real mutual at 250 kHz | 3.3172 % | 3.3171 % | 6 % |
| Real mutual at 250 MHz | 1.603 % | 1.603 % | 6 % |
| Imaginary Z, all four entries | 0.0407 % | 0.0407 % | 0.2 % |
| Signed M21 = Im Z21 / (2πf) at AC | 0.00872 % | 0.00872 % | 0.2 % |

| Touchstone comparison | 50 / 50 Ω | 50 / 75 Ω | Bound |
|---|---:|---:|---:|
| Real reflection, relative to 1 + Re Sᵢᵢ | 0.129 % | 0.129 % | 1.5 % |
| Real transmission, both directions | 4.18 % | 9.83 % | 15 % |
| Imaginary S, all four entries | 0.0405 % | 0.0405 % | 0.2 % |

Changing the voxel pitch gives the following changes relative to the
1 µm reference at 250 MHz. The real transmission includes cancellation
between the resistive and reactive terms in the two-port conversion.
That makes the 50 / 75 Ω real component especially sensitive to resolution.

| Voxel pitch | Largest change in real self Z | Change in real mutual Z | Largest change in imaginary Z | Change in Re S21, 50 / 50 Ω | Change in Re S21, 50 / 75 Ω |
|---|---:|---:|---:|---:|---:|
| 2 µm | 1.06 % | 5.63 % | 0.075 % | 14.62 % | 34.34 % |
| 0.5 µm | 0.267 % | 1.37 % | 0.0194 % | 3.56 % | 8.35 % |

Halving the filament surface target to 0.125δ gives 230 filaments and
moves the 250 MHz mutual resistance by 3.04 % and either self resistance
by at most 0.262 %. The 6 % mutual and 1.5 % self bounds cover both
mesh studies. At DC the self resistance is length / (σ × area), and at
250 kHz the 2 µm and 1 µm self resistances differ by less than
1.4 × 10⁻⁶ %. This permits the tighter low-frequency self bound.

The absolute error floors are 10⁻¹⁴ Ω per Z component and 10⁻¹⁵ per S
component. Reciprocity in each Z matrix has a 10⁻⁶ relative bound with
the same absolute floor. Even the smallest nonzero real transmission
(−5.61 × 10⁻¹² at 250 kHz, 50 / 75 Ω) is tested on its own scale.
Setting the 250 MHz mutual resistance to zero changes Re S21 at
50 / 50 Ω from −4.99 × 10⁻⁶ to −1.77 × 10⁻⁵.

Run the CI comparisons from the workspace root in Bash.

```bash
set -euo pipefail
python3 -m venv /tmp/pypeec-venv
/tmp/pypeec-venv/bin/pip install pypeec==5.8.0
mkdir -p target
export FASTERHENRY_PYPEEC_COUPLED_REFERENCE="$PWD/target/coupled.json"
OPENBLAS_NUM_THREADS=1 /tmp/pypeec-venv/bin/python tools/pypeec_reference.py \
  --fixture coupled --out "$FASTERHENRY_PYPEEC_COUPLED_REFERENCE"
cargo test -p fasterhenry -p fasterhenry-cli \
  --test coupled_pypeec_validation --test coupled_touchstone_validation -- --nocapture 2>&1 \
  | tee target/coupled-validation.log
./tools/assert-gate-ran.sh target/coupled-validation.log 'COUPLED Z GATE PASSED' 2 'coupled Z'
./tools/assert-gate-ran.sh target/coupled-validation.log 'COUPLED S GATE PASSED' 2 'coupled S'
```

To reproduce the voxel refinement, keep the CI reference and generate
the other two pitches alongside it.

```bash
for pitch in 2 0.5; do
  OPENBLAS_NUM_THREADS=1 /tmp/pypeec-venv/bin/python tools/pypeec_reference.py \
    --fixture coupled --voxel-um "$pitch" --out "target/coupled-${pitch}um.json"
done
```

## Ground planes (issue #22)

Plane validation is gated by the independent **PyPEEC slot differential**.
The **trace-over-plane** fixture supplies convergence and coarse sanity
checks; the earlier 5–10 % method-of-images accuracy claim is retired
(issue #37).

The trace-over-plane fixture uses a 0.2 mm × 35 µm trace, 8 mm long,
0.5 mm above a 10 × 6 × 0.035 mm plane, with vias snapped to the mesh.
Its DC resistance is bounded between 3 mΩ and the trace-alone resistance,
and low-frequency loop inductance is checked for grid convergence
(2.4 % measured from 10 × 3 to 40 × 12, bound 5 %) and LF/RF ordering.
`trace_over_plane_rf_image_estimate_is_a_coarse_sanity_check` reports RF
inductance against the rectangle-image + via estimate: 3.3051 nH versus
5.2397 nH at 1 GHz (36.92 % relative deviation), with the existing
**45 % coarse sanity bound** retained.
The vias, snap offsets, finite plane, and single-filament plane bars are
outside what that estimate bounds at 5–10 %; this diagnostic does not
establish an image-oracle accuracy guarantee.

The separate **slot-differential** fixture is a
1.2 × 0.8 × 0.02 mm copper plane with a 0.2 × 0.64 mm slot, driven across
its short ends; comparing `L(slotted) − L(solid)` cancels the differently
modelled drive contacts on both sides, isolating the slot's physics.

| quantity | fasterhenry (96 × 64) | PyPEEC 5 µm voxels | rel |
|---|---|---|---|
| ΔL (slot) | 0.173660 nH | 0.165443 nH | **4.97 %** (bound 5.5 %) |
| ΔR (slot) | 2.280 mΩ | 2.222 mΩ | 2.6 % (bound 15 %) |

Convergence, measured: fasterhenry's ΔL is 0.184 / 0.174 / 0.172 nH at
48 × 32 / 96 × 64 / 192 × 128 (cell-centre mesh, ~1/n); PyPEEC moves 0.2 %
from 5 µm to 2.5 µm voxels. The ~4 % residual at full convergence is the
two discretizations' method bias; the bound leaves headroom rather than
encoding today's number. CI regenerates both PyPEEC references and runs
the gate in release mode, asserting it printed its `SLOT GATE PASSED`
marker exactly once (the positive assertion described above).

**Margin is thin — read a failure here as sensitivity before assuming a
bug** (measured 2026-09-25, recorded against `26fba08`, 2026-09-27).
The gate only started actually executing in CI with issue #59 / PR #62;
before that it silently took its "reference absent" skip path. The first
real measurements leave less room than the bounds suggest:

| check | measured | bound | headroom |
|---|---|---|---|
| ΔL vs PyPEEC | 4.97 % | 5.5 % | 0.5 pp (~10 %) |
| ΔL grid sensitivity (48 × 32 vs 96 × 64) | 5.91 % | 7 % | 1.1 pp (~16 %) |
| ΔR vs PyPEEC | 2.6 % | 15 % | comfortable |

Source: CI run 36162393794 (`Rust (ubuntu-latest)`, plane-validation step),
reproduced exactly on a developer workstation (`fh dL 0.173660 nH` to all
printed digits). These figures are deterministic across machines, so the
thin margin is *not* run-to-run noise — but it also means the two ΔL
checks will fail the moment anything shifts the method bias by more than
half a point: a PyPEEC version bump (pinned to 5.8.0 via `PYPEEC_VERSION`
in `.github/workflows/ci.yml`), a change to the plane mesh or the port
model, a different reference voxel size, or a change to the 96 × 64 /
48 × 32 grids the gate compares.

If the gate fails, **check for that class of change first**. Most of the
4.97 % is fasterhenry's own discretization error, not disagreement with
PyPEEC — fasterhenry's ΔL is still converging (0.184 / 0.174 / 0.172 nH)
while PyPEEC moves only 0.2 % from 5 µm to 2.5 µm voxels — so a finer
fasterhenry grid moves the number down and a coarser one moves it up,
independently of whether the physics changed. A failure accompanied by
one of the changes above is expected sensitivity to be re-baselined
deliberately (re-measure, then decide whether the bound or the mesh
moves); a failure with none of them is a real regression. The bounds
themselves (`grid_relative < 0.07`, `relative < 0.055` in
`fasterhenry/tests/plane_validation.rs`) are deliberately left as-is:
loosening them to buy CI stability would weaken the independent-oracle
accuracy claim the gate exists to defend.

The `--fixture plane` / `--fixture plane-solid` modes of
`tools/pypeec_reference.py` regenerate the references
(`--voxel-um 5`, ~10 s each locally). Both must declare the sheet this
file's `SHEET_*` / `SLOT_*` constants describe, and must differ by exactly
the slot, before the gate compares the differential — see § "How a gate
asserts it compared the *same* problem (issue #369)".

The gate is the most expensive one in CI: the differential is two 96 × 64
solves plus a 48 × 32 pair for the grid-sensitivity check — 12 128 plane
bars on the reference grid — and it is essentially single-threaded. On the
first two runs that actually executed it (2026-09-25) the whole plane step —
four PyPEEC reference generations plus the gate — took **2 min 33 s** on run
36162393794 and **4 min 32 s** on run 36163545213, with the `ubuntu-latest`
leg at 9 min and 16 min respectively. That ~1.8x spread is hosted-runner
variance, not the gate: every step of the slower run scaled alike, and both
runs agree exactly on the physics (`fh dL 0.173660 nH`). The `rust` job's
`timeout-minutes` is sized against the slower observation. For reference the
same gate costs 4 min 16 s wall and 2.5 GB peak RSS on a loaded 8-core
workstation.

### Graded contact regions (issue #36, measured 2026-09-25)

A uniform cell-centre plane converges like `1/n` (the ΔL series above), so
resolving a via landing by refining everywhere is ruinous. A
`ContactRegion` refines *locally* instead: inside the rectangle the mesh is
uniform at the fine cell, and outside it each cell grows by a geometric
ratio until it reaches the background cell.

The **contact-dominated fixture** is the same 1.2 × 0.8 × 0.02 mm sheet,
driven between two 25 µm via landings *inside* it rather than across its
short ends, so the port impedance is dominated by the current crowding
under the contacts. It is meshed three ways: a 100 µm background graded to
25 µm under each landing (`ratio = 2`, 5 fine cells per axis per region),
a fully uniform 25 µm plane, and the bare 100 µm background. Landings
0.825 mm apart:

| mesh | plane bars | L (1 kHz) | R (DC) | rel L | rel R |
|---|---|---|---|---|---|
| graded (100 → 25 µm) | **580** | 0.274043 nH | 1.809 mΩ | **0.10 %** | **0.80 %** |
| uniform 100 µm | 172 | 0.308044 nH | 1.520 mΩ | 12.52 % | 15.30 % |
| uniform 25 µm (reference) | 2 992 | 0.273774 nH | 1.794 mΩ | — | — |

Grading reaches the fully-fine answer inside 1 % on both L and R at
**5.2× fewer filaments** (2 992 → 580), and is 125× closer than the
background mesh it is built on. Bounds: 1 % on each, ≥ 4× saving.

The same fixture carries an independent **PyPEEC separation
differential**: `L(far) − L(near)` for landings 0.825 mm and 0.225 mm
apart, which cancels the pad terms the two solvers model differently
(a cell-centre node here, a 25 µm voxel pad there).

| quantity | fasterhenry (graded, 580 bars) | PyPEEC 5 µm voxels | rel |
|---|---|---|---|
| ΔL (separation) | 0.224802 nH | 0.224530 nH | **0.12 %** (bound 3 %) |
| ΔR (separation) | 0.7180 mΩ | 0.7129 mΩ | 0.72 % (bound 15 %) |

Grading moves that differential by 0.06 % against the fully uniform 25 µm
mesh, so the comparison measures physics rather than the mesh. The
`--fixture contact` / `--fixture contact-near` modes of
`tools/pypeec_reference.py` regenerate the references (`--voxel-um 5`,
~3 min each locally). Each must declare the same sheet, the same 25 µm pad
and the landing pair for its own separation, with every landing centre a
voxel centre of the grid it declares, before the gate compares the
differential (§ "How a gate asserts it compared the *same* problem
(issue #369)").

Both contact gates are **release-mode**: the fully-fine reference is 2 992
filaments, ~12 s optimized and ~10 min unoptimized, so the first skips
itself in a debug build. Each prints `CONTACT GATE PASSED` on success and
CI asserts it counted two — the same positive assertion every gate here now
carries (see "How CI asserts a gate actually ran" above).

## Surface-graded filaments (issue #23, measured 2026-09-21)

A 400 mm × 40 mm × 200 µm copper trace (`σ = 5.8e7 S/m`) uses one
filament across its width and 14 across its thickness at a 2:1 inward
ratio. Against the one-dimensional slab solution
`Z_int = l k coth(kt/2)/(2 σ w)`, `k = (1+j)/δ`, its resistance errors
at `t/δ = 5, 10, 20` are `+0.17 %, −1.03 %, −1.14 %`. The analytic
formula models internal impedance; the solver's imaginary port impedance
includes the much larger external inductance and is compared through
frequency-dependent differences. Its extracted internal inductance is within
14.3 % of the slab expression over `t/δ = 2 … 20`, including the high
frequency `L_int ∝ δ` transition. The DC partial inductance agrees with the
Rosa/Grover rectangular-bar closed form to better than `1e-4` relative.

On a separate 200 µm square trace, graded 4 × 4 at 10:1 differs from
uniform 16 × 16 by `0.097 %, 0.002 %, <0.001 %` in complex impedance at
`δ/t = 1, 3, 10`, using 16 instead of 256 filaments. The Criterion
`skin_resistance_accuracy` bench reports resistance error against a
128-layer uniform reference together with assembly-and-solve timing for
4, 8, 12 and 16 layers.

The slab is a one-dimensional reference. It does not certify grids graded
across the *width* of a finite trace; those are validated against the
independent two-dimensional reference in the next section. Near-singular
kernel handling is tracked in issue #30.

## Width-graded filaments (issue #32, measured 2026-09-22)

The slab above has no edges, so it cannot tell whether a grid graded across
the *width* resolves the current crowding into a finite trace's edges. That
needs a two-dimensional oracle. The infinite-width slab is not used as one
here.

### Reference: `tools/cross_section_reference.py`

The reference is a finite-width cross-section solve that shares no code with
the crate. It needs only numpy.

- **Geometry and material.** An infinitely long, straight, isolated copper
  bar, 5 mm × 200 µm (`w/t = 25`), `σ = 5.8e7 S/m`, `µ = µ0`. Nothing else
  is present: no ground plane and no return conductor.
- **Drive.** A total current `I` along the bar, with a uniform voltage drop
  per unit length `V'`. The output is the internal impedance per unit length,
  `z' = V'/I`.
- **Equations.** The exact magneto-quasi-static problem, neglecting
  displacement current as FastHenry does: `J/σ + jωA = V'` inside the
  conductor, with `A = −(µ0/2π) ∬ J ln|r − r'|`. That is the diffusion
  equation `∇²J = jωµ0σJ` inside plus the open-space exterior field, so no
  outer boundary is imposed.
- **Discretization.** Piecewise-constant `J` on a tensor mesh of one symmetry
  quadrant, with Galerkin cell averages of `ln r`. Near cell pairs use the
  closed-form fourth antiderivative (self-tested against Gauss quadrature and
  against Maxwell's geometric mean distance of a square, `0.44705 a`). Far
  pairs use a second-order moment expansion. Faces follow a blended sine map
  toward the edges and faces, deliberately not fasterhenry's geometric
  progression. Each mesh's uniform-current inductance matches the whole
  rectangle's closed form to `< 1e-8`.
- **Convergence.** Four doubled meshes, from 16 × 4 to 128 × 32 cells per
  quadrant (16 384 cells in total). Every quantity is Richardson-extrapolated.
  The generator refuses to write a reference unless the observed order over
  the last three levels is between 1.6 and 2.5; it measured 1.99–2.07. The
  recorded uncertainty is the whole last refinement step, about 3× the
  applied correction.
- **Quantities.** `R'(f)` and `ΔL'(f) = X'(f)/ω − L'_DC`. `ΔL'` is the
  frequency-dependent drop of the internal inductance from its
  uniform-current value. Both are independent of the arbitrary reference
  length of the 2-D log kernel.

To regenerate it (about 35 s of CPU):

```bash
python3 tools/cross_section_reference.py --out target/cross_section_reference.json
```

| `t/δ` | f | `R'` (Ω/m) | ± | `ΔL'` (H/m) | ± |
|---|---|---|---|---|---|
| 0.3 | 9.826 kHz | 1.752614e-2 | <0.001 % | −1.184873e-9 | 0.033 % |
| 1 | 109.2 kHz | 2.316251e-2 | 0.004 % | −1.707837e-8 | 0.010 % |
| 3 | 982.6 kHz | 4.212494e-2 | 0.073 % | −2.490836e-8 | 0.022 % |
| 10 | 10.92 MHz | 1.421672e-1 | 0.490 % | −2.923833e-8 | 0.045 % |

(`R'_DC = 1.7241e-2 Ω/m`.)

### Comparison: `fasterhenry/tests/width_graded_skin_validation.rs`

The 3-D solve produces the same per-unit-length quantity from a 1-segment
trace by differencing two lengths: `z' = (Z(200 mm) − Z(100 mm)) / 100 mm`.
The common `l ln l` and end-correction parts of the partial inductances
cancel in that difference. Doubling the lengths moves `R'` by at most
0.008 % and `ΔL'` by at most 0.042 %; a reference-free test asserts that
this stays below 0.1 %. `L'_DC` is read from the same grid at 1 Hz.

Signed errors against the reference, in %:

| grid | `t/δ` = 0.3: `R'` / `ΔL'` | 1 | 3 | 10 |
|---|---|---|---|---|
| `uniform(36, 10)` | −0.01 / +0.49 | −0.46 / +0.39 | −8.70 / +2.14 | **−28.24** / +5.66 |
| `graded(36, 10, 1.2)` | −0.01 / +1.00 | −0.01 / +0.12 | −0.56 / +0.18 | −4.00 / +0.35 |
| `graded(18, 5, 1.44)` | −0.02 / +3.74 | +0.00 / +0.39 | −2.24 / +0.59 | −17.98 / +1.42 |
| `graded(72, 20, 1.0954)` | −0.00 / +0.29 | −0.01 / +0.06 | −0.15 / +0.07 | −0.98 / +0.11 |
| `graded(36, 10, 1.5)` | −0.02 / +3.89 | +0.11 / +0.28 | −0.23 / +0.19 | −0.23 / +0.14 |
| `SkinDepthGrading(f, 0.5, 2)` (7, 20, 52, 112 filaments) | −0.11 / **+13.39** | −0.10 / +1.34 | −2.31 / +0.88 | +0.27 / +0.30 |

**The `nw ≥ 4`, ratio `≥ 1.2` case from the issue.** At 36 × 10, width
grading at 1.2 raises `R'` at `t/δ = 10` by a factor of 1.34 over the uniform
grid. That matches the 6.65 mΩ vs 5.00 mΩ (1.33) first reported. The
reference shows the **uniform** grid is the inaccurate one: its 139 µm edge
cells cannot resolve the edge crowding, so it reads `R'` 28 % low. The graded
grid is 4 % low. Width grading therefore needs no fix.

**Convergence-based accuracy bound (asserted).** The refinement family
`graded(18, 5, 1.44) → (36, 10, 1.2) → (72, 20, √1.2)` halves every cell while
keeping the grading profile fixed. At every frequency, the test asserts three
things for both quantities:

- Each refinement shrinks every error larger than the reference's resolution.
- The remaining error is at most the change from the previous level. So a
  user can bound the error of a width-graded grid without any reference, by
  refining once and taking the change.
- On the finest grid, `R'` is within 1.5 % (measured ≤ 0.98 %) and `ΔL'` is
  within 0.5 % (measured ≤ 0.29 %).

**Supported regime (documented and asserted).** Grading is not free:

- **Steep width grading at weak skin effect.** A steep width ratio coarsens
  the middle of the trace. At `t/δ = 0.3`, the current redistributes smoothly
  across the whole width, and `graded(36, 10, 1.5)`, with 0.83 mm (w/6)
  middle cells, reads `ΔL'` 3.9 % high. From `t/δ = 1` up, and on `R'`
  everywhere, it is within 0.3 %. Where `δ > t`, use a mild width ratio
  (≤ 1.2 at this cell count) or refine.
- **The skin-depth-adaptive grid.** `SkinDepthGrading` sizes cells against
  `δ` alone. At `t/δ = 0.3` it gives 7 filaments and `ΔL'` is 13 % high. That
  is a small absolute error, because the internal inductance there is ~0.1 %
  of the trace's total. It holds `R'` within 2.4 % at every frequency, and
  `ΔL'` within 1.4 % from `t/δ = 1`.

Both limits are asserted as bounds, so a change in them is noticed.

**CI.** CI regenerates the reference on `ubuntu-latest` and runs the
comparison in release mode. The step fails unless all four reference-backed
tests print their `CROSS-SECTION GATE PASSED` line. It counts that positive
marker instead of only grepping for `SKIPPED`. Without a reference, the
ordinary workspace test prints `SKIPPED` and returns before any solve.

```bash
FASTERHENRY_CROSS_SECTION_REFERENCE=target/cross_section_reference.json \
  cargo test --release -p fasterhenry --test width_graded_skin_validation -- --nocapture
```

## Filament currents (issue #294)

`fasterhenry/tests/currents.rs` checks the current output (`--currents`,
`MeshSystem::currents`, `IterativeSystem::currents`) against:

- **DC bar**: `|J| = I/A` uniform on both paths (tolerance `1e-6` relative), total
  power `½I²R`.
- **Skin effect**: the wide-slab profile `J(z) = I·k·cosh(kz)/(2w·sinh(kt/2))`
  used for the impedance oracle in `skin_effect_validation.rs`, at `t = 4δ`
  with a 40-filament thickness grid; pointwise error below 5 % of the surface
  value.
- **Power balance** `Σ½|I|²R` against the port-delivered `½Re(I_pᴴV_p)`:
  `< 1e-9` dense, `< 1e-7` iterative on the ring fixture.
- **Dense vs pFFT** currents agree to `1e-5` of the peak filament current.

## High-frequency refinement (issue #353)

`docs/benchmarks.md` § "FastHenry example corpus" records a worst-case
relative Frobenius disagreement with FastHenry of 1.2e-2, at 1 THz on a
735-filament pin deck, and says it has not been attributed. This section
bounds **this engine's own share** of that figure — its discretization error
at 1 THz — without running FastHenry at all, by refining one problem against
itself. `fasterhenry/tests/refinement_study.rs` is the measurement; it needs
no external oracle, so it needs no reference file and no venv.

### Fixture and metric

Three parallel copper pins (σ = 5.8e7 S/m), 5 mm long, 200 µm × 200 µm
square cross-section, 600 µm pitch, one port across each pin's two ends — a
3 × 3 port impedance matrix. Written from scratch for this study, not
reconstructed from any FastHenry deck (`CONTRIBUTING.md` § "The one hard
rule: clean room"). The existing graded and skin-effect gates above are all
single-conductor comparisons against external references; none of them says
what refinement does to the mutual terms.

At 16 filaments per axis the three pins carry 768 filaments, which puts the
coarsest level **in the corpus deck's class (735)**. That is deliberate: the
question below is about the corpus deck's resolution, so the coarse end of
the ladder has to sit there.

The reported changes use exactly the metric behind the corpus table's
agreement column — `rel_frobenius` at `tools/fasthenry_compare.py:107`,
`‖ours − ref‖_F / ‖ref‖_F` — so the numbers are directly comparable with the
1.2e-2 they bound. Each step uses the **next finer level as the reference**.
Three are reported per step:

- `dFrob`, over the full complex matrix;
- `dR` and `dX`, the same metric restricted to the real and imaginary parts.

All three are necessary. At 1 THz the port is reactance-dominated
(`X₀₀/R₀₀ = 4.1e4` here), so `dFrob ≈ dX` and **the combined metric is
nearly blind to the resistance** — which is the only part refinement
meaningfully moves at this frequency. A bound on `dFrob` alone would pass for
the wrong reason.

### The ladder

The skin depth at 1 THz is **6.6085e-8 m**, i.e. `side/δ = 3026`. Two
constraints fix the ladder, both checked before any solve:

- **The grading validity floor.** `fasterhenry/src/filament/grading.rs`
  rejects any cell below `max(1e-7·max(l, w, h), 32·ε·coordinate_scale)`,
  which is **5.0e-10 m** for a 5 mm pin — and it keys on the segment's
  *length*, so a longer pin has a coarser floor at the same cross-section. At
  `ratio = 3` that rules out more than about 20 filaments per axis here; at
  `ratio = 2` the surface cell runs 3.922e-7 m (`n = 16`) down to 6.104e-9 m
  (`n = 28`), clear of the floor throughout. The test asserts this from
  `graded_surface_extent` up front, so an illegal level fails as a stated
  precondition rather than as a `SolveError::Discretize` from inside CI.
- **The counts are explicit, never `Discretization::SkinDepth`.** That
  variant chooses counts itself and caps them at
  `SkinDepthGrading::DEFAULT_MAX_PER_AXIS` (32), so two nominally successive
  levels could saturate to the same grid and report a spurious zero change.
  For the record, it does *not* saturate on this fixture: at 1 THz, 0.5 skin
  depths and `ratio = 2` it would choose 1587 filaments (23 per axis).

### Measured (2026-11-14, `fasterhenry` at `eff66b5`, release mode)

16-vCPU Linux host under background load; wall-clock is one `solve` call per
level, both frequencies in the same call (assembly dominates, so the second
frequency is nearly free). `R₀₀` and `X₀₀` are port 0's diagonal entry, shown
because it is the one a reader can check by hand; every `dFrob`/`dR`/`dX` is
over the whole 3 × 3 matrix, mutual terms included.

**Graded, `Discretization::graded(n, n, 2.0)`, at 1 THz** — the arm the bound
applies to:

| n | filaments | wall (s) | R₀₀ (Ω) | X₀₀ (Ω) | dFrob | dR | dX |
|---|---|---|---|---|---|---|---|
| 16 | 768 | 1.5 | 5.309173e-1 | 2.156528e4 | — | — | — |
| 20 | 1200 | 4.0 | 1.853460e0 | 2.156014e4 | 2.029e-4 | 7.136e-1 | 1.965e-4 |
| 24 | 1728 | 8.2 | 2.171827e0 | 2.155994e4 | 1.450e-5 | 1.466e-1 | 7.883e-6 |
| 28 | 2352 | 15.6 | 2.186638e0 | 2.155990e4 | 1.672e-6 | 6.774e-3 | 1.573e-6 |

**Coarsest to finest** (`n = 16` vs. `n = 28`, i.e. the corpus deck's
resolution against the best available here): `dFrob = 2.154e-4`,
`dR = 7.572e-1`, `dX = 2.059e-4`.

**Graded, at 1 kHz** — the contrast arm, where the skin depth (2.0898e-3 m)
is ten times the conductor and every grid must agree. `R₀₀ = 2.155173e-3 Ω`
and `X₀₀ = 2.348549e-5 Ω` at **every** level; the per-step `dFrob` is
8.196e-9, 6.816e-8 and 5.281e-7, and coarsest-to-finest 4.868e-7. The ladder
itself therefore contributes nothing: what is left is rounding in a grid
whose cells span 6 nm to 60 µm, which is why it grows with the grading's
extremity instead of shrinking.

**Uniform, `Discretization::uniform(n, n)`, at 1 THz** — for contrast only:

| n | filaments | wall (s) | R₀₀ (Ω) | X₀₀ (Ω) | dFrob | dR | dX |
|---|---|---|---|---|---|---|---|
| 8 | 192 | 0.0 | 1.095830e-2 | 2.197717e4 | — | — | — |
| 12 | 432 | 0.2 | 1.607819e-2 | 2.184109e4 | 5.150e-3 | 3.188e-1 | 5.150e-3 |
| 16 | 768 | 0.5 | 2.117954e-2 | 2.177212e4 | 2.616e-3 | 2.411e-1 | 2.616e-3 |

A uniform grid **cannot** resolve a 66 nm skin depth on a 200 µm conductor —
it would need thousands of filaments per axis. At the same 768-filament cost
as the graded ladder's coarsest level it reads `R₀₀` **103× low** (2.1e-2 Ω
against 2.19 Ω) and is still climbing by 24 % per step. Asserting
*convergence* on this arm would be a test that must fail; the test asserts
that it has visibly **not** converged, which is the fact stated here. At
1 kHz the uniform arm's own coarsest-to-finest change is just 1.295e-8, and
both arms print the same `R₀₀ = 2.155173e-3 Ω` and `X₀₀ = 2.348549e-5 Ω`
at every level — so the two agree far more tightly than that figure, as they
must.

### The answer

**At the corpus deck's resolution the engine's own refinement error at 1 THz
is 2.2e-4 in the relative Frobenius metric — below 1e-2, by a factor of
about 46 — so discretization on this side does not explain the 1.2e-2 corpus
disagreement.** That bound covers the **full complex matrix**, which at
1 THz is almost entirely reactance; the **resistance** at that resolution is
not converged at all, and the metric cannot see it: `R₀₀` moves **76 %**
between the same two levels while `dFrob` stays at 2.2e-4. Read the 1.2e-2
corpus figure the same way — in that metric, at 1 THz, it is a statement
about the reactance, not about the losses.

### What CI asserts

One test, one positive marker (`REFINEMENT GATE PASSED`), counted exactly
once by the `high-frequency refinement study` step. The assertions, with the
measured value against each stated bound:

| assertion | bound | measured |
|---|---|---|
| graded `dFrob`, last step, 1 THz | `< 1e-4` | 1.672e-6 |
| graded `dFrob`/`dR`/`dX`, every step, 1 kHz | `< 1e-5` | ≤ 5.281e-7 |
| the metric is blind to R: `dR > 10·dFrob`, last graded step | `> 10×` | 4051× |
| the port is reactance-dominated: `X₀₀/R₀₀` | `> 1e2` | 4.062e4 |
| coarsest graded level is in the corpus deck's class | 600–900 filaments | 768 |
| every graded level clears the validity floor | `> 5.0e-10 m` | ≥ 6.104e-9 m |
| `SkinDepthGrading` does not saturate its per-axis cap | `< 3072` filaments | 1587 |
| the uniform arm has **not** converged (`dR`, last step) | `> 1e-2` | 2.411e-1 |
| the uniform arm reads R low | `> 10×` low | 103× |

The bounds sit one to two orders of magnitude off the measured values on
purpose: they guard these headlines, they do not re-derive them. There is no
wall-clock budget — every assertion is on convergence, so a busy runner
cannot make the gate flaky.

### Running

```bash
cargo test --release -p fasterhenry --test refinement_study \
  -- --ignored --nocapture
```

`#[ignore]`d for the reason `perf_smoke.rs` is: seven dense solves of up to
2 352 filaments in an unoptimized build are one to two orders of magnitude
too slow to be worth the CI minutes. `cargo test --workspace` reports it as
ignored and does not run it.
