# JSON problem input format

The CLI reads a problem from one file, and picks the format **by file
extension**: `.inp` and `.fh` are parsed as FastHenry decks, **any other
extension** as the JSON problem document described here
(`fasterhenry-cli/src/lib.rs`, `read_inputs_reporting_with`).

That is worth stating first because it is the easiest mistake to make: a JSON
document named `problem.inp` is parsed as a deck and fails with a deck
syntax error, not a JSON one. Name it `.json` (or anything that is not
`.inp`/`.fh`).

Both formats produce a `Problem`. Decks expand planes during parsing. JSON
retains the plane declarations until the solver prepares the geometry.
For the deck, see
[`fasthenry-compat.md`](fasthenry-compat.md); for what comes back out, see
[`output-formats.md`](output-formats.md).

**Units are SI throughout**: metres, siemens per metre, hertz. There is no
`.units`-style scale factor in the JSON form.

## The document

A problem document is a JSON object with four required keys and four optional keys.

| key | type | required | meaning |
|---|---|---|---|
| `geometry` | object | **yes** | the nodes and the segments connecting them |
| `planes` | array | no — defaults to `[]` | named rectangular ground planes |
| `plane_connections` | array | no — defaults to `[]` | declared nodes to connect to a plane |
| `ports` | array | **yes** | terminal pairs, in the row/column order of the result matrix |
| `discretization` | tagged object | **yes** | how each declared segment is cut into filaments |
| `coupling` | object | no — defaults to coupling every pair | which conductor groups are magnetically coupled |
| `frequencies_hz` | array of number | **yes** | the frequency sweep, hertz |
| `conductivity` | object | no — defaults to no model | an optional temperature- and size-effect model that replaces assigned segments' `sigma` with an effective conductivity |

**Unknown keys are rejected throughout the document**, including nested
objects such as holes, contacts and conductivity assignments. A spelling
error can also leave a required field missing. The parser reports the
unknown key or the missing field.

Serialization omits empty `planes` and `plane_connections` arrays, `coupling`
when it carries no group tags and truncates nothing, and `conductivity`
when the problem has no model. Older documents round-trip unchanged.

An empty `"geometry": {}` parses — all of its keys default to empty — as do
empty `ports` and `frequencies_hz` arrays. Such a document is rejected by the
*solve* rather than the parse: `no ports` or `no frequencies` when either list
is empty, and a port naming a node the geometry does not have is reported
against the port's index.

## `geometry`

```
"geometry": { "nodes": [ … ], "segments": [ … ], "ties": [ … ] }
```

All three keys default to the empty array.

Geometry is **validated as it is parsed**: a non-finite coordinate, a segment
referring to a node that does not exist, a zero-length segment, a
non-positive or non-finite width, height or conductivity, a width
direction that is zero or parallel to the segment, and a tie that names a
node that does not exist or one node twice are all rejected at parse
time, with the index of the offending node, segment or tie in the message.
Every geometry that parses is therefore a valid one.

### `nodes[]`

A point where segments begin, end, and join.

| field | type | required | meaning |
|---|---|---|---|
| `x`, `y`, `z` | number | **yes** | coordinates, metres |

