# Work Log Archive — 2026-10

Sections moved byte-for-byte from [WORK_LOG.md](../WORK_LOG.md) by `loom-daemon work-docs archive`.

### 2026-10-31

- **PR #227**: chore(loom): resync installed Loom to v0.19.1236

### 2026-10-26

- **PR #225**: chore(loom): resync installed Loom to v0.19.1227

### 2026-10-25

- **PR #223**: chore(loom): resync installed Loom to v0.19.1225

### 2026-10-23

- **PR #217**: chore(loom): resync installed Loom to v0.19.1209

### 2026-10-22

- **PR #215**: chore(loom): resync installed Loom to v0.19.1205

### 2026-10-21

- **PR #211**: Bump Repo Skills 0.24.3 -> 0.24.7
- **PR #209**: chore(loom): resync installed Loom to v0.19.1201
- **PR #161**: feat: accept fractional .freq ndec, plus compat sweep edge cases
- **Issue #154** (closed): Deck reader: accept fractional .freq ndec (documented), plus compat sweep edge cases

### 2026-10-20

- **PR #189**: feat(tools): add isolated FastHenry oracle workflow and runner
- **PR #204**: chore(loom): resync installed Loom to v0.19.1194
- **PR #202**: chore(loom): resync installed Loom to v0.19.1193

### 2026-10-17

- **PR #200**: chore(loom): resync installed Loom to v0.19.1182

### 2026-10-16

- **PR #194**: Bump Repo Skills 0.24.1 -> 0.24.3
- **PR #178**: fix(cli): reject output destinations that alias the input or each other
- **PR #164**: Deck reader: case-insensitive node names and .equiv pseudonyms
- **Issue #175** (closed): CLI: reject output destinations that alias the input or each other
- **Issue #156** (closed): Deck reader: case-insensitive node names and .equiv pseudonyms (documented)

### 2026-10-15

- **PR #179**: fix(cli): normalize SPICE subckt names derived from file names
- **PR #162**: feat: support segwid1/segwid2 meshed planes (#155)
- **Issue #176** (closed): SPICE export: normalize filename-derived subcircuit names into one safe token
- **Issue #155** (closed): Deck reader: support segwid1/segwid2 meshed planes (documented)
- **PR #188**: docs: record documented vs hypothesised plane node placement in compat table
- **PR #184**: Bump Repo Skills 0.19.5 -> 0.24.1
- **PR #177**: fix(cli): propagate final buffered MAT output failures
- **Issue #174** (closed): CLI: propagate final buffered MAT output failures
- **Issue #158** (closed): Investigate: FastHenry nonuniform-plane node placement vs our cell-centre model

### 2026-10-14

- **PR #169**: docs: align benchmark speed summary with table (1k serpentine within noise)
- **PR #153**: Compat: FastHenry .units spellings, missing .units, and repeated .units
- **PR #152**: Compat: clamp a contact cell at or above the rectangle width to 0.99x width
- **PR #151**: Compat: file=NONE plane with no initial grid is a single root cell
- **Issue #167** (closed): benchmarks.md summary contradicts its own 1,000-filament row
- **Issue #145** (closed): Compat: clamp a contact cell at or above the rectangle width to 0.99x width
- **Issue #144** (closed): Compat: FastHenry .units spellings, missing .units, and repeated .units
- **Issue #143** (closed): Compat: a ground plane with file=NONE and no initial grid is a single root cell
- **Issue #48** (closed): README: embed the fleet burndown chart (one line)

### 2026-10-13

- **PR #170**: Forbid unsafe code in fasterhenry-cli; CI guard for crate roots
- **PR #159**: docs: repo hygiene pass 2026-10-05
- **Issue #168** (closed): Add #![forbid(unsafe_code)] to the fasterhenry-cli crate

### 2026-10-12

- **Issue #181** (closed): Guard decision review: keep main-checkout worktree confinement flagged
- **Issue #180** (closed): Guard decision review: keep unresolved-variable worktree confinement flagged

### 2026-10-11

- **Issue #173** (closed): Guard review: keep gh-api-rawfield-body-literal-at protection

### 2026-10-06

- **Issue #157** (closed): Compat: approximate a diagonal contact trace by refining its bounding box

### 2026-10-06

- **PR #163**: Compat: approximate diagonal contact trace by padded bounding box (#157)

### 2026-10-05

- **Issue #146** (closed): Deck reader: support relx/rely/relz on ground planes (documented offset)
- **Issue #142** (closed): Compat: default an unspecified conductivity to copper (5.8e7 S/m), with a warning
- **Issue #141** (closed): Deck reader: accept whitespace around '=' on N, E and .default lines
- **Issue #136** (closed): Align parse warning ordering with reporting API documentation
- **Issue #134** (closed): Deck reader: a contact rect ending on the plane edge up to float rounding fails assembly with a zero-length segment on line 0
- **Issue #105** (closed): Deck reader: a hole whose xy lies entirely outside the plane's footprint is a silent no-op
- **Issue #35** (closed): Enable required status checks on main (a stale-green merge landed a failing change that needed a hotfix)

### 2026-10-05

- **PR #149**: Deck reader: support relx/rely/relz on ground planes (documented offset)
- **PR #147**: tools: FastHenry head-to-head script + example-corpus results (#74)
- **PR #148**: Compat: default an unspecified conductivity to copper (5.8e7 S/m), with a warning
- **PR #150**: Deck reader: accept whitespace around '=' on N, E and .default lines
- **PR #140**: docs: note that merges into main are CI-gated (#35)
- **PR #139**: fix: restore main build — tag contact touch warnings with clause order
- **PR #138**: Return parse warnings in source-clause order
- **PR #137**: fix: contacts touching the plane edge no longer fail assembly (#134)
- **PR #135**: feat(inp): warn when a hole or contact rect lies wholly off its plane

