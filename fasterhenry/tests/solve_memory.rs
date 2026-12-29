//! `IterativeSystem::solve_workspace_bytes` covers the heap a solve needs as
//! the port count grows.
//!
//! The counting allocator is process-wide, so this file holds a single test.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

use fasterhenry::{
    Discretization, Geometry, IterativeParams, IterativeSystem, Node, NodeId, Port, SegmentDef,
    Subdivision,
};

static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

struct Tracking;

fn grow(bytes: usize) {
    let live = LIVE.fetch_add(bytes, SeqCst) + bytes;
    PEAK.fetch_max(live, SeqCst);
}

// SAFETY: every call is forwarded unchanged to `System`; only sizes are
// recorded.
unsafe impl GlobalAlloc for Tracking {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        grow(layout.size());
        System.alloc(layout)
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        grow(layout.size());
        System.alloc_zeroed(layout)
    }
    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        LIVE.fetch_sub(layout.size(), SeqCst);
        System.dealloc(pointer, layout)
    }
    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        // Both blocks can be live while the contents move.
        grow(size);
        LIVE.fetch_sub(layout.size(), SeqCst);
        System.realloc(pointer, layout, size)
    }
}

#[global_allocator]
static ALLOCATOR: Tracking = Tracking;

/// A `side³` lattice of separate bars along X, the first split in two so
/// there is one internal loop, with a port across each of the first `ports`.
fn lattice(side: usize, ports: usize) -> IterativeSystem {
    let mut geometry = Geometry::new();
    let mut across = Vec::new();
    let mut subdivisions = Vec::new();
    for i in 0..side * side * side {
        let [x, y, z] = [i % side, i / side % side, i / side / side].map(|k| k as f64 * 1e-3);
        geometry.add_node(Node::from([x, y, z])).unwrap();
        geometry.add_node(Node::from([x + 0.4e-3, y, z])).unwrap();
        let (a, b) = (NodeId(2 * i), NodeId(2 * i + 1));
        geometry
            .add_segment(SegmentDef::new(a, b, 50e-6, 20e-6, 5.8e7))
            .unwrap();
        across.push(Port::new(a, b));
        subdivisions.push(Subdivision::new(if i == 0 { 2 } else { 1 }, 1));
    }
    across.truncate(ports);
    IterativeSystem::assemble(
        &geometry,
        &across,
        &Discretization::PerSegment(subdivisions),
        &IterativeParams::default(),
    )
    .unwrap()
}

#[test]
fn solve_estimate_covers_the_measured_peak_at_any_port_count() {
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(1)
        .build()
        .unwrap();
    pool.install(|| {
        for ports in [1, 64, 216] {
            let system = lattice(6, ports);
            let estimate = system.solve_workspace_bytes();
            system.impedance(1e6).unwrap();
            let before = LIVE.load(SeqCst);
            PEAK.store(before, SeqCst);
            system.impedance(1e6).unwrap();
            let peak = PEAK.load(SeqCst) - before;
            println!("{ports} ports: estimated {estimate} B, measured {peak} B");
            assert!(
                peak <= estimate,
                "{ports} ports: {peak} B measured, {estimate} B estimated"
            );
        }
    });
}
