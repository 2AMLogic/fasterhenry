//! Reader for the FastHenry `.inp` deck format — a public, documented file
//! format — restricted to the subset documented below.
//!
//! # Clean-room note
//!
//! The `.inp` deck format is a published file format, and a file format is
//! not code; this parser is written from the public format description and
//! from self-authored example decks only. No FastHenry or FastCap source,
//! text, or tables were consulted, in keeping with the repository's
//! clean-room rule (see `CONTRIBUTING.md`).
//!
//! # Supported subset
//!
//! | Line | Meaning |
//! |------|---------|
//! | `.units km\|m\|cm\|mm\|um\|in\|mils` | Length unit for every coordinate and dimension (`mil` also accepted) |
//! | `.default <field>=<v> …` | Defaults for later lines: `x`, `y`, `z`, `w`, `h`, `nwinc`, `nhinc`, `rw`, `rh`, `wx`, `wy`, `wz`, `sigma` or `rho` |
//! | `N<name> [x]=<v> [y]=<v> [z]=<v>` | Node; each coordinate falls back to its `.default` |
//! | `E<name> N<a> N<b> [field]=<v> …` | Segment between two nodes; fields as for `.default` minus `x`/`y`/`z`, plus `group=<name>` |
//! | `.external N<+> N<-> [name]` | A port: current in at `N<+>`, out at `N<->`, labelled `name` (extension; default `<+>/<->`) |
//! | `.freq fmin=<v> fmax=<v> ndec=<n>` | Frequency sweep in hertz (see below) |
//! | `G<name> x1=… y1=… z1=… x2=… y2=… z2=… x3=… y3=… z3=… thick=… seg1=… seg2=… [sigma=\|rho=] [nhinc=]` | Ground plane, FastHenry corner-point form (see below) |
//! | `G<name> x1 y1 z1 x2 y2 z2 t [nx=] [ny=] [nhinc=] [sigma=\|rho=]` | Ground plane, extension form: extent, top surface `z`, thickness `t` down, `nx × ny` cells; conductivity falls back to `.default` |
//! | `.hole G<name> x1 y1 x2 y2` | Rectangular hole in that plane's footprint |
//! | `.contact G<name> x1 y1 x2 y2 [nx=] [ny=] [ratio=]` | Contact region: refine that rectangle to `nx × ny` cells, decaying outward by `ratio` |
//! | `.equiv N<a> N<b> [N<c> …]` | Electrically join two or more nodes into one |
//! | `.couples all \| <group> <group> …` | Which segment groups couple; default (no line) is all pairs |
//! | `.end` | End of deck (required) |
//!
//! Lines beginning with `*` are comments; a line beginning with `+`
//! continues the previous line. Directives are case-insensitive, and so are
//! node names (`N1`, `n1`), wherever they appear — node and in-plane node
//! declarations, segment endpoints, `.external` and `.equiv` (issue #156;
//! see the `# Semantics` section).
//! Whitespace around `=` is insignificant: `x = 1`, `x= 1` and `x =1` read
//! as `x=1` (a dangling `x=` with no value is still an error).
//! Conductivity is given either as `sigma=` or as its reciprocal, the
//! resistivity `rho=` (which must be positive); naming both on one line —
//! continuation lines included — is an error, while a per-line value in
//! either form overrides a `.default` in either form. A segment or plane
//! with no conductivity from its line or `.default` is an error, unless
//! [`ParseOptions::fasthenry_compat`] is set: then it is copper, 5.8e7 S/m
//! *physical* (independent of `.units`), with a [`ParseWarning`].
//!
//! Where this reader knowingly departs from the public format description —
//! `.title` as an explicit directive rather than an always-ignored first
//! line (unless [`ParseOptions::fasthenry_compat`] is set; see
//! [`parse_with_options`]), `.units` being mandatory, `.end` rejecting trailing content — the
//! reasoning is recorded field by field in
//! [`docs/fasthenry-compat.md`](https://github.com/2AMLogic/fasterhenry/blob/main/docs/fasthenry-compat.md),
//! alongside every directive this reader does and does not accept.
//!
//! # Ground planes: two `G` grammars
//!
//! A `G` statement may be written either way, and a deck may mix them; the
//! two are told apart by the shape of the first token after the name (a
//! bare number starts the extension form, `x1=…` the corner-point form),
//! never by a deck-wide mode. Both produce the same
//! [`fasterhenry::plane::GroundPlane`], so `.hole`, `.contact`, `.equiv`
//! and endpoint landing behave identically whichever form declared the
//! plane.
//!
//! ## FastHenry corner-point form
//!
//! ```text
//! G<name> x1=… y1=… z1=… x2=… y2=… z2=… x3=… y3=… z3=…
//! +       thick=… seg1=… seg2=… [sigma=…|rho=…] [nhinc=…]
//! +       N<name> (x, y, z) …
//! +       hole rect (x1, y1, z1, x2, y2, z2) …
//! +       hole point (x, y, z) …
//! +       hole circle (x, y, z, r) …
//! +       contact rect (x, y, z, xwidth, ywidth, xcell, ycell) …
//! +       contact rect (x1, y1, z1, x2, y2, z2) …
//! +       contact decay_rect (x, y, z, xwidth, ywidth, xcell, ycell, xmaxcell, ymaxcell) …
//! +       contact point (x, y, z, xcell, ycell) …
//! +       contact line (x0, y0, z0, x1, y1, z1, xcell, ycell) …
//! +       contact equiv_rect N<name> (x, y, z, xwidth, ywidth) …
//! +       contact connection N<name> (x, y, z, xwidth, ywidth, ratio) …
//! ```
//!
//! * **The three corner points** give one corner and its two neighbours:
//!   `p1 → p2` is the first edge (cut into `seg1` cells), `p2 → p3` the
//!   second (`seg2` cells). This engine's plane is an axis-aligned
//!   rectangle parallel to the xy plane, so `z1 = z2 = z3` is required and
//!   each edge must run along x or y; a tilted or rotated plane is
//!   rejected by name rather than silently squared off.
//! * **`thick=`** is the thickness, and the corner points give the plane's
//!   **mid-thickness** surface — as a segment's nodes give its axis. The
//!   extension form instead names the **top** surface, so the same plane is
//!   `z1 = z_mid + thick/2` there.
//! * **`seg1`/`seg2`** become the background cell counts of this engine's
//!   cell-centre mesh (`nx`/`ny`). The mesh itself is this project's own
//!   PEEC discretization, not FastHenry's panel mesh (see the
//!   `fasterhenry::plane` module documentation), so equal cell counts mean
//!   equal resolution, not an identical node set. The `contact
//!   initial_grid` / `contact initial_mesh_grid` clauses below set this
//!   same pair, and a statement giving both is an error.
//! * **The plane's own coordinate system.** `p1` is its origin, the vector
//!   `p1 → p2` its x-direction and `p2 → p3` its y-direction — the frame the
//!   public description defines for a corner-point plane, and the frame it
//!   then states the `contact` clauses' cell sizes in. So every `x…`/`y…`
//!   pair of *lengths* in the clauses below is read along those two edges
//!   rather than along global x and y: `contact point`'s and `contact
//!   line`'s `xcell`/`ycell`, `contact decay_rect`'s `xwidth`/`ywidth`,
//!   `xcell`/`ycell` and `xmaxcell`/`ymaxcell`, `contact equiv_rect`'s and
//!   `contact connection`'s `xwidth`/`ywidth`, and — as its own entry below
//!   already says — `contact initial_grid`'s two counts. On a plane whose
//!   `p1 → p2` edge runs along global **y**, `xcell` is therefore the cell
//!   size across global y, and an anisotropic request is not transposed
//!   (issue #118; `docs/fasthenry-compat.md` records the evidence). It is
//!   the same convention `seg1`/`seg2` already follow, and for the usual
//!   plane — `p1 → p2` along global x, as every public example writes it —
//!   the two readings coincide.
//!
//!   **Coordinates are not relative.** Every `(x, y, z)` in the statement's
//!   body — in-plane nodes, holes, and the contact clauses' points, ends and
//!   rectangle centres — is an ordinary global deck coordinate, checked
//!   against this plane's footprint and slab. `p1` is the origin of a frame
//!   used for *directions* and for the `initial_mesh_grid` cell numbering,
//!   not an offset to add.
//! * **`sigma=`** is per deck unit exactly as elsewhere, and so is its
//!   reciprocal **`rho=`**, which this form takes on the statement too;
//!   naming both on one statement — continuation lines included — is an
//!   error, and giving neither falls back to the `.default` conductivity
//!   (`.default sigma=` or `.default rho=`). **`nhinc=`** cuts every bar of
//!   the plane into that many filaments through the thickness.
//! * **`N<name> (x, y, z)`** declares an in-plane node. It is an ordinary
//!   deck node that belongs to this plane: reference it from a segment or
//!   `.external`, or join it to a segment node with `.equiv`, and the
//!   connection lands on the nearest live cell-centre node of *that* plane
//!   — whichever side `.equiv` named first. Joining in-plane nodes of two
//!   *different* planes is rejected (connect the planes with a segment).
//! * **`hole rect (x1, y1, z1, x2, y2, z2)`** takes **two opposite
//!   corners** and maps onto [`fasterhenry::plane::Hole::Rect`]. The `z`
//!   coordinates are redundant for a plane parallel to xy, but are checked
//!   against the plane's own slab so a rectangle meant for another plane
//!   cannot land here silently — as they are for every `hole` / `contact`
//!   clause below.
//! * **`contact rect`** maps onto [`fasterhenry::plane::ContactRegion`],
//!   and is read in **either of two spellings, told apart by value count**
//!   (issue #95; the decision and its reasoning are in
//!   `docs/fasthenry-compat.md`):
//!     * **seven values**, `(x, y, z, xwidth, ywidth, xcell, ycell)` — the
//!       documented form, and the same centre-and-widths shape of argument
//!       list `contact point`, `contact line`, `contact decay_rect` and
//!       `contact equiv_rect` use: the rectangle's **centre**, its **full
//!       widths** about that centre, and the largest cell wanted
//!       **inside** it. It is exactly `contact decay_rect` without the
//!       outward limits, so it is read as one with both `maxcell`s at the
//!       "no limit" sentinel — every rule in the `decay_rect` bullet below
//!       (the per-axis cell count, the documented decay law, `cell` smaller
//!       than `width`) holds here too;
//!     * **six values**, `(x1, y1, z1, x2, y2, z2)` — two opposite corners
//!       as `hole rect` spells them, this reader's own extension, refined
//!       to 2 × 2 fine cells at ratio 2 (use the seven-value form, or
//!       `.contact`, to choose other values).
//!
//!   The two are one clause, not two: the seven-value form at `xcell =
//!   xwidth/2`, `ycell = ywidth/2` is ratio 2 over 2 × 2 cells, so
//!   `contact rect (5, 3, 0, 2, 2, 1, 1)` and `contact rect (4, 2, 0, 6,
//!   4, 0)` are the same region. Any other value count is a line-numbered
//!   error naming both spellings.
//! * **`contact decay_rect`** maps onto a
//!   [`fasterhenry::plane::ContactRegion`] too — the shape that bounds how
//!   coarse its outward decay may grow, which no other contact shape
//!   states. Its nine
//!   values are the rectangle's **centre** `(x, y, z)`, its **full
//!   widths** `xwidth`/`ywidth` about that centre, the largest cell wanted
//!   **inside** it (`xcell`/`ycell`) and the largest cell its outward
//!   decay may grow to (`xmaxcell`/`ymaxcell`, negative for no limit). All
//!   three pairs run along the plane's own axes (`p1 → p2` first), as above.
//!   Each axis is read on its own:
//!     * the fine cells are the fewest whose extent is no larger than that
//!       axis's `cell` — `ceil(width / cell)`, so 2 mm at `cell=1` is 2
//!       cells and at `cell=0.1` is 20;
//!     * the cells outside grow geometrically by `1/(1 − cell/width)` per
//!       cell, the documented decay law, until they reach the plane's
//!       background cell. `cell` must therefore be smaller than `width`
//!       (the ratio is otherwise not a ratio at all), and a `cell` equal
//!       to half the width is the familiar ratio 2. Under
//!       [`ParseOptions::fasthenry_compat`] a `cell` at or above `width`
//!       is instead clamped to 0.99 × `width` on that axis, as FastHenry
//!       does, with one line-numbered warning per clamped axis (issue
//!       #145); a `cell` ≤ 0 is an error in both modes;
//!     * a positive `maxcell` **finer** than the plane's own background
//!       cell is rejected by name: this engine's grading levels off *at*
//!       the background cell, so honouring a tighter limit would need a
//!       finer plane (raise `seg1`/`seg2`), not a quietly coarser mesh.
//!       A limit at or above the background cell never binds, and a
//!       negative one asks for none.
//!
//!   `decay_rect` differs from the seven-value `contact rect` above in
//!   exactly its last two values, the outward limits: `contact decay_rect
//!   (x, y, z, xwidth, ywidth, xcell, ycell, -1, -1)` *is* `contact rect
//!   (x, y, z, xwidth, ywidth, xcell, ycell)`. Only `hole rect` (and
//!   `contact rect`'s six-value extension) names a rectangle by **two
//!   opposite corners** — the same rectangle written the other way, so
//!   `contact decay_rect (5, 3, 0, 2, 2, 1, 1, -1, -1)` and `contact rect
//!   (4, 2, 0, 6, 4, 0)` are one region.
//! * **`hole point (x, y, z)`** and **`hole circle (x, y, z, r)`** map onto
//!   [`fasterhenry::plane::Hole::Point`] and
//!   [`fasterhenry::plane::Hole::Circle`] (issue #98). A point removes
//!   exactly the one cell whose own extent — edges included — contains it;
//!   a point that lands exactly on a shared cell edge or corner is the
//!   documented tie, and removes every cell touching it rather than
//!   guessing a single winner. A circle removes every cell whose centre
//!   lies at or inside its radius `r` (a centre exactly on the circle is
//!   removed — a closed boundary, unlike `hole rect`'s open one). Both take
//!   the shape's own `z`, checked against the plane's slab like every other
//!   clause here.
//! * **A hole or contact rectangle wholly off the plane is accepted with a
//!   warning** (issue #105; the decision and its reasoning are in
//!   `docs/fasthenry-compat.md`). Its `z` is checked against the slab as
//!   above, but its **xy** is only tested for intersection with the plane's
//!   *closed* footprint, and a clause that misses it entirely raises one
//!   [`ParseWarning`] naming the clause, the plane and the clause's own
//!   physical (continuation) line:
//!     * `hole point` — the point is outside the footprint;
//!     * `hole circle` — the closed disc does not reach the footprint at
//!       all (a centre off the plane whose radius still reaches over an
//!       edge or corner is fine);
//!     * `hole rect`, `contact rect` (either spelling) and `contact
//!       decay_rect` — the rectangle does not intersect the footprint
//!       (partial overhang, or merely touching the boundary, is fine).
//!
//!   A hole like that removes nothing, exactly as before; a contact region
//!   like that refines nothing and is dropped rather than handed to the
//!   plane library, which rejects a region off the plane. The warning is
//!   only about *disjointness*: an in-footprint clause that happens to
//!   change nothing (a circle between cell centres, a hole inside another
//!   hole, a contact the background mesh already meets) raises none. The
//!   stricter clauses keep their errors — `contact point` / `line` /
//!   `trace` ends off the plane, and a `contact equiv_rect` or `contact
//!   connection` whose node is off the plane or that covers no live cell
//!   (so a `contact connection`'s decay half never reaches the warning).
//!   [`parse`] and [`parse_with_options`] discard warnings;
//!   [`parse_reporting`] and [`parse_with_options_reporting`] return them,
//!   and this module never prints one.
//! * **`hole user1` … `user7`** are rejected by name, on the statement's
//!   own line, and that rejection is **permanent** — not a shape awaiting
//!   implementation (issue #99; the decision and its reasoning are in
//!   `docs/fasthenry-compat.md`). A user-defined hole is a generator
//!   compiled into the tool itself: the deck carries a shape name and a
//!   value list whose meaning is stated nowhere in the deck, so there is no
//!   geometry here to read, and no amount of plane-model work would let
//!   this reader read one. The error names two alternatives instead: the
//!   declarative shapes above, and — for a shape none of them describe —
//!   building the plane through the library, where
//!   [`fasterhenry::plane::GroundPlane::mesh`] reports the exact cell
//!   centres the plane meshes to and a
//!   [`fasterhenry::plane::Hole::Point`] at each centre an arbitrary rule
//!   selects removes precisely those cells.
//! * **`contact point (x, y, z, xcell, ycell)`** and **`contact line (x0,
//!   y0, z0, x1, y1, z1, xcell, ycell)`** (issue #100) ask that every cell
//!   holding the point, or crossed by the line, be no larger than `xcell`
//!   along the plane's first edge and `ycell` along its second (the plane's
//!   own coordinate system, as above). Both map onto a
//!   [`fasterhenry::plane::ContactRegion`]:
//!     * the region is the locus's bounding box padded by half a requested
//!       cell on every side, cut into the fewest cells no larger than that
//!       cell — so a point is exactly **one** `xcell × ycell` cell centred
//!       on it (a via landing there snaps onto that cell's centre), a line
//!       along x is a one-cell-high strip reaching half a cell past each
//!       end, and a zero-length line is the point at its ends;
//!     * outside, the cells grade back to the background at ratio 2, the
//!       same default the six-value `contact rect` and `.contact` use:
//!       neither shape documents a decay of its own, and a tensor-product
//!       mesh has to return to the background cell somehow;
//!     * a requested cell at or above the plane's background cell is
//!       already met there (grading never grows a cell past the
//!       background cell), so that axis is clamped to the background cell
//!       rather than coarsened — and clamped means *untouched*: the band
//!       spans the whole plane on that axis at the plane's own cell
//!       count, so its edges are the background mesh's own whether or not
//!       the request's coordinate lands on a background grid line. A
//!       point or line met on both axes adds no region at all;
//!     * both ends are checked against the plane's slab and footprint, on
//!       the statement's own line.
//!
//!   A **diagonal** line refines its whole padded bounding box, not a
//!   band along the diagonal. That is the exact cost of this engine's
//!   tensor-product mesh rather than an approximation of the request: a
//!   refined band on one axis spans the plane on the other (see the
//!   `fasterhenry::plane` module documentation), so any refinement that
//!   covers the line — a chain of small rectangles along it included —
//!   produces these same x- and y-bands, and their crossing is the box. A
//!   line running `Lx` by `Ly` therefore costs about `(Lx/xcell) ·
//!   (Ly/ycell)` fine cells where a mesh free to follow it would need
//!   about `Lx/xcell + Ly/ycell`; an axis-aligned line costs nothing
//!   extra. The request itself is always honoured, overlapping regions
//!   included: merged bands keep their finest cell.
//! * **`contact trace (x0, y0, z0, x1, y1, z1, trace_width,
//!   scale_factor)`** (issue #110) refines the plane under a trace whose
//!   *projection* onto the plane runs from `(x0, y0)` to `(x1, y1)` —
//!   finely across the trace, not along it. Source: the public memo
//!   *Nonuniformly Discretized Reference Planes in FastHenry 3.0* (M.
//!   Kamon, 10 October 1996, section "Grouped contact utilities"), which
//!   describes the utility as a handful of `contact line` refinements
//!   keeping the cells under the trace no bigger than `trace_width/2`
//!   across it and the cells beside it no bigger than `trace_width`, and
//!   spells the lines out in a worked example along x. For a trace of length `L` and width `w` along
//!   x, it is exactly these five `contact line`s (along y, the same with
//!   the axes swapped):
//!     * at `y`, `y + w/2` and `y − w/2`, cells `(L, w/2)`;
//!     * at `y + 3w/2` and `y − 3w/2`, cells `(L, w)`.
//!
//!   The along-trace cell is the trace's own length, so once that reaches
//!   the background cell the trace adds no refinement along itself; each
//!   line then maps onto a region exactly as `contact line` does above
//!   (clamping included). The memo states that `scale_factor` has no
//!   effect on a trace parallel to x or y, so here it is only checked to
//!   be positive. The clause carries no `x…`/`y…` pair of its own — one
//!   `trace_width`, and a direction taken from its ends — and its expansion
//!   is symmetric in the two axes, so the plane-coordinate convention above
//!   leaves it alone: rotating the plane rotates the trace with it
//!   (issue #118). Both ends are checked against the plane's slab and
//!   footprint on the statement's own line; the side lines are not — the
//!   deck named the trace, not them — so beside a trace along the plane's
//!   edge they are clipped to the plane (or dropped, where they miss it)
//!   instead. A zero-length trace has no direction to refine across and is
//!   an error naming `contact point` instead.
//!
//!   A trace **not parallel to x or y** is, under `--fasthenry-compat`
//!   only, approximated (issue #157): its bounding box, padded by `3w/2` on
//!   every side, is refined like a `contact rect` with cells
//!   `(w/2)·scale_factor^min(|tan θ|, |cot θ|)` (θ in the plane's frame, so
//!   30° and 60° mirror each other), with a line-numbered warning that this
//!   approximates FastHenry's staircase refinement. Natively it is rejected
//!   by name, on the statement's own line, and the rejection is a decision
//!   rather than deferred work (see `docs/fasthenry-compat.md`, "Decision: a diagonal
//!   `contact trace` is rejected"): the same memo says the cells under a
//!   diagonal trace are magnified by `scale_factor^|tan θ|` (θ from the x
//!   axis) and, a paragraph earlier, that the magnification runs from 1 to
//!   `scale_factor` as θ goes from 90° to 45° — which disagree for every
//!   angle past 45° — and it never says where a diagonal trace's side
//!   lines go or what along-trace cell its lines ask for. The error names
//!   `contact line` instead, with which a deck states the cell outright.
//! * **`contact equiv_rect N<name> (x, y, z, xwidth, ywidth)`** declares a
//!   *contact area*: the rectangle — centre and full widths, as
//!   `decay_rect` spells it, and like `decay_rect`'s widths measured along
//!   the plane's own axes — is tied to one node, named here, so a deck
//!   can `.equiv` an external node onto a whole landing pad instead of a
//!   point (issue #101). It maps onto
//!   [`fasterhenry::plane::Equipotential`]: every live cell centre inside
//!   the rectangle (its boundary included) shares a single node, the bars
//!   that ran between those cells are not built, and the bars crossing the
//!   patch's boundary end on that one node — see the
//!   [`fasterhenry::plane`] module documentation for exactly what the tie
//!   does to the mesh. The node itself is an ordinary deck node: name it
//!   from `.external`, from a segment, or join it with `.equiv`, and the
//!   whole joined set lands on the patch (an `.equiv` set holding both a
//!   contact area and a plain in-plane node of the same plane lands on the
//!   *area* — attaching to the nearest single cell instead would throw away
//!   the very thing the clause declared). Its name follows the same rule as
//!   an in-plane node's — it starts with `N` — and a rectangle catching no
//!   live cell centre is an error naming the plane, not a silent landing on
//!   a neighbouring cell.
//! * **`contact connection N<name> (x, y, z, xwidth, ywidth, ratio)`** is
//!   the documented shorthand for that same rectangle tied *and* refined:
//!   exactly a `contact equiv_rect` over it plus a `contact decay_rect`
//!   whose cells are `xwidth/ratio` and `ywidth/ratio` with no decay limit
//!   (issue #101). `ratio` must be greater than 1 — it is what the widths
//!   are divided by, so 1 or less asks for a cell as wide as the rectangle
//!   and grades nothing. Writing the two clauses out by hand gives exactly
//!   the same deck; the pairing matters because a tie is only as good as the
//!   mesh under it, and the `decay_rect` is what puts cells inside the
//!   rectangle for it to tie.
//! * **`contact initial_grid (n1, n2)`** sets the plane's *initial*
//!   discretization, and it is the statement `seg1`/`seg2` already make:
//!   `n1` cells along `p1 → p2` and `n2` along `p2 → p3` (issue #113). That
//!   is the equivalence the clause's public description states outright —
//!   `seg1=10 seg2=12` may be replaced by `contact initial_grid (10,12)` —
//!   and the same description's worked example only comes out square-celled
//!   read that way, so the reader maps it rather than guessing: a
//!   transposition would silently mesh every non-square plane the wrong way
//!   round. Because the two clauses say the same thing, a statement giving
//!   both is a line-numbered error rather than a race between them. The
//!   description also calls `n1` a count of *rows*; `docs/fasthenry-compat.md`
//!   records why that word does not overturn the mapping.
//! * **`contact initial_mesh_grid (n1, n2)`** is that same initial grid with
//!   the documented checkerboard of holes punched into it: "every cell that
//!   has an even value for both of its indices where the numbering is from
//!   the top left" — so, with the cells numbered from 1 at the plane's own
//!   origin (its `p1` corner) along each axis, every cell whose two indices
//!   are both even. Each such cell is cut by a
//!   [`fasterhenry::plane::Hole::Rect`] over the cell's own rectangle: on
//!   the initial grid that is the same cut a `hole point` at the centre
//!   makes, but the grid is *initial*, and a later `contact` clause may
//!   refine that region — the documented hole is the whole square, not
//!   whichever smaller cell the refinement leaves under the centre. An axis
//!   with a single cell has no even index and so no hole.
//! * Every other documented shape is **rejected by name** too, on the
//!   statement's own line: this engine's holes are rectangles, points or
//!   circles and its contacts rectangles, points, lines, axis-aligned
//!   traces or tied areas, and
//!   a shape whose semantics have not been stated and tested must not be
//!   quietly approximated by one of those. Unlike the user-defined holes,
//!   these have a public meaning, and each is rejected for its own stated
//!   reason:
//!     * `contact trace` **not parallel to x or y** (natively; compat
//!       approximates it, issue #157) — see its own entry
//!       above (issue #110: the public description of the diagonal case
//!       does not determine the cell size);
//! * **`contact circle` is rejected by name as well — and it is not a
//!   documented shape at all** (issue #109). The public description of the
//!   `contact` family names the simple refinement utilities `point`,
//!   `line`, `rect` and `decay_rect`, the contact-*area* utility
//!   `equiv_rect`, the grouped `connection` and `trace` built on them, and
//!   the `initial_grid`/`initial_mesh_grid` pair that pre-divides the
//!   plane; `circle` is a **hole** shape (`hole circle (x, y, z, r)`), not
//!   a contact one.
//!   So there is no argument list to pin, nothing in the deck says what a
//!   `contact circle`'s values would mean, and the rejection stands unless
//!   documentation for such a utility surfaces — it is not work awaiting an
//!   implementation here.
//!
//!   The geometry is not what is missing. A disc needs no new shape on this
//!   mesh: a refined x-band spans the plane in y and a y-band spans it in
//!   x, so *any* refinement that covers a disc produces the disc's
//!   bounding-square bands — exactly the argument the diagonal `contact
//!   line` above rests on. `contact decay_rect (x, y, z, 2r, 2r, xcell,
//!   ycell, xmaxcell, ymaxcell)` over that bounding square is therefore the
//!   whole of what a `contact circle` could mean here, at the same cost
//!   (the square's corners are refined too, the disc's `4/π` overhead) —
//!   widen each width by its own cell, as `contact point` pads by half a
//!   cell on each side, to keep the cells grazing the rim fine as well. The
//!   error says exactly that rather than leaving the reader to work it out.
//! * **`file=`** names the plane's nonuniform-discretization *hierarchy*
//!   file — an input, not a dump of the finished mesh — and `file=NONE`
//!   says there is no such file: the hierarchy is a single root cell,
//!   discretized at run time from the statement's own clauses (issue #122).
//!   That is the only case this reader ever has, so `file=NONE` is accepted
//!   as the no-op it is (matched without regard to case) and the documented
//!   `file=NONE contact initial_grid (n1, n2)` spelling reads as written; a
//!   *named* file is rejected by name, as the input this reader does not
//!   read.
//! * **`relx=` / `rely=` / `relz=`** (default 0) are the documented
//!   offset (User's Guide §1.3.9; issue #146): it is added to every
//!   in-plane coordinate the statement carries — each `N<name> (x, y, z)`
//!   node reference, each `hole` shape's points or centre, and each
//!   `contact` clause's points, ends or centre — but **not** to the corner
//!   points `x1…z3`, so the mesh is unchanged while what lands on it moves.
//!   A deck with `relx=0.3` reads exactly as the same deck with those
//!   coordinates written 0.3 larger. Only coordinates move: widths, cell
//!   sizes and radii do not. The keys apply wherever they stand in the
//!   statement (a `relx` after the clauses still moves them), and a
//!   repeated key's last value wins for every point. A `relz` that lifts a
//!   clause out of the plane's slab is the same error it would be written
//!   out. Under [`ParseOptions::fasthenry_compat`], one empty coordinate
//!   field in a node reference (`N1 (, 10.1, 10.1)`) reads as 0 before the
//!   offset, with a warning; natively it is an error, and two empty fields
//!   are an error in both modes.
//! * The remaining documented plane parameters are rejected by name too,
//!   each with the reason and the alternative: `rh` (plane filaments are
//!   uniform). Nothing on a `G` statement is silently ignored.
//! * **`segwid1`/`segwid2`** (the documented meshed plane) cap the width of
//!   the bars parallel to p1→p2 and to p2→p3 at `min(segwid, cell width
//!   across the bar)`; the mesh and bar count are unchanged. A value above
//!   the spacing warns and the full width is used. On a nonuniform plane
//!   (`file=NONE`, `contact initial_grid`, any `contact` clause) they are
//!   an error natively and ignored with a warning under
//!   [`ParseOptions::fasthenry_compat`].
//!
//! # Semantics
//!
//! * **Units are mandatory.** A deck without an explicit `.units` line is
//!   rejected rather than silently assuming a default, so a missing unit can
//!   never scale a result by a factor of 10 or 100. The unit is
//!   case-insensitive: `km` (10³ m), `m`, `cm`, `mm`, `um` (10⁻⁶ m), `in`
//!   (0.0254 m) or `mils` (10⁻³ in; `mil` is a synonym). Lengths
//!   (coordinates, `w`, `h`) scale with the unit; **conductivity and
//!   resistivity are per deck unit** — `sigma=5.8e4` under `.units mm` is
//!   copper (5.8e4 S/mm = 5.8e7 S/m), and so is `rho=1.7241e-5`
//!   (Ω·mm = 1.7241e-8 Ω·m). `rho=r` is exactly `sigma=1/r`. Under
//!   [`ParseOptions::fasthenry_compat`] (issue #144) a missing `.units` is
//!   metres with a [`ParseWarning`]; `.units` may repeat, each applying
//!   from its own line onward (a value already read — `.default` fields
//!   included — keeps the unit it was written in); and the long spellings
//!   FastHenry reads correctly (`meter(s)`, `metre(s)`, `kilometer(s)`,
//!   `kilometre(s)`, `inch`, `inches`) are accepted with a warning, while
//!   those it misreads (`millimeter…`/`milli…` as mils, `micron…`/
//!   `micrometer…` as metres) are an error naming the misreading.
//! * **`nwinc`/`nhinc` and `rw`/`rh` cut the cross-section into
//!   filaments.** `nwinc` filaments go across the width and `nhinc` across
//!   the height (default 1 each). `rw` and `rh` are the ratio of adjacent
//!   filament extents along the width and the height respectively, each
//!   axis independently: every filament is `rw` (or `rh`) times as wide
//!   (or high) as its neighbour one step nearer the conductor surface, so
//!   the thinnest filaments line both surfaces and the fattest fill the
//!   core — `nwinc=5 rw=2` cuts the width in the proportions 1:2:4:2:1, and
//!   `nwinc=4 rw=3` in 1:3:3:1. This is the library's graded
//!   discretization (`fasterhenry::discretize_graded_per_axis`), per
//!   segment. A ratio must be at least 1 (1 is a uniform axis; a ratio
//!   below 1, coarsening *toward* the surface, is rejected rather than
//!   guessed at), and it has no effect on an axis with a single filament.
//!   **An omitted ratio means a uniform axis** (ratio 1): this reader's
//!   long-standing behaviour, kept so that a deck without `rw`/`rh` solves
//!   exactly as before. Set `rw`/`rh` explicitly (on the segment or in
//!   `.default`) to request a graded grid.
//! * **`wx`/`wy`/`wz` orient the cross-section.** Together they are a
//!   vector along the segment's *width* (dimensionless: it is not scaled by
//!   `.units`, and need be neither normalized nor exactly perpendicular to
//!   the segment — only its component perpendicular to the centreline
//!   counts). The height then runs along `length × width`. As soon as one
//!   component is given (on the segment or in `.default`), the vector is
//!   explicit and any component given nowhere is 0; each component falls
//!   back to its own `.default`. A zero vector, or one parallel to the
//!   segment, fixes no orientation and is an error on the `E` line. Without
//!   any of the three, the default rule applies: the width lies in the x–y
//!   plane, perpendicular to the segment (`+x` for a segment along z) —
//!   see `fasterhenry::Segment::basis`.
//! * **`.freq fmin fmax ndec`** samples `ndec` points per decade,
//!   log-spaced: `f(k) = fmin · 10^(k/ndec)` for `k = 0 … n−1`, with
//!   `n = floor(ndec · log10(fmax/fmin)) + 1`; `fmin` is always the first
//!   point and `fmax` is reached when the decades divide evenly. `ndec`
//!   need not be an integer (the public User's Guide says so): any
//!   `ndec > 0` is accepted, so `fmin=1e3 fmax=1e7 ndec=0.5` solves 1e3,
//!   1e5 and 1e7 Hz. Where `k/ndec` is a whole number the point is the
//!   exact `fmin · 10^q`, so round decimal frequencies round-trip bitwise.
//!   The last point is the stepped one and is never clamped to `fmax`.
//!   `fmin = fmax` (any `ndec`) is the single-frequency case; `fmin = 0` is
//!   allowed only there (the DC solve). A negative `ndec` is an error in
//!   every mode. Under [`ParseOptions::fasthenry_compat`] (issue #154) a
//!   point is kept while `f(k) ≤ 1.001 · fmax` (so `fmin=1 fmax=9.995
//!   ndec=1` solves 1 and 10 Hz), and three otherwise-errors become
//!   warnings on the `.freq` line: an omitted `ndec` acts as 1, `ndec=0`
//!   becomes 0.01, and `fmin > fmax` gives an empty sweep (nothing to
//!   solve unless `--freq` overrides it).
//! * **Node names are case-insensitive** (User's Guide §1.1; issue #156).
//!   Every node name is folded to lowercase before it is matched, so `N3`
//!   declared and `n3` referenced are one node, and declaring `n1` after
//!   `N1` is a duplicate-name error — never two nodes. Names reach output
//!   lowercased (a port's default `<+>/<->` label); an explicit
//!   `.external` label is a label, not a node name, and is kept as written.
//!   There are no forward references: a segment endpoint, `.external` or
//!   `.equiv` naming a node first declared on a later line is an error.
//! * **`.equiv a b …`** joins its nodes into one electrical node. The first
//!   name in the list that is already **defined** is the canonical node,
//!   and every other defined name joins its class *where it stands*: a
//!   segment or port endpoint keeps the position of the node it names —
//!   before or after the directive, whichever name comes first — and the
//!   join reaches the solve as a tie between the nodes
//!   ([`Geometry::add_tie`](fasterhenry::geometry::Geometry::add_tie); issue
//!   #541). A defined node that nothing references gets no node, so no tie.
//!   A name **not yet defined** becomes a *pseudonym* for the first defined
//!   name (User's Guide §1.3.7), usable from then on as an endpoint or in
//!   `.external` like any node name, wherever it stands in the list; a list
//!   with no defined name is an error, and so is declaring a node under a
//!   name that is already a pseudonym. Naming one node twice (`.equiv x x`,
//!   or two names already joined) is an error, or under
//!   [`ParseOptions::fasthenry_compat`] a [`ParseWarning`] and a no-op. One
//!   exception to a join leaving every node in place: if any node in the
//!   joined set is an in-plane node, the whole set lands on that plane (see
//!   above), because joining a via's node to a plane node is what wires a
//!   deck into a plane and the result must not depend on the argument
//!   order.
//! * **`.couples` truncates, and defaults to truncating nothing.** Without a
//!   `.couples` line — and with `.couples all` — every pair of conductors is
//!   coupled, exactly as before. A `.couples g1 g2 …` line switches the deck
//!   into truncating mode and declares the listed groups mutually coupled (a
//!   clique: every listed group with every other). Every other pair of groups
//!   has its mutual inductance dropped without ever being computed. Segments
//!   take their group from `group=<name>` on the `E` line (case-sensitive,
//!   unlike node names: it is this reader's own extension, not a FastHenry
//!   name); untagged segments and ground planes share one default
//!   group. Naming a group no segment carries is an error, not a no-op.
//!   Truncation is a physical approximation — see the `fasterhenry::coupling`
//!   module documentation for when it is safe; groups closer than their own
//!   extent are reported on stderr.
//! * **Planes connect by landing**: a segment or port endpoint that lies
//!   within a plane's footprint and depth is snapped to the nearest live
//!   cell-centre node, wiring the segment into the plane mesh. Declare the
//!   plane before or after the segment — the assembly is order-independent.
//!   A landing that is a *pad* rather than a point is a contact **area**
//!   instead: `contact equiv_rect` (or its `contact connection` shorthand)
//!   names a rectangle of the plane, ties every cell inside it to one node,
//!   and lets the deck land on that (see the corner-point form above).
//! * **`.contact` grades the mesh under a landing.** A plane's `nx`/`ny`
//!   are its *background* resolution; every `.contact` rectangle is cut
//!   into `nx × ny` fine cells of its own (default `2 × 2`) and the cells
//!   outside it grow by `ratio` each (default `2`, `1` meaning no decay)
//!   until they reach the background cell. Put one under each via landing
//!   to resolve the current crowding there without paying for a fine mesh
//!   across the whole plane; grading is per axis, so a region refines a
//!   band across the plane in each direction (see the
//!   `fasterhenry::plane` module documentation for the cell-count
//!   formula). `.hole` and `.contact` both name a plane declared earlier
//!   in the deck, with the leading `G` optional.
//! * Everything else is rejected with an error carrying the line number.
//!   Deck-level problems that belong to no single line (missing `.units`, a
//!   ground-plane assembly failure) report line 0; a segment the geometry
//!   rejects is reported on its own `E` line.

