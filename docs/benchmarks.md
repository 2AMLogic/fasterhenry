# Benchmarks: fasterhenry vs FastHenry

Method, numbers, and caveats for the head-to-head the project has wanted
since the beginning. Everything below is reproducible from self-authored
decks; **no FastHenry code is in this repository** — the binary was built
from the public mirror into a scratch container (compile only, build
flags `-std=gnu89 -fcommon` for 1994 K&R C on modern gcc), per the
operator's decision that running the original tool for comparison
contaminates nothing. CI never invokes it.

## Setup

- **Hardware**: Apple M3 Ultra, 28 cores, host under background load
  (~2× slowdown typical; both engines equally affected).
- **FastHenry**: ediloren/FastHenry2 `master`, built in a native arm64
  `debian:stable` Docker container (gcc 14). Defaults: iterative GMRES +
  multipole, order 2, preconditioner on. Its timing is single-threaded.
- **fasterhenry**: this tree, `--release`, dense path, rayon over all 28
  threads unless noted.
- Decks: identical self-authored `.inp` files where the dialects overlap;
  timing measured as process wall time.

## Speed

| deck | filaments | FastHenry (multipole, 1 thread) | fasterhenry (dense, 28 threads) | fasterhenry (dense, 1 thread) |
|---|---|---|---|---|
| spiral | 48 | 31 ms | **10 ms** | — |
| plane_trace | ~250 | 21 ms | **13 ms** | — |
| serpentine | 1 000 | 69 ms | **73 ms** | — |
| serpentine | 5 000 | 4.52 s | **2.06 s** | 31.6 s |
| serpentine | 19 600 | 103.7 s | **83.4 s** | 1 475 s |
| serpentine | 80 000 | did not finish (> 30 min) | not attempted (dense) | — |

Reading it honestly:

- **Wall clock on a many-core machine, fasterhenry's dense path beats
  FastHenry's multipole on every completed deck except the 1 000-filament
  serpentine, where the two are within noise** (73 ms vs 69 ms) —
  1.6–3× at a few hundred filaments or fewer, ~2.2× at 5 k, ~1.2× at
  20 k filaments, crossover around 30–50 k where neither finishes
  comfortably.
