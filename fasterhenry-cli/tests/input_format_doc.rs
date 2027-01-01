//! `docs/input-format.md` documents the JSON problem document. Every
//! complete example in it is extracted from the Markdown and parsed as a
//! [`Problem`], so the document cannot drift away from the schema it
//! describes.
//!
//! The convention the extraction relies on: a ```` ```json ```` fence in that
//! file is always a *complete* problem document. Field fragments are written
//! inline, in tables, never as a fenced `json` block.

use std::path::PathBuf;

use fasterhenry_cli::{run, Problem};

fn document() -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../docs/input-format.md");
    std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("cannot read {}: {error}", path.display()))
}

/// Every ```` ```json ```` fenced block in `text`, in order of appearance.
fn json_blocks(text: &str) -> Vec<String> {
    let mut blocks = Vec::new();
    let mut lines = text.lines();
    while let Some(line) = lines.next() {
        if line.trim_end() != "```json" {
            continue;
        }
        let mut block = String::new();
        loop {
            let line = lines
                .next()
                .expect("a ```json fence in docs/input-format.md is never closed");
            if line.trim_end() == "```" {
                break;
            }
            block.push_str(line);
            block.push('\n');
        }
        blocks.push(block);
    }
    blocks
}

/// The count both tests below assert against, so that a dropped fence or a
/// renamed heading fails loudly here instead of letting either test pass
/// vacuously over zero blocks.
const EXPECTED_BLOCKS: usize = 3;

#[test]
fn the_document_still_contains_its_examples() {
    let blocks = json_blocks(&document());
    assert_eq!(
        blocks.len(),
        EXPECTED_BLOCKS,
        "docs/input-format.md must contain exactly {EXPECTED_BLOCKS} ```json example \
         documents (found {}); update EXPECTED_BLOCKS deliberately when adding one, and \
         keep field fragments out of ```json fences",
        blocks.len()
    );
    for (index, block) in blocks.iter().enumerate() {
        assert!(
            !block.trim().is_empty(),
            "example {index} in docs/input-format.md is empty"
        );
    }
}

#[test]
fn every_documented_example_parses_as_a_problem() {
    let blocks = json_blocks(&document());
    assert_eq!(blocks.len(), EXPECTED_BLOCKS, "see the companion test");

    for (index, block) in blocks.iter().enumerate() {
        let problem: Problem = serde_json::from_str(block).unwrap_or_else(|error| {
            panic!("example {index} in docs/input-format.md does not parse: {error}\n{block}")
        });

        // A document that parses but cannot be solved would still be a
        // broken example, so drive the whole pipeline over it.
        let result = run(&problem, None).unwrap_or_else(|error| {
            panic!("example {index} in docs/input-format.md does not solve: {error}")
        });
        assert_eq!(
            result.frequencies_hz, problem.frequencies_hz,
            "example {index} swept the wrong frequencies"
        );
        assert_eq!(
            result.impedance_ohm.len(),
            problem.frequencies_hz.len(),
            "example {index} returned the wrong number of impedance matrices"
        );
        for matrix in &result.impedance_ohm {
            assert_eq!(
                matrix.nrows(),
                problem.ports.len(),
                "example {index} returned a matrix that does not match its port count"
            );
        }
    }
}

/// The document states that the first example is the minimal one: the
/// smallest document that still solves. Pin the two claims that makes — one
/// segment, one port — so the prose and the example cannot disagree.
#[test]
fn the_first_example_is_the_minimal_one() {
    let blocks = json_blocks(&document());
    let minimal: Problem = serde_json::from_str(&blocks[0]).expect("the minimal example parses");
    assert_eq!(minimal.geometry.segment_count(), 1);
    assert_eq!(minimal.ports.len(), 1);
    assert!(
        minimal.coupling.is_trivial(),
        "the minimal example sets no coupling"
    );
}