use std::collections::HashMap;

use fasterhenry::coupling::Coupling;
use fasterhenry::geometry::{Geometry, Node, NodeId, Segment, SegmentDef, SegmentError};
use fasterhenry::mesh::Port;
use fasterhenry::plane::{ContactRegion, GroundPlane, Hole};
use fasterhenry::solve::{AxisGrading, Discretization, Subdivision};

mod plane_grammar;
use plane_grammar::parse_plane_statement;

#[cfg(test)]
use fasterhenry::plane::Equipotential;

/// A parsed `.inp` deck: everything [`fasterhenry::solve::solve`] needs.
#[derive(Clone, Debug, PartialEq)]
pub struct Deck {
    /// The deck's title, if any: its last `.title` directive, else (in
    /// [`ParseOptions::fasthenry_compat`] mode) its non-blank first line.
    pub title: Option<String>,
    /// Nodes, the segments between them and the `.equiv` ties joining
    /// nodes electrically, positions in metres.
    pub geometry: Geometry,
    /// Ports from `.external`, in deck order.
    pub ports: Vec<Port>,
    /// Filament subdivisions ([`Discretization::Uniform`] when every segment
    /// agrees, [`Discretization::PerSegment`] as soon as one differs, and
    /// [`Discretization::PerSegmentGraded`] as soon as any segment grades an
    /// axis with `rw`/`rh`).
    pub discretization: Discretization,
    /// Segment groups from `group=` and the couplings from `.couples`;
    /// [`Coupling::all_pairs`] for a deck that declares neither.
    pub coupling: Coupling,
    /// Frequencies in hertz from `.freq`.
    pub frequencies: Vec<f64>,
}

