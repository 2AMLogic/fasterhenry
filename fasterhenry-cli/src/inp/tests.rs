use super::*;

fn parse_ok(text: &str) -> Deck {
    parse(text).unwrap_or_else(|error| panic!("{error}"))
}

#[test]
fn minimal_deck_parses() {
    let deck = parse_ok(
        "\
.title minimal
.units m
n1 x=0 y=0 z=0
n2 x=1e-3 y=0 z=0
e1 n1 n2 w=1e-3 h=1e-4 sigma=5.8e7
.external n1 n2
.freq fmin=1e3 fmax=1e6 ndec=10
.end
",
    );
    assert_eq!(deck.title.as_deref(), Some("minimal"));
    assert_eq!(deck.geometry.nodes().len(), 2);
    assert_eq!(deck.geometry.segment_count(), 1);
    assert_eq!(deck.ports.len(), 1);
    assert_eq!(deck.ports[0].name.as_deref(), Some("n1/n2"));
    assert_eq!(deck.frequencies.len(), 31);
    assert_eq!(deck.frequencies[0], 1e3);
    assert_eq!(deck.frequencies[30], 1e6);
    assert_eq!(
        deck.discretization,
        Discretization::Uniform(Subdivision::SINGLE)
    );
}

/// The body of a valid deck, with no title line of any kind.
const COMPAT_BODY: &str = "\
.units m
n1 x=0 y=0 z=0
n2 x=1e-3 y=0 z=0
e1 n1 n2 w=1e-3 h=1e-4 sigma=5.8e7
.external n1 n2
.freq fmin=1e3 fmax=1e3 ndec=1
.end
";

const COMPAT: ParseOptions = ParseOptions {
    fasthenry_compat: true,
};

fn parse_compat(text: &str) -> Result<Deck, ParseError> {
    parse_with_options(text, COMPAT)
}

#[test]
fn default_mode_rejects_prose_first_line() {
    let error = parse(&format!("A two-node test trace\n{COMPAT_BODY}"))
        .expect_err("prose on line 1 is not a directive by default");
    assert_eq!(error.line, 1);
    assert!(error.message.contains("unrecognized line 'A'"), "{error}");
    // `parse` is exactly the default options.
    assert_eq!(
        parse(COMPAT_BODY).unwrap(),
        parse_with_options(COMPAT_BODY, ParseOptions::default()).unwrap()
    );
    // And line 1 still participates in normal parsing: no implicit title.
    assert_eq!(parse_ok(COMPAT_BODY).title, None);
}

#[test]
fn compat_mode_ignores_prose_first_line() {
    let deck = parse_compat(&format!("A two-node   test trace\n{COMPAT_BODY}"))
        .unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(deck.title.as_deref(), Some("A two-node test trace"));
    let plain = parse_ok(COMPAT_BODY);
    assert_eq!(deck.geometry, plain.geometry);
    assert_eq!(deck.ports, plain.ports);
    assert_eq!(deck.frequencies, plain.frequencies);
}

#[test]
fn compat_mode_ignores_directive_like_first_line() {
    // Line 1 is skipped whatever it holds: a `.units` there is swallowed,
    // so the deck then lacks `.units` and reads in metres, with a warning
    // (issue #144) — the documented cost of the mode.
    let (deck, warnings) = units_compat(COMPAT_BODY).expect(".units on line 1 is the title");
    assert_eq!(deck.title.as_deref(), Some(".units m"));
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(warnings[0].message.contains("no .units"), "{warnings:?}");
    // A `*` comment or a `.title` on line 1 is likewise just title text.
    let deck = parse_compat(&format!("* comment-looking title\n{COMPAT_BODY}")).unwrap();
    assert_eq!(deck.title.as_deref(), Some("* comment-looking title"));
    let deck = parse_compat(&format!(".title x\n{COMPAT_BODY}")).unwrap();
    assert_eq!(deck.title.as_deref(), Some(".title x"));
}

#[test]
fn compat_mode_honors_later_title_directive() {
    let body = COMPAT_BODY.replace(".units m", ".units m\n.title explicit  name");
    let deck = parse_compat(&format!("prose title\n{body}")).unwrap();
    assert_eq!(deck.title.as_deref(), Some("explicit name"));
}

#[test]
fn compat_mode_blank_first_line_is_an_empty_title() {
    for first in ["", "   ", "\t "] {
        let deck = parse_compat(&format!("{first}\n{COMPAT_BODY}"))
            .unwrap_or_else(|error| panic!("{first:?}: {error}"));
        assert_eq!(deck.title, None, "{first:?}");
    }
}

#[test]
fn compat_mode_keeps_physical_line_numbers() {
    let body = COMPAT_BODY.replace("n2 x=1e-3", "n2 bogus=1");
    let error = parse_compat(&format!("title\n{body}")).unwrap_err();
    assert_eq!(error.line, 4, "{error}");
    // A continuation cannot extend the title line.
    let error = parse_compat(&format!("title\n+ more\n{COMPAT_BODY}")).unwrap_err();
    assert_eq!(error.line, 2);
    assert!(error.message.contains("continuation"), "{error}");
}

#[test]
fn compat_mode_title_only_deck_has_no_end() {
    for text in ["just a title", "just a title\n", "just a title\n\n* note\n"] {
        let error = parse_compat(text).expect_err("no .end");
        assert!(
            error.message.contains("no .end directive"),
            "{text:?}: {error}"
        );
    }
    let error = parse_compat("").expect_err("empty deck");
    assert!(error.message.contains("no .end directive"), "{error}");
}

#[test]
fn units_scale_lengths_and_conductivity() {
    let deck = parse_ok(
        "\
.units um
n1 x=0 y=0 z=0
n2 x=1000 y=0 z=0
e1 n1 n2 w=100 h=10 sigma=1.0
.external n1 n2
.freq fmin=1 fmax=1 ndec=1
.end
",
    );
    let segment = deck.geometry.segment(0).unwrap();
    assert!((segment.length() - 1e-3).abs() < 1e-18);
    assert!((segment.width - 100e-6).abs() < 1e-18);
    // sigma=1.0 per um: 1.0 / 1e-6 = 1e6 S/m.
    assert!((segment.sigma - 1e6).abs() < 1e-9);
}

#[test]
fn copper_in_mm_units() {
    let deck = parse_ok(
        "\
.units mm
.default z=0 sigma=5.8e4
n1 x=0 y=0
n2 x=10 y=0
e1 n1 n2 w=0.2 h=0.035
.external n1 n2
.freq fmin=1e6 fmax=1e6 ndec=1
.end
",
    );
    let segment = deck.geometry.segment(0).unwrap();
    assert!((segment.sigma - 5.8e7).abs() < 5.8e7 * 1e-15);
    assert_eq!(segment.a.z, 0.0);
}

#[test]
fn defaults_and_continuation_lines() {
    let deck = parse_ok(
        "\
.units mm
* comment line
.default z=0 w=0.1 h=0.01 sigma=5.8e4 nhinc=2
n1 x=0 y=0
n2 x=10 y=0
e1 n1 n2 nwinc=3
+ sigma=1.0
.external n1 n2
.freq fmin=1e6 fmax=1e6 ndec=1
.end
",
    );
    let segment = deck.geometry.segment(0).unwrap();
    assert!((segment.width - 0.1e-3).abs() < 1e-18);
    assert!((segment.sigma - 1.0 / 1e-3).abs() < 1e-12);
    assert_eq!(
        deck.discretization,
        Discretization::Uniform(Subdivision::new(3, 2))
    );
}

/// Whitespace around `=` is insignificant on `N`, `E`, `.default` and
/// `.freq` lines, continuations included, in any spacing (issue #141).
#[test]
fn whitespace_around_equals_is_insignificant() {
    let unspaced = parse_ok(
        "\
.units m
.default h=0.01
N1 x=0 y=0 z=0
N2 x=2 y=0 z=0
E1 N1 N2 w=0.01 sigma=2.9e7
.external N1 N2
.freq fmin=0 fmax=0 ndec=1
.end
",
    );
    let spaced = parse_ok(
        "\
.units m
.default h = 0.01
N1 x=0 y =0 z= 0
N2 x = 2 y = 0 z = 0
E1 N1 N2 w\t=\t0.01
+ sigma =2.9e7
.external N1 N2
.freq fmin = 0 fmax= 0 ndec =1
.end
",
    );
    assert_eq!(spaced, unspaced);
    // The reference deck: R = 2 / (2.9e7 · 1e-4) Ω at DC.
    let result = fasterhenry::solve::solve(
        &spaced.geometry,
        &spaced.ports,
        &spaced.discretization,
        &spaced.frequencies,
    )
    .unwrap();
    let resistance = result.impedance_ohm[0][(0, 0)].re;
    let expected = 2.0 / (2.9e7 * 1e-4);
    assert!(
        (resistance - expected).abs() < expected * 1e-9,
        "{resistance} vs {expected}"
    );
}

/// A dangling `x=` with no value is still a line-numbered error naming
/// the field, whether it ends the line or another assignment follows.
#[test]
fn dangling_assignment_is_still_an_error() {
    for line in ["N2 x= y=0 z=0", "N2 y=0 z=0 x =", "N2 y=0 z=0 x="] {
        let deck = format!(".units m\nN1 x=0 y=0 z=0\n{line}\n.end\n");
        let error = parse(&deck).unwrap_err();
        assert_eq!(error.line, 3, "{line}: {error}");
        assert!(error.message.contains("'x='"), "{line}: {error}");
    }
}

#[test]
fn equiv_joins_defined_nodes_without_moving_them() {
    let deck = parse_ok(
        "\
.units m
n1 x=0 y=0 z=0
n1b x=5 y=5 z=5
n2 x=1e-3 y=0 z=0
e1 n1b n2 w=1e-3 h=1e-3 sigma=1.0
.equiv n1 n1b
e2 n1b n2 w=1e-3 h=1e-3 sigma=1.0
.external n1 n2
.freq fmin=1 fmax=1 ndec=1
.end
",
    );
    // Both nodes survive the join, each where it was declared: n1 = 0,
    // n1b = 1, n2 = 2. Every reference — declared before or after .equiv —
    // stays on the node it names (issue #541; it used to be moved onto
    // the first-defined node).
    assert_eq!(deck.geometry.nodes().len(), 3);
    assert_eq!(
        deck.geometry.node(NodeId(0)),
        Some(&Node::new(0e0, 0e0, 0e0))
    );
    assert_eq!(
        deck.geometry.node(NodeId(1)),
        Some(&Node::new(5e0, 5e0, 5e0))
    );
    assert_eq!(
        deck.geometry.segment(0).unwrap().a,
        Node::new(5e0, 5e0, 5e0)
    );
    assert_eq!(
        deck.geometry.segment(1).unwrap().a,
        Node::new(5e0, 5e0, 5e0)
    );
    // The join itself is a tie between the two nodes, and nothing else.
    assert_eq!(deck.geometry.ties(), &[[NodeId(0), NodeId(1)]]);
    assert_eq!(deck.geometry.electrical_nodes(), vec![0, 0, 2]);
}

#[test]
fn equiv_joins_more_than_two_nodes() {
    // `.equiv a b c` is `.equiv a b` followed by `.equiv a c`: three
    // declared nodes become one electrical node, each at its own position,
    // tied to the first of them in declaration order.
    let deck = parse_ok(
        "\
.units m
n1 x=0 y=0 z=0
n2 x=5 y=5 z=5
n3 x=7 y=7 z=7
n4 x=1e-3 y=0 z=0
e1 n2 n4 w=1e-3 h=1e-3 sigma=1.0
.equiv n1 n2 n3
e2 n3 n4 w=1e-3 h=1e-3 sigma=1.0
.external n1 n4
.freq fmin=1 fmax=1 ndec=1
.end
",
    );
    // n1 = 0, n2 = 1, n3 = 2, n4 = 3: all four are referenced, and each
    // segment still ends where its own endpoint was declared.
    assert_eq!(deck.geometry.nodes().len(), 4);
    assert_eq!(
        deck.geometry.segment(0).unwrap().a,
        Node::new(5e0, 5e0, 5e0)
    );
    assert_eq!(
        deck.geometry.segment(1).unwrap().a,
        Node::new(7e0, 7e0, 7e0)
    );
    assert_eq!(
        deck.geometry.ties(),
        &[[NodeId(0), NodeId(1)], [NodeId(0), NodeId(2)]]
    );
    assert_eq!(deck.geometry.electrical_nodes(), vec![0, 0, 0, 3]);
    assert_eq!(
        (deck.ports[0].positive, deck.ports[0].negative),
        (NodeId(0), NodeId(3))
    );
}

/// A join chains through a node nothing references. `.equiv n1 n2` then
/// `.equiv n1 n3` puts all three in one class with `n1` canonical, yet
/// `n1` gets no node and the two segments still meet electrically.
#[test]
fn equiv_classes_tie_through_an_unreferenced_node() {
    let deck = parse_ok(
        "\
.units m
n1 x=0 y=0 z=0
n2 x=5 y=5 z=5
n3 x=7 y=7 z=7
n4 x=1e-3 y=0 z=0
e1 n2 n4 w=1e-3 h=1e-3 sigma=1.0
.equiv n1 n2
.equiv n1 n3
e2 n3 n4 w=1e-3 h=1e-3 sigma=1.0
.external n2 n4
.freq fmin=1 fmax=1 ndec=1
.end
",
    );
    // n2 = 0, n3 = 1, n4 = 2.
    assert_eq!(deck.geometry.nodes().len(), 3);
    assert_eq!(
        deck.geometry.node(NodeId(0)),
        Some(&Node::new(5e0, 5e0, 5e0))
    );
    assert_eq!(
        deck.geometry.node(NodeId(1)),
        Some(&Node::new(7e0, 7e0, 7e0))
    );
    assert_eq!(
        deck.geometry.segment(0).unwrap().a,
        Node::new(5e0, 5e0, 5e0)
    );
    assert_eq!(
        deck.geometry.segment(1).unwrap().a,
        Node::new(7e0, 7e0, 7e0)
    );
    assert_eq!(deck.geometry.ties(), &[[NodeId(0), NodeId(1)]]);
    assert_eq!(deck.geometry.electrical_nodes(), vec![0, 0, 2]);
    assert_eq!(
        (deck.ports[0].positive, deck.ports[0].negative),
        (NodeId(0), NodeId(2))
    );
}

#[test]
fn looking_up_a_long_equiv_chain_flattens_the_path() {
    let mut builder = DeckBuilder::default();
    let last = 1024;
    for slot in 0..=last {
        let name = format!("N{slot}");
        builder.names.define(&name, slot, 1).unwrap();
        if slot > 0 {
            let previous = format!("N{}", slot - 1);
            builder
                .apply_equiv(&[".equiv", &name, &previous], 1)
                .unwrap();
        }
    }
    // Check the work saved on subsequent lookups without a wall-clock limit.
    assert_eq!(builder.names.canonical(0), last);
    assert!(builder.names.parents.iter().all(|&parent| parent == last));
    assert_eq!(builder.names.lookup("N0", 1).unwrap(), 0);
}

/// The deck of the issue #541 report: two parallel bars whose far ends
/// `.equiv` joins. Each bar keeps both its end points, the join is one tie
/// between the far ends, and the result does not depend on the order of the
/// two names, on the directive standing before or after the segments, on
/// the case of the names, or on the mode.
#[test]
fn equiv_keeps_each_endpoint_where_it_was_declared_in_every_order() {
    fn two_bars(equiv: &str, equiv_first: bool) -> String {
        let segments = "\
E1 N1 N2 w=0.001 h=0.001 nhinc=1 nwinc=1
E2 N3 N4 w=0.001 h=0.001 nhinc=1 nwinc=1
";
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
{before}{segments}{after}.external N1 N3
.freq fmin=1 fmax=1 ndec=1
.end
"
        )
    }
    let reference = parse_ok(&two_bars(".equiv N2 N4", false));
    // N1 = 0, N2 = 1, N3 = 2, N4 = 3: no end has moved.
    assert_eq!(
        reference.geometry.nodes(),
        &[
            Node::new(-0.005, 0.0, 0.0),
            Node::new(-0.005, 1.0, 0.0),
            Node::new(0.005, 0.0, 0.0),
            Node::new(0.005, 1.0, 0.0),
        ]
    );
    let ends = |deck: &Deck, index: usize| {
        let def = &deck.geometry.segment_defs()[index];
        (def.a, def.b)
    };
    assert_eq!(ends(&reference, 0), (NodeId(0), NodeId(1)));
    assert_eq!(ends(&reference, 1), (NodeId(2), NodeId(3)));
    assert_eq!(
        (reference.ports[0].positive, reference.ports[0].negative),
        (NodeId(0), NodeId(2))
    );
    assert_eq!(reference.geometry.ties(), &[[NodeId(1), NodeId(3)]]);
    assert_eq!(
        reference.geometry.electrical_nodes(),
        vec![0, 1, 2, 1],
        "the two far ends are one electrical node, and only they"
    );

    for text in [
        two_bars(".equiv N4 N2", false),
        two_bars(".equiv N2 N4", true),
        two_bars(".equiv N4 N2", true),
        two_bars(".equiv n4 n2", true),
    ] {
        assert_eq!(parse_ok(&text), reference, "{text}");
    }
    let compat = parse_compat(&format!("title\n{}", two_bars(".equiv N2 N4", false))).unwrap();
    assert_eq!(compat.geometry, reference.geometry);
    assert_eq!(compat.ports, reference.ports);
}

/// A segment whose two ends `.equiv` joins is a conductor shorted at both
/// ends — a closed turn of its own, not the zero-length segment the
/// relocation used to make of it.
#[test]
fn a_segment_between_tied_nodes_is_a_closed_turn() {
    let deck = parse_ok(
        "\
.units m
n1 x=0 y=0 z=0
n2 x=1 y=0 z=0
n3 x=0 y=1 z=0
e1 n1 n2 w=1 h=1 sigma=1
e2 n3 n1 w=1 h=1 sigma=1
.equiv n1 n2
.external n3 n2
.freq fmin=1 fmax=1 ndec=1
.end
",
    );
    // n1 = 0, n2 = 1, n3 = 2: the shorted bar keeps its full length.
    assert_eq!(deck.geometry.segment(0).unwrap().length(), 1.0);
    assert_eq!(deck.geometry.segment(1).unwrap().length(), 1.0);
    assert_eq!(deck.geometry.ties(), &[[NodeId(0), NodeId(1)]]);
    assert_eq!(deck.geometry.electrical_nodes(), vec![0, 0, 2]);
}

#[test]
fn surviving_nodes_keep_declaration_order_across_joins_and_unused_slots() {
    let deck = parse_ok(
        "\
.units m
n1 x=0 y=0 z=0
n2 x=5 y=5 z=5
n3 x=1e-3 y=0 z=0
n4 x=7 y=7 z=7
n5 x=2e-3 y=0 z=0
e1 n5 n3 w=1e-3 h=1e-3 sigma=1.0
.equiv n5 n1
e2 n1 n3 w=1e-3 h=1e-3 sigma=1.0
.external n1 n3
.freq fmin=1 fmax=1 ndec=1
.end
",
    );
    // The join keeps n1's own node next to n5's; the unused n2 and n4 still
    // get none. n1 = 0, n3 = 1, n5 = 2.
    assert_eq!(deck.geometry.nodes().len(), 3);
    assert_eq!(
        deck.geometry.node(NodeId(0)),
        Some(&Node::new(0e0, 0e0, 0e0))
    );
    assert_eq!(
        deck.geometry.node(NodeId(1)),
        Some(&Node::new(1e-3, 0e0, 0e0))
    );
    assert_eq!(
        deck.geometry.node(NodeId(2)),
        Some(&Node::new(2e-3, 0e0, 0e0))
    );
    let ends = |index: usize| {
        let def = &deck.geometry.segment_defs()[index];
        (def.a, def.b)
    };
    assert_eq!(ends(0), (NodeId(2), NodeId(1)));
    assert_eq!(ends(1), (NodeId(0), NodeId(1)));
    assert_eq!(deck.ports[0].positive, NodeId(0));
    assert_eq!(deck.ports[0].negative, NodeId(1));
    assert_eq!(deck.geometry.ties(), &[[NodeId(0), NodeId(2)]]);
}

#[test]
fn equiv_chain_rejects_a_node_repeated_with_itself() {
    let error = parse(
        "\
.units m
n1 x=0 y=0 z=0
n2 x=1 y=0 z=0
e1 n1 n2 w=1 h=1 sigma=1
.equiv n1 n2 n1
.external n1 n2
.freq fmin=1 fmax=1 ndec=1
.end
",
    )
    .unwrap_err();
    assert!(error.message.contains("with itself"));
}

#[test]
fn external_accepts_a_port_name() {
    let deck = parse_ok(
        "\
.units m
n1 x=0 y=0 z=0
n2 x=1 y=0 z=0
e1 n1 n2 w=1 h=1 sigma=1.0
.external n1 n2 trace
.freq fmin=1 fmax=1 ndec=1
.end
",
    );
    assert_eq!(deck.ports[0].name.as_deref(), Some("trace"));
}

#[test]
fn dc_single_frequency() {
    let deck = parse_ok(
        "\
.units m
n1 x=0 y=0 z=0
n2 x=1 y=0 z=0
e1 n1 n2 w=1 h=1 sigma=1.0
.external n1 n2
.freq fmin=0 fmax=0 ndec=1
.end
",
    );
    assert_eq!(deck.frequencies, vec![0.0]);
}

#[test]
fn g_ground_plane_builds_mesh_and_holes() {
    let deck = parse_ok(
        "\
.units mm
.default sigma=5.8e4
Gp 0 0 0 10 6 0 0.035 nx=5 ny=3
.hole Gp 4.9 2.9 5.1 3.1
n1 x=1 y=0 z=0
n2 x=9 y=0 z=0
e1 n1 n2 w=0.2 h=0.035
.external n1 n2
.freq fmin=1 fmax=1 ndec=1
.end
",
    );
    // 15 cells minus the holed one; 22 bars minus its 4 incident,
    // plus the declared segment.
    assert_eq!(deck.geometry.nodes().len(), 14);
    assert_eq!(deck.geometry.segment_count(), 18 + 1);
    // The segment endpoints land in the plane footprint and are
    // snapped off the declared nodes onto cell centres.
    let end_a = deck.geometry.segment(18).unwrap().a;
    assert_ne!(end_a, Node::new(1e-3, 0.0, 0.0));
}

#[test]
fn contact_regions_grade_the_plane_mesh() {
    let deck = parse_ok(
        "\
.units mm
.default sigma=5.8e4
Gp 0 0 0 10 6 0 0.035 nx=5 ny=3
.contact Gp 4.5 2.5 5.5 3.5 nx=4 ny=4 ratio=2
n1 x=5 y=3 z=0.5
n2 x=5 y=3 z=0
e1 n1 n2 w=0.2 h=0.035
.external n1 n2
.freq fmin=1 fmax=1 ndec=1
.end
",
    );
    // The deck's plane is exactly the library plane with the region.
    let mesh = GroundPlane {
        lo: [0.0, 0.0],
        hi: [10e-3, 6e-3],
        z_top: 0.0,
        thickness: 0.035e-3,
        nx: 5,
        ny: 3,
        sigma: 5.8e7,
        holes: Vec::new(),
        equipotentials: Vec::new(),
        contacts: vec![ContactRegion::new(
            [4.5e-3, 2.5e-3],
            [5.5e-3, 3.5e-3],
            [4, 4],
            2.0,
        )],
    }
    .mesh()
    .unwrap();
    assert!(mesh.nx() > 5 && mesh.ny() > 3, "the deck plane is refined");
    // The plane's cells, plus the via's top node (the bottom one
    // snapped onto a plane cell).
    assert_eq!(deck.geometry.nodes().len(), mesh.nx() * mesh.ny() + 1);
    assert_eq!(deck.geometry.segment_count(), mesh.bars() + 1);
    // The via at (5, 3) mm lands on a refined cell centre: within half
    // a 0.25 mm fine cell, not half a 2 mm background cell.
    let landing = deck.geometry.segment(mesh.bars()).unwrap().b;
    assert!((landing.x - 5e-3).abs() <= 0.125e-3 + 1e-12);
    assert!((landing.y - 3e-3).abs() <= 0.125e-3 + 1e-12);
}

#[test]
fn contact_defaults_and_field_errors() {
    // Without fields: 2 x 2 cells at ratio 2.
    let deck = parse_ok(
        "\
.units mm
.default sigma=5.8e4
Gp 0 0 0 10 6 0 0.035 nx=5 ny=3
.contact Gp 4 2 6 4
n1 x=5 y=3 z=0.5
n2 x=5 y=3 z=0
e1 n1 n2 w=0.2 h=0.035
.external n1 n2
.freq fmin=1 fmax=1 ndec=1
.end
",
    );
    let mesh = GroundPlane {
        lo: [0.0, 0.0],
        hi: [10e-3, 6e-3],
        z_top: 0.0,
        thickness: 0.035e-3,
        nx: 5,
        ny: 3,
        sigma: 5.8e7,
        holes: Vec::new(),
        equipotentials: Vec::new(),
        contacts: vec![ContactRegion::new([4e-3, 2e-3], [6e-3, 4e-3], [2, 2], 2.0)],
    }
    .mesh()
    .unwrap();
    // The plane's cells, plus the via's top node (the bottom one
    // snapped onto a plane cell).
    assert_eq!(deck.geometry.nodes().len(), mesh.nx() * mesh.ny() + 1);

    let bad = |line: &str| {
        parse(&format!(
            "\
.units mm
.default sigma=5.8e4
Gp 0 0 0 10 6 0 0.035 nx=5 ny=3
{line}
n1 x=5 y=3 z=0.5
n2 x=5 y=3 z=0
e1 n1 n2 w=0.2 h=0.035
.external n1 n2
.freq fmin=1 fmax=1 ndec=1
.end
"
        ))
        .unwrap_err()
    };
    assert!(bad(".contact Gq 4 2 6 4")
        .message
        .contains("'.contact' names unknown ground plane 'Gq'"));
    assert!(bad(".contact Gp 4 2").message.contains("expected .contact"));
    assert!(bad(".contact Gp 4 2 6 4 decay=2")
        .message
        .contains("unknown .contact field 'decay'"));
    assert!(bad(".contact Gp 4 2 6 4 ratio=0.5")
        .message
        .contains("ratio must be ≥ 1"));
    assert!(bad(".contact Gp 4 2 6 4 nx=0")
        .message
        .contains("nx must be ≥ 1"));
    // A region that misses the footprint is a plane-assembly error.
    assert!(bad(".contact Gp 40 2 60 4")
        .message
        .contains("outside the plane footprint"));
}