/// The document's claim about the strictness boundary: unknown keys are
/// rejected everywhere in a problem document — at the top level, in
/// `geometry`, in each node and segment, in each port, in `coupling`, in
/// every `discretization` payload, and in `conductivity` and each of its
/// assignment objects. The plane-specific cases are covered in `planes.rs`.
///
/// Every member of that boundary is load-bearing prose, so pin every member,
/// not a sample of it. An earlier revision of this test pinned only the
/// top-level rejection and the payload acceptance, and the one unpinned claim
/// was the wrong one: the document had `ports` on the strict side, while
/// `Port` carried no `deny_unknown_fields`. The two lenient levels became
/// strict in #365; the table-driven sweep keeps every level pinned so the
/// next edit to that sentence cannot drift the same way.
#[test]
fn the_documented_strictness_boundary_holds() {
    let minimal = json_blocks(&document()).swap_remove(0);

    // `insertion` is spliced in immediately before the *unique* occurrence of
    // `anchor` in the minimal example, placing an unknown key at `level`.
    // `rejected` is what docs/input-format.md promises happens then.
    let cases = [
        ("the top level", "\"ports\":", "\"typo\": true, ", true),
        ("geometry", "\"nodes\":", "\"typo\": true, ", true),
        ("a node", "\"x\": 0.0,", "\"typo\": true, ", true),
        ("a segment", "\"a\": 0,", "\"typo\": true, ", true),
        ("a port", "\"positive\": 0,", "\"typo\": true, ", true),
        (
            "coupling",
            "\"frequencies_hz\":",
            "\"coupling\": { \"typo\": true }, ",
            true,
        ),
        (
            "a discretization payload",
            "\"nw\": 3,",
            "\"typo\": 1, ",
            true,
        ),
        (
            "conductivity",
            "\"frequencies_hz\":",
            "\"conductivity\": { \"typo\": true }, ",
            true,
        ),
        (
            "a conductivity assignment",
            "\"frequencies_hz\":",
            "\"conductivity\": { \"temperature_k\": 293.15, \"reference_temperature_k\": 293.15, \
             \"segments\": [{ \"material\": \"cu\", \"typo\": 1 }] }, ",
            true,
        ),
    ];

    for (level, anchor, insertion, rejected) in cases {
        assert_eq!(
            minimal.matches(anchor).count(),
            1,
            "the minimal example must contain `{anchor}` exactly once, so the \
             insertion for {level} lands where this case intends"
        );
        let mutated = minimal.replace(anchor, &format!("{insertion}{anchor}"));

        match (rejected, serde_json::from_str::<Problem>(&mutated)) {
            (true, Err(error)) => assert!(
                error.to_string().contains("typo"),
                "an unknown key in {level} is rejected, but not by name: {error}"
            ),
            (true, Ok(_)) => panic!(
                "docs/input-format.md says an unknown key in {level} is rejected, \
                 but this parsed:\n{mutated}"
            ),
            (false, Ok(_)) => {}
            (false, Err(error)) => panic!(
                "docs/input-format.md says an unknown key in {level} is accepted \
                 and ignored, but it was rejected: {error}"
            ),
        }
    }
}

/// The `ports` section spells out what the strictness costs a reader: a
/// misspelled optional `name` is an error naming `nmae` instead of silently
/// leaving the port unnamed, and a misspelled *required* key is reported as
/// the typo written — ``unknown field `positiv` `` — not as the key that is
/// now missing, and at the typo's own position rather than the end of the
/// object. Both are concrete claims about observable behaviour, so pin both.
#[test]
fn the_documented_port_typo_consequences_hold() {
    let minimal = json_blocks(&document()).swap_remove(0);

    let misspelled_name =
        minimal.replace("\"positive\": 0,", "\"nmae\": \"sense\", \"positive\": 0,");
    let error = serde_json::from_str::<Problem>(&misspelled_name)
        .expect_err("a misspelled optional port key is rejected, as documented");
    assert!(
        error.to_string().contains("unknown field `nmae`"),
        "a misspelled `name` must be reported as the typo written, not leave \
         the port silently unnamed: {error}"
    );

    let misspelled_required = minimal.replace("\"positive\": 0,", "\"positiv\": 0,");
    assert_ne!(
        misspelled_required, minimal,
        "the replacement must actually apply"
    );
    let error = serde_json::from_str::<Problem>(&misspelled_required)
        .expect_err("a misspelled required port key is still caught");
    assert!(
        error.to_string().contains("unknown field `positiv`"),
        "a misspelled required port key is reported as the typo written, not \
         as the key now missing: {error}"
    );
}

