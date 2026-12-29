//! The FastHenry corner-point ground-plane grammar: the `G`-statement
//! scanner, its clause and refinement geometry helpers, and the builder
//! that turns one statement into a [`PlaneSpec`]. Private to
//! [`mod@crate::inp`]; [`parse_plane_statement`] is the only entry point.

use fasterhenry::plane::{contact_slack, ContactRegion, Equipotential, GroundPlane, Hole};

use super::{
    copper_warning, err, parse_count, parse_number, parse_value, Defaults, ParseError,
    ParseWarning, PlaneSpec, COPPER_SIGMA,
};
#[allow(unused_imports)]
use super::{parse, ParseOptions};

/// One item in the body of a FastHenry-form `G` ground-plane statement.
#[derive(Clone, Debug)]
enum PlaneItem {
    /// `<key>=<value>`, the key lowercased.
    Field(String, String),
    /// `N<name> (x, y, z)`: an in-plane node declaration.
    Node(String, Vec<String>),
    /// `hole <shape> (…)` or `contact <shape> (…)`, both lowercased — with
    /// the node name the `contact equiv_rect` / `contact connection` forms
    /// carry between the shape word and the value list (case-sensitive,
    /// like every other node name; `None` when the clause has none).
    Clause {
        kind: String,
        shape: String,
        name: Option<String>,
        values: Vec<String>,
    },
}

fn skip_space(chars: &[char], at: &mut usize) {
    while chars.get(*at).is_some_and(|c| c.is_whitespace()) {
        *at += 1;
    }
}

/// A bare word: everything up to whitespace or one of `= ( ) ,`.
fn read_word(chars: &[char], at: &mut usize) -> String {
    let start = *at;
    while chars
        .get(*at)
        .is_some_and(|c| !c.is_whitespace() && !matches!(c, '=' | '(' | ')' | ','))
    {
        *at += 1;
    }
    chars[start..*at].iter().collect()
}

/// A parenthesised value list, separated by commas and/or whitespace.
///
/// With `keep_empty`, a comma-delimited field holding nothing — `(,1,2)`,
/// `(1,,2)` or `(1,2,)` — is kept as an empty string rather than skipped,
/// so the caller can say what it means (issue #146: an in-plane node
/// reference's empty coordinate). Without it, such a field is skipped, as
/// it always has been.
fn read_list(
    chars: &[char],
    at: &mut usize,
    what: &str,
    line: usize,
    keep_empty: bool,
) -> Result<Vec<String>, ParseError> {
    skip_space(chars, at);
    if chars.get(*at) != Some(&'(') {
        return Err(err(
            line,
            format!("{what} needs a parenthesised value list, as in '(x, y, z)'"),
        ));
    }
    *at += 1;
    let mut values = Vec::new();
    // Whether the current comma-delimited field has no value yet, and
    // whether any comma has been seen (a bare `()` has no empty field).
    let mut field_empty = true;
    let mut saw_comma = false;
    loop {
        skip_space(chars, at);
        match chars.get(*at) {
            None => return Err(err(line, format!("{what} has an unterminated '('"))),
            Some(&')') => {
                *at += 1;
                if keep_empty && saw_comma && field_empty {
                    values.push(String::new());
                }
                return Ok(values);
            }
            Some(&',') => {
                *at += 1;
                if keep_empty && field_empty {
                    values.push(String::new());
                }
                field_empty = true;
                saw_comma = true;
            }
            Some(&other) => {
                let word = read_word(chars, at);
                if word.is_empty() {
                    return Err(err(
                        line,
                        format!("{what}: unexpected '{other}' inside (…)"),
                    ));
                }
                values.push(word);
                field_empty = false;
            }
        }
    }
}

/// Splits the body of a FastHenry-form `G` statement into its items.
///
/// Deliberately tolerant of the layouts the documented format allows:
/// whitespace around `=`, and value lists in parentheses separated by
/// commas, whitespace, or both. Continuation (`+`) lines have already been
/// folded into one token list by [`parse`], so the whole statement arrives
/// here as one string carrying one line number (used for errors); each item
/// is returned with the character offset in `body` it starts at, which
/// [`parse_plane_statement`] maps back onto the item's physical line.
fn scan_plane_items(body: &str, line: usize) -> Result<Vec<(usize, PlaneItem)>, ParseError> {
    let chars: Vec<char> = body.chars().collect();
    let mut at = 0usize;
    let mut items = Vec::new();
    loop {
        skip_space(&chars, &mut at);
        let start = at;
        let Some(&here) = chars.get(at) else {
            return Ok(items);
        };
        let word = read_word(&chars, &mut at);
        if word.is_empty() {
            return Err(err(
                line,
                format!("unexpected '{here}' in ground-plane statement"),
            ));
        }
        if word.eq_ignore_ascii_case("hole") || word.eq_ignore_ascii_case("contact") {
            skip_space(&chars, &mut at);
            let shape = read_word(&chars, &mut at);
            if shape.is_empty() {
                return Err(err(
                    line,
                    format!(
                        "'{word}' needs a shape name, as in '{} rect (…)'",
                        word.to_ascii_lowercase()
                    ),
                ));
            }
            let what = format!(
                "'{} {}'",
                word.to_ascii_lowercase(),
                shape.to_ascii_lowercase()
            );
            // A node name may stand between the shape word and the value
            // list (`contact equiv_rect N<name> (…)`). It is read for every
            // clause and rejected by the ones that take none, so a stray
            // name is named in the error rather than reported as a missing
            // value list.
            skip_space(&chars, &mut at);
            let name = match chars.get(at) {
                Some(&'(') => None,
                _ => {
                    let name = read_word(&chars, &mut at);
                    (!name.is_empty()).then_some(name)
                }
            };
            let values = read_list(&chars, &mut at, &what, line, false)?;
            items.push((
                start,
                PlaneItem::Clause {
                    kind: word.to_ascii_lowercase(),
                    shape: shape.to_ascii_lowercase(),
                    name,
                    values,
                },
            ));
            continue;
        }
        let mut probe = at;
        skip_space(&chars, &mut probe);
        match chars.get(probe) {
            Some(&'=') => {
                at = probe + 1;
                skip_space(&chars, &mut at);
                let value = read_word(&chars, &mut at);
                if value.is_empty() {
                    return Err(err(line, format!("'{word}=' has no value")));
                }
                items.push((start, PlaneItem::Field(word.to_ascii_lowercase(), value)));
            }
            Some(&'(') => {
                at = probe;
                let what = format!("in-plane node '{word}'");
                let values = read_list(&chars, &mut at, &what, line, true)?;
                items.push((start, PlaneItem::Node(word, values)));
            }
            _ => {
                return Err(err(
                    line,
                    format!(
                        "'{word}' is not a ground-plane parameter (expected <field>=<value>, 'N<name> (x, y, z)', 'hole <shape> (…)' or 'contact <shape> (…)')"
                    ),
                ));
            }
        }
    }
}

/// An in-plane node declared inside a `G` statement: its name, its position
/// (m), and — for a node a `contact equiv_rect` / `contact connection`
/// clause declared — the index of the [`GroundPlane::equipotentials`] entry
/// it names, which is what it attaches to instead of the nearest cell.
type PlaneNode = (String, [f64; 3], Option<usize>);

/// The `(x, y, z)` of a clause or node value list.
fn triple(values: &[String], what: &str, unit: f64, line: usize) -> Result<[f64; 3], ParseError> {
    if values.len() != 3 {
        return Err(err(
            line,
            format!("{what} takes 3 values (x, y, z), got {}", values.len()),
        ));
    }
    Ok([
        parse_number(&values[0], line)? * unit,
        parse_number(&values[1], line)? * unit,
        parse_number(&values[2], line)? * unit,
    ])
}

/// Whether `shape` names one of the seven documented **user-defined** hole
/// generators, `user1` … `user7` — rejected permanently and by name rather
/// than through the generic "unknown hole shape" arm, because they are not
/// an unimplemented shape but a shape the deck cannot state at all. See the
/// [module documentation](self) and `docs/fasthenry-compat.md` (issue #99).
///
/// `shape` arrives lowercased from [`scan_plane_items`].
fn is_user_hole(shape: &str) -> bool {
    matches!(
        shape.strip_prefix("user"),
        Some("1" | "2" | "3" | "4" | "5" | "6" | "7")
    )
}

/// The two opposite corners of a `rect` clause: `(x1, y1, z1, x2, y2, z2)`.
fn rect_corners(
    values: &[String],
    what: &str,
    unit: f64,
    line: usize,
) -> Result<[[f64; 3]; 2], ParseError> {
    if values.len() != 6 {
        return Err(err(
            line,
            format!(
                "{what} takes 6 values (x1, y1, z1, x2, y2, z2), got {}",
                values.len()
            ),
        ));
    }
    Ok([
        triple(&values[..3], what, unit, line)?,
        triple(&values[3..], what, unit, line)?,
    ])
}

/// A `contact equiv_rect` / `contact connection` clause: the node it names
/// and the rectangle that node ties, kept raw until the plane's own
/// geometry is known (its `z` is checked against the plane's slab).
#[derive(Clone, Debug)]
struct EquivRect {
    /// Which clause declared it, quoted for error messages.
    what: String,
    /// The node name the clause carries, as written (case-sensitive).
    name: String,
    /// The rectangle's centre `(x, y, z)`, metres — global coordinates.
    centre: [f64; 3],
    /// Its full widths `(xwidth, ywidth)`, metres, in the **plane's own**
    /// coordinate system: index 0 along `p1 → p2`, index 1 along `p2 → p3`.
    /// [`PlaneFrame::plane_pair`] maps the pair onto the global axes.
    widths: [f64; 2],
}

/// The five leading values of a `contact equiv_rect` / `contact connection`
/// clause: `(x, y, z, xwidth, ywidth)` — the rectangle's centre and its full
/// widths about that centre, the same centre-and-widths spelling
/// `contact decay_rect` uses. `values` may be longer (a `connection`'s
/// trailing `ratio`); the caller checks its own arity first.
fn equiv_rect_values(
    values: &[String],
    what: &str,
    unit: f64,
    line: usize,
) -> Result<([f64; 3], [f64; 2]), ParseError> {
    let centre = triple(&values[..3], what, unit, line)?;
    let mut widths = [0.0f64; 2];
    for axis in 0..2 {
        let name = ['x', 'y'][axis];
        widths[axis] = parse_number(&values[3 + axis], line)? * unit;
        if widths[axis] <= 0.0 {
            return Err(err(
                line,
                format!(
                    "{what}: {name}width={} must be > 0 — it is the rectangle's full width about its centre, not a corner",
                    widths[axis]
                ),
            ));
        }
    }
    Ok((centre, widths))
}