/// An `E` line pending assembly: its node slots, cross-section, optional
/// width direction, and the line it was declared on (for errors).
#[derive(Clone, Copy, Debug)]
struct SegmentSpec {
    a: usize,
    b: usize,
    width: f64,
    height: f64,
    sigma: f64,
    width_dir: Option<[f64; 3]>,
    line: usize,
}

/// A `G` line pending assembly: the plane, the name `.hole` / `.contact`
/// refers to, and the filament count its bars carry through the thickness.
#[derive(Clone, Debug)]
struct PlaneSpec {
    name: String,
    plane: GroundPlane,
    /// Filaments across each plane bar's thickness (`nhinc=`; 1 by default).
    nhinc: usize,
    /// `segwid1=`/`segwid2=` as caps on the bar width, in global axes:
    /// `[x-directed bars, y-directed bars]`, metres (`None`: full width).
    bar_width: [Option<f64>; 2],
}

/// An in-plane node awaiting assembly: the declared node slot it occupies,
/// the plane it belongs to, the equipotential patch it names (for a node a
/// `contact equiv_rect` / `contact connection` clause declared), its
/// declared position in metres, and the line it was declared on.
#[derive(Clone, Copy, Debug)]
struct PlaneNodeSpec {
    slot: usize,
    plane: usize,
    equipotential: Option<usize>,
    position: [f64; 3],
    line: usize,
}

/// The declared plane a `.hole` / `.contact` line names; the leading `G` is
/// optional (`.hole Gp` and `.hole p` both find `Gp`).
fn plane_named<'a>(
    planes: &'a mut [PlaneSpec],
    name: &str,
    directive: &str,
    line: usize,
) -> Result<&'a mut PlaneSpec, ParseError> {
    let wanted = name.strip_prefix(['g', 'G']).unwrap_or(name);
    planes
        .iter_mut()
        .find(|spec| spec.name[1..] == *wanted || spec.name == name)
        .ok_or_else(|| {
            err(
                line,
                format!("'{directive}' names unknown ground plane '{name}'"),
            )
        })
}

/// A parse error: what went wrong, and on which line (`0` = deck-level).
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("line {line}: {message}")]
pub struct ParseError {
    /// The 1-based line number the error was detected on, or 0 for
    /// deck-level problems.
    pub line: usize,
    /// What went wrong.
    pub message: String,
}

fn err(line: usize, message: impl Into<String>) -> ParseError {
    ParseError {
        line,
        message: message.into(),
    }
}

