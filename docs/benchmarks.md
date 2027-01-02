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

- **Measured**: 2026-12-29, `fasterhenry/benches/scaling.rs` at commit
  `52d63c71ca76` (`main` at `625f522` plus a change to the job script only),
  release bench profile, rustc 1.101.0 (4fe83d837 2026-12-22), cargo 1.101.0.
  It replaces the 2026-09-25 table, which was measured on a different host
  (8 vCPU) before #58, #60, #559, #566 and #565; no row of that table is kept.
- **Hardware**: AWS EC2 `m6i.4xlarge` on the Spot batch fleet (Intel Xeon
  Platinum 8375C, 16 vCPUs on 8 cores, 61 GiB RAM), Linux 7.0, alone on its
  instance, no cgroup CPU quota. **One rayon worker**
  (`RAYON_NUM_THREADS=1`), so *both* arms are single-threaded, like the
  "fasterhenry (dense, 1 thread)" column above; treat the comparison as a
  per-thread one. A many-core run moves both arms, not obviously by the same
  factor. One-minute load average 0.51 at the start of the first run and
  about 1.0 (the run itself) afterwards.
- **Repeats**: the report ran three times in a row in one job
  (`rs-20261229T171825Z-52d63c71`, shard 1). Each cell is the median of the
  three; the spread is under the table.
- **Fixture**: a square meander — `bars` conductor runs at a 100 µm pitch,
  each cut into `bars` collinear one-pitch segments, joined by jogs, one
  port across the chain, 2 × 2 filaments per segment. The footprint stays
  square and the segments stay short as the size grows, so the pFFT grid
  is charged for the problem's size and not for its aspect ratio (module
  docs in `benches/scaling.rs` explain why the serpentine of
  `benches/support.rs` is the wrong fixture for this).