/// A `contact decay_rect` clause, kept raw until the plane's own geometry
/// — and so its background cell — is known.
#[derive(Clone, Copy, Debug)]
struct DecayRect {
    /// The rectangle's centre `(x, y, z)`, metres — global coordinates.
    centre: [f64; 3],
    /// Its full widths `(xwidth, ywidth)`, metres.
    widths: [f64; 2],
    /// The largest cell wanted inside it, `(xcell, ycell)`, metres.
    cell: [f64; 2],
    /// The largest cell the outward decay may grow to, `(xmaxcell,
    /// ymaxcell)`, metres; `None` where the deck gave a negative value (no
    /// limit).
    limit: [Option<f64>; 2],
    // All three pairs above are in the **plane's own** coordinate system:
    // index 0 along `p1 → p2`, index 1 along `p2 → p3`. See
    // [`PlaneFrame::plane_pair`], which maps them onto the global axes.
}

/// The seven values of the **documented** `contact rect` form:
/// `(x, y, z, xwidth, ywidth, xcell, ycell)` — the rectangle's centre, its
/// full widths about that centre, and the largest cell wanted inside it.
/// That is exactly `contact decay_rect` without the outward limits, so it
/// *is* a [`DecayRect`] with both `maxcell`s at the "no limit" sentinel:
/// the cells outside grade by the documented law all the way back to the
/// plane's background cell. Issue #95; see the [module documentation](self).
///
/// `values` may be longer — [`decay_rect_values`] reads its own two
/// trailing limits over the top of this — so the caller checks its own
/// arity first.
///
/// Under [`ParseOptions::fasthenry_compat`] (`compat`), a `cell` at or
/// above its axis's `width` is clamped to [`COMPAT_CELL_CLAMP`] × `width`
/// instead of rejected (issue #145): the second value returned holds, per
/// axis, the cell as written wherever it was clamped, for the caller's
/// warning. A `cell` ≤ 0 is an error in both modes.
fn contact_rect_values(
    values: &[String],
    what: &str,
    unit: f64,
    compat: bool,
    line: usize,
) -> Result<(DecayRect, [Option<f64>; 2]), ParseError> {
    let (centre, widths) = equiv_rect_values(values, what, unit, line)?;
    let mut cell = [0.0f64; 2];
    let mut clamped = [None; 2];
    for axis in 0..2 {
        let name = ['x', 'y'][axis];
        cell[axis] = parse_number(&values[5 + axis], line)? * unit;
        // Both axes clamp at `>=`, so the ratio below never meets r0 = 1.
        if compat && cell[axis] > 0.0 && cell[axis] >= widths[axis] {
            clamped[axis] = Some(cell[axis]);
            cell[axis] = COMPAT_CELL_CLAMP * widths[axis];
        }
        if !(cell[axis] > 0.0 && cell[axis] < widths[axis]) {
            return Err(err(
                line,
                format!(
                    "{what}: {name}cell={} metres must be > 0 and smaller than {name}width={} — the decay ratio is 1/(1 − {name}cell/{name}width), so a cell as wide as the rectangle grades nothing",
                    cell[axis], widths[axis]
                ),
            ));
        }
    }
    Ok((
        DecayRect {
            centre,
            widths,
            cell,
            limit: [None, None],
        },
        clamped,
    ))
}

/// The fraction of its rectangle's width a `contact rect` /
/// `contact decay_rect` cell at or above that width is clamped to under
/// [`ParseOptions::fasthenry_compat`] (issue #145) — FastHenry's own
/// observed clamp, which keeps the decay ratio `1/(1 − cell/width)` finite
/// (here 100) and so grades effectively nothing outside the rectangle.
const COMPAT_CELL_CLAMP: f64 = 0.99;

/// The nine values of a `contact decay_rect` clause:
/// `(x, y, z, xwidth, ywidth, xcell, ycell, xmaxcell, ymaxcell)` — the
/// seven of the documented `contact rect` above, plus the largest cell the
/// outward decay may grow to (negative for no limit). See the
/// [module documentation](self).
fn decay_rect_values(
    values: &[String],
    what: &str,
    unit: f64,
    compat: bool,
    line: usize,
) -> Result<(DecayRect, [Option<f64>; 2]), ParseError> {
    if values.len() != 9 {
        return Err(err(
            line,
            format!(
                "{what} takes 9 values (x, y, z, xwidth, ywidth, xcell, ycell, xmaxcell, ymaxcell), got {}",
                values.len()
            ),
        ));
    }
    let (mut rect, clamped) = contact_rect_values(values, what, unit, compat, line)?;
    for axis in 0..2 {
        let name = ['x', 'y'][axis];
        let raw = parse_number(&values[7 + axis], line)?;
        rect.limit[axis] = if raw < 0.0 {
            None
        } else if raw > 0.0 {
            Some(raw * unit)
        } else {
            return Err(err(
                line,
                format!(
                    "{what}: {name}maxcell=0 is neither a cell size nor the 'no limit' sentinel; give a positive cell size, or a negative value to decay all the way to the plane's background cell"
                ),
            ));
        };
    }
    Ok((rect, clamped))
}

/// A `contact point` or `contact line` clause, kept raw until the plane's
/// own geometry — and so its background cell — is known. A point is the
/// line whose two ends coincide.
#[derive(Clone, Copy, Debug)]
struct RefineLine {
    /// The locus's two ends `(x, y, z)`, metres (equal for a point) —
    /// global coordinates.
    ends: [[f64; 3]; 2],
    /// The largest cell wanted along it, `(xcell, ycell)`, metres, in the
    /// **plane's own** coordinate system: index 0 along `p1 → p2`, index 1
    /// along `p2 → p3`. [`PlaneFrame::plane_pair`] maps the pair onto the
    /// global axes ([`PlaneFrame::refine_region`] applies it).
    cell: [f64; 2],
}

/// The values of a `contact point (x, y, z, xcell, ycell)` or `contact line
/// (x0, y0, z0, x1, y1, z1, xcell, ycell)` clause. See the [module
/// documentation](self).
fn refine_line_values(
    values: &[String],
    line_shape: bool,
    what: &str,
    unit: f64,
    line: usize,
) -> Result<RefineLine, ParseError> {
    let (count, form) = if line_shape {
        (8, "x0, y0, z0, x1, y1, z1, xcell, ycell")
    } else {
        (5, "x, y, z, xcell, ycell")
    };
    if values.len() != count {
        return Err(err(
            line,
            format!("{what} takes {count} values ({form}), got {}", values.len()),
        ));
    }
    let first = triple(&values[..3], what, unit, line)?;
    let (ends, rest) = if line_shape {
        (
            [first, triple(&values[3..6], what, unit, line)?],
            &values[6..],
        )
    } else {
        ([first, first], &values[3..])
    };
    let mut cell = [0.0f64; 2];
    for axis in 0..2 {
        cell[axis] = parse_number(&rest[axis], line)? * unit;
        // `parse_number` has already rejected a non-finite value.
        if cell[axis] <= 0.0 {
            return Err(err(
                line,
                format!(
                    "{what}: {}cell={} metres must be > 0 — it is the largest cell wanted along the {}",
                    ['x', 'y'][axis],
                    cell[axis],
                    if line_shape { "line" } else { "point" }
                ),
            ));
        }
    }
    Ok(RefineLine { ends, cell })
}

/// A `contact trace` clause parallel to x or y, kept raw until the plane's
/// own geometry is known (its ends are checked against the slab and the
/// footprint there). See the [module documentation](self).
#[derive(Clone, Copy, Debug)]
struct RefineTrace {
    /// The trace projection's two ends `(x, y, z)`, metres.
    ends: [[f64; 3]; 2],
    /// `trace_width`, metres.
    width: f64,
    /// The axis the trace runs along: 0 for x, 1 for y. Meaningless for a
    /// [`diagonal`](Self::diagonal) trace.
    along: usize,
    /// A trace not parallel to x or y, read only under
    /// `--fasthenry-compat` (issue #157): refined as its padded bounding
    /// box by [`PlaneFrame::diagonal_trace_contact`].
    diagonal: bool,
    /// `scale_factor` (dimensionless); used only by a diagonal trace.
    scale: f64,
}

impl RefineTrace {
    /// The documented expansion into `contact line`s (the public memo
    /// *Nonuniformly Discretized Reference Planes in FastHenry 3.0*, M.
    /// Kamon, 1996, section "Grouped contact utilities"): its worked
    /// example of a trace along x expands to five lines along the trace —
    /// at offsets `0` and `±w/2` across it with cells `(L, w/2)`, and at
    /// `±3w/2` with cells `(L, w)`, where `w` is `trace_width` and `L` the
    /// trace's length, so there is no refinement along it. The memo states
    /// that `scale_factor` has no effect on such a trace.
    ///
    /// The lines' *ends* are global, like the trace's own; their cell pairs
    /// are in the plane's own coordinate system, like every other
    /// `RefineLine`'s, so `axis1` (the global axis the plane's `p1 → p2`
    /// edge runs along) is needed to say which of the pair is the
    /// along-trace one. The expansion itself is symmetric in the two axes,
    /// so a rotated plane changes nothing about the mesh it asks for
    /// (issue #118).
    fn lines(&self, axis1: usize) -> [RefineLine; 5] {
        let across = 1 - self.along;
        let length = (self.ends[1][self.along] - self.ends[0][self.along]).abs();
        // Which half of a plane-coordinate pair the trace runs along.
        let along_slot = usize::from(self.along != axis1);
        let w = self.width;
        [
            (0.0, w / 2.0),
            (w / 2.0, w / 2.0),
            (-w / 2.0, w / 2.0),
            (1.5 * w, w),
            (-1.5 * w, w),
        ]
        .map(|(offset, across_cell)| {
            let mut ends = self.ends;
            for end in &mut ends {
                end[across] += offset;
            }
            let mut cell = [0.0; 2];
            cell[along_slot] = length;
            cell[1 - along_slot] = across_cell;
            RefineLine { ends, cell }
        })
    }
}

/// The values of a `contact trace (x0, y0, z0, x1, y1, z1, trace_width,
/// scale_factor)` clause. A trace not parallel to x or y is rejected here,
/// by name: see the [module documentation](self) for why.
fn refine_trace_values(
    values: &[String],
    what: &str,
    unit: f64,
    line: usize,
    compat: bool,
) -> Result<RefineTrace, ParseError> {
    if values.len() != 8 {
        return Err(err(
            line,
            format!(
                "{what} takes 8 values (x0, y0, z0, x1, y1, z1, trace_width, scale_factor), got {}",
                values.len()
            ),
        ));
    }
    let ends = [
        triple(&values[..3], what, unit, line)?,
        triple(&values[3..6], what, unit, line)?,
    ];
    let width = parse_number(&values[6], line)? * unit;
    if width <= 0.0 {
        return Err(err(
            line,
            format!("{what}: trace_width={width} metres must be > 0"),
        ));
    }
    // Dimensionless: a magnification of the cells under a diagonal trace.
    let scale = parse_number(&values[7], line)?;
    if scale <= 0.0 {
        return Err(err(
            line,
            format!(
                "{what}: scale_factor={scale} must be > 0 — it magnifies the cells under the trace"
            ),
        ));
    }
    let dx = (ends[1][0] - ends[0][0]).abs();
    let dy = (ends[1][1] - ends[0][1]).abs();
    if dx == 0.0 && dy == 0.0 {
        return Err(err(
            line,
            format!(
                "{what} has zero length, so it has no direction to refine across; use 'contact point (x, y, z, xcell, ycell)' for a point"
            ),
        ));
    }
    let mut diagonal = false;
    let along = if dy <= 1e-9 * dx {
        0
    } else if dx <= 1e-9 * dy {
        1
    } else if compat {
        diagonal = true;
        0
    } else {
        return Err(err(
            line,
            format!(
                "{what} from ({}, {}) to ({}, {}) metres is not parallel to x or y, and a diagonal 'contact trace' is not supported (natively; --fasthenry-compat approximates it by its bounding box): the public description says the cells under it are magnified by scale_factor^|tan θ| yet also that the magnification runs from 1 to scale_factor as θ goes from 90° to 45°, which disagree past 45°, and it does not say where a diagonal trace's refining lines go or what cell they ask for along the trace, so the native reader will not guess the cell size. Refine under it explicitly with 'contact line (x0, y0, z0, x1, y1, z1, xcell, ycell)' — a diagonal line refines its bounding box to the cell you choose (see docs/fasthenry-compat.md)",
                ends[0][0], ends[0][1], ends[1][0], ends[1][1]
            ),
        ));
    };
    Ok(RefineTrace {
        ends,
        width,
        along,
        diagonal,
        scale,
    })
}