/// The scheme table's rows from the document's `discretization` section,
/// as `(key, payload)` pairs with each payload spelled exactly as the
/// table spells it. Payloads are inline code in a table, never fenced
/// example documents (see the module documentation), so the two
/// discretization tests below share this scan.
fn documented_scheme_rows() -> Vec<(String, String)> {
    let text = document();
    let table = text
        .split("## `discretization`")
        .nth(1)
        .expect("the document still has a `discretization` section");

    let mut rows = Vec::new();
    for line in table.lines() {
        // Only the scheme table's rows: `| `key` | `{payload}` | prose |`.
        let cells: Vec<&str> = line.split('|').map(str::trim).collect();
        if cells.len() < 4 {
            continue;
        }
        let (Some(key), Some(payload)) = (
            cells[1].strip_prefix('`').and_then(|c| c.strip_suffix('`')),
            cells[2].strip_prefix('`').and_then(|c| c.strip_suffix('`')),
        ) else {
            continue;
        };
        if !payload.starts_with('{') && !payload.starts_with('[') {
            continue;
        }
        rows.push((key.to_owned(), payload.to_owned()));
    }
    rows
}

/// The document's discretization table gives, for each of the five schemes,
/// the JSON key and an example payload in inline code. Rebuild the tagged
/// object from each row and parse it, so the table's spellings are checked
/// against the enum rather than merely transcribed from its serde
/// attributes.
#[test]
fn the_documented_discretization_spellings_all_parse() {
    use fasterhenry::solve::Discretization;

    let mut parsed = Vec::new();
    for (key, payload) in documented_scheme_rows() {
        let tagged = format!("{{ {key:?}: {payload} }}");
        let discretization: Discretization =
            serde_json::from_str(&tagged).unwrap_or_else(|error| {
                panic!("documented `{key}` payload does not parse: {error}\n{tagged}")
            });
        parsed.push((key, discretization));
    }

    let keys: Vec<&str> = parsed.iter().map(|(key, _)| key.as_str()).collect();
    assert_eq!(
        keys,
        [
            "uniform",
            "per_segment",
            "graded",
            "skin_depth",
            "per_segment_graded"
        ],
        "docs/input-format.md must document every discretization scheme, in enum order"
    );

    // Each row produced the variant its key names, so no two rows document
    // the same scheme under different spellings.
    for (key, discretization) in &parsed {
        let variant = match discretization {
            Discretization::Uniform(_) => "uniform",
            Discretization::PerSegment(_) => "per_segment",
            Discretization::Graded(_) => "graded",
            Discretization::SkinDepth(_) => "skin_depth",
            Discretization::PerSegmentGraded(_) => "per_segment_graded",
            _ => panic!("a new discretization scheme exists and is undocumented"),
        };
        assert_eq!(key, variant, "documented key `{key}` parsed as `{variant}`");
    }
}

