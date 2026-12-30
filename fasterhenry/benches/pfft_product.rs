//! Steady-state time and large allocations of one complex pFFT operator
//! product (issue #565): two real [`apply`](PfftOperator::apply) calls under
//! `rayon::join` against one paired
//! [`apply_complex_with`](PfftOperator::apply_complex_with), and one real
//! `apply`, on a planar (two-component) meander and a 3-D (three-component)
//! filament cloud.
//!
//! Run with `cargo bench -p fasterhenry --bench pfft_product`. Criterion is not
//! used: the variants are timed by turns, so that drift of a shared host falls
//! on all of them alike, and set-up is excluded.
//! `FASTERHENRY_PRODUCT_THREADS` (default `1,8`) and
//! `FASTERHENRY_PRODUCT_REPEATS` (default `21`) narrow or widen the run.
//! `FASTERHENRY_PRODUCT_REAL_ONLY` (any value) times the real `apply` alone,
//! without the other variants' allocations between its repeats; ignore the
//! other two rows then.

use std::alloc::{GlobalAlloc, Layout, System};
use std::hint::black_box;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::time::Instant;

use fasterhenry::pfft::{PfftOperator, PfftParams, PfftWorkspace};
use fasterhenry::{discretize, Filament};
use num_complex::Complex64;

#[path = "support.rs"]
#[allow(dead_code)]
mod support;
use support::{cloud, meander, SUBDIVISION_NH, SUBDIVISION_NW};

/// Allocations of at least this many bytes count as large: well under any
/// grid or FFT buffer of these workloads, well over their branch vectors'
/// bookkeeping and rayon's.
const LARGE: usize = 1 << 16;

static LARGE_ALLOCATIONS: AtomicUsize = AtomicUsize::new(0);
static LARGE_BYTES: AtomicUsize = AtomicUsize::new(0);

struct Counting;

fn count(size: usize) {
    if size >= LARGE {
        LARGE_ALLOCATIONS.fetch_add(1, Relaxed);
        LARGE_BYTES.fetch_add(size, Relaxed);
    }
}

// SAFETY: every call is passed to the system allocator unchanged.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count(layout.size());
        System.alloc(layout)
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        count(layout.size());
        System.alloc_zeroed(layout)
    }
    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        System.dealloc(pointer, layout)
    }
    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        count(size);
        System.realloc(pointer, layout, size)
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

fn list(variable: &str, default: &str) -> Vec<usize> {
    std::env::var(variable)
        .unwrap_or_else(|_| default.into())
        .split(',')
        .map(|s| s.trim().parse().expect("a comma-separated list of numbers"))
        .collect()
}

/// The filaments an assembly of the meander would hold, without the rest of
/// the solver.
fn meander_filaments(bars: usize) -> Vec<Filament> {
    let (geometry, _) = meander(bars);
    geometry
        .segments()
        .flat_map(|segment| {
            discretize(&segment, SUBDIVISION_NW, SUBDIVISION_NH).expect("discretizes")
        })
        .collect()
}

/// Seconds of one run of `f`, and its large allocations and their bytes.
fn measure(f: impl FnOnce()) -> (f64, usize, usize) {
    let (n, bytes) = (LARGE_ALLOCATIONS.load(Relaxed), LARGE_BYTES.load(Relaxed));
    let start = Instant::now();
    f();
    let seconds = start.elapsed().as_secs_f64();
    (
        seconds,
        LARGE_ALLOCATIONS.load(Relaxed) - n,
        LARGE_BYTES.load(Relaxed) - bytes,
    )
}

fn report(name: &str, runs: &mut [(f64, usize, usize)]) {
    let (_, allocations, bytes) = runs[runs.len() - 1];
    runs.sort_by(|a, b| a.0.total_cmp(&b.0));
    let ms = |i: usize| 1e3 * runs[i].0;
    let last = runs.len() - 1;
    println!(
        "  {name:<16} median {:8.2} ms  quartiles {:8.2}–{:8.2}  range {:8.2}–{:8.2}  \
         {allocations:3} large allocations, {:7.1} MB",
        ms(last / 2),
        ms(last / 4),
        ms(3 * last / 4),
        ms(0),
        ms(last),
        bytes as f64 / 1e6,
    );
}

fn main() {
    let repeats = list("FASTERHENRY_PRODUCT_REPEATS", "21")[0];
    let threads = list("FASTERHENRY_PRODUCT_THREADS", "1,8");
    let real_only = std::env::var_os("FASTERHENRY_PRODUCT_REAL_ONLY").is_some();
    let workloads: [(&str, Vec<Filament>); 3] = [
        ("planar meander", meander_filaments(49)),
        ("planar meander", meander_filaments(86)),
        ("3-D cloud", cloud(10_000)),
    ];
    for (name, filaments) in &workloads {
        let op = PfftOperator::new(filaments, &PfftParams::default()).expect("builds");
        let stats = op.stats();
        let n = filaments.len();
        let re: Vec<f64> = (0..n)
            .map(|i| ((i * 37) % 101) as f64 / 50.0 - 1.0)
            .collect();
        let im: Vec<f64> = (0..n)
            .map(|i| ((i * 53) % 97) as f64 / 48.0 - 1.0)
            .collect();
        let x: Vec<Complex64> = re
            .iter()
            .zip(&im)
            .map(|(&a, &b)| Complex64::new(a, b))
            .collect();
        println!(
            "\n{name}: {n} filaments, grid {:?}, FFT {:?}, operator {:.1} MB",
            stats.grid_dims,
            stats.fft_dims,
            stats.memory_bytes as f64 / 1e6
        );
        for &count in &threads {
            let pool = rayon::ThreadPoolBuilder::new()
                .num_threads(count)
                .build()
                .expect("thread pool");
            pool.install(|| {
                let mut workspace = PfftWorkspace::default();
                let mut runs: [Vec<_>; 3] = Default::default();
                // Three warm-up rounds, discarded.
                for round in 0..repeats + 3 {
                    let joined = measure(|| {
                        if !real_only {
                            black_box(rayon::join(
                                || op.apply(black_box(&re)),
                                || op.apply(black_box(&im)),
                            ));
                        }
                    });
                    let paired = measure(|| {
                        if !real_only {
                            black_box(op.apply_complex_with(&mut workspace, black_box(&x)));
                        }
                    });
                    let real = measure(|| {
                        black_box(op.apply(black_box(&re)));
                    });
                    if round >= 3 {
                        for (runs, run) in runs.iter_mut().zip([joined, paired, real]) {
                            runs.push(run);
                        }
                    }
                }
                println!(
                    " {count} thread(s), {repeats} repeats, workspace {:.1} MB",
                    op.workspace_bytes() as f64 / 1e6
                );
                for (name, runs) in ["two real applies", "paired", "one real apply"]
                    .iter()
                    .zip(&mut runs)
                {
                    report(name, runs);
                }
            });
        }
    }
}