- **Timed**: assembly plus one 1 MHz solve, end to end (`MeshSystem::assemble`
  + `sweep`; `IterativeSystem::assemble` + `solve`), so that set-up (the dense
  `O(n²)` assembly, the pFFT operator's construction) is counted with the solve. The report times the total only, not the stages.
- **Memory**: *model* is what each path must hold by construction (`8n²`
  for `L` plus `16m²` twice for the complex `m × m` internal-loop block it
  factorizes, against `PfftStats::memory_bytes` plus
  `IterativeSystem::solve_workspace_bytes`: the sweep's estimate for one
  solve, which covers the Krylov and branch work vectors and a fresh pFFT
  workspace sized for the current Rayon pool, here one worker).
  *peak* is the process high-water mark (`VmHWM`) around each measurement.

| filaments | loops | dense s | dense model | dense peak | iterative s | iterative model | iterative peak | GMRES its |
|---|---|---|---|---|---|---|---|---|
| 960 | 720 | 0.53 | 24 MB | 57 MB | **0.43** | 33 MB | 50 MB | 5 |
| 2 400 | 1 800 | 3.44 | 150 MB | 187 MB | **1.10** | 80 MB | 113 MB | 5 |
| 4 760 | 3 570 | 18.88 | 589 MB | 575 MB | **2.23** | 153 MB | 220 MB | 5 |
| 9 800 | 7 350 | 137.38 | 2 497 MB | 2 007 MB | **4.71** | 311 MB | 432 MB | 5 |
| 29 928 | 22 446 | not attempted | 23 GB | — | **14.61** | 941 MB | 1 305 MB | 5 |
| 99 224 | 74 418 | not attempted | 256 GB | — | **47.64** | 3 079 MB | 4 187 MB | 5 |

Seconds in run order, three runs:

| filaments | dense s | iterative s |
|---|---|---|
| 960 | 0.53, 0.54, 0.53 | 0.43, 0.54, 0.42 |
| 2 400 | 3.44, 3.54, 3.43 | 1.10, 1.24, 1.10 |
| 4 760 | 18.88, 19.29, 18.88 | 2.23, 2.39, 2.20 |
| 9 800 | 140.61, 136.70, 137.38 | 4.71, 4.74, 4.67 |
| 29 928 | — | 14.53, 14.61, 14.63 |
| 99 224 | — | 48.66, 47.06, 47.64 |

The two "not attempted" rows are the bench's default dense cap,
`DENSE_PATH_MAX_FILAMENTS` = 10 000; neither was run. By the memory model,
29 928 filaments (23 GB) would fit this 61 GiB host and 99 224 (256 GB) would
not. `FASTERHENRY_BENCH_DENSE_MAX_FILAMENTS` lifts the cap for anyone with the
memory and time to spend. No iterative case was skipped.

Reading it honestly:

- **These data do not bracket a wall-clock crossover.** The iterative path's
  median is the lower one at every size measured. At 960 filaments the margin
  is within the repeat spread (0.42–0.54 s against 0.53–0.54 s), so the two
  paths are level there. No smaller size was measured.
  In the paired measurements from 2 400 through 9 800 filaments the iterative
  path is ahead in every run: 3.1× at 2 400, 8.5× at 4 760 and 29× at 9 800
  (medians).
- **Time grows superquadratically on the dense arm and about linearly on
  the iterative one.** Doubling the dense problem (2 400 → 4 760 → 9 800)
  multiplies its time by 5.5 then 7.3. Tripling the iterative problem
  (9 800 → 29 928 → 99 224) multiplies its time by 3.1 then 3.3 — near
  linear.
- **GMRES converges in 5 iterations at every size.** Convergence is
  mesh-independent here, so the iterative arm's growth does not come from a
  rising iteration count.
- **Memory is the harder wall.** At 99 224 filaments and 74 418 loops the
  dense model `8n² + 32m²` is 256 GB, of which `L` (`8n²`) alone is 79 GB;
  the operator and the Krylov basis are linear.

### The threshold, and why speed does not set it

`fasterhenry::DENSE_PATH_MAX_FILAMENTS` is **10 000**: at or below it
`SolverChoice::Auto` (the library default, and `--solver auto`) keeps
`MeshSystem`; above it, `IterativeSystem`. That is deliberately well *above*
sizes at which the iterative path is already faster, and the table shows the
price —
a default run at 9 800 filaments takes the 137 s column, not the 4.71 s one
(one thread). The reasons to pay it:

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
- **10 000 is where dense is still affordable anywhere**: 2.5 GB at the
  threshold, 23 GB at the next size up.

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
# The table above: one rayon worker, three runs, then the median of each cell
# (no criterion sampling; leave the size-cap variables below unset):
for run in 1 2 3; do
    RAYON_NUM_THREADS=1 cargo bench -p fasterhenry --bench scaling -- __report_only__
done
# With criterion's sampled groups as well (hours at the upper sizes):
cargo bench -p fasterhenry --bench scaling
# Smaller machine: stop at 10 000 filaments:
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

The site draws the filaments-vs-wall-clock plot #27 asked for from the first
table of this section (`site/render.py`), marking the default handover at
10 000. It marks no crossover, because the table does not bracket one.

### Where the iterative path spends its time

The table above has one time per size. This profile splits the same workload
(`assemble` + `sweep(&[1 MHz])` on the same square meander) by stage (#527),
on one thread and on every thread the process can use.

- Measured 2026-12-29 at commit `694ad24df552` (`main`) with rustc and cargo
  1.101.0 in release mode. All six tables come from one run.
- One job (`rs-20261229T231347Z-694ad24d`) on the Spot batch fleet: AWS EC2
  `m7i.4xlarge` (Intel Xeon Platinum 8488C, 16 vCPUs on 8 cores, 61 GiB RAM),
  Linux 7.0.0, alone on its instance and under no CPU quota, so the process
  saw 16 threads.
- **This is not the host class of the scaling table above or of the
  2026-12-26 profiles**, which used `m6i.4xlarge` (Xeon Platinum 8375C).
- The one-minute load average was 2.91 at job start, just after boot, 0.93
  when the profile began and 2.58 when it ended, after the last table's
  16-thread repeats.
- The batch image bakes no Rust toolchain, so the job installed rustup and
  took `stable`, as `rust-toolchain.toml` names it.

```sh
cargo test --locked --release -p fasterhenry --lib -- --ignored --nocapture solve_stage_profile
```

`FASTERHENRY_PROFILE_THREADS` is unset, so at each size the test runs one
thread and then all 16, with three repeats each. `tools/solve-stage-profile-job.sh`
is the job that ran it.

Each table reports the repeat with the median wall time and names it: the
line under the table gives the three repeats' wall times in run order and the
one shown, chosen on unrounded times. The phase cells, row totals,
percentages, counts and remainder all come from that repeat. Times and
percentages are rounded for display. The ranges show the minimum and maximum
across the three runs. The spread of the wall time, maximum minus minimum
over the median, is at most 0.9 % on one thread and 4–8 % on 16.

Only leaf work is timed, and no timed region contains another. This workload
has one port and one frequency, and its operator products run one after
another, so no two timed regions are open at once on either thread count. A
row is the wall-clock time of that stage, not a CPU cost: on 16 threads the
work inside a region runs in parallel. (The recorder splits an instant
between regions that do overlap, as the frequencies of a longer sweep can.)
The wall time that no region covers is the remainder row. Timed stages cover
at least 99.4 % of wall time on one thread and 96.4 % on 16.

"Set-up" is assembly, including the port-column product. GMRES forms a true
residual before the first cycle and after each cycle. Every table solved in
five GMRES iterations and 15 operator products, counted in real-product
equivalents. One is the real set-up product. The other 14 are seven paired
complex products (two residuals and five iterations), each of which applies
`L` to the real and imaginary parts together and counts as two (see
[below](#paired-complex-products-565)).

#### Impedance

The test asserts identical `Z` across the repeats of one thread count. The
values it prints, to 18 significant digits, are also identical between one
thread and 16 at each size.

| filaments | threads | Re Z (ohm) | Im Z (ohm) |
|---|---|---|---|
| 9800 | 1 | 2.11206899376464179e1 | 7.16309915617164616e-1 |
| 9800 | 16 | 2.11206899376464179e1 | 7.16309915617164616e-1 |
| 19880 | 1 | 4.28448280211961503e1 | 1.43722626293923472e0 |
| 19880 | 16 | 4.28448280211961503e1 | 1.43722626293923472e0 |
| 29928 | 1 | 6.45000005367917595e1 | 2.15633608245955166e0 |
| 29928 | 16 | 6.45000005367917595e1 | 2.15633608245955166e0 |

#### One thread: 9800 filaments (49 bars), 3 repeats

Wall 4.27 s (4.27–4.29); 5 GMRES iterations; 15 operator products (1 set-up, 4 residual, 10 in iterations; a paired complex product counts as two).

| stage | set-up s | residual s | iterations s | total s (min–max) | % of wall |
|---|---|---|---|---|---|
| geometry and loop basis | 0.001 | — | — | 0.001 (0.001–0.003) | 0.0 |
| near-pair search | 0.062 | — | — | 0.062 (0.062–0.067) | 1.5 |
| grid projection | 0.035 | — | — | 0.035 (0.035–0.070) | 0.8 |
| near-field precorrection | 2.248 | — | — | 2.248 (2.230–2.258) | 52.7 |
| projection/spread tables | 0.058 | — | — | 0.058 (0.056–0.058) | 1.3 |
| kernel transform | 0.177 | — | — | 0.177 (0.170–0.177) | 4.1 |
| preconditioner diagonals | 0.002 | — | — | 0.002 (0.002–0.002) | 0.0 |
| near-field product | 0.001 | 0.001 | 0.003 | 0.005 (0.005–0.005) | 0.1 |
| spreading | 0.007 | 0.031 | 0.077 | 0.115 (0.115–0.117) | 2.7 |
| FFT convolution | 0.137 | 0.409 | 0.923 | 1.468 (1.423–1.513) | 34.4 |
| interpolation | 0.006 | 0.019 | 0.046 | 0.071 (0.071–0.071) | 1.7 |
| loop-basis scatter/gather | 0.000 | 0.000 | 0.001 | 0.001 (0.001–0.001) | 0.0 |
| preconditioner apply | — | — | 0.000 | 0.000 (0.000–0.000) | 0.0 |
| GMRES vector work | — | — | 0.001 | 0.001 (0.001–0.001) | 0.0 |
| remainder | — | — | — | 0.024 (0.017–0.025) | 0.6 |

Shown: repeat 2 of 3, the repeat with the median wall time. Wall by repeat, in run order: 4.27, 4.27, 4.29 s.

#### All 16 threads: 9800 filaments (49 bars), 3 repeats

Wall 0.76 s (0.75–0.81); 5 GMRES iterations; 15 operator products (1 set-up, 4 residual, 10 in iterations; a paired complex product counts as two).

| stage | set-up s | residual s | iterations s | total s (min–max) | % of wall |
|---|---|---|---|---|---|
| geometry and loop basis | 0.001 | — | — | 0.001 (0.001–0.001) | 0.1 |
| near-pair search | 0.009 | — | — | 0.009 (0.008–0.023) | 1.2 |
| grid projection | 0.006 | — | — | 0.006 (0.006–0.018) | 0.7 |
| near-field precorrection | 0.256 | — | — | 0.256 (0.251–0.274) | 33.7 |
| projection/spread tables | 0.067 | — | — | 0.067 (0.063–0.068) | 8.9 |
| kernel transform | 0.090 | — | — | 0.090 (0.090–0.092) | 11.9 |
| preconditioner diagonals | 0.001 | — | — | 0.001 (0.001–0.001) | 0.1 |
| near-field product | 0.000 | 0.000 | 0.001 | 0.002 (0.001–0.002) | 0.2 |
| spreading | 0.001 | 0.004 | 0.009 | 0.013 (0.013–0.013) | 1.8 |
| FFT convolution | 0.054 | 0.094 | 0.131 | 0.279 (0.279–0.285) | 36.8 |
| interpolation | 0.001 | 0.002 | 0.006 | 0.009 (0.009–0.011) | 1.2 |
| loop-basis scatter/gather | 0.000 | 0.000 | 0.001 | 0.001 (0.001–0.001) | 0.1 |
| preconditioner apply | — | — | 0.000 | 0.000 (0.000–0.000) | 0.0 |
| GMRES vector work | — | — | 0.001 | 0.001 (0.001–0.001) | 0.1 |
| remainder | — | — | — | 0.024 (0.022–0.025) | 3.1 |

Shown: repeat 2 of 3, the repeat with the median wall time. Wall by repeat, in run order: 0.81, 0.76, 0.75 s.

#### One thread: 19880 filaments (70 bars), 3 repeats

Wall 9.07 s (9.07–9.08); 5 GMRES iterations; 15 operator products (1 set-up, 4 residual, 10 in iterations; a paired complex product counts as two).

| stage | set-up s | residual s | iterations s | total s (min–max) | % of wall |
|---|---|---|---|---|---|
| geometry and loop basis | 0.002 | — | — | 0.002 (0.002–0.002) | 0.0 |
| near-pair search | 0.126 | — | — | 0.126 (0.126–0.132) | 1.4 |
| grid projection | 0.067 | — | — | 0.067 (0.067–0.133) | 0.7 |
| near-field precorrection | 4.392 | — | — | 4.392 (4.388–4.400) | 48.4 |
| projection/spread tables | 0.130 | — | — | 0.130 (0.130–0.130) | 1.4 |
| kernel transform | 0.388 | — | — | 0.388 (0.384–0.388) | 4.3 |
| preconditioner diagonals | 0.003 | — | — | 0.003 (0.003–0.003) | 0.0 |
| near-field product | 0.001 | 0.003 | 0.007 | 0.010 (0.010–0.010) | 0.1 |
| spreading | 0.014 | 0.063 | 0.157 | 0.234 (0.233–0.234) | 2.6 |
| FFT convolution | 0.317 | 0.994 | 2.230 | 3.542 (3.476–3.549) | 39.0 |
| interpolation | 0.012 | 0.038 | 0.095 | 0.144 (0.144–0.144) | 1.6 |
| loop-basis scatter/gather | 0.000 | 0.001 | 0.001 | 0.002 (0.002–0.002) | 0.0 |
| preconditioner apply | — | — | 0.000 | 0.000 (0.000–0.000) | 0.0 |
| GMRES vector work | — | — | 0.002 | 0.002 (0.002–0.002) | 0.0 |
| remainder | — | — | — | 0.031 (0.028–0.031) | 0.3 |

Shown: repeat 3 of 3, the repeat with the median wall time. Wall by repeat, in run order: 9.08, 9.07, 9.07 s.

#### All 16 threads: 19880 filaments (70 bars), 3 repeats

Wall 1.61 s (1.61–1.68); 5 GMRES iterations; 15 operator products (1 set-up, 4 residual, 10 in iterations; a paired complex product counts as two).

| stage | set-up s | residual s | iterations s | total s (min–max) | % of wall |
|---|---|---|---|---|---|
| geometry and loop basis | 0.002 | — | — | 0.002 (0.002–0.002) | 0.1 |
| near-pair search | 0.018 | — | — | 0.018 (0.017–0.056) | 1.1 |
| grid projection | 0.008 | — | — | 0.008 (0.008–0.013) | 0.5 |
| near-field precorrection | 0.493 | — | — | 0.493 (0.488–0.521) | 30.6 |
| projection/spread tables | 0.140 | — | — | 0.140 (0.137–0.140) | 8.6 |
| kernel transform | 0.203 | — | — | 0.203 (0.202–0.206) | 12.6 |
| preconditioner diagonals | 0.001 | — | — | 0.001 (0.001–0.001) | 0.0 |
| near-field product | 0.000 | 0.001 | 0.002 | 0.003 (0.002–0.003) | 0.2 |
| spreading | 0.002 | 0.009 | 0.017 | 0.027 (0.026–0.027) | 1.7 |
| FFT convolution | 0.123 | 0.216 | 0.310 | 0.649 (0.647–0.652) | 40.2 |
| interpolation | 0.002 | 0.006 | 0.012 | 0.019 (0.018–0.019) | 1.2 |
| loop-basis scatter/gather | 0.000 | 0.000 | 0.001 | 0.002 (0.002–0.002) | 0.1 |
| preconditioner apply | — | — | 0.000 | 0.000 (0.000–0.000) | 0.0 |
| GMRES vector work | — | — | 0.002 | 0.002 (0.002–0.002) | 0.1 |
| remainder | — | — | — | 0.048 (0.048–0.051) | 2.9 |

Shown: repeat 2 of 3, the repeat with the median wall time. Wall by repeat, in run order: 1.68, 1.61, 1.61 s.

#### One thread: 29928 filaments (86 bars), 3 repeats

Wall 13.71 s (13.70–13.82); 5 GMRES iterations; 15 operator products (1 set-up, 4 residual, 10 in iterations; a paired complex product counts as two).

| stage | set-up s | residual s | iterations s | total s (min–max) | % of wall |
|---|---|---|---|---|---|
| geometry and loop basis | 0.002 | — | — | 0.002 (0.002–0.002) | 0.0 |
| near-pair search | 0.192 | — | — | 0.192 (0.192–0.203) | 1.4 |
| grid projection | 0.099 | — | — | 0.099 (0.099–0.198) | 0.7 |
| near-field precorrection | 6.713 | — | — | 6.713 (6.706–6.722) | 49.0 |
| projection/spread tables | 0.197 | — | — | 0.197 (0.197–0.199) | 1.4 |
| kernel transform | 0.551 | — | — | 0.551 (0.545–0.552) | 4.0 |
| preconditioner diagonals | 0.005 | — | — | 0.005 (0.005–0.005) | 0.0 |
| near-field product | 0.002 | 0.004 | 0.010 | 0.016 (0.016–0.016) | 0.1 |
| spreading | 0.022 | 0.094 | 0.237 | 0.352 (0.352–0.353) | 2.6 |
| FFT convolution | 0.462 | 1.467 | 3.377 | 5.306 (5.300–5.306) | 38.7 |
| interpolation | 0.019 | 0.059 | 0.147 | 0.224 (0.223–0.224) | 1.6 |
| loop-basis scatter/gather | 0.000 | 0.001 | 0.002 | 0.004 (0.003–0.004) | 0.0 |
| preconditioner apply | — | — | 0.000 | 0.000 (0.000–0.000) | 0.0 |
| GMRES vector work | — | — | 0.003 | 0.003 (0.003–0.003) | 0.0 |
| remainder | — | — | — | 0.044 (0.041–0.045) | 0.3 |

Shown: repeat 2 of 3, the repeat with the median wall time. Wall by repeat, in run order: 13.82, 13.71, 13.70 s.

#### All 16 threads: 29928 filaments (86 bars), 3 repeats

Wall 2.40 s (2.36–2.46); 5 GMRES iterations; 15 operator products (1 set-up, 4 residual, 10 in iterations; a paired complex product counts as two).

| stage | set-up s | residual s | iterations s | total s (min–max) | % of wall |
|---|---|---|---|---|---|
| geometry and loop basis | 0.002 | — | — | 0.002 (0.002–0.002) | 0.1 |
| near-pair search | 0.027 | — | — | 0.027 (0.025–0.078) | 1.1 |
| grid projection | 0.011 | — | — | 0.011 (0.011–0.016) | 0.5 |
| near-field precorrection | 0.747 | — | — | 0.747 (0.740–0.766) | 31.1 |
| projection/spread tables | 0.211 | — | — | 0.211 (0.210–0.213) | 8.8 |
| kernel transform | 0.289 | — | — | 0.289 (0.278–0.289) | 12.0 |
| preconditioner diagonals | 0.001 | — | — | 0.001 (0.001–0.002) | 0.1 |
| near-field product | 0.000 | 0.001 | 0.002 | 0.004 (0.003–0.004) | 0.1 |
| spreading | 0.003 | 0.010 | 0.025 | 0.038 (0.038–0.039) | 1.6 |
| FFT convolution | 0.175 | 0.311 | 0.464 | 0.950 (0.936–0.950) | 39.5 |
| interpolation | 0.002 | 0.008 | 0.021 | 0.031 (0.029–0.031) | 1.3 |
| loop-basis scatter/gather | 0.000 | 0.001 | 0.002 | 0.003 (0.003–0.003) | 0.1 |
| preconditioner apply | — | — | 0.000 | 0.000 (0.000–0.000) | 0.0 |
| GMRES vector work | — | — | 0.003 | 0.003 (0.003–0.003) | 0.1 |
| remainder | — | — | — | 0.087 (0.070–0.087) | 3.6 |

Shown: repeat 2 of 3, the repeat with the median wall time. Wall by repeat, in run order: 2.46, 2.40, 2.36 s.

#### What dominates (2026-12-29)

**The largest stage depends on the thread count, not on the size.**

- On one thread it is **near-field precorrection** at all three sizes (52.7,
  48.4 and 49.0 % of wall time), followed by FFT convolution (34.4, 39.0 and
  38.7 %).
- On 16 threads it is **FFT convolution** at all three sizes (36.8, 40.2 and
  39.5 %), followed by near-field precorrection (33.7, 30.6 and 31.1 %). Next
  come the kernel transform (11.9, 12.6 and 12.0 %) and the projection/spread
  tables (8.9, 8.6 and 8.8 %). The two leading stages are closest at 9 800,
  where their ranges over the repeats (0.279–0.285 s and 0.251–0.274 s) still
  do not overlap.

16 threads cut the wall time by 5.6–5.7× (4.27 to 0.76 s, 9.07 to 1.61 s and
13.71 to 2.40 s). The stages do not speed up alike: near-field precorrection
8.8–9.0×, FFT convolution 5.3–5.6×, the kernel transform only 1.9–2.0×, and
the projection/spread tables not at all (they take slightly longer on 16
threads). So those last two together take about a fifth of the 16-thread wall
time. (The tables have since been
[parallelized](#projection-and-spread-tables-in-parallel-592).)

A sweep over more frequencies pays the set-up once, so there the operator
product rows are what grow. The four of them, divided over the 15 operator
products, cost 0.11, 0.26 and 0.39 s per real-product equivalent on one thread
and 0.020, 0.047 and 0.068 s on 16, with FFT convolution taking 88–90 % of
that on one thread and 92–93 % on 16.

So for a one-frequency solve, near-field precorrection is the first target per
thread and FFT convolution the first on 16 threads. This profile does not
split either stage further.

#### Change from 2026-12-26

Stage totals in seconds, 2026-12-26 (commit `08be392786d4`) → 2026-12-29
(commit `694ad24df552`), with rustc 1.101.0 and 16 as the all-worker count in
both.

**The host class does not match:** `m6i.4xlarge` then, `m7i.4xlarge` now. Each
ratio therefore mixes the newer processor with the code changes, and this run
cannot separate them. The large falls are in stages whose code changed: grid
projection (#559), near-field precorrection (#566) and the operator product
rows (#565). Small differences should not be read as code effects. For scale,
the
[scaling table](#scaling-dense-vs-pfft--gmres-and-where-the-default-switches)
took 4.71 s at 9 800 and 14.61 s at 29 928 on one `m6i.4xlarge` worker at the
earlier commit `52d63c71ca76`, against 4.27 and 13.71 s here.

One thread:

| stage | 9 800 | 19 880 | 29 928 |
|---|---|---|---|
| geometry and loop basis | 0.002 → 0.001 | 0.002 → 0.002 | 0.003 → 0.002 |
| near-pair search | 0.083 → 0.062 | 0.173 → 0.126 | 0.257 → 0.192 |
| grid projection | 16.136 → 0.035 | 32.922 → 0.067 | 49.652 → 0.099 |
| near-field precorrection | 7.949 → 2.248 | 16.124 → 4.392 | 24.263 → 6.713 |
| projection/spread tables | 0.062 → 0.058 | 0.137 → 0.130 | 0.215 → 0.197 |
| kernel transform | 0.181 → 0.177 | 0.400 → 0.388 | 0.562 → 0.551 |
| preconditioner diagonals | 0.002 → 0.002 | 0.004 → 0.003 | 0.006 → 0.005 |
| near-field product | 0.009 → 0.005 | 0.019 → 0.010 | 0.030 → 0.016 |
| spreading | 0.202 → 0.115 | 0.410 → 0.234 | 0.631 → 0.352 |
| FFT convolution | 2.089 → 1.468 | 4.649 → 3.542 | 6.887 → 5.306 |
| interpolation | 0.164 → 0.071 | 0.341 → 0.144 | 0.526 → 0.224 |
| loop-basis scatter/gather | 0.001 → 0.001 | 0.002 → 0.002 | 0.004 → 0.004 |
| preconditioner apply | 0.000 → 0.000 | 0.000 → 0.000 | 0.000 → 0.000 |
| GMRES vector work | 0.001 → 0.001 | 0.002 → 0.002 | 0.004 → 0.003 |
| remainder | 0.007 → 0.024 | 0.014 → 0.031 | 0.025 → 0.044 |
| **wall** | 26.89 → 4.27 | 55.20 → 9.07 | 83.06 → 13.71 |

16 threads:

| stage | 9 800 | 19 880 | 29 928 |
|---|---|---|---|
| geometry and loop basis | 0.001 → 0.001 | 0.002 → 0.002 | 0.003 → 0.002 |
| near-pair search | 0.010 → 0.009 | 0.041 → 0.018 | 0.031 → 0.027 |
| grid projection | 1.734 → 0.006 | 3.475 → 0.008 | 5.339 → 0.011 |
| near-field precorrection | 1.077 → 0.256 | 2.213 → 0.493 | 3.447 → 0.747 |
| projection/spread tables | 0.050 → 0.067 | 0.147 → 0.140 | 0.204 → 0.211 |
| kernel transform | 0.096 → 0.090 | 0.211 → 0.203 | 0.298 → 0.289 |
| preconditioner diagonals | 0.001 → 0.001 | 0.001 → 0.001 | 0.001 → 0.001 |
| near-field product | 0.002 → 0.002 | 0.003 → 0.003 | 0.005 → 0.004 |
| spreading | 0.030 → 0.013 | 0.068 → 0.027 | 0.094 → 0.038 |
| FFT convolution | 0.612 → 0.279 | 1.321 → 0.649 | 1.932 → 0.950 |
| interpolation | 0.014 → 0.009 | 0.026 → 0.019 | 0.041 → 0.031 |
| loop-basis scatter/gather | 0.002 → 0.001 | 0.002 → 0.002 | 0.003 → 0.003 |
| preconditioner apply | 0.000 → 0.000 | 0.000 → 0.000 | 0.000 → 0.000 |
| GMRES vector work | 0.001 → 0.001 | 0.002 → 0.002 | 0.004 → 0.003 |
| remainder | 0.005 → 0.024 | 0.027 → 0.048 | 0.026 → 0.087 |
| **wall** | 3.63 → 0.76 | 7.54 → 1.61 | 11.43 → 2.40 |

#### Projection after #559 (merged 2026-12-29)

The 2026-12-26 profiles (the "before" values above) were measured before issue
#559 changed `project`. It now factorizes the quadrature sum into three
one-dimensional sums for axis-aligned filaments, and accumulates tilted ones
in place; neither builds or sorts a tuple vector. The points and weights are
unchanged, to rounding.

Measured on one thread, before (`ded733d9d6`) and after (the #559 change on
that commit), on one shared Linux 7.0 host (Intel Xeon Platinum 8488C, 16
CPUs, load average 25–80), release build. Projection alone: CPU time of
`grid::project_all`, three alternating runs each, from a temporary probe that
is not in the repository. 2000 filaments of `benches/support.rs`'s cloud,
default grid spacing, near-field radius and order:

| filaments | before | after | peak RSS growth, before → after |
|---|---|---|---|
| axis-aligned | 1.16–1.21 s | 0.009–0.010 s | 17 → 13 MB |
| tilted (the same draws in general position) | 1.12–1.25 s | 0.075–0.080 s | 21 → 14 MB |
| tilted, plus 20 diagonals up to 38 grid cells long | 1.53–1.62 s | 0.088–0.101 s | 27 → 15 MB |

The whole set-up of the axis-aligned cloud, `RAYON_NUM_THREADS=1 cargo bench
-p fasterhenry --bench pfft -- pfft_setup` (criterion's estimate):

| filaments | before | after |
|---|---|---|
| 1000 | 2.51 s | 1.60 s |
| 2000 | 4.68 s | 3.72 s |
| 5000 | 16.47 s | 13.21 s |

An earlier one-thread measurement of this profile (commit `d4f0b0f54575`,
rustc 1.99.0, on a shared host at a load average of 61–67) ran 48–70 %
longer per size than the 2026-12-26 profiles with wider spreads, and ranked
the same two stages first with shares within 4 percentage points of theirs.

#### Projection and spread tables in parallel (#592)

The profiles above predate #592, which builds the projection/spread tables
on all Rayon workers. Each filament fills its own rows of the projection
table. The grid points are then cut into one contiguous range per worker, and
each worker collects the entries of its range in filament order, so the
tables are bit-identical to the serial ones at any thread count.

Measured 2027-01-02 at commit `45d6b3eeec0b` with rustc and cargo 1.101.0 in
release mode, by the same command, `tools/solve-stage-profile-job.sh` job and
selection as above: three repeats per cell, showing the stage's time in the
repeat with the median wall time (min–max over the three). One job
(`rs-20270102T054840Z-45d6b3ee`) on an AWS EC2 `m6i.4xlarge` (Intel Xeon
Platinum 8375C, 16 vCPUs on 8 cores, 61 GiB RAM), Linux 7.0.0, under no CPU
quota; load average 0.57 when the profile began.

```sh
cargo test --locked --release -p fasterhenry --lib -- --ignored --nocapture solve_stage_profile
```

Tables stage, in seconds:

| filaments | threads | 2026-12-26, `m6i.4xlarge` | 2026-12-29, `m7i.4xlarge` | after #592, `m6i.4xlarge` | % of wall, after |
|---|---|---|---|---|---|
| 9 800 | 1 | 0.062 | 0.058 | 0.060 (0.058–0.060) | 1.3 |
| 9 800 | 16 | 0.050 | 0.067 | 0.013 (0.011–0.013) | 1.8 |
| 19 880 | 1 | 0.137 | 0.130 | 0.131 (0.131–0.132) | 1.4 |
| 19 880 | 16 | 0.147 | 0.140 | 0.018 (0.018–0.018) | 1.1 |
| 29 928 | 1 | 0.215 | 0.197 | 0.200 (0.198–0.200) | 1.4 |
| 29 928 | 16 | 0.204 | 0.211 | 0.032 (0.026–0.032) | 1.4 |

**The host class differs from the 2026-12-29 profiles** and matches the
2026-12-26 ones. The stage was serial in both, though its code changed between
them: commit `749119d` dropped two grid-sized buffers. On 16 threads it is
now 3.8–8.2× faster than on 2026-12-26 and 5.2–7.8× faster than on
2026-12-29. On one thread it costs about what it did. Against its own
one-thread time, 16 threads are 4.6–7.3× faster. Wall times were 4.50, 9.35
and 14.20 s on one thread and 0.73, 1.55 and 2.24 s on 16. Only the Tables
row is recorded here; the other rows of the full profiles above are not
updated. The impedances printed are identical to those [above](#impedance),
digit for digit.

#### Paired complex products (#565)

The 2026-12-26 profiles predate #565 (merged 2026-12-29), which made each complex product of the AC
solve one paired convolution per active direction component (instead of the
two real products' 2, 2 or 4 passes for 1, 2 or 3 components), walk the near
field and projection tables once for both parts, keep the grid and FFT buffers
in one workspace per solve, and tile the plane transpose. The measurements
below were taken then, before the profiles above.

`cargo bench -p fasterhenry --bench pfft_product` times one steady-state
product, set-up excluded: 3 warm-up rounds, 21 repeats, the variants by turns.
Measured before (`a2f60cb`, the same harness without the paired row) and after
(`4584067`), two alternating rounds each, on one shared Linux 7.0 host (AMD
Ryzen AI Max+ 395, 32 CPUs, load average 12–25, not pinned), rustc 1.100.1,
default pFFT parameters. Each cell is the two rounds' median, in milliseconds.

| workload (grid → FFT) | threads | two real `apply`, before | paired, after | real `apply`, before → after |
|---|---|---|---|---|
| meander, 9800 (288×287×8 → 576×576×15) | 1 | 176, 189 | 118, 123 | 88, 95 → 86, 93 |
| meander, 9800 | 8 | 150, 112 | 86, 90 | 91, 86 → 96, 89 |
| meander, 29 928 (497×497×8 → 1000×1000×15) | 1 | 601, 599 | 400, 391 | 303, 299 → 299, 283 |
| meander, 29 928 | 8 | 418, 411 | 266, 266 | 212, 209 → 225, 224 |
| 3-D cloud, 10 000 (51³ → 108³) | 1 | 80, 67 | 43, 49 | 40, 33 → 34, 41 |
| 3-D cloud, 10 000 | 8 | 83, 84 (lower quartile 24, 22) | 12, 12 (lower quartile 10, 11) | 8, 9 → 13, 9 |

**Variability.** One-thread quartiles lie within a few per cent of the median,
though whole rounds differ by up to 20 % (the cloud). The eight-thread times
on this busy host are often bimodal: a 70–85 ms mode appears in every variant
of the cloud, before and after, so its medians there say little; the fastest
repeats were 13.8 ms before (both rounds) and 9.0 and 9.1 ms paired.

**The real-only path.** Its eight-thread row above is timed between the other
variants, whose allocations differ before and after. With
`FASTERHENRY_PRODUCT_REAL_ONLY=1`, which runs the same call sequence on both
sides, three alternating rounds gave 218, 214, 202 ms before and 201, 204, 205
ms after at 29 928 filaments, and 71, 75, 76 against 74, 70, 65 ms at 9800.

**Memory.** At `4584067`, fresh workspaces for the three workloads used 151,
454 and 38 MB on one thread and 152, 456 and 40 MB on eight. Plane transposes
now borrow the padded column buffer during both plane passes, and each
component's potentials overwrite its sources. The sweep uses
`PfftOperator::workspace_bytes()` for each fresh workspace on its Rayon pool.
A reused workspace retains each buffer's largest capacity until dropped.
The harness counted these allocations of 64 KiB or more per complex product:

| workload, one thread | two real `apply`, before | paired, after (warmed up) |
|---|---|---|
| meander, 9800 | 22, 282 MB | 1, 0.2 MB |
| meander, 29 928 | 22, 847 MB | 1, 0.5 MB |
| 3-D cloud, 10 000 | 38, 135 MB | 1, 0.2 MB |

The one remaining allocation is the returned branch vector. At eight threads
the count before was 370–1240 (per-job transpose buffers); after, it is still
one. Page faults were not measured.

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
