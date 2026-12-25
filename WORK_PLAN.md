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
_Generated: 2026-12-25T03:00:36Z (snapshot; compare against live labels)_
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

- **#525**: Export a broadband SPICE subcircuit from the modal reduction, valid over a stated band
- **#526**: Let a JSON problem declare ground planes, so planes and conductivity models can be combined
- **#527**: Measure where the pFFT + GMRES solve spends its time at 10 000 to 30 000 filaments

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

- **#525**: Export a broadband SPICE subcircuit from the modal reduction, valid over a stated band *(curated)*
- **#526**: Let a JSON problem declare ground planes, so planes and conductivity models can be combined *(curated)*
- **#527**: Measure where the pFFT + GMRES solve spends its time at 10 000 to 30 000 filaments *(curated)*

## Proposed (Architect / Hermit)

_None._

## Epics

- **#76**: Epic: 0.2.0 — drop-in FastHenry replacement (deck compatibility, drop-in CLI, license gate)

## Backlog Balance

| Bucket | Count |
|------|-------|
| Operator merge-risk holds | 0 |
| Very important | 0 |
| Important | 1 |
| Ready (`loom:issue`, net of holds/building/open-linked-PRs) | 3 |
| In Progress (`loom:building`) | 1 |
| Held, no other bucket | 5 |
| PRs awaiting review | 1 |
| Approved PRs awaiting merge | 0 |
| Curated | 3 |
| Architect / Hermit proposals | 0 |
| Active epics | 1 |
<!-- guide:plan-body:end -->
