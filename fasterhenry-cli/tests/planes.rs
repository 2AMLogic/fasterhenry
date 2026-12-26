//! JSON plane declarations through the same solve paths as a deck.

use fasterhenry::geometry::NodeId;
use fasterhenry::{Solver, SolverChoice};
use fasterhenry_cli::{
    assemble_system, read_inputs, run, run_reporting_with, run_with_currents, solver_for, Problem,
};
use serde_json::{json, Value};
use std::path::Path;

fn document() -> Value {
    serde_json::from_str(include_str!("data/plane.json")).unwrap()
}

fn dense(problem: &Problem) -> fasterhenry::SweepResult {
    run_reporting_with(problem, None, SolverChoice::Dense)
        .unwrap()
        .0
}

fn port_on_plane() -> Value {
    json!({
        "geometry": {"nodes": [
            {"x": 0.0005, "y": 0.0005, "z": 0},
            {"x": 0.0055, "y": 0.0005, "z": 0}
        ]},
        "planes": [{
            "name": "sheet", "lo": [0,0], "hi": [0.006,0.003],
            "z_top": 0, "thickness": 3.5e-5, "sigma": 5.8e7, "nx": 6, "ny": 3
        }],
        "plane_connections": [{"node": 0, "plane": "sheet"}, {"node": 1, "plane": "sheet"}],
        "ports": [{"positive": 0, "negative": 1}],
        "discretization": {"per_segment": []},
        "frequencies_hz": [0, 1e7]
    })
}

#[test]
fn dense_impedance_matches_plane_decks() {
    // The two corner-point decks include in-plane nodes and an .equiv.
    // The decay decks refine a wider rectangle with the same cell counts.
    for (deck, lo, hi) in [
        ("plane_fasthenry.inp", 0.004, 0.006),
        ("plane_extension.inp", 0.004, 0.006),
        ("plane_decay_rect.inp", 0.003, 0.007),
        ("plane_decay_extension.inp", 0.003, 0.007),
    ] {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/data")
            .join(deck);
        let reference = dense(&read_inputs(&path).unwrap());
        let mut doc = document();
        doc["planes"][0]["contacts"][0]["lo"][0] = json!(lo);
        doc["planes"][0]["contacts"][0]["hi"][0] = json!(hi);
        let result = dense(&serde_json::from_value(doc).unwrap());
        assert_eq!(result.frequencies_hz, reference.frequencies_hz);
        assert_eq!(result.impedance_ohm.len(), reference.impedance_ohm.len());
        assert_eq!(
            result.provenance.counts.segments,
            reference.provenance.counts.segments
        );
        for (z, expected) in result.impedance_ohm.iter().zip(&reference.impedance_ohm) {
            let relative = (z - expected).norm() / expected.norm();
            assert!(relative <= 1e-9, "{deck}: relative error {relative:e}");
        }
    }
}

#[test]
fn a_via_joins_two_named_planes_in_either_order() {
    let mut doc = document();
    let mut upper = doc["planes"][0].clone();
    upper["name"] = json!("upper");
    upper["z_top"] = json!(0.0005175);
    doc["planes"] = json!([upper, doc["planes"][0]]);
    // One via joins the planes on the left. Measure between their right edges.
    doc["geometry"]["segments"].as_array_mut().unwrap().pop();
    doc["plane_connections"] = json!([
        {"node": 0, "plane": "upper"}, {"node": 2, "plane": "upper"},
        {"node": 1, "plane": "ground"}, {"node": 3, "plane": "ground"}
    ]);
    doc["ports"] = json!([{"positive": 2, "negative": 3}]);
    let result = dense(&serde_json::from_value(doc.clone()).unwrap());
    assert_eq!(result.provenance.counts.segments, 1 + 2 * 36);
    doc["planes"].as_array_mut().unwrap().reverse();
    let reversed = dense(&serde_json::from_value(doc).unwrap());
    for (a, b) in result.impedance_ohm.iter().zip(&reversed.impedance_ohm) {
        assert!((a - b).norm() < 1e-9 * a.norm());
    }
}