/// The fewest uniform cells across `span` whose extent is no larger than
/// `cell` — `ceil(span / cell)`, except that a span that is an exact
/// multiple of `cell` must not gain a spurious extra cell from a last-bit
/// rounding of the division.
fn cells_no_coarser_than(span: f64, cell: f64) -> usize {
    let quotient = span / cell;
    let rounded = quotient.round();
    (if (quotient - rounded).abs() <= 1e-9 * rounded {
        rounded
    } else {
        quotient.ceil()
    } as usize)
        .max(1)
}

/// Parses a FastHenry-form `G` ground-plane statement — the corner-point
/// grammar — into the same [`PlaneSpec`] the extension form produces, plus
/// its in-plane node declarations. See the [module documentation](self).
///
/// Every documented parameter is either mapped onto
/// [`fasterhenry::plane::GroundPlane`] or rejected by name: nothing on the
/// statement is silently dropped.
///
/// The items [`scan_plane_items`] finds are applied in order to a
/// [`PlaneStatement`] (one method per clause kind), which then checks the
/// plane's geometry ([`PlaneStatement::frame`]) and assembles the plane
/// against it ([`PlaneStatement::finish`]).
///
/// `body` is the statement's tokens after its head, and `body_lines` the
/// physical line each of those tokens was written on (continuation lines
/// included), so that a warning about one clause names the line the clause
/// is on. Errors keep reporting the statement's own `line`.
pub(super) fn parse_plane_statement(
    head: &str,
    body: &[&str],
    body_lines: &[usize],
    unit: f64,
    defaults: &Defaults,
    compat: bool,
    line: usize,
) -> Result<(PlaneSpec, Vec<PlaneNode>, Vec<ParseWarning>), ParseError> {
    // The tokens are rejoined with single spaces, so token `k` starts at
    // the sum of the earlier tokens' lengths plus one separator each.
    let mut token_starts = Vec::with_capacity(body.len());
    let mut offset = 0usize;
    for token in body {
        token_starts.push(offset);
        offset += token.chars().count() + 1;
    }
    // An item starts inside the last token starting at or before it (an
    // item may begin mid-token, as in `…0)hole rect (…)`), and a token never
    // spans two physical lines.
    let physical_line = |at: usize| -> usize {
        let token = token_starts.partition_point(|&start| start <= at);
        token
            .checked_sub(1)
            .and_then(|index| body_lines.get(index).copied())
            .unwrap_or(line)
    };
    let mut statement = PlaneStatement::new(head, unit, defaults, compat, line);
    let items = scan_plane_items(&body.join(" "), line)?;
    // `relx`/`rely`/`relz` apply to every coordinate on the statement,
    // wherever they are written, so they are read first (issue #146).
    for (_, item) in &items {
        if let PlaneItem::Field(key, raw) = item {
            statement.apply_offset(key, raw)?;
        }
    }
    for (order, (at, item)) in items.into_iter().enumerate() {
        statement.clause_line = physical_line(at);
        statement.clause_seq = order;
        statement.apply_item(item)?;
    }
    // Under compat, a plane naming no conductivity is copper (issue #142),
    // said out loud on the statement's own line, ahead of its clauses.
    let copper = (compat && statement.sigma.is_none()).then(|| {
        statement.sigma = Some(COPPER_SIGMA);
        copper_warning("ground plane", head, line)
    });
    let (spec, nodes, warnings) = statement.finish()?;
    Ok((spec, nodes, copper.into_iter().chain(warnings).collect()))
}

/// A FastHenry-form `G` statement under construction: what each clause of
/// its body has set so far, between [`scan_plane_items`] and
/// [`PlaneStatement::finish`].
///
/// Holes and contacts are kept raw until the plane's own geometry is known,
/// because their `z` is checked against the plane's slab and some of them
/// are sized against its background cell.
/// Where a hole or rectangular contact clause was written: its physical line
/// and its position among the statement's items, in source order.
type ClauseAt = (usize, usize);

#[derive(Default)]
struct PlaneStatement<'a> {
    /// The statement's head (`G<name>`), quoted in errors.
    head: &'a str,
    /// The `.units` factor to metres in force for the statement.
    unit: f64,
    /// The line the statement was declared on (for errors).
    line: usize,
    /// The physical line of the item being applied — the continuation line
    /// a clause is written on — recorded with each hole and rectangular
    /// contact for the warning [`PlaneStatement::finish`] may raise about it.
    clause_line: usize,
    /// The position of the item being applied among the statement's items,
    /// in source order. A physical line cannot order two clauses written on
    /// the same continuation line; this can.
    clause_seq: usize,
    /// Corner points, indexed [point][axis]; `None` until the deck sets it.
    corners: [[Option<f64>; 3]; 3],
    /// `thick=`, metres (its magnitude).
    thickness: Option<f64>,
    /// `seg1=` and `seg2=`: cells along p1→p2 and along p2→p3. `contact
    /// initial_grid` / `contact initial_mesh_grid` set this same pair.
    segments: [Option<usize>; 2],
    /// The `contact initial_grid` / `contact initial_mesh_grid` clause that
    /// set [`PlaneStatement::segments`], quoted for errors — `None` until
    /// one does.
    initial_grid: Option<&'static str>,
    /// Whether that clause was the meshed form, which additionally punches
    /// the documented checkerboard of holes into the initial grid.
    meshed_grid: bool,
    /// `segwid1=` / `segwid2=`: bar width (metres) along p1→p2 and along
    /// p2→p3, each with the clause's physical line and source order.
    segwid: [Option<(f64, ClauseAt)>; 2],
    /// Whether the statement carried `file=NONE` (the plane is then
    /// nonuniform).
    file_none: bool,
    /// `sigma=` / `rho=` (S/m), or the `.default` conductivity.
    sigma: Option<f64>,
    /// `nhinc=` (1 unless set).
    nhinc: usize,
    /// `N<name> (x, y, z)` declarations, in statement order.
    nodes: Vec<PlaneNode>,
    /// `hole rect (x1, y1, z1, x2, y2, z2)` corners, each with the clause's
    /// physical line (as for every hole and rectangular contact below).
    hole_rects: Vec<([[f64; 3]; 2], ClauseAt)>,
    /// `hole point (x, y, z)`.
    hole_points: Vec<([f64; 3], ClauseAt)>,
    /// `hole circle (x, y, z, r)`: the centre and radius.
    hole_circles: Vec<([f64; 3], f64, ClauseAt)>,
    /// The six-value `contact rect (x1, y1, z1, x2, y2, z2)` corners. Its
    /// documented seven-value spelling is a `contact_decays` entry instead
    /// (issue #95).
    contact_rects: Vec<([[f64; 3]; 2], ClauseAt)>,
    /// `contact decay_rect` and the documented seven-value `contact rect`,
    /// plus the decay half of each `contact connection` — each with the
    /// clause's own name, for errors raised once the plane's geometry is
    /// known.
    contact_decays: Vec<(&'static str, DecayRect, ClauseAt)>,
    /// `contact point` / `contact line`, with the clause's own name.
    contact_lines: Vec<(&'static str, RefineLine)>,
    /// `contact trace` parallel to x or y: five `contact line`s once its
    /// own ends are checked.
    contact_traces: Vec<RefineTrace>,
    /// `contact equiv_rect` / `contact connection`: the named contact areas,
    /// each becoming one `Equipotential` and one in-plane node.
    contact_equivs: Vec<EquivRect>,
    /// `(relx, rely, relz)`, metres: the documented offset added to every
    /// in-plane node, hole and contact coordinate on the statement — never
    /// to the corner points (issue #146). Read before any other item, so it
    /// applies wherever it is written; a repeated key's last value wins.
    offset: [f64; 3],
    /// Whether the deck is read under [`ParseOptions::fasthenry_compat`].
    compat: bool,
    /// Warnings raised while the items are applied (before the plane's
    /// geometry is known), each with its clause's source order.
    warnings: Vec<(usize, ParseWarning)>,
}

/// The checked geometry of a FastHenry-form `G` statement, which every
/// hole, contact, and in-plane node is placed against.
struct PlaneFrame<'a> {
    /// The statement's head (`G<name>`), quoted in errors.
    head: &'a str,
    /// The line the statement was declared on (for errors).
    line: usize,
    /// The plane's xy extent, metres.
    lo: [f64; 2],
    hi: [f64; 2],
    /// Cells along x and y.
    cells: [usize; 2],
    /// The axis (0 = x, 1 = y) the p1→p2 edge — and so `seg1` — runs along.
    axis1: usize,
    /// The p1 corner's xy: the origin of the plane's own coordinate system,
    /// and so the corner `contact initial_mesh_grid` numbers its cells from.
    origin: [f64; 2],
    /// The slack a coordinate may be off the plane's extent by, metres.
    tolerance: f64,
    /// The corner points' `z`: the plane's mid-thickness surface, metres.
    mid_z: f64,
    /// The plane's thickness, metres (> 0).
    thickness: f64,
    /// The plane's conductivity, S/m.
    sigma: f64,
}

impl<'a> PlaneStatement<'a> {
    fn new(head: &'a str, unit: f64, defaults: &Defaults, compat: bool, line: usize) -> Self {
        PlaneStatement {
            head,
            unit,
            line,
            compat,
            sigma: defaults.sigma,
            nhinc: 1,
            ..PlaneStatement::default()
        }
    }

    /// Dispatches one item of the statement's body to the method that
    /// reads it.
    fn apply_item(&mut self, item: PlaneItem) -> Result<(), ParseError> {
        match item {
            PlaneItem::Field(key, raw) => self.apply_field(&key, &raw),
            PlaneItem::Node(name, values) => self.apply_node(name, &values),
            PlaneItem::Clause {
                kind,
                shape,
                name,
                values,
            } => self.apply_clause(&kind, &shape, name, &values),
        }
    }