#[test]
fn g_plane_errors_carry_lines() {
    let error = parse(
        "\
.units mm
.default sigma=5.8e4
.hole Gq 0 0 1 1
.end
",
    )
    .unwrap_err();
    assert!(error.message.contains("unknown ground plane 'Gq'"));
    let error = parse(
        "\
.units mm
Gp 0 0 0 10 6 0 0.035 nx=0
.end
",
    )
    .unwrap_err();
    assert!(error.message.contains("nx"));
    let error = parse(
        "\
.units mm
Gp 0 0 0 10 6 0 0.035
.end
",
    )
    .unwrap_err();
    assert!(error.message.contains("conductivity"));
}

/// A deck around one `G` statement (always on line 3, continuation
/// lines included) with a via landing on the plane at (5, 3).
fn plane_deck(statement: &str, extra: &str) -> String {
    format!(
        "\
.units mm
.default sigma=5.8e4
{statement}
Nt x=5 y=3 z=0.5
Nb x=5 y=3 z=0
Ev Nt Nb w=0.2 h=0.2
{extra}
.external Nt Nb
.freq fmin=1 fmax=1 ndec=1
.end
"
    )
}

/// The FastHenry corner-point form builds the same plane as the
/// extension form: same mesh, same hole, same contact region, same
/// snapped landing — and the mid-thickness/top-surface difference in
/// how the two name the plane's z is the only coordinate that moves.
#[test]
fn fasthenry_plane_statement_equals_the_extension_form() {
    let fasthenry = parse_ok(&plane_deck(
        "\
Gp x1=0 y1=0 z1=0 x2=10 y2=0 z2=0 x3=10 y3=6 z3=0
+ thick=0.04 seg1=5 seg2=3
+ hole rect (0.5, 4.5, 0, 1.5, 5.5, 0)
+ contact rect (4, 2, 0, 6, 4, 0)",
        "",
    ));
    let extension = parse_ok(&plane_deck(
        "Gp 0 0 0.02 10 6 0.02 0.04 nx=5 ny=3",
        "\
.hole Gp 0.5 4.5 1.5 5.5
.contact Gp 4 2 6 4",
    ));
    assert_eq!(fasthenry.geometry, extension.geometry);
    assert_eq!(fasthenry.ports, extension.ports);
    assert_eq!(fasthenry.discretization, extension.discretization);
}

/// `hole point (x, y, z)` removes exactly the one cell whose own
/// extent contains the point (issue #98) — see
/// [`fasterhenry::plane::Hole::Point`] for the rule.
#[test]
fn hole_point_clause_removes_exactly_the_cell_containing_it() {
    let deck = parse_ok(
        "\
.units mm
.default sigma=5.8e4
Gp x1=0 y1=0 z1=0 x2=10 y2=0 z2=0 x3=10 y3=6 z3=0
+ thick=0.04 seg1=5 seg2=3
+ hole point (5.5, 3.5, 0)
n1 x=50 y=50 z=0
n2 x=51 y=50 z=0
e1 n1 n2 w=1 h=1
.external n1 n2
.freq fmin=1 fmax=1 ndec=1
.end
",
    );
    // (5.5, 3.5) mm lies inside cell (2, 1), spanning x in [4, 6] and
    // y in [2, 4] mm: 15 − 1 = 14 plane nodes, plus the unrelated
    // segment's own 2 nodes (its endpoints are far outside the plane's
    // footprint, so neither one snaps onto it).
    assert_eq!(deck.geometry.nodes().len(), 14 + 2);
}

/// A point exactly on a shared cell boundary is the documented tie:
/// every cell touching that edge is removed, not an arbitrarily chosen
/// one (issue #98).
#[test]
fn hole_point_clause_on_a_shared_edge_removes_every_touching_cell() {
    let deck = parse_ok(
        "\
.units mm
.default sigma=5.8e4
Gp x1=0 y1=0 z1=0 x2=10 y2=0 z2=0 x3=10 y3=6 z3=0
+ thick=0.04 seg1=5 seg2=3
+ hole point (4, 3.5, 0)
n1 x=50 y=50 z=0
n2 x=51 y=50 z=0
e1 n1 n2 w=1 h=1
.external n1 n2
.freq fmin=1 fmax=1 ndec=1
.end
",
    );
    // (4, 3.5) mm sits exactly on the edge shared by cells (1, 1) and
    // (2, 1) (x = 4 mm): the tie removes both, 15 − 2 = 13 plane
    // nodes, plus the unrelated segment's own 2.
    assert_eq!(deck.geometry.nodes().len(), 13 + 2);
}

/// `hole circle (x, y, z, r)` removes every cell whose centre lies at
/// or inside `r` of the circle's centre (issue #98) — see
/// [`fasterhenry::plane::Hole::Circle`] for the rule.
#[test]
fn hole_circle_clause_removes_cells_whose_centre_is_inside() {
    let deck = parse_ok(
        "\
.units mm
.default sigma=5.8e4
Gp x1=0 y1=0 z1=0 x2=10 y2=0 z2=0 x3=10 y3=6 z3=0
+ thick=0.04 seg1=5 seg2=3
+ hole circle (5, 1, 0, 2.5)
n1 x=50 y=50 z=0
n2 x=51 y=50 z=0
e1 n1 n2 w=1 h=1
.external n1 n2
.freq fmin=1 fmax=1 ndec=1
.end
",
    );
    // Cell centres sit on a 2 mm grid: a 2.5 mm circle around (5, 1)
    // mm reaches its three grid neighbours 2 mm away — (3, 1), (7, 1)
    // in x and (5, 3) in y — but not the diagonal ones (2.83 mm away)
    // or the row's far ends (4 mm away). 4 of 15 cells removed, 11
    // plane nodes, plus the unrelated segment's own 2.
    assert_eq!(deck.geometry.nodes().len(), 11 + 2);
}

/// A hole `point`/`circle` that removes no cells at all — one that
/// falls entirely inside an existing rectangular hole, and a circle
/// small enough to sit between cell centres — is not an error: it is
/// simply a no-op hole (issue #98).
#[test]
fn hole_point_and_circle_may_remove_zero_cells() {
    let deck = parse_ok(
        "\
.units mm
.default sigma=5.8e4
Gp x1=0 y1=0 z1=0 x2=10 y2=0 z2=0 x3=10 y3=6 z3=0
+ thick=0.04 seg1=5 seg2=3
+ hole rect (4, 2, 0, 6, 4, 0)
+ hole point (5, 3.9, 0)
+ hole circle (2, 3, 0, 0.1)
n1 x=50 y=50 z=0
n2 x=51 y=50 z=0
e1 n1 n2 w=1 h=1
.external n1 n2
.freq fmin=1 fmax=1 ndec=1
.end
",
    );
    // The point falls inside the rect hole's cell (already removed);
    // the circle (0.1 mm radius around (2, 3) mm) is far from every
    // cell centre (nearest is (3, 3) mm, 1 mm away) so it covers none.
    // Only the rect hole's one cell is gone: 15 − 1 = 14 plane nodes,
    // plus the unrelated segment's own 2.
    assert_eq!(deck.geometry.nodes().len(), 14 + 2);
}

/// A circle wide enough to cover the whole plane removes every cell —
/// an edge case distinct from the rectangle hole's degenerate-extent
/// rejection, since a circle has no "corners shared" failure mode
/// (issue #98).
#[test]
fn hole_circle_covering_the_whole_plane_removes_every_cell() {
    let deck = parse_ok(
        "\
.units mm
.default sigma=5.8e4
Gp x1=0 y1=0 z1=0 x2=10 y2=0 z2=0 x3=10 y3=6 z3=0
+ thick=0.04 seg1=5 seg2=3
+ hole circle (5, 3, 0, 100)
n1 x=50 y=50 z=0
n2 x=51 y=50 z=0
e1 n1 n2 w=1 h=1
.external n1 n2
.freq fmin=1 fmax=1 ndec=1
.end
",
    );
    // No plane node survives; only the unrelated segment's own 2.
    assert_eq!(deck.geometry.nodes().len(), 2);
}

/// A negative radius is rejected on the statement's own line rather
/// than silently accepted as "removes nothing" (issue #98).
#[test]
fn hole_circle_rejects_a_negative_radius() {
    let error = parse(&plane_deck(
        "\
Gp x1=0 y1=0 z1=0 x2=10 y2=0 z2=0 x3=10 y3=6 z3=0
+ thick=0.04 seg1=5 seg2=3
+ hole circle (5, 3, 0, -1)",
        "",
    ))
    .unwrap_err();
    assert!(error.message.contains("r=-0.001"), "{error}");
    assert!(error.message.contains(">= 0"), "{error}");
}

/// `contact decay_rect` names the same rectangle as `contact rect`
/// when its numbers say so: centred at (5, 3) mm, 2 mm across each
/// way, cells no larger than 1 mm, decaying to the background cell.
/// That is 2 × 2 fine cells at ratio 1/(1 − 1/2) = 2 — exactly the
/// region `contact rect` and a bare `.contact` build.
#[test]
fn decay_rect_equals_the_rect_form_at_the_same_numbers() {
    let decay = parse_ok(&plane_deck(
        "\
Gp x1=0 y1=0 z1=0 x2=10 y2=0 z2=0 x3=10 y3=6 z3=0
+ thick=0.04 seg1=5 seg2=3
+ contact decay_rect (5, 3, 0, 2, 2, 1, 1, -1, -1)",
        "",
    ));
    let rect = parse_ok(&plane_deck(
        "\
Gp x1=0 y1=0 z1=0 x2=10 y2=0 z2=0 x3=10 y3=6 z3=0
+ thick=0.04 seg1=5 seg2=3
+ contact rect (4, 2, 0, 6, 4, 0)",
        "",
    ));
    assert_eq!(decay.geometry, rect.geometry);
    assert_eq!(decay.ports, rect.ports);
}

/// The fine cell count and the decay ratio are both derived per axis,
/// so an anisotropic `decay_rect` grades x and y at different rates. A
/// 2 × 2 mm rectangle asking for 1 mm cells across x and 0.1 mm across
/// y is 2 × 20 fine cells decaying at 1/(1 − 1/2) = 2 across x and
/// 1/(1 − 0.1/2) = 20/19 across y.
#[test]
fn decay_rect_derives_cells_and_ratio_per_axis() {
    let deck = parse_ok(&plane_deck(
        "\
Gp x1=0 y1=0 z1=0 x2=10 y2=0 z2=0 x3=10 y3=6 z3=0
+ thick=0.035 seg1=5 seg2=3
+ contact decay_rect (5, 3, 0, 2, 2, 1, 0.1, -1, -1)",
        "",
    ));
    let plane = GroundPlane {
        lo: [0.0, 0.0],
        hi: [10e-3, 6e-3],
        z_top: 0.035e-3 / 2.0,
        thickness: 0.035e-3,
        nx: 5,
        ny: 3,
        sigma: 5.8e7,
        holes: Vec::new(),
        equipotentials: Vec::new(),
        contacts: vec![ContactRegion::graded_per_axis(
            [4e-3, 2e-3],
            [6e-3, 4e-3],
            [2, 20],
            [1.0 / (1.0 - 1e-3 / 2e-3), 1.0 / (1.0 - 0.1e-3 / 2e-3)],
        )],
    };
    let mesh = plane.mesh().unwrap();
    // The deck's plane is that plane: same graded mesh, same landing.
    assert_eq!(deck.geometry.nodes().len(), mesh.nx() * mesh.ny() + 1);
    assert_eq!(deck.geometry.segment_count(), mesh.bars() + 1);
    // …and it is genuinely anisotropic: putting x's ratio on both axes
    // keeps x as it was and coarsens y far sooner, so a single ratio
    // cannot stand in for the pair.
    let one_ratio = GroundPlane {
        contacts: vec![ContactRegion::new(
            [4e-3, 2e-3],
            [6e-3, 4e-3],
            [2, 20],
            plane.contacts[0].ratio[0],
        )],
        ..plane.clone()
    }
    .mesh()
    .unwrap();
    assert_eq!(mesh.nx(), one_ratio.nx(), "x decays at the same ratio");
    assert!(
        mesh.ny() > one_ratio.ny(),
        "y decays more gently on its own ratio: {} vs {}",
        mesh.ny(),
        one_ratio.ny()
    );
}

/// Every `decay_rect` parameter the reader cannot honour is rejected by
/// name on the statement's own line; nothing is quietly approximated.
#[test]
fn decay_rect_parameter_errors() {
    let bad = |clause: &str| -> ParseError {
        parse(&plane_deck(
            &format!(
                "\
Gp x1=0 y1=0 z1=0 x2=10 y2=0 z2=0 x3=10 y3=6 z3=0
+ thick=0.04 seg1=5 seg2=3
+ {clause}"
            ),
            "",
        ))
        .unwrap_err()
    };
    for (clause, expected) in [
        // Eight values is the `rect`-plus-two shape a reader that
        // guessed the argument list would accept: it is not this one.
        (
            "contact decay_rect (4, 2, 0, 6, 4, 0, 2, 2)",
            "takes 9 values",
        ),
        ("contact decay_rect (5, 3, 0, 0, 2, 1, 1, -1, -1)", "xwidth"),
        ("contact decay_rect (5, 3, 0, 2, 2, 2, 1, -1, -1)", "xcell"),
        ("contact decay_rect (5, 3, 0, 2, 2, 1, 0, -1, -1)", "ycell"),
        (
            "contact decay_rect (5, 3, 0, 2, 2, 1, 1, 0, -1)",
            "xmaxcell=0",
        ),
        // The plane's background cell is 2 mm each way; a limit finer
        // than that asks for a mesh this engine grades toward, not
        // below.
        (
            "contact decay_rect (5, 3, 0, 2, 2, 1, 1, 1.5, -1)",
            "finer than ground plane 'Gp's own background cell",
        ),
        // The z is checked against the plane's slab, as `rect`'s is.
        (
            "contact decay_rect (5, 3, 3, 2, 2, 1, 1, -1, -1)",
            "is not in ground plane 'Gp'",
        ),
    ] {
        let error = bad(clause);
        assert_eq!(error.line, 3, "'{clause}' reports the statement's line");
        assert!(
            error.message.contains(expected),
            "'{clause}' must name what it rejects, got: {}",
            error.message
        );
    }
    // A limit at or above the background cell never binds.
    parse_ok(&plane_deck(
        "\
Gp x1=0 y1=0 z1=0 x2=10 y2=0 z2=0 x3=10 y3=6 z3=0
+ thick=0.04 seg1=5 seg2=3
+ contact decay_rect (5, 3, 0, 2, 2, 1, 1, 2, 2)",
        "",
    ));
}

/// The **documented** seven-value `contact rect (x, y, z, xwidth,
/// ywidth, xcell, ycell)` is exactly `contact decay_rect` without its
/// two outward limits — that is, with both `maxcell`s at the negative
/// "no limit" sentinel. Issue #95; the decision is in
/// `docs/fasthenry-compat.md`.
#[test]
fn contact_rect_is_a_decay_rect_without_the_limits() {
    // Deliberately anisotropic and not the corner form's default, so
    // the identity is not a coincidence of round numbers: 4 × 2 mm
    // about (5, 3), cells 2 mm across x and 0.5 mm across y.
    let rect = parse_ok(&refine_deck("contact rect (5, 3, 0, 4, 2, 2, 0.5)"));
    let decay = parse_ok(&refine_deck(
        "contact decay_rect (5, 3, 0, 4, 2, 2, 0.5, -1, -1)",
    ));
    assert_eq!(rect.geometry, decay.geometry);
    assert_eq!(rect.ports, decay.ports);
}

/// The two spellings are one clause: the six-value corner form's
/// default 2 × 2 cells at ratio 2 *is* the seven-value form at
/// `xcell = xwidth/2`, `ycell = ywidth/2`, so `contact rect (4, 2, 0,
/// 6, 4, 0)` and `contact rect (5, 3, 0, 2, 2, 1, 1)` name the same
/// region. Issue #95.
#[test]
fn contact_rect_two_spellings_are_one_region() {
    let centred = parse_ok(&refine_deck("contact rect (5, 3, 0, 2, 2, 1, 1)"));
    let corners = parse_ok(&refine_deck("contact rect (4, 2, 0, 6, 4, 0)"));
    assert_eq!(centred.geometry, corners.geometry);
    assert_eq!(centred.ports, corners.ports);
}

/// What the documented form buys over the corner form: the cell size
/// itself. A 2 × 2 mm rectangle asking for 1 mm cells across x and 0.1
/// mm across y is 2 × 20 fine cells decaying at 1/(1 − 1/2) = 2 across
/// x and 1/(1 − 0.1/2) = 20/19 across y — a mesh the corner form,
/// fixed at 2 × 2 cells at ratio 2, cannot ask for at all. Issue #95.
#[test]
fn contact_rect_seven_values_choose_the_cell_per_axis() {
    let deck = parse_ok(&refine_deck("contact rect (5, 3, 0, 2, 2, 1, 0.1)"));
    let plane = refine_test_plane(vec![ContactRegion::graded_per_axis(
        [4e-3, 2e-3],
        [6e-3, 4e-3],
        [2, 20],
        [1.0 / (1.0 - 1e-3 / 2e-3), 1.0 / (1.0 - 0.1e-3 / 2e-3)],
    )]);
    let mesh = plane.mesh().unwrap();
    assert_eq!(deck.geometry.nodes().len(), mesh.nx() * mesh.ny() + 1);
    assert_eq!(deck.geometry.segment_count(), mesh.bars() + 1);
    // The corner form over the same rectangle is coarser across y,
    // which is the whole point of reading the documented spelling.
    let corners = parse_ok(&refine_deck("contact rect (4, 2, 0, 6, 4, 0)"));
    assert!(
        deck.geometry.nodes().len() > corners.geometry.nodes().len(),
        "the chosen 0.1 mm y cell must refine further than the corner form's default: {} vs {}",
        deck.geometry.nodes().len(),
        corners.geometry.nodes().len()
    );
}

/// A `contact rect` value list that is neither six nor seven long is a
/// line-numbered error naming **both** spellings — the cost of telling
/// them apart by arity is paid here rather than by nudging the deck
/// toward one of them. The seven-value form's own parameter errors name
/// `'contact rect'`, not the `decay_rect` it is read as. Issue #95.
#[test]
fn contact_rect_arity_and_parameter_errors() {
    for (clause, expected) in [
        // Neither arity: the error names both.
        ("contact rect (5, 3, 0, 2, 2)", "takes 7 values"),
        (
            "contact rect (5, 3, 0, 2, 2)",
            "or 6 (x1, y1, z1, x2, y2, z2)",
        ),
        // Eight values is `decay_rect`'s list one short, not a `rect`.
        ("contact rect (5, 3, 0, 2, 2, 1, 1, -1)", "takes 7 values"),
        ("contact rect (5, 3, 0, 2, 2, 1, 1, -1)", "got 8"),
        // The seven-value form's widths are widths, not a corner…
        (
            "contact rect (5, 3, 0, 0, 2, 1, 1)",
            "'contact rect': xwidth=0 must be > 0",
        ),
        (
            "contact rect (5, 3, 0, 2, -1, 1, 1)",
            "'contact rect': ywidth=-0.001 must be > 0",
        ),
        // A clause malformed in both a width and a cell behind it
        // reports the structurally prior field: the widths are read
        // first, as `equiv_rect_values` reads them, so a bad `ywidth`
        // wins over a bad `xcell`.
        (
            "contact rect (5, 3, 0, 2, -1, 2, 1)",
            "'contact rect': ywidth=-0.001 must be > 0",
        ),
        // …and its cell must be smaller than its width, as
        // `decay_rect`'s is: the decay ratio is 1/(1 − cell/width).
        (
            "contact rect (5, 3, 0, 2, 2, 2, 1)",
            "'contact rect': xcell=0.002",
        ),
        (
            "contact rect (5, 3, 0, 2, 2, 1, 0)",
            "'contact rect': ycell=0",
        ),
        // The z is checked against the plane's slab, as the corner
        // form's is, and the error names this clause.
        (
            "contact rect (5, 3, 3, 2, 2, 1, 1)",
            "'contact rect': z=0.003",
        ),
        (
            "contact rect (5, 3, 3, 2, 2, 1, 1)",
            "is not in ground plane 'Gp'",
        ),
        // The six-value form still reports its own six-value list.
        ("contact rect (4, 2, 0, 6, 4)", "takes 7 values"),
        // Neither spelling names a node — the seven-value one no more
        // than the corner form the existing rejection test covers.
        (
            "contact rect Npad (5, 3, 0, 2, 2, 1, 1)",
            "'contact rect' takes no node name",
        ),
    ] {
        let error = parse(&refine_deck(clause)).unwrap_err();
        assert_eq!(error.line, 3, "'{clause}' reports the statement's line");
        assert!(
            error.message.contains(expected),
            "'{clause}' must name {expected}, got: {}",
            error.message
        );
    }
}

/// Issue #145: under `--fasthenry-compat`, a `contact decay_rect` /
/// seven-value `contact rect` cell at or above its axis's width is
/// clamped to 0.99 × that width — the deck then reads exactly as the
/// one writing the clamped cell out — with one warning per clamped
/// axis on the clause's own line. Both axes clamp at `>=`, so a cell
/// *equal* to the width (r0 = 1) clamps on y as on x.
#[test]
fn compat_clamps_a_cell_at_or_above_the_width() {
    let statement = |clause: &str| {
        plane_deck(
            &format!(
                "\
Gp x1=0 y1=0 z1=0 x2=10 y2=0 z2=0 x3=10 y3=6 z3=0
+ thick=0.04 seg1=5 seg2=3
+ {clause}"
            ),
            "",
        )
    };
    let compat = |clause: &str| {
        // Compat reads line 1 as the title, so the clause moves to line 6.
        parse_with_options_reporting(&format!("title\n{}", statement(clause)), COMPAT)
            .unwrap_or_else(|error| panic!("{clause}: {error}"))
    };
    let clamp_warnings = |warnings: &[ParseWarning]| -> Vec<ParseWarning> {
        warnings
            .iter()
            .filter(|warning| warning.message.contains("clamped"))
            .cloned()
            .collect()
    };
    for (clause, explicit, axes) in [
        // Both axes above the width, as the issue's black-box deck.
        (
            "contact decay_rect (5, 3, 0, 2, 2, 4, 4, 2, 2)",
            "contact decay_rect (5, 3, 0, 2, 2, 1.98, 1.98, 2, 2)",
            &['x', 'y'][..],
        ),
        // A negative limit clamps the same way.
        (
            "contact decay_rect (5, 3, 0, 2, 2, 4, 4, -1, -1)",
            "contact decay_rect (5, 3, 0, 2, 2, 1.98, 1.98, -1, -1)",
            &['x', 'y'][..],
        ),
        // Equal on both axes: `>=` on y too, not FastHenry's `>`.
        (
            "contact decay_rect (5, 3, 0, 2, 2, 2, 2, -1, -1)",
            "contact decay_rect (5, 3, 0, 2, 2, 1.98, 1.98, -1, -1)",
            &['x', 'y'][..],
        ),
        // One axis only: the other keeps its own cell and decay.
        (
            "contact decay_rect (5, 3, 0, 2, 2, 1, 2, -1, -1)",
            "contact decay_rect (5, 3, 0, 2, 2, 1, 1.98, -1, -1)",
            &['y'][..],
        ),
        (
            "contact decay_rect (5, 3, 0, 2, 1, 3, 0.5, -1, -1)",
            "contact decay_rect (5, 3, 0, 2, 1, 1.98, 0.5, -1, -1)",
            &['x'][..],
        ),
        // The seven-value `contact rect` is the same clause.
        (
            "contact rect (5, 3, 0, 2, 2, 2, 5)",
            "contact rect (5, 3, 0, 2, 2, 1.98, 1.98)",
            &['x', 'y'][..],
        ),
    ] {
        let (clamped, warnings) = compat(clause);
        let (expected, explicit_warnings) = compat(explicit);
        assert_eq!(clamped.geometry, expected.geometry, "{clause}");
        assert!(clamp_warnings(&explicit_warnings).is_empty(), "{explicit}");
        let warnings = clamp_warnings(&warnings);
        assert_eq!(warnings.len(), axes.len(), "{clause}: {warnings:?}");
        for (warning, axis) in warnings.iter().zip(axes) {
            // The clause's own continuation line, not the `G` line.
            assert_eq!(warning.line, 6, "{clause}");
            assert!(
                warning.message.contains(&format!("{axis}cell="))
                    && warning.message.contains("0.99×")
                    && warning.message.contains("ground plane 'Gp'"),
                "{clause}: {}",
                warning.message
            );
        }
        // Native mode keeps the error.
        let error = parse(&statement(clause)).unwrap_err();
        assert!(
            error.message.contains("must be > 0 and smaller than"),
            "{clause}: {error}"
        );
    }
    // A cell ≤ 0 is still an error under compat.
    for clause in [
        "contact decay_rect (5, 3, 0, 2, 2, 0, 4, -1, -1)",
        "contact rect (5, 3, 0, 2, 2, 4, -1)",
    ] {
        let error =
            parse_with_options(&format!("title\n{}", statement(clause)), COMPAT).unwrap_err();
        assert!(
            error.message.contains("must be > 0 and smaller than"),
            "{clause}: {error}"
        );
    }
}

/// The clamp warnings take their clause's place among the statement's
/// other warnings, in source order (issue #145).
#[test]
fn compat_clamp_warnings_keep_source_order() {
    let deck = plane_deck(
        "\
Gp x1=0 y1=0 z1=0 x2=10 y2=0 z2=0 x3=10 y3=6 z3=0
+ thick=0.04 seg1=5 seg2=3
+ hole point (50, 50, 0) contact decay_rect (5, 3, 0, 2, 2, 4, 1, -1, -1)
+ hole point (60, 60, 0)",
        "",
    );
    let (_, warnings) = parse_with_options_reporting(&format!("title\n{deck}"), COMPAT).unwrap();
    let shape: Vec<(usize, bool)> = warnings
        .iter()
        .map(|warning| (warning.line, warning.message.contains("clamped")))
        .collect();
    assert_eq!(shape, [(6, false), (6, true), (7, false)], "{warnings:?}");
}

/// The unsupported-contact-shape message is user-facing documentation of
/// the grammars this reader accepts, so the `contact rect` spelling it
/// advertises has to be one the reader actually reads. Asserted by
/// lifting the advertised clause straight out of the message and parsing
/// it, which is what keeps the string from drifting away from
/// `apply_clause` again (issue #95).
#[test]
fn the_unsupported_shape_message_advertises_a_readable_contact_rect() {
    let error = parse(&refine_deck("contact wibble (5, 3, 0)")).unwrap_err();
    assert!(
        error.message.contains("'contact wibble' is not supported"),
        "an unsupported shape names itself, got: {}",
        error.message
    );
    let advertised = "contact rect (x, y, z, xwidth, ywidth, xcell, ycell)";
    assert!(
        error.message.contains(advertised),
        "the message must advertise the documented seven-value spelling, got: {}",
        error.message
    );
    // The advertised parameter names, filled in, must parse — and mean
    // the documented centre-and-widths rectangle, not the corners.
    let filled = advertised
        .replace("x, y, z", "5, 3, 0")
        .replace("xwidth, ywidth", "2, 2")
        .replace("xcell, ycell", "1, 1");
    assert_eq!(filled, "contact rect (5, 3, 0, 2, 2, 1, 1)");
    assert_eq!(
        parse_ok(&refine_deck(&filled)).geometry,
        parse_ok(&refine_deck("contact rect (4, 2, 0, 6, 4, 0)")).geometry,
    );
}