/// A parse **warning**: something the deck says that this reader accepts
/// but that is almost certainly not what was meant — today, a `hole` or
/// rectangular `contact` clause wholly outside its ground plane's
/// footprint (issue #105; see the [module documentation](self)), or, under
/// [`ParseOptions::fasthenry_compat`], a segment or plane defaulted to
/// copper for want of a conductivity (issue #142), an empty in-plane node
/// coordinate read as 0 (issue #146), or a `.equiv` naming one node twice
/// (issue #156).
///
/// A warning never changes the parsed [`Deck`]: [`parse`] and
/// [`parse_with_options`] discard them, and [`parse_reporting`] /
/// [`parse_with_options_reporting`] return them alongside the deck. This
/// module never prints one; the command-line binary does, on stderr.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParseWarning {
    /// The 1-based **physical** line of the clause the warning is about —
    /// the continuation (`+`) line it was written on, not the line its
    /// statement started on. A warning about a whole statement (a copper
    /// default) is on the line the statement starts on.
    pub line: usize,
    /// What the clause does not do, and why.
    pub message: String,
}

impl std::fmt::Display for ParseWarning {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "line {}: {}", self.line, self.message)
    }
}

/// The `.units` directive's length unit, as a factor to metres.
/// Case-insensitive, like every other directive; `mil` is accepted as a
/// synonym of the documented `mils`.
fn unit_factor(unit: &str, line: usize) -> Result<f64, ParseError> {
    match unit.to_ascii_lowercase().as_str() {
        "km" => Ok(1e3),
        "m" => Ok(1.0),
        "cm" => Ok(1e-2),
        "mm" => Ok(1e-3),
        "um" => Ok(1e-6),
        "in" => Ok(0.0254),
        "mils" | "mil" => Ok(25.4e-6),
        _ => Err(err(
            line,
            format!("unknown length unit '{unit}' (supported: {UNITS})"),
        )),
    }
}

/// The accepted `.units` spellings, for error messages.
const UNITS: &str = "km, m, cm, mm, um, in, mils";

/// [`unit_factor`] under [`ParseOptions::fasthenry_compat`] (issue #144):
/// also the long spellings FastHenry reads *correctly* — `meter(s)`,
/// `metre(s)`, `kilometer(s)`, `kilometre(s)`, `inch`, `inches` — each with
/// a [`ParseWarning`] naming the documented spelling. Spellings FastHenry
/// silently *misreads* are an error naming the misreading, so a deck that
/// FastHenry solves at the wrong scale is not solved at it here either:
/// `millimeter`/`millimetre`/`milli…` (FastHenry reads mils) and
/// `micron…`/`micrometer`/`micrometre…` (FastHenry reads metres).
fn compat_unit_factor(unit: &str, line: usize) -> Result<(f64, Option<ParseWarning>), ParseError> {
    let unknown = match unit_factor(unit, line) {
        Ok(factor) => return Ok((factor, None)),
        Err(error) => error,
    };
    let lower = unit.to_ascii_lowercase();
    let misread = |reads: &str, documented: &str| {
        err(
            line,
            format!(
                "'.units {unit}' is not a documented unit, and FastHenry misreads it as {reads}, which would scale every length wrongly; write '.units {documented}' (supported: {UNITS})"
            ),
        )
    };
    if lower.starts_with("milli") {
        return Err(misread("mils (2.54e-5 m)", "mm"));
    }
    if lower.starts_with("micron") || lower.starts_with("micromet") {
        return Err(misread("metres", "um"));
    }
    let (factor, documented) = match lower.as_str() {
        "meter" | "meters" | "metre" | "metres" => (1.0, "m"),
        "kilometer" | "kilometers" | "kilometre" | "kilometres" => (1e3, "km"),
        "inch" | "inches" => (0.0254, "in"),
        _ => return Err(unknown),
    };
    let warning = ParseWarning {
        line,
        message: format!(
            "'.units {unit}' is not one of the documented units ({UNITS}); reading it as '{documented}', as FastHenry does"
        ),
    };
    Ok((factor, Some(warning)))
}

/// Rejects a line that gives its conductivity both ways: `sigma=` and
/// `rho=` among the same line's `<field>=<value>` tokens.
fn one_conductivity(fields: &[&str], line: usize) -> Result<(), ParseError> {
    let has = |wanted: &str| {
        fields.iter().any(|token| {
            token
                .split_once('=')
                .is_some_and(|(key, _)| key.eq_ignore_ascii_case(wanted))
        })
    };
    if has("sigma") && has("rho") {
        return Err(err(
            line,
            "both sigma= and rho= on one line: give the conductivity one way (sigma = 1/rho)",
        ));
    }
    Ok(())
}

/// The conductivity FastHenry gives a segment or ground plane that names
/// none (on its line or via `.default`): copper, 5.8e7 S/m. Used only under
/// [`ParseOptions::fasthenry_compat`] (issue #142). It is a *physical*
/// value, independent of `.units` — unlike an explicit `sigma=`, which is
/// per deck unit — so it is stored as is, already in S/m.
const COPPER_SIGMA: f64 = 5.8e7;

/// The warning for a conductor given [`COPPER_SIGMA`] by default: `what` is
/// `"segment"` or `"ground plane"`, `line` the statement's own line.
fn copper_warning(what: &str, head: &str, line: usize) -> ParseWarning {
    ParseWarning {
        line,
        message: format!(
            "{what} '{head}' has no conductivity; using copper (5.8e7 S/m, FastHenry default)"
        ),
    }
}

/// Per-line field defaults set by `.default`; lengths are already scaled to
/// metres when stored, sigma (given directly or as `rho`) to S/m. Ratios and
/// width-direction components are dimensionless.
#[derive(Clone, Copy, Debug, Default)]
struct Defaults {
    x: Option<f64>,
    y: Option<f64>,
    z: Option<f64>,
    w: Option<f64>,
    h: Option<f64>,
    nwinc: Option<usize>,
    nhinc: Option<usize>,
    rw: Option<f64>,
    rh: Option<f64>,
    width_dir: [Option<f64>; 3],
    sigma: Option<f64>,
}

/// The fields `.default` accepts, for error messages.
const DEFAULT_FIELDS: &str = "x, y, z, w, h, nwinc, nhinc, rw, rh, wx, wy, wz, sigma, rho";

/// The fields an `E` line accepts, for error messages.
const SEGMENT_FIELDS: &str = "w, h, nwinc, nhinc, rw, rh, wx, wy, wz, sigma, rho, group";

/// Index of a width-direction component key (`wx`, `wy`, `wz`).
fn width_dir_axis(key: &str) -> Option<usize> {
    match key {
        "wx" => Some(0),
        "wy" => Some(1),
        "wz" => Some(2),
        _ => None,
    }
}

/// A filament grading ratio (`rw`/`rh`): the ratio of adjacent filament
/// extents, coarsening from the surface inward, so at least 1.
fn check_ratio(key: &str, value: f64, line: usize) -> Result<f64, ParseError> {
    if value <= 0.0 {
        return Err(err(
            line,
            format!("'{key}' must be positive (a ratio of adjacent filament extents), got {value}"),
        ));
    }
    if value < 1.0 {
        return Err(err(
            line,
            format!(
                "'{key}' must be ≥ 1, got {value}: filaments grow from the surface inward by this ratio (1 is uniform); coarsening toward the surface is not supported"
            ),
        ));
    }
    Ok(value)
}

/// The explicit width direction of a segment, if any component is set on the
/// line or in `.default`; unset components are 0. A zero vector is an error.
fn resolve_width_dir(
    components: [Option<f64>; 3],
    segment: &str,
    line: usize,
) -> Result<Option<[f64; 3]>, ParseError> {
    if components.iter().all(Option::is_none) {
        return Ok(None);
    }
    let direction = components.map(|component| component.unwrap_or(0.0));
    if direction.iter().all(|&component| component == 0.0) {
        return Err(err(
            line,
            format!(
                "segment '{segment}': width direction (wx, wy, wz) = (0, 0, 0) is the zero vector and fixes no orientation"
            ),
        ));
    }
    Ok(Some(direction))
}

/// A `<field>=<value>` token, keys lowercased.
fn parse_field(token: &str, line: usize) -> Result<(String, String), ParseError> {
    let (key, value) = token.split_once('=').ok_or_else(|| {
        err(
            line,
            format!("expected <field>=<value>, got '{token}' (supported: {DEFAULT_FIELDS})"),
        )
    })?;
    if key.is_empty() || value.is_empty() {
        return Err(err(line, format!("empty side of '{token}'")));
    }
    Ok((key.to_ascii_lowercase(), value.to_string()))
}

/// Rejoins `<field>=<value>` assignments that whitespace split apart:
/// `k = v`, `k= v` and `k =v` all become the one token `k=v`, as on `G`
/// lines (issue #141). The head word (`tokens[0]`) is never joined. A
/// dangling `k=` with no value before the end of the statement is left as
/// it is, so [`parse_field`] still reports it by name; so is a `k=` followed
/// by another assignment (`x= y=0`), rather than swallowing it.
fn join_assignments(tokens: &[&str]) -> Vec<String> {
    let mut joined: Vec<String> = Vec::with_capacity(tokens.len());
    for (index, &token) in tokens.iter().enumerate() {
        if index >= 2 {
            let last = joined.last_mut().expect("the head word was pushed");
            // `k=` waiting for its value, and this token is a plain value.
            if last.ends_with('=') && last.matches('=').count() == 1 && !token.contains('=') {
                last.push_str(token);
                continue;
            }
            // A key waiting for its `=` (`=` alone or `=v`).
            if token.starts_with('=') && !last.contains('=') {
                last.push_str(token);
                continue;
            }
        }
        joined.push(token.to_string());
    }
    joined
}

fn parse_number(text: &str, line: usize) -> Result<f64, ParseError> {
    let value = text
        .parse::<f64>()
        .map_err(|_| err(line, format!("'{text}' is not a number")))?;
    if !value.is_finite() {
        return Err(err(line, format!("'{text}' is not finite")));
    }
    Ok(value)
}

fn parse_count(text: &str, what: &str, line: usize) -> Result<usize, ParseError> {
    let value = text.parse::<usize>().map_err(|_| {
        err(
            line,
            format!("'{text}' is not a valid {what} (a whole number ≥ 1)"),
        )
    })?;
    if value < 1 {
        return Err(err(line, format!("{what} must be ≥ 1, got {value}")));
    }
    Ok(value)
}

/// The value side of a `<field>=<value>` pair: a length (scaled), a
/// conductivity (per deck unit, converted to S/m), a resistivity (per deck
/// unit, converted to a conductivity in S/m), a count, a dimensionless
/// ratio, or a (dimensionless) width-direction component.
fn parse_value(key: &str, value: &str, unit: f64, line: usize) -> Result<f64, ParseError> {
    match key {
        "sigma" => Ok(parse_number(value, line)? / unit),
        "rho" => {
            let rho = parse_number(value, line)?;
            if rho <= 0.0 {
                return Err(err(
                    line,
                    format!("rho (resistivity) must be > 0, got {value}"),
                ));
            }
            // `1/rho` first, then the unit, exactly as `sigma = 1/rho`
            // would be: the two spellings give bit-identical conductivities
            // whenever the deck's sigma is the correctly rounded 1/rho.
            Ok(1.0 / rho / unit)
        }
        "nwinc" | "nhinc" | "nx" | "ny" => Ok(parse_count(value, key, line)? as f64),
        "ratio" | "wx" | "wy" | "wz" => parse_number(value, line),
        "rw" | "rh" => check_ratio(key, parse_number(value, line)?, line),
        _ => Ok(parse_number(value, line)? * unit),
    }
}

/// Sets one default field, rejecting unknown keys with the field list.
fn set_default(
    defaults: &mut Defaults,
    key: &str,
    value: f64,
    line: usize,
) -> Result<(), ParseError> {
    match key {
        "x" => defaults.x = Some(value),
        "y" => defaults.y = Some(value),
        "z" => defaults.z = Some(value),
        "w" => defaults.w = Some(value.abs()),
        "h" => defaults.h = Some(value.abs()),
        "nwinc" => defaults.nwinc = Some(value as usize),
        "nhinc" => defaults.nhinc = Some(value as usize),
        "rw" => defaults.rw = Some(value),
        "rh" => defaults.rh = Some(value),
        "wx" | "wy" | "wz" => {
            let axis = width_dir_axis(key).expect("matched a width-direction key");
            defaults.width_dir[axis] = Some(value);
        }
        // Already converted to S/m by parse_value either way.
        "sigma" | "rho" => defaults.sigma = Some(value),
        other => {
            return Err(err(
                line,
                format!("unknown field '{other}' (supported: {DEFAULT_FIELDS})"),
            ));
        }
    }
    Ok(())
}

/// The key a node name is matched by: node names are case-insensitive
/// (User's Guide §1.1, "Everything is case INsensitive"; issue #156), so
/// every name is folded to lowercase before it is stored or looked up. This
/// is also the spelling a node name takes in output.
fn node_key(name: &str) -> String {
    name.to_ascii_lowercase()
}

/// One known node name: the slot it names, how and where it was first
/// written (for the duplicate-name error), and whether it is a `.equiv`
/// pseudonym rather than a declared node.
struct NameEntry {
    slot: usize,
    spelling: String,
    line: usize,
    pseudonym: bool,
}

/// Node names to node slots, with the `.equiv` classes between slots. Names
/// are keyed by [`node_key`], so `N1` and `n1` are one name.
#[derive(Default)]
struct Names {
    ids: HashMap<String, NameEntry>,
    /// For every defined node a `.equiv` joined into another's class: that
    /// class's canonical slot.
    aliases: HashMap<usize, usize>,
}

impl Names {
    /// Declares `name` as the node in `slot`. A name already known —
    /// declared, or made a `.equiv` pseudonym, in any letter case — is a
    /// duplicate.
    fn define(&mut self, name: &str, slot: usize, line: usize) -> Result<(), ParseError> {
        self.insert(name, slot, line, false)
    }

    /// Makes the not-yet-known `name` a `.equiv` pseudonym for `slot`: it
    /// names that node from here on, and declaring it later is a duplicate.
    fn pseudonym(&mut self, name: &str, slot: usize, line: usize) -> Result<(), ParseError> {
        self.insert(name, slot, line, true)
    }

