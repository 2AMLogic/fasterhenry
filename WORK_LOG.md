# Work Log

Chronological record of completed work in this repository, maintained by the Guide role.

<!-- Maintained automatically by the Guide triage agent. Manual edits are fine but may be overwritten. -->

## Archives

- [2026-11](work_log/WORK_LOG_2026-11.md)
- [2026-10](work_log/WORK_LOG_2026-10.md)
- [2026-09](work_log/WORK_LOG_2026-09.md)

## Entries

### 2027-01-01

- **PR #589**: feat: accept aluminum and tungsten in the conductivity model
- **Issue #477** (closed): Source aluminum and tungsten transport parameters and built-in temperature coefficients

### 2026-12-31

- **PR #587**: docs: refresh the roadmap with shipped features and open waits
- **Issue #586** (closed): Refresh docs/ROADMAP.md: status line from 2026-12-05 and Next list holds merged work

### 2026-12-30

- **PR #585**: Remove redundant solver assembly from the pFFT product benchmark
- **PR #583**: Export broadband SPICE circuits with the iterative solver
- **PR #582**: docs: re-measure the six iterative stage profiles
- **Issue #581** (closed): Remove redundant solver assembly from the pFFT product benchmark
- **Issue #574** (closed): Write a broadband SPICE circuit for problems too large for the dense path
- **Issue #573** (closed): Re-measure the iterative solver's six stage profiles after the pFFT speed-ups

### 2026-12-29

- **PR #580**: docs: re-measure the dense-vs-iterative scaling table (part of #573)
- **PR #579**: Build a passive broadband circuit from the matrix-free system (#576)
- **PR #578**: chore(loom): resync installed Loom to v0.20.203
- **PR #577**: test: validate coupled impedance and Touchstone against PyPEEC
- **PR #571**: Accelerate pFFT products with paired convolutions and a reusable workspace (#565)
- **PR #568**: perf: separable rank-1 SIMD contraction for pFFT near-field precorrection
- **PR #563**: perf(pfft): much cheaper grid projection (#559)
- **PR #561**: Add Touchstone (.sNp) S-parameter export to fasterhenry-cli
- **PR #432**: refactor: find an equipotential's node by scanning its own live cells
- **PR #562**: chore(loom): resync installed Loom to v0.20.200
- **Issue #576** (closed): Build a passive broadband circuit from the matrix-free system (library)
- **Issue #575** (closed): Validate two-port coupled-conductor mutual impedance and AC proximity sweeps differentially against PyPEEC
- **Issue #565** (closed): Accelerate pFFT operator products via paired real/imaginary 3-D convolutions, reusable FFT workspaces, and cache-tiled plane transposes
- **Issue #566** (closed): Accelerate pFFT near-field grid precorrection via 3-stage separable rank-1 SIMD tensor contraction
- **Issue #559** (closed): Accelerate pFFT grid projection by separating axis-aligned integrals and eliminating per-filament sort allocations
- **Issue #560** (closed): Add Touchstone (.sNp) frequency-sweep export (--touchstone / --touchstone-z0) to fasterhenry-cli
- **Issue #428** (closed): Reuse built plane nodes for named equipotential lookups

### 2026-12-28

- **PR #558**: chore(loom): resync installed Loom to v0.20.199
- **PR #557**: chore(loom): resync installed Loom to v0.20.196
- **PR #556**: ci(tools): share one PyPEEC venv installer across the Linux CI jobs
- **Issue #555** (closed): Share the PyPEEC venv preparation script across Linux CI jobs

### 2026-12-27

- **PR #554**: refactor(tools): share the AC testbench between both ngspice gates
- **PR #553**: Remove the unused init message and wallMs timing plumbing from the workbench worker
- **Issue #551** (closed): Share the AC testbench code in both ngspice validation gates
- **Issue #549** (closed): Remove the unused init message and wallMs timing plumbing from the workbench worker
- **PR #550**: Bump Repo Skills 0.29.29 -> 0.31.2

### 2026-12-26

- **PR #546**: chore(loom): resync installed Loom to v0.20.187
- **PR #544**: fix: .equiv joins defined nodes without moving them
- **PR #545**: docs: publish the paired one-thread and all-thread solve profile (#527)
- **PR #543**: perf(pfft): build the spread table in the offsets array itself
- **PR #535**: Profile where the pFFT + GMRES solve spends its time (one thread)
- **PR #540**: chore(loom): resync installed Loom to v0.20.186
- **Issue #541** (closed): .equiv on distinct-coordinate nodes relocates segment 3D endpoints onto the canonical node, skewing conductor geometry
- **Issue #527** (closed): Measure where the pFFT + GMRES solve spends its time at 10 000 to 30 000 filaments
- **Issue #542** (closed): Remove two temporary arrays when building the pFFT spread table