#[test]
fn moving_a_port_changes_resistance_and_a_patch_redirects_it() {
    let mut doc = port_on_plane();
    let solve = |doc: &Value| {
        run(&serde_json::from_value(doc.clone()).unwrap(), None)
            .unwrap()
            .without_timing()
    };
    let far = solve(&doc);
    doc["geometry"]["nodes"][1]["x"] = json!(0.0025);
    let near = solve(&doc);
    assert!(near.resistance(0)[(0, 0)] < 0.9 * far.resistance(0)[(0, 0)]);

    // The patch selects the original terminal even with the node still at 2.5 mm.
    doc["planes"][0]["equipotentials"] = json!([{"lo": [0.005,0], "hi": [0.006,0.001]}]);
    doc["plane_connections"][1]["equipotential"] = json!(0);
    assert_eq!(solve(&doc), far);
}

#[test]
fn holes_grading_and_tied_cells_round_trip_and_reject_typos() {
    let mut doc = document();
    let plane = &mut doc["planes"][0];
    plane["holes"] = json!([
        plane["holes"][0],
        {"circle": {"centre": [0.005,0.003], "radius": 0.0008}},
        {"point": {"at": [0.009,0.001]}}
    ]);
    plane["contacts"][0]["ratio"] = json!([2, 1.5]);
    plane["equipotentials"] = json!([{"lo": [0,0], "hi": [0.004,0.002]}]);
    doc["plane_connections"][0]["equipotential"] = json!(0);
    let problem: Problem = serde_json::from_value(doc.clone()).unwrap();
    let text = serde_json::to_string(&problem).unwrap();
    let parsed: Problem = serde_json::from_str(&text).unwrap();
    assert_eq!(problem, parsed);
    assert_eq!(parsed.planes[0].plane.holes.len(), 3);
    assert_eq!(parsed.planes[0].plane.contacts[0].ratio, [2.0, 1.5]);
    assert_eq!(parsed.planes[0].plane.equipotentials.len(), 1);
    dense(&parsed);
    for path in [
        "/planes/0",
        "/planes/0/holes/0/rect",
        "/planes/0/holes/1/circle",
        "/planes/0/holes/2/point",
        "/planes/0/contacts/0",
        "/planes/0/equipotentials/0",
        "/plane_connections/0",
    ] {
        let mut bad = doc.clone();
        bad.pointer_mut(path).unwrap()["typo"] = json!(1);
        let err = serde_json::from_value::<Problem>(bad).unwrap_err();
        assert!(err.to_string().contains("typo"), "{path}: {err}");
    }
}

#[test]
fn bad_connections_are_refused_before_assembly() {
    let mut doc = port_on_plane();
    doc["planes"][0]["holes"] = json!([{"point": {"at": [0.0015,0.0005]}}]);
    doc["planes"][0]["equipotentials"] = json!([{"lo": [0.001,0], "hi": [0.002,0.001]}]);
    for (path, value, reason) in [
        ("/planes", json!([]), "unknown plane 'sheet'"),
        (
            "/planes",
            json!([doc["planes"][0], doc["planes"][0]]),
            "duplicate plane name 'sheet'",
        ),
        (
            "/plane_connections/0/plane",
            json!("other"),
            "unknown plane 'other'",
        ),
        (
            "/plane_connections/0/node",
            json!(2),
            "unknown declared node 2",
        ),
        (
            "/plane_connections/0/node",
            json!(1),
            "multiple plane connections",
        ),
        (
            "/geometry/nodes/0/x",
            json!(0.012),
            "outside the plane footprint",
        ),
        ("/geometry/nodes/0/x", json!(0.0017), "removed cell"),
        (
            "/plane_connections/0",
            json!({"plane":"sheet","node":0,"equipotential":0}),
            "covers no live cell",
        ),
        (
            "/plane_connections/0",
            json!({"plane":"sheet","node":0,"equipotential":1}),
            "out of range",
        ),
        ("/ports/0/positive", json!(2), "port 0 refers to node 2"),
        ("/planes/0/nx", json!(1000000000), "cell limit"),
    ] {
        let mut bad = doc.clone();
        *bad.pointer_mut(path).unwrap() = value;
        let invalid = serde_json::from_value(bad).unwrap();
        let err = solver_for(&invalid, SolverChoice::Auto).unwrap_err();
        assert!(err.contains(reason), "{path}: {err}");
        assert_eq!(run(&invalid, None).unwrap_err(), err);
        assert_eq!(
            assemble_system(&invalid, SolverChoice::Dense)
                .err()
                .unwrap(),
            err
        );
    }
}

