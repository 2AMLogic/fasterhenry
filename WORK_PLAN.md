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
_Generated: 2026-12-29T06:21:13Z (snapshot; compare against live labels)_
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

- **#565**: Accelerate pFFT operator products via paired real/imaginary 3-D convolutions, reusable FFT workspaces, and cache-tiled plane transposes

## Issues with Open PRs (Not Dispatchable)

`loom:issue` issues an open linked PR already holds — native admission would refuse them (`OPEN_PR`); listed with the PR and its stage, not counted above.

_None._

## In Progress

Issues currently being built (`loom:building`).

- **#566**: Accelerate pFFT near-field grid precorrection via 3-stage separable rank-1 SIMD tensor contraction

## PRs Awaiting Review

PRs waiting on Judge (`loom:review-requested`).

- **#568**: perf: separable rank-1 SIMD contraction for pFFT near-field precorrection

## Approved (Awaiting Merge)

PRs that passed review (`loom:pr`); unmarked PRs are queued for Champion auto-merge, PRs marked `*(held …)*` are not (the hold decides), and PRs marked `*(draft: not queued)*` are drafts the Champion queue skips.

_None._

## Proposed

Issues carrying `loom:curated`.

- **#565**: Accelerate pFFT operator products via paired real/imaginary 3-D convolutions, reusable FFT workspaces, and cache-tiled plane transposes *(curated)*
- **#566**: Accelerate pFFT near-field grid precorrection via 3-stage separable rank-1 SIMD tensor contraction *(curated)*

## Proposed (Architect / Hermit)

- **#564**: Remove ten unimported WASI handlers from the Workbench worker *(hermit)*
- **#567**: Use one substitution map for static site fragments *(hermit)*

## Epics

- **#76**: Epic: 0.2.0 — drop-in FastHenry replacement (deck compatibility, drop-in CLI, license gate)

## Backlog Balance

| Bucket | Count |
|------|-------|
| Operator merge-risk holds | 0 |
| Very important | 0 |
| Important | 1 |
| Ready (`loom:issue`, net of holds/building/open-linked-PRs) | 1 |
| In Progress (`loom:building`) | 1 |
| Held, no other bucket | 5 |
| PRs awaiting review | 1 |
| Approved PRs awaiting merge | 0 |
| Curated | 2 |
| Architect / Hermit proposals | 2 |
| Active epics | 1 |
<!-- guide:plan-body:end -->