Two segments meet at a shared **node index**. A [`ties`](#ties) entry joins
two nodes electrically without a segment between them, and a
[`plane_connections`](#plane_connections) entry can also join nodes to
the same plane cell or patch. Equal coordinates alone do not connect nodes.

### `segments[]`

A straight conductor of rectangular cross-section between two nodes. Current
flows from `a` to `b`.

| field | type | required | meaning |
|---|---|---|---|
| `a`, `b` | integer | **yes** | indices into `nodes` (0-based) |
| `width` | number | **yes** | cross-section extent along the width direction, metres |
| `height` | number | **yes** | cross-section extent along the height direction, metres |
| `sigma` | number | **yes** | conductivity, S/m (copper ≈ `5.8e7`) |
| `width_dir` | `[x, y, z]` | no | explicit cross-section orientation |

`a` and `b` are bare integers, not objects: `{ "a": 0, "b": 1, … }`.

`width_dir` need not be normalized nor exactly perpendicular to the segment —
its component perpendicular to the centreline is what is used. Omit it to get
the default orientation; it is likewise left out again when a segment that
does not set it is serialized back to JSON.

### `ties[]`

An optional list of node-index pairs that are one **electrical node**
without being the same node: what an ideal connection between the two
points would make them. Neither node moves — a segment ending on one of them
keeps its own end point — and current passes between them as through a branch
of zero impedance. A deck's `.equiv` between two defined nodes becomes a tie
here.

| each tie | type | required | meaning |
|---|---|---|---|
| `[a, b]` | array of two integers | **yes** | indices into `nodes` (0-based), two different nodes |

Ties chain — `a` tied to `b` and `b` to `c` makes all three one node — and
repeating a tie, or closing a ring of them, changes nothing. A port whose two
terminals a tie joins has no impedance and is rejected by the solve, like a
port on one node. The key is left out when a problem with no ties is
serialized back to JSON, so older documents round-trip unchanged.

## `ports`

Each port is the terminal pair at which an impedance is extracted. The array
order is the row and column order of the result matrix.

| field | type | required | meaning |
|---|---|---|---|
| `positive` | integer | **yes** | node index at which the port current enters |
| `negative` | integer | **yes** | node index at which it leaves |
| `name` | string | no | label, carried through to the results |

Swapping `positive` and `negative` flips the sign of that port's off-diagonal
impedances and leaves its self-impedance unchanged. At least one port is
required — by the solve, not by the parse.

A port object rejects unknown keys, like a node or a segment.
`{ "positive": 0, "negative": 1, "typo": true }` is an error naming `typo`,
and the same holds whether the key the typo hit is optional or required: a
misspelled `name` (`"nmae"`) is reported as ``unknown field `nmae` `` instead
of being silently dropped to leave the port unnamed, and a misspelled
`positive` (`"positiv"`) is reported as ``unknown field `positiv` `` —
naming the key you wrote, not the one you meant.

## `discretization`

Use exactly one key to name the scheme. Its value sets the filament grid
for the segments in `geometry.segments`. Generated [plane bars](#planes)
always use one filament each.

| key | payload | meaning |
|---|---|---|
| `uniform` | `{"nw": 3, "nh": 2}` | the same uniform `nw × nh` filament grid on every segment |
| `per_segment` | `[{"nw": 3, "nh": 2}]` | one uniform grid per segment, **in segment order** — one entry per segment |
| `graded` | `{"nw": 4, "nh": 4, "ratio": 2.0}` | the same surface-graded grid on every segment |
| `skin_depth` | `{"frequency_hz": 1e9, "target_skin_depths": 0.5, "ratio": 2.0, "max_per_axis": 32}` | graded, with counts chosen per segment from the skin depth at a frequency of interest |
| `per_segment_graded` | `[{"nw": 4, "nh": 4, "width_ratio": 2.0, "height_ratio": 1.5}]` | one grid per segment, each with its own ratio per axis — one entry per segment |

So, for example, `"discretization": { "uniform": { "nw": 3, "nh": 2 } }`.

- `nw` and `nh` are filament counts across the width and the height.
- `ratio` (and `width_ratio` / `height_ratio`) is the ratio of adjacent
  filament extents, coarsening **inward from both faces**: it must be finite
  and at least 1. A ratio of exactly `1.0` reproduces the uniform grid of the
  same counts bit for bit.
- `target_skin_depths` is the thickness of the surface filaments in skin
  depths; values below 1 resolve the current profile within the skin, and
  `0.5` is a reasonable default. At `frequency_hz` of 0 the skin depth is
  infinite and every segment becomes a single filament.
- `max_per_axis` bounds the filament count per axis. It caps **cost**, not
  numerical safety: a grid that is selected and then turns out to be
  numerically unusable is reported as an error, never silently coarsened.
  **It has no default in JSON** — unlike the Rust constructor, which fills in
  32 — so it must be written out explicitly in a `skin_depth` payload.
- `per_segment` and `per_segment_graded` are **positional**: entry *i*
  applies to segment *i* of `geometry.segments`.

A `discretization` payload rejects unknown keys, like every other object in
the document. `{"uniform": {"nw": 3, "nh": 2, "typo": 1}}` is an error naming
`typo`, as the same typo at the top level of the document already was — a
misspelled grading parameter is caught at parse time, not left to silently
change the grid that is solved.

Grading ratios are checked when the problem is **solved**, not when it is
parsed, so an out-of-range `ratio` surfaces as a solve error naming the
segment, axis, counts and ratio.

## `coupling`

Which groups of conductors are magnetically coupled. Both keys are optional.

| field | type | default | meaning |
|---|---|---|---|
| `segment_groups` | array of string | `[]` | the group each segment belongs to, **in segment order** |
| `couples` | array of `[a, b]` pairs | absent | the cross-group pairs whose mutual inductance is kept |

**An absent `coupling` — and an absent `couples` — couples every pair**, and
ignores the group names entirely. Truncation starts only once `couples` is
present. A group is always coupled to itself, so `"couples": []` keeps each
group's internal mutual inductance and drops every cross-group term.

Segments past the end of `segment_groups`, and entries that are the empty
string, belong to the default group.

Checked when the problem is solved: a `couples` entry naming a group that no
segment belongs to is rejected as a typo rather than treated as a no-op, as
is a `segment_groups` longer than the segment count. A **non-transitive**
declaration — two groups reachable only through a third — is also rejected,
because it can make the inductance matrix indefinite and the solve
unphysical; declare the whole clique.

Truncating a coupling is a physical approximation, not a free speed-up. The
rules of thumb for when it is safe, and the warnings emitted for pairs that
are too close to justify it, are in the `fasterhenry::coupling` module
documentation.

## `frequencies_hz`

The sweep, in hertz, in the order the results are reported. `0.0` is a valid
entry and means DC — the impedance is then exactly real.

The CLI's `--freq FMIN_HZ FMAX_HZ NDEC` replaces this list for one run,
log-spaced at `NDEC` points per decade, without editing the document.

## `conductivity`

By default, every segment uses its declared `sigma`. This also applies to
all `.inp` and `.fh` decks. When a JSON problem supplies a `conductivity`
section, each assigned segment uses an **effective conductivity**. Its
`sigma` sets the bulk conductivity at the reference temperature. The model
scales the corresponding resistivity to the run temperature. Enabling size
effects adds a scattering contribution to that resistivity, lowering the
effective conductivity. The material selects the scattering parameters;
`al` and `w` have none, so they take the temperature scaling only.
The "Conductivity model" section of the `fasterhenry-cli` README gives the
models, their limits and the published parameters.

| field | type | required | meaning |
|---|---|---|---|
| `temperature_k` | number | **yes** | the temperature of the run, kelvin |
| `reference_temperature_k` | number | **yes** | the temperature each segment's `sigma` is stated at, kelvin |
| `size_effects` | boolean | no — `false` | add the assigned material's nanoscale size effect |
| `segments` | array | **yes** | one entry per segment, **in segment order**: an assignment object, or `null` to leave that segment's `sigma` untouched |

An assignment object has two keys:

| field | type | required | meaning |
|---|---|---|---|
| `material` | one of `cu`, `ru`, `co`, `al`, `w` | **yes** | the segment's metal, echoed with the result. It selects the sourced scattering parameters of `size_effects`: copper, ruthenium and cobalt have them, aluminum and tungsten have none |
| `alpha_per_k` | number | when the temperature changes | the volume-resistivity coefficient α in K⁻¹: `ρ(T) = ρ(Tref) · [1 + α (T − Tref)]` |

So a Cu line whose `sigma` is stated at 20 °C, solved at 85 °C with its size
effect, is assigned with:

```
"conductivity": {
  "temperature_k": 358.15,
  "reference_temperature_k": 293.15,
  "size_effects": true,
  "segments": [{ "material": "cu", "alpha_per_k": 0.003947 }]
}
```

- `segments` is **positional**, like `per_segment` above: entry *i* applies
  to segment *i* of `geometry.segments`. A `null` entry keeps that segment's
  σ exactly as declared.
- With `size_effects` off and the two temperatures equal, an assignment
  changes nothing: its segment is solved with the declared σ bit for bit,
  whatever its material. Otherwise the effective conductivity replaces the
  declared σ before the segment is discretized and assembled, and the result
  JSON echoes it in a `conductivity` object
  ([`output-formats.md`](output-formats.md)).
- `alpha_per_k` is an input, not a looked-up constant: there is no built-in
  table of temperature coefficients. A run temperature that differs from the
  reference without one is an error.
- `al` and `w` are assigned for the temperature rule alone, which reads only
  the segment's `sigma` and its `alpha_per_k`: the effective conductivity is
  `sigma / (1 + α (T − Tref))`, as for any other metal with `size_effects`
  off. No mean free path or scattering parameter has been read from a
  publication for either, so with `size_effects` on, a segment assigned one
  is an error naming the metal — never a solve with another metal's
  parameters.
- Checked when the problem is **solved**, never silently worked around: a
  temperature that is not a positive finite number, a missing or non-finite
  `alpha_per_k` on a temperature change, an assignment count other than the
  segment count, an `al` or `w` segment under `size_effects`, a `cu` segment
  too small for its expression under `size_effects` (its width and height
  must both exceed the 39 nm mean free path), or an effective resistivity
  that is not positive. Each is an error naming the cause.
- `material` is strict at parse time: a metal outside the list, such as
  `"au"`, is an error naming it, as is a typo in any other key of this
  section.

## `planes`

Each entry describes a horizontal, rectangular `GroundPlane`. All coordinates
and lengths are in metres. The [via example](#a-via-and-a-ground-plane)
combines a plane with a conductivity model.

| field | meaning |
|---|---|
| `name` | unique, nonblank, case-sensitive string |
| `lo`, `hi` | lower and upper corners of the footprint, each `[x, y]` |
| `z_top`, `thickness` | top surface and positive thickness extending down from it |
| `nx`, `ny` | positive integer background cell counts along x and y |
| `sigma` | positive conductivity in S/m, used by every bar of this plane |
| `holes` | optional array of cells to remove by shape |
| `contacts` | optional array of locally refined rectangles |
| `equipotentials` | optional array of rectangles whose live cells are shorted together |

The three optional arrays default to empty. Each hole has one shape key.

| example | cells removed |
|---|---|
| `{"rect":{"lo":[0,0],"hi":[0.002,0.001]}}` | centres strictly inside the rectangle |
| `{"point":{"at":[0.001,0.002]}}` | every cell containing the point, including shared edges and corners |
| `{"circle":{"centre":[0.002,0.001],"radius":0.0005}}` | centres within or on the circle, with a nonnegative radius |

Each contact has `lo` and `hi` corners, `cells` giving two positive fine
cell counts and `ratio` giving two growth factors of at least 1, in x, y
order. Cells grow outwards up to the background spacing. A ratio of 1
keeps that axis fine. Refinement extends in bands across the plane.
The JSON reader limits all planes together to 1,000,000 cells after
refinement, counted before holes. This limits the size of the meshed
geometry, not the memory needed to solve it: a mesh well under the limit
can still exceed the available memory. The browser build refuses a problem
over its filament cap before building the planes.

An equipotential has only `lo` and `hi`. All live cell centres in that
rectangle, edges included, share a node at their mean position. Patches
that share a cell merge. A contact refines the grid independently of
these electrical connections.

The solver appends plane nodes and bars in plane order after the declared
geometry. Each bar joins adjacent live cells and uses **one filament**
and the default coupling group `""`. All five discretization schemes apply
only to declared segments. Size `per_segment`, `per_segment_graded` and
`conductivity.segments` to `geometry.segments` alone. Likewise,
`coupling.segment_groups` can tag at most those segments. To couple a
group named `"vias"` to the plane under truncation, include `["vias", ""]`
in `coupling.couples`.

## `plane_connections`

Each entry binds a zero-based `geometry.nodes` index to one named plane.
All segment ends, port terminals and [`ties`](#ties) ends using that node
follow the connection; a tie whose two ends then land on the same plane node
is dropped, being that node already.
Each node can have at most one entry. Node indices in input ports and
segments always refer to declared nodes. The result reports resolved port terminals
and includes the generated bars in counts and current output.

- `{"node":1,"plane":"ground"}` uses node 1's coordinates. The point must
  lie within the footprint and thickness, including their boundaries,
  and touch at least one live cell. A point in a removed cell is an error.
  Valid points snap to the nearest live cell centre in x and y, as in a deck.
- `{"node":2,"plane":"ground","equipotential":0}` selects the first patch
  on that plane regardless of node 2's coordinates. The index must exist
  and the patch must cover at least one live cell centre.

The declared geometry must be valid before snapping. A connection that
collapses a segment to zero length also fails when the mesh is built.

## A minimal example

A 1 mm copper trace, 100 µm × 35 µm, excited between its two ends and swept
from DC to 1 GHz:

```json
{
  "geometry": {
    "nodes": [
      { "x": 0.0, "y": 0.0, "z": 0.0 },
      { "x": 1e-3, "y": 0.0, "z": 0.0 }
    ],
    "segments": [
      { "a": 0, "b": 1, "width": 1e-4, "height": 3.5e-5, "sigma": 5.8e7 }
    ]
  },
  "ports": [{ "positive": 0, "negative": 1 }],
  "discretization": { "uniform": { "nw": 3, "nh": 2 } },
  "frequencies_hz": [0.0, 1e6, 1e9]
}
```

## A fuller example

A three-segment coil folded back on itself and, 50 mm away, a separate
one-segment sense trace. Filament counts are chosen from the skin depth at
1 GHz, the mutual inductance between the two is truncated — the groups
`coil` and `sense` are coupled to themselves but not to each other — and
the sense segment is given an explicit cross-section orientation:

```json
{
  "geometry": {
    "nodes": [
      { "x": 0.0, "y": 0.0, "z": 0.0 },
      { "x": 2e-3, "y": 0.0, "z": 0.0 },
      { "x": 2e-3, "y": 2e-4, "z": 0.0 },
      { "x": 0.0, "y": 2e-4, "z": 0.0 },
      { "x": 0.0, "y": 5e-2, "z": 0.0 },
      { "x": 2e-3, "y": 5e-2, "z": 0.0 }
    ],
    "segments": [
      { "a": 0, "b": 1, "width": 5e-5, "height": 1.8e-5, "sigma": 5.8e7 },
      { "a": 1, "b": 2, "width": 5e-5, "height": 1.8e-5, "sigma": 5.8e7 },
      { "a": 2, "b": 3, "width": 5e-5, "height": 1.8e-5, "sigma": 5.8e7 },
      {
        "a": 4,
        "b": 5,
        "width": 5e-5,
        "height": 1.8e-5,
        "sigma": 5.8e7,
        "width_dir": [0.0, 0.0, 1.0]
      }
    ]
  },
  "ports": [
    { "positive": 0, "negative": 3, "name": "coil" },
    { "positive": 4, "negative": 5, "name": "sense" }
  ],
  "discretization": {
    "skin_depth": {
      "frequency_hz": 1e9,
      "target_skin_depths": 0.5,
      "ratio": 2.0,
      "max_per_axis": 16
    }
  },
  "coupling": {
    "segment_groups": ["coil", "coil", "coil", "sense"],
    "couples": []
  },
  "frequencies_hz": [0.0, 1e8, 1e9]
}
```

## A via and a ground plane

Current enters the top of a copper via at node 0, flows into the plane
at node 1 and leaves through a shorted patch at node 2. The temperature
model applies to the via alone.

```json
{
  "geometry": {
    "nodes": [
      { "x": 0.001, "y": 0.001, "z": 0.0005 },
      { "x": 0.001, "y": 0.001, "z": 0 },
      { "x": 0.009, "y": 0.005, "z": 0 }
    ],
    "segments": [{ "a": 0, "b": 1, "width": 2e-4, "height": 2e-4, "sigma": 5.8e7 }]
  },
  "planes": [{
    "name": "ground", "lo": [0, 0], "hi": [0.01, 0.006],
    "z_top": 0, "thickness": 3.5e-5, "nx": 5, "ny": 3, "sigma": 5.8e7,
    "holes": [{ "point": { "at": [0.001, 0.005] } }],
    "contacts": [{ "lo": [0, 0], "hi": [0.002, 0.002], "cells": [2, 2], "ratio": [2, 2] }],
    "equipotentials": [{ "lo": [0.006, 0.004], "hi": [0.01, 0.006] }]
  }],
  "plane_connections": [
    { "node": 1, "plane": "ground" },
    { "node": 2, "plane": "ground", "equipotential": 0 }
  ],
  "ports": [{ "positive": 0, "negative": 2 }],
  "discretization": { "per_segment": [{ "nw": 2, "nh": 2 }] },
  "conductivity": {
    "temperature_k": 358.15, "reference_temperature_k": 293.15,
    "segments": [{ "material": "cu", "alpha_per_k": 0.003947 }]
  },
  "frequencies_hz": [0, 1e6]
}
```

`fasterhenry-cli/tests/input_format_doc.rs` extracts and solves all three
examples from this file.