### 2026-12-25

- **PR #539**: chore(loom): resync installed Loom to v0.20.184
- **PR #537**: feat: broadband SPICE subcircuit from the modal reduction, valid over a stated band (#525)
- **PR #536**: refactor(wasm): collapse the payload's TimingMs to total_ms
- **Issue #525** (closed): Export a broadband SPICE subcircuit from the modal reduction, valid over a stated band
- **Issue #530** (closed): Collapse the WASM payload's TimingMs to total_ms: four of its five fields are never read
- **PR #532**: chore(site): remove orphaned assets/favicon.svg left behind by the icon swap
- **PR #531**: feat: support named ground planes in JSON problems
- **Issue #529** (closed): Remove orphaned site/assets/favicon.svg left behind by the icon swap
- **Issue #526** (closed): Let a JSON problem declare ground planes, so planes and conductivity models can be combined

### 2026-12-24

- **PR #523**: chore: release 0.2.1
- **PR #522**: chore(loom): resync installed Loom to v0.20.176

### 2026-12-22

- **PR #520**: chore(loom): resync installed Loom to v0.20.165
- **PR #512**: Bump Repo Skills 0.29.20 -> 0.29.29
- **PR #519**: chore(loom): resync installed Loom to v0.20.164

### 2026-12-21

- **PR #517**: refactor: share assembled solver dispatch between CLI and workbench
- **PR #515**: refactor: move inp.rs inline test module into inp/tests.rs
- **Issue #516** (closed): Share the assembled solver dispatch between the CLI and workbench
- **Issue #208** (closed): Split inp.rs: move 5k-line inline test module into a child file
- **PR #513**: refactor: extract ground-plane grammar from inp.rs into child module
- **Issue #171** (closed): Refactor: split the 8.5k-line fasterhenry-cli/src/inp.rs into an inp/ module directory
- **PR #510**: perf: reduce the dense internal-loop pencil once for multi-frequency sweeps
- **Issue #509** (closed): Accelerate multi-frequency dense PEEC sweeps via real generalized modal reduction of (R_ee, L_ee)

### 2026-12-16

- **PR #506**: refactor: share one currents JSON formatter between CLI and workbench
- **Issue #505** (closed): Share the currents JSON formatter between the CLI and workbench
- **PR #504**: Bump Repo Skills 0.27.8 -> 0.29.20
- **PR #503**: chore(loom): resync installed Loom to v0.20.144
- **PR #499**: chore(loom): resync installed Loom to v0.20.136

### 2026-12-15

- **PR #501**: feat(cli): add --excitation for multi-port current phasors with --currents
- **Issue #500** (closed): cli: Support custom multi-port current excitation phasors for --currents

### 2026-12-13

- **PR #497**: chore(loom): resync installed Loom to v0.20.125

### 2026-12-09

- **PR #495**: refactor(site): draw the hero figure from the Gallery spiral entry
- **Issue #303** (closed): fasterhenry.org redesign: tables that fit, readable pages, a real landing page
- **Issue #317** (closed): Remove site/gen_hero.py: duplicates tools/gallery_figures.py for the spiral deck
- **PR #493**: feat(site,wasm): add 3-D WASM PEEC workbench, #311 landing page, and v0.2.0 metadata
- **Issue #311** (closed): site: landing page that says what it does, with proof figures, an example and a Get started page

### 2026-12-08

- **PR #491**: chore(loom): resync installed Loom to v0.20.112
- **PR #490**: chore(loom): resync installed Loom to v0.20.108

### 2026-12-07

- **PR #489**: ci: optimize test profile and split ubuntu validation into parallel job
- **PR #488**: chore(loom): resync installed Loom to v0.20.103
- **PR #486**: chore(loom): resync installed Loom to v0.20.101
- **Issue #295** (closed): Conductivity models: temperature coefficient and nanoscale size effects (Fuchs–Sondheimer, Mayadas–Shatzkes)

### 2026-12-06