    /// A `<key>=<value>` parameter: a corner coordinate, one of the
    /// supported parameters, or a documented one rejected by name.
    fn apply_field(&mut self, key: &str, raw: &str) -> Result<(), ParseError> {
        let (head, unit, line) = (self.head, self.unit, self.line);
        // `x1` … `z3`: one corner coordinate each.
        if let Some(slot) = corner_slot(key) {
            self.corners[slot.0][slot.1] = Some(parse_number(raw, line)? * unit);
            return Ok(());
        }
        match key {
            "thick" => self.thickness = Some(parse_number(raw, line)?.abs() * unit),
            "seg1" | "seg2" => {
                // `contact initial_grid` sets this very pair, so a statement
                // carrying both says the same thing twice — and, if the two
                // disagree, says it twice differently. Reject rather than
                // letting the statement's order decide.
                if let Some(grid) = self.initial_grid {
                    return Err(err(
                        line,
                        format!(
                            "ground plane '{head}': '{key}' and {grid} both set this plane's cell counts — {grid}'s first value *is* 'seg1' (cells along p1→p2) and its second 'seg2' (cells along p2→p3) — so give one or the other, not both"
                        ),
                    ));
                }
                self.segments[usize::from(key == "seg2")] = Some(parse_count(raw, key, line)?);
            }
            // Already converted to S/m by parse_value either way; a
            // line naming both is rejected before we get here.
            "sigma" | "rho" => self.sigma = Some(parse_value(key, raw, unit, line)?),
            "nhinc" => self.nhinc = parse_count(raw, "nhinc", line)?,
            "rh" => {
                return Err(err(
                    line,
                    format!(
                        "ground plane '{head}': 'rh' (filaments graded through the thickness) is not supported; plane filaments are uniform, so use 'nhinc' alone"
                    ),
                ));
            }
            "segwid1" | "segwid2" => {
                let width = parse_number(raw, line)? * unit;
                if width <= 0.0 {
                    return Err(err(
                        line,
                        format!(
                            "ground plane '{head}': '{key}' needs a width > 0 (got '{key}={raw}')"
                        ),
                    ));
                }
                self.segwid[usize::from(key == "segwid2")] =
                    Some((width, (self.clause_line, self.clause_seq)));
            }
            // Read by `apply_offset` before any other item (issue #146).
            "relx" | "rely" | "relz" => {}
            "file" => {
                // `file=` is an *input*: the file holding the plane's
                // nonuniform-discretization hierarchy, with `file=NONE`
                // meaning there is none — the hierarchy is a single root
                // cell, discretized at run time from the statement's own
                // clauses (issue #122). `NONE` is therefore the one case
                // this reader ever has, so it is accepted as the no-op it
                // is and the documented `file=NONE contact initial_grid
                // (n1, n2)` spelling reads; it is matched without regard to
                // case, as every other token this reader interprets is. A
                // *named* file is rejected by name: an input this reader
                // does not read, not an output it does not write.
                self.file_none = raw.eq_ignore_ascii_case("NONE");
                if !self.file_none {
                    return Err(err(
                        line,
                        format!(
                            "ground plane '{head}': 'file={raw}' names the plane's nonuniform-discretization hierarchy, an input file this reader does not read (of the documented spellings only 'file=NONE' — no hierarchy file — is accepted); state the discretization in the statement itself instead, with 'seg1'/'seg2' or 'contact initial_grid (n1, n2)' plus the 'contact' refinement clauses"
                        ),
                    ));
                }
                self.file_none = true;
            }
            "nx" | "ny" => {
                return Err(err(
                    line,
                    format!(
                        "ground plane '{head}': the corner-point form counts cells with 'seg1'/'seg2' ('{key}' belongs to the 'G<name> x1 y1 z1 x2 y2 z2 t' extension form)"
                    ),
                ));
            }
            other => {
                return Err(err(
                    line,
                    format!(
                        "unknown ground-plane parameter '{other}' (supported: x1…z3, thick, seg1, seg2, segwid1, segwid2, sigma, rho, nhinc, relx, rely, relz)"
                    ),
                ));
            }
        }
        Ok(())
    }

    /// A `relx=` / `rely=` / `relz=` field, read before every other item
    /// of the statement: the documented offset (FastHenry User's Guide
    /// §1.3.9) added to every in-plane node, hole and contact coordinate,
    /// but not to the corner points. A repeated key's last value wins.
    /// Any other field is left to [`PlaneStatement::apply_field`].
    fn apply_offset(&mut self, key: &str, raw: &str) -> Result<(), ParseError> {
        let axis = match key {
            "relx" => 0,
            "rely" => 1,
            "relz" => 2,
            _ => return Ok(()),
        };
        self.offset[axis] = parse_number(raw, self.line)? * self.unit;
        Ok(())
    }

    /// `point` moved by the statement's `relx`/`rely`/`relz` offset.
    fn shift(&self, point: [f64; 3]) -> [f64; 3] {
        [
            point[0] + self.offset[0],
            point[1] + self.offset[1],
            point[2] + self.offset[2],
        ]
    }

    /// An `N<name> (x, y, z)` in-plane node declaration.
    ///
    /// One empty coordinate field (`(, y, z)`) reads as 0 — before the
    /// offset — under [`ParseOptions::fasthenry_compat`], with a warning;
    /// it is an error otherwise, and more than one is an error in both
    /// modes (issue #146).
    fn apply_node(&mut self, name: String, values: &[String]) -> Result<(), ParseError> {
        if !name.starts_with(['n', 'N']) {
            return Err(err(
                self.line,
                format!(
                    "'{name} (…)' is not an in-plane node declaration: node names start with 'N'"
                ),
            ));
        }
        let what = format!("in-plane node '{name}'");
        let empty: Vec<usize> = (0..values.len())
            .filter(|&index| values[index].is_empty())
            .collect();
        let mut filled = values.to_vec();
        if let Some(&index) = empty.first() {
            let axis = ['x', 'y', 'z'].get(index).copied().unwrap_or('?');
            if !self.compat {
                return Err(err(
                    self.line,
                    format!(
                        "{what} has an empty coordinate field; write every coordinate (x, y, z) — an empty field reads as 0 only under --fasthenry-compat"
                    ),
                ));
            }
            if values.len() != 3 || empty.len() > 1 {
                return Err(err(
                    self.line,
                    format!(
                        "{what} needs 3 coordinates (x, y, z) with at most one empty field, got {} value(s) of which {} empty",
                        values.len(),
                        empty.len()
                    ),
                ));
            }
            filled[index] = "0".to_string();
            self.warnings.push((
                self.clause_seq,
                ParseWarning {
                    line: self.clause_line,
                    message: format!(
                        "ground plane '{}': {what} has an empty {axis} coordinate, read as 0 (before the statement's relx/rely/relz offset)",
                        self.head
                    ),
                },
            ));
        }
        let position = self.shift(triple(&filled, &what, self.unit, self.line)?);
        self.nodes.push((name, position, None));
        Ok(())
    }

    /// A `hole <shape> (…)` or `contact <shape> (…)` clause; `kind` and
    /// `shape` arrive lowercased from [`scan_plane_items`].
    fn apply_clause(
        &mut self,
        kind: &str,
        shape: &str,
        name: Option<String>,
        values: &[String],
    ) -> Result<(), ParseError> {
        let (unit, line) = (self.unit, self.line);
        let clause_line: ClauseAt = (self.clause_line, self.clause_seq);
        let what = format!("'{kind} {shape}'");
        // Only the named contact areas take a node name; anywhere
        // else it is a mistake to report, not a token to drop.
        if let Some(name) = &name {
            if !matches!(
                (kind, shape),
                ("contact", "equiv_rect") | ("contact", "connection")
            ) {
                return Err(err(
                    line,
                    format!(
                        "{what} takes no node name, but '{name}' stands before its value list; only 'contact equiv_rect' and 'contact connection' name a node"
                    ),
                ));
            }
        }
        match (kind, shape) {
            ("hole", "rect") => {
                let corners = rect_corners(values, &what, unit, line)?.map(|c| self.shift(c));
                self.hole_rects.push((corners, clause_line));
            }
            ("hole", "point") => {
                let point = self.shift(triple(values, &what, unit, line)?);
                self.hole_points.push((point, clause_line));
            }
            ("hole", "circle") => self.apply_hole_circle(&what, values)?,
            // Two spellings of one clause, told apart by value count
            // (issue #95): the documented seven — centre, full widths and
            // the largest cell wanted inside — or this reader's own six,
            // two opposite corners as `hole rect` spells them, taking the
            // default 2 × 2 cells at ratio 2.
            ("contact", "rect") => match values.len() {
                7 => {
                    let (mut decay, clamped) =
                        contact_rect_values(values, &what, unit, self.compat, line)?;
                    self.warn_clamped_cells("'contact rect'", &decay, clamped);
                    decay.centre = self.shift(decay.centre);
                    self.contact_decays
                        .push(("'contact rect'", decay, clause_line));
                }
                6 => {
                    let corners = rect_corners(values, &what, unit, line)?.map(|c| self.shift(c));
                    self.contact_rects.push((corners, clause_line));
                }
                got => {
                    return Err(err(
                        line,
                        format!(
                            "{what} takes 7 values (x, y, z, xwidth, ywidth, xcell, ycell) — the rectangle's centre, its full widths about that centre, and the largest cell wanted inside it — or 6 (x1, y1, z1, x2, y2, z2), two opposite corners at this reader's default 2 × 2 cells; got {got}"
                        ),
                    ))
                }
            },
            ("contact", "decay_rect") => {
                let (mut decay, clamped) =
                    decay_rect_values(values, &what, unit, self.compat, line)?;
                self.warn_clamped_cells("'contact decay_rect'", &decay, clamped);
                decay.centre = self.shift(decay.centre);
                self.contact_decays
                    .push(("'contact decay_rect'", decay, clause_line));
            }
            ("contact", "point") => {
                let mut refine = refine_line_values(values, false, &what, unit, line)?;
                refine.ends = refine.ends.map(|end| self.shift(end));
                self.contact_lines.push(("'contact point'", refine));
            }
            ("contact", "line") => {
                let mut refine = refine_line_values(values, true, &what, unit, line)?;
                refine.ends = refine.ends.map(|end| self.shift(end));
                self.contact_lines.push(("'contact line'", refine));
            }
            ("contact", "trace") => {
                let mut trace = refine_trace_values(values, &what, unit, line, self.compat)?;
                trace.ends = trace.ends.map(|end| self.shift(end));
                if trace.diagonal {
                    self.warnings.push((
                        self.clause_seq,
                        ParseWarning {
                            line: self.clause_line,
                            message: format!(
                                "ground plane '{}': diagonal 'contact trace' approximated by refining its padded bounding box (a staircase-free tensor-product refinement), not FastHenry's staircase refinement; cells (trace_width/2)·scale_factor^min(|tan θ|, |cot θ|)",
                                self.head
                            ),
                        },
                    ));
                }
                self.contact_traces.push(trace);
            }
            ("contact", "equiv_rect") => self.apply_contact_equiv_rect(what, name, values)?,
            ("contact", "connection") => self.apply_contact_connection(what, name, values)?,
            ("contact", "initial_grid") => self.apply_initial_grid(false, what, values)?,
            ("contact", "initial_mesh_grid") => self.apply_initial_grid(true, what, values)?,
            _ => return Err(self.unsupported_clause(kind, shape)),
        }
        Ok(())
    }