    fn insert(
        &mut self,
        name: &str,
        slot: usize,
        line: usize,
        pseudonym: bool,
    ) -> Result<(), ParseError> {
        let key = node_key(name);
        if let Some(first) = self.ids.get(&key) {
            let earlier = if first.pseudonym {
                format!(
                    "'{}' became a .equiv pseudonym on line {}, and a pseudonym cannot be declared afterwards",
                    first.spelling, first.line
                )
            } else if first.spelling != name {
                format!(
                    "node names are case-insensitive, and '{}' on line {} already names this node",
                    first.spelling, first.line
                )
            } else {
                format!("first declared on line {}", first.line)
            };
            return Err(err(
                line,
                format!("duplicate node name '{name}' ({earlier})"),
            ));
        }
        self.ids.insert(
            key,
            NameEntry {
                slot,
                spelling: name.to_string(),
                line,
                pseudonym,
            },
        );
        Ok(())
    }

    /// Whether `name` (in any letter case) is already a node name.
    fn contains(&self, name: &str) -> bool {
        self.ids.contains_key(&node_key(name))
    }

    /// The node `name` refers to, by slot: a declared node's own, or — for
    /// a `.equiv` pseudonym — the node it was made a name for.
    ///
    /// A `.equiv` join does not change this: the node stays where it was
    /// declared, and the join is recorded between the nodes (see
    /// [`DeckBuilder::finish`]).
    fn lookup(&self, name: &str, line: usize) -> Result<usize, ParseError> {
        self.ids
            .get(&node_key(name))
            .map(|entry| entry.slot)
            .ok_or_else(|| err(line, format!("unknown node '{name}'")))
    }

    /// The `.equiv` class `name` belongs to: the canonical slot of its node.
    fn class_of(&self, name: &str, line: usize) -> Result<usize, ParseError> {
        Ok(self.canonical(self.lookup(name, line)?))
    }

    /// The canonical slot of `id`'s `.equiv` class, following the chain of
    /// joins: a node joined to a node that was itself joined resolves to
    /// the class's one canonical slot.
    fn canonical(&self, mut id: usize) -> usize {
        while let Some(&target) = self.aliases.get(&id) {
            id = target;
        }
        id
    }
}

/// How [`parse_with_options`] reads a deck. The [`Default`] is this
/// reader's own, safety-first framing; see [`ParseOptions::fasthenry_compat`]
/// for the opt-in alternative.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ParseOptions {
    /// Read the deck's first physical line as an always-ignored title, as
    /// the public FastHenry format describes, instead of parsing it.
    ///
    /// Off (the default), there is no implicit first line: line 1 is parsed
    /// like every other line, so prose there is rejected as an unrecognized
    /// line, and `.title <text>` is the only way to set [`Deck::title`].
    ///
    /// On, line 1 of the file — whatever it holds, including nothing, a `*`
    /// comment, or something that looks like a directive — is taken before
    /// comment/blank/continuation folding and never dispatched; its words,
    /// single-spaced, become [`Deck::title`] (`None` when blank). It is the *physical*
    /// first line, not the first non-blank one: otherwise a deck with a
    /// blank line 1 would silently lose its first real directive. Line
    /// numbers in errors still count the title line, and a `+` line right
    /// after it is an error (a title is not continued).
    ///
    /// `.title` interaction: a `.title` directive later in the deck is still
    /// honored in compat mode and replaces the line-1 title. It is kept
    /// rather than disabled because it is additive and unambiguous — a deck
    /// written for this reader that also carries a prose first line reads
    /// the same either way — whereas disabling it would turn a line this
    /// reader otherwise accepts into an error for no gain in safety.
    ///
    /// On, a segment or ground plane (either grammar) given no conductivity
    /// — none on its line, none via `.default sigma=`/`rho=` — takes
    /// FastHenry's default, copper at 5.8e7 S/m, as a physical value
    /// independent of `.units` (unlike an explicit `sigma=`, which is per
    /// deck unit), and raises a [`ParseWarning`] on the statement's line.
    /// Off, that is a line-numbered error (issue #142).
    ///
    /// On, `.units` reads as FastHenry does (issue #144): a deck without
    /// one is in metres, with a [`ParseWarning`] on the first line that
    /// needs a unit; a repeated `.units` applies from its own line onward;
    /// and FastHenry's correctly read long spellings (`meters`, `inches`, …)
    /// are accepted with a warning, while the spellings FastHenry misreads
    /// (`millimeter`, `micron`, …) are rejected naming the misreading.
    ///
    /// On, a `.equiv` naming one node twice (`.equiv x x`, or two names
    /// already joined) is a [`ParseWarning`] and changes nothing. Off, it is
    /// a line-numbered error (issue #156).
    pub fasthenry_compat: bool,
}

/// Parses a whole deck with the default [`ParseOptions`]. See the [module
/// documentation](self) for the subset.
pub fn parse(text: &str) -> Result<Deck, ParseError> {
    parse_with_options(text, ParseOptions::default())
}

/// Parses a whole deck under `options`. See the [module documentation](self)
/// for the subset and [`ParseOptions`] for what each option changes.
///
/// Any [`ParseWarning`]s are discarded; see [`parse_with_options_reporting`]
/// to receive them.
pub fn parse_with_options(text: &str, options: ParseOptions) -> Result<Deck, ParseError> {
    parse_with_options_reporting(text, options).map(|(deck, _)| deck)
}

/// [`parse`], returning the deck together with its [`ParseWarning`]s, in
/// deck order. Nothing is printed: reporting them is the caller's choice.
pub fn parse_reporting(text: &str) -> Result<(Deck, Vec<ParseWarning>), ParseError> {
    parse_with_options_reporting(text, ParseOptions::default())
}

/// [`parse_with_options`], returning the deck together with its
/// [`ParseWarning`]s, in deck order. The deck is exactly the one
/// [`parse_with_options`] returns; nothing is printed.
pub fn parse_with_options_reporting(
    text: &str,
    options: ParseOptions,
) -> Result<(Deck, Vec<ParseWarning>), ParseError> {
    let folded = fold_lines(text, options)?;
    let mut deck = DeckBuilder {
        title: folded.title,
        compat: options.fasthenry_compat,
        ..DeckBuilder::default()
    };
    for (number, tokens, token_lines) in &folded.lines {
        deck.apply_line(*number, tokens, token_lines)?;
    }
    let warnings = std::mem::take(&mut deck.warnings);
    deck.finish(folded.last_number).map(|deck| (deck, warnings))
}

/// A deck's lines ready for dispatch: `*` comments and blank lines dropped,
/// and every `+` continuation folded into the line it continues.
struct FoldedDeck<'a> {
    /// The title taken from the physical first line in
    /// [`ParseOptions::fasthenry_compat`] mode, `None` otherwise (a later
    /// `.title` directive still replaces it).
    title: Option<String>,
    /// The number of the last physical line of the file, for the deck-level
    /// errors that belong to no directive (a missing `.end`, `.units`).
    last_number: usize,
    /// Each surviving line: the number of its *first* physical line, its
    /// whitespace-separated tokens with every continuation appended, and
    /// the physical line each of those tokens was written on.
    lines: Vec<(usize, Vec<&'a str>, Vec<usize>)>,
}

/// Reads the raw text into [`FoldedDeck`] — everything
/// [`parse_with_options`] does before the first directive is dispatched.
fn fold_lines(text: &str, options: ParseOptions) -> Result<FoldedDeck<'_>, ParseError> {
    let mut raw_lines = text.lines().enumerate();
    let mut title = None;
    let mut last_number = 0;
    if options.fasthenry_compat {
        // The public format's always-ignored first line: taken before any
        // folding so that no content on it can reach the dispatch below.
        if let Some((_, first)) = raw_lines.next() {
            last_number = 1;
            let first = first.split_whitespace().collect::<Vec<_>>().join(" ");
            if !first.is_empty() {
                title = Some(first);
            }
        }
    }

    // Fold `+` continuation lines into their first line, keeping the first
    // line's number for error reporting; `*` comments and blank lines drop.
    let mut lines: Vec<(usize, Vec<&str>, Vec<usize>)> = Vec::new();
    for (index, raw) in raw_lines {
        let number = index + 1;
        last_number = number;
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.starts_with('*') {
            continue;
        }
        let tokens: Vec<&str> = trimmed.split_whitespace().collect();
        if let Some(continuation) = tokens[0].strip_prefix('+') {
            match lines.last_mut() {
                Some((_, previous, previous_lines)) => {
                    if !continuation.is_empty() {
                        previous.push(continuation);
                        previous_lines.push(number);
                    }
                    previous.extend_from_slice(&tokens[1..]);
                    previous_lines.resize(previous.len(), number);
                }
                None => return Err(err(number, "deck starts with a '+' continuation line")),
            }
        } else {
            let token_lines = vec![number; tokens.len()];
            lines.push((number, tokens, token_lines));
        }
    }

    Ok(FoldedDeck {
        title,
        last_number,
        lines,
    })
}

/// A deck under construction: everything the directives of a deck
/// accumulate, between [`fold_lines`] and [`DeckBuilder::finish`].
///
/// One field per piece of deck-wide state, so that each directive is read by
/// its own method ([`DeckBuilder::apply_line`] dispatches) rather than by an
/// arm of one function sharing a stack frame's worth of locals.
#[derive(Default)]
struct DeckBuilder {
    /// The deck's title: its last `.title`, or (in compat mode) line 1.
    title: Option<String>,
    /// The `.units` factor to metres; `None` until `.units` is read, which
    /// is what makes a length-bearing line before it an error.
    unit: Option<f64>,
    /// The `.default` fields in force, already scaled.
    defaults: Defaults,
    /// Node names to slots, plus the `.equiv` aliases between slots.
    names: Names,
    /// Every declared node's position in metres, by slot.
    positions: Vec<[f64; 3]>,
    /// Every `E` line, pending assembly.
    segment_defs: Vec<SegmentSpec>,
    /// One filament grid per `E` line, in `segment_defs` order.
    subdivisions: Vec<AxisGrading>,
    /// One `group=` name per `E` line (empty for untagged), same order.
    segment_groups: Vec<String>,
    /// The cross-group pairs `.couples` declared.
    couples: Vec<[String; 2]>,
    /// Every group name any `.couples` line mentions, with the line it was
    /// mentioned on, so a name no segment carries is an error even when it
    /// was named alone and so appears in no pair.
    couples_names: Vec<(usize, String)>,
    /// The line of the *first* `.couples` directive, for error reporting.
    couples_line: Option<usize>,
    /// Whether `.couples all` was declared.
    couples_all: bool,
    /// Whether any `.couples` named groups (the two are exclusive).
    named_couples: bool,
    /// Ports from `.external`, in deck order.
    ports: Vec<Port>,
    /// The `.freq` sweep in hertz.
    frequencies: Vec<f64>,
    /// Whether a `.freq` line has been read: under
    /// [`ParseOptions::fasthenry_compat`] its sweep may be empty, which is
    /// not the same as a deck with no `.freq` at all.
    freq_seen: bool,
    /// Every `G` statement, pending assembly.
    planes: Vec<PlaneSpec>,
    /// In-plane nodes declared inside a FastHenry-form `G` statement; see
    /// [`PlaneNodeSpec`] for what each carries.
    plane_nodes: Vec<PlaneNodeSpec>,
    /// The line each `.equiv` alias was declared on, for the error an
    /// in-plane node joined across two planes has to raise.
    alias_lines: HashMap<usize, usize>,
    /// Whether `.end` has been read (content after it is an error).
    ended: bool,
    /// Every [`ParseWarning`] raised so far, in deck order.
    warnings: Vec<ParseWarning>,
    /// Whether the deck is read under [`ParseOptions::fasthenry_compat`]:
    /// among other things, a conductor naming no conductivity is copper
    /// (with a warning) rather than an error.
    ///
    /// Likewise: `.units` is optional (metres, with a warning), repeatable,
    /// and reads FastHenry's long spellings.
    compat: bool,
}

impl DeckBuilder {
    /// Dispatches one folded line to the method that reads it. Every method
    /// it calls takes the line number it was read on, so that the error it
    /// raises carries the deck's own line rather than the parser's.
    ///
    /// `token_lines` is the physical line each token was written on; only a
    /// FastHenry-form `G` statement needs it, for its clause warnings.
    fn apply_line(
        &mut self,
        number: usize,
        tokens: &[&str],
        token_lines: &[usize],
    ) -> Result<(), ParseError> {
        if self.ended {
            return Err(err(number, "content after .end"));
        }
        let head = tokens[0];
        let keyword = head.to_ascii_lowercase();
        // Under compat, a deck with no `.units` before its first line that
        // needs a unit is in metres, as FastHenry reads it — said out loud
        // on that line (issue #144). A later `.units` still applies from
        // its own line onward.
        if self.compat
            && self.unit.is_none()
            && (matches!(keyword.as_str(), ".default" | ".hole" | ".contact")
                || matches!(keyword.chars().next(), Some('n' | 'e' | 'g')))
        {
            self.unit = Some(1.0);
            self.warnings.push(ParseWarning {
                line: number,
                message: format!(
                    "no .units directive before this line; reading lengths in metres, as FastHenry does (write '.units m' to say so, or one of {UNITS})"
                ),
            });
        }
        // The unit in force for *this* line: a line that needs one and was
        // read before `.units` is rejected by the method that reads it.
        let factor = self.unit.unwrap_or(1.0);

        // Whitespace around `=` is insignificant on every `<field>=<value>`
        // line (issue #141); `G` lines do the same in their own scanner.
        let joined;
        let joined_refs: Vec<&str>;
        let tokens: &[&str] = if matches!(keyword.as_str(), ".default" | ".freq")
            || matches!(keyword.chars().next(), Some('n' | 'e'))
        {
            joined = join_assignments(tokens);
            joined_refs = joined.iter().map(String::as_str).collect();
            &joined_refs
        } else {
            tokens
        };

        if let Some(directive) = keyword.strip_prefix('.') {
            return self.apply_directive(directive, tokens, factor, number);
        }

        match keyword.chars().next() {
            Some('n') => self.apply_node(tokens, factor, number),
            Some('e') => self.apply_segment(tokens, factor, number),
            Some('g') => self.apply_ground_plane(tokens, token_lines, factor, number),
            _ => Err(err(
                number,
                format!("unrecognized line '{head}' (expected N…, E…, or a .directive)"),
            )),
        }
    }

