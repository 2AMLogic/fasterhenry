// The square meander fixture, shared between `benches/support.rs` (and so
// the scaling bench) and the unit-test solve profile in `profile.rs`; each
// includes this file with `#[path]`, as `pfft/cloud_draws.rs` is shared.
// The including module provides `Geometry`, `Node`, `Port`, `SegmentDef`, `COPPER`.

use super::{Geometry, Node, Port, SegmentDef, COPPER};

/// Conductor pitch of [`meander`], and the length of one of its segments:
/// the fixture's footprint is `bars · PITCH` square.
pub const PITCH: f64 = 100e-6;
/// Conductor width of [`meander`], in metres.
pub const WIDTH: f64 = 20e-6;
/// Conductor thickness of [`meander`], in metres.
pub const THICKNESS: f64 = 10e-6;

/// A square meander: `bars` conductor runs along ±x at a fixed [`PITCH`],
/// each cut into `bars` collinear segments one pitch long and joined to the
/// next by a jog along +y, with a final jog as lead-out; one port spans the
/// whole chain. That is `bars·(bars + 1)` segments, and so
/// `4·bars·(bars + 1)` filaments at the 2 × 2 cross-section subdivision the
/// bench suite uses.
///
/// Unlike [`serpentine`], the footprint stays square and the segments stay
/// one pitch long as `bars` grows; both properties are what make it a fair
/// scaling fixture for the pFFT operator, and the module documentation of
/// `fasterhenry/benches/scaling.rs` sets out why. That bench measures the
/// scaling headline, and `fasterhenry/tests/perf_smoke.rs` asserts it.
pub fn meander(bars: usize) -> (Geometry, Port) {
    let mut geometry = Geometry::new();
    let mut previous = geometry.add_node(Node::new(0.0, 0.0, 0.0)).unwrap();
    let first = previous;
    let add = |geometry: &mut Geometry, previous: &mut _, x: f64, y: f64| {
        let node = geometry.add_node(Node::new(x, y, 0.0)).unwrap();
        geometry
            .add_segment(SegmentDef::new(*previous, node, WIDTH, THICKNESS, COPPER))
            .unwrap();
        *previous = node;
    };
    for bar in 0..bars {
        let y = bar as f64 * PITCH;
        // Even runs go towards +x, odd runs back towards −x.
        for step in 1..=bars {
            let along = if bar % 2 == 0 { step } else { bars - step };
            add(&mut geometry, &mut previous, along as f64 * PITCH, y);
        }
        // The jog onto the next run, and a lead-out after the last one.
        let x = if bar % 2 == 0 { bars } else { 0 } as f64 * PITCH;
        add(&mut geometry, &mut previous, x, y + PITCH);
    }
    (geometry, Port::new(first, previous))
}