- **PR #484**: docs: record the shipped conductivity model and #295's reopen in the roadmap
- **Issue #482** (closed): Update the roadmap to reflect the conductivity model shipped in #481
- **PR #481**: feat: add an opt-in temperature and size-effect conductivity model
- **PR #480**: fix: link validation Reproduce note to the benchmark accuracy section
- **Issue #478** (closed): Link the validation page to the FastHenry measurement instead of duplicating runner instructions
- **Issue #166** (closed): Champion merges blocked: branch-protection read returns 403 (Resource not accessible by integration)
- **Issue #243** (closed): fasterhenry.org: public demo site (landing, gallery, benchmarks, validation, FastHenry compat) on Cloudflare Pages

### 2026-12-05

- **PR #475**: docs: refresh ROADMAP status, shipped items and held-work waits
- **Issue #473** (closed): Refresh docs/ROADMAP.md: its four "Now" items have all merged and its status line is three weeks old
- **PR #471**: chore(loom): resync installed Loom to v0.20.92
- **PR #470**: Bump Repo Skills 0.27.4 -> 0.27.8

### 2026-12-04

- **PR #468**: chore(loom): resync installed Loom to v0.20.87
- **PR #464**: Bump Repo Skills 0.27.3 -> 0.27.4

### 2026-12-03

- **Issue #442** (closed): Use one scale-safe centreline length for segments and filaments
- **PR #445**: fix: use the scaled norm for segment length
- **Issue #455** (closed): Build (ee, ep, pp) congruence blocks directly in solve.rs and drop intermediate r_mesh/l_mesh copies
- **PR #457**: perf: build congruence blocks in place without full mesh matrices
- **Issue #435** (closed): Remove redundant SegmentGrid and Discretization::resolve allocation in solve.rs
- **PR #441**: refactor: drop SegmentGrid and the per-call grid vector in discretization
- **Issue #449** (closed): Share one column-wise GMRES helper and generic apply_dc in iterative.rs
- **PR #451**: refactor: dedupe the column-wise GMRES solve in iterative.rs and generalize apply_dc
- **Issue #448** (closed): Keep pFFT Projection entries in 3-D grid coordinates and remove Grid::point / near::points
- **PR #452**: refactor(pfft): keep projection entries in 3-D grid coordinates

### 2026-12-02

- **Issue #446** (closed): Reuse the resolved coupling table for dense assembly warnings and the filament mask
- **PR #447**: perf: reuse the resolved coupling table in dense assembly
- **Issue #438** (closed): Filter orthogonal pairs in near_pairs and remove redundant partner/box passes in pfft/near.rs
- **PR #444**: refactor(pfft): filter orthogonal near pairs and reuse partner boxes
- **Issue #436** (closed): Deduplicate symmetric partial-inductance matrix builders and drop intermediate Vec<Vec<_>> in batch.rs
- **PR #443**: refactor(inductance): share in-place symmetric matrix builder
- **Issue #437** (closed): Reuse mesh connectivity when assigning current-output conductor IDs
- **PR #440**: perf: reuse mesh components for current-output conductor IDs
- **Issue #430** (closed): Remove redundant .equiv compaction and O(N) live_position scan in inp.rs
- **PR #433**: refactor(inp): drop the .equiv compaction table and live_position scan
- **Issue #431** (closed): Skip group resolution for all-pairs coupling validation and warnings
- **PR #434**: perf: skip group resolution for all-pairs coupling checks
- **Issue #426** (closed): Remove the empty support benchmark target from Cargo discovery
- **PR #427**: chore: disable bench auto-discovery in the fasterhenry package
- **Issue #424** (closed): Share scaling model-memory and meander-count helpers between benches/scaling.rs and tests/perf_smoke.rs
- **PR #425**: refactor: share meander counts and memory model via support.rs
- **PR #417**: chore(site): remove dead source-header/doc_page pipeline and leftover shims
- **Issue #416** (closed): Remove dead <!-- source: --> / doc_page() pipeline and leftover shims in site/
- **PR #413**: Bump Repo Skills 0.26.1 -> 0.27.3

### 2026-11-29

- **PR #409**: chore(loom): resync installed Loom to v0.20.59

### 2026-11-28

- **PR #407**: chore: resync installed Loom surfaces

### 2026-11-24

- **PR #404**: refactor: remove ten never-called public accessors from the library API
- **Issue #359** (closed): Remove ten never-called public accessors from the fasterhenry library API

### 2026-11-22

- **PR #402**: refactor: share the currents() solve envelope between MeshSystem and IterativeSystem
- **Issue #401** (closed): Share the currents() envelope between MeshSystem and IterativeSystem

### 2026-11-19

- **Issue #340** (closed): Shared blocks, material schema, structure file and two interchange formats: proposals touching fasterhenry

### 2026-11-17

- **PR #393**: chore(loom): resync installed Loom to v0.19.1306