#[test]
fn shared_edges_touching_live_cells_are_valid_but_collapsed_segments_are_not() {
    let mut doc = port_on_plane();
    doc["planes"][0]["holes"] = json!([{"point":{"at":[0.0005,0.0005]}}]);
    doc["geometry"]["nodes"][0]["x"] = json!(0.001);
    dense(&serde_json::from_value(doc.clone()).unwrap());
    doc["geometry"]["nodes"][1]["x"] = json!(0.0015);
    doc["geometry"]["segments"] = json!([{"a":0,"b":1,"width":2e-4,"height":2e-4,"sigma":5.8e7}]);
    doc["discretization"] = json!({"uniform":{"nw":1,"nh":1}});
    let err = run(&serde_json::from_value(doc).unwrap(), None).unwrap_err();
    assert!(
        err.contains("segment 0") && err.contains("zero length"),
        "{err}"
    );
}

#[test]
fn all_schemes_preserve_wire_grids_and_leave_one_filament_per_bar() {
    let mut doc = document();
    doc["planes"][0]["sigma"] = json!(1.7e7);
    doc["conductivity"] = json!({
        "temperature_k": 358.15, "reference_temperature_k": 293.15,
        "segments": [{"material":"cu", "alpha_per_k":0.003947}, null]
    });
    let grid = json!({"nw": 3, "nh": 1, "width_ratio": 2, "height_ratio": 1});
    for scheme in [
        json!({"uniform": {"nw": 2, "nh": 1}}),
        json!({"graded": {"nw": 3, "nh": 1, "ratio": 2}}),
        json!({"per_segment": [{"nw": 2, "nh": 1}, {"nw": 1, "nh": 3}]}),
        json!({"per_segment_graded": [grid, grid]}),
        json!({"skin_depth": {"frequency_hz": 1e6, "target_skin_depths": 1, "ratio": 2, "max_per_axis": 8}}),
    ] {
        doc["discretization"] = scheme;
        let problem: Problem = serde_json::from_value(doc.clone()).unwrap();
        let mut wires = problem.clone();
        fasterhenry_cli::materials::apply_conductivity(&mut wires).unwrap();
        let count = wires
            .discretization
            .filament_count(&wires.geometry)
            .unwrap();
        let system = assemble_system(&problem, SolverChoice::Dense).unwrap();
        assert_eq!(system.filaments().len(), count + 36);
        assert_eq!(
            system.filaments()[0].sigma(),
            wires.geometry.segment_defs()[0].sigma
        );
        assert!(system.filaments()[count..]
            .iter()
            .all(|f| f.sigma() == 1.7e7));
    }
}

#[test]
fn generated_segments_cannot_absorb_extra_list_entries() {
    for (key, value, reason) in [
        (
            "coupling",
            json!({"segment_groups": ["bar"]}),
            "segment groups",
        ),
        (
            "discretization",
            json!({"per_segment": [{"nw":1,"nh":1}]}),
            "filament counts",
        ),
        (
            "discretization",
            json!({"per_segment_graded": [
                {"nw":1,"nh":1,"width_ratio":1,"height_ratio":1}
            ]}),
            "filament counts",
        ),
        (
            "conductivity",
            json!({"temperature_k":300,"reference_temperature_k":300,"segments":[null]}),
            "segment assignments",
        ),
    ] {
        let mut doc = port_on_plane();
        doc[key] = value;
        let problem = serde_json::from_value(doc).unwrap();
        let err = run(&problem, None).unwrap_err();
        assert!(err.contains(reason), "{key}: {err}");
    }
}

