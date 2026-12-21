//! Throughput of [`MeshSystem::sweep`] (the frequency solve: forming
//! `R + jωL` on the internal-loop system and factorizing it) in filaments
//! per second, vs. filament count. Assembly is excluded from the timed
//! section — [`MeshSystem::assemble`] runs once per size before the
//! benchmark loop, since its own cost is what `benches/assembly.rs`
//! measures.
//!
//! Run with `cargo bench -p fasterhenry --bench solve`. Not part of
//! `cargo test`. The filament-count sweep mirrors the head-to-head table in
//! `docs/benchmarks.md` (48, ~250, 1 000, 5 000, 19 600); set
//! `FASTERHENRY_BENCH_MAX_FILAMENTS` to cap it (the CI workflow does, to
//! keep the job inside its time budget — see
//! `.github/workflows/bench.yml`).
//!
//! The solve stage's own cost scales with the internal-mesh count (the
//! order of the dense system factorized), not the filament count directly;
//! [`support::SUBDIVISION_NW`] × [`support::SUBDIVISION_NH`] fixes a
//! constant ratio between the two across the sweep so filament count stays
//! a fair x-axis to compare against `assembly.rs`.
//!
//! # Multi-frequency sweeps: repeated LU against the modal reduction
//!
//! A second, distinct group, `solve_sweep`, measures a sweep of `N_f`
//! frequencies two ways on the same serpentine, at internal-loop counts of
//! about 500 to 2 500: on the direct path ([`MeshSystem::sweep_direct`]: one
//! complex LU per frequency) and through the modal reduction
//! ([`MeshSystem::reduce`], issue #509), *prepared afresh in every timed
//! iteration* and then evaluated at every frequency. Assembly is excluded
//! from both; both run under the same scheduling and memory budget. It is
//! the measurement behind
//! [`MODAL_CROSSOVER_FREQUENCIES`](fasterhenry::MODAL_CROSSOVER_FREQUENCIES),
//! the number of nonzero frequencies from which `MeshSystem::sweep` prepares
//! the reduction: the `N_f` at which the modal time crosses the direct time.
//!
//! The group is opt-in, by setting `FASTERHENRY_BENCH_SWEEP`: a plain `cargo
//! bench --bench solve` runs the one-frequency group alone, as before and as
//! `.github/workflows/bench.yml` does. The sweep group is the slower of the
//! two by far — its direct arm at the largest size and the longest sweep is
//! tens of seconds per sample — and is bounded by
//! `FASTERHENRY_BENCH_MAX_FILAMENTS` like the rest of the suite:
//!
//! ```sh
//! FASTERHENRY_BENCH_SWEEP=1 cargo bench -p fasterhenry --bench solve -- solve_sweep
//! FASTERHENRY_BENCH_SWEEP=1 cargo bench -p fasterhenry --bench solve -- __report_only__
//! ```
//!
//! Before its criterion groups it prints a one-iteration table of both arms
//! at every size and length — the numbers `docs/benchmarks.md` quotes — which
//! the second command prints alone. The IDs of the one-frequency `solve`
//! group that `tools/bench_table.py` reads are unchanged; the new group's
//! carry the path, the frequency count and the internal-loop count
//! (`solve_sweep/direct/20/2508`).

use std::hint::black_box;
use std::time::Instant;

use criterion::{criterion_group, criterion_main, BenchmarkId, Criterion, Throughput};
use fasterhenry::{Discretization, MeshSystem};

#[path = "support.rs"]
#[allow(dead_code)]
mod support;
use support::{bars_within_budget, filament_count, serpentine, SUBDIVISION_NH, SUBDIVISION_NW};

/// One representative frequency: low enough that the skin effect barely
/// perturbs the resistive part, high enough that `L` is not trivially
/// dropped (`ω = 0` would solve a real, not complex, system).
const FREQUENCY_HZ: f64 = 1e6;

/// Serpentine bar counts whose internal-loop count (`6 · bars`: three bundle
/// loops per segment, two segments per bar) spans 500–2 500.
const SWEEP_BARS: [usize; 4] = [84, 168, 250, 418];

/// Frequency counts a sweep is timed at.
const SWEEP_POINTS: [usize; 4] = [1, 4, 20, 50];

/// `points` nonzero frequencies, log-spaced from 1 kHz to 1 THz.
fn sweep_frequencies(points: usize) -> Vec<f64> {
    if points == 1 {
        return vec![FREQUENCY_HZ];
    }
    (0..points)
        .map(|k| 1e3 * 1e9f64.powf(k as f64 / (points - 1) as f64))
        .collect()
}