    /// One warning per axis of a `contact rect` / `contact decay_rect`
    /// whose cell [`contact_rect_values`] clamped under
    /// [`ParseOptions::fasthenry_compat`] (issue #145), on the clause's own
    /// line and in its source order.
    fn warn_clamped_cells(&mut self, what: &str, decay: &DecayRect, clamped: [Option<f64>; 2]) {
        for axis in 0..2 {
            let Some(written) = clamped[axis] else {
                continue;
            };
            let name = ['x', 'y'][axis];
            self.warnings.push((
                self.clause_seq,
                ParseWarning {
                    line: self.clause_line,
                    message: format!(
                        "ground plane '{}': {what}: {name}cell={written} metres is not smaller than {name}width={} metres; clamped to {}×{name}width = {} metres, as FastHenry does (--fasthenry-compat), so the rectangle grades effectively nothing outside itself",
                        self.head, decay.widths[axis], COMPAT_CELL_CLAMP, decay.cell[axis]
                    ),
                },
            ));
        }
    }

    /// `hole circle (x, y, z, r)`.
    fn apply_hole_circle(&mut self, what: &str, values: &[String]) -> Result<(), ParseError> {
        let (unit, line) = (self.unit, self.line);
        if values.len() != 4 {
            return Err(err(
                line,
                format!("{what} takes 4 values (x, y, z, r), got {}", values.len()),
            ));
        }
        let centre = self.shift(triple(&values[..3], what, unit, line)?);
        let radius = parse_number(&values[3], line)? * unit;
        if radius < 0.0 {
            return Err(err(line, format!("{what}: r={radius} metres must be >= 0")));
        }
        self.hole_circles
            .push((centre, radius, (self.clause_line, self.clause_seq)));
        Ok(())
    }

    /// `contact equiv_rect N<name> (x, y, z, xwidth, ywidth)`.
    fn apply_contact_equiv_rect(
        &mut self,
        what: String,
        name: Option<String>,
        values: &[String],
    ) -> Result<(), ParseError> {
        let line = self.line;
        if values.len() != 5 {
            return Err(err(
                line,
                format!(
                    "{what} takes 5 values (x, y, z, xwidth, ywidth), got {}",
                    values.len()
                ),
            ));
        }
        let (centre, widths) = equiv_rect_values(values, &what, self.unit, line)?;
        let centre = self.shift(centre);
        let name = contact_node_name(name, &what, "equiv_rect", line)?;
        self.contact_equivs.push(EquivRect {
            what,
            name,
            centre,
            widths,
        });
        Ok(())
    }

    /// `contact connection N<name> (x, y, z, xwidth, ywidth, ratio)`.
    fn apply_contact_connection(
        &mut self,
        what: String,
        name: Option<String>,
        values: &[String],
    ) -> Result<(), ParseError> {
        let line = self.line;
        if values.len() != 6 {
            return Err(err(
                line,
                format!(
                    "{what} takes 6 values (x, y, z, xwidth, ywidth, ratio), got {}",
                    values.len()
                ),
            ));
        }
        let (centre, widths) = equiv_rect_values(values, &what, self.unit, line)?;
        let centre = self.shift(centre);
        // The documented shorthand: this rectangle tied to
        // one node, plus a `decay_rect` over the same
        // rectangle whose cells are its widths divided by
        // `ratio`, decaying without a limit.
        let ratio = parse_number(&values[5], line)?;
        if ratio <= 1.0 {
            return Err(err(
                line,
                format!(
                    "{what}: ratio={ratio} must be > 1 — it divides the rectangle's widths into the contact's own cells (xwidth/ratio, ywidth/ratio), so 1 or less asks for a cell as wide as the rectangle and grades nothing"
                ),
            ));
        }
        let name = contact_node_name(name, &what, "connection", line)?;
        self.contact_equivs.push(EquivRect {
            what,
            name,
            centre,
            widths,
        });
        self.contact_decays.push((
            "'contact connection'",
            DecayRect {
                centre,
                widths,
                cell: [widths[0] / ratio, widths[1] / ratio],
                limit: [None, None],
            },
            (self.clause_line, self.clause_seq),
        ));
        Ok(())
    }

    /// `contact initial_grid (n1, n2)` and `contact initial_mesh_grid (n1,
    /// n2)`: the plane's *initial* discretization, `n1` cells along p1→p2
    /// and `n2` along p2→p3 — the same pair `seg1`/`seg2` set, which is how
    /// the public description of the clause states it ("`seg1=10 seg2=12`
    /// could be replaced with `file=NONE contact initial_grid (10,12)`").
    /// The meshed form additionally records that the checkerboard of holes
    /// is to be punched; [`PlaneFrame::mesh_grid_holes`] places it once the
    /// plane's geometry is known. See the [module documentation](self).
    fn apply_initial_grid(
        &mut self,
        meshed: bool,
        what: String,
        values: &[String],
    ) -> Result<(), ParseError> {
        let (head, line) = (self.head, self.line);
        if values.len() != 2 {
            return Err(err(
                line,
                format!(
                    "{what} takes 2 values (cells along p1→p2, cells along p2→p3 — exactly what 'seg1' and 'seg2' set), got {}",
                    values.len()
                ),
            ));
        }
        if let Some(previous) = self.initial_grid {
            return Err(err(
                line,
                format!(
                    "ground plane '{head}': {what} sets the initial discretization {previous} has already set on this statement; a plane has one initial grid, so give one of the two clauses"
                ),
            ));
        }
        if self.segments.iter().any(Option::is_some) {
            return Err(err(
                line,
                format!(
                    "ground plane '{head}': {what} and 'seg1'/'seg2' both set this plane's cell counts — {what}'s first value *is* 'seg1' (cells along p1→p2) and its second 'seg2' (cells along p2→p3) — so give one or the other, not both"
                ),
            ));
        }
        for (index, edge) in ["p1→p2", "p2→p3"].into_iter().enumerate() {
            let role = format!(
                "cell count along {edge} (the {} value of {what}, what 'seg{}' sets)",
                ["first", "second"][index],
                index + 1
            );
            self.segments[index] = Some(parse_count(&values[index], &role, line)?);
        }
        self.initial_grid = Some(if meshed {
            "'contact initial_mesh_grid'"
        } else {
            "'contact initial_grid'"
        });
        self.meshed_grid = meshed;
        Ok(())
    }

    /// The error for a `hole` / `contact` shape this reader does not read:
    /// each documented one named with the reason, and anything else pointed
    /// at the shapes that are supported.
    fn unsupported_clause(&self, kind: &str, shape: &str) -> ParseError {
        let (head, line) = (self.head, self.line);
        match (kind, shape) {
            ("contact", "circle") => {
                // Issue #109. The public documentation of the `contact`
                // family — "Nonuniformly Discretized Reference Planes in
                // FastHenry 3.0" (M. Kamon, 10 October 1996), the
                // supplement the FastHenry 3.0 user's guide points at for
                // nonuniform planes — names the simple refinement
                // utilities point, line, rect and decay_rect, the
                // contact-area utility equiv_rect, the grouped connection
                // and trace built on them, and the initial_grid /
                // initial_mesh_grid pair. There is no circle among them:
                // `circle` is a *hole* shape, and the same supplement
                // records that the hole utility does not apply to
                // nonuniformly discretized planes. So there is no
                // documented argument list to read, and the clean-room
                // rule forbids inventing one.
                err(
                    line,
                    format!(
                        "ground plane '{head}': 'contact circle' is not supported, and no contact shape of that name is documented: 'circle' is a *hole* shape ('hole circle (x, y, z, r)'), while the documented contact utilities are point, line, rect, decay_rect, equiv_rect, connection, trace and initial_grid/initial_mesh_grid — none of them a disc, so nothing here says what these values mean. Refine the disc's bounding square instead: 'contact decay_rect (x, y, z, 2r, 2r, xcell, ycell, xmaxcell, ymaxcell)' (widen each width by its own cell to keep the cells grazing the rim fine too), or 'contact point (x, y, z, xcell, ycell)' at the centre of a disc smaller than one cell. That costs nothing a disc would not: this engine's mesh is a tensor product, so a refined band on one axis spans the plane on the other and any refinement covering a disc refines its bounding square anyway (see docs/fasthenry-compat.md)"
                    ),
                )
            }
            ("hole", other) if is_user_hole(other) => err(
                line,
                format!(
                    "ground plane '{head}': 'hole {other}' is not supported, and will not be: a user-defined hole is a generator compiled into the tool itself, so nothing in the deck says what its values mean and there is no shape here to read. Cut the cells you want with 'hole rect (x1, y1, z1, x2, y2, z2)', 'hole point (x, y, z)' or 'hole circle (x, y, z, r)'; for a shape none of those describe, build the plane through the library instead — 'fasterhenry::plane::GroundPlane::mesh' reports the exact cell centres this plane meshes to, and a 'fasterhenry::plane::Hole::Point' at each centre your own rule selects removes precisely those cells (see docs/fasthenry-compat.md)"
                ),
            ),
            ("hole", other) => err(
                line,
                format!(
                    "ground plane '{head}': 'hole {other}' is not supported; this engine's holes are 'hole rect (x1, y1, z1, x2, y2, z2)', 'hole point (x, y, z)' or 'hole circle (x, y, z, r)'"
                ),
            ),
            (_, other) => err(
                line,
                format!(
                    "ground plane '{head}': 'contact {other}' is not supported; this engine's contacts are axis-aligned rectangles refined in place, so use 'contact rect (x, y, z, xwidth, ywidth, xcell, ycell)', 'contact decay_rect (x, y, z, xwidth, ywidth, xcell, ycell, xmaxcell, ymaxcell)', 'contact point (x, y, z, xcell, ycell)', 'contact line (x0, y0, z0, x1, y1, z1, xcell, ycell)' or 'contact trace (x0, y0, z0, x1, y1, z1, trace_width, scale_factor)' along x or y (and '.contact' to set a rectangle's refinement directly, or 'contact equiv_rect N<name> (x, y, z, xwidth, ywidth)' / 'contact connection N<name> (x, y, z, xwidth, ywidth, ratio)' to tie a rectangle of cells to one node)"
                ),
            ),
        }
    }

    /// Whether, under `--fasthenry-compat`, this `file=NONE` plane gives no
    /// initial grid at all (no `seg1`/`seg2`, no `contact initial_grid`) and
    /// so meshes as a single root cell (issue #143).
    fn single_root_cell(&self) -> bool {
        self.compat
            && self.file_none
            && self.segments == [None, None]
            && self.initial_grid.is_none()
    }

