# Work Log Archive — 2026-10

Sections moved byte-for-byte from [WORK_LOG.md](../WORK_LOG.md) by `loom-daemon work-docs archive`.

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

