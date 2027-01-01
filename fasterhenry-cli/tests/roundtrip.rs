//! Round-trip validation: the self-authored two-turn spiral as an `.inp`
//! deck (`tests/data/spiral.inp`) and as the equivalent JSON problem
//! document (`tests/data/spiral.json`) must produce identical sweeps.

use fasterhenry::{Solver, SolverChoice, DENSE_PATH_MAX_FILAMENTS};
use fasterhenry_cli::inp::ParseOptions;
use fasterhenry_cli::materials::{effective_conductivity, SizeModel};
use fasterhenry_cli::{
    read_inputs, read_inputs_with, run, run_reporting_with, run_with_currents, solver_for,
};
use std::path::PathBuf;

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data")
        .join(name)
}

#[test]
fn spiral_inp_and_json_agree_bitwise() {
    let from_inp = read_inputs(&fixture("spiral.inp")).expect("deck parses");
    let from_json = read_inputs(&fixture("spiral.json")).expect("document parses");

    // The same problem, field by field — the deck's .equiv-compacted node
    // list, aliased port, per-segment overrides and unit-converted sigma
    // all line up with the SI document.
    assert_eq!(from_inp.geometry, from_json.geometry);
    assert_eq!(from_inp.ports, from_json.ports);
    assert_eq!(from_inp.discretization, from_json.discretization);
    assert_eq!(from_inp.frequencies_hz, from_json.frequencies_hz);

    let z_from_inp = run(&from_inp, None).expect("inp solve");
    let z_from_json = run(&from_json, None).expect("json solve");
    assert_eq!(
        z_from_inp.without_timing(),
        z_from_json.without_timing(),
        "the .inp deck and the JSON document must produce identical sweeps"
    );
}

#[test]
fn spiral_result_is_physical() {
    let problem = read_inputs(&fixture("spiral.inp")).unwrap();
    let result = run(&problem, None).unwrap();
    assert_eq!(result.frequencies_hz.len(), 4);

    let dc = run(&problem, Some(vec![0.0])).unwrap();
    // DC is a positive resistance, exactly real.
    assert_eq!(dc.impedance_ohm[0][(0, 0)].im, 0.0);
    assert!(dc.impedance_ohm[0][(0, 0)].re > 0.0);

    // A 2-turn 4 mm square spiral of 0.2 mm copper: a few tens of nH at RF
    // (order-of-magnitude sanity, not a reference value).
    let rf = &result.impedance_ohm[3];
    let omega = std::f64::consts::TAU * result.frequencies_hz[3];
    let inductance = rf[(0, 0)].im / omega;
    assert!(
        (5e-9..=200e-9).contains(&inductance),
        "spiral inductance {inductance:.3e} H outside the physical range"
    );
    // The skin effect raises the real part above DC.
    assert!(rf[(0, 0)].re > dc.impedance_ohm[0][(0, 0)].re);
}

#[test]
fn frequency_override_replaces_the_sweep() {
    let problem = read_inputs(&fixture("spiral.inp")).unwrap();
    let result = run(&problem, Some(vec![1e6])).unwrap();
    assert_eq!(result.frequencies_hz, vec![1e6]);
    let doubled = run(&problem, Some(vec![1e6, 1e6])).unwrap();
    assert_eq!(doubled.frequencies_hz, vec![1e6, 1e6]);
}

#[test]
fn mat4_file_carries_the_whole_sweep() {
    let problem = read_inputs(&fixture("spiral.inp")).unwrap();
    let result = run(&problem, Some(vec![0.0, 1e6])).unwrap();
    let mut bytes = Vec::new();
    fasterhenry_cli::mat::write_zc_mat(&mut bytes, &result).unwrap();
    // freqs (1x2 real) + Zc_1, Zc_2 (1x1 complex): each record is a
    // 20-byte header + the exact name bytes; data 2*8 for freqs and
    // (8+8) per Zc_k. 41 + 40 + 40.
    assert_eq!(bytes.len(), 41 + 40 + 40);
    // mopt = 0 and imagf as declared for every record.
    assert_eq!(&bytes[0..4], &0i32.to_le_bytes());
    assert_eq!(&bytes[41..45], &0i32.to_le_bytes());
    assert_eq!(&bytes[81..85], &0i32.to_le_bytes());
    assert_eq!(&bytes[12..16], &0i32.to_le_bytes()); // imagf of freqs
    assert_eq!(&bytes[53..57], &1i32.to_le_bytes()); // imagf of Zc_1
    assert_eq!(&bytes[20..25], b"freqs");
}

#[test]
fn spice_subcircuit_stamps_r_and_l() {
    let problem = read_inputs(&fixture("spiral.inp")).unwrap();
    let result = run(&problem, Some(vec![1e6])).unwrap();
    let text = fasterhenry_cli::spice::write_spice_subckt(&result, 0, "spiral");
    assert!(text.contains(".subckt spiral p1 n1"));
    assert!(text.contains(".ends spiral"));
    assert!(text.contains("L1 p1 a0_0 "));
    assert!(text.contains("vsense1 a0_1 n1 0"));
    assert!(text.contains("H1_1 a0_0 a0_1 vsense1 "));
    // One port: no K lines.
    assert!(!text.contains("\nK"));

    // A coupled two-port fixture exercises the K stamp.
    use fasterhenry::geometry::{Geometry, Node, NodeId, SegmentDef};
    use fasterhenry::mesh::Port;
    use fasterhenry::solve::{Discretization, Subdivision};
    let um = 1e-6;
    let mut nodes = Vec::new();
    for point in [
        [0.0, 0.0, 0.0],
        [100.0 * um, 0.0, 0.0],
        [10.0 * um, 10.0 * um, 0.0],
        [10.0 * um, -100.0 * um - 10.0 * um, 0.0],
    ] {
        nodes.push(Node::new(point[0], point[1], point[2]));
    }
    let geometry = Geometry::from_parts(
        nodes,
        vec![
            SegmentDef::new(NodeId(0), NodeId(1), 5.0 * um, 2.0 * um, 5.8e7),
            SegmentDef::new(NodeId(2), NodeId(3), 5.0 * um, 2.0 * um, 5.8e7),
        ],
    )
    .unwrap();
    let coupled = fasterhenry_cli::Problem {
        geometry,
        planes: vec![],
        plane_connections: vec![],
        ports: vec![
            Port::new(NodeId(0), NodeId(1)),
            Port::new(NodeId(2), NodeId(3)),
        ],
        discretization: Discretization::Uniform(Subdivision::new(2, 2)),
        coupling: fasterhenry::Coupling::all_pairs(),
        conductivity: None,
        frequencies_hz: vec![],
    };
    let result = run(&coupled, Some(vec![1e6])).unwrap();
    let text = fasterhenry_cli::spice::write_spice_subckt(&result, 0, "twobar");
    assert!(text.contains("K1_2 L1 L2 "));
}

