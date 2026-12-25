//! The solve profile (issue #527): the recorder behind the stage hooks, and
//! the run that prints where `assemble` + `sweep(&[1 MHz])` spends its time
//! on the scaling bench's square meander.
//!
//! ```text
//! cargo test --release -p fasterhenry --lib -- --ignored --nocapture solve_stage_profile
//! ```
//!
//! `FASTERHENRY_PROFILE_BARS` (default `49,70,86`: 9 800, 19 880 and 29 928
//! filaments), `FASTERHENRY_PROFILE_THREADS` (default: one, then every
//! thread available to the process) and `FASTERHENRY_PROFILE_REPEATS`
//! (default 3) narrow or widen the run.
//!
//! # Attribution
//!
//! Each region is recorded as a wall-clock interval. With more than one
//! thread the real and imaginary operator products run concurrently, so
//! intervals overlap; every instant is split equally between the intervals
//! open at it. The rows therefore add up to no more than the wall time, and
//! the time no interval covers is the remainder row. A thread waiting inside
//! one region may steal another region's work, so on many threads a row is a
//! share of the wall clock, not a CPU cost. On one thread nothing overlaps
//! and each row is that stage's own time.

use std::cell::RefCell;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

use nalgebra::DMatrix;
use num_complex::Complex64;

use super::{Phase, Stage};
use crate::{Discretization, Geometry, IterativeParams, IterativeSystem, Node, Port, SegmentDef};

/// Conductivity of copper, in siemens per metre.
const COPPER: f64 = 5.8e7;

#[path = "meander.rs"]
mod meander;

const FREQUENCY_HZ: f64 = 1e6;

struct Interval {
    stage: Stage,
    phase: Phase,
    start: Instant,
    end: Instant,
}

struct Recorder {
    phase: Mutex<Phase>,
    intervals: Mutex<Vec<Interval>>,
}

thread_local! {
    static RECORDER: RefCell<Option<Arc<Recorder>>> = const { RefCell::new(None) };
}