/// The corner-point plane every `contact point` / `contact line` test
/// below uses: 10 × 6 mm, 2 mm background cells each way, as a library
/// value carrying the given contacts.
fn refine_test_plane(contacts: Vec<ContactRegion>) -> GroundPlane {
    GroundPlane {
        lo: [0.0, 0.0],
        hi: [10e-3, 6e-3],
        z_top: 0.02e-3,
        thickness: 0.04e-3,
        nx: 5,
        ny: 3,
        sigma: 5.8e7,
        holes: Vec::new(),
        contacts,
        equipotentials: Vec::new(),
    }
}

/// The index of the cell whose extent (edges included) holds `value`.
fn cell_holding(edges: &[f64], value: f64) -> usize {
    edges
        .windows(2)
        .position(|pair| pair[0] - 1e-15 <= value && value <= pair[1] + 1e-15)
        .expect("the value lies on the plane")
}

const REFINE_PLANE: &str = "\
Gp x1=0 y1=0 z1=0 x2=10 y2=0 z2=0 x3=10 y3=6 z3=0
+ thick=0.04 seg1=5 seg2=3";

/// `refine_deck` behind the title line compat mode treats as prose.
fn compat_refine_deck(clause: &str) -> String {
    format!("title\n{}", refine_deck(clause))
}

/// A deck whose plane is `REFINE_PLANE` carrying one extra clause.
fn refine_deck(clause: &str) -> String {
    plane_deck(&format!("{REFINE_PLANE}\n+ {clause}"), "")
}

/// `contact point (x, y, z, xcell, ycell)` is one fine cell of exactly
/// `xcell × ycell` centred on the point, graded outward at ratio 2 —
/// the same region a `.contact` directive names by its corners. The
/// point is then that cell's centre, so the via landing on it (the
/// deck's `Nb` at (5, 3)) snaps to it exactly.
#[test]
fn contact_point_is_one_fine_cell_centred_on_the_point() {
    let point = parse_ok(&refine_deck("contact point (5, 3, 0, 0.5, 0.25)"));
    let directive = parse_ok(&plane_deck(
        REFINE_PLANE,
        ".contact Gp 4.75 2.875 5.25 3.125 nx=1 ny=1 ratio=2",
    ));
    assert_eq!(point.geometry, directive.geometry);
    assert_eq!(point.ports, directive.ports);

    let mesh = refine_test_plane(vec![ContactRegion::new(
        [4.75e-3, 2.875e-3],
        [5.25e-3, 3.125e-3],
        [1, 1],
        2.0,
    )])
    .mesh()
    .unwrap();
    let i = cell_holding(mesh.x_edges(), 5e-3);
    let j = cell_holding(mesh.y_edges(), 3e-3);
    assert!(mesh.dx(i) <= 0.5e-3 + 1e-15, "{}", mesh.dx(i));
    assert!(mesh.dy(j) <= 0.25e-3 + 1e-15, "{}", mesh.dy(j));
    let centre = mesh.centre(i, j);
    assert!((centre[0] - 5e-3).abs() < 1e-12 && (centre[1] - 3e-3).abs() < 1e-12);
    assert!(
        point
            .geometry
            .nodes()
            .iter()
            .any(|n| (n.x - 5e-3).abs() < 1e-12 && (n.y - 3e-3).abs() < 1e-12),
        "the landing snaps onto the refined cell's centre"
    );
}

/// A requested cell at or above the plane's background cell is
/// already met by the background mesh, so that axis is clamped to the
/// background cell rather than coarsened — and a point met on both
/// axes changes nothing at all.
///
/// A clamped axis spans the whole plane at the plane's own cell count
/// (issue #116): the axis is left exactly as the plane meshes it, so
/// the region a half-met point names is the plane's full 0 … 10 mm on
/// x cut into its own 5 background cells, not a band around the point.
#[test]
fn contact_point_never_coarsens_the_background() {
    let plain = parse_ok(&plane_deck(REFINE_PLANE, ""));
    let met = parse_ok(&refine_deck("contact point (5, 3, 0, 2, 3)"));
    assert_eq!(met.geometry, plain.geometry);

    // x asks for 4 mm (met by the 2 mm background: clamped, so x spans
    // the whole plane at its own nx=5 cells), y for 0.5 mm.
    let half = parse_ok(&refine_deck("contact point (5, 3, 0, 4, 0.5)"));
    let directive = parse_ok(&plane_deck(
        REFINE_PLANE,
        ".contact Gp 0 2.75 10 3.25 nx=5 ny=1 ratio=2",
    ));
    assert_eq!(half.geometry, directive.geometry);
}

/// The x coordinates the deck's nodes sit at, deduplicated and sorted:
/// a plane's x cell edges show up in its node positions, so two decks
/// whose planes mesh x identically have the same ones.
fn node_axis(deck: &Deck, axis: usize) -> Vec<f64> {
    let mut values: Vec<f64> = deck
        .geometry
        .nodes()
        .iter()
        .map(|n| if axis == 0 { n.x } else { n.y })
        .collect();
    values.sort_by(f64::total_cmp);
    values.dedup_by(|a, b| (*a - *b).abs() < 1e-12);
    values
}

/// A `contact point` met on one axis leaves that axis alone even when
/// its coordinate does *not* land on a background grid line. x = 5.3 mm
/// on this 2 mm-cell plane once cut a 4.3 … 6.3 mm band into x, moving
/// every x edge off 0/2/4/6/8/10 mm for a request x had already met;
/// now the clamped axis spans the plane and its edges are the plain
/// plane's, to the last bit. Issue #116.
#[test]
fn contact_point_met_on_one_axis_leaves_an_unaligned_axis_alone() {
    let plain = parse_ok(&plane_deck(REFINE_PLANE, ""));
    let unaligned = parse_ok(&refine_deck("contact point (5.3, 3, 0, 4, 0.5)"));
    assert_eq!(node_axis(&unaligned, 0), node_axis(&plain, 0));
    // y *is* refined, so the two differ there — the assertion above is
    // about x being untouched, not about the clause doing nothing.
    assert_ne!(node_axis(&unaligned, 1), node_axis(&plain, 1));

    // The mesh itself: the clamped axis's edges are the background's.
    let plain_mesh = refine_test_plane(Vec::new()).mesh().unwrap();
    let refined_mesh = refine_test_plane(vec![ContactRegion::new(
        [0.0, 2.75e-3],
        [10e-3, 3.25e-3],
        [5, 1],
        2.0,
    )])
    .mesh()
    .unwrap();
    assert_eq!(refined_mesh.x_edges().len(), plain_mesh.x_edges().len());
    for (a, b) in refined_mesh.x_edges().iter().zip(plain_mesh.x_edges()) {
        assert!((a - b).abs() < 1e-15, "x edge {a} vs {b}");
    }
    // The point's own cell still honours the y cell it asked for.
    let j = cell_holding(refined_mesh.y_edges(), 3e-3);
    assert!(
        refined_mesh.dy(j) <= 0.5e-3 + 1e-15,
        "{}",
        refined_mesh.dy(j)
    );
}

/// A met axis costs nothing even when the deck refines that same axis
/// somewhere else. The clamped band spans the whole plane, so it overlaps
/// every other band on its axis, and the mesher's merge rule keeps the
/// finer of two overlapping bands across the union of their extents: a
/// met-on-x `contact point` beside a 0.1 mm region near (1, 1) mm once
/// refined the entire 10 mm x axis to 0.1 mm — 100 cells, against the 11
/// that region costs on its own. Issue #124.
#[test]
fn a_met_axis_costs_nothing_beside_a_finer_refinement_on_it() {
    let fine = ".contact Gp 0.95 0.95 1.05 1.05 nx=1 ny=1 ratio=2";
    let both = parse_ok(&plane_deck(
        &format!("{REFINE_PLANE}\n+ contact point (5.3, 3, 0, 4, 0.5)"),
        fine,
    ));
    let alone = parse_ok(&plane_deck(REFINE_PLANE, fine));
    // x: the met axis is meshed exactly as the 0.1 mm region alone
    // meshes it — the clause adds no x cells at all.
    assert_eq!(node_axis(&both, 0), node_axis(&alone, 0));
    // y: the cell the point did ask for is still there.
    assert_ne!(node_axis(&both, 1), node_axis(&alone, 1));

    // The same, counted on the mesh the two regions build.
    let fine_region = ContactRegion::new([0.95e-3, 0.95e-3], [1.05e-3, 1.05e-3], [1, 1], 2.0);
    // The x band `contact point (5.3, 3, 0, 4, 0.5)` clamps to.
    let met_on_x = ContactRegion::new([0.0, 2.75e-3], [10e-3, 3.25e-3], [5, 1], 2.0);
    let both_mesh = refine_test_plane(vec![met_on_x, fine_region])
        .mesh()
        .unwrap();
    let alone_mesh = refine_test_plane(vec![fine_region]).mesh().unwrap();
    assert_eq!(alone_mesh.nx(), 11);
    assert_eq!(
        both_mesh.nx(),
        alone_mesh.nx(),
        "not the 100 of a 0.1 mm x axis"
    );
}

/// The same for `contact line`, which shares the per-axis loop: a strip
/// along x whose y cell is met by the background leaves y's edges as
/// they are even though neither end sits on a y grid line, and a strip
/// along y whose x cell is met leaves x's alone. Issue #116.
#[test]
fn contact_line_met_on_one_axis_leaves_an_unaligned_axis_alone() {
    let plain = parse_ok(&plane_deck(REFINE_PLANE, ""));
    // y = 3.1 mm is not a 2 mm y grid line (0/2/4/6), and ycell=3 mm is
    // met by the 2 mm background, so y is clamped; x is refined.
    let strip = parse_ok(&refine_deck("contact line (2, 3.1, 0, 8, 3.1, 0, 0.5, 3)"));
    let directive = parse_ok(&plane_deck(
        REFINE_PLANE,
        ".contact Gp 1.75 0 8.25 6 nx=13 ny=3 ratio=2",
    ));
    assert_eq!(strip.geometry, directive.geometry);
    assert_eq!(node_axis(&strip, 1), node_axis(&plain, 1));
    assert_ne!(node_axis(&strip, 0), node_axis(&plain, 0));

    // …and the other way round: a strip along y with x already met.
    let column = parse_ok(&refine_deck("contact line (5.3, 1, 0, 5.3, 5, 0, 4, 0.5)"));
    let column_directive = parse_ok(&plane_deck(
        REFINE_PLANE,
        ".contact Gp 0 0.75 10 5.25 nx=5 ny=9 ratio=2",
    ));
    assert_eq!(column.geometry, column_directive.geometry);
    assert_eq!(node_axis(&column, 0), node_axis(&plain, 0));
}

/// A point near the plane's edge: its region is clipped to the plane
/// and widened over the sliver it leaves, and the widened band is cut
/// into cells no coarser than the one requested — the cell holding the
/// point still honours `xcell`.
#[test]
fn contact_point_at_the_plane_edge_keeps_its_cell_size() {
    let edge = parse_ok(&refine_deck("contact point (0.8, 3, 0, 1, 1)"));
    let directive = parse_ok(&plane_deck(
        REFINE_PLANE,
        ".contact Gp 0.3 2.5 1.3 3.5 nx=1 ny=1 ratio=2",
    ));
    // The same mesh, up to the last bit of `0.8 − 0.5` against `0.3`.
    let (a, b) = (edge.geometry.nodes(), directive.geometry.nodes());
    assert_eq!(a.len(), b.len());
    assert_eq!(
        edge.geometry.segment_count(),
        directive.geometry.segment_count()
    );
    for (p, q) in a.iter().zip(b) {
        assert!((p.x - q.x).abs() < 1e-15 && (p.y - q.y).abs() < 1e-15 && p.z == q.z);
    }
    let mesh = refine_test_plane(vec![ContactRegion::new(
        [0.3e-3, 2.5e-3],
        [1.3e-3, 3.5e-3],
        [1, 1],
        2.0,
    )])
    .mesh()
    .unwrap();
    let i = cell_holding(mesh.x_edges(), 0.8e-3);
    assert!(mesh.dx(i) <= 1e-3 + 1e-15, "{}", mesh.dx(i));
    // Exactly on the plane's corner is still on the plane.
    parse_ok(&refine_deck("contact point (0, 0, 0, 0.5, 0.5)"));
    parse_ok(&refine_deck("contact point (10, 6, 0, 0.5, 0.5)"));
}

/// `contact line` along x refines a one-cell-high strip covering the
/// segment plus half a cell past each end; a zero-length line is
/// exactly the `contact point` at its ends.
#[test]
fn contact_line_along_an_axis_is_a_padded_strip() {
    let strip = parse_ok(&refine_deck("contact line (2, 3, 0, 8, 3, 0, 0.5, 0.25)"));
    // x: 1.75 … 8.25 is 13 cells of 0.5 mm; y: one 0.25 mm cell.
    let directive = parse_ok(&plane_deck(
        REFINE_PLANE,
        ".contact Gp 1.75 2.875 8.25 3.125 nx=13 ny=1 ratio=2",
    ));
    assert_eq!(strip.geometry, directive.geometry);
    // The ends may be given either way round.
    let reversed = parse_ok(&refine_deck("contact line (8, 3, 0, 2, 3, 0, 0.5, 0.25)"));
    assert_eq!(reversed.geometry, strip.geometry);

    let degenerate = parse_ok(&refine_deck("contact line (5, 3, 0, 5, 3, 0, 0.5, 0.25)"));
    let point = parse_ok(&refine_deck("contact point (5, 3, 0, 0.5, 0.25)"));
    assert_eq!(degenerate.geometry, point.geometry);
}

/// A diagonal `contact line` refines its whole (padded) bounding box.
/// On this engine's tensor-product mesh that is not a compromise: a
/// refined band on one axis spans the plane on the other, so any
/// refinement that covers the line — a chain of small rectangles
/// included — has these same x- and y-bands, and their crossing is the
/// box. The cost is stated: 13 × 9 fine cells here, where a mesh free
/// to follow the diagonal would need about 13 + 9.
#[test]
fn contact_line_on_a_diagonal_refines_its_bounding_box() {
    let diagonal = parse_ok(&refine_deck("contact line (2, 1, 0, 8, 5, 0, 0.5, 0.5)"));
    let directive = parse_ok(&plane_deck(
        REFINE_PLANE,
        ".contact Gp 1.75 0.75 8.25 5.25 nx=13 ny=9 ratio=2",
    ));
    assert_eq!(diagonal.geometry, directive.geometry);

    // Every cell the line passes through honours the requested size.
    let mesh = refine_test_plane(vec![ContactRegion::new(
        [1.75e-3, 0.75e-3],
        [8.25e-3, 5.25e-3],
        [13, 9],
        2.0,
    )])
    .mesh()
    .unwrap();
    for step in 0..=600 {
        let t = f64::from(step) / 600.0;
        let (x, y) = (2e-3 + t * 6e-3, 1e-3 + t * 4e-3);
        let i = cell_holding(mesh.x_edges(), x);
        let j = cell_holding(mesh.y_edges(), y);
        assert!(mesh.dx(i) <= 0.5e-3 + 1e-15, "dx {} at x={x}", mesh.dx(i));
        assert!(mesh.dy(j) <= 0.5e-3 + 1e-15, "dy {} at y={y}", mesh.dy(j));
    }
}

/// Every `contact point` / `contact line` value the reader cannot
/// honour is rejected by name on the statement's own line.
#[test]
fn contact_point_and_line_parameter_errors() {
    for (clause, expected) in [
        // The pre-#100 three-value form is a point with no cell size:
        // not guessed at.
        ("contact point (5, 3, 0)", "takes 5 values"),
        ("contact point (5, 3, 0, 1, 1, 1)", "takes 5 values"),
        ("contact line (1, 1, 0, 9, 5, 0, 0.2)", "takes 8 values"),
        ("contact point (5, 3, 0, 0, 1)", "xcell=0"),
        ("contact point (5, 3, 0, 1, -1)", "ycell=-0.001"),
        ("contact line (1, 1, 0, 9, 5, 0, 0.2, 0)", "ycell=0"),
        // z is checked against the plane's slab, as every clause's is.
        (
            "contact point (5, 3, 3, 1, 1)",
            "is not in ground plane 'Gp'",
        ),
        (
            "contact line (1, 1, 0, 9, 5, 3, 0.2, 0.2)",
            "is not in ground plane 'Gp'",
        ),
        // …and x/y against its footprint.
        (
            "contact point (11, 3, 0, 1, 1)",
            "is outside ground plane 'Gp'",
        ),
        (
            "contact line (1, 1, 0, 9, 7, 0, 0.2, 0.2)",
            "is outside ground plane 'Gp'",
        ),
    ] {
        let error = parse(&refine_deck(clause)).unwrap_err();
        assert_eq!(error.line, 3, "'{clause}' reports the statement's line");
        assert!(
            error.message.contains(expected),
            "'{clause}' must name what it rejects, got: {}",
            error.message
        );
    }
}

/// `contact circle` is rejected by name on the statement's own line,
/// whatever value list it carries — there is no arity to get right,
/// because no contact shape of that name is documented (`circle` is a
/// *hole* shape). The error says that, and names the bounding-square
/// alternative rather than leaving the reader to guess. Issue #109.
#[test]
fn contact_circle_is_rejected_by_name_and_names_the_bounding_square() {
    for clause in [
        // The shape as a `hole circle`'s values would spell it…
        "contact circle (5, 3, 0, 1)",
        // …and as the other `contact` shapes' cell sizes would.
        "contact circle (5, 3, 0, 1, 0.5, 0.5)",
        "contact circle (5, 3, 0, 1, 0.5)",
        "contact circle (5, 3, 1)",
    ] {
        let error = parse(&refine_deck(clause)).unwrap_err();
        assert_eq!(error.line, 3, "'{clause}' reports the statement's line");
        for expected in [
            "'contact circle' is not supported",
            "no contact shape of that name is documented",
            "hole circle (x, y, z, r)",
            "contact decay_rect (x, y, z, 2r, 2r, xcell, ycell, xmaxcell, ymaxcell)",
            "contact point (x, y, z, xcell, ycell)",
        ] {
            assert!(
                error.message.contains(expected),
                "'{clause}' must name {expected}, got: {}",
                error.message
            );
        }
    }
}

/// The alternative that error names is the whole of what a disc could
/// mean on this mesh, which is why nothing is lost by rejecting the
/// shape: `contact decay_rect` over the disc's bounding square refines
/// every cell the disc touches — and, because the mesh is a tensor
/// product, the square's corners with it. That over-refinement is the
/// disc's cost here (4/π of its area), not an approximation of the
/// request: a refined x-band spans the plane in y, so any refinement
/// covering the disc has these same bands and their crossing is the
/// square. Issue #109, the same argument as the diagonal `contact
/// line`'s.
#[test]
fn a_discs_bounding_square_is_what_refining_a_disc_costs() {
    // A 1 mm disc at the plane's centre, asking for 0.5 mm cells:
    // centre (5, 3), full widths 2r = 2 mm each way, 4 × 4 fine cells.
    let deck = parse_ok(&refine_deck(
        "contact decay_rect (5, 3, 0, 2, 2, 0.5, 0.5, -1, -1)",
    ));
    let ratio = 1.0 / (1.0 - 0.5 / 2.0);
    let plane = refine_test_plane(vec![ContactRegion::graded_per_axis(
        [4e-3, 2e-3],
        [6e-3, 4e-3],
        [4, 4],
        [ratio, ratio],
    )]);
    let mesh = plane.mesh().unwrap();
    assert_eq!(deck.geometry.nodes().len(), mesh.nx() * mesh.ny() + 1);
    assert_eq!(deck.geometry.segment_count(), mesh.bars() + 1);

    // Every cell holding a point inside the disc honours the request…
    let fine_at = |mesh: &fasterhenry::plane::PlaneMesh, x: f64, y: f64| {
        let i = cell_holding(mesh.x_edges(), x);
        let j = cell_holding(mesh.y_edges(), y);
        mesh.dx(i) <= 0.5e-3 + 1e-15 && mesh.dy(j) <= 0.5e-3 + 1e-15
    };
    for step in 0..720 {
        let angle = f64::from(step) * std::f64::consts::TAU / 720.0;
        for radius in [0.0, 0.5e-3, 0.999e-3] {
            let (x, y) = (5e-3 + radius * angle.cos(), 3e-3 + radius * angle.sin());
            assert!(fine_at(&mesh, x, y), "coarse cell at ({x}, {y})");
        }
    }
    // …and so does the bounding square's corner, which the disc misses
    // by a quarter of its own radius: that is the stated cost, 4/π of
    // the disc's area refined instead of the disc.
    let corner = [4.25e-3f64, 2.25e-3f64];
    assert!(
        (corner[0] - 5e-3).hypot(corner[1] - 3e-3) > 1e-3,
        "the sampled corner is outside the disc"
    );
    assert!(fine_at(&mesh, corner[0], corner[1]));

    // The rim itself lies on the square's edge, so a cell outside may
    // graze it — pad each width by one cell (as `contact point` pads by
    // half a cell on each side) and the rim's own cells are fine too.
    let padded = refine_test_plane(vec![ContactRegion::graded_per_axis(
        [3.75e-3, 1.75e-3],
        [6.25e-3, 4.25e-3],
        [5, 5],
        [1.0 / (1.0 - 0.5 / 2.5); 2],
    )])
    .mesh()
    .unwrap();
    let deck = parse_ok(&refine_deck(
        "contact decay_rect (5, 3, 0, 2.5, 2.5, 0.5, 0.5, -1, -1)",
    ));
    assert_eq!(deck.geometry.nodes().len(), padded.nx() * padded.ny() + 1);
    for step in 0..720 {
        let angle = f64::from(step) * std::f64::consts::TAU / 720.0;
        let (x, y) = (5e-3 + 1e-3 * angle.cos(), 3e-3 + 1e-3 * angle.sin());
        assert!(
            fine_at(&padded, x, y),
            "coarse cell on the rim at ({x}, {y})"
        );
    }
}

/// The same mesh up to the last bit of a coordinate: a trace's side
/// lines sit at `y ± offset`, which need not round to the same double
/// as the offset position written out in the deck.
fn assert_same_mesh(a: &Deck, b: &Deck) {
    let (p, q) = (a.geometry.nodes(), b.geometry.nodes());
    assert_eq!(p.len(), q.len());
    assert_eq!(a.geometry.segment_count(), b.geometry.segment_count());
    for (m, n) in p.iter().zip(q) {
        assert!(
            (m.x - n.x).abs() < 1e-15 && (m.y - n.y).abs() < 1e-15 && m.z == n.z,
            "{m:?} vs {n:?}"
        );
    }
}

/// `contact trace` along x is exactly the documented five `contact
/// line`s: under the trace (its centre line and both edges) cells no
/// wider than `trace_width/2` across it, the lines `1.5 · trace_width`
/// either side no wider than `trace_width`, and the trace's own length
/// along it (no refinement there once it reaches the background cell).
/// `scale_factor` has no effect on an axis-aligned trace, and the ends
/// may be given either way round.
#[test]
fn contact_trace_along_x_is_the_documented_five_lines() {
    let trace = parse_ok(&refine_deck("contact trace (2, 3, 0, 8, 3, 0, 0.4, 1)"));
    let lines = parse_ok(&refine_deck(
        "contact line (2, 3, 0, 8, 3, 0, 6, 0.2)\n\
         + contact line (2, 3.2, 0, 8, 3.2, 0, 6, 0.2)\n\
         + contact line (2, 2.8, 0, 8, 2.8, 0, 6, 0.2)\n\
         + contact line (2, 3.6, 0, 8, 3.6, 0, 6, 0.4)\n\
         + contact line (2, 2.4, 0, 8, 2.4, 0, 6, 0.4)",
    ));
    assert_same_mesh(&trace, &lines);
    let plain = parse_ok(&plane_deck(REFINE_PLANE, ""));
    assert_ne!(
        trace.geometry, plain.geometry,
        "the trace refines the plane"
    );

    let scaled = parse_ok(&refine_deck("contact trace (2, 3, 0, 8, 3, 0, 0.4, 7)"));
    assert_eq!(
        scaled.geometry, trace.geometry,
        "scale_factor has no effect"
    );
    let reversed = parse_ok(&refine_deck("contact trace (8, 3, 0, 2, 3, 0, 0.4, 1)"));
    assert_eq!(reversed.geometry, trace.geometry);
}

/// The same along y, checked on the mesh itself: every cell under the
/// trace is no wider (in x) than `trace_width/2`, every cell out to
/// `1.5 · trace_width` either side no wider than `trace_width`, and a
/// trace shorter than the background cell refines along its length to
/// that length.
#[test]
fn contact_trace_along_y_refines_across_it_only() {
    let trace = parse_ok(&refine_deck("contact trace (5, 1, 0, 5, 5, 0, 0.4, 3)"));
    let lines = parse_ok(&refine_deck(
        "contact line (5, 1, 0, 5, 5, 0, 0.2, 4)\n\
         + contact line (5.2, 1, 0, 5.2, 5, 0, 0.2, 4)\n\
         + contact line (4.8, 1, 0, 4.8, 5, 0, 0.2, 4)\n\
         + contact line (5.6, 1, 0, 5.6, 5, 0, 0.4, 4)\n\
         + contact line (4.4, 1, 0, 4.4, 5, 0, 0.4, 4)",
    ));
    assert_same_mesh(&trace, &lines);

    // The same five regions through the library (y along the trace is
    // 4 mm, at or above the 2 mm background cell, so it is clamped).
    let regions = [(5.0, 0.2), (5.2, 0.2), (4.8, 0.2), (5.6, 0.4), (4.4, 0.4)]
        .iter()
        .map(|&(x, cell): &(f64, f64)| {
            ContactRegion::new(
                [(x - cell / 2.0) * 1e-3, 0.0],
                [(x + cell / 2.0) * 1e-3, 6e-3],
                [1, 3],
                2.0,
            )
        })
        .collect();
    let mesh = refine_test_plane(regions).mesh().unwrap();
    for step in 0..=240 {
        let x = 5e-3 + (f64::from(step) / 240.0 - 0.5) * 1.2e-3;
        let i = cell_holding(mesh.x_edges(), x);
        let limit = if (x - 5e-3).abs() <= 0.2e-3 + 1e-12 {
            0.2e-3
        } else {
            0.4e-3
        };
        assert!(mesh.dx(i) <= limit + 1e-15, "dx {} at x={x}", mesh.dx(i));
    }

    // A 1 mm trace against a 2 mm background: 1 mm cells along it.
    let short = parse_ok(&refine_deck("contact trace (5, 2, 0, 5, 3, 0, 0.4, 1)"));
    let short_lines = parse_ok(&refine_deck(
        "contact line (5, 2, 0, 5, 3, 0, 0.2, 1)\n\
         + contact line (5.2, 2, 0, 5.2, 3, 0, 0.2, 1)\n\
         + contact line (4.8, 2, 0, 4.8, 3, 0, 0.2, 1)\n\
         + contact line (5.6, 2, 0, 5.6, 3, 0, 0.4, 1)\n\
         + contact line (4.4, 2, 0, 4.4, 3, 0, 0.4, 1)",
    ));
    assert_same_mesh(&short, &short_lines);
}