### 2026-11-16

- **PR #389**: chore(loom): resync installed Loom to v0.19.1302

### 2026-11-15

- **PR #385**: ci: run gate-assertion self-test in the rust job
- **Issue #373** (closed): ci: run tools/test_assert_gate_ran.sh in CI so the gate assertion's own fail-closed path is exercised
- **PR #386**: test: probe every documented discretization payload for unknown-key rejection
- **Issue #381** (closed): Three of the five new deny_unknown_fields attributes have no committed regression test
- **PR #384**: refactor(pfft): share the cloud draw sequence from published src
- **Issue #372** (closed): Nothing verifies src/pfft/near.rs::profile::cloud still agrees with support::cloud — share the draw sequence instead of checking it
- **PR #382**: refactor: read contact_rect_values' centre and widths via equiv_rect_values
- **Issue #377** (closed): Deduplicate the .inp rectangle readers: contact_rect_values copies equiv_rect_values instead of calling it
- **PR #380**: fix: deny unknown JSON keys in ports and discretization payloads
- **Issue #365** (closed): Finish the deny_unknown_fields pass: Port and the four discretization payload structs still accept typos

### 2026-11-14

- **PR #379**: test: pin the CLI README's pasted --help block to the rendered long help
- **Issue #356** (closed): Pin fasterhenry-cli/README.md's pasted --help block to real output, or stop pasting it
- **PR #378**: docs: make the changelog's docs/ link absolute, and guard it in CI
- **Issue #358** (closed): CHANGELOG.md's relative docs/ link breaks in the published crate tarballs
- **PR #376**: docs: attribute the 1.3e-8 refinement figure to the arm that produced it
- **Issue #366** (closed): docs: two mislabelled figures in the high-frequency refinement section (#353 follow-up)
- **PR #375**: refactor(cli): share the port/frequency guard preamble between both run paths
- **Issue #368** (closed): Share the sweep preamble between run_reporting_with and run_with_currents: 13 byte-identical lines, one copy untested
- **PR #371**: test(validation): declare each PyPEEC reference's geometry and check it
- **Issue #369** (closed): Deduplicate the PyPEEC validation fixtures: every gated geometry is defined twice, in two languages, unchecked
- **PR #370**: refactor(bench): share the pFFT random-filament generator from benches/support.rs
- **Issue #364** (closed): Deduplicate the pFFT random-filament generator: three verbatim copies of cloud/random_set
- **PR #367**: ci: assert every validation gate ran through one helper, drop the SKIPPED greps
- **Issue #362** (closed): Collapse the five hand-rolled gate-ran assertions in ci.yml and drop the two SKIPPED greps the marker counts subsume
- **PR #361**: docs: add runnable dense and iterative examples under fasterhenry/examples/
- **Issue #352** (closed): Add runnable library examples under fasterhenry/examples/
- **PR #360**: docs: document the JSON problem input format
- **Issue #351** (closed): Document the JSON problem input format (docs/input-format.md)
- **PR #363**: test(validation): bound the engine's own refinement error at 1 THz
- **Issue #353** (closed): High-frequency refinement study: how far does Z move with filament refinement at 1 THz?
- **PR #357**: refactor(solve): share the sweep tail and R+jωL conversion across both paths
- **Issue #354** (closed): Share one sweep() tail and one R+jωL helper between solve.rs and iterative.rs
- **PR #355**: docs: record the --currents output in the changelog and both READMEs
- **Issue #350** (closed): Record the --currents output (#294) in CHANGELOG.md and the README
- **PR #349**: docs: roadmap as of 2026-11-13

### 2026-11-13

- **PR #343**: build: run cargo fmt/clippy/test from the package.json check scripts
- **Issue #342** (closed): Wire package.json check:ci/test/lint to cargo: the stubs exit 0 without checking anything
- **PR #348**: refactor(site): share one copy of the inline markdown helpers
- **Issue #347** (closed): Consolidate duplicate markdown helpers in site/ (inline, table cells, slug, issue links) and remove dead note_html
- **PR #346**: refactor(tests): share the serpentine, meander, spiral and coupled fixtures
- **Issue #344** (closed): Deduplicate hand-copied test and bench fixtures in fasterhenry (serpentine, meander, spiral, coupled structure)

### 2026-11-12

- **PR #338**: chore(loom): resync installed Loom to v0.19.1294
- **PR #336**: fix: iterate bar axes directly in separation() to satisfy needless_range_loop
- **Issue #335** (closed): CI red on main toolchain: clippy::needless_range_loop in inductance/neumann.rs:112-114
- **PR #333**: Bump Repo Skills 0.25.10 -> 0.26.1