/// The strictness boundary test above reaches a `discretization` payload
/// only through the minimal example, whose scheme is `uniform`: of the five
/// payload types only `Subdivision` had its unknown-key rejection pinned,
/// and only through the `uniform` spelling — the `Vec` element path
/// `per_segment` takes, and the whole of `Grading`, `SkinDepthGrading` and
/// `AxisGrading`, were unpinned, and those are the types that carry every
/// grading parameter the document's strictness sentence is about. A dropped
/// `deny_unknown_fields` there meant a misspelled `ratio` or
/// `target_skin_depths` silently changed the solved grid with every
/// committed test green. Probe all five schemes from the document's own
/// table — a typo inside each payload, inside an *element* for the two
/// array schemes, must be an error naming the typo — so a scheme added to
/// the table without the attribute fails here too.
#[test]
fn the_documented_discretization_payloads_all_reject_unknown_keys() {
    use fasterhenry::solve::Discretization;

    let rows = documented_scheme_rows();
    let keys: Vec<&str> = rows.iter().map(|(key, _)| key.as_str()).collect();
    assert_eq!(
        keys,
        [
            "uniform",
            "per_segment",
            "graded",
            "skin_depth",
            "per_segment_graded"
        ],
        "the scheme table must still list the five schemes whose payloads \
         this test probes; a renamed or emptied table must fail here rather \
         than let the test pass vacuously over zero payloads"
    );

    for (key, payload) in rows {
        // Splice the typo in after the payload's first `{`: inside the
        // payload object for the `{…}` schemes, and inside the first
        // element for the `[{…}]` ones — the element path `per_segment`
        // and `per_segment_graded` actually parse through.
        let typo = payload.replacen('{', "{\"typo\": 1,", 1);
        assert_ne!(
            typo, payload,
            "the documented `{key}` payload must contain an object to typo"
        );
        let tagged = format!("{{ {key:?}: {typo} }}");

        let error = match serde_json::from_str::<Discretization>(&tagged) {
            Ok(_) => panic!(
                "docs/input-format.md says an unknown key in a `{key}` \
                 payload is rejected, but this parsed:\n{tagged}"
            ),
            Err(error) => error,
        };
        assert!(
            error.to_string().contains("typo"),
            "an unknown key in a `{key}` payload is rejected, but not by \
             name: {error}"
        );
    }
}

/// The `conductivity` section shows one worked fragment in a bare fence (a
/// fragment, so not one of the complete documents the tests above parse) and
/// spells the materials as inline code in its assignment table. Parse both
/// against the types they document: the fragment as a `Conductivity`, and
/// every spelled material as a `Material`, so neither can drift from the
/// schema.
#[test]
fn the_documented_conductivity_fragment_and_materials_parse() {
    use fasterhenry_cli::materials::{Assignment, Conductivity, Material};

    let text = document();
    let section = text
        .split("## `conductivity`")
        .nth(1)
        .expect("the document still has a `conductivity` section");

    let mut lines = section.lines().skip_while(|line| line.trim() != "```");
    lines.next();
    let fragment: Vec<&str> = lines.take_while(|line| line.trim() != "```").collect();
    assert!(
        !fragment.is_empty(),
        "the conductivity section's fence is empty"
    );
    let fragment = fragment.join("\n");
    let fragment = fragment
        .trim()
        .trim_end_matches(',')
        .replacen("\"conductivity\": {", "{", 1);
    let model: Conductivity = serde_json::from_str(&fragment).unwrap_or_else(|error| {
        panic!("the documented conductivity fragment does not parse: {error}\n{fragment}")
    });
    assert_eq!(model.temperature_k, 358.15);
    assert_eq!(model.reference_temperature_k, 293.15);
    assert!(model.size_effects);
    assert!(
        matches!(
            model.segments.as_slice(),
            [Some(Assignment {
                material: Material::Cu,
                alpha_per_k: Some(alpha)
            })] if *alpha == 0.003947
        ),
        "{model:?}"
    );

    let row = section
        .lines()
        .find(|line| line.starts_with("| `material` |"))
        .expect("the assignment table still has a `material` row");
    let cell = row.split('|').nth(2).expect("the row has a type cell");
    let spelled: Vec<&str> = cell.split('`').skip(1).step_by(2).collect();
    assert_eq!(
        spelled,
        ["cu", "ru", "co", "al", "w"],
        "the documented materials, in order"
    );
    for material in spelled {
        serde_json::from_str::<Material>(&format!("\"{material}\"")).unwrap_or_else(|error| {
            panic!("documented material `{material}` does not parse: {error}")
        });
    }
}