/// Only the trace's own ends are checked against the plane's footprint:
/// the refining lines beside a trace running along the plane's edge
/// fall partly off it, and are clipped like any other region.
#[test]
fn contact_trace_along_the_plane_edge_is_accepted() {
    let edge = parse_ok(&refine_deck("contact trace (1, 0.1, 0, 9, 0.1, 0, 0.4, 1)"));
    let plain = parse_ok(&plane_deck(REFINE_PLANE, ""));
    assert_ne!(edge.geometry, plain.geometry);
    // Cells no taller than 0.2 mm under the trace put a cell centre
    // within 0.1 mm of y = 0.1 mm, which the 2 mm background (centres
    // at y = 1, 3, 5 mm) never has; the via's nodes sit at y = 3 mm.
    assert!(
        edge.geometry
            .nodes()
            .iter()
            .any(|n| (n.y - 0.1e-3).abs() <= 0.1e-3 + 1e-15),
        "a refined cell lies under the trace"
    );
    // Written out by hand, the line at y = −0.5 mm is off the plane.
    let error = parse(&refine_deck(
        "contact line (1, -0.5, 0, 9, -0.5, 0, 8, 0.4)",
    ))
    .unwrap_err();
    assert!(error.message.contains("is outside ground plane 'Gp'"));
}

/// A trace not parallel to x or y is rejected by name on the
/// statement's own line: the public description of how `scale_factor`
/// applies to it does not determine the cell size (see
/// `docs/fasthenry-compat.md`, "Decision: a diagonal `contact trace`").
/// The error names the explicit alternative, `contact line`.
#[test]
fn a_diagonal_contact_trace_is_rejected_and_names_the_alternative() {
    for clause in [
        "contact trace (1, 1, 0, 9, 5, 0, 0.2, 1)",
        "contact trace (1, 1, 0, 5, 5, 0, 0.2, 10)",
        "contact trace (5, 1, 0, 5.1, 5, 0, 0.2, 1)",
    ] {
        let error = parse(&refine_deck(clause)).unwrap_err();
        assert_eq!(error.line, 3, "'{clause}' reports the statement's line");
        for expected in [
            "'contact trace'",
            "is not parallel to x or y",
            "a diagonal 'contact trace' is not supported",
            "scale_factor",
            "contact line (x0, y0, z0, x1, y1, z1, xcell, ycell)",
        ] {
            assert!(
                error.message.contains(expected),
                "'{clause}' must name {expected}, got: {}",
                error.message
            );
        }
    }
}

/// Compat mode (issue #157): a diagonal `contact trace` is the
/// bounding-box `contact rect` padded by `3w/2`, with cells
/// `(w/2)·s^min(|tan θ|, |cot θ|)`. The 30° and 60° mirror images use
/// the same cell, and 45° uses the full `s`.
#[test]
fn compat_diagonal_contact_trace_is_its_padded_bounding_box() {
    let (w, s) = (0.4f64, 4.0f64);
    let a = 4.0 / 3.0f64.sqrt(); // 4·tan 30°
    for (span, k) in [([4.0, a], a / 4.0), ([a, 4.0], a / 4.0), ([3.0, 3.0], 1.0)] {
        let (x0, y0) = (2.0f64, 1.0f64);
        let trace = parse_compat(&compat_refine_deck(&format!(
            "contact trace ({x0}, {y0}, 0, {}, {}, 0, {w}, {s})",
            x0 + span[0],
            y0 + span[1]
        )))
        .unwrap();
        let cell = w / 2.0 * s.powf(k);
        let rect = parse_compat(&compat_refine_deck(&format!(
            "contact rect ({}, {}, 0, {}, {}, {cell}, {cell})",
            x0 + span[0] / 2.0,
            y0 + span[1] / 2.0,
            span[0] + 3.0 * w,
            span[1] + 3.0 * w
        )))
        .unwrap();
        assert_same_mesh(&trace, &rect);
        let plain = parse_ok(&plane_deck(REFINE_PLANE, ""));
        assert_ne!(trace.geometry, plain.geometry);
    }
}

/// The compat diagonal trace warns on its own line, naming the
/// approximation; natively it stays rejected.
#[test]
fn compat_diagonal_contact_trace_warns_and_native_still_rejects() {
    let text = refine_deck("contact trace (1, 1, 0, 5, 3, 0, 0.2, 2)");
    let (_, warnings) = parse_compat_warned(&format!("title\n{text}"));
    let warning = warnings
        .iter()
        .find(|w| w.message.contains("diagonal 'contact trace' approximated"))
        .expect("a diagonal trace warns");
    assert_eq!(warning.line, 6, "the clause's own physical line");
    assert!(warning.message.contains("bounding box"));
    let error = parse(&text).unwrap_err();
    assert!(error
        .message
        .contains("a diagonal 'contact trace' is not supported"));
    // An axis-aligned trace does not warn in compat mode.
    let (_, warnings) = parse_compat_warned(&compat_refine_deck(
        "contact trace (2, 3, 0, 8, 3, 0, 0.4, 1)",
    ));
    assert!(warnings.iter().all(|w| !w.message.contains("diagonal")));
}

/// Every `contact trace` value the reader cannot honour is rejected by
/// name on the statement's own line.
#[test]
fn contact_trace_parameter_errors() {
    for (clause, expected) in [
        ("contact trace (1, 3, 0, 9, 3, 0, 0.2)", "takes 8 values"),
        (
            "contact trace (1, 3, 0, 9, 3, 0, 0.2, 1, 1)",
            "takes 8 values",
        ),
        ("contact trace (1, 3, 0, 9, 3, 0, 0, 1)", "trace_width=0"),
        (
            "contact trace (1, 3, 0, 9, 3, 0, -0.2, 1)",
            "trace_width=-0.0002",
        ),
        ("contact trace (1, 3, 0, 9, 3, 0, 0.2, 0)", "scale_factor=0"),
        (
            "contact trace (1, 3, 0, 9, 3, 0, 0.2, -1)",
            "scale_factor=-1",
        ),
        ("contact trace (5, 3, 0, 5, 3, 0, 0.2, 1)", "zero length"),
        // z is checked against the plane's slab, as every clause's is.
        (
            "contact trace (1, 3, 0, 9, 3, 3, 0.2, 1)",
            "is not in ground plane 'Gp'",
        ),
        // …and x/y of the trace's own ends against its footprint.
        (
            "contact trace (1, 3, 0, 11, 3, 0, 0.2, 1)",
            "is outside ground plane 'Gp'",
        ),
    ] {
        let error = parse(&refine_deck(clause)).unwrap_err();
        assert_eq!(error.line, 3, "'{clause}' reports the statement's line");
        assert!(
            error.message.contains(expected),
            "'{clause}' must name what it rejects, got: {}",
            error.message
        );
    }
}

/// A deck that names a contact *area*: `contact equiv_rect` ties every
/// cell centre inside its rectangle to the one node it names, and a
/// reference to that node — here through `.equiv` — lands on the tie
/// rather than on the nearest single cell centre.
#[test]
fn equiv_rect_ties_its_rectangle_to_the_node_it_names() {
    let deck = parse_ok(
        "\
.units mm
.default sigma=5.8e4
Gp x1=0 y1=0 z1=0 x2=10 y2=0 z2=0 x3=10 y3=6 z3=0
+ thick=0.035 seg1=5 seg2=3
+ contact equiv_rect Npad (5, 3, 0, 6, 3)
Nt x=5 y=3 z=0.5
Nb x=5 y=3 z=0.2
Ev Nt Nb w=0.2 h=0.2
.equiv Nb Npad
.external Nt Nb
.freq fmin=1 fmax=1 ndec=1
.end
",
    );
    // The same plane through the library: cell centres sit at
    // x = 1, 3, 5, 7, 9 and y = 1, 3, 5 mm, so the 6 × 3 mm rectangle
    // about (5, 3) ties the three cells of the middle row with
    // x ∈ {3, 5, 7}.
    let plane = GroundPlane {
        lo: [0.0, 0.0],
        hi: [10e-3, 6e-3],
        z_top: 0.035e-3 / 2.0,
        thickness: 0.035e-3,
        nx: 5,
        ny: 3,
        sigma: 5.8e7,
        holes: Vec::new(),
        contacts: Vec::new(),
        equipotentials: vec![Equipotential::centred([5e-3, 3e-3], [6e-3, 3e-3])],
    };
    let mut geometry = Geometry::new();
    let centres = plane.build_into(&mut geometry).unwrap();
    let tie = plane.equipotential_node(&centres, 0).unwrap().unwrap();
    for (i, column) in centres.iter().enumerate().skip(1).take(3) {
        assert_eq!(column[1], Some(tie), "cell ({i}, 1) joins the tie");
    }
    // 15 cells become 13 nodes (three tied into one), plus the via's
    // top node; the two bars inside the patch are gone, and the via is
    // the one segment the deck adds.
    assert_eq!(deck.geometry.nodes().len(), 13 + 1);
    assert_eq!(deck.geometry.segment_count(), 22 - 2 + 1);
    assert_eq!(deck.geometry.nodes().len(), geometry.nodes().len() + 1);
    assert_eq!(deck.geometry.segment_count(), geometry.segment_count() + 1);
    // The via's lower end is the patch's tie node — the plane is built
    // first, so the library's node ids are the deck's.
    let via = deck.geometry.segment_defs()[deck.geometry.segment_count() - 1];
    assert_eq!(via.b, tie, "the via lands on the contact area");
    let node = deck.geometry.nodes()[tie.0];
    assert!((node.x - 5e-3).abs() < 1e-12, "{}", node.x);
    assert!((node.y - 3e-3).abs() < 1e-12, "{}", node.y);
}

/// The named node is an ordinary deck node: a port may drive it
/// directly, without `.equiv`.
#[test]
fn a_contact_area_node_can_be_named_by_a_port() {
    let deck = parse_ok(
        "\
.units mm
.default sigma=5.8e4
Gp x1=0 y1=0 z1=0 x2=10 y2=0 z2=0 x3=10 y3=6 z3=0
+ thick=0.035 seg1=5 seg2=3
+ contact equiv_rect Npad (5, 3, 0, 6, 3)
+ Nfar (9, 5, 0)
.external Npad Nfar
.freq fmin=1 fmax=1 ndec=1
.end
",
    );
    assert_eq!(deck.geometry.nodes().len(), 13);
    assert_eq!(deck.ports.len(), 1);
    // The port's positive end is the tie node, its negative the nearest
    // live centre to the plain in-plane node — two different nodes.
    assert_ne!(deck.ports[0].positive, deck.ports[0].negative);
}

/// `contact connection` is the documented shorthand: the same rectangle
/// tied by an `equiv_rect` *and* refined by a `decay_rect` whose cells
/// are the widths divided by `ratio`, with no decay limit. Writing the
/// two clauses out by hand must give exactly the same deck.
#[test]
fn connection_is_an_equiv_rect_plus_a_decay_rect() {
    let deck = |clauses: &str| {
        parse_ok(&format!(
            "\
.units mm
.default sigma=5.8e4
Gp x1=0 y1=0 z1=0 x2=10 y2=0 z2=0 x3=10 y3=6 z3=0
+ thick=0.035 seg1=5 seg2=3
+ {clauses}
Nt x=5 y=3 z=0.5
Nb x=5 y=3 z=0.2
Ev Nt Nb w=0.2 h=0.2
.equiv Nb Npad
.external Nt Nb
.freq fmin=1 fmax=1 ndec=1
.end
"
        ))
    };
    let shorthand = deck("contact connection Npad (5, 3, 0, 2, 2, 4)");
    let written_out = deck(
        "contact equiv_rect Npad (5, 3, 0, 2, 2)\n\
         + contact decay_rect (5, 3, 0, 2, 2, 0.5, 0.5, -1, -1)",
    );
    assert_eq!(shorthand.geometry, written_out.geometry);
    assert_eq!(shorthand.ports, written_out.ports);
    // …and the pairing does its job: the refined rectangle is cut into
    // `ratio` cells per axis, every one of them tied.
    let plane = GroundPlane {
        lo: [0.0, 0.0],
        hi: [10e-3, 6e-3],
        z_top: 0.035e-3 / 2.0,
        thickness: 0.035e-3,
        nx: 5,
        ny: 3,
        sigma: 5.8e7,
        holes: Vec::new(),
        contacts: vec![ContactRegion::graded_per_axis(
            [4e-3, 2e-3],
            [6e-3, 4e-3],
            [4, 4],
            [1.0 / (1.0 - 0.25), 1.0 / (1.0 - 0.25)],
        )],
        equipotentials: vec![Equipotential::centred([5e-3, 3e-3], [2e-3, 2e-3])],
    };
    let mut geometry = Geometry::new();
    let centres = plane.build_into(&mut geometry).unwrap();
    let tie = plane.equipotential_node(&centres, 0).unwrap().unwrap();
    let mesh = plane.mesh().unwrap();
    let tied = (0..mesh.nx())
        .flat_map(|i| (0..mesh.ny()).map(move |j| (i, j)))
        .filter(|&(i, j)| centres[i][j] == Some(tie))
        .count();
    assert_eq!(tied, 16, "the 4 × 4 fine cells of the rectangle are tied");
    assert_eq!(shorthand.geometry.nodes().len(), geometry.nodes().len() + 1);
    assert_eq!(
        shorthand.geometry.segment_count(),
        geometry.segment_count() + 1
    );
}

/// Every way a named contact area can be written wrong is rejected on
/// the statement's own line, naming what it rejects.
#[test]
fn equiv_rect_and_connection_parameter_errors() {
    let bad = |clause: &str| -> ParseError {
        let deck = plane_deck(
            &format!(
                "\
Gp x1=0 y1=0 z1=0 x2=10 y2=0 z2=0 x3=10 y3=6 z3=0
+ thick=0.04 seg1=5 seg2=3
+ {clause}"
            ),
            "",
        );
        match parse(&deck) {
            Ok(_) => panic!("'{clause}' was accepted"),
            Err(error) => error,
        }
    };
    for (clause, expected) in [
        // The node name is the point of the clause, so its absence is
        // an error rather than an anonymous contact area.
        (
            "contact equiv_rect (5, 3, 0, 2, 2)",
            "names the node it ties",
        ),
        (
            "contact connection (5, 3, 0, 2, 2, 2)",
            "names the node it ties",
        ),
        (
            "contact equiv_rect Xpad (5, 3, 0, 2, 2)",
            "is not a node name",
        ),
        // The value list is the centre-and-widths spelling, not corners.
        (
            "contact equiv_rect Npad (4, 2, 0, 6, 4, 0)",
            "takes 5 values",
        ),
        (
            "contact equiv_rect Npad (5, 3, 0, 0, 2)",
            "xwidth=0 must be > 0",
        ),
        (
            "contact equiv_rect Npad (5, 3, 0, 2, -1)",
            "ywidth=-0.001 must be > 0",
        ),
        // The z is checked against the plane's slab, as every other
        // clause's is.
        (
            "contact equiv_rect Npad (5, 3, 3, 2, 2)",
            "is not in ground plane 'Gp'",
        ),
        // …and the rectangle's centre against its footprint.
        (
            "contact equiv_rect Npad (50, 3, 0, 2, 2)",
            "is outside ground plane 'Gp'",
        ),
        ("contact connection Npad (5, 3, 0, 2, 2)", "takes 6 values"),
        (
            "contact connection Npad (5, 3, 0, 2, 2, 1)",
            "ratio=1 must be > 1",
        ),
        // A node name on a clause that names no node is a mistake, not
        // a token to drop.
        (
            "hole rect Npad (0.5, 4.5, 0, 1.5, 5.5, 0)",
            "'hole rect' takes no node name",
        ),
        (
            "contact rect Npad (4, 2, 0, 6, 4, 0)",
            "'contact rect' takes no node name",
        ),
    ] {
        let error = bad(clause);
        assert_eq!(error.line, 3, "'{clause}' reports the statement's line");
        assert!(
            error.message.contains(expected),
            "'{clause}' must name what it rejects, got: {}",
            error.message
        );
    }

    // A name the deck already uses is the ordinary duplicate-node error.
    assert!(bad("contact equiv_rect Nt (5, 3, 0, 2, 2)")
        .message
        .contains("duplicate node name 'Nt'"));

    // A rectangle small enough to fall between two cell centres ties
    // nothing, and the deck is told so rather than silently landing on
    // a neighbouring cell.
    let error = parse(&plane_deck(
        "\
Gp x1=0 y1=0 z1=0 x2=10 y2=0 z2=0 x3=10 y3=6 z3=0
+ thick=0.04 seg1=5 seg2=3
+ contact equiv_rect Npad (2, 2, 0, 0.5, 0.5)",
        "",
    ))
    .unwrap_err();
    assert_eq!(error.line, 3);
    assert!(
        error.message.contains("covers no live cell"),
        "got: {}",
        error.message
    );
}

/// `contact initial_grid (n1, n2)` is `seg1=n1 seg2=n2` — the
/// equivalence the clause's own public description states — and the
/// plane it builds is **not** the transposed one. The plane here is 10 ×
/// 6 mm and the counts 5 × 3, so a transposition would be visible
/// (issue #113).
#[test]
fn the_initial_grid_is_seg1_and_seg2_and_is_not_transposed() {
    let grid = parse_ok(&plane_deck(
        "\
Gp x1=0 y1=0 z1=0 x2=10 y2=0 z2=0 x3=10 y3=6 z3=0
+ thick=0.04 contact initial_grid (5, 3)",
        "",
    ));
    let segments = parse_ok(&plane_deck(
        "\
Gp x1=0 y1=0 z1=0 x2=10 y2=0 z2=0 x3=10 y3=6 z3=0
+ thick=0.04 seg1=5 seg2=3",
        "",
    ));
    assert_eq!(grid.geometry, segments.geometry);
    let transposed = parse_ok(&plane_deck(
        "\
Gp x1=0 y1=0 z1=0 x2=10 y2=0 z2=0 x3=10 y3=6 z3=0
+ thick=0.04 seg1=3 seg2=5",
        "",
    ));
    assert_ne!(
        grid.geometry, transposed.geometry,
        "5 × 3 and 3 × 5 must not be the same mesh, or this test proves nothing"
    );

    // Like `seg1`/`seg2`, the counts follow the *edges*: p1 → p2 runs
    // along y here, so the first value is the y count.
    let rotated = parse_ok(&plane_deck(
        "\
Gp x1=0 y1=0 z1=0 x2=0 y2=6 z2=0 x3=10 y3=6 z3=0
+ thick=0.04 contact initial_grid (3, 5)",
        "",
    ));
    assert_eq!(rotated.geometry, segments.geometry);
}

/// `contact initial_mesh_grid (n1, n2)` is that same initial grid plus
/// the documented checkerboard: every cell whose indices, counted from
/// the plane's own origin, are both even. Odd counts here (5 × 3), so
/// the holes are the single interior column pair of an odd grid.
#[test]
fn the_meshed_initial_grid_holes_the_even_indexed_cells() {
    // 10 × 6 mm in 5 × 3 cells of 2 × 2 mm: the cells with 1-based
    // indices (2, 2) and (4, 2), centred at (3, 3) and (7, 3).
    let meshed = parse_ok(&plane_deck(
        "\
Gp x1=0 y1=0 z1=0 x2=10 y2=0 z2=0 x3=10 y3=6 z3=0
+ thick=0.04 contact initial_mesh_grid (5, 3)",
        "",
    ));
    let by_hand = parse_ok(&plane_deck(
        "\
Gp x1=0 y1=0 z1=0 x2=10 y2=0 z2=0 x3=10 y3=6 z3=0
+ thick=0.04 seg1=5 seg2=3
+ hole point (3, 3, 0)
+ hole point (7, 3, 0)",
        "",
    ));
    assert_eq!(meshed.geometry, by_hand.geometry);
    // The unmeshed form of the same grid keeps those cells.
    let solid = parse_ok(&plane_deck(
        "\
Gp x1=0 y1=0 z1=0 x2=10 y2=0 z2=0 x3=10 y3=6 z3=0
+ thick=0.04 contact initial_grid (5, 3)",
        "",
    ));
    assert!(solid.geometry.segment_count() > meshed.geometry.segment_count());

    // An odd count is symmetric about the plane's centre, so numbering
    // it from either end selects the same cells: reversing the corner
    // order cannot move these holes.
    let reversed = parse_ok(&plane_deck(
        "\
Gp x1=10 y1=6 z1=0 x2=0 y2=6 z2=0 x3=0 y3=0 z3=0
+ thick=0.04 contact initial_mesh_grid (5, 3)",
        "",
    ));
    assert_eq!(reversed.geometry, meshed.geometry);
}

/// With an **even** count the checkerboard is no longer symmetric, and
/// which end the cells are numbered from decides it: the numbering runs
/// from the plane's own origin, its p1 corner.
#[test]
fn the_meshed_initial_grid_numbers_cells_from_the_p1_corner() {
    // 10 × 6 mm in 4 × 2 cells of 2.5 × 3 mm. Counted from p1 at the
    // origin, the holes are the 1-based (2, 2) and (4, 2) cells,
    // centred at (3.75, 4.5) and (8.75, 4.5).
    let meshed = parse_ok(&plane_deck(
        "\
Gp x1=0 y1=0 z1=0 x2=10 y2=0 z2=0 x3=10 y3=6 z3=0
+ thick=0.04 contact initial_mesh_grid (4, 2)",
        "",
    ));
    let by_hand = parse_ok(&plane_deck(
        "\
Gp x1=0 y1=0 z1=0 x2=10 y2=0 z2=0 x3=10 y3=6 z3=0
+ thick=0.04 seg1=4 seg2=2
+ hole point (3.75, 4.5, 0)
+ hole point (8.75, 4.5, 0)",
        "",
    ));
    assert_eq!(meshed.geometry, by_hand.geometry);

    // The same plane with p1 at the opposite corner: the same grid,
    // numbered from the other end, so the holes mirror to the 1-based
    // (2, 2) and (4, 2) cells counted from (10, 6) — centred at (6.25,
    // 1.5) and (1.25, 1.5).
    let reversed = parse_ok(&plane_deck(
        "\
Gp x1=10 y1=6 z1=0 x2=0 y2=6 z2=0 x3=0 y3=0 z3=0
+ thick=0.04 contact initial_mesh_grid (4, 2)",
        "",
    ));
    let reversed_by_hand = parse_ok(&plane_deck(
        "\
Gp x1=10 y1=6 z1=0 x2=0 y2=6 z2=0 x3=0 y3=0 z3=0
+ thick=0.04 seg1=4 seg2=2
+ hole point (6.25, 1.5, 0)
+ hole point (1.25, 1.5, 0)",
        "",
    ));
    assert_eq!(reversed.geometry, reversed_by_hand.geometry);
    assert_ne!(
        reversed.geometry, meshed.geometry,
        "an even count's checkerboard must move when the numbering does"
    );
}

/// A meshed grid one cell wide has no even index on that axis, and so
/// no hole: the checkerboard needs a cell on either side of each hole.
#[test]
fn the_meshed_initial_grid_of_a_single_row_has_no_holes() {
    let meshed = parse_ok(&plane_deck(
        "\
Gp x1=0 y1=0 z1=0 x2=10 y2=0 z2=0 x3=10 y3=6 z3=0
+ thick=0.04 contact initial_mesh_grid (5, 1)",
        "",
    ));
    let solid = parse_ok(&plane_deck(
        "\
Gp x1=0 y1=0 z1=0 x2=10 y2=0 z2=0 x3=10 y3=6 z3=0
+ thick=0.04 seg1=5 seg2=1",
        "",
    ));
    assert_eq!(meshed.geometry, solid.geometry);
}

/// The initial grid and `seg1`/`seg2` are the same statement, so a
/// plane that gives both — in either order — is a line-numbered error
/// rather than a silent race between them, and so is a second initial
/// grid or a malformed value list.
#[test]
fn the_initial_grid_and_seg1_seg2_are_one_statement() {
    let bad = |body: &str| -> ParseError {
        parse(&plane_deck(
            &format!(
                "\
Gp x1=0 y1=0 z1=0 x2=10 y2=0 z2=0 x3=10 y3=6 z3=0
+ thick=0.04 {body}"
            ),
            "",
        ))
        .unwrap_err()
    };
    for (body, expected) in [
        (
            "seg1=5 seg2=3 contact initial_grid (5, 3)",
            "both set this plane's cell counts",
        ),
        (
            "contact initial_grid (5, 3) seg1=5",
            "both set this plane's cell counts",
        ),
        (
            "contact initial_mesh_grid (5, 3) seg2=3",
            "both set this plane's cell counts",
        ),
        (
            "contact initial_grid (5, 3) contact initial_mesh_grid (5, 3)",
            "has already set on this statement",
        ),
        ("contact initial_grid (5)", "takes 2 values"),
        ("contact initial_grid (5, 3, 1)", "takes 2 values"),
        ("contact initial_mesh_grid (5, 0)", "must be ≥ 1"),
        ("contact initial_grid (5, two)", "cell count along p2→p3"),
        // The clause names no node, like every clause but the two
        // contact-area ones.
        (
            "contact initial_grid Npad (5, 3)",
            "'contact initial_grid' takes no node name",
        ),
    ] {
        let error = bad(body);
        assert_eq!(error.line, 3, "'{body}' reports the statement's line");
        assert!(
            error.message.contains(expected),
            "'{body}' must name what it rejects, got: {}",
            error.message
        );
    }
    // A plane whose only cell counts come from the initial grid needs
    // no `seg1`/`seg2` at all — that is the whole point of the clause.
    assert!(parse(&plane_deck(
        "\
Gp x1=0 y1=0 z1=0 x2=10 y2=0 z2=0 x3=10 y3=6 z3=0
+ thick=0.04",
        ""
    ))
    .unwrap_err()
    .message
    .contains("has no 'seg1'"));
}

