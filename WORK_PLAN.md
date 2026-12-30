# Work Plan

Backlog snapshot maintained by the Guide role.

<!-- Maintained automatically by the Guide triage agent. Manual edits are fine but may be overwritten. -->

[Version **0.2.0** was released on 2026-12-09](https://github.com/2AMLogic/fasterhenry/releases/tag/v0.2.0).
The deck reader, drop-in CLI mode, compat mode and `cargo-deny` license gate
have merged. The drop-in replacement epic (#76) still has one open child,
the operator-run real-deck corpus comparison (#74).

Everything between the markers below is generated from current label state on
each Guide tick; edits there are overwritten. For *why* an item is held and what
it is waiting on, see the "Blocked and waiting" table in
[`docs/ROADMAP.md`](docs/ROADMAP.md) — that file is the hand-maintained
direction behind this queue, and it is where operator-owned items are explained.

<!-- guide:plan-body:start -->
_Generated: 2026-12-30T03:57:03Z (snapshot; compare against live labels)_
## Operator Attention: Merge-Risk-Hold Pileup

Judge-approved PRs under a hold (`loom:blocked` or `loom:operator`) — a human merge decision, or the prerequisite shown, is missing.

_None._

## Very Important

`loom:very-important` (one counts per workspace); every stage takes these first.

_None._

## Important

`loom:important`; taken before unlabelled work.

- **#74**: Operator-run: real-deck corpus head-to-head against FastHenry (parse + Z agreement + timing) *(held)*

## Ready

Human-approved issues (`loom:issue`) ready for implementation — excluding held (`loom:blocked`/`loom:operator`/`loom:frozen`), `loom:building`, and issues with an open linked PR (native admission `OPEN_PR`; listed under Issues with Open PRs).

_None._

## Issues with Open PRs (Not Dispatchable)

`loom:issue` issues an open linked PR already holds — native admission would refuse them (`OPEN_PR`); listed with the PR and its stage, not counted above.

_None._

## In Progress

Issues currently being built (`loom:building`).

_None._

## PRs Awaiting Review

PRs waiting on Judge (`loom:review-requested`).

_None._

## Approved (Awaiting Merge)

PRs that passed review (`loom:pr`); unmarked PRs are queued for Champion auto-merge, PRs marked `*(held …)*` are not (the hold decides), and PRs marked `*(draft: not queued)*` are drafts the Champion queue skips.

_None._

## Proposed

Issues carrying `loom:curated`.

_None._

## Proposed (Architect / Hermit)

- **#564**: Remove ten unimported WASI handlers from the Workbench worker *(hermit)*
- **#567**: Use one substitution map for static site fragments *(hermit)*
- **#570**: Share one Markdown pipe-table reader across the static site *(hermit)*
- **#581**: Remove redundant solver assembly from the pFFT product benchmark *(hermit)*

## Epics

- **#76**: Epic: 0.2.0 — drop-in FastHenry replacement (deck compatibility, drop-in CLI, license gate)

## Backlog Balance

| Bucket | Count |
|------|-------|
| Operator merge-risk holds | 0 |
| Very important | 0 |
| Important | 1 |
| Ready (`loom:issue`, net of holds/building/open-linked-PRs) | 0 |
| In Progress (`loom:building`) | 0 |
| Held, no other bucket | 5 |
| PRs awaiting review | 0 |
| Approved PRs awaiting merge | 0 |
| Curated | 0 |
| Architect / Hermit proposals | 4 |
| Active epics | 1 |
<!-- guide:plan-body:end -->