    /// Dispatches a `.`-prefixed line; `directive` is the keyword with its
    /// leading `.` stripped and already lowercased.
    fn apply_directive(
        &mut self,
        directive: &str,
        tokens: &[&str],
        factor: f64,
        number: usize,
    ) -> Result<(), ParseError> {
        match directive {
            "title" => {
                self.title = Some(tokens[1..].join(" "));
                Ok(())
            }
            "units" => self.apply_units(tokens, number),
            "default" => self.apply_default(tokens, factor, number),
            "external" => self.apply_external(tokens, number),
            "freq" => self.apply_freq(tokens, number),
            "equiv" => self.apply_equiv(tokens, number),
            "couples" => self.apply_couples(tokens, number),
            "hole" => self.apply_hole(tokens, factor, number),
            "contact" => self.apply_contact(tokens, factor, number),
            "end" => {
                if tokens.len() != 1 {
                    return Err(err(number, "expected .end (no arguments)"));
                }
                self.ended = true;
                Ok(())
            }
            other => Err(err(
                number,
                format!("'.{other}' is not in the deck subset (the rest of FastHenry is M1+)"),
            )),
        }
    }

    /// `.units km|m|cm|mm|um|in|mils` — mandatory, and at most once; under
    /// [`ParseOptions::fasthenry_compat`], any number of times, each from
    /// its own line onward, and in the long spellings of
    /// [`compat_unit_factor`].
    fn apply_units(&mut self, tokens: &[&str], number: usize) -> Result<(), ParseError> {
        if tokens.len() != 2 {
            return Err(err(number, "expected .units <unit>"));
        }
        if self.compat {
            // Forward only: every value read so far (nodes, `.default`
            // fields, segments, planes) is already stored in metres and
            // S/m, so a new factor cannot reach back to it.
            let (factor, warning) = compat_unit_factor(tokens[1], number)?;
            self.warnings.extend(warning);
            self.unit = Some(factor);
            return Ok(());
        }
        if self.unit.is_some() {
            return Err(err(number, "duplicate .units directive"));
        }
        self.unit = Some(unit_factor(tokens[1], number)?);
        Ok(())
    }
    /// `.default <field>=<value> …` — the fields later lines fall back to.
    fn apply_default(
        &mut self,
        tokens: &[&str],
        factor: f64,
        number: usize,
    ) -> Result<(), ParseError> {
        if self.unit.is_none() {
            return Err(err(number, ".default before .units (lengths need a unit)"));
        }
        one_conductivity(&tokens[1..], number)?;
        for token in &tokens[1..] {
            let (key, raw_value) = parse_field(token, number)?;
            let value = parse_value(&key, &raw_value, factor, number)?;
            set_default(&mut self.defaults, &key, value, number)?;
        }
        Ok(())
    }

    /// `.external N<+> N<-> [name]` — one port.
    fn apply_external(&mut self, tokens: &[&str], number: usize) -> Result<(), ParseError> {
        if tokens.len() != 3 && tokens.len() != 4 {
            return Err(err(number, "expected .external N<+> N<-> [name]"));
        }
        let positive = self.names.lookup(tokens[1], number)?;
        let negative = self.names.lookup(tokens[2], number)?;
        // An explicit label is kept as written; the default one is built from
        // the node names, which are case-insensitive and so lowercased.
        let name = tokens.get(3).map(|name| name.to_string());
        self.ports.push(Port {
            positive: NodeId(positive),
            negative: NodeId(negative),
            name: name.or_else(|| Some(format!("{}/{}", node_key(tokens[1]), node_key(tokens[2])))),
        });
        Ok(())
    }