/// `file=` names the plane's nonuniform-discretization *hierarchy* file —
/// an input, not a dump of the finished mesh — and `file=NONE` says there
/// is no such file, so the hierarchy is a single root cell discretized at
/// run time from the statement's own clauses. That is exactly what this
/// reader always does, so `file=NONE` is accepted as the no-op it is and
/// the documented spelling of an initial grid reads; a *named* file is
/// still rejected, as the input this reader does not read (issue #122).
#[test]
fn file_none_is_the_documented_no_op_and_a_named_hierarchy_file_is_rejected() {
    // The public description's own equivalence, written out in full:
    // `seg1=10 seg2=12` "could be replaced with `file=NONE contact
    // initial_grid (10,12)`".
    let documented = parse_ok(&plane_deck(
        "\
Gp x1=0 y1=0 z1=0 x2=10 y2=0 z2=0 x3=10 y3=6 z3=0
+ thick=0.04 file=NONE contact initial_grid (10, 12)",
        "",
    ));
    let segments = parse_ok(&plane_deck(
        "\
Gp x1=0 y1=0 z1=0 x2=10 y2=0 z2=0 x3=10 y3=6 z3=0
+ thick=0.04 seg1=10 seg2=12",
        "",
    ));
    assert_eq!(documented.geometry, segments.geometry);

    // Accepting it drops nothing: the token says "no hierarchy file",
    // which is the only case this reader has, so a plane carrying it is
    // the same plane. Spelled case-insensitively, as every other token
    // this reader interprets is.
    let with_marker = parse_ok(&plane_deck(
        "\
Gp x1=0 y1=0 z1=0 x2=10 y2=0 z2=0 x3=10 y3=6 z3=0
+ thick=0.04 seg1=5 seg2=3 file=none",
        "",
    ));
    let without = parse_ok(&plane_deck(
        "\
Gp x1=0 y1=0 z1=0 x2=10 y2=0 z2=0 x3=10 y3=6 z3=0
+ thick=0.04 seg1=5 seg2=3",
        "",
    ));
    assert_eq!(with_marker.geometry, without.geometry);

    // A named file is a discretization hierarchy this reader cannot
    // read, and the error says so — naming the file, the accepted
    // alternative, and never calling it an output this engine lacks.
    let error = parse(&plane_deck(
        "\
Gp x1=0 y1=0 z1=0 x2=10 y2=0 z2=0 x3=10 y3=6 z3=0
+ thick=0.04 seg1=5 seg2=3 file=plane.mat",
        "",
    ))
    .unwrap_err();
    assert_eq!(error.line, 3);
    assert!(
        error.message.contains("'file=plane.mat'"),
        "the rejection names the file it will not read, got: {}",
        error.message
    );
    assert!(
        error.message.contains("file=NONE"),
        "the rejection names the accepted spelling, got: {}",
        error.message
    );
    assert!(
        !error.message.contains("output"),
        "'file' is an input, not an output option, got: {}",
        error.message
    );
}

/// Issue #143: under compat, `file=NONE` with no initial grid is a single
/// root cell, warned about on the `G` line; native mode and a uniform
/// plane missing `seg1`/`seg2` stay errors.
#[test]
fn compat_file_none_without_a_grid_is_a_single_cell() {
    let opts = ParseOptions {
        fasthenry_compat: true,
    };
    let g = "\
Gp x1=0 y1=0 z1=0 x2=10 y2=0 z2=0 x3=10 y3=6 z3=0
+ thick=0.04";
    let compat = |statement: &str| {
        parse_with_options_reporting(&format!("title\n{}", plane_deck(statement, "")), opts)
    };
    let (bare, warnings) = compat(&format!("{g} file=NONE")).unwrap();
    let explicit = parse_ok(&plane_deck(&format!("{g} contact initial_grid (1, 1)"), ""));
    assert_eq!(bare.geometry, explicit.geometry);
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert_eq!(warnings[0].line, 4);
    assert!(warnings[0].message.contains("single cell"));

    // Contact refinements still apply.
    let refine = "contact rect (5, 3, 0, 4, 4, 1, 1)";
    let (refined, _) = compat(&format!("{g} file=NONE {refine}")).unwrap();
    let by_hand = parse_ok(&plane_deck(
        &format!("{g} contact initial_grid (1, 1) {refine}"),
        "",
    ));
    assert_eq!(refined.geometry, by_hand.geometry);
    assert_ne!(refined.geometry, bare.geometry);

    // An explicit grid means no warning.
    let (_, warnings) = compat(&format!("{g} file=NONE seg1=2 seg2=2")).unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");

    // Native mode: unchanged error.
    let error = parse(&plane_deck(&format!("{g} file=NONE"), "")).unwrap_err();
    assert!(error.message.contains("has no 'seg1'"), "{error}");
    // Uniform plane missing seg1/seg2, or only one: error in both modes.
    for body in [g.to_string(), format!("{g} seg1=3"), format!("{g} seg2=3")] {
        assert!(compat(&body).is_err(), "{body}");
        assert!(parse(&plane_deck(&body, "")).is_err(), "{body}");
    }
}

/// `seg1` counts cells along `p1 → p2` and `seg2` along `p2 → p3`,
/// whichever axis each of those edges runs along.
#[test]
fn seg1_and_seg2_follow_the_edges_not_the_axes() {
    // p1 → p2 runs along y here, so seg1 is the y count.
    let rotated_corners = parse_ok(&plane_deck(
        "\
Gp x1=0 y1=0 z1=0 x2=0 y2=6 z2=0 x3=10 y3=6 z3=0
+ thick=0.04 seg1=3 seg2=5",
        "",
    ));
    let extension = parse_ok(&plane_deck("Gp 0 0 0.02 10 6 0.02 0.04 nx=5 ny=3", ""));
    assert_eq!(rotated_corners.geometry, extension.geometry);
}

/// The same 10 × 6 mm plane, 5 × 3 cells, written with its first edge
/// along global x and along global y. `seg1`/`seg2` are swapped to match,
/// so the two statements describe one physical plane (that much is
/// `seg1_and_seg2_follow_the_edges_not_the_axes`).
fn oriented_plane_decks(x_clause: &str, y_clause: &str) -> (Deck, Deck) {
    let deck = |statement: &str, clause: &str| {
        parse_ok(&plane_deck(&format!("{statement}\n+ {clause}"), ""))
    };
    (
        deck(
            "Gp x1=0 y1=0 z1=0 x2=10 y2=0 z2=0 x3=10 y3=6 z3=0\n+ thick=0.04 seg1=5 seg2=3",
            x_clause,
        ),
        deck(
            "Gp x1=0 y1=0 z1=0 x2=0 y2=6 z2=0 x3=10 y3=6 z3=0\n+ thick=0.04 seg1=3 seg2=5",
            y_clause,
        ),
    )
}

/// Every `contact` clause carrying an `x…`/`y…` pair of lengths states
/// that pair in the **plane's own** coordinate system — index 0 along
/// `p1 → p2`, index 1 along `p2 → p3` — which is what the public memo
/// says of `contact point` ("the width of the cell in the plane
/// coordinate system's x-direction") and which `line`, `decay_rect`,
/// `equiv_rect` and `connection` inherit from it (issue #118), as does
/// the documented seven-value `contact rect`, which is exactly a
/// `decay_rect` without the outward limits (issue #95) and so turns
/// with the plane through that same code. So on a plane whose first
/// edge runs along global **y**, the pair is transposed relative to
/// global x/y.
///
/// Each case writes one physical plane twice — first edge along x, then
/// along y with the clause's pair swapped — and the two decks must build
/// the same geometry. Every pair here is anisotropic, so leaving it
/// *unswapped* must build a different one: without that second
/// assertion the test would pass on a reader that ignored the plane's
/// axes entirely.
#[test]
fn contact_cell_sizes_follow_the_plane_axes_not_the_global_ones() {
    for (x_clause, y_clause) in [
        // A point's two cell sizes.
        (
            "contact point (5, 3, 0, 0.5, 1.5)",
            "contact point (5, 3, 0, 1.5, 0.5)",
        ),
        // A line's — its ends stay global, only the pair turns.
        (
            "contact line (1, 3, 0, 9, 3, 0, 0.5, 1.5)",
            "contact line (1, 3, 0, 9, 3, 0, 1.5, 0.5)",
        ),
        // `decay_rect`'s widths and its cells, both anisotropic.
        (
            "contact decay_rect (5, 3, 0, 4, 2, 1, 0.25, -1, -1)",
            "contact decay_rect (5, 3, 0, 2, 4, 0.25, 1, -1, -1)",
        ),
        // The documented seven-value `contact rect` (issue #95) is
        // `decay_rect` without the outward limits, so it turns with the
        // plane through the same code, not a special case of its own.
        (
            "contact rect (5, 3, 0, 4, 2, 1, 0.25)",
            "contact rect (5, 3, 0, 2, 4, 0.25, 1)",
        ),
        // A contact area's widths: 10 × 2 mm ties the five cells of one
        // row, 2 × 10 mm the three of one column, so a transposition
        // changes the node count and not merely which cells are tied.
        (
            "contact equiv_rect Npad (5, 3, 0, 10, 2)",
            "contact equiv_rect Npad (5, 3, 0, 2, 10)",
        ),
        // …and the grouped clause built on both halves at once.
        (
            "contact connection Npad (5, 3, 0, 4, 2, 4)",
            "contact connection Npad (5, 3, 0, 2, 4, 4)",
        ),
    ] {
        let (along_x, along_y) = oriented_plane_decks(x_clause, y_clause);
        assert_eq!(
            along_x.geometry, along_y.geometry,
            "'{y_clause}' on a plane whose first edge runs along y must \
             mesh like '{x_clause}' on the same plane written along x"
        );
        let (_, unswapped) = oriented_plane_decks(x_clause, x_clause);
        assert_ne!(
            along_x.geometry, unswapped.geometry,
            "'{x_clause}' is anisotropic, so reading its pair along \
             global x/y on a plane whose first edge runs along y would \
             be a visible transposition"
        );
    }
}

/// An isotropic request cannot tell the two readings apart, and must
/// come out identical either way round — the mapping is a permutation,
/// not an extra refinement.
#[test]
fn a_square_contact_request_is_orientation_independent() {
    for clause in [
        "contact point (5, 3, 0, 0.5, 0.5)",
        "contact decay_rect (5, 3, 0, 2, 2, 0.5, 0.5, -1, -1)",
        "contact rect (5, 3, 0, 2, 2, 0.5, 0.5)",
        "contact equiv_rect Npad (5, 3, 0, 4, 4)",
        "contact connection Npad (5, 3, 0, 2, 2, 4)",
        // `contact trace` carries no `x…`/`y…` pair at all — one
        // `trace_width`, and a direction read from its own global ends —
        // and its expansion is symmetric in the two axes, so the plane's
        // orientation cannot transpose it either (issue #118).
        "contact trace (1, 3, 0, 9, 3, 0, 1, 1)",
    ] {
        let (along_x, along_y) = oriented_plane_decks(clause, clause);
        assert_eq!(
            along_x.geometry, along_y.geometry,
            "'{clause}' asks for the same mesh whichever edge is first"
        );
    }
}

/// The per-axis errors name the axis **the deck** wrote, not the global
/// one it lands on: on a plane whose first edge runs along global y, the
/// deck's `xmaxcell` is measured along y and is what `seg1` counts.
/// Here the plane is 10 × 6 mm with `seg1=3` (along y: a 2 mm
/// background cell) and `seg2=10` (along x: 1 mm), so `xmaxcell=1.5`
/// is finer than its own axis's background cell while `ymaxcell=9`
/// binds nothing.
#[test]
fn a_rotated_planes_decay_limit_error_names_the_decks_own_axis() {
    let error = parse(&plane_deck(
        "\
Gp x1=0 y1=0 z1=0 x2=0 y2=6 z2=0 x3=10 y3=6 z3=0
+ thick=0.04 seg1=3 seg2=10
+ contact decay_rect (5, 3, 0, 4, 2, 1, 0.5, 1.5, 9)",
        "",
    ))
    .unwrap_err();
    assert_eq!(error.line, 3);
    assert!(
        error.message.contains("xmaxcell=") && error.message.contains("'seg1'"),
        "got: {}",
        error.message
    );
}

/// An in-plane node wires a segment into the plane whichever side of
/// `.equiv` it is named on — the join is a circuit, not a timeline.
#[test]
fn in_plane_nodes_join_by_equiv_either_way() {
    let statement = "\
Gp x1=0 y1=0 z1=0 x2=10 y2=0 z2=0 x3=10 y3=6 z3=0
+ thick=0.04 seg1=5 seg2=3
+ Nland (5, 3, 0)";
    let direct = parse_ok(&plane_deck(statement, ""));
    // The via's own foot node, joined to the in-plane node each way
    // round: both must land on the plane, not at the foot node.
    let plane_first = parse_ok(&format!(
        "\
.units mm
.default sigma=5.8e4
{statement}
Nt x=5 y=3 z=0.5
Nb x=5 y=3 z=0
Ev Nt Nb w=0.2 h=0.2
.equiv Nland Nb
.external Nt Nb
.freq fmin=1 fmax=1 ndec=1
.end
"
    ));
    let node_first = parse_ok(&format!(
        "\
.units mm
.default sigma=5.8e4
{statement}
Nt x=5 y=3 z=0.5
Nb x=5 y=3 z=0
Ev Nt Nb w=0.2 h=0.2
.equiv Nb Nland
.external Nt Nb
.freq fmin=1 fmax=1 ndec=1
.end
"
    ));
    assert_eq!(plane_first.geometry, direct.geometry);
    assert_eq!(node_first.geometry, direct.geometry);
    assert_eq!(node_first.ports, direct.ports);
}

/// Node names are case-insensitive in every position (issue #156): node
/// declarations, segment endpoints, `.external` and `.equiv` — a deck
/// mixing cases reads exactly as the same deck written in lowercase,
/// default port label included.
#[test]
fn node_names_are_case_insensitive_in_every_position() {
    let mixed = parse_ok(
        "\
.units m
N1 x=0 y=0 z=0
n2 x=1 y=0 z=0
N3 x=2 y=0 z=0
N4 x=2 y=0 z=0
e1 n1 N2 w=1 h=1 sigma=1
E2 N2 n3 w=1 h=1 sigma=1
.equiv n4 N3
.external N1 n4
.freq fmin=1 fmax=1 ndec=1
.end
",
    );
    let lower = parse_ok(
        "\
.units m
n1 x=0 y=0 z=0
n2 x=1 y=0 z=0
n3 x=2 y=0 z=0
n4 x=2 y=0 z=0
e1 n1 n2 w=1 h=1 sigma=1
e2 n2 n3 w=1 h=1 sigma=1
.equiv n4 n3
.external n1 n4
.freq fmin=1 fmax=1 ndec=1
.end
",
    );
    assert_eq!(mixed, lower);
    // Output names are lowercased; an explicit label is kept as written.
    assert_eq!(mixed.ports[0].name.as_deref(), Some("n1/n4"));
    let labelled = parse_ok(
        "\
.units m
N1 x=0 y=0 z=0
N2 x=1 y=0 z=0
E1 N1 N2 w=1 h=1 sigma=1
.external N1 N2 MyPort
.freq fmin=1 fmax=1 ndec=1
.end
",
    );
    assert_eq!(labelled.ports[0].name.as_deref(), Some("MyPort"));
}

/// In-plane node names are case-insensitive too: declared in one case
/// in the `G` statement, referenced in another from a segment endpoint,
/// `.equiv` and `.external`.
#[test]
fn in_plane_node_names_are_case_insensitive() {
    let deck = |land: &str, far: &str, refs: [&str; 5]| {
        let [top, land_ref, far_ref, foot, foot_ref] = refs;
        format!(
            "\
.units mm
.default sigma=5.8e4
Gp x1=0 y1=0 z1=0 x2=10 y2=0 z2=0 x3=10 y3=6 z3=0
+ thick=0.04 seg1=5 seg2=3
+ {land} (5, 3, 0)
+ {far} (1, 1, 0)
Nt x=5 y=3 z=0.5
Ev {top} {land_ref} w=0.2 h=0.2
{foot} x=1 y=1 z=0.5
Ew Nt {foot_ref} w=0.2 h=0.2
.equiv {far_ref} {foot_ref}
.external {top} {foot_ref}
.freq fmin=1 fmax=1 ndec=1
.end
"
        )
    };
    let plain = parse_ok(&deck("Nland", "Nfar", ["Nt", "Nland", "Nfar", "Nb", "Nb"]));
    let mixed = parse_ok(&deck("NLAND", "nFar", ["nT", "nland", "NFAR", "Nb", "nB"]));
    assert_eq!(mixed, plain);
}

/// Two names differing only in case are one name, so declaring both is
/// a duplicate-definition error — never two nodes (issue #156).
#[test]
fn case_only_duplicate_node_names_are_errors() {
    for (first, second) in [("n1", "N1"), ("N1", "n1"), ("Nab", "nAB")] {
        let error = parse(&format!(
            "\
.units m
{first} x=0 y=0 z=0
{second} x=1 y=0 z=0
.end
"
        ))
        .unwrap_err();
        assert_eq!(error.line, 3, "{first}/{second}: {error}");
        assert!(
            error
                .message
                .contains(&format!("duplicate node name '{second}'"))
                && error.message.contains("case-insensitive")
                && error.message.contains(&format!("'{first}' on line 2")),
            "{first}/{second}: {error}"
        );
    }
    // An exact repeat is the same error, saying where the first was.
    let error = parse(".units m\nn1 x=0 y=0 z=0\nn1 x=1 y=0 z=0\n.end\n").unwrap_err();
    assert_eq!(error.line, 3);
    assert!(
        error
            .message
            .contains("duplicate node name 'n1' (first declared on line 2)"),
        "{error}"
    );
    // An in-plane node and an ordinary node collide the same way.
    let error = parse(&plane_deck(
        "\
Gp x1=0 y1=0 z1=0 x2=10 y2=0 z2=0 x3=10 y3=6 z3=0
+ thick=0.04 seg1=5 seg2=3
+ NT (5, 3, 0)",
        "",
    ))
    .unwrap_err();
    assert_eq!(error.line, 6, "{error}");
    assert!(
        error.message.contains("duplicate node name 'Nt'")
            && error.message.contains("case-insensitive"),
        "{error}"
    );
}

/// There are no forward references: a segment endpoint or `.external`
/// naming a node declared on a later line is an error.
#[test]
fn forward_node_references_are_errors() {
    for line in ["e1 n1 n2 w=1 h=1 sigma=1", ".external n1 N2"] {
        let error = parse(&format!(
            "\
.units m
n1 x=0 y=0 z=0
{line}
n2 x=1 y=0 z=0
.end
"
        ))
        .unwrap_err();
        assert_eq!(error.line, 3, "{line}: {error}");
        // The error quotes the name as the deck wrote it.
        assert!(
            error.message.contains("unknown node 'n2'")
                || error.message.contains("unknown node 'N2'"),
            "{line}: {error}"
        );
    }
}

/// A deck joining `n3` and `n2` (declared at one point) and then using
/// `name` as a later segment endpoint and in `.external`.
fn pseudonym_deck(equiv: &str, name: &str) -> String {
    format!(
        "\
.units m
n1 x=0 y=0 z=0
n3 x=1 y=0 z=0
n2 x=1 y=0 z=0
e1 n1 n3 w=1 h=1 sigma=1
{equiv}
n4 x=2 y=0 z=0
e2 {name} n4 w=1 h=1 sigma=1
.external n1 {name} port
.freq fmin=1 fmax=1 ndec=1
.end
"
    )
}

/// A `.equiv` name not yet defined becomes a pseudonym for the list's
/// defined node, wherever it stands in the list (User's Guide §1.3.7;
/// issue #156): usable as a later segment endpoint and in `.external`.
#[test]
fn equiv_undefined_names_become_pseudonyms() {
    let reference = parse_ok(&pseudonym_deck(".equiv n3 n2", "n3"));
    for (equiv, name) in [
        (".equiv nalias n3 n2", "nalias"), // alias first
        (".equiv n3 n2 nalias", "nalias"), // alias last
        (".equiv n3 nalias n2", "nalias"), // alias in the middle
        (".equiv NAlias n3 n2", "nALIAS"), // and case-insensitive
    ] {
        let deck =
            parse(&pseudonym_deck(equiv, name)).unwrap_or_else(|error| panic!("{equiv}: {error}"));
        assert_eq!(deck, reference, "{equiv}");
    }
    // The User's Guide's own shape: a pseudonym for one defined node.
    let deck = parse_ok(
        "\
.units m
N1 x=0 y=0 z=0
N3 x=1 y=0 z=0
E1 N1 N3 w=1 h=1 sigma=1
.equiv nin n3
.external N1 NIN
.freq fmin=1 fmax=1 ndec=1
.end
",
    );
    assert_eq!(deck.geometry.nodes().len(), 2);
    assert_eq!(deck.ports[0].name.as_deref(), Some("n1/nin"));
}

#[test]
fn equiv_with_no_defined_node_is_an_error() {
    let error = parse(&pseudonym_deck(".equiv nx ny", "n3")).unwrap_err();
    assert_eq!(error.line, 6, "{error}");
    assert!(
        error.message.contains("no defined node in .equiv") && error.message.contains("'nx', 'ny'"),
        "{error}"
    );
}

/// A pseudonym is a name, so declaring a node under it afterwards — in
/// any case — is the duplicate-name error, naming the pseudonym.
#[test]
fn defining_a_node_after_it_became_a_pseudonym_is_an_error() {
    for later in ["nalias", "NALIAS"] {
        let error = parse(&pseudonym_deck(
            &format!(".equiv nalias n3\n{later} x=5 y=0 z=0"),
            "n3",
        ))
        .unwrap_err();
        assert_eq!(error.line, 7, "{later}: {error}");
        assert!(
            error
                .message
                .contains(&format!("duplicate node name '{later}'"))
                && error.message.contains("pseudonym on line 6"),
            "{later}: {error}"
        );
    }
}

/// `.equiv x x` is an error natively and a warning (and a no-op) under
/// `--fasthenry-compat` (issue #156).
#[test]
fn equiv_of_a_node_with_itself_warns_under_compat() {
    let with = pseudonym_deck(".equiv n3 n2\n.equiv n1 n1", "n3");
    let error = parse(&with).unwrap_err();
    assert_eq!(error.line, 7, "{error}");
    assert!(
        error.message.contains(".equiv of node 'n1' with itself"),
        "{error}"
    );

    let (deck, warnings) = parse_with_options_reporting(&format!("title\n{with}"), COMPAT).unwrap();
    let reference =
        parse_compat(&format!("title\n{}", pseudonym_deck(".equiv n3 n2", "n3"))).unwrap();
    assert_eq!(deck, reference);
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert_eq!(warnings[0].line, 8);
    assert!(
        warnings[0].message.contains("with itself"),
        "{}",
        warnings[0]
    );

    // A repeat inside a longer list warns and still joins the rest.
    let (deck, warnings) = parse_with_options_reporting(
        &format!("title\n{}", pseudonym_deck(".equiv n3 n3 n2", "n3")),
        COMPAT,
    )
    .unwrap();
    assert_eq!(deck, reference);
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    // Natively that is the same error.
    let error = parse(&pseudonym_deck(".equiv n3 n3 n2", "n3")).unwrap_err();
    assert!(error.message.contains("with itself"), "{error}");
}

/// `.equiv` cannot be used to weld two planes together: the connection
/// would silently attach to one of them only.
#[test]
fn equiv_across_two_planes_is_rejected() {
    let error = parse(
        "\
.units mm
.default sigma=5.8e4
Gp x1=0 y1=0 z1=0 x2=10 y2=0 z2=0 x3=10 y3=6 z3=0
+ thick=0.04 seg1=5 seg2=3 Na (5, 3, 0)
Gq x1=0 y1=10 z1=0 x2=10 y2=10 z2=0 x3=10 y3=16 z3=0
+ thick=0.04 seg1=5 seg2=3 Nb (5, 13, 0)
Nt x=5 y=3 z=0.5
Ev Nt Na w=0.2 h=0.2
.equiv Na Nb
.external Nt Na
.freq fmin=1 fmax=1 ndec=1
.end
",
    )
    .unwrap_err();
    assert_eq!(error.line, 9, "{}", error.message);
    assert!(error.message.contains("joining two planes"), "{error}");
}

/// `nhinc` on a plane cuts every bar of *that* plane through the
/// thickness, and nothing else.
#[test]
fn plane_nhinc_subdivides_only_the_plane_bars() {
    let deck = parse_ok(&plane_deck(
        "\
Gp x1=0 y1=0 z1=0 x2=10 y2=0 z2=0 x3=10 y3=6 z3=0
+ thick=0.04 seg1=5 seg2=3 nhinc=3",
        "",
    ));
    // 5 × 3 cells: 2·15 − 5 − 3 = 22 bars, then the via.
    let Discretization::PerSegment(subdivisions) = &deck.discretization else {
        panic!(
            "a plane with nhinc differs from its segments: {:?}",
            deck.discretization
        );
    };
    assert_eq!(subdivisions.len(), 22 + 1);
    assert!(subdivisions[..22]
        .iter()
        .all(|sub| *sub == Subdivision::new(1, 3)));
    assert_eq!(subdivisions[22], Subdivision::SINGLE);
    // The extension form takes it too.
    let extension = parse_ok(&plane_deck(
        "Gp 0 0 0.02 10 6 0.02 0.04 nx=5 ny=3 nhinc=3",
        "",
    ));
    assert_eq!(extension.discretization, deck.discretization);
}

/// The two grammars mix freely inside one deck, and `.hole` /
/// `.contact` reach a plane declared either way.
#[test]
fn both_g_grammars_mix_in_one_deck() {
    let deck = parse_ok(
        "\
.units mm
.default sigma=5.8e4
Gp x1=0 y1=0 z1=0 x2=10 y2=0 z2=0 x3=10 y3=6 z3=0
+ thick=0.04 seg1=5 seg2=3
Gq 0 10 0.02 10 16 0.02 0.04 nx=5 ny=3
.hole Gp 4.9 2.9 5.1 3.1
.contact Gq 4 12 6 14 nx=2 ny=2 ratio=2
Nt x=5 y=3 z=0.5
Nb x=5 y=3 z=0
Nu x=5 y=13 z=0
Ev Nt Nb w=0.2 h=0.2
Ew Nt Nu w=0.2 h=0.2
.external Nb Nu
.freq fmin=1 fmax=1 ndec=1
.end
",
    );
    // Gp: 15 cells less the holed one; Gq graded by its contact.
    assert!(deck.geometry.segment_count() > 22);
    assert_eq!(deck.ports.len(), 1);
}

/// The statement scanner takes the layouts the documented format
/// allows: whitespace around `=`, and value lists separated by commas,
/// whitespace, or both.
#[test]
fn plane_statement_layout_is_flexible() {
    let spaced = parse_ok(&plane_deck(
        "\
Gp x1 = 0 y1 = 0 z1 = 0 x2 = 10 y2 = 0 z2 = 0 x3 = 10 y3 = 6 z3 = 0
+ thick = 0.04 seg1 = 5 seg2 = 3
+ hole rect ( 0.5 4.5 0 1.5 5.5 0 )",
        "",
    ));
    let tight = parse_ok(&plane_deck(
        "\
Gp x1=0 y1=0 z1=0 x2=10 y2=0 z2=0 x3=10 y3=6 z3=0
+ thick=0.04 seg1=5 seg2=3
+ hole rect (0.5,4.5,0,1.5,5.5,0)",
        "",
    ));
    assert_eq!(spaced.geometry, tight.geometry);
}