#[test]
fn json_document_rejects_unknown_fields() {
    let text = std::fs::read_to_string(fixture("spiral.json")).unwrap();
    let typo = text.replace("\"ports\":", "\"freq\": [1e6], \"ports\":");
    let error = serde_json::from_str::<fasterhenry_cli::Problem>(&typo).unwrap_err();
    assert!(error.to_string().contains("freq"), "{error}");
}

/// An empty port list or an empty frequency list is a named error, and it is
/// the *same* named error from both solve entry points: `run` (via
/// [`fasterhenry_cli::run_reporting_with`]) and
/// [`fasterhenry_cli::run_with_currents`] share one input-guard preamble, so
/// `fasterhenry run` and `fasterhenry run --currents` cannot drift apart on
/// what they tell the user about an underspecified deck (issue #368).
#[test]
fn missing_ports_and_frequencies_are_clear_errors() {
    let mut problem = read_inputs(&fixture("spiral.inp")).unwrap();

    // The `--currents` path takes the same guards, and takes them before it
    // writes anything: a rejected problem leaves the CSV sink untouched, not
    // holding a lone header row.
    let currents = |problem: &fasterhenry_cli::Problem| {
        let mut csv = Vec::new();
        let error = run_with_currents(problem, None, SolverChoice::Auto, &mut csv)
            .expect_err("an underspecified problem cannot sweep");
        assert!(csv.is_empty(), "guard fires before the CSV header");
        error
    };

    problem.ports.clear();
    assert!(run(&problem, None).unwrap_err().contains("no ports"));
    assert!(currents(&problem).contains("no ports"));

    problem.frequencies_hz.clear();
    assert!(run(&problem, None).unwrap_err().contains("no frequencies"));
    assert!(currents(&problem).contains("no frequencies"));
}

use fasterhenry::geometry::{Geometry, Node, NodeId, SegmentDef};
use fasterhenry::mesh::Port;
use fasterhenry::solve::{Discretization, Subdivision};

/// The deck path and the library-API path build identical trace-over-plane
/// systems: same plane mesh, same snapped vias, same Z — bit for bit.
#[test]
fn plane_deck_matches_the_api_fixture() {
    use fasterhenry::plane::GroundPlane;
    use fasterhenry::solve::solve;

    let deck = read_inputs_from_text(
        "\
.units mm
.default sigma=5.8e4
Gp 0 -3 0 10 3 0 0.035 nx=20 ny=6
n1 x=1 y=0 z=0.5
n2 x=9 y=0 z=0.5
n3 x=1 y=0 z=0
n4 x=9 y=0 z=0
e1 n1 n2 w=0.2 h=0.035 nwinc=2
e2 n1 n3 w=0.2 h=0.035
e3 n2 n4 w=0.2 h=0.035
.external n1 n2
.freq fmin=1e9 fmax=1e9 ndec=1
.end
",
    )
    .expect("deck parses");

    // The same system through the library API directly.
    // Values computed exactly as the deck computes them (mm * 1e-3,
    // sigma / unit): a 1-ulp difference anywhere breaks bit equality.
    let (w, t, sigma) = (0.2 * 1e-3, 0.035 * 1e-3, 5.8e4 / 1e-3);
    let mut api = Geometry::new();
    let plane = GroundPlane {
        lo: [0.0, -3.0e-3],
        hi: [10.0e-3, 3.0e-3],
        z_top: 0.0,
        thickness: t,
        nx: 20,
        ny: 6,
        sigma,
        holes: Vec::new(),
        contacts: Vec::new(),
        equipotentials: Vec::new(),
    };
    let centres = plane.build_into(&mut api).unwrap();
    // Positions computed exactly as the deck computes them (mm * 1e-3):
    // a 1-ulp difference flips the snap tie at x = 9 mm.
    let (xa, xb, zt) = (1.0 * 1e-3, 9.0 * 1e-3, 0.5 * 1e-3);
    let snap_a = plane.attach(&centres, [xa, 0.0, 0.0]).unwrap();
    let snap_b = plane.attach(&centres, [xb, 0.0, 0.0]).unwrap();
    let a = NodeId(api.add_node(Node::new(xa, 0.0, zt)).unwrap().0);
    let b = NodeId(api.add_node(Node::new(xb, 0.0, zt)).unwrap().0);
    // Deck order: trace (e1), then the vias (e2, e3).
    api.add_segment(SegmentDef::new(a, b, w, t, sigma)).unwrap();
    for (top, bottom) in [(a, snap_a), (b, snap_b)] {
        api.add_segment(SegmentDef::new(top, bottom, w, t, sigma))
            .unwrap();
    }
    let mut subdivisions = vec![Subdivision::new(1, 1); api.segment_count()];
    subdivisions[api.segment_count() - 3] = Subdivision::new(2, 1);
    let api_result = solve(
        &api,
        &[Port::new(a, b)],
        &Discretization::PerSegment(subdivisions),
        &[1e9],
    )
    .unwrap();

    let deck_result = run(&deck, None).unwrap();
    assert_eq!(deck_result.frequencies_hz, api_result.frequencies_hz);
    let z_deck = deck_result.impedance_ohm[0][(0, 0)];
    let z_api = api_result.impedance_ohm[0][(0, 0)];
    assert_eq!(z_deck, z_api, "deck and API paths must agree bit for bit");
    let counts = &deck_result.provenance.counts;
    assert_eq!(counts.segments, 20 * 6 * 2 - 20 - 6 + 3, "plane bars + 3");
    assert_eq!(
        counts.nodes,
        20 * 6 + 2,
        "cells + trace nodes; via nodes snapped away"
    );
}