fn recorder() -> Option<Arc<Recorder>> {
    RECORDER.with(|r| r.borrow().clone())
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Runs `f`, recording it as a region of `stage` on a profiled thread.
pub(crate) fn timed<T>(stage: Stage, f: impl FnOnce() -> T) -> T {
    let Some(recorder) = recorder() else {
        return f();
    };
    let phase = *lock(&recorder.phase);
    let start = Instant::now();
    let value = f();
    let end = Instant::now();
    lock(&recorder.intervals).push(Interval {
        stage,
        phase,
        start,
        end,
    });
    value
}

/// Runs `f` with the regions it records belonging to `phase`.
pub(crate) fn in_phase<T>(phase: Phase, f: impl FnOnce() -> T) -> T {
    let Some(recorder) = recorder() else {
        return f();
    };
    let previous = std::mem::replace(&mut *lock(&recorder.phase), phase);
    let value = f();
    *lock(&recorder.phase) = previous;
    value
}

/// The share of the wall clock of each interval `(start, end)`: every
/// instant is split equally between the intervals open at it.
fn shares(intervals: &[(f64, f64)]) -> Vec<f64> {
    let mut edges: Vec<f64> = intervals.iter().flat_map(|&(a, b)| [a, b]).collect();
    edges.sort_by(f64::total_cmp);
    edges.dedup();
    let mut share = vec![0.0; intervals.len()];
    for pair in edges.windows(2) {
        let open: Vec<usize> = (0..intervals.len())
            .filter(|&i| intervals[i].0 <= pair[0] && intervals[i].1 >= pair[1])
            .collect();
        for &i in &open {
            share[i] += (pair[1] - pair[0]) / open.len() as f64;
        }
    }
    share
}

/// The table's rows.
const ROWS: [(Stage, &str); 14] = [
    (Stage::Geometry, "geometry and loop basis"),
    (Stage::NearPairs, "near-pair search"),
    (Stage::Projection, "grid projection"),
    (Stage::Precorrection, "near-field precorrection"),
    (Stage::Tables, "projection/spread tables"),
    (Stage::KernelTransform, "kernel transform"),
    (Stage::Diagonals, "preconditioner diagonals"),
    (Stage::NearProduct, "near-field product"),
    (Stage::Spread, "spreading"),
    (Stage::Convolve, "FFT convolution"),
    (Stage::Interpolate, "interpolation"),
    (Stage::LoopBasis, "loop-basis scatter/gather"),
    (Stage::Precondition, "preconditioner apply"),
    (Stage::VectorWork, "GMRES vector work"),
];

const PHASES: [Phase; 3] = [Phase::Setup, Phase::Residual, Phase::Iteration];

/// One profiled `assemble` + `sweep`.
struct Run {
    wall: f64,
    /// Attributed seconds, by row and then by phase.
    seconds: [[f64; 3]; ROWS.len()],
    /// Operator products counted in the run, by phase.
    products: [usize; 3],
    iterations: usize,
    z: DMatrix<Complex64>,
}

impl Run {
    fn row(&self, row: usize) -> f64 {
        self.seconds[row].iter().sum()
    }

    fn remainder(&self) -> f64 {
        self.wall - (0..ROWS.len()).map(|row| self.row(row)).sum::<f64>()
    }
}

/// `assemble` + `sweep(&[1 MHz])` as the scaling bench runs them, returning
/// `Z`.
fn solve(geometry: &Geometry, port: Port) -> DMatrix<Complex64> {
    let system = IterativeSystem::assemble(
        geometry,
        &[port],
        &Discretization::uniform(2, 2),
        &IterativeParams::default(),
    )
    .expect("assemble");
    let result = system.sweep(&[FREQUENCY_HZ]).expect("sweep");
    result.impedance_ohm[0].clone()
}

/// One run on `pool`, whose threads record into `recorder`.
fn profile_run(
    pool: &rayon::ThreadPool,
    recorder: &Recorder,
    geometry: &Geometry,
    port: Port,
) -> Run {
    lock(&recorder.intervals).clear();
    let (wall, z) = pool.install(|| {
        let start = Instant::now();
        let z = solve(geometry, port.clone());
        (start.elapsed().as_secs_f64(), z)
    });
    let intervals = std::mem::take(&mut *lock(&recorder.intervals));
    let origin = intervals.iter().map(|i| i.start).min().expect("intervals");
    let spans: Vec<(f64, f64)> = intervals
        .iter()
        .map(|i| {
            (
                (i.start - origin).as_secs_f64(),
                (i.end - origin).as_secs_f64(),
            )
        })
        .collect();
    let mut seconds = [[0.0; 3]; ROWS.len()];
    let mut products = [0; 3];
    let mut preconditioned = 0;
    for (interval, share) in intervals.iter().zip(shares(&spans)) {
        let row = ROWS
            .iter()
            .position(|r| r.0 == interval.stage)
            .expect("a row");
        let phase = PHASES
            .iter()
            .position(|&p| p == interval.phase)
            .expect("a phase");
        seconds[row][phase] += share;
        // Every operator product has exactly one near-field product.
        products[phase] += usize::from(interval.stage == Stage::NearProduct);
        preconditioned += usize::from(interval.stage == Stage::Precondition);
    }
    Run {
        wall,
        seconds,
        products,
        // One preconditioner application per iteration and one per restart
        // cycle's correction; these solves converge in a single cycle.
        iterations: preconditioned - 1,
        z,
    }
}

/// `repeats` profiled runs of the meander of `bars` on `threads` threads.
fn profile(bars: usize, threads: usize, repeats: usize) -> Vec<Run> {
    let recorder = Arc::new(Recorder {
        phase: Mutex::new(Phase::Setup),
        intervals: Mutex::new(Vec::new()),
    });
    let installed = Arc::clone(&recorder);
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(threads)
        .start_handler(move |_| RECORDER.with(|r| *r.borrow_mut() = Some(Arc::clone(&installed))))
        .build()
        .expect("thread pool");
    let (geometry, port) = meander::meander(bars);
    (0..repeats)
        .map(|_| profile_run(&pool, &recorder, &geometry, port.clone()))
        .collect()
}

/// `(median, min, max)`.
fn spread(mut values: Vec<f64>) -> (f64, f64, f64) {
    values.sort_by(f64::total_cmp);
    let n = values.len();
    let median = 0.5 * (values[(n - 1) / 2] + values[n / 2]);
    (median, values[0], values[n - 1])
}

fn table(bars: usize, threads: usize, runs: &[Run]) -> String {
    let filaments = bars * (bars + 1) * 4;
    let first = &runs[0];
    let products: usize = first.products.iter().sum();
    let (wall, low, high) = spread(runs.iter().map(|r| r.wall).collect());
    let mut out = format!(
        "\n#### {filaments} filaments ({bars} bars), {threads} thread(s), {} repeats\n\n\
         Wall {wall:.2} s ({low:.2}–{high:.2}); {} GMRES iterations; {products} operator \
         products ({} set-up, {} residual, {} in iterations).\n\n\
         | stage | set-up s | residual s | iterations s | total s (min–max) | % of wall |\n\
         |---|---|---|---|---|---|\n",
        runs.len(),
        first.iterations,
        first.products[0],
        first.products[1],
        first.products[2],
    );
    let mut line = |name: &str, phases: [Option<f64>; 3], totals: Vec<f64>| {
        let cell = |v: Option<f64>| v.map_or("—".to_string(), |v| format!("{v:.3}"));
        let (median, min, max) = spread(totals.clone());
        let percent = spread(
            totals
                .iter()
                .zip(runs)
                .map(|(t, r)| 100.0 * t / r.wall)
                .collect(),
        )
        .0;
        out += &format!(
            "| {name} | {} | {} | {} | {median:.3} ({min:.3}–{max:.3}) | {percent:.1} |\n",
            cell(phases[0]),
            cell(phases[1]),
            cell(phases[2]),
        );
    };
    for (row, (_, name)) in ROWS.iter().enumerate() {
        let phases = [0, 1, 2].map(|p| {
            let median = spread(runs.iter().map(|r| r.seconds[row][p]).collect()).0;
            (median > 0.0).then_some(median)
        });
        line(name, phases, runs.iter().map(|r| r.row(row)).collect());
    }
    line(
        "remainder",
        [None; 3],
        runs.iter().map(Run::remainder).collect(),
    );
    out
}

fn list(variable: &str, default: Vec<usize>) -> Vec<usize> {
    std::env::var(variable).map_or(default, |v| {
        v.split(',')
            .map(|s| s.trim().parse().expect("a comma-separated list of numbers"))
            .collect()
    })
}

#[test]
#[ignore = "minutes of release-mode timing; see the module docs"]
fn solve_stage_profile() {
    let available = std::thread::available_parallelism().map_or(1, usize::from);
    let mut threads = vec![1, available];
    threads.dedup();
    let threads = list("FASTERHENRY_PROFILE_THREADS", threads);
    let repeats = list("FASTERHENRY_PROFILE_REPEATS", vec![3])[0];
    println!(
        "assemble + sweep([{FREQUENCY_HZ:e} Hz]); {available} thread(s) available to the process \
         (the CPU quota counts)"
    );
    for bars in list("FASTERHENRY_PROFILE_BARS", vec![49, 70, 86]) {
        for &count in &threads {
            if count > available {
                println!("warning: {count} threads asked for, {available} available");
            }
            let runs = profile(bars, count, repeats);
            println!("{}", table(bars, count, &runs));
            let z = runs[0].z[(0, 0)];
            println!("Z = {:.17e} + {:.17e}i ohm", z.re, z.im);
            for run in &runs {
                assert_eq!(run.z, runs[0].z);
            }
        }
    }
}

/// The smoke run: the same code at a small size, on one thread and several.
#[test]
fn profile_accounts_for_the_run_and_leaves_z_alone() {
    let (geometry, port) = meander::meander(8);
    let normal = solve(&geometry, port.clone());
    for threads in [1, 3] {
        let runs = profile(8, threads, 1);
        let run = &runs[0];
        for (a, b) in run.z.iter().zip(normal.iter()) {
            assert_eq!(a.re.to_bits(), b.re.to_bits());
            assert_eq!(a.im.to_bits(), b.im.to_bits());
        }
        // One port column; the initial and final residuals and one product
        // per iteration, two real operator products each.
        assert!(run.iterations > 0);
        assert_eq!(run.products, [1, 4, 2 * run.iterations]);
        for (row, (stage, name)) in ROWS.iter().enumerate() {
            assert!(run.row(row) > 0.0, "{stage:?} ({name}) recorded nothing");
        }
        // Rows never exceed the wall clock. Coverage is the release run's
        // criterion; a debug build of this size is too short to hold 95 %
        // on a loaded test host.
        assert!(run.remainder() >= -1e-9, "rows exceed the wall time");
        assert!(table(8, threads, &runs).contains("| remainder |"));
    }
}

#[test]
fn overlapping_intervals_split_the_wall_clock() {
    assert_eq!(shares(&[(0.0, 2.0), (1.0, 3.0)]), [1.5, 1.5]);
    assert_eq!(shares(&[(0.0, 1.0), (2.0, 3.0)]), [1.0, 1.0]);
    assert_eq!(shares(&[(0.0, 4.0), (1.0, 3.0)]), [3.0, 1.0]);
}
