# Work Plan

Prioritized roadmap of upcoming work, maintained by the Guide role.

<!-- Maintained automatically by the Guide triage agent. Manual edits are fine but may be overwritten. -->

Released: **0.1.0** and **0.1.1** on crates.io (2026-09-27). Current milestone:
**0.2.0 — drop-in FastHenry replacement** (epic #76). The deck reader, drop-in
CLI mode, compat mode and the `cargo-deny` license gate have merged, and the
0.2.0 release PR (#262) has merged — but there is no `v0.2.0` tag and crates.io
still lists 0.1.1, so **0.2.0 is not published**. The epic's one open child is
the operator-run real-deck corpus comparison (#74).

Everything between the markers below is generated from current label state on
each Guide tick; edits there are overwritten. For *why* an item is held and what
it is waiting on, see the "Blocked and waiting" table in
[`docs/ROADMAP.md`](docs/ROADMAP.md) — that file is the hand-maintained
direction behind this queue, and it is where operator-owned items are explained.

<!-- guide:plan-body:start -->
_Generated: 2026-12-10T02:41:52Z (snapshot; compare against live labels)_
## Operator Attention: Merge-Risk-Hold Pileup

Judge-approved PRs under a hold (`loom:blocked` or `loom:operator`) — a human merge decision, or the prerequisite shown, is missing.

_None._

## Very Important

`loom:very-important` (one counts per workspace); every stage takes these first.

_None._

## Important

`loom:important`; taken before unlabelled work.

_None._

## Ready

Human-approved issues (`loom:issue`) ready for implementation — excluding held (`loom:blocked`/`loom:operator`/`loom:frozen`), `loom:building`, and issues with an open linked PR (native admission `OPEN_PR`; listed under Issues with Open PRs).

_None._

## Issues with Open PRs (Not Dispatchable)

`loom:issue` issues an open linked PR already holds — native admission would refuse them (`OPEN_PR`); listed with the PR and its stage, not counted above.

_None._

## In Progress

Issues currently being built (`loom:building`).

- **#428**: Reuse built plane nodes for named equipotential lookups

## PRs Awaiting Review

PRs waiting on Judge (`loom:review-requested`).

- **#432**: refactor: find an equipotential's node by scanning its own live cells *(held)*

## Approved (Awaiting Merge)

PRs that passed review (`loom:pr`); unmarked PRs are queued for Champion auto-merge, PRs marked `*(held …)*` are not (the hold decides).

_None._

## Proposed

Issues carrying `loom:curated`.

_None._

## Proposed (Architect / Hermit)

- **#171**: Refactor: split the 8.5k-line fasterhenry-cli/src/inp.rs into an inp/ module directory *(architect)* *(held)*
- **#208**: Split inp.rs: move 5k-line inline test module into a child file *(hermit)* *(held)*

## Epics

- **#76**: Epic: 0.2.0 — drop-in FastHenry replacement (deck compatibility, drop-in CLI, license gate)

## Backlog Balance

| Bucket | Count |
|------|-------|
| Operator merge-risk holds | 0 |
| Very important | 0 |
| Important | 0 |
| Ready (`loom:issue`, net of holds/building/open-linked-PRs) | 0 |
| In Progress (`loom:building`) | 1 |
| Held, no other bucket | 6 |
| PRs awaiting review | 1 |
| Approved PRs awaiting merge | 0 |
| Curated | 0 |
| Architect / Hermit proposals | 2 |
| Active epics | 1 |
<!-- guide:plan-body:end -->