/// A `.contact` region grades the deck's plane exactly as the library API
/// does: same graded mesh, same snapped vias, same Z — bit for bit.
#[test]
fn contact_region_deck_matches_the_api_fixture() {
    use fasterhenry::plane::{ContactRegion, GroundPlane};
    use fasterhenry::solve::solve;

    let deck = read_inputs_from_text(
        "\
.units mm
.default sigma=5.8e4
Gp 0 -3 0 10 3 0 0.035 nx=10 ny=4
.contact Gp 0.75 -0.25 1.25 0.25 nx=2 ny=2 ratio=2
.contact Gp 8.75 -0.25 9.25 0.25 nx=2 ny=2 ratio=2
n1 x=1 y=0 z=0.5
n2 x=9 y=0 z=0.5
n3 x=1 y=0 z=0
n4 x=9 y=0 z=0
e1 n1 n2 w=0.2 h=0.035
e2 n1 n3 w=0.2 h=0.035
e3 n2 n4 w=0.2 h=0.035
.external n1 n2
.freq fmin=1e9 fmax=1e9 ndec=1
.end
",
    )
    .expect("deck parses");

    // The same plane through the library API. Every coordinate is written
    // exactly as the deck computes it (mm * 1e-3): a 1-ulp difference
    // moves a cell edge and breaks bit equality.
    let (w, t, sigma) = (0.2 * 1e-3, 0.035 * 1e-3, 5.8e4 / 1e-3);
    let mut api = Geometry::new();
    let plane = GroundPlane {
        lo: [0.0, -3.0 * 1e-3],
        hi: [10.0 * 1e-3, 3.0 * 1e-3],
        z_top: 0.0,
        thickness: t,
        nx: 10,
        ny: 4,
        sigma,
        holes: Vec::new(),
        contacts: vec![
            ContactRegion::new(
                [0.75 * 1e-3, -0.25 * 1e-3],
                [1.25 * 1e-3, 0.25 * 1e-3],
                [2, 2],
                2.0,
            ),
            ContactRegion::new(
                [8.75 * 1e-3, -0.25 * 1e-3],
                [9.25 * 1e-3, 0.25 * 1e-3],
                [2, 2],
                2.0,
            ),
        ],
        equipotentials: Vec::new(),
    };
    let mesh = plane.mesh().unwrap();
    let centres = plane.build_into(&mut api).unwrap();
    let (xa, xb, zt) = (1.0 * 1e-3, 9.0 * 1e-3, 0.5 * 1e-3);
    let snap_a = plane.attach(&centres, [xa, 0.0, 0.0]).unwrap();
    let snap_b = plane.attach(&centres, [xb, 0.0, 0.0]).unwrap();
    let a = NodeId(api.add_node(Node::new(xa, 0.0, zt)).unwrap().0);
    let b = NodeId(api.add_node(Node::new(xb, 0.0, zt)).unwrap().0);
    api.add_segment(SegmentDef::new(a, b, w, t, sigma)).unwrap();
    for (top, bottom) in [(a, snap_a), (b, snap_b)] {
        api.add_segment(SegmentDef::new(top, bottom, w, t, sigma))
            .unwrap();
    }
    let api_result = solve(
        &api,
        &[Port::new(a, b)],
        &Discretization::Uniform(Subdivision::SINGLE),
        &[1e9],
    )
    .unwrap();

    let deck_result = run(&deck, None).unwrap();
    assert_eq!(
        deck_result.impedance_ohm[0][(0, 0)],
        api_result.impedance_ohm[0][(0, 0)],
        "deck and API paths must agree bit for bit"
    );
    let counts = &deck_result.provenance.counts;
    assert_eq!(counts.segments, mesh.bars() + 3, "graded plane bars + 3");
    assert_eq!(counts.nodes, mesh.nx() * mesh.ny() + 2);

    // The grading is real: 0.25 mm cells under the landings against a
    // 1 mm background cell, and the via snaps within half a fine cell.
    let finest = (0..mesh.nx()).map(|i| mesh.dx(i)).fold(f64::MAX, f64::min);
    let coarsest = (0..mesh.nx()).map(|i| mesh.dx(i)).fold(0.0, f64::max);
    assert!((finest - 0.25 * 1e-3).abs() < 1e-12, "finest cell {finest}");
    assert!(
        coarsest > 3.0 * finest && coarsest <= 1e-3 + 1e-12,
        "far field {coarsest} relaxes to the 1 mm background cell"
    );
    let landing = api.nodes()[snap_a.0];
    assert!((landing.x - xa).abs() <= 0.125e-3 + 1e-12);
    assert!((landing.y).abs() <= 0.125e-3 + 1e-12);

    // A region naming a plane that was never declared is an error, like
    // the `.hole` path it follows.
    let error = read_inputs_from_text(
        "\
.units mm
.default sigma=5.8e4
Gp 0 0 0 10 6 0 0.035 nx=5 ny=3
.contact Gq 4 2 6 4
.end
",
    )
    .unwrap_err();
    assert!(
        error.contains("'.contact' names unknown ground plane 'Gq'"),
        "{error}"
    );
}

/// The FastHenry corner-point `G` grammar and this crate's own extension
/// grammar are two spellings of one plane: the self-authored fixture pair
/// `plane_fasthenry.inp` / `plane_extension.inp` — same mesh, same hole,
/// same contact region, same two via landings — must produce the same
/// geometry and the same `Z(ω)`.
///
/// The fixtures also cover the two ways a deck reaches a plane from the
/// FastHenry syntax: one via references an in-plane node directly, the
/// other joins its own node to one with `.equiv`.
#[test]
fn fasthenry_and_extension_plane_syntax_agree() {
    let fasthenry = read_inputs(&fixture("plane_fasthenry.inp")).expect("FastHenry-form deck");
    let extension = read_inputs(&fixture("plane_extension.inp")).expect("extension-form deck");

    // Same plane mesh, same snapped landings, same declared nodes: the two
    // grammars build one geometry, not two similar ones.
    assert_eq!(fasthenry.geometry, extension.geometry);
    assert_eq!(fasthenry.ports, extension.ports);
    assert_eq!(fasthenry.discretization, extension.discretization);
    assert_eq!(fasthenry.frequencies_hz, extension.frequencies_hz);

    let z_fasthenry = run(&fasthenry, None).expect("FastHenry-form solve");
    let z_extension = run(&extension, None).expect("extension-form solve");
    assert_eq!(
        z_fasthenry.frequencies_hz, z_extension.frequencies_hz,
        "the two fixtures declare the same sweep"
    );
    for (index, (from_fh, from_ext)) in z_fasthenry
        .impedance_ohm
        .iter()
        .zip(&z_extension.impedance_ohm)
        .enumerate()
    {
        let (a, b) = (from_fh[(0, 0)], from_ext[(0, 0)]);
        let scale = a.norm().max(b.norm()).max(f64::MIN_POSITIVE);
        assert!(
            (a - b).norm() / scale < 1e-12,
            "frequency {index}: Z differs between the two plane syntaxes ({a} vs {b})"
        );
    }
    // Identical inputs through one deterministic solver: bit for bit, too.
    assert_eq!(
        z_fasthenry.without_timing(),
        z_extension.without_timing(),
        "the two plane syntaxes must produce identical sweeps"
    );
}