### 2026-11-11

- **PR #328**: feat(site): shared inline chart module that follows the page theme
- **Issue #307** (closed): site: theme-aware charts from one shared chart module
- **PR #329**: chore(loom): resync installed Loom to v0.19.1287
- **PR #323**: feat(site): contents list, Next links, source footer and full 404 page list
- **Issue #310** (closed): site: on-page contents for long pages and next-page links
- **PR #327**: test: update benchmark page fixture for Accuracy and Per-thread sections
- **PR #322**: feat(site): rebuild FastHenry users page as quick answer, tally and entry lists
- **Issue #325** (closed): tools/test_gallery_figures.py: BenchmarkPageTests fails on main with KeyError 'Accuracy'
- **Issue #306** (closed): site: rebuild the FastHenry users page as migration answer, support summary and reference
- **PR #324**: feat(site): gallery card grid with geometry sketches and computed results
- **PR #320**: feat(site): validation page opens with a build-time summary table and section allowlist
- **Issue #312** (closed): site: gallery as a curated card grid with human titles and geometry sketches
- **Issue #308** (closed): site: Validation page leads with a 'what was checked' summary, not the CI runbook
- **PR #319**: feat(site): datasheet visual system, new header and footer, one H1 per page
- **PR #316**: docs: drop direction word from Speed caveat's scaling reference
- **PR #314**: feat(site): size tables to content and add a two-width layout
- **PR #313**: feat(site): reorder Benchmarks page, add accuracy table, fix chart layout
- **Issue #305** (closed): site: visual system — tokens, header and nav, type scale, one H1 per page (redesign phase 1)
- **Issue #315** (closed): docs/benchmarks.md Speed caveat says scaling section is 'below'; site now shows it above
- **Issue #309** (closed): site: Benchmarks page — takeaway and scaling chart first, add the missing Accuracy table
- **Issue #304** (closed): site: tables that fit their content, and a two-width layout (redesign phase 1)

### 2026-11-10

- **PR #301**: test(site): Playwright browser tests for fasterhenry.org, plus the two defects they found
- **PR #300**: ci(site): fail the deploy when Cloudflare secrets are missing; allow manual runs
- **PR #293**: chore(loom): resync installed Loom to v0.19.1283
- **PR #296**: feat: expose per-filament currents, current density and power
- **Issue #294** (closed): Output per-filament current density and dissipated power, with a power-balance check

### 2026-11-08

- **PR #289**: fix: render whole-paragraph italic note on benchmarks page
- **Issue #285** (closed): site: benchmarks page shows literal underscores around the 'Not yet regenerated' notice
- **PR #284**: feat(site): add Gallery and Benchmarks pages generated from committed decks and docs
- **PR #283**: feat(site): render validation and FastHenry-users pages from docs markdown
- **PR #280**: feat(site): add static fasterhenry.org site, spiral hero figure and Pages deploy
- **PR #262**: release: 0.2.0
- **Issue #245** (closed): fasterhenry.org: gallery and benchmarks pages
- **Issue #246** (closed): fasterhenry.org: validation and FastHenry-users pages
- **Issue #244** (closed): fasterhenry.org: site skeleton, landing, About and Cloudflare Pages deploy pipeline

### 2026-11-07

- **PR #279**: chore(loom): resync installed Loom to v0.19.1275
- **PR #277**: chore(loom): resync installed Loom to v0.19.1273
- **PR #274**: Bump Repo Skills 0.25.1 -> 0.25.10
- **PR #273**: chore(loom): resync installed Loom to v0.19.1272

### 2026-11-06

- **PR #271**: chore(loom): resync installed Loom to v0.19.1270
- **PR #268**: ci: check the SPICE export in ngspice against the JSON impedance
- **Issue #267** (closed): CI: check the SPICE export in ngspice against the JSON impedance (1- and 2-port)
- **PR #264**: fix(ci): build FastHenry with gnu89 and print a source-free failure summary
- **Issue #263** (closed): Oracle workflow: FastHenry build fails on the runner's compiler, and the failure path prints source excerpts to the public log

### 2026-11-05

- **PR #260**: chore(loom): resync installed Loom to v0.19.1264
- **PR #258**: chore(loom): resync installed Loom to v0.19.1263

### 2026-11-04

- **PR #256**: chore(loom): resync installed Loom to v0.19.1259

### 2026-11-02

- **PR #253**: chore(loom): resync installed Loom to v0.19.1254