    /// Checks the statement's geometry — three corners of an axis-aligned
    /// rectangle parallel to xy, both cell counts, a positive thickness,
    /// and a conductivity — and returns the frame the plane's features are
    /// placed against.
    fn frame(&self) -> Result<PlaneFrame<'a>, ParseError> {
        let (head, line) = (self.head, self.line);
        let mut points = [[0.0f64; 3]; 3];
        for (index, point) in self.corners.iter().enumerate() {
            for (axis, value) in point.iter().enumerate() {
                points[index][axis] = value.ok_or_else(|| {
                    err(
                        line,
                        format!(
                            "ground plane '{head}' is missing '{}{}' (the corner points are x1…z1, x2…z2, x3…z3)",
                            ['x', 'y', 'z'][axis],
                            index + 1
                        ),
                    )
                })?;
            }
        }
        let edge1 = [points[1][0] - points[0][0], points[1][1] - points[0][1]];
        let edge2 = [points[2][0] - points[1][0], points[2][1] - points[1][1]];
        let span: f64 = edge1[0].abs() + edge1[1].abs() + edge2[0].abs() + edge2[1].abs();
        let tolerance = 1e-9 * span;
        if (points[1][2] - points[0][2]).abs() > tolerance
            || (points[2][2] - points[0][2]).abs() > tolerance
        {
            return Err(err(
                line,
                format!(
                    "ground plane '{head}' is not parallel to the xy plane (z1={}, z2={}, z3={} in metres); tilted planes are not supported",
                    points[0][2], points[1][2], points[2][2]
                ),
            ));
        }
        let axis_of = |edge: [f64; 2]| -> Option<usize> {
            match (edge[0].abs() > tolerance, edge[1].abs() > tolerance) {
                (true, false) => Some(0),
                (false, true) => Some(1),
                _ => None,
            }
        };
        let (axis1, axis2) = match (axis_of(edge1), axis_of(edge2)) {
            (Some(a), Some(b)) if a != b => (a, b),
            _ => {
                return Err(err(
                    line,
                    format!(
                        "ground plane '{head}': the corner points do not form an axis-aligned rectangle (p1→p2 and p2→p3 must each run along x or y, and along different axes); rotated or non-rectangular planes are not supported"
                    ),
                ));
            }
        };
        let mut cells = [0usize; 2];
        if self.single_root_cell() {
            // `file=NONE` with no grid at all: one root cell (issue #143).
            cells = [1, 1];
        } else {
            cells[axis1] = self.segments[0].ok_or_else(|| {
                err(
                    line,
                    format!("ground plane '{head}' has no 'seg1' (cells along p1→p2)"),
                )
            })?;
            cells[axis2] = self.segments[1].ok_or_else(|| {
                err(
                    line,
                    format!("ground plane '{head}' has no 'seg2' (cells along p2→p3)"),
                )
            })?;
        }
        let thickness = self.thickness.ok_or_else(|| {
            err(
                line,
                format!("ground plane '{head}' has no 'thick' (its thickness)"),
            )
        })?;
        if thickness <= 0.0 {
            return Err(err(
                line,
                format!(
                    "ground plane '{head}' needs a thickness > 0 (got 'thick={thickness}' metres)"
                ),
            ));
        }
        let sigma = self.sigma.ok_or_else(|| {
            err(
                line,
                format!(
                    "ground plane '{head}' has no conductivity: set sigma= on the statement, or sigma= or rho= in .default"
                ),
            )
        })?;
        let lo = [
            points.iter().map(|p| p[0]).fold(f64::INFINITY, f64::min),
            points.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min),
        ];
        let hi = [
            points
                .iter()
                .map(|p| p[0])
                .fold(f64::NEG_INFINITY, f64::max),
            points
                .iter()
                .map(|p| p[1])
                .fold(f64::NEG_INFINITY, f64::max),
        ];
        Ok(PlaneFrame {
            head,
            line,
            lo,
            hi,
            cells,
            axis1,
            origin: [points[0][0], points[0][1]],
            tolerance,
            mid_z: points[0][2],
            thickness,
            sigma,
        })
    }

    /// Checks the geometry, places every hole, contact, and in-plane node
    /// against it, and assembles the [`PlaneSpec`] plus its in-plane nodes.
    ///
    /// Also returns one [`ParseWarning`] per hole or rectangular contact
    /// clause wholly outside the plane's closed footprint (issue #105): such
    /// a hole is kept (it removes nothing), and such a contact region is
    /// dropped (it refines nothing, and the library would reject a region
    /// off the plane), but neither is an error.
    fn finish(self) -> Result<(PlaneSpec, Vec<PlaneNode>, Vec<ParseWarning>), ParseError> {
        let frame = self.frame()?;
        // A plane is nonuniform once anything but `seg1`/`seg2` shapes its
        // mesh; a meshed-plane bar width has no meaning there.
        let nonuniform = self.file_none
            || self.initial_grid.is_some()
            || !(self.contact_rects.is_empty()
                && self.contact_decays.is_empty()
                && self.contact_lines.is_empty()
                && self.contact_traces.is_empty()
                && self.contact_equivs.is_empty());
        let single_root_cell = self.single_root_cell().then(|| ParseWarning {
            line: self.line,
            message: format!(
                "ground plane '{}' has 'file=NONE' and no 'seg1'/'seg2' or 'contact initial_grid': its initial grid is a single cell (as 'contact initial_grid (1, 1)'), refined only by its 'contact' clauses",
                self.head
            ),
        });
        let PlaneStatement {
            head,
            nhinc,
            meshed_grid,
            segwid,
            compat,
            mut nodes,
            hole_rects,
            hole_points,
            hole_circles,
            contact_rects,
            contact_decays,
            contact_lines,
            contact_traces,
            contact_equivs,
            mut warnings,
            ..
        } = self;
        if let Some(warning) = single_root_cell {
            warnings.push((0, warning));
        }

        // `segwid1` / `segwid2`: caps on the bars parallel to p1→p2 and to
        // p2→p3. Each bar's cross-spacing is the cell width across it.
        let mut bar_width = [None, None];
        for (index, entry) in segwid.iter().enumerate() {
            let Some((width, (clause_line, order))) = *entry else {
                continue;
            };
            let key = format!("segwid{}", index + 1);
            if nonuniform {
                if !compat {
                    return Err(err(
                        clause_line,
                        format!(
                            "ground plane '{head}': '{key}' needs a uniform plane, but this plane's mesh is nonuniform ('file=NONE', 'contact initial_grid' or a 'contact' clause); drop '{key}', or read the deck with --fasthenry-compat, which ignores it"
                        ),
                    ));
                }
                warnings.push((
                    order,
                    ParseWarning {
                        line: clause_line,
                        message: format!(
                            "ground plane '{head}': '{key}' is ignored on a nonuniform plane (full-width bars are used)"
                        ),
                    },
                ));
                continue;
            }
            // Bars parallel to p1→p2 run along `axis1` and are as wide as
            // the cell across the other axis.
            let along = if index == 0 {
                frame.axis1
            } else {
                1 - frame.axis1
            };
            let across = 1 - along;
            #[allow(clippy::cast_precision_loss)]
            let spacing = (frame.hi[across] - frame.lo[across]) / frame.cells[across] as f64;
            if width > spacing * (1.0 + 1e-9) {
                warnings.push((
                    order,
                    ParseWarning {
                        line: clause_line,
                        message: format!(
                            "ground plane '{head}': '{key}' ({width} metres) is greater than the segment separation ({spacing} metres); the full width is used"
                        ),
                    },
                ));
            }
            bar_width[along] = Some(width);
        }

        // The meshed initial grid's holes are cut into the *initial* grid,
        // before anything else refines it, so they come first.
        let mut holes = if meshed_grid {
            frame.mesh_grid_holes()
        } else {
            Vec::new()
        };
        holes.reserve(hole_rects.len() + hole_points.len() + hole_circles.len());
        // A hole wholly outside the footprint is accepted — it removes
        // nothing, exactly as before — but said out loud (issue #105).
        for (rect, (clause_line, order)) in hole_rects {
            let (lo, hi) = frame.footprint("'hole rect'", rect)?;
            if frame.misses_rect(lo, hi) {
                warnings.push((
                    order,
                    frame.outside_warning(
                        clause_line,
                        "'hole rect'",
                        &format!(
                            "spanning ({}, {}) to ({}, {}) metres",
                            lo[0], lo[1], hi[0], hi[1]
                        ),
                        "removes nothing",
                    ),
                ));
            }
            holes.push(Hole::Rect { lo, hi });
        }
        for (point, (clause_line, order)) in hole_points {
            frame.in_slab("'hole point'", point)?;
            if !frame.contains(point) {
                warnings.push((
                    order,
                    frame.outside_warning(
                        clause_line,
                        "'hole point'",
                        &format!("at ({}, {}) metres", point[0], point[1]),
                        "removes nothing",
                    ),
                ));
            }
            holes.push(Hole::Point {
                at: [point[0], point[1]],
            });
        }
        for (centre, radius, (clause_line, order)) in hole_circles {
            frame.in_slab("'hole circle'", centre)?;
            if frame.misses_circle([centre[0], centre[1]], radius) {
                warnings.push((
                    order,
                    frame.outside_warning(
                        clause_line,
                        "'hole circle'",
                        &format!(
                            "centred at ({}, {}) metres with r={radius} metres",
                            centre[0], centre[1]
                        ),
                        "removes nothing",
                    ),
                ));
            }
            holes.push(Hole::Circle {
                centre: [centre[0], centre[1]],
                radius,
            });
        }

        // A contact region wholly outside the footprint refines nothing; it
        // is dropped with a warning rather than handed to the library, which
        // rejects a region off the plane (issue #105). Every check the
        // clause carries (slab, degeneracy, decay limits) still runs first.
        let mut contacts =
            Vec::with_capacity(contact_rects.len() + contact_decays.len() + contact_lines.len());
        for (rect, (clause_line, order)) in contact_rects {
            let (lo, hi) = frame.footprint("'contact rect'", rect)?;
            if frame.misses_rect(lo, hi) {
                warnings.push((
                    order,
                    frame.outside_warning(
                        clause_line,
                        "'contact rect'",
                        &format!(
                            "spanning ({}, {}) to ({}, {}) metres",
                            lo[0], lo[1], hi[0], hi[1]
                        ),
                        "refines nothing and is ignored",
                    ),
                ));
                continue;
            }
            if frame.touches_rect(lo, hi) {
                warnings.push((
                    order,
                    frame.touch_warning(clause_line, "'contact rect'", lo, hi),
                ));
                continue;
            }
            contacts.push(ContactRegion::new(lo, hi, [2, 2], 2.0));
        }
        for (what, decay, (clause_line, order)) in contact_decays {
            let region = frame.decay_contact(what, &decay)?;
            if frame.misses_rect(region.lo, region.hi) {
                warnings.push((
                    order,
                    frame.outside_warning(
                        clause_line,
                        what,
                        &format!(
                            "spanning ({}, {}) to ({}, {}) metres",
                            region.lo[0], region.lo[1], region.hi[0], region.hi[1]
                        ),
                        "refines nothing and is ignored",
                    ),
                ));
                continue;
            }
            if frame.touches_rect(region.lo, region.hi) {
                warnings.push((
                    order,
                    frame.touch_warning(clause_line, what, region.lo, region.hi),
                ));
                continue;
            }
            contacts.push(region);
        }
        for (what, refine) in contact_lines {
            if let Some(region) = frame.refine_contact(what, &refine)? {
                contacts.push(region);
            }
        }
        for trace in &contact_traces {
            contacts.extend(frame.trace_contacts(trace)?);
        }

        // A named contact area is one equipotential patch plus the in-plane
        // node that names it; the node sits at the rectangle's centre, so the
        // footprint and slab checks below cover it like any other.
        let mut equipotentials = Vec::with_capacity(contact_equivs.len());
        for equiv in contact_equivs {
            frame.in_slab(&equiv.what, equiv.centre)?;
            // The centre is global; the widths are a pair in the plane's own
            // coordinate system. See `PlaneFrame::plane_pair`.
            equipotentials.push(Equipotential::centred(
                [equiv.centre[0], equiv.centre[1]],
                frame.plane_pair(equiv.widths),
            ));
            nodes.push((equiv.name, equiv.centre, Some(equipotentials.len() - 1)));
        }

        for (name, position, _) in &nodes {
            frame.check_node(name, *position)?;
        }

        // The corner points give the plane's mid-thickness surface, as a
        // segment's nodes give its axis; this engine's `GroundPlane` is
        // specified by its top surface.
        let z_top = frame.mid_z + frame.thickness / 2.0;
        Ok((
            PlaneSpec {
                name: head.to_string(),
                plane: GroundPlane {
                    lo: frame.lo,
                    hi: frame.hi,
                    z_top,
                    thickness: frame.thickness,
                    nx: frame.cells[0],
                    ny: frame.cells[1],
                    sigma: frame.sigma,
                    holes,
                    contacts,
                    equipotentials,
                },
                nhinc,
                bar_width,
            },
            nodes,
            {
                // Source-clause order, not the shape-grouped order the
                // clauses were assembled in; the sort is stable.
                warnings.sort_by_key(|(order, _)| *order);
                warnings.into_iter().map(|(_, warning)| warning).collect()
            },
        ))
    }
}

