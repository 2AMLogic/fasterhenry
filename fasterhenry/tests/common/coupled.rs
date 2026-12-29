//! The filament fixture and the independent voxel reference used by both
//! the impedance and Touchstone integration tests.

use fasterhenry::{Discretization, Geometry, MeshSystem, Node, Port, SegmentDef, SweepResult};
use nalgebra::Matrix2;
use num_complex::Complex64;
use serde::Deserialize;

pub const FREQUENCIES: [f64; 3] = [0.0, 250e3, 250e6];

#[derive(Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Terminals {
    positive: [f64; 3],
    negative: [f64; 3],
}

#[derive(Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Bars {
    material: String,
    length_um: f64,
    widths_um: [f64; 2],
    gap_um: f64,
    thickness_um: f64,
    sigma_s_per_m: f64,
    terminals_um: [Terminals; 2],
}

fn bars() -> Bars {
    let length = 128.0;
    let widths = [8.0, 12.0];
    let thickness = 8.0;
    let gap = 2.0;
    let y1 = widths[0] / 2.0;
    let y2 = widths[0] + gap + widths[1] / 2.0;
    let z = thickness / 2.0;
    Bars {
        material: "copper".into(),
        length_um: length,
        widths_um: widths,
        gap_um: gap,
        thickness_um: thickness,
        sigma_s_per_m: 5.8e7,
        terminals_um: [
            Terminals {
                positive: [0.0, y1, z],
                negative: [length, y1, z],
            },
            Terminals {
                positive: [length, y2, z],
                negative: [0.0, y2, z],
            },
        ],
    }
}

pub fn fixture() -> (Geometry, Vec<Port>, Discretization) {
    let bars = bars();
    let mut geometry = Geometry::new();
    let mut ports = Vec::new();
    for (terminal, width) in bars.terminals_um.iter().zip(bars.widths_um) {
        let [pos, neg] = [terminal.positive, terminal.negative].map(|[x, y, z]| {
            geometry
                .add_node(Node::new(x * 1e-6, y * 1e-6, z * 1e-6))
                .unwrap()
        });
        geometry
            .add_segment(SegmentDef::new(
                pos,
                neg,
                width * 1e-6,
                bars.thickness_um * 1e-6,
                bars.sigma_s_per_m,
            ))
            .unwrap();
        ports.push(Port::new(pos, neg));
    }
    (
        geometry,
        ports,
        Discretization::skin_depth(FREQUENCIES[2], 0.25, 1.25),
    )
}

pub fn dense_sweep() -> SweepResult {
    let (geometry, ports, grid) = fixture();
    MeshSystem::assemble(&geometry, &ports, &grid)
        .unwrap()
        .sweep(&FREQUENCIES)
        .unwrap()
}

#[derive(Deserialize)]
struct Entry {
    re: f64,
    im: f64,
}

#[derive(Deserialize)]
struct Reference {
    fixture: String,
    geometry: Bars,
    frequencies_hz: [f64; 3],
    voxel_size_um: f64,
    impedance_ohm: [[[Entry; 2]; 2]; 3],
}

pub fn reference() -> Option<[Matrix2<Complex64>; 3]> {
    let Some(path) = std::env::var_os("FASTERHENRY_PYPEEC_COUPLED_REFERENCE") else {
        eprintln!("Set FASTERHENRY_PYPEEC_COUPLED_REFERENCE to run the coupled PyPEEC gate");
        return None;
    };
    let file = std::fs::File::open(&path).unwrap_or_else(|e| panic!("{path:?}: {e}"));
    let reference: Reference = serde_json::from_reader(file).unwrap();
    assert_eq!(reference.fixture, "coupled");
    assert_eq!(reference.geometry, bars(), "coupled fixture geometry");
    assert_eq!(
        reference.frequencies_hz, FREQUENCIES,
        "coupled frequency sweep"
    );
    assert_eq!(reference.voxel_size_um, 1.0, "coupled voxel pitch in µm");
    Some(
        reference
            .impedance_ohm
            .map(|rows| Matrix2::from_fn(|i, j| Complex64::new(rows[i][j].re, rows[i][j].im))),
    )
}

pub fn check(label: &str, got: f64, want: f64, relative: f64, absolute: f64) {
    let bound = absolute.max(relative * want.abs());
    assert!(
        (got - want).abs() <= bound,
        "{label}: got {got:e}, reference {want:e}, allowed error {bound:e}"
    );
}