    /// `.freq fmin=<v> fmax=<v> ndec=<n>` — the decade sweep, in hertz.
    fn apply_freq(&mut self, tokens: &[&str], number: usize) -> Result<(), ParseError> {
        if !(3..=4).contains(&tokens.len()) {
            return Err(err(number, "expected .freq fmin=<v> fmax=<v> ndec=<n>"));
        }
        let (mut fmin, mut fmax, mut ndec) = (None, None, None);
        for token in &tokens[1..] {
            let (key, raw_value) = parse_field(token, number)?;
            match key.as_str() {
                "fmin" => fmin = Some(parse_number(&raw_value, number)?),
                "fmax" => fmax = Some(parse_number(&raw_value, number)?),
                "ndec" => {
                    ndec = Some(parse_number(&raw_value, number).map_err(|_| {
                        err(
                            number,
                            format!("'{raw_value}' is not a valid ndec (a number > 0)"),
                        )
                    })?)
                }
                other => {
                    return Err(err(
                        number,
                        format!("unknown .freq field '{other}' (supported: fmin, fmax, ndec)"),
                    ));
                }
            }
        }
        let (fmin, fmax) = match (fmin, fmax) {
            (Some(fmin), Some(fmax)) => (fmin, fmax),
            _ => return Err(err(number, ".freq needs fmin=, fmax= and ndec=")),
        };
        let mut warn = |message: String| {
            self.warnings.push(ParseWarning {
                line: number,
                message,
            });
        };
        let ndec = match ndec {
            Some(ndec) if ndec < 0.0 => {
                return Err(err(
                    number,
                    format!("ndec must be > 0, got {ndec} (a negative ndec steps away from fmax)"),
                ));
            }
            Some(0.0) => {
                if !self.compat {
                    return Err(err(
                        number,
                        "ndec must be > 0, got 0 (under --fasthenry-compat it reads as 0.01)",
                    ));
                }
                warn(format!(
                    ".freq ndec=0 has no points per decade; using ndec={COMPAT_ZERO_NDEC} (FastHenry behavior)"
                ));
                COMPAT_ZERO_NDEC
            }
            Some(ndec) => ndec,
            None => {
                if !self.compat {
                    return Err(err(
                        number,
                        ".freq needs fmin=, fmax= and ndec= (an omitted ndec reads as 1 only under --fasthenry-compat)",
                    ));
                }
                warn(".freq has no ndec; using ndec=1 (FastHenry behavior)".to_string());
                1.0
            }
        };
        if self.compat && fmin.is_finite() && fmax.is_finite() && fmin > fmax && fmax >= 0.0 {
            if fmin > COMPAT_FMAX_SLACK * fmax {
                warn(format!(
                    ".freq fmin ({fmin}) is above fmax ({fmax}): the sweep is empty and there is nothing to solve unless --freq overrides it (FastHenry behavior)"
                ));
            } else {
                warn(format!(
                    ".freq fmin ({fmin}) is above fmax ({fmax}) but within FastHenry's 0.1% slack; solving fmin alone"
                ));
            }
        }
        self.frequencies = frequency_sweep(fmin, fmax, ndec, self.compat)
            .map_err(|message| err(number, message))?;
        self.freq_seen = true;
        Ok(())
    }
    /// `.equiv N<a> N<b> [N<c> …]` — join two or more nodes electrically.
    ///
    /// The first *defined* name in the list is the canonical node; every
    /// other defined name joins its class. A joined node keeps its own
    /// position — a segment or port endpoint that names it stays there —
    /// and the join reaches the solve as a tie between the nodes (issue
    /// #541). A name not yet defined becomes a pseudonym for the first
    /// defined name (User's Guide §1.3.7; issue #156), so a list with no
    /// defined name at all has nothing to name and is an error. Naming one
    /// node twice (`.equiv x x`, or two names already joined) is an error,
    /// or a warning under [`ParseOptions::fasthenry_compat`].
    fn apply_equiv(&mut self, tokens: &[&str], number: usize) -> Result<(), ParseError> {
        if tokens.len() < 3 {
            return Err(err(number, "expected .equiv N<a> N<b> [N<c> …]"));
        }
        let names = &tokens[1..];
        let Some(first) = names.iter().position(|name| self.names.contains(name)) else {
            return Err(err(
                number,
                format!(
                    "no defined node in .equiv: none of {} is defined on an earlier line, so there is no node for them to name (a name not yet defined becomes a pseudonym for a defined node in the same list; nodes must be defined before they are referenced)",
                    names
                        .iter()
                        .map(|name| format!("'{name}'"))
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            ));
        };
        let canonical = names[first];
        // The class the list joins, and the node a new pseudonym names.
        let class = self.names.class_of(canonical, number)?;
        let node = self.names.lookup(canonical, number)?;
        for (index, name) in names.iter().enumerate() {
            if index == first {
                continue;
            }
            if !self.names.contains(name) {
                self.names.pseudonym(name, node, number)?;
                continue;
            }
            let other = self.names.class_of(name, number)?;
            if class == other {
                let message = if node_key(name) == node_key(canonical) {
                    format!(".equiv of node '{name}' with itself")
                } else {
                    format!(
                        ".equiv of node '{name}' with itself: '{name}' and '{canonical}' already name one node"
                    )
                };
                if self.compat {
                    self.warnings.push(ParseWarning {
                        line: number,
                        message: format!("{message}; ignored (--fasthenry-compat)"),
                    });
                    continue;
                }
                return Err(err(number, message));
            }
            self.names.aliases.insert(other, class);
            self.alias_lines.insert(other, number);
        }
        Ok(())
    }

    /// `.couples all | .couples <group> <group> …` — which segment groups
    /// couple; the two forms cannot be mixed in one deck.
    fn apply_couples(&mut self, tokens: &[&str], number: usize) -> Result<(), ParseError> {
        if tokens.len() < 2 {
            return Err(err(
                number,
                "expected .couples all | .couples <group> <group> …",
            ));
        }
        let first = *self.couples_line.get_or_insert(number);
        let conflict = || {
            err(
                number,
                format!(
                    "conflicting .couples declarations (the first is on line {first}): 'all' cannot be combined with named groups"
                ),
            )
        };
        if tokens[1].eq_ignore_ascii_case("all") {
            if tokens.len() != 2 {
                return Err(err(
                    number,
                    "'.couples all' takes no group names (it couples everything)",
                ));
            }
            if self.named_couples {
                return Err(conflict());
            }
            self.couples_all = true;
            return Ok(());
        }
        if self.couples_all {
            return Err(conflict());
        }
        self.named_couples = true;
        // Every listed group couples to every other listed one.
        for (index, a) in tokens[1..].iter().enumerate() {
            for b in &tokens[index + 2..] {
                if a == b {
                    return Err(err(number, format!("'.couples' lists group '{a}' twice")));
                }
                self.couples.push([(*a).to_string(), (*b).to_string()]);
            }
            // A single name is a legal (and meaningful) declaration: it
            // isolates that group without coupling it to anything.
            // Remembered separately so that it, too, is checked against the
            // segments.
            self.couples_names.push((number, (*a).to_string()));
        }
        Ok(())
    }
    /// `.hole G<name> x1 y1 x2 y2` — a rectangular hole in that plane.
    fn apply_hole(
        &mut self,
        tokens: &[&str],
        factor: f64,
        number: usize,
    ) -> Result<(), ParseError> {
        if tokens.len() != 6 {
            return Err(err(number, "expected .hole G<name> x1 y1 x2 y2"));
        }
        let name = tokens[1];
        let mut bounds = [0.0f64; 4];
        for (slot, token) in bounds.iter_mut().zip(&tokens[2..]) {
            *slot = parse_number(token, number)? * factor;
        }
        let plane = plane_named(&mut self.planes, name, ".hole", number)?;
        plane.plane.holes.push(Hole::Rect {
            lo: [bounds[0].min(bounds[2]), bounds[1].min(bounds[3])],
            hi: [bounds[0].max(bounds[2]), bounds[1].max(bounds[3])],
        });
        Ok(())
    }

    /// `.contact G<name> x1 y1 x2 y2 [nx=] [ny=] [ratio=]` — a contact
    /// region refining that rectangle of the plane's mesh.
    fn apply_contact(
        &mut self,
        tokens: &[&str],
        factor: f64,
        number: usize,
    ) -> Result<(), ParseError> {
        if tokens.len() < 6 {
            return Err(err(
                number,
                "expected .contact G<name> x1 y1 x2 y2 [nx=…] [ny=…] [ratio=…]",
            ));
        }
        let name = tokens[1];
        let mut bounds = [0.0f64; 4];
        for (slot, token) in bounds.iter_mut().zip(&tokens[2..6]) {
            *slot = parse_number(token, number)? * factor;
        }
        let mut cells = [2usize; 2];
        let mut ratio = 2.0f64;
        for token in &tokens[6..] {
            let (key, raw_value) = parse_field(token, number)?;
            match key.as_str() {
                "nx" => cells[0] = parse_count(&raw_value, "nx", number)?,
                "ny" => cells[1] = parse_count(&raw_value, "ny", number)?,
                "ratio" => {
                    ratio = parse_number(&raw_value, number)?;
                    if ratio < 1.0 {
                        return Err(err(
                            number,
                            format!(
                                "contact decay ratio must be ≥ 1 (got {raw_value}); 1 is an ungraded, uniformly fine axis"
                            ),
                        ));
                    }
                }
                other => {
                    return Err(err(
                        number,
                        format!("unknown .contact field '{other}' (supported: nx, ny, ratio)"),
                    ));
                }
            }
        }
        let plane = plane_named(&mut self.planes, name, ".contact", number)?;
        plane.plane.contacts.push(ContactRegion::new(
            [bounds[0].min(bounds[2]), bounds[1].min(bounds[3])],
            [bounds[0].max(bounds[2]), bounds[1].max(bounds[3])],
            cells,
            ratio,
        ));
        Ok(())
    }

    /// `N<name> [x]=<v> [y]=<v> [z]=<v>` — a node, each coordinate falling
    /// back to its `.default`.
    fn apply_node(
        &mut self,
        tokens: &[&str],
        factor: f64,
        number: usize,
    ) -> Result<(), ParseError> {
        let head = tokens[0];
        if self.unit.is_none() {
            return Err(err(number, "node before .units (lengths need a unit)"));
        }
        let mut coordinates = [self.defaults.x, self.defaults.y, self.defaults.z];
        for token in &tokens[1..] {
            let (key, raw_value) = parse_field(token, number)?;
            let value = parse_value(&key, &raw_value, factor, number)?;
            match key.as_str() {
                "x" => coordinates[0] = Some(value),
                "y" => coordinates[1] = Some(value),
                "z" => coordinates[2] = Some(value),
                other => {
                    return Err(err(
                        number,
                        format!("unknown node field '{other}' (supported: x, y, z)"),
                    ));
                }
            }
        }
        let position = match coordinates {
            [Some(x), Some(y), Some(z)] => [x, y, z],
            _ => {
                return Err(err(
                    number,
                    format!(
                        "node '{head}': a coordinate is unset and no .default covers it (set it, or .default x=… y=… z=…)"
                    ),
                ));
            }
        };
        self.positions.push(position);
        self.names.define(head, self.positions.len() - 1, number)?;
        Ok(())
    }

    /// `E<name> N<a> N<b> [field]=<v> …` — a segment between two nodes.
    fn apply_segment(
        &mut self,
        tokens: &[&str],
        factor: f64,
        number: usize,
    ) -> Result<(), ParseError> {
        let head = tokens[0];
        if self.unit.is_none() {
            return Err(err(number, "element before .units (lengths need a unit)"));
        }
        if tokens.len() < 3 {
            return Err(err(number, "expected E<name> N<a> N<b> [field]=<value> …"));
        }
        let a = self.names.lookup(tokens[1], number)?;
        let b = self.names.lookup(tokens[2], number)?;
        one_conductivity(&tokens[3..], number)?;
        let mut w = self.defaults.w;
        let mut h = self.defaults.h;
        let mut nwinc = self.defaults.nwinc;
        let mut nhinc = self.defaults.nhinc;
        let mut rw = self.defaults.rw;
        let mut rh = self.defaults.rh;
        let mut width_dir = self.defaults.width_dir;
        let mut sigma = self.defaults.sigma;
        let mut group = String::new();
        for token in &tokens[3..] {
            let (key, raw_value) = parse_field(token, number)?;
            if key == "group" {
                // A name, not a number (and case-sensitive, unlike node
                // names) — so it is taken before parse_value.
                group = raw_value;
                continue;
            }
            let value = parse_value(&key, &raw_value, factor, number)?;
            match key.as_str() {
                "w" => w = Some(value.abs()),
                "h" => h = Some(value.abs()),
                "nwinc" => nwinc = Some(value as usize),
                "nhinc" => nhinc = Some(value as usize),
                "rw" => rw = Some(value),
                "rh" => rh = Some(value),
                "wx" | "wy" | "wz" => {
                    let axis = width_dir_axis(&key).expect("matched a width-direction key");
                    width_dir[axis] = Some(value);
                }
                // Already converted to S/m by parse_value either way.
                "sigma" | "rho" => sigma = Some(value),
                "x" | "y" | "z" => {
                    return Err(err(
                        number,
                        format!("'{key}' is a node field, not a segment field"),
                    ));
                }
                other => {
                    return Err(err(
                        number,
                        format!("unknown field '{other}' (supported: {SEGMENT_FIELDS})"),
                    ));
                }
            }
        }
        let sigma = self.copper_default(sigma, "segment", head, number);
        let (w, h, sigma) = match (w, h, sigma) {
            (Some(w), Some(h), Some(sigma)) => (w, h, sigma),
            (None, _, _) => {
                return Err(err(
                    number,
                    format!("segment '{head}' has no width: set w= here or in .default"),
                ));
            }
            (_, None, _) => {
                return Err(err(
                    number,
                    format!("segment '{head}' has no height: set h= here or in .default"),
                ));
            }
            (_, _, None) => {
                return Err(err(
                    number,
                    format!(
                        "segment '{head}' has no conductivity: set sigma= or rho= here or in .default"
                    ),
                ));
            }
        };
        let width_dir = resolve_width_dir(width_dir, head, number)?;
        if let Some(direction) = width_dir {
            // Parallel to the declared centreline: caught here, on this
            // line, by the library's own orientation check.
            let [pa, pb] = [self.positions[a], self.positions[b]];
            let probe = Segment::new(
                Node::new(pa[0], pa[1], pa[2]),
                Node::new(pb[0], pb[1], pb[2]),
                w,
                h,
                sigma,
            )
            .with_width_dir(direction);
            if let Err(SegmentError::InvalidWidthDirection) = probe.basis() {
                return Err(err(
                    number,
                    format!(
                        "segment '{head}': width direction (wx, wy, wz) = ({}, {}, {}) is parallel to the segment and fixes no orientation",
                        direction[0], direction[1], direction[2]
                    ),
                ));
            }
        }
        self.segment_defs.push(SegmentSpec {
            a,
            b,
            width: w,
            height: h,
            sigma,
            width_dir,
            line: number,
        });
        self.subdivisions.push(AxisGrading::new(
            nwinc.unwrap_or(1),
            nhinc.unwrap_or(1),
            rw.unwrap_or(1.0),
            rh.unwrap_or(1.0),
        ));
        self.segment_groups.push(group);
        Ok(())
    }

    /// `sigma` as resolved from a line and `.default`, or — under
    /// [`ParseOptions::fasthenry_compat`] only — [`COPPER_SIGMA`] with a
    /// warning on `number` when neither gave one (issue #142). Outside
    /// compat a missing conductivity stays `None`, for the caller's error.
    fn copper_default(
        &mut self,
        sigma: Option<f64>,
        what: &str,
        head: &str,
        number: usize,
    ) -> Option<f64> {
        if sigma.is_none() && self.compat {
            self.warnings.push(copper_warning(what, head, number));
            return Some(COPPER_SIGMA);
        }
        sigma
    }

    /// A `G` statement, in either grammar. The two are told apart by the
    /// shape of the first token after the name: a bare number starts the
    /// extension form, anything else (`x1=…`) the FastHenry corner-point
    /// form. A deck may mix them freely.
    fn apply_ground_plane(
        &mut self,
        tokens: &[&str],
        token_lines: &[usize],
        factor: f64,
        number: usize,
    ) -> Result<(), ParseError> {
        if self.unit.is_none() {
            return Err(err(
                number,
                "ground plane before .units (lengths need a unit)",
            ));
        }
        if tokens
            .get(1)
            .is_some_and(|token| token.parse::<f64>().is_err())
        {
            return self.apply_plane_corner_form(tokens, token_lines, factor, number);
        }
        self.apply_plane_extent_form(tokens, factor, number)
    }

    /// The FastHenry corner-point `G` grammar: three corners, `thick=`,
    /// `seg1=`/`seg2=`, and the `N…` / `hole …` / `contact …` clauses
    /// [`parse_plane_statement`] reads.
    fn apply_plane_corner_form(
        &mut self,
        tokens: &[&str],
        token_lines: &[usize],
        factor: f64,
        number: usize,
    ) -> Result<(), ParseError> {
        let head = tokens[0];
        one_conductivity(&tokens[1..], number)?;
        let (spec, plane_nodes_here, warnings) = parse_plane_statement(
            head,
            &tokens[1..],
            token_lines.get(1..).unwrap_or_default(),
            factor,
            &self.defaults,
            self.compat,
            number,
        )?;
        self.warnings.extend(warnings);
        let index = self.planes.len();
        for (name, position, equipotential) in plane_nodes_here {
            self.positions.push(position);
            self.names.define(&name, self.positions.len() - 1, number)?;
            self.plane_nodes.push(PlaneNodeSpec {
                slot: self.positions.len() - 1,
                plane: index,
                equipotential,
                position,
                line: number,
            });
        }
        self.planes.push(spec);
        Ok(())
    }

    /// The extension `G` grammar: `G<name> x1 y1 z1 x2 y2 z2 t [nx=] [ny=]
    /// [nhinc=] [sigma=|rho=]` — extent, top surface `z`, thickness down.
    fn apply_plane_extent_form(
        &mut self,
        tokens: &[&str],
        factor: f64,
        number: usize,
    ) -> Result<(), ParseError> {
        let head = tokens[0];
        if tokens.len() < 8 {
            return Err(err(
                number,
                "expected G<name> x1 y1 z1 x2 y2 z2 thickness [nx=…] [ny=…] [nhinc=…], or the FastHenry corner-point form G<name> x1=… y1=… z1=… x2=… y2=… z2=… x3=… y3=… z3=… thick=… seg1=… seg2=…",
            ));
        }
        let mut corners = [None; 7];
        for (slot, token) in corners.iter_mut().zip(&tokens[1..8]) {
            *slot = Some(
                parse_number(token, number).map_err(|mut error| {
                    error.line = number;
                    error
                })? * factor,
            );
        }
        let mut nx = 1usize;
        let mut ny = 1usize;
        let mut nhinc = 1usize;
        let mut sigma = self.defaults.sigma;
        one_conductivity(&tokens[8..], number)?;
        for token in &tokens[8..] {
            let (key, raw_value) = parse_field(token, number)?;
            let value = parse_value(&key, &raw_value, factor, number)?;
            match key.as_str() {
                "nx" => nx = value as usize,
                "ny" => ny = value as usize,
                "nhinc" => nhinc = value as usize,
                // Already converted to S/m by parse_value either way.
                "sigma" | "rho" => sigma = Some(value),
                other => {
                    return Err(err(
                        number,
                        format!("unknown G field '{other}' (supported: nx, ny, nhinc, sigma, rho)"),
                    ));
                }
            }
        }
        let sigma = self.copper_default(sigma, "ground plane", head, number);
        let corners: Vec<f64> = corners.into_iter().flatten().collect();
        let [x1, y1, z1, x2, y2, z2, thickness] = [
            corners[0], corners[1], corners[2], corners[3], corners[4], corners[5], corners[6],
        ];
        if nx < 1 || ny < 1 {
            return Err(err(
                number,
                format!("ground plane '{head}' needs nx and ny >= 1 (got nx={nx}, ny={ny})"),
            ));
        }
        self.planes.push(PlaneSpec {
            name: head.to_string(),
            plane: GroundPlane {
                lo: [x1.min(x2), y1.min(y2)],
                hi: [x1.max(x2), y1.max(y2)],
                z_top: z1.max(z2),
                thickness,
                nx,
                ny,
                sigma: sigma.ok_or_else(|| {
                    err(
                        number,
                        format!(
                            "ground plane '{head}' has no conductivity: set sigma= or rho= here or in .default"
                        ),
                    )
                })?,
                holes: Vec::new(),
                contacts: Vec::new(),
                equipotentials: Vec::new(),
            },
            nhinc,
            bar_width: [None, None],
        });
        Ok(())
    }

    /// The deck-level checks that belong to no single directive: the ones a
    /// deck fails by *omission*. A missing `.end` or `.units` is reported on
    /// the deck's last physical line, the rest on line 0.
    fn check_complete(&self, last_number: usize) -> Result<(), ParseError> {
        if !self.ended {
            return Err(err(last_number, "deck has no .end directive"));
        }
        // Under compat a missing `.units` is metres, set (with a warning)
        // by the first line that needed a unit; a deck with no such line
        // has nothing for a unit to scale.
        if self.unit.is_none() && !self.compat {
            return Err(err(
                last_number,
                format!(
                    "deck has no .units directive (units are mandatory: .units <unit>, one of {UNITS})"
                ),
            ));
        }
        if self.ports.is_empty() {
            return Err(err(0, "deck has no .external port"));
        }
        if !self.freq_seen {
            return Err(err(0, "deck has no .freq sweep"));
        }
        if self.segment_defs.is_empty() && self.planes.is_empty() {
            return Err(err(
                0,
                "deck has no conductor: no E segment and no G ground plane",
            ));
        }
        Ok(())
    }

    /// Assembles the read deck into a [`Deck`]: the deck-level checks, then
    /// the `.equiv` classes, ground-plane meshes, endpoint landing, node,
    /// segment and tie assembly, the discretization, and the coupling.
    ///
    /// `last_number` is [`FoldedDeck::last_number`] — the line a missing
    /// `.end` or `.units` is reported on.
    fn finish(self, last_number: usize) -> Result<Deck, ParseError> {
        self.check_complete(last_number)?;
        let DeckBuilder {
            title,
            names,
            positions,
            segment_defs,
            subdivisions,
            segment_groups,
            couples,
            couples_names,
            couples_line,
            named_couples,
            mut ports,
            frequencies,
            planes,
            plane_nodes,
            alias_lines,
            ..
        } = self;

        // `.equiv` classes: resolution follows the chain of joins, so a
        // reference declared *before* the .equiv directive is in the class
        // too — the deck is one circuit, not a timeline.
        let resolve = |slot: usize| names.canonical(slot);
        // Assembly: ground-plane meshes first (their cell nodes and bars), then
        // the declared nodes, then the segments — with every endpoint that
        // lands in a plane's footprint snapped to the nearest live cell node.
        let mut geometry = Geometry::new();
        let (plane_meshes, plane_subdivisions) = build_plane_meshes(&planes, &mut geometry)?;
        let plane_bars = geometry.segment_count();
        // A contact area that ties nothing is a deck mistake whether or not
        // anything references it — the rectangle names metal the mesh does
        // not have — so it is checked here rather than only where it is used.
        for &node in &plane_nodes {
            if let Some(index) = node.equipotential {
                contact_area_node(&plane_meshes, node, index)?;
            }
        }
        let plane_node_at = plane_node_owners(&plane_nodes, &planes, &alias_lines, resolve)?;
        // Endpoint landing: a reference stays on the node it names, at that
        // node's own position — a `.equiv` joins nodes without moving them
        // — unless it lands on a plane, which two things bring about. The
        // reference's `.equiv` class holds an in-plane node: the whole class
        // lands on that plane's node. Or the reference's own position lies
        // in a plane's footprint: it snaps to the nearest live cell node.
        // Plane ids are final here; the declared nodes that are still
        // referenced as themselves get their ids below (a snapped endpoint's
        // declared node is dropped, not orphaned).
        let snap = |class: usize, position: [f64; 3]| -> Result<Option<usize>, ParseError> {
            if let Some(&node) = plane_node_at.get(&class) {
                // A named contact area attaches to the patch's own tie node,
                // not to whatever cell centre happens to be nearest: the two
                // differ whenever the rectangle is not centred on a cell.
                if let Some(index) = node.equipotential {
                    return Ok(Some(contact_area_node(&plane_meshes, node, index)?.0));
                }
                let (spec, centres) = &plane_meshes[node.plane];
                return Ok(Some(
                    spec.plane
                        .attach(centres, node.position)
                        .map_err(|error| ParseError {
                            line: 0,
                            message: error.to_string(),
                        })?
                        .0,
                ));
            }
            for (spec, centres) in &plane_meshes {
                if spec.plane.contains(position, 0.0) {
                    return Ok(Some(
                        spec.plane
                            .attach(centres, position)
                            .map_err(|error| ParseError {
                                line: 0,
                                message: error.to_string(),
                            })?
                            .0,
                    ));
                }
            }
            Ok(None)
        };

        // How a reference to each declared slot ends up: `None` when nothing
        // references it; otherwise the plane node it landed on, if it landed.
        let mut landing: Vec<Option<Option<usize>>> = vec![None; positions.len()];
        {
            let mut endpoint = |slot: usize| -> Result<(), ParseError> {
                if landing[slot].is_none() {
                    landing[slot] = Some(snap(resolve(slot), positions[slot])?);
                }
                Ok(())
            };
            for spec in &segment_defs {
                endpoint(spec.a)?;
                endpoint(spec.b)?;
            }
            for port in &ports {
                endpoint(port.positive.0)?;
                endpoint(port.negative.0)?;
            }
        }
        // Referenced declared slots that stayed on their own nodes.
        let mut slot_to_id = vec![usize::MAX; positions.len()];
        let mut next_id = geometry.nodes().len();
        for (slot, &position) in positions.iter().enumerate() {
            if landing[slot] != Some(None) {
                continue; // unreferenced, or landed on a plane
            }
            geometry
                .add_node(Node::new(position[0], position[1], position[2]))
                .map_err(|error| ParseError {
                    line: 0,
                    message: error.to_string(),
                })?;
            slot_to_id[slot] = next_id;
            next_id += 1;
        }
        // The final node of a referenced slot: the plane node it landed on,
        // or its own.
        let final_id = |slot: usize| landing[slot].unwrap().unwrap_or(slot_to_id[slot]);

        for spec in &segment_defs {
            let mut def = SegmentDef::new(
                NodeId(final_id(spec.a)),
                NodeId(final_id(spec.b)),
                spec.width,
                spec.height,
                spec.sigma,
            );
            if let Some(direction) = spec.width_dir {
                def = def.with_width_dir(direction);
            }
            // A segment the geometry rejects is reported on its own `E` line.
            geometry.add_segment(def).map_err(|error| ParseError {
                line: spec.line,
                message: error.to_string(),
            })?;
        }
        for port in &mut ports {
            port.positive = NodeId(final_id(port.positive.0));
            port.negative = NodeId(final_id(port.negative.0));
        }

        // The `.equiv` classes, as ties: every member that kept a node of
        // its own is tied to the first such member, so the class is one
        // electrical node however many directives built it. A member nothing
        // references has no node to tie; a class that landed on a plane
        // already shares that plane's node.
        let mut classes: Vec<Vec<usize>> = vec![Vec::new(); positions.len()];
        for slot in 0..positions.len() {
            classes[resolve(slot)].push(slot);
        }
        for members in &classes {
            let nodes_of_class: Vec<usize> = members
                .iter()
                .filter_map(|&slot| landing[slot].map(|landed| landed.unwrap_or(slot_to_id[slot])))
                .collect();
            for &other in nodes_of_class.iter().skip(1) {
                if other != nodes_of_class[0] {
                    geometry
                        .add_tie(NodeId(nodes_of_class[0]), NodeId(other))
                        .map_err(|error| ParseError {
                            line: 0,
                            message: error.to_string(),
                        })?;
                }
            }
        }

        let discretization = discretization_of(plane_subdivisions, subdivisions);

        let coupling = if named_couples {
            truncated_coupling(
                plane_bars,
                segment_groups,
                couples,
                &couples_names,
                couples_line,
                geometry.segment_count(),
            )?
        } else {
            Coupling::all_pairs()
        };

        Ok(Deck {
            title,
            geometry,
            ports,
            discretization,
            coupling,
            frequencies,
        })
    }
}

/// A built ground plane: its statement, and the cell-centre nodes its mesh
/// produced — what an endpoint landing in its footprint snaps to.
type PlaneMesh<'a> = (&'a PlaneSpec, Vec<Vec<Option<NodeId>>>);