/// A `contact decay_rect` clause and this crate's `.contact` directive are
/// two spellings of one graded contact region: the self-authored fixture
/// pair `plane_decay_rect.inp` / `plane_decay_extension.inp` — same plane,
/// same hole, same two via landings, and a region the one deck states as a
/// centre plus widths plus cell sizes and the other as corners plus a cell
/// count and a ratio — must produce the same geometry and the same `Z(ω)`.
///
/// The fixture's numbers are the ones where the two spellings coincide
/// exactly: a 4 × 2 mm rectangle wanting cells no larger than 2 × 1 mm is
/// 2 × 2 fine cells, and `1/(1 − cell/width)` is 2 on both axes.
#[test]
fn decay_rect_and_contact_directive_agree() {
    let decay = read_inputs(&fixture("plane_decay_rect.inp")).expect("decay_rect deck");
    let contact = read_inputs(&fixture("plane_decay_extension.inp")).expect("`.contact` deck");

    assert_eq!(decay.geometry, contact.geometry);
    assert_eq!(decay.ports, contact.ports);
    assert_eq!(decay.discretization, contact.discretization);
    assert_eq!(decay.frequencies_hz, contact.frequencies_hz);

    // The region is real: the plane is graded well past its 5 × 3
    // background mesh, so this is not two coarse planes agreeing trivially.
    assert!(
        decay.geometry.nodes().len() > 5 * 3,
        "the contact region refines the plane"
    );

    let z_decay = run(&decay, None).expect("decay_rect solve");
    let z_contact = run(&contact, None).expect("`.contact` solve");
    assert_eq!(
        z_decay.frequencies_hz, z_contact.frequencies_hz,
        "the two fixtures declare the same sweep"
    );
    for (index, (from_decay, from_contact)) in z_decay
        .impedance_ohm
        .iter()
        .zip(&z_contact.impedance_ohm)
        .enumerate()
    {
        let (a, b) = (from_decay[(0, 0)], from_contact[(0, 0)]);
        let scale = a.norm().max(b.norm()).max(f64::MIN_POSITIVE);
        assert!(
            (a - b).norm() / scale < 1e-12,
            "frequency {index}: Z differs between decay_rect and .contact ({a} vs {b})"
        );
    }
    assert_eq!(
        z_decay.without_timing(),
        z_contact.without_timing(),
        "the two spellings of one contact region must produce identical sweeps"
    );
}

/// `--fasthenry-compat` end to end through the file reader: the spiral
/// fixture with a prose first line is rejected by default and, in compat
/// mode, reads as exactly the fixture without it.
#[test]
fn fasthenry_compat_reads_prose_first_line_through_read_inputs_with() {
    let original = std::fs::read_to_string(fixture("spiral.inp")).unwrap();
    let path = std::env::temp_dir().join(format!(
        "fasterhenry-compat-{}-spiral.inp",
        std::process::id()
    ));
    std::fs::write(&path, format!("Two-turn spiral, prose title\n{original}")).unwrap();

    let default = read_inputs(&path);
    let compat = read_inputs_with(
        &path,
        ParseOptions {
            fasthenry_compat: true,
        },
    );
    std::fs::remove_file(&path).ok();

    let error = default.expect_err("prose line 1 is rejected by default");
    assert!(error.contains("line 1"), "{error}");
    let compat = compat.expect("compat mode skips the prose title");
    let plain = read_inputs(&fixture("spiral.inp")).unwrap();
    assert_eq!(compat, plain);
}

/// Parse helper for inline deck text (the file-based one needs a path).
fn read_inputs_from_text(text: &str) -> Result<fasterhenry_cli::Problem, String> {
    fasterhenry_cli::inp::parse(text)
        .map(fasterhenry_cli::Problem::from)
        .map_err(|error| error.to_string())
}

#[test]
fn equiv_alone_connects_a_lead_to_a_plane_cell() {
    for join in [".equiv Npad Nlead", ".equiv Nlead Npad"] {
        let problem = read_inputs_from_text(&format!(
            "\
.units mm
.default sigma=5.8e4
Gsheet 0 0 0.0175 4 2 0.0175 0.035 nx=2 ny=1
Npad x=1 y=1 z=0
Nret x=3 y=1 z=0
Nlead x=1 y=1 z=1
Ntop x=1 y=1 z=2
Evia Ntop Nlead w=0.2 h=0.2
{join}
.external Ntop Nret
.freq fmin=1 fmax=1 ndec=1
.end
"
        ))
        .unwrap();
        let geometry = &problem.geometry;
        let via = geometry.segment(1).unwrap();
        assert_eq!(via.b, fasterhenry::Node::new(0.001, 0.001, 0.001));
        let z = run(&problem, None).unwrap().impedance_ohm[0][(0, 0)];
        // There is one path: the via and the sheet's single bar in series.
        let expected_r: f64 = geometry
            .segments()
            .map(|s| s.length() / (s.sigma * s.width * s.height))
            .sum();
        assert!((z.re - expected_r).abs() < 1e-9 * expected_r, "{join}: {z}");
    }
}

/// Two parallel 1 × 1 × 1000 mm copper bars 10 mm apart, along y. With
/// `equiv` empty they carry one port each; otherwise `equiv` joins two of
/// their nodes and a single port spans both bars across x.
fn two_bars_deck(equiv: &str, equiv_first: bool) -> String {
    let bars = "\
E1 N1 N2 w=0.001 h=0.001 nhinc=1 nwinc=1
E2 N3 N4 w=0.001 h=0.001 nhinc=1 nwinc=1
";
    let ports = if equiv.is_empty() {
        ".external N1 N2\n.external N3 N4\n"
    } else {
        ".external N1 N3\n"
    };
    let (before, after) = if equiv_first {
        (format!("{equiv}\n"), String::new())
    } else {
        (String::new(), format!("{equiv}\n"))
    };
    format!(
        "\
.units m
.default sigma=5.8e7
N1 x=-0.005 y=0 z=0
N2 x=-0.005 y=1 z=0
N3 x=0.005 y=0 z=0
N4 x=0.005 y=1 z=0
{before}{bars}{after}{ports}.freq fmin=1 fmax=1 ndec=1
.end
"
    )
}

/// One row of the `--currents` CSV, as numbers.
fn currents_rows(csv: &[u8]) -> Vec<[f64; 12]> {
    String::from_utf8(csv.to_vec())
        .unwrap()
        .lines()
        .skip(1)
        .map(|line| {
            let mut fields = line.split(',').map(|field| field.parse::<f64>().unwrap());
            std::array::from_fn(|_| fields.next().unwrap())
        })
        .collect()
}