#[test]
fn solver_selection_and_currents_include_the_bars() {
    let mut doc = port_on_plane();
    let problem: Problem = serde_json::from_value(doc.clone()).unwrap();
    let mut csv = Vec::new();
    let (sweep, _, _) = run_with_currents(&problem, None, SolverChoice::Auto, &mut csv).unwrap();
    let bars = 5 * 3 + 6 * 2;
    assert_eq!(sweep.provenance.counts.filaments, bars);
    assert_eq!(
        String::from_utf8(csv).unwrap().lines().count(),
        1 + 2 * bars
    );
    let iterative = assemble_system(&problem, SolverChoice::Iterative).unwrap();
    assert_eq!(iterative.filaments().len(), bars);
    doc["planes"][0]["nx"] = json!(100);
    doc["planes"][0]["ny"] = json!(100);
    let large = serde_json::from_value(doc).unwrap();
    assert_eq!(
        solver_for(&large, SolverChoice::Auto).unwrap(),
        Solver::Iterative
    );
}

/// A document with a 6 × 3 cell plane under four declared nodes: node 0 on
/// cell (0, 0), node 1 on cell (1, 2), node 2 on cell (5, 0), all three
/// connected to the plane, and a via (node 2 to node 3) above the last.
fn tied_document(ties: serde_json::Value) -> Value {
    json!({
        "geometry": {
            "nodes": [
                {"x": 0.0005, "y": 0.0005, "z": 0},
                {"x": 0.0015, "y": 0.0025, "z": 0},
                {"x": 0.0055, "y": 0.0005, "z": 0},
                {"x": 0.0055, "y": 0.0005, "z": 0.001}
            ],
            "segments": [{"a": 2, "b": 3, "width": 1e-4, "height": 1e-4, "sigma": 5.8e7}],
            "ties": ties
        },
        "planes": [{
            "name": "sheet", "lo": [0,0], "hi": [0.006,0.003],
            "z_top": 0, "thickness": 3.5e-5, "sigma": 5.8e7, "nx": 6, "ny": 3
        }],
        "plane_connections": [
            {"node": 0, "plane": "sheet"},
            {"node": 1, "plane": "sheet"},
            {"node": 2, "plane": "sheet"}
        ],
        "ports": [{"positive": 3, "negative": 0}],
        "discretization": {"uniform": {"nw": 1, "nh": 1}},
        "frequencies_hz": [0, 1e7]
    })
}

/// A `ties` entry follows its nodes through their plane connections: each
/// end becomes the plane node its declared node was attached to, and the
/// tie still reaches the solve. One whose ends land on the same plane node
/// is that node already, and is dropped.
#[test]
fn ties_follow_their_nodes_onto_the_plane() {
    let problem: Problem = serde_json::from_value(tied_document(json!([[0, 1], [2, 3]]))).unwrap();
    let (resolved, _) = problem.resolved().unwrap();
    // The cells follow the four declared nodes, cell (i, j) being node
    // 4 + 3i + j: (0, 0) = 4, (1, 2) = 9, (5, 0) = 19.
    assert_eq!(
        resolved.geometry.ties(),
        &[[NodeId(4), NodeId(9)], [NodeId(19), NodeId(3)]]
    );
    assert_eq!(resolved.ports[0].negative, NodeId(4));
    assert_eq!(resolved.geometry.segment_defs()[0].a, NodeId(19));

    // The tie across the plane is live in the solve.
    let tied = dense(&problem);
    let untied: Problem = serde_json::from_value(tied_document(json!([]))).unwrap();
    let control = dense(&untied);
    assert!(
        (tied.impedance_ohm[1][(0, 0)] - control.impedance_ohm[1][(0, 0)]).norm()
            > 1e-6 * control.impedance_ohm[1][(0, 0)].norm()
    );

    // A tie to another node on cell (0, 0) collapses onto that cell's node.
    let mut doc = tied_document(json!([[0, 4]]));
    doc["geometry"]["nodes"]
        .as_array_mut()
        .unwrap()
        .push(json!({"x": 0.0008, "y": 0.0005, "z": 0}));
    doc["plane_connections"]
        .as_array_mut()
        .unwrap()
        .push(json!({"node": 4, "plane": "sheet"}));
    let collapsed: Problem = serde_json::from_value(doc).unwrap();
    let (resolved, _) = collapsed.resolved().unwrap();
    assert!(resolved.geometry.ties().is_empty());
    assert_eq!(
        dense(&collapsed).impedance_ohm,
        control.impedance_ohm,
        "a collapsed tie solves as no tie"
    );
}