- **Per thread, FastHenry's multipole is far ahead at scale** (14× at
  20 k filaments single-threaded). Our dense wall-clock advantage is
  parallelism + SIMD + a blocked LU; it is not an algorithmic win.
  Precorrected-FFT acceleration (#24) is what converts this into one —
  measured in "Scaling: dense vs pFFT + GMRES".

## Accuracy (the replacement claim)

Same decks, impedance matrices compared entry by entry
(FastHenry's ASCII `Zc.mat` vs our JSON):

| deck | frequency | relative difference |
|---|---|---|
| spiral | 1 MHz | **7.3e-4** |
| spiral | 10 MHz | 4.5e-3 |
| serpentine 1k | 1 MHz | **4.6e-4** |
| serpentine 5k | 1 MHz | **3.8e-4** |

Sub-0.1 % engine agreement on shared segment fixtures — the strongest
cross-validation available to this project, and the first literal
FastHenry comparison in either this repository or klayout-tools.

**Planes, resolved (#36)**: the trace-over-plane deck used to disagree
(FastHenry 6.65 nH vs our 3.2 nH at 1 GHz) because FastHenry's ground
planes connect through explicit `contact` regions with their own adaptive
meshing (`contact decay_rect … nhinc= rh=`) — our deck's vias never
attached, so FastHenry solved trace-plus-dangling-stubs (its DC resistance
equals the trace alone, confirming the diagnosis). The engine now has the
matching capability: a `.contact` region on a `G` line refines the plane
mesh locally under a landing and decays geometrically back to the
background cell, so a deck can express the same contact modelling their
dialect needs (`fasterhenry::plane::ContactRegion`; see
`docs/validation.md` § *Graded contact regions*, where the graded mesh
matches a fully-fine uniform plane to 0.10 % on L at 5.2× fewer filaments,
and an independent PyPEEC separation differential to 0.12 %).

What is **still open** is the head-to-head itself: rerunning the
trace-over-plane deck against FastHenry with contacts declared on both
sides is an operator-run, single-machine measurement like the rest of this
section, and it has not been redone since the capability landed. The
number above is therefore left standing as the last measured one, not
claimed as fixed. This repository's own plane accuracy is gated
independently by the PyPEEC slot and contact differentials, which need no
FastHenry.

## Committed criterion bench suite

The head-to-head above is operator-run, on a single machine, by hand —
useful for the replacement claim, not something CI can regenerate. This
section is the automatable half: `fasterhenry/benches/assembly.rs` and
`fasterhenry/benches/solve.rs` are `cargo bench` (criterion) suites that
measure `MeshSystem::assemble` and `MeshSystem::sweep` throughput against
a fixed, synthetic filament sweep (48, ~250, 1 000, 5 000, 19 600 —
matching the Speed table's scale, not its decks; see the module docs in
those files for the geometry). `fasterhenry/benches/kernels.rs` benchmarks
the underlying partial-inductance kernels the same way (scalar vs. SIMD vs.
SIMD+rayon), `fasterhenry/benches/pfft.rs` the matrix-free operator, and
`fasterhenry/benches/scaling.rs` the dense-versus-iterative sweep of the
next section; none of the three is part of the table below.

Run locally with `cargo bench -p fasterhenry --bench assembly --bench
solve` (the full sweep; large problems take real time — see the module
docs). The table below is regenerated by `.github/workflows/bench.yml`
(`workflow_dispatch`, pinned to `ubuntu-latest`) via `tools/bench_table.py`,
which parses criterion's own JSON output — nothing here is hand-typed. That
workflow caps the sweep with `FASTERHENRY_BENCH_MAX_FILAMENTS` to fit its
time budget, so the largest point may be missing from a CI-produced table
even though the bench suite itself defines it.

<!-- bench-table:begin -->
_Regenerated 2026-12-08 by `tools/bench_table.py` from a `cargo bench -p fasterhenry` run on a GitHub `ubuntu-latest` runner (rustc 1.100.1 (20ddd0171 2026-11-25)); see `.github/workflows/bench.yml`. The largest point in the sweep defined in `fasterhenry/benches/support.rs` may be capped on CI via `FASTERHENRY_BENCH_MAX_FILAMENTS` to fit the job's time budget — a local `cargo bench` with no override runs the full sweep._

| filaments | assembly (mean) | assembly throughput | solve (mean) | solve throughput |
|---|---|---|---|---|
| 48 | 567.8 µs | 84.5 kfil/s | 17.3 µs | 2.77 Mfil/s |
| 248 | 20.5 ms | 12.1 kfil/s | 1.5 ms | 162.5 kfil/s |
| 1,000 | 178.9 ms | 5.6 kfil/s | 66.2 ms | 15.1 kfil/s |
| 5,000 | 1.99 s | 2.5 kfil/s | 7.82 s | 639.1 fil/s |
<!-- bench-table:end -->

## Scaling: dense vs pFFT + GMRES, and where the default switches

The section above measures the dense path against FastHenry. This one
measures it against *us* — `MeshSystem` (dense assembly of `L`, dense LU
of the internal-loop block) against `IterativeSystem` (#43: GMRES on the
matrix-free precorrected-FFT operator, #42) — and is the measurement
behind `fasterhenry::DENSE_PATH_MAX_FILAMENTS`, the filament count at
which `SolverChoice::Auto` and the CLI's `--solver auto` hand over from
one path to the other.

- **Measured**: 2026-09-25, `fasterhenry/benches/scaling.rs` at
  `feature/issue-44`, `--release`, on a tree that predates two speed-ups
  since merged to `main` — #58 (pFFT operator set-up, about 10–15 % off
  set-up at 10 000 filaments) and #60 (memoized aligned-bar kernel, which
  speeds dense near-field assembly). The *model* memory columns are
  unaffected by either; the wall-clock columns are that pre-#58/#60
  measurement and have not been re-run, so read them as an upper bound
  on both arms. The threshold rests on the memory wall, which neither
  change moves.
- **Hardware**: AWS EC2, 8 vCPU (Xeon-class), 30 GB RAM, Linux.
  **One thread**: the measuring process was CPU-budgeted to a single core
  by its cgroup, so rayon ran one worker and *both* arms are
  single-threaded, like the "fasterhenry (dense, 1 thread)" column above.
  Treat the crossover as a per-thread figure; a many-core run moves both
  arms, not obviously by the same factor.
- **Fixture**: a square meander — `bars` conductor runs at a 100 µm pitch,
  each cut into `bars` collinear one-pitch segments, joined by jogs, one
  port across the chain, 2 × 2 filaments per segment. The footprint stays
  square and the segments stay short as the size grows, so the pFFT grid
  is charged for the problem's size and not for its aspect ratio (module
  docs in `benches/scaling.rs` explain why the serpentine of
  `benches/support.rs` is the wrong fixture for this).
- **Timed**: `assemble` + `sweep(&[1 MHz])`, end to end — the dense path's
  cost is dominated by the `O(n²)` assembly, the iterative path's by the
  GMRES solve, so timing the solve stage alone would flatter the dense
  path by exactly the term that makes it unaffordable.
- **Memory**: *model* is what each path must hold by construction (`8n²`
  for `L` plus `16m²` twice for the complex `m × m` internal-loop block it
  factorizes, against `PfftStats::memory_bytes` plus GMRES's `restart + 1`
  Krylov vectors and the transient FFT buffers) — machine-independent.
  *peak* is the process high-water mark (`VmHWM`) around each measurement.

| filaments | loops | dense s | dense model | dense peak | iterative s | iterative model | iterative peak | GMRES its |
|---|---|---|---|---|---|---|---|---|
| 960 | 720 | **0.84** | 24 MB | 61 MB | 1.71 | 53 MB | 55 MB | 5 |
| 2 400 | 1 800 | **4.15** | 150 MB | 227 MB | 4.69 | 129 MB | 130 MB | 5 |
| 4 760 | 3 570 | 20.9 | 589 MB | 635 MB | **8.95** | 240 MB | 223 MB | 5 |
| 9 800 | 7 350 | 156 | 2 497 MB | 2 198 MB | **19.4** | 487 MB | 416 MB | 5 |
| 29 928 | 22 446 | not attempted | 23 GB | — | **60.9** | 1 474 MB | 1 204 MB | 5 |
| 99 224 | 74 418 | not attempted | 256 GB | — | **207** | 4 803 MB | 3 831 MB | 5 |

The two "not attempted" rows are the point of the table: 23 GB does not
fit this host and 256 GB does not fit most, while the same problems cost
the iterative path 1.5 GB and 4.8 GB. The bench caps its dense arm at
`DENSE_PATH_MAX_FILAMENTS` for that reason;
`FASTERHENRY_BENCH_DENSE_MAX_FILAMENTS` lifts the cap for anyone with the
memory to spend.

Reading it honestly:

- **The wall-clock crossover is near 3 000 filaments** — dense wins at
  960, the two are within 13 % at 2 400, and the iterative path is 2.3×
  ahead at 4 760 and 8× ahead at 9 800.
- **Time grows superquadratically on the dense arm and about linearly on
  the iterative one.** Doubling the dense problem (2 400 → 4 760 → 9 800)
  multiplies its time by 5.0 then 7.5. Tripling the iterative problem
  (9 800 → 29 928 → 99 224) multiplies its time by 3.1 then 3.4 — near
  linear, with the `n log n` of the transforms and a grid that grows with
  the footprint accounting for the excess.
- **GMRES converges in 5 iterations at every size.** Convergence is
  mesh-independent here, so the iterative arm's growth is the cost of a
  product, not a worsening conditioning.
- **Memory is the harder wall.** `8n²` bytes of `L` is 256 GB at 100 k
  filaments before the `16m²` factorization is counted; the operator and
  the Krylov basis are linear.

### The threshold, and why it is not 3 000

`fasterhenry::DENSE_PATH_MAX_FILAMENTS` is **10 000**: at or below it
`SolverChoice::Auto` (the library default, and `--solver auto`) keeps
`MeshSystem`; above it, `IterativeSystem`. That is deliberately *above*
the wall-clock crossover, and the table shows the price — a default run
at 9 800 filaments takes the 156 s column, not the 19.4 s one. The
reasons to pay it:

- **The dense path is exact; the iterative path approximates.** The pFFT
  far field agrees with the exact kernel to about `1e-6` on `L·x` and the
  two paths agree to better than `1e-4` on `Z`. Changing which answer a
  user gets by default should happen where the alternative is
  *unaffordable*, not merely where it is slower.
- **The crossover is geometry-dependent; the memory wall is not.** A
  geometry with a few filaments much longer than the rest, or a strongly
  elongated footprint, drives the pFFT grid spacing down and its
  projection cost up, pushing the crossover to larger sizes. `8n²` bytes
  is `8n²` bytes on every geometry.
- **10 000 is one size below intractable**, not one above comfortable:
  2.5 GB at the threshold, 23 GB at the next point up.

Below the threshold the iterative path is one flag away —
`fasterhenry run deck.inp --solver iterative`, or
`run_reporting_with(…, SolverChoice::Iterative)` — and the CLI prints a
line on stderr whenever a run leaves the dense path, so which path
produced a given JSON is never ambiguous. A deck that truncates coupling
(`.couples`) stays dense at any size: truncation is a dense-path feature,
and `--solver iterative` on such a deck is an error rather than a
silently different approximation.

### Determinism

`Z(ω)` from the iterative path is reproducible, which is what makes these
numbers a baseline rather than a snapshot: repeated `solve` calls on the
same system are bit-identical, and the sweep is unchanged on 1, 2, 4 and 8
rayon threads — impedances, GMRES iteration counts and residuals all —
because GMRES has no random or time-dependent input, the loop-basis
products are indexed reductions in a fixed order, and the pFFT convolution
is a fixed sequence of transforms. Both are asserted in
`fasterhenry/tests/solve.rs`
(`repeated_iterative_solves_are_bit_identical`,
`iterative_impedance_does_not_depend_on_the_thread_count`).

### Reproducing, and the regression guard

```sh
# The table above (one run per size, no criterion sampling):
cargo bench -p fasterhenry --bench scaling -- __report_only__
# With criterion's sampled groups as well (hours at the upper sizes):
cargo bench -p fasterhenry --bench scaling
# Smaller machine, or just the crossover region:
FASTERHENRY_BENCH_MAX_FILAMENTS=10000 cargo bench -p fasterhenry --bench scaling
```

`.github/workflows/bench.yml` does **not** run this suite — the upper
sizes are minutes per sample and gigabytes resident. What CI does run, on
every commit, is the headline as a budgeted test:
`iterative_path_holds_its_scaling_headline` in
`fasterhenry/tests/perf_smoke.rs` solves the 4 760-filament point on the
iterative path within `FASTERHENRY_PERF_ITERATIVE_BUDGET_S` (default
120 s), in under half the dense path's model working set, in fewer than 50
GMRES iterations — the same convention as the 2 000-filament dense smoke
test beside it.

### Scaling plot

The filaments-vs-wall-clock plot #27 asks for, with "the pFFT issue (#24)
marked as the inflection point", now has its data: the two columns above
are the two curves, and the inflection is the ~3 000-filament crossover
(with the default handover at 10 000 marked separately). Drawing it is
#27's own scope; the numbers it needed are here.

### Where the iterative path spends its time

The table above has one time per size. This is the same run (`assemble` +
`sweep(&[1 MHz])` on the same square meander) split by stage (#527).

- **Measured**: 2026-12-25, commit `ee24b65`, rustc release build.
- **Hardware**: AWS EC2 `m7i.4xlarge` (Intel Xeon Platinum 8488C, 16 vCPU
  on 8 cores, 61 GiB), Linux. A **shared** host: load average between 25
  and 30 during the run, and the process held to one CPU by its cgroup
  quota. Both widen the spread and slow the wall clock, so these times are
  not comparable with the scaling table's.
- **One thread only.** The all-thread tables #527 asks for have **not**
  been measured: the quota left the run one CPU. On an unrestricted host the
  command below produces the one-thread and all-thread tables together.
- **Command**:

```sh
cargo test --release -p fasterhenry --lib -- --ignored --nocapture solve_stage_profile
```

`fasterhenry/src/stage/profile.rs` documents the size, thread and repeat
overrides, and how time is attributed when the real and imaginary products
run concurrently (each instant is split between the regions open at it, so
rows never add up to more than the wall time). On one thread nothing
overlaps. Cells are medians of three runs, so columns need not add exactly to
the total. "Set-up" is assembly, including the one port-column product;
"residual" is GMRES's initial and final true-residual products (four real
operator products for one port). The timing hooks exist only in the unit-test
build, and `Z` is bit-identical with and without them.

#### One thread: 9800 filaments (49 bars), 3 repeats

Wall 33.79 s (29.93–36.11); 5 GMRES iterations; 15 operator products (1 set-up, 4 residual, 10 in iterations).

| stage | set-up s | residual s | iterations s | total s (min–max) | % of wall |
|---|---|---|---|---|---|
| geometry and loop basis | 0.001 | — | — | 0.001 (0.001–0.002) | 0.0 |
| near-pair search | 0.083 | — | — | 0.083 (0.083–0.095) | 0.3 |
| grid projection | 19.773 | — | — | 19.773 (17.731–23.341) | 59.2 |
| near-field precorrection | 9.428 | — | — | 9.428 (8.812–10.372) | 29.4 |
| projection/spread tables | 0.072 | — | — | 0.072 (0.068–0.075) | 0.2 |
| kernel transform | 0.221 | — | — | 0.221 (0.197–0.240) | 0.7 |
| preconditioner diagonals | 0.002 | — | — | 0.002 (0.002–0.002) | 0.0 |
| near-field product | 0.001 | 0.003 | 0.007 | 0.010 (0.010–0.011) | 0.0 |
| spreading | 0.018 | 0.056 | 0.135 | 0.204 (0.201–0.231) | 0.7 |
| FFT convolution | 0.174 | 0.729 | 1.747 | 2.626 (2.625–2.831) | 8.4 |
| interpolation | 0.009 | 0.040 | 0.095 | 0.143 (0.140–0.164) | 0.5 |
| loop-basis scatter/gather | 0.000 | 0.000 | 0.001 | 0.001 (0.001–0.001) | 0.0 |
| preconditioner apply | — | — | 0.000 | 0.000 (0.000–0.000) | 0.0 |
| GMRES vector work | — | — | 0.001 | 0.001 (0.001–0.001) | 0.0 |
| remainder | — | — | — | 0.008 (0.006–0.017) | 0.0 |

#### One thread: 19880 filaments (70 bars), 3 repeats

Wall 74.70 s (72.33–80.19); 5 GMRES iterations; 15 operator products (1 set-up, 4 residual, 10 in iterations).

| stage | set-up s | residual s | iterations s | total s (min–max) | % of wall |
|---|---|---|---|---|---|
| geometry and loop basis | 0.002 | — | — | 0.002 (0.002–0.004) | 0.0 |
| near-pair search | 0.165 | — | — | 0.165 (0.160–0.169) | 0.2 |
| grid projection | 44.911 | — | — | 44.911 (38.749–52.246) | 62.1 |
| near-field precorrection | 19.863 | — | — | 19.863 (19.277–25.945) | 27.5 |
| projection/spread tables | 0.171 | — | — | 0.171 (0.162–0.213) | 0.2 |
| kernel transform | 0.484 | — | — | 0.484 (0.483–0.660) | 0.7 |
| preconditioner diagonals | 0.005 | — | — | 0.005 (0.004–0.005) | 0.0 |
| near-field product | 0.001 | 0.006 | 0.016 | 0.024 (0.023–0.027) | 0.0 |
| spreading | 0.032 | 0.132 | 0.327 | 0.491 (0.461–0.606) | 0.6 |
| FFT convolution | 0.410 | 1.857 | 4.621 | 6.888 (5.885–7.846) | 8.6 |
| interpolation | 0.025 | 0.106 | 0.258 | 0.407 (0.330–0.439) | 0.5 |
| loop-basis scatter/gather | 0.000 | 0.001 | 0.002 | 0.003 (0.003–0.003) | 0.0 |
| preconditioner apply | — | — | 0.000 | 0.000 (0.000–0.000) | 0.0 |
| GMRES vector work | — | — | 0.003 | 0.003 (0.003–0.003) | 0.0 |
| remainder | — | — | — | 0.033 (0.021–0.037) | 0.0 |

#### One thread: 29928 filaments (86 bars), 3 repeats

Wall 123.05 s (119.65–139.20); 5 GMRES iterations; 15 operator products (1 set-up, 4 residual, 10 in iterations).

| stage | set-up s | residual s | iterations s | total s (min–max) | % of wall |
|---|---|---|---|---|---|
| geometry and loop basis | 0.003 | — | — | 0.003 (0.003–0.004) | 0.0 |
| near-pair search | 0.334 | — | — | 0.334 (0.279–0.439) | 0.2 |
| grid projection | 71.304 | — | — | 71.304 (67.713–81.671) | 57.9 |
| near-field precorrection | 38.275 | — | — | 38.275 (36.410–42.125) | 30.4 |
| projection/spread tables | 0.279 | — | — | 0.279 (0.243–0.384) | 0.2 |
| kernel transform | 0.927 | — | — | 0.927 (0.854–1.043) | 0.7 |
| preconditioner diagonals | 0.007 | — | — | 0.007 (0.007–0.008) | 0.0 |
| near-field product | 0.002 | 0.010 | 0.028 | 0.040 (0.040–0.047) | 0.0 |
| spreading | 0.058 | 0.246 | 0.585 | 0.889 (0.819–0.989) | 0.7 |
| FFT convolution | 0.755 | 3.182 | 7.857 | 12.103 (10.405–12.169) | 8.7 |
| interpolation | 0.040 | 0.176 | 0.433 | 0.646 (0.602–0.671) | 0.5 |
| loop-basis scatter/gather | 0.000 | 0.001 | 0.004 | 0.007 (0.005–0.007) | 0.0 |
| preconditioner apply | — | — | 0.000 | 0.000 (0.000–0.000) | 0.0 |
| GMRES vector work | — | — | 0.005 | 0.005 (0.004–0.006) | 0.0 |
| remainder | — | — | — | 0.044 (0.027–0.052) | 0.0 |

#### What dominates, and what to change first

**Grid projection dominates at all three sizes** (59 %, 62 % and 58 % of the
wall time), and near-field precorrection is second (29 %, 28 % and 30 %).
Both are operator set-up, and together they are about 90 % of a
one-frequency run. The whole GMRES solve, products included, is the small
remainder. One operator product costs about 0.20 s, 0.52 s and 0.91 s at the
three sizes (the four product rows divided by 15), of which the FFT
convolution is about nine tenths; the near-field product, the loop basis, the
preconditioner and GMRES's vector work are negligible.

The first change these numbers support is **a cheaper grid projection**
(`pfft/grid.rs`, `project`). From reading the code, not from a measurement
inside the stage: each filament pushes one entry per quadrature node and
stencil point (216 points at the default order) into a vector, then sorts and
merges it. Accumulating into a small dense box per filament would avoid the
sort; profile within the stage before relying on that. A sweep over many
frequencies pays set-up once, so there the FFT convolution is what grows.

## Multi-frequency sweeps: repeated LU against the modal reduction

The sections above time the dense path's solve at *one* frequency. A
sweep of `N_f` frequencies used to repeat that solve — a complex LU of
`Z_ee(ω)` — `N_f` times, although `R_ee` and `L_ee` are real and fixed and
only `ω` changes. Issue #509 adds the alternative the dense path now takes
on a long sweep: reduce the pencil `(R_ee, L_ee)` once, for real
(`R_ee = C Cᵀ`, `C⁻¹ L_ee C⁻ᵀ = Q Λ Qᵀ`; `fasterhenry::MeshSystem::reduce`),
then evaluate `Z(ω) = Z_pp(ω) − Σᵢ (uᵢ + jω wᵢ)ᵀ(uᵢ + jω wᵢ)/(1 + jω λᵢ)` at
`O(m · p²)` per frequency. Both paths first split the internal loops into
their connected blocks (the `x`- and `y`-directed bundle loops of a
Manhattan geometry do not couple) and factor or reduce each block on its
own, `O(Σ m_b³)` instead of `O((Σ m_b)³)`; the direct LU of a block
diagonal `Z_ee` gives the blockwise result bit for bit, so that split
costs the old path nothing but time. This section is the measurement behind
`fasterhenry::MODAL_CROSSOVER_FREQUENCIES`, the `N_f` from which
`MeshSystem::sweep` (and `fasterhenry run --currents`, which evaluates the
impedances and the currents through one reduction) prepares it.

- **Measured**: 2026-12-21, `fasterhenry/benches/solve.rs` (`solve_sweep`
  group's one-iteration report) on `main` plus #509, `--release` bench
  profile, rustc 1.100.0.
- **Hardware**: Intel Xeon Platinum 8488C, 8 cores / 16 threads, a shared
  host under load (1-minute load average 7–10 during the run); rayon on all
  16 threads, and again with the pool capped at 8 and 4 (below). The direct
  arm's LU is parallel over the pool, the modal preparation single-threaded
  per block (two blocks here), so the crossover depends on the thread count.
- **Fixture**: the serpentine of `benches/support.rs` at the 2 × 2
  cross-section subdivision — 504, 1 008, 1 500 and 2 508 internal loops
  (`counts().internal_meshes`; 672–3 336 filaments) — swept over `N_f`
  nonzero frequencies log-spaced from 1 kHz to 1 THz, assembly excluded.
- **Timed**: `MeshSystem::sweep_direct` (a complex LU per frequency, per
  block) against `MeshSystem::reduce()` followed by its `sweep` — the
  reduction *prepared afresh in every iteration*, since that is what
  `MeshSystem::sweep` does — under the same scheduling and memory budget.
  Each cell is the better of three runs; the criterion group
  (`FASTERHENRY_BENCH_SWEEP=1 cargo bench -p fasterhenry --bench solve --
  solve_sweep`) samples the same cells and reads about 10–20 % higher,
  as means over minima do on a loaded host.

```sh
FASTERHENRY_BENCH_SWEEP=1 cargo bench -p fasterhenry --bench solve -- __report_only__
```

| loops | N_f | direct (LU × N_f) | modal (reduce + evaluate) | speedup |
|---|---|---|---|---|
| 504 | 1 | 3.4 ms | 17.4 ms | 0.19 |
| 504 | 4 | 7.0 ms | 16.7 ms | 0.42 |
| 504 | 20 | 30.2 ms | 16.7 ms | **1.80** |
| 504 | 50 | 73.2 ms | 16.3 ms | **4.49** |
| 1 008 | 1 | 17.5 ms | 111.9 ms | 0.16 |
| 1 008 | 4 | 46.0 ms | 105.8 ms | 0.44 |
| 1 008 | 20 | 216.4 ms | 107.8 ms | **2.01** |
| 1 008 | 50 | 527.6 ms | 121.1 ms | **4.36** |
| 1 500 | 1 | 46.6 ms | 381.4 ms | 0.12 |
| 1 500 | 4 | 147.8 ms | 363.4 ms | 0.41 |
| 1 500 | 20 | 689.8 ms | 355.1 ms | **1.94** |
| 1 500 | 50 | 1.742 s | 359.7 ms | **4.84** |
| 2 508 | 1 | 190.6 ms | 1.675 s | 0.11 |
| 2 508 | 4 | 634.6 ms | 1.666 s | 0.38 |
| 2 508 | 20 | 3.097 s | 1.694 s | **1.83** |
| 2 508 | 50 | 7.681 s | 2.030 s | **3.78** |

Reading it honestly:

- **The modal time is one reduction** plus an evaluation too small to see
  (16.7 ms at `N_f = 4` and 16.3 ms at `N_f = 50`, 504 loops); the direct
  time is `N_f` LUs once the sweep runs out of frequencies to solve at once
  (ten at a time here, so 50 costs 2.5× what 20 does at every size), and
  flatter below that — `N_f = 4` costs 2.1–2.4 LUs. The two cross where the
  direct time reaches the reduction.
- **The crossover is at `N_f ≈ 10` at every size on this host**: the
  reduction costs 5.1, 6.4, 8.2 and 8.8 single LUs at 504–2 508 loops (the
  LU gets more out of the 16 threads as it grows; the reduction does not),
  and the `N_f = 4` and `N_f = 20` rows bracket the crossing at 9.6–10.7 by
  linear interpolation. At `N_f = 4` the modal path is still 2.4–2.6× slower;
  at `N_f = 20` it is 1.8–2.0× faster; at `N_f = 50`, 3.8–4.8× faster. A
  deck sweeping six decades at `ndec=10` is 61 points.
- **The reduction is the eigensolve.** Per block, of the 1.7 s at 2 508
  loops, the Cholesky factorization, the two triangular solves that form the
  pencil and the port projections are under a quarter; `nalgebra`'s
  symmetric eigensolver — unblocked tridiagonalization, implicit QR with
  eigenvector accumulation, single-threaded — is the rest. It is the same
  `O(m³)` as one LU with a larger constant and none of the parallelism,
  which is why the crossover sits where it does and why it moves with the
  thread count rather than with `m`.
- **The automatic threshold is 16**, `MODAL_CROSSOVER_FREQUENCIES`: the
  measured 10 rounded up to leave margin for hosts with more threads than
  this one (the crossover rises with the thread count), and so that every
  sweep length it admits is faster on the modal path at every thread count
  measured — at `N_f = 16`, 1.8× at 16 threads, 2.5× at 4. Below it, `N_f`
  factorizations are the faster choice on such a host. The threshold is a
  constant on purpose: the thread count is not an input to the choice, so a
  sweep's result does not depend on it, the two paths rounding differently.

The same report with rayon's pool capped, on the same host:

| threads | reduction, in single LUs (504 → 2 508 loops) | crossover `N_f` | modal at `N_f = 4` | modal at `N_f = 20` |
|---|---|---|---|---|
| 16 | 5.1 → 8.8 | ≈ 10 | 0.38–0.42× | 1.8–2.0× |
| 8 | 5.1 → 6.0 | ≈ 9–11 | 0.35–0.50× | 1.8–3.0× |
| 4 | 3.5 → 6.3 | ≈ 6 | 0.58–0.82× | 3.0–3.3× |

The LU gains little from the pool beyond eight threads at these sizes, and
the sweep's own parallelism across frequencies (ten at a time under the
memory budget) flattens the direct time below `N_f ≈ 10`, which is why the
reduction costs 4–9 single LUs but the paths cross near 10.

### Accuracy of the reduction

The reduction reproduces the direct path to rounding, and the direct path
stays the reference and the fallback (`MeshSystem::impedance`,
`sweep_direct`): a sweep takes the modal path only when the reduction is
accepted. Preparation checks the memory budget, the Cholesky factorization,
the eigensolver's convergence, the eigenvalues and finiteness. Each frequency
uses direct LU at DC, on non-finite results, or when cancellation can consume
the required precision. Relative
Frobenius error `‖Z_modal − Z_direct‖_F / ‖Z_direct‖_F`, worst over
DC-adjacent (1 mHz) through 1 THz (`fasterhenry/tests/solve.rs`,
`tests/currents.rs`, `tests/plane_validation.rs`):

| fixture | internal loops | blocks | worst error |
|---|---|---|---|
| single-port bar, 5 × 3 uniform | 14 | 1 | 3.5e-16 |
| three-port coupled structure (bundles, bend, ring, floating bar) | 34 | 1 | 2.3e-15 |
| bar, 6 × 4 graded (ratio 2) | 23 | 1 | 1.8e-14 |
| bar, skin-depth graded at 1 GHz (301 log-spaced nonzero frequencies) | 161 | 1 | 1.04e-12 |
| trace beside a floating, finely cut ring | 26 | 1 | 1.4e-15 |
| serpentine (Manhattan) | 72 | 2 | 1.7e-15 |
| trace over a ground plane (`plane_validation.rs`) | 97 | 1 | 3.0e-15 |

Filament currents, port voltages, dissipated power and input power agree
with direct solves to `1e-11` under unit and complex excitation, including
the graded bar, floating ring and ground plane. The input-power comparison
is separate from the physical power-balance residual, which also includes
roundoff in the direct path.

The DC-anchored Schur complement can still subtract two large terms to
produce a small driving-point impedance. On the skin-depth-graded bar a
301-point logarithmic sweep from 1 mHz to 1 THz gave a worst discrepancy
of `4.76e-11` at 22.39 kHz before screening. The solver compares
`32 ε |Z_pp,ii|` with `1e-11 |Z_ii|` at each driven port and falls back to
LU if the former exceeds the latter. For currents it screens the small
real input power against the unreduced apparent-power scale for the
applied excitation. This also covers the 5 × 3 uniform bar at 1 THz with
`1−j` A excitation. Both paths use the direct current solve at DC.

The blockwise direct solve is the monolithic LU bit for bit on the two-block
serpentine. Blockwise and monolithic modal reductions agree to `3.5e-15`
there, and both paths match the independent textbook solve to `3e-15`.

## FastHenry example corpus (#74)

Every `.inp` deck shipped in the `examples/` directory of the public
ediloren/FastHenry2 mirror (`363e43e`), run through both tools with
`tools/fasthenry_compare.py`. Only numbers and deck file names are recorded
here; no deck text is in this repository. FastHenry was built natively
(macOS arm64, `-std=gnu89 -fcommon`) outside the tree and run with its
defaults. fasterhenry ran `--fasthenry-compat`, 0.1.1 + #139. Host: Apple M3
Ultra, 28 threads. 2026-10-05.

**Coverage: 3 of 19 decks parse.** (A 20th deck, `tree_sample`, needs a
hierarchy file the corpus doesn't ship, and FastHenry fails on it too.)
Each failure is the *first* error in that deck, so fixing one may expose
another:

| issue | gap | decks stopped |
|---|---|---|
| #141 | whitespace around `=` on `N`/`E`/`.default` lines | msm, trace_over_mesh_new, vias |
| #142 | no conductivity given (FastHenry: copper) | 30pin, broken, holey_gp, simple_gp, together, together_nonuni |
| #143 | `file=NONE` plane with no initial grid (FastHenry: one root cell) | nonuni01, template |
| #144 | `.units meters` and other long spellings | hole, onebargp |
| #145 | `decay_rect` cell ≥ rectangle width (FastHenry: clamps) | 3d_example2, 3d_example2_coarse |
| #146 | `relx`/`rely`/`relz` plane offsets | gpexamp_copper |

Since this run, #141 (PR #150), #142 (#148) and #146 (#149) have merged. A
rerun on `main` at `9f4ecd8`, which has #141 and #142, parses **4 of 19**:
30pin is new, at 3.2e-3 agreement and 7× faster wall-clock. The decks that
#141/#142 unblocked now stop on further gaps, filed as #154 (fractional
`ndec`), #155 (`segwid1`/`segwid2`), #156 (case-insensitive node names) and
#157 (diagonal `contact trace`).

**Where both tools run**, agreement is relative Frobenius error of the port
impedance matrix, ports matched by name, at every frequency both report:

| deck | filaments | FastHenry | fasterhenry (28 thr) | fasterhenry (1 thr) | rel. err, lowest f | worst rel. err |
|---|---|---|---|---|---|---|
| pin-con2seg | 30 | 0.09 s | 0.016 s | 0.011 s | 2.7e-6 (10 Hz) | 1.2e-3 (21.5 MHz) |
| pin-con7 | 735 | 6.2 s | 0.33 s | 4.1 s | 4.2e-7 (1 Hz) | 1.2e-2 (1 THz) |
| pin-connect | 2625 | 5.3 s | 1.1 s | 10.1 s | 4.3e-7 (1 Hz) | 4.3e-7 (one frequency) |

The pattern matches "Speed" above: about 5–19× faster wall-clock on this host
(it is under background load, and the ratio moved by up to 1.5× between
runs), from parallelism; slower per thread at 2.6 k filaments. The worst-case
1.2e-2 at 1 THz on pin-con7 has not been attributed yet, but **this engine's
own share of it is bounded** in
[`docs/validation.md` § "High-frequency refinement (issue #353)"](validation.md#high-frequency-refinement-issue-353):
refining a 3-pin bundle against itself puts our discretization error at
1 THz, in this same metric and at this deck's resolution, at 2.2e-4 — about
55× below the 1.2e-2 — so the remainder lies elsewhere. That section also
reads the figure above: at 1 THz this metric is dominated by the reactance,
and our resistance is *not* converged at this resolution, so 1.2e-2 says
little about agreement on the losses. FastHenry ran its default
multipole + GMRES path, and a direct-solve rerun (`-sludecomp -aoff`) would
separate its approximation error from ours.

Rerun once a gap closes:

```bash
python3 tools/fasthenry_compare.py --fasthenry <fasthenry> \
  --fasterhenry target/release/fasterhenry --single-thread <FastHenry2>/examples/*.inp
```

## Deck dialect notes (for the record)

Both tools read the common core (`.units`, `.default` with `w/h/nwinc/
nhinc/sigma`, `N`/`E` keyword lines, `.external` two-node ports,
`.freq`). Differences observed: FastHenry's `G` uses three corner points
(`x1..z3`), `thick=` and `sigma=`, requires `seg1`/`seg2`, and has no
`nx=`/`ny=` (discretization comes from `contact` regions); its default
`Zc.mat` is ASCII text, not MAT v4. fasterhenry reads FastHenry's
corner-point `G` form as well as its own two-corner shorthand
(`nx`/`ny`), accepts `rho`, and takes `sigma` in deck units; see
`docs/fasthenry-compat.md`.