/// The node a named contact area (`contact equiv_rect` / `contact
/// connection`) declares: `N`-prefixed like every other node name in a `G`
/// statement's body. `what` is the clause quoted for errors.
fn contact_node_name(
    name: Option<String>,
    what: &str,
    shape: &str,
    line: usize,
) -> Result<String, ParseError> {
    let kind = "contact";
    match name {
        Some(name) if name.starts_with(['n', 'N']) => Ok(name),
        Some(name) => Err(err(
            line,
            format!(
                "{what}: '{name}' is not a node name (node names start with 'N', as in '{kind} {shape} Ncontact (…)')"
            ),
        )),
        None => Err(err(
            line,
            format!(
                "{what} names the node it ties: write '{kind} {shape} N<name> (…)', with the node name between the shape and its values"
            ),
        )),
    }
}

impl PlaneFrame<'_> {
    /// A hole or contact z outside the plane's own slab is a deck mistake,
    /// not a hole somewhere else: the rectangles are cut through the full
    /// thickness of a plane that is parallel to xy.
    fn in_slab(&self, what: &str, corner: [f64; 3]) -> Result<(), ParseError> {
        let (mid_z, thickness) = (self.mid_z, self.thickness);
        if (corner[2] - mid_z).abs() > thickness + 1e-15 {
            return Err(err(
                self.line,
                format!(
                    "{what}: z={} is not in ground plane '{}' (mid-thickness z={mid_z}, thickness {thickness}, metres)",
                    corner[2], self.head
                ),
            ));
        }
        Ok(())
    }

    /// The checkerboard of holes a `contact initial_mesh_grid` punches into
    /// the initial grid: the documented rule is "every cell that has an even
    /// value for both of its indices where the numbering is from the top
    /// left", so with the cells numbered from 1 at the plane's own origin
    /// (its p1 corner, [`PlaneFrame::origin`]) along each axis, a cell is a
    /// hole when both of its indices are even.
    ///
    /// Each hole is the holed cell's own rectangle rather than a point at
    /// its centre. On the initial grid alone the two are the same cut, but
    /// the grid is *initial* — a later `contact` clause may refine that
    /// region into smaller cells, and the documented hole is the square
    /// ("no conductor will be defined in that square region"), not whatever
    /// one cell the refinement happens to leave under the centre.
    ///
    /// An axis with a single cell has no even index, and so no hole: a
    /// checkerboard needs a cell on either side of each hole.
    fn mesh_grid_holes(&self) -> Vec<Hole> {
        // The holed cells' extents along one axis, in plane coordinates.
        let holed = |axis: usize| -> Vec<(f64, f64)> {
            let count = self.cells[axis];
            let cell = self.background(axis);
            // Index 1 is the cell at the origin end of the axis, which is
            // the low end unless p1 sits at the plane's far corner there.
            let ascending = (self.origin[axis] - self.lo[axis]).abs()
                <= (self.hi[axis] - self.origin[axis]).abs();
            (0..count)
                // A 0-based index counted from the origin is even 1-based
                // exactly when it is odd here.
                .filter(|index| index % 2 == 1)
                .map(|index| {
                    let from_lo = if ascending { index } else { count - 1 - index };
                    (
                        self.lo[axis] + from_lo as f64 * cell,
                        self.lo[axis] + (from_lo + 1) as f64 * cell,
                    )
                })
                .collect()
        };
        let (rows, columns) = (holed(0), holed(1));
        let mut holes = Vec::with_capacity(rows.len() * columns.len());
        for &(x_lo, x_hi) in &rows {
            for &(y_lo, y_hi) in &columns {
                holes.push(Hole::Rect {
                    lo: [x_lo, y_lo],
                    hi: [x_hi, y_hi],
                });
            }
        }
        holes
    }

    /// The xy footprint of a `hole rect` / `contact rect`, both corners in
    /// the slab and the rectangle not degenerate.
    fn footprint(
        &self,
        what: &str,
        rect: [[f64; 3]; 2],
    ) -> Result<([f64; 2], [f64; 2]), ParseError> {
        self.in_slab(what, rect[0])?;
        self.in_slab(what, rect[1])?;
        let lo = [rect[0][0].min(rect[1][0]), rect[0][1].min(rect[1][1])];
        let hi = [rect[0][0].max(rect[1][0]), rect[0][1].max(rect[1][1])];
        if !(hi[0] > lo[0] && hi[1] > lo[1]) {
            return Err(err(
                self.line,
                format!("{what} is degenerate: its two corners share an x or a y"),
            ));
        }
        Ok((lo, hi))
    }

    /// Whether the rectangle `lo`…`hi` is **wholly disjoint** from the
    /// plane's closed footprint (within the tolerance): a rectangle that
    /// overhangs an edge, or merely touches the boundary, is not.
    fn misses_rect(&self, lo: [f64; 2], hi: [f64; 2]) -> bool {
        (0..2).any(|axis| {
            hi[axis] < self.lo[axis] - self.tolerance || lo[axis] > self.hi[axis] + self.tolerance
        })
    }

    /// Whether the rectangle `lo`…`hi` meets the plane's footprint only at its
    /// boundary: its overlap with the footprint, on some axis, is no wider
    /// than [`fasterhenry::plane::contact_slack`] — an exact touch or a
    /// rounding-sized overlap, which carries no two-dimensional region to
    /// refine (issue #134). Call after `misses_rect`.
    fn touches_rect(&self, lo: [f64; 2], hi: [f64; 2]) -> bool {
        (0..2).any(|axis| {
            hi[axis].min(self.hi[axis]) - lo[axis].max(self.lo[axis])
                <= contact_slack(self.lo[axis], self.hi[axis])
        })
    }

    /// The warning for a contact clause on `clause_line` that only touches
    /// this plane's footprint boundary (issue #134): it is dropped.
    fn touch_warning(
        &self,
        clause_line: usize,
        what: &str,
        lo: [f64; 2],
        hi: [f64; 2],
    ) -> ParseWarning {
        ParseWarning {
            line: clause_line,
            message: format!(
                "{what} spanning ({}, {}) to ({}, {}) metres only touches the boundary of ground plane '{}' (x {} to {}, y {} to {} metres) without a meaningful overlap, so it refines nothing and is ignored; check its coordinates and the deck's .units",
                lo[0], lo[1], hi[0], hi[1], self.head, self.lo[0], self.hi[0], self.lo[1], self.hi[1]
            ),
        }
    }

    /// Whether the closed disc of `radius` about `centre` is **wholly
    /// disjoint** from the plane's closed footprint (within the
    /// tolerance). A centre off the plane is not enough: the disc may still
    /// reach over an edge or a corner.
    fn misses_circle(&self, centre: [f64; 2], radius: f64) -> bool {
        // The distance from the centre to the nearest point of the
        // footprint, per axis zero when the centre is within that axis's
        // extent.
        let gap = |axis: usize| {
            (self.lo[axis] - centre[axis])
                .max(centre[axis] - self.hi[axis])
                .max(0.0)
        };
        gap(0).hypot(gap(1)) > radius + self.tolerance
    }

    /// The warning for a `hole` / rectangular `contact` clause on
    /// `clause_line` that is wholly outside this plane's footprint: `what`
    /// is the clause, `shape` where it is, and `effect` what that means for
    /// the mesh.
    fn outside_warning(
        &self,
        clause_line: usize,
        what: &str,
        shape: &str,
        effect: &str,
    ) -> ParseWarning {
        ParseWarning {
            line: clause_line,
            message: format!(
                "{what} {shape} lies wholly outside ground plane '{}' (x {} to {}, y {} to {} metres), so it {effect}; check its coordinates and the deck's .units",
                self.head, self.lo[0], self.hi[0], self.lo[1], self.hi[1]
            ),
        }
    }

    /// Whether `point`'s xy lies on the plane, within the tolerance.
    fn contains(&self, point: [f64; 3]) -> bool {
        let (lo, hi, tolerance) = (self.lo, self.hi, self.tolerance);
        point[0] >= lo[0] - tolerance
            && point[0] <= hi[0] + tolerance
            && point[1] >= lo[1] - tolerance
            && point[1] <= hi[1] + tolerance
    }

    /// The plane's uniform background cell along `axis`, metres.
    fn background(&self, axis: usize) -> f64 {
        (self.hi[axis] - self.lo[axis]) / self.cells[axis] as f64
    }

    /// A per-axis pair written in the plane's **own** coordinate system —
    /// index 0 along `p1 → p2`, index 1 along `p2 → p3` — mapped onto the
    /// global x and y axes those two edges run along.
    ///
    /// Every `contact` clause that carries an `x…`/`y…` pair of *lengths*
    /// states that pair this way. The public memo (*Nonuniformly
    /// Discretized Reference Planes in FastHenry 3.0*, M. Kamon, 10 October
    /// 1996) makes `p1` the origin of a plane coordinate system whose
    /// x-direction is the vector `p1 → p2` and whose y-direction is
    /// `p2 → p3`, and then defines `contact point`'s two cell sizes as the
    /// cell's width "in the plane coordinate system's x-direction" and its
    /// width in the y-direction. `line`, `rect` and `decay_rect` are
    /// defined in that same memo as repeated `point` calls, and `connection`
    /// as an `equiv_rect` plus a `decay_rect` over the same widths, so the
    /// whole family inherits it. For a plane whose first edge runs along
    /// global x the mapping is the identity; for one whose first edge runs
    /// along global y it transposes the pair (issue #118) — exactly as
    /// `seg1`/`seg2` and `contact initial_grid` already follow the edges
    /// rather than the axes.
    ///
    /// Only the lengths are plane-relative: each clause's **coordinates**
    /// are ordinary global deck coordinates, checked against the plane's
    /// footprint and slab like every other coordinate here. The memo's
    /// examples place contacts by absolute position on the plane (its
    /// `decay_rect` example puts one at `(1,0,0)` on a plane spanning
    /// `y = -2 … 2`, which is that plane's mid-height, not an offset from
    /// `p1`), and `p1` is named as the origin only where the text needs a
    /// direction or a cell numbering.
    fn plane_pair<T>(&self, pair: [T; 2]) -> [T; 2] {
        if self.axis1 == 0 {
            pair
        } else {
            let [along_first, along_second] = pair;
            [along_second, along_first]
        }
    }

    /// The graded region a `contact decay_rect`, a documented seven-value
    /// `contact rect`, or the decay half of a `contact connection` refines.
    /// `what` is the clause quoted for errors.
    fn decay_contact(&self, what: &str, decay: &DecayRect) -> Result<ContactRegion, ParseError> {
        self.in_slab(what, decay.centre)?;
        // The clause's three length pairs are in the plane's own coordinate
        // system; the region below is global. See `PlaneFrame::plane_pair`.
        let widths = self.plane_pair(decay.widths);
        let cell = self.plane_pair(decay.cell);
        let limit = self.plane_pair(decay.limit);
        let mut region = ([0.0f64; 2], [0.0f64; 2]);
        let mut region_cells = [0usize; 2];
        let mut ratio = [0.0f64; 2];
        for axis in 0..2 {
            // The deck's own name for this axis: its `x…` values are the
            // plane's first edge, whichever global axis that edge follows.
            let (name, seg) = if axis == self.axis1 {
                ('x', 1)
            } else {
                ('y', 2)
            };
            let half = widths[axis] / 2.0;
            region.0[axis] = decay.centre[axis] - half;
            region.1[axis] = decay.centre[axis] + half;
            // The fine cells are the fewest whose own extent is no larger
            // than the deck's `<axis>cell`; a width that is an exact
            // multiple of it must not gain a spurious extra cell from a
            // last-bit rounding of the division.
            region_cells[axis] = cells_no_coarser_than(widths[axis], cell[axis]);
            // The documented decay law: with `r0` the requested cell as a
            // fraction of the rectangle's width, each cell outside the
            // rectangle is `1/(1 − r0)` times its inward neighbour.
            ratio[axis] = 1.0 / (1.0 - cell[axis] / widths[axis]);
            let background = self.background(axis);
            if limit[axis].is_some_and(|limit| limit < background * (1.0 - 1e-9)) {
                return Err(err(
                    self.line,
                    format!(
                        "{what}: {name}maxcell={} metres is finer than ground plane '{}'s own background cell ({background} metres), and this engine's grading levels off at that cell rather than below it; raise 'seg{seg}' so the whole plane is at least that fine, or drop the limit (a negative value) to accept the background cell",
                        limit[axis].unwrap_or_default(),
                        self.head,
                    ),
                ));
            }
        }
        Ok(ContactRegion::graded_per_axis(
            region.0,
            region.1,
            region_cells,
            ratio,
        ))
    }

    /// Both ends of a deck-given refinement locus (`contact point` /
    /// `contact line` / `contact trace`) in the slab and on the footprint.
    fn on_plane(&self, what: &str, end: [f64; 3]) -> Result<(), ParseError> {
        self.in_slab(what, end)?;
        if !self.contains(end) {
            return Err(err(
                self.line,
                format!(
                    "{what}: ({}, {}) metres is outside ground plane '{}'",
                    end[0], end[1], self.head
                ),
            ));
        }
        Ok(())
    }

    /// The region a `contact point` / `contact line` refines, once its ends
    /// are checked against the plane — see [`PlaneFrame::refine_region`].
    fn refine_contact(
        &self,
        what: &str,
        refine: &RefineLine,
    ) -> Result<Option<ContactRegion>, ParseError> {
        for end in refine.ends {
            self.on_plane(what, end)?;
        }
        Ok(self.refine_region(refine))
    }

    /// The regions a `contact trace` refines: its five documented lines,
    /// once the trace's own ends are checked against the plane. Only those
    /// ends are the deck's locus: the lines beside a trace running along
    /// the plane's edge may fall partly off it, and their regions are
    /// clipped like any other (or dropped, where they miss it).
    fn trace_contacts(&self, trace: &RefineTrace) -> Result<Vec<ContactRegion>, ParseError> {
        for end in trace.ends {
            self.on_plane("'contact trace'", end)?;
        }
        if trace.diagonal {
            return Ok(vec![self.diagonal_trace_contact(trace)?]);
        }
        Ok(trace
            .lines(self.axis1)
            .iter()
            .filter_map(|refine| self.refine_region(refine))
            .collect())
    }

    /// The decay rectangle a diagonal `contact trace` stands for under
    /// `--fasthenry-compat` (issue #157): the trace's bounding box padded by
    /// `3w/2` on every side, with cells `(w/2)·s^min(|tan θ|, |cot θ|)` on
    /// both axes — `θ` being the trace's angle in the plane's own frame.
    /// `min(|tan θ|, |cot θ|)` is `min(|dx|,|dy|)/max(|dx|,|dy|)`, which is
    /// the same whichever global axis the plane's x runs along and is
    /// mirror-symmetric (30° and 60° agree). The cell is capped at half the
    /// rectangle's narrower width so a large `scale_factor` cannot make the
    /// decay law degenerate. No outward limit, like `contact rect`.
    fn diagonal_trace_contact(&self, trace: &RefineTrace) -> Result<ContactRegion, ParseError> {
        let (a, b) = (trace.ends[0], trace.ends[1]);
        let span = [(b[0] - a[0]).abs(), (b[1] - a[1]).abs()];
        let ratio = span[0].min(span[1]) / span[0].max(span[1]);
        let pad = 3.0 * trace.width / 2.0;
        let global_widths = [span[0] + 2.0 * pad, span[1] + 2.0 * pad];
        let cell = (trace.width / 2.0 * trace.scale.powf(ratio))
            .min(global_widths[0].min(global_widths[1]) / 2.0);
        let decay = DecayRect {
            centre: [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0, a[2]],
            // Plane coordinates (an involution of the global pair).
            widths: self.plane_pair(global_widths),
            cell: [cell, cell],
            limit: [None, None],
        };
        self.decay_contact("'contact trace'", &decay)
    }

    /// The region a refinement line asks for: the segment's bounding box,
    /// padded by half a requested cell each side, cut into cells no coarser
    /// than that cell and graded outward at the reader's default ratio 2 —
    /// or `None` when the background mesh already meets the request on both
    /// axes, or the region misses the plane entirely. See the module
    /// documentation for why the box is exact, not a compromise, on this
    /// engine's tensor-product mesh.
    ///
    /// An axis the background mesh already meets is *not* banded around the
    /// request: it spans the whole plane at the plane's own cell count, so
    /// that axis's cell edges are exactly the ones it has without the
    /// clause (issue #116). A band of exactly that shape adds no resolution,
    /// and the mesher drops it before merging bands, so it cannot widen a
    /// genuinely finer refinement elsewhere on the axis across the whole of
    /// it — see `fasterhenry::plane` § *A band that is not a refinement*
    /// (issue #124).
    fn refine_region(&self, refine: &RefineLine) -> Option<ContactRegion> {
        // The requested cell is a pair in the plane's own coordinate system;
        // the region is global. See `PlaneFrame::plane_pair`.
        let requested = self.plane_pair(refine.cell);
        let mut region = ([0.0f64; 2], [0.0f64; 2]);
        let mut region_cells = [0usize; 2];
        let mut already_met = true;
        for (axis, count) in region_cells.iter_mut().enumerate() {
            // A request at or above the background cell is already met by
            // the background mesh (no cell is ever coarser than it), so it
            // is clamped there: a refinement must never coarsen the plane.
            let background = self.background(axis);
            if requested[axis] >= background * (1.0 - 1e-9) {
                // Clamped: that axis is left exactly as the plane meshes
                // it. Bounding a band to the request's own coordinate
                // would still cut a graded band into it unless the
                // coordinate happened to land on a background grid line
                // (issue #116), so the band spans the whole plane at the
                // plane's own cell count instead — the background mesh,
                // edge for edge. The mesher recognises a band of that
                // shape as the no-op it is and drops it rather than
                // merging it with the axis's real refinements (#124).
                region.0[axis] = self.lo[axis];
                region.1[axis] = self.hi[axis];
                *count = self.cells[axis];
                continue;
            }
            already_met = false;
            let cell = requested[axis];
            let (a, b) = (refine.ends[0][axis], refine.ends[1][axis]);
            region.0[axis] = a.min(b) - cell / 2.0;
            region.1[axis] = a.max(b) + cell / 2.0;
            *count = cells_no_coarser_than(region.1[axis] - region.0[axis], cell);
        }
        // Only a trace's side lines can miss the plane entirely (every
        // other locus has its ends on the footprint): such a region
        // refines no cell of this plane, so it is dropped rather than
        // handed to the library, which rejects a region off the plane.
        let off_plane = (0..2).any(|axis| {
            region.1[axis].min(self.hi[axis]) - region.0[axis].max(self.lo[axis])
                <= contact_slack(self.lo[axis], self.hi[axis])
        });
        (!already_met && !off_plane)
            .then(|| ContactRegion::new(region.0, region.1, region_cells, 2.0))
    }

    /// An in-plane node must lie on the plane and in its slab.
    fn check_node(&self, name: &str, position: [f64; 3]) -> Result<(), ParseError> {
        if !self.contains(position) {
            return Err(err(
                self.line,
                format!(
                    "in-plane node '{name}' at ({}, {}) metres is outside ground plane '{}'",
                    position[0], position[1], self.head
                ),
            ));
        }
        self.in_slab(&format!("in-plane node '{name}'"), position)
    }
}

/// `x1` … `z3` as `(point index, axis)`; `None` for any other key.
fn corner_slot(key: &str) -> Option<(usize, usize)> {
    let bytes = key.as_bytes();
    if bytes.len() != 2 {
        return None;
    }
    let axis = match bytes[0] {
        b'x' => 0,
        b'y' => 1,
        b'z' => 2,
        _ => return None,
    };
    let point = match bytes[1] {
        b'1' => 0,
        b'2' => 1,
        b'3' => 2,
        _ => return None,
    };
    Some((point, axis))
}