/// Widths (metres) of the plane's bars, split by direction: the bars
/// along global x, then those along global y. The via's own segment is
/// excluded (it is not horizontal).
fn plane_bar_widths(deck: &Deck) -> (Vec<f64>, Vec<f64>) {
    let (mut along_x, mut along_y) = (Vec::new(), Vec::new());
    for segment in deck.geometry.segments() {
        let d = [
            segment.b.x - segment.a.x,
            segment.b.y - segment.a.y,
            segment.b.z - segment.a.z,
        ];
        if d[2].abs() > 1e-12 {
            continue;
        }
        if d[0].abs() > d[1].abs() {
            along_x.push(segment.width);
        } else {
            along_y.push(segment.width);
        }
    }
    (along_x, along_y)
}

fn segwid_deck(extra: &str) -> String {
    plane_deck(
        &format!(
            "\
Gp x1=0 y1=0 z1=0 x2=10 y2=0 z2=0 x3=10 y3=10 z3=0
+ thick=0.04 seg1=4 seg2=4 {extra}"
        ),
        "",
    )
}

/// `segwid1`/`segwid2` only cap the bar width: the mesh and bar count
/// are unchanged, `segwid1` narrows the bars parallel to p1→p2 and
/// `segwid2` those parallel to p2→p3.
#[test]
fn segwid_narrows_the_bars_of_its_own_direction_only() {
    let plain = parse_ok(&segwid_deck(""));
    let (px, py) = plane_bar_widths(&plain);
    assert!(px.iter().chain(&py).all(|w| (w - 2.5e-3).abs() < 1e-12));
    for (extra, x_width, y_width) in [
        ("segwid1=0.5 segwid2=0.5", 0.5e-3, 0.5e-3),
        ("segwid1=0.5", 0.5e-3, 2.5e-3),
        ("segwid2=0.5", 2.5e-3, 0.5e-3),
    ] {
        let (deck, warnings) = parse_reporting(&segwid_deck(extra)).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
        let (x, y) = plane_bar_widths(&deck);
        assert_eq!((x.len(), y.len()), (px.len(), py.len()), "{extra}");
        assert!(x.iter().all(|w| (w - x_width).abs() < 1e-12), "{extra}");
        assert!(y.iter().all(|w| (w - y_width).abs() < 1e-12), "{extra}");
        assert_eq!(
            deck.geometry.segment_count(),
            plain.geometry.segment_count()
        );
    }
}

/// `segwid1` follows the p1→p2 edge, not global x.
#[test]
fn segwid1_follows_the_first_edge_on_a_rotated_plane() {
    let deck = parse_ok(&plane_deck(
        "\
Gp x1=0 y1=0 z1=0 x2=0 y2=10 z2=0 x3=10 y3=10 z3=0
+ thick=0.04 seg1=4 seg2=4 segwid1=0.5",
        "",
    ));
    let (x, y) = plane_bar_widths(&deck);
    assert!(y.iter().all(|w| (w - 0.5e-3).abs() < 1e-12));
    assert!(x.iter().all(|w| (w - 2.5e-3).abs() < 1e-12));
}

/// A width above the node spacing warns on its own line and uses the
/// full spacing.
#[test]
fn segwid_above_the_spacing_warns_and_uses_full_width() {
    let (deck, warnings) = parse_reporting(&segwid_deck("segwid2=3")).unwrap();
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert_eq!(warnings[0].line, 4);
    assert!(warnings[0].message.contains("'segwid2'"));
    assert!(warnings[0].message.contains("segment separation"));
    let (x, y) = plane_bar_widths(&deck);
    assert!(x.iter().chain(&y).all(|w| (w - 2.5e-3).abs() < 1e-12));
}

/// On a nonuniform plane, native mode errors and compat ignores the
/// width with a line-numbered warning.
#[test]
fn segwid_on_a_nonuniform_plane_is_compat_only_ignored() {
    for extra in [
        "segwid1=0.5 file=NONE",
        "segwid1=0.5 contact point (5, 5, 0, 1, 1)",
    ] {
        let text = segwid_deck(extra);
        let error = parse(&text).unwrap_err();
        assert_eq!(error.line, 4);
        assert!(error.message.contains("'segwid1'"), "{}", error.message);
        let (deck, warnings) =
            parse_with_options_reporting(&format!("title\n{text}"), COMPAT).unwrap();
        assert!(
            warnings
                .iter()
                .any(|w| w.line == 5 && w.message.contains("'segwid1' is ignored")),
            "{warnings:?}"
        );
        let (x, y) = plane_bar_widths(&deck);
        assert!(x.iter().chain(&y).all(|w| *w > 0.5e-3 + 1e-9));
    }
}

/// A bare `file=NONE` plane (issue #143: a single root cell under
/// compat) is nonuniform, so `segwid` follows the same rule as on any
/// nonuniform plane: ignored with a line-numbered warning under compat,
/// an error natively (the plane has no `seg1`/`seg2` there).
#[test]
fn segwid_on_a_bare_file_none_plane_is_ignored_under_compat() {
    let text = plane_deck(
        "\
Gp x1=0 y1=0 z1=0 x2=10 y2=0 z2=0 x3=10 y3=10 z3=0
+ thick=0.04 file=NONE segwid1=0.5",
        "",
    );
    assert!(parse(&text).is_err());
    let (deck, warnings) = parse_with_options_reporting(&format!("title\n{text}"), COMPAT).unwrap();
    assert!(
        warnings
            .iter()
            .any(|w| w.line == 5 && w.message.contains("'segwid1' is ignored")),
        "{warnings:?}"
    );
    assert!(
        warnings.iter().any(|w| w.message.contains("single cell")),
        "{warnings:?}"
    );
    let (x, y) = plane_bar_widths(&deck);
    assert!(x.iter().chain(&y).all(|w| *w > 0.5e-3 + 1e-9));
}

/// Every documented plane parameter this engine cannot represent is
/// rejected by name, on the statement's own line — never ignored.
#[test]
fn documented_plane_parameters_are_supported_or_named_in_the_error() {
    let bad = |extra: &str| -> ParseError {
        parse(&plane_deck(
            &format!(
                "\
Gp x1=0 y1=0 z1=0 x2=10 y2=0 z2=0 x3=10 y3=6 z3=0
+ thick=0.04 seg1=5 seg2=3 {extra}"
            ),
            "",
        ))
        .unwrap_err()
    };
    for (extra, expected) in [
        ("nhinc=3 rh=2", "'rh'"),
        ("segwid1=0", "'segwid1' needs a width > 0"),
        ("segwid2=-1", "'segwid2' needs a width > 0"),
        // Only a *named* discretization hierarchy is rejected; the
        // documented `file=NONE` is accepted as the no-op it is — see
        // `file_none_is_the_documented_no_op_and_a_named_hierarchy_file_is_rejected`.
        ("file=plane.mat", "'file=plane.mat'"),
        ("nx=5", "seg1"),
        ("ny=3", "seg1"),
        ("wibble=1", "unknown ground-plane parameter 'wibble'"),
        ("hole user1 (5, 3, 0)", "'hole user1' is not supported"),
        // A diagonal trace stays rejected (issue #110): its cell size
        // is not determined by the public description.
        (
            "contact trace (1, 1, 0, 9, 5, 0, 0.2, 1)",
            "a diagonal 'contact trace' is not supported",
        ),
    ] {
        let error = bad(extra);
        assert_eq!(error.line, 3, "'{extra}' reports the statement's line");
        assert!(
            error.message.contains(expected),
            "'{extra}' must name what it rejects, got: {}",
            error.message
        );
    }
}

/// All seven user-defined holes are rejected on the statement's own
/// line, each naming itself, saying the rejection is permanent, and
/// naming both alternatives: the declarative shapes, and the library
/// path (`GroundPlane::mesh` + `Hole::Point`) for a shape none of them
/// describe. Issue #99.
#[test]
fn user_defined_holes_are_rejected_permanently_and_name_the_alternative() {
    for n in 1..=7 {
        let error = parse(&plane_deck(
            &format!(
                "\
Gp x1=0 y1=0 z1=0 x2=10 y2=0 z2=0 x3=10 y3=6 z3=0
+ thick=0.04 seg1=5 seg2=3 hole user{n} (5, 3, 0, 1, 2)"
            ),
            "",
        ))
        .unwrap_err();
        assert_eq!(error.line, 3, "'hole user{n}' reports the statement's line");
        for expected in [
            &format!("'hole user{n}' is not supported, and will not be"),
            "hole rect (x1, y1, z1, x2, y2, z2)",
            "hole point (x, y, z)",
            "hole circle (x, y, z, r)",
            "fasterhenry::plane::GroundPlane::mesh",
            "fasterhenry::plane::Hole::Point",
        ] {
            assert!(
                error.message.contains(expected),
                "'hole user{n}' must name {expected}, got: {}",
                error.message
            );
        }
    }

    // The spelling is exact: `user8` and `usery` are not user-defined
    // hole names, so they fall to the generic unknown-shape arm, which
    // makes no claim about permanence.
    for other in ["user8", "user0", "usery", "user"] {
        let error = parse(&plane_deck(
            &format!(
                "\
Gp x1=0 y1=0 z1=0 x2=10 y2=0 z2=0 x3=10 y3=6 z3=0
+ thick=0.04 seg1=5 seg2=3 hole {other} (5, 3, 0)"
            ),
            "",
        ))
        .unwrap_err();
        assert_eq!(error.line, 3);
        assert!(
            error
                .message
                .contains(&format!("'hole {other}' is not supported"))
                && !error.message.contains("will not be"),
            "'hole {other}' takes the generic rejection, got: {}",
            error.message
        );
    }
}

/// The corner points must describe an axis-aligned rectangle parallel
/// to xy; anything else is named, not squared off.
#[test]
fn plane_corner_points_are_validated() {
    let bad = |corners: &str, tail: &str| -> ParseError {
        parse(&plane_deck(&format!("Gp {corners}\n+ {tail}"), "")).unwrap_err()
    };
    let square = "thick=0.04 seg1=5 seg2=3";
    // Tilted out of the xy plane.
    let error = bad("x1=0 y1=0 z1=0 x2=10 y2=0 z2=1 x3=10 y3=6 z3=1", square);
    assert_eq!(error.line, 3);
    assert!(
        error.message.contains("not parallel to the xy plane"),
        "{error}"
    );
    // Rotated in the xy plane.
    let error = bad("x1=0 y1=0 z1=0 x2=10 y2=1 z2=0 x3=9 y3=7 z3=0", square);
    assert!(error.message.contains("axis-aligned rectangle"), "{error}");
    // Two edges along the same axis: not a rectangle.
    let error = bad("x1=0 y1=0 z1=0 x2=10 y2=0 z2=0 x3=4 y3=0 z3=0", square);
    assert!(error.message.contains("axis-aligned rectangle"), "{error}");
    // Missing pieces are named individually.
    for (corners, tail, expected) in [
        ("x1=0 y1=0 z1=0 x2=10 y2=0 z2=0 x3=10 y3=6", square, "'z3'"),
        (
            "x1=0 y1=0 z1=0 x2=10 y2=0 z2=0 x3=10 y3=6 z3=0",
            "seg1=5 seg2=3",
            "'thick'",
        ),
        (
            "x1=0 y1=0 z1=0 x2=10 y2=0 z2=0 x3=10 y3=6 z3=0",
            "thick=0.04 seg2=3",
            "'seg1'",
        ),
        (
            "x1=0 y1=0 z1=0 x2=10 y2=0 z2=0 x3=10 y3=6 z3=0",
            "thick=0.04 seg1=5",
            "'seg2'",
        ),
    ] {
        let error = bad(corners, tail);
        assert_eq!(error.line, 3);
        assert!(error.message.contains(expected), "{error}");
    }
}

/// A hole, contact or in-plane node the deck put somewhere other than
/// this plane is a mistake, not a silently relocated feature.
#[test]
fn plane_features_must_lie_in_the_plane() {
    let bad = |extra: &str| -> ParseError {
        parse(&plane_deck(
            &format!(
                "\
Gp x1=0 y1=0 z1=0 x2=10 y2=0 z2=0 x3=10 y3=6 z3=0
+ thick=0.04 seg1=5 seg2=3 {extra}"
            ),
            "",
        ))
        .unwrap_err()
    };
    // A z far from this plane's slab.
    let error = bad("hole rect (0.5, 4.5, 3, 1.5, 5.5, 3)");
    assert_eq!(error.line, 3);
    assert!(
        error.message.contains("is not in ground plane 'Gp'"),
        "{error}"
    );
    // A hole with no area removes nothing, so it is rejected.
    let error = bad("hole rect (0.5, 4.5, 0, 0.5, 5.5, 0)");
    assert!(error.message.contains("degenerate"), "{error}");
    // An in-plane node outside the footprint.
    let error = bad("Nfar (50, 3, 0)");
    assert!(
        error.message.contains("outside ground plane 'Gp'"),
        "{error}"
    );
    // Wrong arity in a value list.
    let error = bad("Nland (5, 3)");
    assert!(error.message.contains("takes 3 values"), "{error}");
    let error = bad("hole rect (5, 3, 0, 6)");
    assert!(error.message.contains("takes 6 values"), "{error}");
    // Junk instead of a parameter.
    let error = bad("wibble");
    assert!(
        error.message.contains("is not a ground-plane parameter"),
        "{error}"
    );
    let error = bad("hole");
    assert!(error.message.contains("needs a shape name"), "{error}");
    let error = bad("hole rect (5, 3, 0");
    assert!(error.message.contains("unterminated"), "{error}");
}

#[test]
fn deck_with_no_conductor_is_an_error_not_a_panic() {
    // Nodes and a port, but no `E` segment and no `G` ground plane: there
    // is nothing to discretize, and it must be a `ParseError`, not the
    // `subdivisions[0]` index-out-of-bounds panic this regresses.
    let error = parse(
        "\
.units mm
N1 x=0 y=0 z=0
N2 x=1 y=0 z=0
.external N1 N2
.freq fmin=1 fmax=1 ndec=1
.end
",
    )
    .unwrap_err();
    assert!(error.message.contains("deck has no conductor"), "{error}");
    assert!(error.message.contains('E'), "{error}");
    assert!(error.message.contains('G'), "{error}");
    assert_eq!(error.line, 0);

    // Edge case: an `E` segment with no plane is unaffected.
    parse_ok(
        "\
.units mm
N1 x=0 y=0 z=0
N2 x=1 y=0 z=0
E1 N1 N2 w=1 h=1 sigma=5.8e4
.external N1 N2
.freq fmin=1 fmax=1 ndec=1
.end
",
    );

    // Edge case: a `G` plane with no `E` segment is unaffected.
    parse_ok(
        "\
.units mm
Gp 0 0 0 10 6 0 0.035 nx=5 ny=3 sigma=5.8e4
N1 x=0 y=0 z=0
N2 x=1 y=0 z=0
.external N1 N2
.freq fmin=1 fmax=1 ndec=1
.end
",
    );
}

#[test]
fn missing_units_missing_end_and_unknown_directive() {
    let error = parse("n1 x=0 y=0 z=0\n.end\n").unwrap_err();
    assert!(error.message.contains(".units"));
    let valid_prefix = "\
.units m
n1 x=0 y=0 z=0
n2 x=1 y=0 z=0
e1 n1 n2 w=1 h=1 sigma=1
.external n1 n2
.freq fmin=1 fmax=1 ndec=1
";
    let error = parse(valid_prefix).unwrap_err();
    assert!(error.message.contains(".end"));
    let error = parse(".units m\n.cparams tol=1e-3\n.end\n").unwrap_err();
    assert_eq!(error.line, 2);
    assert!(error.message.contains("deck subset"));
}

/// A one-segment deck under `unit` whose conductivity comes from
/// `default_fields` (spliced into `.default`) and `segment_fields`
/// (spliced onto the `E` line).
fn conductivity_deck(unit: &str, default_fields: &str, segment_fields: &str) -> String {
    format!(
        "\
.units {unit}
.default z=0 w=1 h=1 {default_fields}
n1 x=0 y=0
n2 x=10 y=0
e1 n1 n2 {segment_fields}
.external n1 n2
.freq fmin=1 fmax=1 ndec=1
.end
"
    )
}

#[test]
fn rho_on_a_segment_is_one_over_sigma_per_deck_unit() {
    for (unit, factor) in [("m", 1.0), ("mm", 1e-3), ("um", 1e-6)] {
        let from_rho = parse_ok(&conductivity_deck(unit, "", "rho=0.5"));
        let from_sigma = parse_ok(&conductivity_deck(unit, "", "sigma=2"));
        let sigma = from_rho.geometry.segment(0).unwrap().sigma;
        // rho=0.5 ohm·unit is sigma=2 S/unit = 2/factor S/m, exactly.
        assert_eq!(sigma, 2.0 / factor, "{unit}");
        assert_eq!(from_rho, from_sigma, "{unit}");
    }
    // Copper by resistivity in mm: 1.7241e-5 ohm·mm = 1.7241e-8 ohm·m.
    let copper = parse_ok(&conductivity_deck("mm", "", "rho=1.7241e-5"));
    let sigma = copper.geometry.segment(0).unwrap().sigma;
    assert!((sigma - 1.0 / 1.7241e-8).abs() < 1e-12 * sigma);
}

#[test]
fn rho_on_default_and_overrides() {
    let from_default = parse_ok(&conductivity_deck("mm", "rho=0.25", ""));
    assert_eq!(from_default.geometry.segment(0).unwrap().sigma, 4.0 / 1e-3);
    // A per-line rho overrides a default sigma, and vice versa.
    let overridden = parse_ok(&conductivity_deck("mm", "sigma=1", "rho=0.5"));
    assert_eq!(overridden.geometry.segment(0).unwrap().sigma, 2.0 / 1e-3);
    let overridden = parse_ok(&conductivity_deck("mm", "rho=0.5", "sigma=8"));
    assert_eq!(overridden.geometry.segment(0).unwrap().sigma, 8.0 / 1e-3);
    // Separate .default lines: the later one wins.
    let later = parse_ok(
        &conductivity_deck("mm", "sigma=1", "")
            .replace(".default z=0", ".default rho=0.5\n.default z=0"),
    );
    assert_eq!(later.geometry.segment(0).unwrap().sigma, 1.0 / 1e-3);
}

#[test]
fn rho_and_sigma_on_one_line_is_an_error() {
    for (default_fields, segment_fields, line) in [
        ("", "sigma=2 rho=0.5", 5),
        ("", "rho=0.5 sigma=2", 5),
        ("sigma=2 rho=0.5", "", 2),
    ] {
        let error = parse(&conductivity_deck("mm", default_fields, segment_fields)).unwrap_err();
        assert_eq!(error.line, line, "{error}");
        assert!(error.message.contains("both"), "{error}");
    }
    // Across a continuation line it is still one line.
    let error =
        parse(&conductivity_deck("mm", "", "sigma=2").replace("sigma=2", "sigma=2\n+ rho=0.5"))
            .unwrap_err();
    assert_eq!(error.line, 5);
    // On a G line too.
    let error = parse(".units mm\nGp 0 0 0 10 6 0 0.035 sigma=1 rho=1\n.end\n").unwrap_err();
    assert_eq!(error.line, 2);
    assert!(error.message.contains("both"), "{error}");
}

#[test]
fn rho_must_be_positive() {
    for bad in ["rho=0", "rho=-1", "rho=0.0"] {
        let error = parse(&conductivity_deck("mm", "", bad)).unwrap_err();
        assert_eq!(error.line, 5, "{bad}");
        assert!(error.message.contains("rho"), "{error}");
    }
    let error = parse(&conductivity_deck("mm", "rho=0", "")).unwrap_err();
    assert_eq!(error.line, 2);
}

#[test]
fn g_plane_takes_sigma_or_rho_on_its_line() {
    let plane_sigma = |text: &str| -> f64 {
        // The first plane bar carries the plane's conductivity.
        parse_ok(text).geometry.segment(0).unwrap().sigma
    };
    let deck = |g_fields: &str, default_fields: &str| {
        format!(
            "\
.units mm
.default {default_fields}
Gp 0 0 0 10 6 0 0.035 nx=5 ny=3 {g_fields}
n1 x=1 y=0 z=0
n2 x=9 y=0 z=0
e1 n1 n2 w=0.2 h=0.035 sigma=5.8e4
.external n1 n2
.freq fmin=1 fmax=1 ndec=1
.end
"
        )
    };
    let by_default = plane_sigma(&deck("", "sigma=2"));
    assert_eq!(by_default, 2.0 / 1e-3);
    assert_eq!(plane_sigma(&deck("", "rho=0.5")), by_default);
    assert_eq!(plane_sigma(&deck("rho=0.5", "z=0")), by_default);
    assert_eq!(plane_sigma(&deck("sigma=2", "z=0")), by_default);
    // A per-line value overrides the default.
    assert_eq!(plane_sigma(&deck("rho=0.5", "sigma=100")), by_default);
    // The whole deck is the same either way.
    assert_eq!(
        parse_ok(&deck("rho=0.5", "z=0")),
        parse_ok(&deck("", "sigma=2"))
    );
}

/// Conductivity composes with the other per-plane fields: on either
/// grammar `sigma=`/`rho=` sit alongside the cell counts and `nhinc=` in
/// any order, and both grammars build the same plane given equivalent
/// conductivities — and a `.default rho=` reaches a corner-point plane
/// that names neither.
#[test]
fn plane_conductivity_composes_with_nhinc_and_both_grammars() {
    let corner = parse_ok(&plane_deck(
        "\
Gp x1=0 y1=0 z1=0 x2=10 y2=0 z2=0 x3=10 y3=6 z3=0
+ thick=0.04 seg1=5 seg2=3 sigma=2 nhinc=3",
        "",
    ));
    for fields in [
        "nx=5 ny=3 nhinc=3 rho=0.5",
        "rho=0.5 nx=5 ny=3 nhinc=3",
        "nx=5 nhinc=3 sigma=2 ny=3",
        "nx=5 ny=3\n+ nhinc=3\n+ rho=0.5",
    ] {
        let extension = parse_ok(&plane_deck(
            &format!("Gp 0 0 0.02 10 6 0.02 0.04 {fields}"),
            "",
        ));
        assert_eq!(extension, corner, "{fields}");
        // The plane bars carry the per-plane value, not the default...
        assert_eq!(extension.geometry.segment(0).unwrap().sigma, 2.0 / 1e-3);
        // ...and nhinc still subdivides them.
        let Discretization::PerSegment(subdivisions) = &extension.discretization else {
            panic!("{fields}: {:?}", extension.discretization);
        };
        assert_eq!(subdivisions[0], Subdivision::new(1, 3), "{fields}");
    }
    // sigma and rho together is still an error next to nhinc, even
    // split across continuation lines.
    let error = parse(&plane_deck(
        "Gp 0 0 0.02 10 6 0.02 0.04 nx=5 ny=3 sigma=2\n+ nhinc=3 rho=0.5",
        "",
    ))
    .unwrap_err();
    assert_eq!(error.line, 3, "{error}");
    assert!(error.message.contains("both"), "{error}");

    // The corner-point form takes rho= on the statement itself, in any
    // order and across continuation lines, and builds the same deck as
    // the equivalent sigma=.
    for fields in [
        "thick=0.04 seg1=5 seg2=3 rho=0.5 nhinc=3",
        "rho=0.5 thick=0.04 seg1=5 seg2=3 nhinc=3",
        "thick=0.04 seg1=5 seg2=3 nhinc=3\n+ rho=0.5",
    ] {
        let by_rho = parse_ok(&plane_deck(
            &format!("Gp x1=0 y1=0 z1=0 x2=10 y2=0 z2=0 x3=10 y3=6 z3=0\n+ {fields}"),
            "",
        ));
        assert_eq!(by_rho, corner, "{fields}");
        assert_eq!(
            by_rho.geometry.segment(0).unwrap().sigma,
            2.0 / 1e-3,
            "{fields}"
        );
    }
    // sigma= and rho= together on one corner-point statement is the same
    // line-numbered error as everywhere else, continuations included.
    for fields in [
        "thick=0.04 seg1=5 seg2=3 sigma=2 rho=0.5",
        "thick=0.04 seg1=5 seg2=3 rho=0.5 sigma=2",
        "thick=0.04 seg1=5 seg2=3 sigma=2\n+ nhinc=3 rho=0.5",
    ] {
        let error = parse(&plane_deck(
            &format!("Gp x1=0 y1=0 z1=0 x2=10 y2=0 z2=0 x3=10 y3=6 z3=0\n+ {fields}"),
            "",
        ))
        .unwrap_err();
        assert_eq!(error.line, 3, "{error}");
        assert!(error.message.contains("both"), "{error}");
    }
    // A non-positive rho is rejected here as it is elsewhere.
    let error = parse(&plane_deck(
        "\
Gp x1=0 y1=0 z1=0 x2=10 y2=0 z2=0 x3=10 y3=6 z3=0
+ thick=0.04 seg1=5 seg2=3 rho=0",
        "",
    ))
    .unwrap_err();
    assert_eq!(error.line, 3, "{error}");
    assert!(error.message.contains("rho"), "{error}");
    // A `.default rho=` is the deck's conductivity, and reaches a
    // corner-point plane that names neither.
    let corner_plane = "\
Gp x1=0 y1=0 z1=0 x2=10 y2=0 z2=0 x3=10 y3=6 z3=0
+ thick=0.04 seg1=5 seg2=3 nhinc=3";
    let by_rho =
        parse_ok(&plane_deck(corner_plane, "").replace(".default sigma=5.8e4", ".default rho=0.5"));
    let by_sigma =
        parse_ok(&plane_deck(corner_plane, "").replace(".default sigma=5.8e4", ".default sigma=2"));
    assert_eq!(by_rho, by_sigma);
    assert_eq!(by_rho.geometry.segment(0).unwrap().sigma, 2.0 / 1e-3);
}

#[test]
fn every_documented_unit_scales_lengths_and_conductivity() {
    for (unit, factor) in [
        ("km", 1e3),
        ("m", 1.0),
        ("cm", 1e-2),
        ("mm", 1e-3),
        ("um", 1e-6),
        ("in", 0.0254),
        ("mils", 25.4e-6),
        ("mil", 25.4e-6),
        // Directives are case-insensitive, and so is the unit.
        ("MM", 1e-3),
        ("In", 0.0254),
        ("MILS", 25.4e-6),
    ] {
        let deck = parse_ok(&conductivity_deck(unit, "", "sigma=3"));
        let segment = deck.geometry.segment(0).unwrap();
        assert_eq!(segment.length(), 10.0 * factor, "{unit}");
        assert_eq!(segment.width, factor, "{unit}");
        assert_eq!(segment.sigma, 3.0 / factor, "{unit}");
    }
    let error = parse(&conductivity_deck("furlong", "", "sigma=1")).unwrap_err();
    assert_eq!(error.line, 1);
    for unit in ["km", "in", "mils"] {
        assert!(error.message.contains(unit), "{error}");
    }
}