/// Issue #541: `.equiv` on two defined nodes joins them electrically and
/// leaves both where they were declared. The report's deck — the two bars
/// shorted by `.equiv N2 N4` — solves as the loop through both bars: the
/// same impedance, to rounding, as the untouched bars with independent
/// ports driven differentially (`Z11 + Z22 − Z12 − Z21`), which is what an
/// ideal tie gives. Each bar carries the full port current between its own
/// end points. Reversing the names, moving the directive, `--fasthenry-compat`
/// and the JSON document all read the same.
#[test]
fn equiv_shorted_bars_solve_as_the_differential_reference() {
    let two_port = read_inputs_from_text(&two_bars_deck("", false)).unwrap();
    assert_eq!(two_port.ports.len(), 2);
    let matrix = &run(&two_port, None).unwrap().impedance_ohm[0];
    let reference = matrix[(0, 0)] + matrix[(1, 1)] - matrix[(0, 1)] - matrix[(1, 0)];
    let reference_l = reference.im / std::f64::consts::TAU;
    // The report's numbers, at 1 Hz.
    assert!(
        (reference.re * 1e3 - 34.4827586).abs() < 1e-4,
        "{}",
        reference.re
    );
    assert!(
        (reference_l * 1e9 - 1239.2843).abs() < 0.1,
        "{reference_l:e}"
    );

    let shorted = |equiv: &str, equiv_first: bool, compat: bool| {
        fasterhenry_cli::inp::parse_with_options(
            &two_bars_deck(equiv, equiv_first),
            ParseOptions {
                fasthenry_compat: compat,
            },
        )
        .map(fasterhenry_cli::Problem::from)
        .unwrap()
    };
    let native = shorted(".equiv N2 N4", false, false);
    assert_eq!(native.geometry.ties().len(), 1);
    assert_eq!(
        native.geometry.nodes().len(),
        4,
        "no end of either bar moved"
    );
    assert_eq!(native.geometry.segments().count(), 2);

    // The join survives the JSON document.
    let document = serde_json::to_string(&native).unwrap();
    assert!(document.contains(r#""ties":[[1,3]]"#), "{document}");
    let from_json: fasterhenry_cli::Problem = serde_json::from_str(&document).unwrap();
    assert_eq!(from_json, native);

    let variants = [
        native,
        from_json,
        shorted(".equiv N4 N2", false, false),
        shorted(".equiv N2 N4", true, false),
        shorted(".equiv N2 N4", false, true),
        shorted(".equiv N4 N2", true, true),
    ];
    for (index, problem) in variants.iter().enumerate() {
        for choice in [SolverChoice::Auto, SolverChoice::Iterative] {
            let mut csv = Vec::new();
            let (sweep, _, _) = run_with_currents(problem, None, choice, &mut csv).unwrap();
            let z = sweep.impedance_ohm[0][(0, 0)];
            let relative = (z - reference).norm() / reference.norm();
            assert!(relative < 1e-9, "variant {index}, {choice:?}: {relative:e}");
            assert!(
                (z.re * 1e3 - 34.4827586).abs() < 1e-4,
                "variant {index}: {}",
                z.re
            );
            assert!(
                (z.im / std::f64::consts::TAU * 1e9 - 1239.2843).abs() < 0.1,
                "variant {index}"
            );

            // 1 A into N1: down the first bar, through the tie, back up the
            // second — one conductor, each filament the whole port current.
            let rows = currents_rows(&csv);
            assert_eq!(rows.len(), 2, "variant {index}, {choice:?}: {rows:?}");
            let [first, second] = [rows[0], rows[1]];
            let near = |actual: f64, expected: f64| (actual - expected).abs() < 1e-9;
            for (row, x, sign) in [(first, -0.005, 1.0), (second, 0.005, -1.0)] {
                assert!(
                    near(row[3], 0.0),
                    "variant {index}: one conductor, got {}",
                    row[3]
                );
                assert!(
                    near(row[4], x) && near(row[5], 0.5) && near(row[6], 0.0),
                    "variant {index}, {choice:?}: centroid {:?}",
                    &row[4..7]
                );
                assert!(
                    near(row[7], sign) && row[8].abs() < 1e-6 && near(row[9], 1.0),
                    "variant {index}, {choice:?}: current {:?}",
                    &row[7..10]
                );
            }
        }
    }
}

/// Two 10 mm traces 200 mm apart in y — twenty times their own extent — one
/// port each, tagged `left` and `right`. `couples` is spliced in as a deck
/// line, so `""` is the deck that declares nothing.
fn two_trace_deck(couples: &str) -> String {
    format!(
        "\
.units mm
.default sigma=5.8e4 z=0 w=0.2 h=0.035
na1 x=0 y=0
na2 x=10 y=0
nb1 x=0 y=200
nb2 x=10 y=200
ea na1 na2 group=left
eb nb1 nb2 group=right
.external na1 na2 A
.external nb1 nb2 B
{couples}
.freq fmin=1e9 fmax=1e9 ndec=1
.end
"
    )
}

/// The three deck states of the knob: absent and `.couples all` are the same
/// all-pairs assembly, bit for bit; a declared clique is too; only an
/// undeclared pair is truncated.
#[test]
fn couples_directive_truncates_only_undeclared_pairs() {
    let default = read_inputs_from_text(&two_trace_deck("")).expect("deck parses");
    assert!(
        default.coupling.is_all_pairs(),
        "a deck with no .couples line must keep today's all-pairs behaviour"
    );
    let full = run(&default, None).unwrap();

    // `.couples all` is the explicit spelling of the same default.
    let all = read_inputs_from_text(&two_trace_deck(".couples all")).expect("deck parses");
    assert!(all.coupling.is_all_pairs());
    assert_eq!(
        run(&all, None).unwrap().without_timing(),
        full.without_timing(),
        "'.couples all' must reproduce the untruncated sweep"
    );

    // Declaring the pair keeps it, so the sweep is again the full one.
    let declared =
        read_inputs_from_text(&two_trace_deck(".couples left right")).expect("deck parses");
    assert!(!declared.coupling.is_all_pairs());
    assert!(declared.coupling.couples("left", "right"));
    assert_eq!(
        run(&declared, None).unwrap().without_timing(),
        full.without_timing(),
        "a declared pair must be computed in full"
    );

    // Naming one group alone isolates it: the mutual term is dropped, and at
    // twenty extents apart the self impedances barely notice.
    let isolated = read_inputs_from_text(&two_trace_deck(".couples left")).expect("deck parses");
    assert!(!isolated.coupling.couples("left", "right"));
    let (truncated, warnings) = fasterhenry_cli::run_reporting(&isolated, None).unwrap();
    assert!(warnings.is_empty(), "20x apart must not warn: {warnings:?}");

    let (z_full, z_truncated) = (&full.impedance_ohm[0], &truncated.impedance_ohm[0]);
    assert!(z_full[(0, 1)].norm() > 0.0);
    assert_eq!(z_truncated[(0, 1)].norm(), 0.0);
    for i in 0..2 {
        let moved = (z_full[(i, i)] - z_truncated[(i, i)]).norm() / z_full[(i, i)].norm();
        assert!(moved < 1e-3, "port {i} self impedance moved by {moved:.3e}");
    }
}

/// Near-by groups still truncate, but the run says so.
#[test]
fn truncating_close_groups_warns() {
    let deck = read_inputs_from_text(
        "\
.units mm
.default sigma=5.8e4 z=0 w=0.2 h=0.035
na1 x=0 y=0
na2 x=10 y=0
nb1 x=0 y=1
nb2 x=10 y=1
ea na1 na2 group=left
eb nb1 nb2 group=right
.external na1 na2 A
.external nb1 nb2 B
.couples left
.freq fmin=1e9 fmax=1e9 ndec=1
.end
",
    )
    .expect("deck parses");
    let (_, warnings) = fasterhenry_cli::run_reporting(&deck, None).unwrap();
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(warnings[0].contains("'left'"), "{}", warnings[0]);
    assert!(warnings[0].contains("'right'"), "{}", warnings[0]);
}

/// The deck-level mistakes the directive can make.
#[test]
fn malformed_couples_directives_are_rejected() {
    for (line, expected) in [
        (".couples typo", "typo"),
        (".couples all left", "no group names"),
        (".couples left left", "twice"),
        (".couples", "expected .couples"),
    ] {
        let error = read_inputs_from_text(&two_trace_deck(line))
            .expect_err("expected '{line}' to be rejected");
        assert!(
            error.contains(expected),
            "'{line}' should mention '{expected}': {error}"
        );
    }
    // `all` and a named clique in one deck contradict each other.
    let error = read_inputs_from_text(&two_trace_deck(".couples all\n.couples left right"))
        .expect_err("conflicting declarations");
    assert!(error.contains("conflicting"), "{error}");
}

/// Three traces, `a`--`b` and `b`--`c` declared coupled on two separate
/// `.couples` lines but `a`--`c` left undeclared: `a` and `c` are reachable
/// only through `b`, so the "is coupled to" relation is not transitive and
/// the deck must be rejected at parse time.
#[test]
fn non_transitive_couples_lines_are_rejected() {
    let deck = "\
.units mm
.default sigma=5.8e4 z=0 w=0.2 h=0.035
na1 x=0 y=0
na2 x=10 y=0
nb1 x=0 y=200
nb2 x=10 y=200
nc1 x=0 y=400
nc2 x=10 y=400
ea na1 na2 group=a
eb nb1 nb2 group=b
ec nc1 nc2 group=c
.external na1 na2 A
.external nb1 nb2 B
.external nc1 nc2 C
.couples a b
.couples b c
.freq fmin=1e9 fmax=1e9 ndec=1
.end
";
    let error = read_inputs_from_text(deck).expect_err("non-transitive .couples must be rejected");
    assert!(
        error.contains("'a'") && error.contains("'c'"),
        "error should name the ungrouped pair 'a'/'c': {error}"
    );
}

/// A `group=` tag never changes the geometry, so a tagged deck with no
/// `.couples` line solves exactly as the untagged one does.
#[test]
fn group_tags_alone_change_nothing() {
    let tagged = read_inputs_from_text(&two_trace_deck("")).unwrap();
    let untagged = read_inputs_from_text(
        &two_trace_deck("")
            .replace(" group=left", "")
            .replace(" group=right", ""),
    )
    .unwrap();
    assert_eq!(tagged.geometry, untagged.geometry);
    assert_eq!(
        run(&tagged, None).unwrap().without_timing(),
        run(&untagged, None).unwrap().without_timing()
    );
}

// ---------------------------------------------------------------------------
// Choosing a solve path (`--solver`, issue #44)
// ---------------------------------------------------------------------------

/// The default is the dense path for every problem this repository's decks
/// describe: `auto` only hands over above
/// `fasterhenry::DENSE_PATH_MAX_FILAMENTS` filaments, and the spiral is
/// three orders of magnitude below it.
#[test]
fn auto_keeps_ordinary_decks_on_the_dense_path() {
    let problem = read_inputs(&fixture("spiral.inp")).unwrap();
    let filaments = problem
        .discretization
        .filament_count(&problem.geometry)
        .unwrap();
    assert!(
        filaments < DENSE_PATH_MAX_FILAMENTS,
        "{filaments} filaments"
    );
    assert_eq!(
        solver_for(&problem, SolverChoice::Auto).unwrap(),
        Solver::Dense
    );
    // The default entry point and an explicitly dense one agree bit for bit,
    // so adding the knob did not move the default.
    assert_eq!(
        run(&problem, None).unwrap().without_timing(),
        run_reporting_with(&problem, None, SolverChoice::Dense)
            .unwrap()
            .0
            .without_timing()
    );
}

/// `--solver iterative` really does run the other path — the impedances
/// agree with the dense ones to the documented `1e-4`, not bit for bit,
/// because the pFFT far field is an approximation.
#[test]
fn forcing_the_iterative_path_reproduces_the_dense_sweep() {
    let problem = read_inputs(&fixture("spiral.inp")).unwrap();
    assert_eq!(
        solver_for(&problem, SolverChoice::Iterative).unwrap(),
        Solver::Iterative
    );
    let dense = run(&problem, Some(vec![1e6])).unwrap();
    let (iterative, warnings) =
        run_reporting_with(&problem, Some(vec![1e6]), SolverChoice::Iterative).unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(iterative.provenance.counts, dense.provenance.counts);

    let (a, b) = (&iterative.impedance_ohm[0], &dense.impedance_ohm[0]);
    let difference = a
        .iter()
        .zip(b.iter())
        .map(|(a, b)| (a - b).norm() / b.norm())
        .fold(0.0_f64, f64::max);
    assert!(difference < 1e-4, "paths differ by {difference:e}");
    assert_ne!(a, b, "the iterative path is not the dense one bit for bit");
}

#[test]
fn iterative_and_dense_broadband_circuits_agree_between_qualification_samples() {
    use fasterhenry_cli::broadband_circuit;

    let problem = read_inputs(&fixture("twobar.inp")).unwrap();
    let tolerance = 1e-3;
    let build = |choice| broadband_circuit(&problem, choice, (0.0, 1e9), tolerance).unwrap();
    let dense = build(SolverChoice::Dense);
    let iterative = build(SolverChoice::Iterative);
    // Both band edges and interior frequencies off the qualification grids.
    for hz in [0.0, 2.37e5, 1.73e6, 4.19e7, 3.81e8, 1e9] {
        let reference = dense.circuit.impedance(hz);
        let actual = iterative.circuit.impedance(hz);
        for j in 0..problem.ports.len() {
            for i in 0..problem.ports.len() {
                let scale = (reference[(i, i)].norm() * reference[(j, j)].norm()).sqrt();
                let error = (actual[(i, j)] - reference[(i, j)]).norm() / scale;
                assert!(error <= tolerance, "Z[{i},{j}] at {hz:e} Hz: {error:e}");
            }
        }
    }
}

/// Coupling truncation is a dense-path feature: `auto` keeps such a deck
/// dense whatever its size, and asking for the iterative path is an error
/// rather than a silently different physical approximation.
#[test]
fn a_truncating_deck_is_dense_only() {
    let isolated = read_inputs_from_text(&two_trace_deck(".couples left")).unwrap();
    assert!(!isolated.coupling.is_all_pairs());
    assert_eq!(
        solver_for(&isolated, SolverChoice::Auto).unwrap(),
        Solver::Dense
    );
    let error = solver_for(&isolated, SolverChoice::Iterative).unwrap_err();
    assert!(error.contains(".couples"), "{error}");
    assert!(run_reporting_with(&isolated, None, SolverChoice::Iterative)
        .unwrap_err()
        .contains(".couples"));
}

/// Issue #134: a contact rectangle ending on the plane's edge up to float
/// rounding must neither fail assembly with a zero-length segment on line 0
/// nor change the plane: it is dropped with a warning on its own line, so
/// the deck solves exactly as the plane without the clause does.
#[test]
fn contact_rect_touching_the_plane_edge_is_dropped_and_solves() {
    let text = std::fs::read_to_string(fixture("plane_fasthenry.inp")).unwrap();
    let original = "+ contact rect (5, 3, 0, 2, 2, 1, 1)";
    assert!(text.contains(original));
    let without = text.replace(&format!("{original}\n"), "");
    let baseline = fasterhenry_cli::inp::parse_reporting(&without).expect("baseline parses");
    assert!(baseline.1.is_empty());
    let clause_line = text
        .lines()
        .position(|line| line == original)
        .map(|index| index + 1)
        .unwrap();
    for replacement in [
        "+ contact rect (11, 3, 0, 2, 2, 1, 1)",
        "+ contact rect (11.000000000000002, 3, 0, 2, 2, 1, 1)",
    ] {
        let mutated = text.replace(original, replacement);
        let (deck, warnings) = fasterhenry_cli::inp::parse_reporting(&mutated)
            .unwrap_or_else(|error| panic!("{replacement}: {error}"));
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert_eq!(warnings[0].line, clause_line);
        assert_eq!(deck, baseline.0, "{replacement}");
        let problem = fasterhenry_cli::Problem::from(deck);
        let result = run(&problem, None).expect("the dropped contact still solves");
        assert!(!result.impedance_ohm.is_empty());
    }
}

/// Issue #142 end to end: under `--fasthenry-compat` a 1 m, 1 cm² bar with
/// no conductivity anywhere is copper at 5.8e7 S/m, whatever the deck unit,
/// so its DC resistance is 1 / (5.8e7 · 1e-4) = 1.72414e-4 Ω in `m` and
/// `mm` alike. Without the flag the same deck is still rejected.
#[test]
fn fasthenry_compat_defaults_a_bar_to_copper_in_any_unit() {
    let compat = ParseOptions {
        fasthenry_compat: true,
    };
    for (unit, length, side) in [("m", 1.0, 0.01), ("mm", 1000.0, 10.0)] {
        let text = format!(
            "\
copper bar with no sigma
.units {unit}
n1 x=0 y=0 z=0
n2 x={length} y=0 z=0
e1 n1 n2 w={side} h={side}
.external n1 n2
.freq fmin=1 fmax=1 ndec=1
.end
"
        );
        let (deck, warnings) =
            fasterhenry_cli::inp::parse_with_options_reporting(&text, compat).expect(unit);
        assert_eq!(warnings.len(), 1, "{unit}: {warnings:?}");
        assert_eq!(warnings[0].line, 5, "{unit}");
        let dc = run(&fasterhenry_cli::Problem::from(deck), Some(vec![0.0])).unwrap();
        let resistance = dc.impedance_ohm[0][(0, 0)].re;
        assert!(
            (resistance - 1.72414e-4).abs() < 1e-9,
            "{unit}: R = {resistance:e}"
        );

        let error =
            fasterhenry_cli::inp::parse(&text.replacen("copper bar with no sigma\n", "", 1))
                .expect_err("native mode keeps the missing-conductivity error");
        assert_eq!(error.line, 4, "{unit}");
        assert!(error.message.contains("has no conductivity"), "{error}");
    }
}

/// A 10 µm Cu line of `width_m` × 45 nm — 45 nm is the thickness of the wires
/// in Chawla et al., Fig. 5 — with 5.8e7 S/m declared for it, swept from DC
/// to 1 GHz, as a JSON problem document. `conductivity` is the model section,
/// or `None` for no model at all.
fn copper_wire_document(
    width_m: f64,
    conductivity: Option<serde_json::Value>,
) -> serde_json::Value {
    let mut document = serde_json::json!({
        "geometry": {
            "nodes": [{ "x": 0.0, "y": 0.0, "z": 0.0 }, { "x": 1e-5, "y": 0.0, "z": 0.0 }],
            "segments": [{ "a": 0, "b": 1, "width": width_m, "height": 45e-9, "sigma": 5.8e7 }]
        },
        "ports": [{ "positive": 0, "negative": 1 }],
        "discretization": { "uniform": { "nw": 3, "nh": 2 } },
        "frequencies_hz": [0.0, 1e9]
    });
    if let Some(conductivity) = conductivity {
        document["conductivity"] = conductivity;
    }
    document
}

/// Issue #295: the conductivity model is opt-in, and a model that changes
/// nothing changes nothing — bit for bit. With size effects off at the
/// reference temperature a named material keeps its segment's declared σ (the
/// spiral's 5.8e7 S/m, whatever the published bulk value) and a `null`
/// assignment keeps its segment's; sweep, result JSON and `--currents` output
/// all equal the unmodeled run's. A deck has no model, and a problem without
/// one still serializes without the key.
#[test]
fn an_identity_conductivity_model_is_bit_identical_to_no_model() {
    let plain = read_inputs(&fixture("spiral.json")).unwrap();
    let deck = read_inputs(&fixture("spiral.inp")).unwrap();
    assert!(plain.conductivity.is_none() && deck.conductivity.is_none());
    let text = serde_json::to_string(&plain).unwrap();
    assert!(!text.contains("conductivity"), "{text}");

    let mut document = serde_json::to_value(&plain).unwrap();
    document["conductivity"] = serde_json::json!({
        "temperature_k": 293.15,
        "reference_temperature_k": 293.15,
        "segments": [
            { "material": "cu", "alpha_per_k": 0.003947 },
            null,
            { "material": "ru" },
            { "material": "co" },
            { "material": "cu" },
            null,
            { "material": "ru" },
            { "material": "co" }
        ]
    });
    let modeled: fasterhenry_cli::Problem = serde_json::from_value(document).unwrap();
    assert!(modeled.conductivity.is_some());

    let expected = run(&plain, None).unwrap().without_timing();
    assert_eq!(run(&deck, None).unwrap().without_timing(), expected);
    let actual = run(&modeled, None).unwrap().without_timing();
    assert_eq!(actual, expected);
    assert_eq!(
        serde_json::to_string_pretty(&actual).unwrap(),
        serde_json::to_string_pretty(&expected).unwrap()
    );

    // The `--currents` path takes the same preparation: sweep, CSV and block.
    let currents = |problem: &fasterhenry_cli::Problem| {
        let mut csv = Vec::new();
        let (sweep, _, block) =
            run_with_currents(problem, None, SolverChoice::Auto, &mut csv).unwrap();
        (sweep.without_timing(), csv, block)
    };
    assert_eq!(currents(&modeled), currents(&plain));
}

/// Issue #295: a modeled segment is solved with exactly the σ the echo
/// reports. A control with that constant σ and no model reproduces the
/// modeled sweep bit for bit — dense and iterative, plain and `--currents` —
/// while the same line with its declared σ gives a different answer.
#[test]
fn a_modeled_segment_matches_a_constant_sigma_control() {
    let modeled: fasterhenry_cli::Problem = serde_json::from_value(copper_wire_document(
        68e-9,
        Some(serde_json::json!({
            "temperature_k": 358.15,
            "reference_temperature_k": 293.15,
            "size_effects": true,
            "segments": [{ "material": "cu", "alpha_per_k": 0.003947 }]
        })),
    ))
    .unwrap();
    let entry = &effective_conductivity(&modeled).unwrap().unwrap().segments[0];
    assert_eq!(entry.model, SizeModel::ChawlaEq6Wire);
    assert_eq!(entry.reference_sigma_s_per_m, 5.8e7);

    // ρ(T) = ρref (1 + α ΔT) + ρref (F − 1), from the echoed inputs.
    let rho_ref = 1.0 / 5.8e7;
    let expected =
        rho_ref * (1.0 + 0.003947 * 65.0) + rho_ref * (entry.size_resistivity_ratio - 1.0);
    assert!((entry.effective_resistivity_ohm_m - expected).abs() < 1e-22);
    let sigma = entry.effective_sigma_s_per_m;
    assert!(sigma < 5.8e7 && sigma > 1e7, "{sigma:e}");

    let mut document = copper_wire_document(68e-9, None);
    document["geometry"]["segments"][0]["sigma"] = serde_json::json!(sigma);
    let control: fasterhenry_cli::Problem = serde_json::from_value(document).unwrap();
    let unmodeled: fasterhenry_cli::Problem =
        serde_json::from_value(copper_wire_document(68e-9, None)).unwrap();
    assert!(control.conductivity.is_none());

    for choice in [SolverChoice::Auto, SolverChoice::Iterative] {
        let (sweep, warnings) = run_reporting_with(&modeled, None, choice).unwrap();
        let (control_sweep, control_warnings) = run_reporting_with(&control, None, choice).unwrap();
        assert_eq!(
            sweep.without_timing(),
            control_sweep.without_timing(),
            "{choice:?}"
        );
        assert_eq!(warnings, control_warnings);

        let mut csv = Vec::new();
        let mut control_csv = Vec::new();
        let (sweep, _, block) = run_with_currents(&modeled, None, choice, &mut csv).unwrap();
        let (control_sweep, _, control_block) =
            run_with_currents(&control, None, choice, &mut control_csv).unwrap();
        assert_eq!(
            sweep.without_timing(),
            control_sweep.without_timing(),
            "{choice:?}"
        );
        assert_eq!(block, control_block, "{choice:?}");
        assert_eq!(csv, control_csv, "{choice:?}");
    }

    let dc = |problem: &fasterhenry_cli::Problem| {
        run(problem, Some(vec![0.0])).unwrap().impedance_ohm[0][(0, 0)].re
    };
    assert!(
        dc(&modeled) > dc(&unmodeled),
        "a lower effective conductivity is a higher resistance"
    );
}

/// Issue #295: the solve refuses what the model refuses, from both entry
/// points and before a `--currents` CSV is touched — here a Cu wire narrower
/// than the mean free path, and a temperature change with no coefficient.
#[test]
fn an_invalid_conductivity_model_fails_the_solve_before_writing() {
    let too_narrow = serde_json::from_value::<fasterhenry_cli::Problem>(copper_wire_document(
        30e-9,
        Some(serde_json::json!({
            "temperature_k": 293.15,
            "reference_temperature_k": 293.15,
            "size_effects": true,
            "segments": [{ "material": "cu" }]
        })),
    ))
    .unwrap();
    let no_coefficient = serde_json::from_value::<fasterhenry_cli::Problem>(copper_wire_document(
        68e-9,
        Some(serde_json::json!({
            "temperature_k": 358.15,
            "reference_temperature_k": 293.15,
            "segments": [{ "material": "cu" }]
        })),
    ))
    .unwrap();

    for (problem, named) in [
        (&too_narrow, "mean free path"),
        (&no_coefficient, "alpha_per_k"),
    ] {
        let error = run(problem, None).expect_err("the solve refuses the model");
        assert!(error.contains(named), "{error}");
        let mut csv = Vec::new();
        let error = run_with_currents(problem, None, SolverChoice::Auto, &mut csv)
            .expect_err("the currents path refuses it too");
        assert!(error.contains(named), "{error}");
        assert!(csv.is_empty(), "the refusal comes before the CSV header");
        let error = solver_for(problem, SolverChoice::Auto).expect_err("so does the path choice");
        assert!(error.contains(named), "{error}");
    }
}

/// Issue #477: aluminum and tungsten carry no sourced scattering parameters,
/// so their size effect is refused like any other model the solve cannot
/// honor — from both entry points, before a `--currents` CSV is touched and
/// before a solver path is chosen. With size effects off the same line
/// solves.
#[test]
fn a_size_effect_without_sourced_parameters_fails_the_solve_before_writing() {
    for (material, metal) in [("al", "aluminum"), ("w", "tungsten")] {
        let line = |size_effects: bool| {
            serde_json::from_value::<fasterhenry_cli::Problem>(copper_wire_document(
                68e-9,
                Some(serde_json::json!({
                    "temperature_k": 293.15,
                    "reference_temperature_k": 293.15,
                    "size_effects": size_effects,
                    "segments": [{ "material": material }]
                })),
            ))
            .unwrap()
        };
        let problem = line(true);
        let error = run(&problem, None).expect_err("the solve refuses the model");
        assert!(error.contains(metal), "{error}");
        assert!(error.contains("mean free path"), "{error}");
        let mut csv = Vec::new();
        let error = run_with_currents(&problem, None, SolverChoice::Auto, &mut csv)
            .expect_err("the currents path refuses it too");
        assert!(error.contains(metal), "{error}");
        assert!(csv.is_empty(), "the refusal comes before the CSV header");
        let error = solver_for(&problem, SolverChoice::Auto).expect_err("so does the path choice");
        assert!(error.contains(metal), "{error}");

        // The identity model: the declared σ, so the unmodeled line's sweep.
        let unmodeled: fasterhenry_cli::Problem =
            serde_json::from_value(copper_wire_document(68e-9, None)).unwrap();
        assert_eq!(
            run(&line(false), None).unwrap().without_timing(),
            run(&unmodeled, None).unwrap().without_timing()
        );
    }
}
