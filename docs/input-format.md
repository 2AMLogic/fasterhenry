# JSON problem input format

The CLI reads a problem from one file, and picks the format **by file
extension**: `.inp` and `.fh` are parsed as FastHenry decks, **any other
extension** as the JSON problem document described here
(`fasterhenry-cli/src/lib.rs`, `read_inputs_reporting_with`).

That is worth stating first because it is the easiest mistake to make: a JSON
document named `problem.inp` is parsed as a deck and fails with a deck
syntax error, not a JSON one. Name it `.json` (or anything that is not
`.inp`/`.fh`).

Both spellings produce the same `Problem` value — a deck is converted into one
after parsing — so the deck dialect is not a different data model, just a
different surface. For the deck, see
[`fasthenry-compat.md`](fasthenry-compat.md); for what comes back out, see
[`output-formats.md`](output-formats.md).

**Units are SI throughout**: metres, siemens per metre, hertz. There is no
`.units`-style scale factor in the JSON form.

## The document

A problem document is a JSON object with six keys:

| key | type | required | meaning |
|---|---|---|---|
| `geometry` | object | **yes** | the nodes and the segments connecting them |
| `ports` | array | **yes** | terminal pairs, in the row/column order of the result matrix |
| `discretization` | tagged object | **yes** | how each segment is cut into filaments |
| `coupling` | object | no — defaults to coupling every pair | which conductor groups are magnetically coupled |
| `frequencies_hz` | array of number | **yes** | the frequency sweep, hertz |
| `conductivity` | object | no — defaults to no model | an optional temperature- and size-effect model that replaces assigned segments' `sigma` with an effective conductivity |

**Unknown keys at this level are rejected** — a typo is an error, not a
silently ignored field. The same holds everywhere else in the document: in
`geometry`, for each node and segment, in `coupling`, inside a port object
(see [`ports`](#ports)), inside every `discretization` payload (see
[Discretization](#discretization) below), and in `conductivity` and in each
of its assignment objects (see [`conductivity`](#conductivity) below). A
stray key anywhere is rejected, with the offending key named in the error.

`coupling` and `conductivity` are the optional keys. `coupling` is left out
again when a problem is serialized back to JSON if it carries no group tags
and truncates nothing, and `conductivity` when the problem has no model — so
a document written before either key existed round-trips unchanged.

An empty `"geometry": {}` parses — both of its keys default to empty — as do
empty `ports` and `frequencies_hz` arrays. Such a document is rejected by the
*solve* rather than the parse: `no ports` or `no frequencies` when either list
is empty, and a port naming a node the geometry does not have is reported
against the port's index.

## `geometry`

```
"geometry": { "nodes": [ … ], "segments": [ … ] }
```

Both keys default to the empty array.

Geometry is **validated as it is parsed**: a non-finite coordinate, a segment
referring to a node that does not exist, a zero-length segment, a
non-positive or non-finite width, height or conductivity, and a width
direction that is zero or parallel to the segment are all rejected at parse
time, with the index of the offending node or segment in the message. Every
geometry that parses is therefore a valid one.

### `nodes[]`

A point where segments begin, end, and join.

| field | type | required | meaning |
|---|---|---|---|
| `x`, `y`, `z` | number | **yes** | coordinates, metres |

Two segments meet because they name the **same node index** — that, and only
that, is what records a connection.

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

Exactly one key, naming the scheme; its value is the payload. The five
schemes are:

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

Opt-in. Absent — the default, and always for a `.inp`/`.fh` deck — every
segment is solved with the `sigma` it declares. Present, each segment it
assigns is solved with an **effective conductivity** instead: its `sigma`,
taken as the bulk value at a reference temperature, scaled to the run
temperature and — when size effects are switched on — raised by the
resistivity the material adds at nanoscale dimensions. The segment's own
`sigma` is the bulk reference whatever its value; naming a material only
selects the scattering parameters. The models, the published parameters
behind them and their limits are in the `fasterhenry-cli` README, section
"Conductivity model".

| field | type | required | meaning |
|---|---|---|---|
| `temperature_k` | number | **yes** | the temperature of the run, kelvin |
| `reference_temperature_k` | number | **yes** | the temperature each segment's `sigma` is stated at, kelvin |
| `size_effects` | boolean | no — `false` | add the assigned material's nanoscale size effect |
| `segments` | array | **yes** | one entry per segment, **in segment order**: an assignment object, or `null` to leave that segment's `sigma` untouched |

An assignment object has two keys:

| field | type | required | meaning |
|---|---|---|---|
| `material` | one of `cu`, `ru`, `co` | **yes** | which sourced scattering parameters apply |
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
- Checked when the problem is **solved**, never silently worked around: a
  temperature that is not a positive finite number, a missing or non-finite
  `alpha_per_k` on a temperature change, an assignment count other than the
  segment count, a `cu` segment too small for its expression under
  `size_effects` (its width and height must both exceed the 39 nm mean free
  path), or an effective resistivity that is not positive. Each is an error
  naming the cause.
- `material` is strict at parse time: `"al"` is an error naming it, as is a
  typo in any other key of this section.

## Ground planes are not expressible in JSON

**A ground plane cannot be declared in a JSON problem document.** There is no
`planes` key, and the plane specification type carries no JSON
representation at all — its extent, cell counts, holes, contact regions and
equipotentials have no serialized form.

An *already-meshed* plane is representable, because a meshed plane is only
nodes and segments, but writing one out by hand is impractical. To use a
ground plane, either:

- write an `.inp` deck and use `G` with `.hole` / `.contact` — see
  [`fasthenry-compat.md`](fasthenry-compat.md) § "Ground planes"; a deck's
  plane is expanded into ordinary nodes and segments while it is parsed, so
  it never needs a JSON form; or
- build the problem through the library API with
  `fasterhenry::plane::GroundPlane`.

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

Both examples above are extracted from this file and parsed as problem
documents by a test (`fasterhenry-cli/tests/input_format_doc.rs`), so they
cannot drift away from the schema.