#[test]
fn line_numbers_count_comments_and_blanks() {
    let error = parse(
        "\
* leading comment

.units m
n1 x=0 y=0 z=0
n2 x=1 y=0 z=0
e1 n1 n9 w=1 h=1 sigma=1
.external n1 n2
.freq fmin=1 fmax=1 ndec=1
.end
",
    )
    .unwrap_err();
    assert_eq!(error.line, 6);
    assert!(error.message.contains("n9"));
}

#[test]
fn missing_field_names_the_segment_and_the_field() {
    let error = parse(
        "\
.units m
n1 x=0 y=0 z=0
n2 x=1 y=0 z=0
e1 n1 n2 h=1 sigma=1
.external n1 n2
.freq fmin=1 fmax=1 ndec=1
.end
",
    )
    .unwrap_err();
    assert_eq!(error.line, 4);
    assert!(error.message.contains("'e1'"));
    assert!(error.message.contains("width"));
}

#[test]
fn unset_node_coordinate_points_at_the_default() {
    let error = parse(
        "\
.units m
n1 x=0
n2 x=1 y=0 z=0
e1 n1 n2 w=1 h=1 sigma=1
.external n1 n2
.freq fmin=1 fmax=1 ndec=1
.end
",
    )
    .unwrap_err();
    assert_eq!(error.line, 2);
    assert!(error.message.contains(".default"));
}

#[test]
fn freq_validation() {
    let template = "\
.units m
n1 x=0 y=0 z=0
n2 x=1 y=0 z=0
e1 n1 n2 w=1 h=1 sigma=1
.external n1 n2
.freq {SWEEP}
.end
";
    for (sweep, what) in [
        ("fmin=1e6 fmax=1e3 ndec=10", "fmax < fmin"),
        ("fmin=0 fmax=1e6 ndec=10", "log sweep from zero"),
        ("fmin=-1 fmax=1e6 ndec=10", "negative"),
        ("fmin=1 fmax=1e6", "missing ndec"),
        ("fmin=1 fmax=1e6 ndec=0", "zero ndec"),
        ("fmin=1 fmax=1e6 ndec=-1", "negative ndec"),
        ("fmin=1 fmax=1e6 ndec=abc", "non-numeric ndec"),
    ] {
        let error = parse(&template.replace("{SWEEP}", sweep)).unwrap_err();
        assert_eq!(error.line, 6, "{what}: {}", error.message);
    }
}

/// A deck whose `.freq` line (line 7) is `.freq {sweep}`. Line 1 is a
/// `*` comment, so it reads the same with or without compat's title line.
fn sweep_deck(sweep: &str) -> String {
    format!(
        "\
* sweep deck
.units m
n1 x=0 y=0 z=0
n2 x=1 y=0 z=0
e1 n1 n2 w=1 h=1 sigma=1
.external n1 n2
.freq {sweep}
.end
"
    )
}

/// The sweep a `.freq` line generates, and the deck's warnings.
fn sweep_of(sweep: &str, options: ParseOptions) -> (Vec<f64>, Vec<ParseWarning>) {
    let (deck, warnings) = parse_with_options_reporting(&sweep_deck(sweep), options)
        .unwrap_or_else(|error| panic!("{sweep}: {error}"));
    (deck.frequencies, warnings)
}

/// `got` matches `want` point by point to six significant digits (the
/// precision the measured table was recorded at).
fn assert_sweep(sweep: &str, got: &[f64], want: &[f64]) {
    assert_eq!(got.len(), want.len(), "{sweep}: {got:?} vs {want:?}");
    for (g, w) in got.iter().zip(want) {
        assert!(((g - w) / w).abs() < 5e-6, "{sweep}: {got:?} vs {want:?}");
    }
}

/// The measured `.freq` table of issue #154. Every row but the slack
/// one generates the same list in both modes.
#[test]
fn fractional_ndec_reproduces_the_measured_table() {
    let rows: &[(&str, &[f64])] = &[
        ("fmin=1e3 fmax=1e7 ndec=0.5", &[1e3, 1e5, 1e7]),
        ("fmin=1e3 fmax=1e7 ndec=0.3333333", &[1e3, 1e6]),
        ("fmin=1e3 fmax=1e7 ndec=0.3", &[1e3, 2.15443e6]),
        ("fmin=1e3 fmax=1e7 ndec=0.2", &[1e3]),
        (
            "fmin=1e3 fmax=1e7 ndec=1.5",
            &[1e3, 4641.59, 21544.3, 1e5, 464159.0, 2.15443e6, 1e7],
        ),
        ("fmin=1e3 fmax=1e4 ndec=2.5", &[1e3, 2511.89, 6309.57]),
        ("fmin=2e3 fmax=1e7 ndec=1", &[2e3, 2e4, 2e5, 2e6]),
        ("fmin=1e-1 fmax=1e19 ndec=0.05", &[0.1, 1e19]),
        ("fmin=5e4 fmax=5e4 ndec=0.5", &[5e4]),
        ("fmin=5e4 fmax=5e4 ndec=7", &[5e4]),
    ];
    for options in [ParseOptions::default(), COMPAT] {
        for (sweep, want) in rows {
            let (got, warnings) = sweep_of(sweep, options);
            assert_sweep(sweep, &got, want);
            assert!(warnings.is_empty(), "{sweep}: {warnings:?}");
        }
    }
}

#[test]
fn whole_decade_points_are_exact_at_any_ndec() {
    let (got, _) = sweep_of("fmin=1e3 fmax=1e7 ndec=0.5", ParseOptions::default());
    assert_eq!(got, vec![1e3, 1e5, 1e7]);
    let (got, _) = sweep_of("fmin=1e3 fmax=1e7 ndec=1.5", ParseOptions::default());
    assert_eq!((got[0], got[3], got[6]), (1e3, 1e5, 1e7));
    // The last point is the stepped value, never clamped to fmax.
    let (got, _) = sweep_of("fmin=1e3 fmax=9e3 ndec=2.5", ParseOptions::default());
    assert_eq!(got.len(), 3);
    assert!(got[2] < 9e3);
}

#[test]
fn compat_keeps_points_within_a_tenth_of_a_percent_of_fmax() {
    let sweep = "fmin=1 fmax=9.995 ndec=1";
    let (native, _) = sweep_of(sweep, ParseOptions::default());
    assert_eq!(native, vec![1.0]);
    let (compat, warnings) = sweep_of(sweep, COMPAT);
    assert_eq!(compat, vec![1.0, 10.0]);
    assert!(warnings.is_empty(), "{warnings:?}");
    // Just past the slack is out again.
    let (compat, _) = sweep_of("fmin=1 fmax=9.98 ndec=1", COMPAT);
    assert_eq!(compat, vec![1.0]);
}

#[test]
fn negative_ndec_is_an_error_in_every_mode() {
    for options in [ParseOptions::default(), COMPAT] {
        for sweep in ["fmin=1e3 fmax=1e7 ndec=-1", "fmin=1e3 fmax=1e3 ndec=-0.5"] {
            let error = parse_with_options(&sweep_deck(sweep), options).unwrap_err();
            assert_eq!(error.line, 7, "{sweep}: {}", error.message);
            assert!(error.message.contains("ndec"), "{}", error.message);
        }
    }
}

#[test]
fn compat_reads_zero_ndec_as_a_hundredth_with_a_warning() {
    let (got, warnings) = sweep_of("fmin=1e3 fmax=1e7 ndec=0", COMPAT);
    // 0.01 points per decade: the next point is 100 decades on.
    assert_eq!(got, vec![1e3]);
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert_eq!(warnings[0].line, 7);
    assert!(warnings[0].message.contains("ndec=0.01"), "{warnings:?}");
}

#[test]
fn compat_reads_omitted_ndec_as_one_with_a_warning() {
    let (got, warnings) = sweep_of("fmin=1e3 fmax=1e6", COMPAT);
    assert_eq!(got, vec![1e3, 1e4, 1e5, 1e6]);
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert_eq!(warnings[0].line, 7);
    assert!(warnings[0].message.contains("ndec=1"), "{warnings:?}");
}

#[test]
fn compat_fmin_above_fmax_is_an_empty_sweep_with_a_warning() {
    let (got, warnings) = sweep_of("fmin=1e6 fmax=1e3 ndec=10", COMPAT);
    assert!(got.is_empty(), "{got:?}");
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert_eq!(warnings[0].line, 7);
    assert!(warnings[0].message.contains("empty"), "{warnings:?}");
    // Above fmax but inside the slack: fmin alone, still flagged.
    let (got, warnings) = sweep_of("fmin=1.0005e6 fmax=1e6 ndec=10", COMPAT);
    assert_eq!(got, vec![1.0005e6]);
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert_eq!(warnings[0].line, 7);
}

#[test]
fn a_deck_without_freq_is_still_an_error_in_compat() {
    let deck = sweep_deck("fmin=1 fmax=1 ndec=1").replace(".freq fmin=1 fmax=1 ndec=1\n", "");
    let error = parse_with_options(&deck, COMPAT).unwrap_err();
    assert!(error.message.contains("no .freq"), "{}", error.message);
}

#[test]
fn decade_sweep_matches_the_deck_rule() {
    assert_eq!(decade_sweep(1e3, 1e7, 0.5).unwrap(), vec![1e3, 1e5, 1e7]);
    assert!(decade_sweep(1e3, 1e7, -1.0).is_err());
    assert!(decade_sweep(1e3, 1e7, 0.0).is_err());
    assert!(decade_sweep(1e6, 1e3, 1.0).is_err());
    assert!(decade_sweep(1.0, 1e300, 1e6).is_err(), "too many points");
}

#[test]
fn external_needs_known_nodes() {
    let error = parse(
        "\
.units m
n1 x=0 y=0 z=0
n2 x=1 y=0 z=0
e1 n1 n2 w=1 h=1 sigma=1
.external n1 n7
.freq fmin=1 fmax=1 ndec=1
.end
",
    )
    .unwrap_err();
    assert_eq!(error.line, 5);
    assert!(error.message.contains("n7"));
}

#[test]
fn case_insensitive_directives_and_field_keys() {
    let deck = parse_ok(
        "\
.UNITS m
n1 X=0 Y=0 Z=0
n2 x=1 y=0 z=0
e1 n1 n2 W=1 H=1 SIGMA=1
.External n1 n2
.FREQ FMIN=1 FMAX=1 NDEC=1
.END
",
    );
    assert_eq!(deck.geometry.segment_count(), 1);
    assert_eq!(deck.ports.len(), 1);
}

/// A go-and-return loop of two long bars (y = 0 and y = 3 mm) joined by a
/// square rung, driven at its open end. `{BARS}` is spliced into both
/// long-bar `E` lines, so it sets their cross-section and orientation;
/// their mutual coupling makes the impedance depend on which way the
/// cross-section faces.
fn loop_deck(defaults: &str, bars: &str) -> String {
    format!(
        "\
.units mm
.default z=0 sigma=5.8e4 {defaults}
n1 x=0 y=0
n2 x=10 y=0
n3 x=10 y=3
n4 x=0 y=3
e1 n1 n2 {bars}
e2 n2 n3 w=0.5 h=0.5 wx=1 wy=0 wz=0 nwinc=1 nhinc=1 rw=1 rh=1
e3 n3 n4 {bars}
.external n1 n4
.freq fmin=1e8 fmax=1e8 ndec=1
.end
"
    )
}

/// The loop's `Z` as `(R, X)`.
fn loop_impedance(deck: &Deck) -> (f64, f64) {
    let result = fasterhenry::solve::solve(
        &deck.geometry,
        &deck.ports,
        &deck.discretization,
        &deck.frequencies,
    )
    .unwrap();
    let z = result.impedance_ohm[0][(0, 0)];
    (z.re, z.im)
}

fn z_distance(a: (f64, f64), b: (f64, f64)) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1) / b.0.hypot(b.1)
}

fn assert_same_z(a: (f64, f64), b: (f64, f64)) {
    assert!(z_distance(a, b) <= 1e-9, "{a:?} vs {b:?}");
}

/// `wx/wy/wz` rotates the cross-section: a flat 1 mm × 0.1 mm bar turned
/// on edge by pointing its width along z is the same conductor as a
/// 0.1 mm × 1 mm bar in the default orientation (width in the x–y
/// plane), so the two decks give the same `Z` — and a different one
/// from the flat bar. The rung's explicit `wx=1` (perpendicular to it,
/// along y) is the default orientation spelled out.
#[test]
fn width_direction_rotates_the_cross_section() {
    let on_edge = parse_ok(&loop_deck("", "w=1 h=0.1 nwinc=3 nhinc=2 wx=0 wy=0 wz=1"));
    let tall = parse_ok(&loop_deck("", "w=0.1 h=1 nwinc=2 nhinc=3"));
    let flat = parse_ok(&loop_deck("", "w=1 h=0.1 nwinc=3 nhinc=2"));

    let segment = on_edge.geometry.segment(0).unwrap();
    assert_eq!(segment.width_dir, Some([0.0, 0.0, 1.0]));
    let basis = segment.basis().unwrap();
    assert!(basis.width.x.abs() + basis.width.y.abs() + (basis.width.z - 1.0).abs() < 1e-15);
    assert_eq!(tall.geometry.segment(0).unwrap().width_dir, None);

    let z_on_edge = loop_impedance(&on_edge);
    assert_same_z(z_on_edge, loop_impedance(&tall));
    let z_flat = loop_impedance(&flat);
    assert!(
        z_distance(z_on_edge, z_flat) > 1e-4,
        "orientation must matter: {z_on_edge:?} vs {z_flat:?}"
    );

    // The same through `.default`, with only one component given (the
    // others are 0) — and a line value overriding its default.
    let via_default = parse_ok(&loop_deck("wz=1", "w=1 h=0.1 nwinc=3 nhinc=2"));
    assert_eq!(
        via_default.geometry.segment(0).unwrap().width_dir,
        Some([0.0, 0.0, 1.0])
    );
    assert_same_z(loop_impedance(&via_default), z_on_edge);
    let overridden = parse_ok(&loop_deck("wz=1", "w=1 h=0.1 nwinc=3 nhinc=2 wy=1 wz=0"));
    assert_eq!(
        overridden.geometry.segment(0).unwrap().width_dir,
        Some([0.0, 1.0, 0.0])
    );
    assert_same_z(loop_impedance(&overridden), z_flat);
}

/// `rw`/`rh` produce the graded grid of the library's graded
/// discretization, per segment and per axis, on `E` lines and through
/// `.default` alike.
#[test]
fn filament_ratios_grade_the_grid_like_the_library() {
    let bars = "w=1 h=0.1 nwinc=5 nhinc=4 rw=2 rh=3";
    let deck = parse_ok(&loop_deck("", bars));
    let rung = AxisGrading::new(1, 1, 1.0, 1.0);
    let bar = AxisGrading::new(5, 4, 2.0, 3.0);
    assert_eq!(
        deck.discretization,
        Discretization::PerSegmentGraded(vec![bar, rung, bar])
    );
    // The bar's filaments are exactly the library's graded grid called
    // directly: widths 1:2:4:2:1 across the width, 1:3:3:1 across the
    // height.
    let segment = deck.geometry.segment(0).unwrap();
    let filaments = fasterhenry::discretize_graded_per_axis(&segment, 5, 4, 2.0, 3.0).unwrap();
    let widths = fasterhenry::filament::graded_extents(1e-3, 5, 2.0).unwrap();
    let heights = fasterhenry::filament::graded_extents(0.1e-3, 4, 3.0).unwrap();
    assert!((widths[0] - 1e-3 / 10.0).abs() < 1e-18);
    assert!((heights[0] - 0.1e-3 / 8.0).abs() < 1e-18);
    for (index, filament) in filaments.iter().enumerate() {
        assert!((filament.width() - widths[index % 5]).abs() < 1e-18);
        assert!((filament.height() - heights[index / 5]).abs() < 1e-18);
    }

    // Equal ratios solve exactly as the library's shared-ratio
    // `Discretization::graded`, called directly on the same geometry.
    let shared = parse_ok(
        "\
.units mm
n1 x=0 y=0 z=0
n2 x=10 y=0 z=0
e1 n1 n2 w=1 h=0.1 sigma=5.8e4 nwinc=3 nhinc=3 rw=2 rh=2
.external n1 n2
.freq fmin=1e8 fmax=1e8 ndec=1
.end
",
    );
    let direct = fasterhenry::solve::solve(
        &shared.geometry,
        &shared.ports,
        &Discretization::graded(3, 3, 2.0),
        &shared.frequencies,
    )
    .unwrap()
    .impedance_ohm[0][(0, 0)];
    assert_eq!(loop_impedance(&shared), (direct.re, direct.im));
    let uniform = fasterhenry::solve::solve(
        &shared.geometry,
        &shared.ports,
        &Discretization::uniform(3, 3),
        &shared.frequencies,
    )
    .unwrap()
    .impedance_ohm[0][(0, 0)];
    assert_ne!(loop_impedance(&shared), (uniform.re, uniform.im));

    // Through `.default`, with a line value overriding one ratio.
    let defaulted = parse_ok(&loop_deck("rw=2 rh=3", "w=1 h=0.1 nwinc=5 nhinc=4"));
    assert_eq!(defaulted.discretization, deck.discretization);
    let overridden = parse_ok(&loop_deck("rw=2 rh=3", "w=1 h=0.1 nwinc=5 nhinc=4 rh=1"));
    assert_eq!(
        overridden.discretization,
        Discretization::PerSegmentGraded(vec![
            AxisGrading::new(5, 4, 2.0, 1.0),
            rung,
            AxisGrading::new(5, 4, 2.0, 1.0),
        ])
    );

    // A ratio on single-filament axes changes nothing, so the deck stays
    // on the uniform discretization it always had.
    let inert = parse_ok(&loop_deck("rw=2 rh=2", "w=1 h=0.1"));
    assert_eq!(
        inert.discretization,
        Discretization::Uniform(Subdivision::SINGLE)
    );
}

#[test]
fn invalid_ratios_and_width_directions_carry_their_line() {
    // (deck defaults, bar fields, expected line, message fragment)
    for (defaults, bars, line, fragment) in [
        ("rw=0", "w=1 h=0.1", 2, "'rw' must be positive"),
        ("", "w=1 h=0.1 rh=-2", 7, "'rh' must be positive"),
        ("", "w=1 h=0.1 rw=0.5", 7, "'rw' must be ≥ 1"),
        ("", "w=1 h=0.1 rw=abc", 7, "not a number"),
        ("", "w=1 h=0.1 wx=0 wy=0 wz=0", 7, "zero vector"),
        ("wx=0", "w=1 h=0.1", 7, "zero vector"),
        // Both long bars run along x, so an x width direction is parallel.
        ("", "w=1 h=0.1 wx=1", 7, "parallel to the segment"),
        ("wx=-2.5", "w=1 h=0.1", 7, "parallel to the segment"),
    ] {
        let error = parse(&loop_deck(defaults, bars)).unwrap_err();
        assert_eq!(error.line, line, "{defaults} / {bars}: {}", error.message);
        assert!(
            error.message.contains(fragment),
            "{defaults} / {bars}: {}",
            error.message
        );
    }
}

#[test]
fn decade_frequencies_hit_round_values_exactly() {
    let frequencies = frequency_sweep(1e6, 1e9, 1.0, false).unwrap();
    assert_eq!(frequencies, vec![1e6, 1e7, 1e8, 1e9]);
    assert_eq!(frequency_sweep(1e6, 1e9, 1.0, true).unwrap(), frequencies);
    let frequencies = frequency_sweep(1e3, 1e6, 10.0, false).unwrap();
    assert_eq!(frequencies.len(), 31);
    assert_eq!(frequencies[30], 1e6);
}

// ---- Issue #105: hole / rectangular contact clauses wholly outside
// their plane's footprint are accepted with a line-numbered warning.

/// The 10 × 6 mm plane every footprint test below uses, on line 3 with
/// its parameters on line 4; `clauses` follow as further continuation
/// lines from line 5 on.
fn footprint_deck(clauses: &str) -> String {
    plane_deck(
        &format!(
            "\
Gp x1=0 y1=0 z1=0 x2=10 y2=0 z2=0 x3=10 y3=6 z3=0
+ thick=0.04 seg1=5 seg2=3
{clauses}"
        ),
        "",
    )
}

/// The deck and its warnings, panicking on a parse error.
fn parse_warned(text: &str) -> (Deck, Vec<ParseWarning>) {
    parse_reporting(text).unwrap_or_else(|error| panic!("{error}"))
}

/// The deck without any clause, for "the mesh is unchanged" checks.
fn bare_footprint_deck() -> Deck {
    let (deck, warnings) = parse_warned(&footprint_deck(""));
    assert!(warnings.is_empty(), "{warnings:?}");
    deck
}

/// Exactly one warning, on `line`, naming `clause` and the plane.
fn assert_one_warning(warnings: &[ParseWarning], line: usize, clause: &str) {
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    let warning = &warnings[0];
    assert_eq!(warning.line, line, "{warning}");
    assert!(warning.message.contains(clause), "{warning}");
    assert!(warning.message.contains("ground plane 'Gp'"), "{warning}");
    assert!(warning.message.contains("wholly outside"), "{warning}");
    assert!(warning.to_string().starts_with(&format!("line {line}: ")));
}

#[test]
fn disjoint_hole_point_warns_on_its_own_line() {
    let (deck, warnings) = parse_warned(&footprint_deck("+ hole point (50, 3, 0)"));
    assert_one_warning(&warnings, 5, "'hole point'");
    assert!(warnings[0].message.contains("removes nothing"));
    // Accepted, and the mesh is exactly the plane's without it.
    assert_eq!(deck.geometry, bare_footprint_deck().geometry);
    // The non-reporting entry point returns the very same deck.
    assert_eq!(
        parse(&footprint_deck("+ hole point (50, 3, 0)")).unwrap(),
        deck
    );
}

#[test]
fn disjoint_hole_circle_warns_on_its_own_line() {
    // The nearest footprint point to (12, 8) is the corner (10, 6),
    // 2.83 mm away: a 2 mm circle misses the plane.
    let (deck, warnings) = parse_warned(&footprint_deck("+ hole circle (12, 8, 0, 2)"));
    assert_one_warning(&warnings, 5, "'hole circle'");
    assert_eq!(deck.geometry, bare_footprint_deck().geometry);
}

#[test]
fn disjoint_hole_rect_warns_on_its_own_line() {
    let (deck, warnings) = parse_warned(&footprint_deck("+ hole rect (20, 1, 0, 30, 2, 0)"));
    assert_one_warning(&warnings, 5, "'hole rect'");
    assert_eq!(deck.geometry, bare_footprint_deck().geometry);
}

#[test]
fn disjoint_contact_rects_warn_and_are_dropped() {
    for clause in [
        // The documented seven-value spelling…
        "+ contact rect (50, 3, 0, 2, 2, 1, 1)",
        // …and this reader's six-value two-corner one.
        "+ contact rect (40, 2, 0, 42, 4, 0)",
    ] {
        let (deck, warnings) = parse_warned(&footprint_deck(clause));
        assert_one_warning(&warnings, 5, "'contact rect'");
        assert!(warnings[0].message.contains("refines nothing"));
        // Dropped, not handed to the library (which would reject it):
        // the deck is the plane's own.
        assert_eq!(deck, bare_footprint_deck(), "{clause}");
    }
}

// ---- Issue #134: a contact rectangle meeting the footprint only at
// its boundary — exactly, or by a rounding-sized overlap — warns on its
// own line and is dropped, instead of failing assembly on line 0.

#[test]
fn touching_and_sliver_contacts_warn_and_are_dropped() {
    for clause in [
        // Exact touch: seven-value, six-value, decay_rect; both axes,
        // both edges.
        "+ contact rect (11, 3, 0, 2, 2, 1, 1)",
        "+ contact rect (10, 2, 0, 12, 4, 0)",
        "+ contact rect (-1, 3, 0, 2, 2, 1, 1)",
        "+ contact rect (-2, 2, 0, 0, 4, 0)",
        "+ contact rect (5, 7, 0, 2, 2, 1, 1)",
        "+ contact rect (5, -1, 0, 2, 2, 1, 1)",
        "+ contact decay_rect (11, 3, 0, 2, 2, 1, 1, -1, -1)",
        "+ contact decay_rect (5, 7, 0, 2, 2, 1, 1, -1, -1)",
        // Rounding-sized overlap: 11e-3 - 1e-3 is just below 10e-3.
        "+ contact rect (11.000000000000002, 3, 0, 2, 2, 1, 1)",
        "+ contact rect (9.999999999999998, 2, 0, 12, 4, 0)",
        "+ contact rect (-0.9999999999999998, 3, 0, 2, 2, 1, 1)",
        "+ contact decay_rect (5, 6.999999999999999, 0, 2, 2, 1, 1, -1, -1)",
    ] {
        let (deck, warnings) = parse_warned(&footprint_deck(clause));
        assert_eq!(warnings.len(), 1, "{clause}: {warnings:?}");
        assert_eq!(warnings[0].line, 5, "{clause}");
        assert!(
            warnings[0].message.contains("only touches the boundary"),
            "{clause}: {}",
            warnings[0]
        );
        assert_eq!(deck, bare_footprint_deck(), "{clause}");
    }
}

#[test]
fn real_partial_overlap_contacts_still_refine() {
    for clause in [
        "+ contact rect (10, 3, 0, 2, 2, 1, 1)",
        "+ contact rect (9.5, 2, 0, 12, 4, 0)",
        "+ contact decay_rect (5, 6, 0, 2, 2, 1, 1, -1, -1)",
    ] {
        let (deck, warnings) = parse_warned(&footprint_deck(clause));
        assert!(warnings.is_empty(), "{clause}: {warnings:?}");
        assert_ne!(deck, bare_footprint_deck(), "{clause}");
    }
}

#[test]
fn disjoint_contact_decay_rect_warns_and_is_dropped() {
    let (deck, warnings) = parse_warned(&footprint_deck(
        "+ contact decay_rect (50, 3, 0, 2, 2, 1, 1, -1, -1)",
    ));
    assert_one_warning(&warnings, 5, "'contact decay_rect'");
    assert_eq!(deck, bare_footprint_deck());
}

/// A `contact connection` is a `contact equiv_rect` plus a `contact
/// decay_rect` over one rectangle, and its tie half already requires
/// the contact area's node — the rectangle's centre — to lie on the
/// plane. A connection wholly off the plane therefore keeps that
/// existing error rather than downgrading to a warning: its decay half
/// can never be disjoint while the deck still parses.
#[test]
fn disjoint_contact_connection_keeps_its_error() {
    let error = parse_reporting(&footprint_deck(
        "+ contact connection Npad (50, 3, 0, 2, 2, 2)",
    ))
    .unwrap_err();
    assert_eq!(error.line, 3);
    assert!(
        error.message.contains("is outside ground plane 'Gp'"),
        "{error}"
    );
}