/// Builds every declared ground plane's mesh into `geometry`, in deck order
/// and ahead of the declared nodes and segments. Returns each plane with the
/// cell-centre nodes its mesh produced, and one [`Subdivision`] per plane bar
/// in geometry order — every bar of a plane carrying that plane's `nhinc`
/// filaments through the thickness.
fn build_plane_meshes<'a>(
    planes: &'a [PlaneSpec],
    geometry: &mut Geometry,
) -> Result<(Vec<PlaneMesh<'a>>, Vec<Subdivision>), ParseError> {
    let mut plane_meshes: Vec<PlaneMesh> = Vec::new();
    let mut plane_subdivisions: Vec<Subdivision> = Vec::new();
    for spec in planes {
        let centres = spec
            .plane
            .build_into_narrowed(geometry, spec.bar_width)
            .map_err(|error| ParseError {
                line: 0,
                message: error.to_string(),
            })?;
        plane_subdivisions.resize(geometry.segment_count(), Subdivision::new(1, spec.nhinc));
        plane_meshes.push((spec, centres));
    }
    Ok((plane_meshes, plane_subdivisions))
}

/// The tie node of a named contact area (`contact equiv_rect` / `contact
/// connection`): the one node every live cell inside its rectangle shares,
/// as [`build_plane_meshes`] built it.
///
/// A rectangle catching no live cell centre ties nothing, which is a deck
/// mistake rather than an invitation to land on a neighbouring cell — the
/// clause named metal the mesh does not have.
fn contact_area_node(
    plane_meshes: &[PlaneMesh],
    node: PlaneNodeSpec,
    index: usize,
) -> Result<NodeId, ParseError> {
    let (spec, centres) = &plane_meshes[node.plane];
    spec.plane
        .equipotential_node(centres, index)
        .map_err(|error| ParseError {
            line: 0,
            message: error.to_string(),
        })?
        .ok_or_else(|| {
            err(
                node.line,
                format!(
                    "ground plane '{}': the contact area named here covers no live cell of the plane's mesh, so it ties nothing; widen it, or raise 'seg1'/'seg2' (or refine it with a 'contact decay_rect' over the same rectangle) so the mesh has a cell centre inside it",
                    spec.name
                ),
            )
        })
}

/// Which plane each in-plane node's `.equiv` class belongs to, keyed by the
/// class's canonical (live) slot.
///
/// An in-plane node's `.equiv` class attaches to *its* plane, wherever the
/// class's canonical node happens to sit: joining a via's segment node to an
/// in-plane node is how a deck wires into a plane, and the join must not
/// depend on which of the two the directive named first. A class that
/// reaches the in-plane nodes of two *different* planes is rejected, on the
/// `.equiv` line that joined them.
fn plane_node_owners(
    plane_nodes: &[PlaneNodeSpec],
    planes: &[PlaneSpec],
    alias_lines: &HashMap<usize, usize>,
    resolve: impl Fn(usize) -> usize,
) -> Result<HashMap<usize, PlaneNodeSpec>, ParseError> {
    let mut plane_node_at: HashMap<usize, PlaneNodeSpec> = HashMap::new();
    for &node in plane_nodes {
        let live = resolve(node.slot);
        match plane_node_at.get(&live) {
            Some(other) if other.plane != node.plane => {
                return Err(err(
                    alias_lines.get(&node.slot).copied().unwrap_or(node.line),
                    format!(
                        "'.equiv' joins in-plane nodes of ground planes '{}' and '{}'; joining two planes to each other is not supported (connect them with a segment)",
                        planes[other.plane].name, planes[node.plane].name
                    ),
                ));
            }
            // A set joining a named contact area to a plain in-plane node
            // of the same plane lands on the contact *area*: attaching to
            // the nearest single cell instead would silently throw away the
            // very thing the clause declared.
            Some(other) if other.equipotential.is_none() && node.equipotential.is_some() => {
                plane_node_at.insert(live, node);
            }
            Some(_) => {}
            None => {
                plane_node_at.insert(live, node);
            }
        }
    }
    Ok(plane_node_at)
}

/// The deck's filament discretization: the plane bars' grids (first, in
/// geometry order) followed by the `E` lines' own, narrowed to the least
/// specific form that still describes every segment.
fn discretization_of(
    plane_subdivisions: Vec<Subdivision>,
    subdivisions: Vec<AxisGrading>,
) -> Discretization {
    let mut all: Vec<AxisGrading> = plane_subdivisions
        .into_iter()
        .map(AxisGrading::from)
        .collect();
    all.extend(subdivisions);
    // A ratio only matters on an axis cut into more than one filament.
    let graded = all.iter().any(|grid| {
        (grid.nw > 1 && grid.width_ratio != 1.0) || (grid.nh > 1 && grid.height_ratio != 1.0)
    });
    if graded {
        return Discretization::PerSegmentGraded(all);
    }
    let subdivisions: Vec<Subdivision> = all
        .iter()
        .map(|grid| Subdivision::new(grid.nw, grid.nh))
        .collect();
    let first = subdivisions[0];
    if subdivisions.iter().all(|&sub| sub == first) {
        Discretization::Uniform(first)
    } else {
        Discretization::PerSegment(subdivisions)
    }
}

/// The coupling a deck that named groups on `.couples` asks for.
///
/// Ground-plane bars come first in the geometry and carry no group tag, so
/// they share the default group with any untagged segment. `couples_line` is
/// the first `.couples` directive's line, which a validation failure of the
/// declaration as a whole is reported on.
fn truncated_coupling(
    plane_bars: usize,
    segment_groups: Vec<String>,
    couples: Vec<[String; 2]>,
    couples_names: &[(usize, String)],
    couples_line: Option<usize>,
    segment_count: usize,
) -> Result<Coupling, ParseError> {
    let mut groups = vec![String::new(); plane_bars];
    groups.extend(segment_groups);
    // A name no segment carries is a typo, not a silent no-op — and a name
    // declared on its own reaches no pair, so it is checked here rather than
    // by `Coupling::validate` below.
    for (line, name) in couples_names {
        if !groups.iter().any(|group| group == name) {
            return Err(err(
                *line,
                format!("'.couples' names group '{name}', which no segment carries"),
            ));
        }
    }
    let mut coupling = Coupling::truncated(groups);
    for [a, b] in couples {
        coupling = coupling.coupled(a, b);
    }
    coupling
        .validate(segment_count)
        .map_err(|error| err(couples_line.unwrap_or(0), error.to_string()))?;
    Ok(coupling)
}

/// What `ndec=0` reads as under [`ParseOptions::fasthenry_compat`].
const COMPAT_ZERO_NDEC: f64 = 0.01;

/// Under [`ParseOptions::fasthenry_compat`], a sweep point is kept while it
/// is at most this multiple of `fmax` (FastHenry's 0.1% slack).
const COMPAT_FMAX_SLACK: f64 = 1.001;

/// The most points one sweep may hold: a guard against an `ndec` so large
/// (or so many decades) that the list itself would exhaust memory.
const MAX_SWEEP_POINTS: f64 = 1e7;

/// The documented `.freq` decade sweep (see the [module
/// documentation](self)): `fmin · 10^(k/ndec)` for every `k ≥ 0` with
/// `k/ndec ≤ log10(fmax/fmin)`. `ndec` may be fractional but must be > 0.
/// The `--freq` override uses this same rule. Errors are messages without a
/// line, for the caller to place.
pub fn decade_sweep(fmin: f64, fmax: f64, ndec: f64) -> Result<Vec<f64>, String> {
    frequency_sweep(fmin, fmax, ndec, false)
}

/// The `fmin · 10^(k/ndec)` sweep point. Where `k/ndec` is a whole number
/// `q` it is the exact `fmin · 10^q` (`powi`), so round decimal frequencies
/// round-trip bitwise.
fn sweep_point(fmin: f64, k: usize, ndec: f64) -> f64 {
    let exponent = k as f64 / ndec;
    let whole = exponent.round();
    if (exponent - whole).abs() <= 1e-9 * whole.abs().max(1.0) {
        fmin * 10f64.powi(whole as i32)
    } else {
        fmin * 10f64.powf(exponent)
    }
}

/// The `.freq` decade sweep; see the module documentation. `ndec` must
/// already be > 0 (the caller maps the compat `ndec=0`/omitted cases).
/// `compat` selects FastHenry's inclusion rule — keep `f(k)` while
/// `f(k) ≤ 1.001 · fmax`, and an empty sweep for `fmin` above that —
/// instead of the documented one, under which `fmax < fmin` is an error.
fn frequency_sweep(fmin: f64, fmax: f64, ndec: f64, compat: bool) -> Result<Vec<f64>, String> {
    if !(fmin.is_finite() && fmin >= 0.0 && fmax.is_finite() && fmax >= 0.0) {
        return Err("frequencies must be finite and ≥ 0".to_string());
    }
    if !(ndec.is_finite() && ndec > 0.0) {
        return Err(format!("ndec must be > 0, got {ndec}"));
    }
    if fmax < fmin && !compat {
        return Err(format!("fmax ({fmax}) is below fmin ({fmin})"));
    }
    if fmin == fmax {
        return Ok(vec![fmin]);
    }
    if fmin == 0.0 {
        return Err(
            "fmin = 0 is only allowed as the single-frequency case (.freq fmin=0 fmax=0 runs the DC solve)"
                .to_string(),
        );
    }
    let ceiling = if compat {
        COMPAT_FMAX_SLACK * fmax
    } else {
        fmax
    };
    if fmin > ceiling {
        return Ok(Vec::new());
    }
    // The last k the rule admits, up to rounding; the documented rule takes
    // exactly these, compat re-checks each candidate point against its
    // ceiling (one more is tried in case rounding fell just short).
    let last = ndec * (ceiling.log10() - fmin.log10());
    if last + 1.0 > MAX_SWEEP_POINTS {
        return Err(format!(
            "the sweep would have about {:.3e} points (at most {MAX_SWEEP_POINTS:e}); lower ndec or narrow fmin..fmax",
            last + 1.0
        ));
    }
    if compat {
        let candidates = (last + 1e-9).floor() as usize + 2;
        Ok((0..candidates)
            .map(|k| sweep_point(fmin, k, ndec))
            .take_while(|&f| f <= ceiling)
            .collect())
    } else {
        let count = (last + 1e-9).floor() as usize + 1;
        Ok((0..count).map(|k| sweep_point(fmin, k, ndec)).collect())
    }
}

#[cfg(test)]
mod tests;