/// Serpentine sizes within the filament budget.
fn sweep_bars() -> impl Iterator<Item = usize> {
    let cap = support::max_filaments();
    SWEEP_BARS
        .into_iter()
        .filter(move |&bars| filament_count(bars) <= cap)
}

fn bench_solve(c: &mut Criterion) {
    let mut group = c.benchmark_group("solve");
    for bars in bars_within_budget() {
        let (geometry, port) = serpentine(bars);
        let discretization = Discretization::uniform(SUBDIVISION_NW, SUBDIVISION_NH);
        let system = MeshSystem::assemble(&geometry, &[port], &discretization).expect("assembles");
        let filaments = filament_count(bars);

        group.throughput(Throughput::Elements(filaments as u64));
        group.sample_size(if filaments >= 1_000 { 10 } else { 20 });

        group.bench_with_input(
            BenchmarkId::from_parameter(filaments),
            &system,
            |b, system| {
                b.iter(|| system.sweep(black_box(&[FREQUENCY_HZ])).expect("solves"));
            },
        );
    }
    group.finish();
}

/// One direct and one modal sweep per size and length, timed once each, the
/// better of three attempts — the numbers `docs/benchmarks.md` quotes, and
/// the crossover read off them.
fn report() {
    eprintln!(
        "serpentine, {}×{} filaments per segment, {} threads; sweep of N_f nonzero frequencies, \
         assembly excluded; modal = reduction prepared afresh, then evaluated",
        SUBDIVISION_NW,
        SUBDIVISION_NH,
        rayon::current_num_threads(),
    );
    eprintln!(
        "  {:>7} {:>6}  {:>10} {:>10} {:>8}",
        "loops", "N_f", "direct s", "modal s", "speedup"
    );
    for bars in sweep_bars() {
        let (geometry, port) = serpentine(bars);
        let discretization = Discretization::uniform(SUBDIVISION_NW, SUBDIVISION_NH);
        let system = MeshSystem::assemble(&geometry, &[port], &discretization).expect("assembles");
        let loops = system.counts().internal_meshes;
        for points in SWEEP_POINTS {
            let frequencies = sweep_frequencies(points);
            let best_of = |run: &dyn Fn()| {
                (0..3)
                    .map(|_| {
                        let start = Instant::now();
                        run();
                        start.elapsed().as_secs_f64()
                    })
                    .fold(f64::INFINITY, f64::min)
            };
            let direct = best_of(&|| {
                system.sweep_direct(&frequencies).expect("solves");
            });
            let modal = best_of(&|| {
                system
                    .reduce()
                    .expect("reduces")
                    .sweep(&frequencies)
                    .expect("solves");
            });
            eprintln!(
                "  {loops:>7} {points:>6}  {direct:>10.4} {modal:>10.4} {:>8.2}",
                direct / modal
            );
        }
    }
}

fn bench_sweep(c: &mut Criterion) {
    if std::env::var_os("FASTERHENRY_BENCH_SWEEP").is_none() {
        return;
    }
    report();

    let mut group = c.benchmark_group("solve_sweep");
    group.sample_size(10);
    for bars in sweep_bars() {
        let (geometry, port) = serpentine(bars);
        let discretization = Discretization::uniform(SUBDIVISION_NW, SUBDIVISION_NH);
        let system = MeshSystem::assemble(&geometry, &[port], &discretization).expect("assembles");
        let loops = system.counts().internal_meshes;
        for points in SWEEP_POINTS {
            let frequencies = sweep_frequencies(points);
            group.throughput(Throughput::Elements((loops * points) as u64));
            group.bench_with_input(
                BenchmarkId::new(format!("direct/{points}"), loops),
                &frequencies,
                |b, frequencies| {
                    b.iter(|| system.sweep_direct(black_box(frequencies)).expect("solves"));
                },
            );
            group.bench_with_input(
                BenchmarkId::new(format!("modal/{points}"), loops),
                &frequencies,
                |b, frequencies| {
                    b.iter(|| {
                        system
                            .reduce()
                            .expect("reduces")
                            .sweep(black_box(frequencies))
                            .expect("solves")
                    });
                },
            );
        }
    }
    group.finish();
}

criterion_group!(benches, bench_solve, bench_sweep);
criterion_main!(benches);