/// Every wholly-disjoint clause gets its own warning with its own
/// physical line — two on one continuation line both name that line —
/// and the clauses that touch the plane add none.
#[test]
fn one_warning_per_disjoint_clause_with_its_physical_line() {
    let (_, warnings) = parse_warned(&footprint_deck(
        "\
+ hole point (50, 3, 0)
+ hole rect (4, 2, 0, 6, 4, 0)
* a comment line still counts
+ hole circle (-5, 3, 0, 1) contact rect (40, 2, 0, 42, 4, 0)
+ contact decay_rect (5, 30, 0, 2, 2, 1, 1, -1, -1)",
    ));
    let found: Vec<(usize, bool)> = warnings
        .iter()
        .map(|warning| (warning.line, warning.message.contains("Gp")))
        .collect();
    assert_eq!(
        found,
        [(5, true), (8, true), (8, true), (9, true)],
        "{warnings:?}"
    );
    assert!(warnings[0].message.contains("'hole point'"));
    assert!(warnings[1].message.contains("'hole circle'"));
    assert!(warnings[2].message.contains("'contact rect'"));
    assert!(warnings[3].message.contains("'contact decay_rect'"));
}

/// Warnings come back in source-clause order, not in the order the
/// parser's per-shape groups happen to be walked (issue #136).
#[test]
fn warnings_follow_source_clause_order_across_shapes() {
    // Reverse of the grouped order: contact decay, contact rect, circle,
    // rect, point — each on its own physical line.
    let (_, warnings) = parse_warned(&footprint_deck(
        "\
+ contact decay_rect (5, 30, 0, 2, 2, 1, 1, -1, -1)
+ contact rect (40, 2, 0, 42, 4, 0)
+ hole circle (-5, 3, 0, 1)
+ hole rect (20, 1, 0, 30, 2, 0)
+ hole point (50, 3, 0)",
    ));
    let found: Vec<(usize, &str)> = warnings
        .iter()
        .map(|warning| {
            let clause = [
                "'contact decay_rect'",
                "'contact rect'",
                "'hole circle'",
                "'hole rect'",
                "'hole point'",
            ]
            .into_iter()
            .find(|clause| warning.message.starts_with(clause))
            .expect("a known clause");
            (warning.line, clause)
        })
        .collect();
    assert_eq!(
        found,
        [
            (5, "'contact decay_rect'"),
            (6, "'contact rect'"),
            (7, "'hole circle'"),
            (8, "'hole rect'"),
            (9, "'hole point'"),
        ],
        "{warnings:?}"
    );
}

/// The motivating permutation: a point hole before a rectangle hole.
#[test]
fn hole_point_warning_precedes_a_later_hole_rect_warning() {
    let (_, warnings) = parse_warned(&footprint_deck(
        "+ hole point (50, 3, 0)\n+ hole rect (20, 1, 0, 30, 2, 0)",
    ));
    assert_eq!(warnings.len(), 2, "{warnings:?}");
    assert!(
        warnings[0].message.starts_with("'hole point'"),
        "{warnings:?}"
    );
    assert!(
        warnings[1].message.starts_with("'hole rect'"),
        "{warnings:?}"
    );
    assert_eq!((warnings[0].line, warnings[1].line), (5, 6));
}

/// Unlike shapes sharing one physical line keep their token order.
#[test]
fn same_line_unlike_shapes_keep_token_order() {
    let (_, warnings) = parse_warned(&footprint_deck(
        "+ contact rect (40, 2, 0, 42, 4, 0) hole circle (-5, 3, 0, 1) hole point (50, 3, 0) hole rect (20, 1, 0, 30, 2, 0)",
    ));
    let clauses: Vec<&str> = warnings
        .iter()
        .map(|warning| warning.message.split(" at ").next().unwrap_or(""))
        .collect();
    assert_eq!(warnings.len(), 4, "{warnings:?}");
    assert!(
        warnings.iter().all(|warning| warning.line == 5),
        "{warnings:?}"
    );
    assert!(
        warnings[0].message.starts_with("'contact rect'"),
        "{clauses:?}"
    );
    assert!(
        warnings[1].message.starts_with("'hole circle'"),
        "{clauses:?}"
    );
    assert!(
        warnings[2].message.starts_with("'hole point'"),
        "{clauses:?}"
    );
    assert!(
        warnings[3].message.starts_with("'hole rect'"),
        "{clauses:?}"
    );
}

/// The test is intersection with the plane's **closed** footprint: a
/// shape overhanging an edge, reaching over a corner, or merely touching
/// the boundary is not disjoint, and raises no warning.
#[test]
fn shapes_meeting_the_footprint_do_not_warn() {
    for clause in [
        // Partial overhang across the x = 10 edge.
        "+ hole rect (9, 1, 0, 12, 2, 0)",
        "+ contact rect (9, 2, 0, 12, 4, 0)",
        "+ contact decay_rect (10, 3, 0, 2, 2, 1, 1, -1, -1)",
        // A rectangle touching the x = 10 edge, and one touching only
        // the (10, 6) corner.
        "+ hole rect (10, 1, 0, 12, 2, 0)",
        "+ hole rect (10, 6, 0, 12, 8, 0)",
        // A centre off the plane whose circle reaches over an edge…
        "+ hole circle (11, 3, 0, 2)",
        // …over the (10, 6) corner, 2.83 mm from (12, 8)…
        "+ hole circle (12, 8, 0, 3)",
        // …or exactly touches the x = 0 edge.
        "+ hole circle (-1, 3, 0, 1)",
        // A point exactly on the boundary.
        "+ hole point (10, 6, 0)",
    ] {
        let (_, warnings) = parse_warned(&footprint_deck(clause));
        assert!(warnings.is_empty(), "{clause}: {warnings:?}");
    }
}

/// Scope guard: only *disjoint* clauses warn. In-footprint clauses that
/// happen to change nothing — a hole inside another hole, a circle
/// between cell centres, a contact already met by the background mesh —
/// are not the off-plane typo this diagnostic exists for.
#[test]
fn in_footprint_clauses_that_change_nothing_do_not_warn() {
    let (_, warnings) = parse_warned(&footprint_deck(
        "\
+ hole rect (4, 2, 0, 6, 4, 0)
+ hole point (5, 3.9, 0)
+ hole circle (2, 3, 0, 0.1)
+ hole rect (4.5, 2.5, 0, 5.5, 3.5, 0)
+ contact point (5, 3, 0, 5, 5)
+ contact rect (1, 1, 0, 1.5, 1.5, 1, 1)
+ contact rect (1, 1, 0, 1.5, 1.5, 1, 1)",
    ));
    assert!(warnings.is_empty(), "{warnings:?}");
}

/// The stricter clauses keep their errors: an off-plane `contact
/// point` / `line` / `trace` locus and a named contact area catching no
/// live cell are still rejected, not downgraded to warnings.
#[test]
fn stricter_off_plane_errors_are_unchanged() {
    for clause in [
        "+ contact point (50, 3, 0, 0.5, 0.5)",
        "+ contact line (1, 1, 0, 50, 1, 0, 0.5, 0.5)",
        "+ contact trace (1, 1, 0, 50, 1, 0, 0.5, 1)",
    ] {
        let error = parse_reporting(&footprint_deck(clause)).unwrap_err();
        assert!(
            error.message.contains("is outside ground plane 'Gp'"),
            "{clause}: {error}"
        );
    }
    let error = parse_reporting(&footprint_deck(
        "+ contact equiv_rect Npad (2, 2, 0, 0.5, 0.5)",
    ))
    .unwrap_err();
    assert!(error.message.contains("covers no live cell"), "{error}");
}

/// A deck around one corner-point `G` statement in metres (so every
/// coordinate below, and every sum of one with the offset, is exact in
/// binary): a 16 × 8 plane meshed 8 × 4, 0.5 thick, with `fields`
/// appended to its parameters and every in-plane coordinate written
/// moved by `d` — a node reference, every hole shape and every contact
/// kind. Ports join two in-plane nodes.
fn rel_deck(d: [f64; 3], fields: &str) -> String {
    let p = |x: f64, y: f64, z: f64| format!("{}, {}, {}", x + d[0], y + d[1], z + d[2]);
    format!(
        "\
.units m
G1 x1=0 y1=0 z1=0 x2=16 y2=0 z2=0 x3=16 y3=8 z3=0
+ thick=0.5 seg1=8 seg2=4 sigma=1e6 {fields}
+ N1 ({})
+ N2 ({})
+ hole rect ({}, {})
+ hole point ({})
+ hole circle ({}, 0.5)
+ contact rect ({}, 2, 2, 0.5, 0.5)
+ contact rect ({}, {})
+ contact decay_rect ({}, 1, 1, 0.25, 0.25, -1, -1)
+ contact point ({}, 0.5, 0.5)
+ contact line ({}, {}, 0.5, 0.5)
+ contact trace ({}, {}, 0.25, 1)
+ contact equiv_rect Na ({}, 1, 1)
+ contact connection Nb ({}, 1, 1, 2)
.external N1 N2
.external Na Nb
.freq fmin=1 fmax=1 ndec=1
.end
",
        p(2.0, 2.0, 0.0),
        p(14.0, 4.0, 0.0),
        p(12.0, 6.0, 0.0),
        p(13.0, 7.0, 0.0),
        p(14.0, 1.0, 0.0),
        p(1.0, 7.0, 0.0),
        p(4.0, 4.0, 0.0),
        p(8.0, 1.0, 0.0),
        p(9.0, 2.0, 0.0),
        p(6.0, 6.0, 0.0),
        p(10.0, 4.0, 0.0),
        p(2.0, 5.0, 0.0),
        p(4.0, 5.0, 0.0),
        p(8.0, 3.0, 0.0),
        p(12.0, 3.0, 0.0),
        p(12.0, 4.0, 0.0),
        p(4.0, 1.0, 0.0),
    )
}

/// The documented offset (issue #146): a `relx`/`rely`/`relz` deck is
/// exactly the deck with every node-reference, hole and contact
/// coordinate written moved by it — and, since that deck's corner
/// points are not moved, the corners are unaffected.
#[test]
fn rel_offset_equals_the_pre_shifted_deck() {
    const OFFSET: [f64; 3] = [0.5, 0.25, 0.125];
    let shifted = parse_warned(&rel_deck(OFFSET, ""));
    let rel = parse_warned(&rel_deck([0.0; 3], "relx=0.5 rely=0.25 relz=0.125"));
    assert_eq!(rel, shifted);
    // The offset moved something: the unshifted deck differs.
    assert_ne!(parse_warned(&rel_deck([0.0; 3], "")).0, rel.0);
    // Each key moves only its own axis.
    for (axis, field) in ["relx=0.5", "rely=0.25", "relz=0.125"].iter().enumerate() {
        let mut d = [0.0; 3];
        d[axis] = OFFSET[axis];
        assert_eq!(
            parse_warned(&rel_deck([0.0; 3], field)),
            parse_warned(&rel_deck(d, "")),
            "{field}"
        );
    }
}

/// The offset never moves the corner points: on a statement with no
/// in-plane coordinate at all, it changes nothing.
#[test]
fn rel_offset_leaves_the_corner_points_alone() {
    let deck = |fields: &str| {
        parse_ok(&plane_deck(
            &format!(
                "\
Gp x1=0 y1=0 z1=0 x2=10 y2=0 z2=0 x3=10 y3=6 z3=0
+ thick=0.04 seg1=5 seg2=3 {fields}"
            ),
            "",
        ))
    };
    assert_eq!(deck("relx=0.3 rely=-0.2 relz=0.01"), deck(""));
}

/// `relx`/`rely`/`relz` apply wherever they are written in the
/// statement — after the clauses too — and a repeated key's last value
/// wins for every point, including those written before it.
#[test]
fn rel_offset_is_position_independent_and_last_wins() {
    let expected = parse_warned(&rel_deck([0.5, 0.25, 0.0], ""));
    let after = rel_deck([0.0; 3], "").replace(
        "\n.external N1 N2",
        "\n+ rely=0.25 relx=0.5\n.external N1 N2",
    );
    assert_eq!(parse_warned(&after), expected);
    let repeated = rel_deck([0.0; 3], "relx=7 rely=0.25").replace(
        "\n.external N1 N2",
        "\n+ relx=3\n+ relx = 0.5\n.external N1 N2",
    );
    assert_eq!(parse_warned(&repeated), expected);
}

/// One empty coordinate field in a node reference reads as 0 before the
/// offset under `--fasthenry-compat`, with a warning on its own line;
/// natively it is an error, and two empty fields are an error in both
/// modes (issue #146).
#[test]
fn empty_node_coordinate_is_zero_in_compat_only() {
    let deck = |node: &str| {
        format!(
            "\
.units m
G1 x1=0 y1=0 z1=0 x2=16 y2=0 z2=0 x3=16 y3=8 z3=0
+ thick=0.5 seg1=8 seg2=4 sigma=1e6 relx=2
+ {node}
+ N2 (12, 4, 0)
.external N1 N2
.freq fmin=1 fmax=1 ndec=1
.end
"
        )
    };
    let compat = |text: &str| parse_with_options_reporting(&format!("title\n{text}"), COMPAT);
    let (expected, none) = compat(&deck("N1 (0, 2, 0)")).unwrap();
    assert!(none.is_empty(), "{none:?}");
    for (node, axis) in [
        ("N1 (, 2, 0)", 'x'),
        ("N1 (-2, , 0)", 'y'),
        ("N1 (,2,0)", 'x'),
        ("N1 (-2,2,)", 'z'),
    ] {
        let (got, warnings) = compat(&deck(node)).unwrap_or_else(|e| panic!("{node}: {e}"));
        assert_eq!(got, expected, "{node}");
        assert_eq!(warnings.len(), 1, "{node}: {warnings:?}");
        assert_eq!(warnings[0].line, 5, "{node}: the node's own physical line");
        assert!(
            warnings[0]
                .message
                .contains(&format!("empty {axis} coordinate, read as 0")),
            "{node}: {}",
            warnings[0]
        );
    }
    let error = parse(&deck("N1 (, 2, 0)")).unwrap_err();
    assert_eq!(error.line, 2);
    assert!(error.message.contains("empty coordinate field"), "{error}");
    assert!(error.message.contains("--fasthenry-compat"), "{error}");
    for node in ["N1 (, , 0)", "N1 (,,)", "N1 (, 2)"] {
        let error = compat(&deck(node)).unwrap_err();
        assert!(
            error.message.contains("at most one empty field"),
            "{node}: {error}"
        );
    }
    // Clause value lists are unchanged: only node references keep an
    // empty field.
    assert!(parse(&deck("N1 (-2 2 0)\n+ hole point (3,, 3, 0)")).is_ok());
}

/// `parse` / `parse_with_options` keep their signatures and return the
/// same deck the reporting entry points do; a deck without a disjoint
/// clause reports nothing.
#[test]
fn reporting_entry_points_match_the_plain_ones() {
    let text = footprint_deck("+ hole rect (20, 1, 0, 30, 2, 0)");
    let plain: Result<Deck, ParseError> = parse(&text);
    let with: Result<Deck, ParseError> = parse_with_options(&text, ParseOptions::default());
    let (deck, warnings) = parse_with_options_reporting(&text, ParseOptions::default()).unwrap();
    assert_eq!(plain.unwrap(), deck);
    assert_eq!(with.unwrap(), deck);
    assert_eq!(warnings.len(), 1);
    // fasthenry_compat shifts nothing: line numbers are physical.
    let compat = format!("a title line\n{text}");
    let (_, warnings) = parse_with_options_reporting(
        &compat,
        ParseOptions {
            fasthenry_compat: true,
        },
    )
    .unwrap();
    assert_eq!(warnings[0].line, 6);
    let (_, warnings) = parse_warned(&footprint_deck(""));
    assert!(warnings.is_empty());
}

/// Compat mode: parse and report, panicking on a parse error.
fn parse_compat_warned(text: &str) -> (Deck, Vec<ParseWarning>) {
    parse_with_options_reporting(
        text,
        ParseOptions {
            fasthenry_compat: true,
        },
    )
    .unwrap_or_else(|error| panic!("{error}"))
}

/// Issue #142: under compat, a segment with no conductivity anywhere is
/// copper at 5.8e7 S/m *physical*, whatever the deck unit, with one
/// warning on its own line.
#[test]
fn compat_defaults_a_segment_to_copper_independent_of_units() {
    for unit in ["m", "mm", "mils"] {
        let text = format!("title\n{}", conductivity_deck(unit, "", ""));
        let (deck, warnings) = parse_compat_warned(&text);
        assert_eq!(
            deck.geometry.segment(0).unwrap().sigma,
            COPPER_SIGMA,
            "{unit}"
        );
        assert_eq!(warnings.len(), 1, "{unit}: {warnings:?}");
        assert_eq!(warnings[0].line, 6, "{unit}");
        assert_eq!(
            warnings[0].message,
            "segment 'e1' has no conductivity; using copper (5.8e7 S/m, FastHenry default)"
        );
    }
}

/// An explicit conductivity, on the line or in `.default`, still wins
/// under compat, stays per deck unit, and raises no warning.
#[test]
fn compat_copper_default_yields_to_any_given_conductivity() {
    for (default_fields, segment_fields) in [("sigma=5.8e4", ""), ("rho=0.5", ""), ("", "sigma=2")]
    {
        let text = format!(
            "title\n{}",
            conductivity_deck("mm", default_fields, segment_fields)
        );
        let (deck, warnings) = parse_compat_warned(&text);
        let plain = parse_ok(&conductivity_deck("mm", default_fields, segment_fields));
        assert_eq!(
            deck.geometry, plain.geometry,
            "{default_fields}{segment_fields}"
        );
        assert!(warnings.is_empty(), "{warnings:?}");
    }
    // sigma=5.8e7 under mm is 1000x copper, not copper.
    let (deck, _) = parse_compat_warned(&format!(
        "title\n{}",
        conductivity_deck("mm", "", "sigma=5.8e7")
    ));
    assert_eq!(deck.geometry.segment(0).unwrap().sigma, 5.8e10);
}

/// Without compat, a missing conductivity is still a line-numbered
/// error, for a segment and for both plane grammars.
#[test]
fn native_mode_still_rejects_a_missing_conductivity() {
    let error = parse(&conductivity_deck("mm", "", "")).unwrap_err();
    assert_eq!(error.line, 5);
    assert!(error.message.contains("has no conductivity"), "{error}");
    for statement in [
        "Gp x1=0 y1=0 z1=0 x2=10 y2=0 z2=0 x3=10 y3=6 z3=0 thick=0.04 seg1=5 seg2=3",
        "Gp 0 0 0 10 6 0 0.04 nx=5 ny=3",
    ] {
        let text = plane_deck(statement, "").replace(".default sigma=5.8e4", "");
        let text = text.replace("Ev Nt Nb w=0.2 h=0.2", "Ev Nt Nb w=0.2 h=0.2 sigma=5.8e4");
        let error = parse(&text).unwrap_err();
        assert_eq!(error.line, 3, "{statement}");
        assert!(error
            .message
            .contains("ground plane 'Gp' has no conductivity"));
    }
}

/// Under compat, a plane of either grammar with no conductivity is
/// copper, with one warning on the statement's line — ahead of the
/// clause warnings of a corner-point statement — and `.default`
/// still applies to planes.
#[test]
fn compat_defaults_a_ground_plane_to_copper() {
    for statement in [
        "Gp x1=0 y1=0 z1=0 x2=10 y2=0 z2=0 x3=10 y3=6 z3=0 thick=0.04 seg1=5 seg2=3\n+ hole point (50, 3, 0)",
        "Gp 0 0 0 10 6 0 0.04 nx=5 ny=3",
    ] {
        let native = plane_deck(statement, "")
            .replace(".default sigma=5.8e4", "")
            .replace("Ev Nt Nb w=0.2 h=0.2", "Ev Nt Nb w=0.2 h=0.2 sigma=5.8e4");
        let (deck, warnings) = parse_compat_warned(&format!("title\n{native}"));
        assert_eq!(deck.geometry.segment(0).unwrap().sigma, COPPER_SIGMA, "{statement}");
        assert_eq!(warnings[0].line, 4, "{statement}: {warnings:?}");
        assert_eq!(
            warnings[0].message,
            "ground plane 'Gp' has no conductivity; using copper (5.8e7 S/m, FastHenry default)"
        );
        if statement.contains("hole") {
            assert_eq!(warnings.len(), 2, "{warnings:?}");
            assert_eq!(warnings[1].line, 5);
        } else {
            assert_eq!(warnings.len(), 1, "{warnings:?}");
        }
        // `.default` still reaches the plane, and silences the warning.
        let (deck, warnings) = parse_compat_warned(&format!("title\n{}", plane_deck(statement, "")));
        assert_eq!(deck.geometry.segment(0).unwrap().sigma, 5.8e7, "{statement}");
        assert!(
            warnings.iter().all(|warning| !warning.message.contains("copper")),
            "{warnings:?}"
        );
    }
}

/// Compat mode, reporting (issue #144's tests).
fn units_compat(text: &str) -> Result<(Deck, Vec<ParseWarning>), ParseError> {
    parse_with_options_reporting(text, COMPAT)
}

/// A titled compat deck: a 10-unit bar under `.units {unit}`.
fn units_deck(unit: &str) -> String {
    format!("title\n{}", conductivity_deck(unit, "sigma=1", ""))
}

/// Issue #144: under compat the long spellings FastHenry reads
/// correctly are accepted, at the documented unit's factor, each with a
/// warning on the `.units` line naming the documented spelling; case
/// is ignored.
#[test]
fn compat_units_accepts_long_spellings_with_a_warning() {
    for (spelling, documented) in [
        ("meter", "m"),
        ("Meters", "m"),
        ("metre", "m"),
        ("METRES", "m"),
        ("kilometer", "km"),
        ("kilometres", "km"),
        ("inch", "in"),
        ("Inches", "in"),
    ] {
        let (deck, warnings) =
            units_compat(&units_deck(spelling)).unwrap_or_else(|error| panic!("{error}"));
        let (expected, none) = units_compat(&units_deck(documented)).unwrap();
        assert!(none.is_empty(), "{documented}: {none:?}");
        assert_eq!(deck.geometry, expected.geometry, "{spelling}");
        assert_eq!(warnings.len(), 1, "{spelling}: {warnings:?}");
        assert_eq!(warnings[0].line, 2, "{spelling}");
        assert!(
            warnings[0]
                .message
                .contains(&format!("reading it as '{documented}'")),
            "{spelling}: {}",
            warnings[0].message
        );
    }
    // The documented seven (and `mil`) warn about nothing.
    for unit in ["km", "m", "cm", "mm", "um", "in", "mils", "mil", "MM"] {
        let (_, warnings) = units_compat(&units_deck(unit)).unwrap();
        assert!(warnings.is_empty(), "{unit}: {warnings:?}");
    }
    let (deck, _) = units_compat(&units_deck("inches")).unwrap();
    let segment = deck.geometry.segment(0).unwrap();
    assert!((segment.length() - 0.254).abs() < 1e-15);
}

/// Spellings FastHenry silently misreads are errors naming the
/// misreading and the documented spelling, not reproduced.
#[test]
fn compat_units_rejects_spellings_fasthenry_misreads() {
    for (spelling, reads, documented) in [
        ("millimeter", "mils", "mm"),
        ("Millimeters", "mils", "mm"),
        ("millimetre", "mils", "mm"),
        ("milli", "mils", "mm"),
        ("micron", "metres", "um"),
        ("microns", "metres", "um"),
        ("micrometer", "metres", "um"),
        ("micrometres", "metres", "um"),
    ] {
        let error = units_compat(&units_deck(spelling)).expect_err(spelling);
        assert_eq!(error.line, 2, "{spelling}");
        assert!(
            error
                .message
                .contains(&format!("FastHenry misreads it as {reads}")),
            "{spelling}: {error}"
        );
        assert!(
            error.message.contains(&format!("'.units {documented}'")),
            "{spelling}: {error}"
        );
    }
    // Anything else stays the native unknown-unit error.
    for spelling in ["centimeter", "nm", "ft", "c", "u", "i"] {
        let error = units_compat(&units_deck(spelling)).expect_err(spelling);
        assert!(
            error.message.contains("unknown length unit"),
            "{spelling}: {error}"
        );
    }
}

/// Under compat a deck with no `.units` is in metres, with one warning
/// on the first line that needs a unit.
#[test]
fn compat_missing_units_is_metres_with_a_warning() {
    let with = units_deck("m");
    let without = with.replacen(".units m\n", "", 1);
    let (deck, warnings) = units_compat(&without).unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(deck.geometry, units_compat(&with).unwrap().0.geometry);
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert_eq!(warnings[0].line, 2);
    assert!(warnings[0].message.contains("metres"), "{warnings:?}");
}

/// Under compat each `.units` applies from its own line onward: values
/// already read — nodes, `.default` fields, segments — keep the unit
/// they were written in, and later lines take the new one.
#[test]
fn compat_repeated_units_apply_forward() {
    let text = "\
title
.units mm
.default z=0 w=1 h=1 sigma=5.8e4
n1 x=0 y=0
.units m
n2 x=0.01 y=0
e1 n1 n2
e2 n1 n2 sigma=5.8e7 w=1e-3 h=1e-3
.units cm
n3 x=2 y=0
e3 n2 n3
.external n1 n3
.freq fmin=1 fmax=1 ndec=1
.end
";
    let (deck, warnings) = units_compat(text).unwrap_or_else(|error| panic!("{error}"));
    assert!(warnings.is_empty(), "{warnings:?}");
    let e1 = deck.geometry.segment(0).unwrap();
    // n2 at 0.01 m, w/h and sigma from the mm-era `.default`: 1 mm and
    // 5.8e4 S/mm = 5.8e7 S/m, not re-scaled by the later `.units m`.
    assert!((e1.length() - 0.01).abs() < 1e-15);
    assert!((e1.width - 1e-3).abs() < 1e-18);
    assert!((e1.sigma - 5.8e7).abs() < 1e-3);
    // An explicit sigma after `.units m` is per metre.
    let e2 = deck.geometry.segment(1).unwrap();
    assert!((e2.sigma - 5.8e7).abs() < 1e-3);
    // n3 at 2 cm.
    let e3 = deck.geometry.segment(2).unwrap();
    assert!((e3.length() - 0.01).abs() < 1e-15);

    // Native mode is unchanged: a second `.units`, a missing `.units`
    // and a long spelling are each still an error.
    let error = parse(text.replacen("title\n", "", 1).as_str()).unwrap_err();
    assert_eq!(error.line, 4);
    assert!(error.message.contains("duplicate .units"), "{error}");
    let native = conductivity_deck("m", "sigma=1", "");
    let error = parse(&native.replacen(".units m\n", "", 1)).unwrap_err();
    assert!(error.message.contains("before .units"), "{error}");
    let error = parse(&native.replacen(".units m", ".units meters", 1)).unwrap_err();
    assert!(error.message.contains("unknown length unit"), "{error}");
}
