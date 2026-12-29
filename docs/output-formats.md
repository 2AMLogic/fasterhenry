# Output formats

How a `fasterhenry` run's results reach other tools. The JSON form (always
emitted, to stdout or `--json`) is the primary, versioned one
(`schema_version`, provenance, exact `f64` round-trips); the formats below
exist for tool interop.

## `--zc-mat out.mat` — MATLAB level-4 binary

(Also written as `./Zc.mat`, without the flag, by the drop-in invocation
`fasterhenry <deck>` — see `fasterhenry-cli/README.md` § "Migrating from
FastHenry".)

The format of FastHenry's `Zc.mat`, written from the published on-disk
specification. A MAT v4 file is a sequence of matrices; `fasterhenry`
writes:

| variable | shape | meaning |
|---|---|---|
| `freqs` | 1 × K | the sweep, hertz |
| `Zc_1 … Zc_K` | n_ports × n_ports, complex | the impedance matrix at each frequency, ohms |

Each record is a 20-byte header — `mopt` (int32, `0`: native byte order,
IEEE double, full numeric matrix), `m`, `n`, `imagf` (int32), `namlen`
(int32) — followed by the exact name bytes and, column-major, all real
parts then all imaginary parts. Verified readers: `scipy.io.loadmat`
(round-trips exactly, asserted in CI) and Octave's `-mat4-binary`
(same layout).

MAT v4 has no 3-D matrices, hence one `Zc_k` per frequency rather than a
page stack; a small loader loop is the whole difference.

## `--touchstone out.sNp [--touchstone-z0 OHMS]` — S-parameters

The sweep as a Touchstone file, written from the IBIS Touchstone 2.1
specification's rules for Version 1.0 / 1.1 files. It works on both solve
paths. Name the file `.s1p`, `.s2p`, … for the problem's port count:
readers take the port count from the extension, and `fasterhenry` writes to
whatever path it is given.

**Conversion.** With the per-port reference impedances `Z0_i`,
`F = diag(√Z0_i)` and `Ẑ = F⁻¹ Z F⁻¹`, each frequency holds
`S = (Ẑ − I)(Ẑ + I)⁻¹`. If the conversion is singular, too ill-conditioned
to resolve in double precision, or non-finite, the CLI reports the frequency
and leaves the Touchstone destination untouched. The conditioning check
uses the scaled system's 1-norm condition number to flag solves that risk
losing more than half of double precision's significant digits. Other
requested outputs are written first.

**`--touchstone-z0 <OHMS>`** is one positive finite real value for all
ports, or a comma-separated list with exactly one per port, in **port
order** (as for `--excitation`). The default is `50`. It needs
`--touchstone`. A bad value or a list of the wrong length is refused before
any output is created.

**File.**

```
! fasterhenry 0.2.1
! S-parameters as real/imaginary pairs; frequency in Hz, reference impedance in ohms
! Port[1] = barA
! Port[2] = barB
# Hz S RI R 50
<f> <S11re> <S11im> <S21re> <S21im> <S12re> <S12im> <S22re> <S22im>
```

* The `!` comments give the version, the port labels in port order and the
  units. Any character of a label outside printable ASCII, line breaks
  included, is written as `_`.
* The option line is `# Hz S RI R <z0>` when all references are equal
  (Version 1.0), and `# Hz S RI R <z0_1> … <z0_N>` when they differ
  (Version 1.1). **Fewer readers accept the Version 1.1 form**; use one
  reference for all ports if yours does not.
* One port: `f S11`. Two ports: one line, `f S11 S21 S12 S22` (the format's
  column-wise exception). Three or more: row by row, each matrix row
  starting a new line, at most 4 pairs per line, the frequency on the first
  line of its block only.
* Numbers are written so that they read back as the same `f64`.

**Frequencies** are written in strictly increasing order. A sweep given in
another order (a JSON document's `frequencies_hz`) is sorted, in this file
only. A sweep that repeats a frequency is refused before anything is
written. DC (`0` Hz) is allowed.

A reference far from the impedance levels of the problem (a milliohm bar
against 50 ohms at DC) puts `S` close to `±1`, so recovering `Z` from `S`
loses digits in proportion.

## `--spice out.cir [--spice-freq HZ]` — SPICE subcircuit

A lumped stamp of `Z = R + jωL` at one frequency (default: the sweep's
last). For each port `i`, with external nodes `p<i>`/`n<i>` (current into
`p<i>` is positive):

```
p<i> — L<i> — H_i_1 — H_i_2 — … — vsense<i> — n<i>
```

* `L<i> = L_ii` carries the self inductance; `K_i_j` elements couple the
  port inductors with `K_ij = L_ij / √(L_ii L_jj)`, reproducing the
  inductive off-diagonal terms.
* one `H_i_j` per matrix entry adds `R_ij · I_j` to port `i`'s voltage —
  the resistive part, which coupled inductors cannot express. `vsense<j>`
  is a 0 V source sensing port `j`'s current.
* entries with `R_ij = 0` emit no source; at DC (`f = 0`) the inductors
  are zero and the `K` lines are omitted — a purely resistive stamp.

Because the underlying partial-inductance matrix is positive
semidefinite, `|K_ij| ≤ 1` holds mathematically; floating-point results
within `1e-12` of the bound are clamped.

The subcircuit name (used identically on `.subckt` and `.ends`) comes
from the input file's stem, normalized to one conservative ASCII
identifier token: every character outside `[A-Za-z0-9_]` — whitespace,
tabs, newlines, punctuation including `.`, and any non-ASCII character —
becomes one `_`, so `my coil.inp` exports `my_coil` and `v1.2.inp`
exports `v1_2`, while a simple stem such as `spiral.inp` exports
`spiral` unchanged. A path with no usable stem falls back to
`fasterhenry`. Filename text therefore cannot add tokens or netlist lines.

**Limitations**: linear-small-signal at the chosen frequency only (the
stamp is exact for AC analysis at `--spice-freq` by construction); a
frequency-dependent rerun is a re-export. For a band, or a transient run,
use `--spice-broadband` below.

## `--spice-broadband out.cir --spice-band FMIN FMAX [--spice-tol REL]`

A SPICE subcircuit with the same `p<i>`/`n<i>` nodes that is valid from
`FMIN` to `FMAX` hertz (`0 ≤ FMIN ≤ FMAX`, `FMAX > 0`), for AC sweeps and
transient runs. It is the dense path's modal reduction written as a circuit;
nothing is fitted. It does not depend on the sweep's frequencies, and
`--spice` is unaffected by it.

**Circuit.** Port `i` is its inductor `L<i>`, current-controlled sources for
the port resistances (`H_i_j`) and for the mode resistances (`Hm_i_k`), and
the meter `vsense<i>`. Each kept mode `k` is a loop of `Rm<k>` (1 Ω), `Lm<k>`
(its time constant, in henries), sources `Hp_k_j` and the meter `vmode<k>`.
`K_i_j` elements couple the ports and `Km_k_j` a mode to a port. A mode
whose time constant is zero, or at rounding level, has no `Lm` or `Km`.

**Modes left out** are folded into the port terms at their low-frequency
current, so DC resistance and low-frequency inductance stay exact and the
`R` and `L` of the circuit stay positive semidefinite (the argument is in the
`fasterhenry::solve::broadband` module documentation).

**Error.** `--spice-tol` (default `1e-3`; `0` keeps every mode) bounds
`max |ΔZ_ij| / √(|Z_ii| |Z_jj|)` over the band: the relative error of the
complex impedance for one port. It is measured on 50 log-spaced points per
decade and against the direct LU solve on 8 other points per decade. The
number of modes kept, the band and the largest error are printed on stderr
and in the netlist header. A tolerance below `1e-9` is met if the error is
below `1e-9`. A band from 0 Hz is sampled down to `FMAX·1e-12`, plus 0.

**Limits.**

* Nothing is claimed outside the band, nor between samples beyond the
  smoothness of the error.
* The bound is on `|Z|`: where `ωL ≫ R`, the relative error of `R` alone is
  larger. Ask for a tighter tolerance if the loss matters.
* A transient run is only as good as the band covers the stimulus.
* Dense path only. With the matrix-free path, or when the reduction is
  rejected (memory budget or numerical checks), the run stops with an error
  before writing anything; there is no single-frequency fallback.
* Elements grow as modes × ports, and the system is assembled a second time
  to build the circuit.
* Linear circuit, no capacitance; ngspice syntax is what is tested.

## `--currents out.csv [--excitation PHASORS]` — filament currents

Exposes the loop/filament currents the solve already determines (no new
physics) for a port-current excitation, at every frequency of the sweep.
By default that is **1 A into port 1, every other port open**;
`--excitation` names any other, real or complex, multi-port excitation.
Library equivalents: `MeshSystem::currents` and `IterativeSystem::currents`
(`fasterhenry::currents`), which take any port-current vector, and
`fasterhenry_cli::run_with_currents_excitation`, the entry point behind the
flag; `fasterhenry_cli::currents_frequency_summary` and
`fasterhenry_cli::currents_block` build the JSON block around such solves,
and the Workbench's export calls the same two functions.

**`--excitation <PHASORS>`** is one peak phasor per port, in **port order**
(the order of the rows of the impedance matrix: the `.external` lines in
deck order, or the `ports` of a JSON document), in amperes, comma-separated.
An entry is a real literal (`1`, `-1`, `2.5e-3`), rectangular `re+imj` /
`re-imj` (`0+1j`, `1-2j`) or pure imaginary `imj` (`1j`); whitespace around
an entry is ignored. A negative first entry may be written as is
(`--excitation -1,1`). So, on a two-port deck:

| `--excitation` | meaning |
|---|---|
| (omitted) | `1,0`: 1 A into port 1, port 2 open |
| `1,-1` | differential: 1 A into port 1, out of port 2 |
| `1,1` | common mode |
| `0,1` | port 2 alone |
| `1,0+1j` | quadrature |

The entries must number exactly as the problem has ports — a mismatch is
refused with both counts, a problem without ports with its own message —
and every component must be finite; `nan`, `inf` and anything else are
refused by position. A rejected excitation leaves an existing currents CSV
untouched. `--excitation` needs `--currents`: it is only the
excitation the filament currents are solved for, and the impedance sweep
(`impedance_ohm`, `Zc.mat`, the SPICE stamp) does not depend on it.

**CSV**, streamed (one frequency's rows are in memory at a time), header then
one row per filament per frequency:

| column | unit | meaning |
|---|---|---|
| `frequency_hz` | Hz | sweep frequency |
| `filament`, `segment`, `conductor` | – | indices; a conductor is a connected component of the segment graph, segments joined by a tie included |
| `x_m`, `y_m`, `z_m` | m | filament centroid |
| `current_re_a`, `current_im_a`, `current_abs_a` | A | complex phasor current, positive from the segment's `a` node to `b` |
| `j_abs_a_per_m2` | A/m² | `\|I\|/(w·h)` of the filament |
| `power_w` | W | `½·\|I\|²·R`, `R` = the filament's DC resistance |

**Convention.** Currents are *peak* phasor amplitudes for the stated excitation;
power is time-average power for peak phasors, `½\|I\|²R` (with RMS phasors it
would be `\|I\|²R`). The currents are linear in the excitation: a run with
`1,-1` gives, filament by filament, the port-1-only currents minus the
port-2-only ones.

**JSON.** With the flag, the result gains a top-level `currents` object:

```
"currents": {
  "excitation": [[1.0, 0.0], [-1.0, 0.0]],
  "power_convention": "time-average, peak phasors: P = 0.5*|I|^2*R",
  "by_frequency": [
    {
      "frequency_hz": 1e6,
      "power_balance": { "dissipated_w": …, "input_w": …, "relative_residual": … },
      "conductors": [ … ],
      "segments": [ … ]
    }
  ]
}
```

`excitation` is the phasor applied, as one `[re, im]` pair (amperes, peak)
per port in port order — the default run prints `[[1.0, 0.0], [0.0, 0.0]]`
on a two-port deck. The Workbench's CLI JSON download uses the same numeric
pairs. (The field previously held a string.) `by_frequency[k]` holds
`frequency_hz`, `power_balance`
(`dissipated_w = Σ½\|I\|²R`, `input_w = ½Re(I_pᴴV_p)`, `relative_residual`),
`segments` (summed current and power per segment) and `conductors` (peak `\|J\|`
and its filament and location). Keys are written in alphabetical order, as in
the `conductivity` block. The block is additive: without the flag the
JSON, `Zc.mat` and SPICE outputs are unchanged and `schema_version` stays 1.

**Power balance tolerance.** Dense path: `relative_residual ≲ 1e-9` on the
validation fixtures. Iterative path: bounded by a small multiple of the GMRES
relative-residual tolerance (default `1e-10`), not by machine epsilon. On
either path `½Re(I_pᴴ Z I_p)`, from the sweep's own `impedance_ohm`, equals
`power_balance.dissipated_w` to within that tolerance.

## `conductivity` — effective conductivity of a modeled run

Additive, like `currents`: present only when the problem document declares
a `conductivity` model ([`input-format.md`](input-format.md)), and absent
from every other run — a deck, or a document without one, prints exactly the
result it did before, `schema_version` staying 1. It echoes, per assigned
segment, what the solve did to that segment's σ: the model and its
assumptions, the temperatures, the reference σ, the coefficient, the
material, the dimensions, the scattering inputs and the effective σ the
segment was solved with. It comes from the same function the solve applied,
so the echo is what was solved: a control problem with the echoed
`effective_sigma_s_per_m` as a plain `sigma` reproduces the sweep bit for bit.
Keys are written in alphabetical order, as in the `currents` block.

For the 68 nm × 45 nm Cu line of `input-format.md`, solved at 85 °C:

```
"conductivity": {
  "reference_temperature_k": 293.15,
  "segments": [
    {
      "alpha_per_k": 0.003947,
      "assumptions": "Chawla et al. (2011) Eq. (6): Dingle's rectangular-wire surface term (Eq. (5), for width and height above the mean free path) plus the Mayadas-Shatzkes grain term with its D/w correction; the grain reflection R and grain size D are that paper's small-grain wire sample, not copper in general",
      "bulk_resistivity_ohm_m": 2.1664741379310346e-8,
      "effective_resistivity_ohm_m": 4.1092041909717414e-8,
      "effective_sigma_s_per_m": 24335612.28709642,
      "grain_reflection": 0.3,
      "grain_size_m": 1.15e-7,
      "height_m": 4.5e-8,
      "material": "cu",
      "mean_free_path_m": 3.9e-8,
      "model": "chawla_eq6_wire",
      "reference_sigma_s_per_m": 58000000.0,
      "segment": 0,
      "size_excess_ohm_m": 1.9427300530407067e-8,
      "size_resistivity_ratio": 2.1267834307636098,
      "specularity": 0.0,
      "temperature_ratio": 1.256555,
      "width_m": 6.8e-8
    }
  ],
  "size_effects": true,
  "temperature_k": 358.15,
  "temperature_model": "rho(T) = (1/sigma) * [1 + alpha_per_k * (temperature_k - reference_temperature_k)]; with size_effects, the reference-temperature excess rho_size(Tref) - rho_bulk(Tref) is added once, unchanged: a fixed-excess approximation that holds near room temperature"
}
```

| field | unit | meaning |
|---|---|---|
| `temperature_k`, `reference_temperature_k` | K | the temperature of the run, and the temperature the declared σ is stated at |
| `size_effects` | – | whether a size effect was added |
| `temperature_model` | – | the temperature rule, stated once for every segment |
| `segments[k]` | – | one entry per assigned segment, in segment order; a segment assigned `null` keeps its σ and is not listed |
| `.segment` | – | index of the segment in `geometry.segments` |
| `.material` | – | the assigned metal: `cu`, `ru` or `co` |
| `.model` | – | the expression applied: `chawla_eq6_wire`, `diffuse_film`, or `bulk` for no size effect |
| `.assumptions` | – | what that expression assumes about the segment |
| `.reference_sigma_s_per_m` | S/m | the segment's declared σ: the bulk reference conductivity |
| `.alpha_per_k` | 1/K | the volume-resistivity coefficient, when one was supplied |
| `.width_m`, `.height_m` | m | the segment's conducting cross-section |
| `.mean_free_path_m`, `.specularity` | m, – | scattering inputs that were applied; absent under `bulk` |
| `.grain_reflection`, `.grain_size_m` | –, m | the grain-boundary inputs of `chawla_eq6_wire`; absent for every other model |
| `.temperature_ratio` | – | `ρbulk(T) / ρbulk(Tref) = 1 + α (T − Tref)` |
| `.size_resistivity_ratio` | – | `ρsize(Tref) / ρbulk(Tref)`; exactly 1 under `bulk` |
| `.bulk_resistivity_ohm_m` | Ω·m | `ρbulk(T)`, the reference resistivity scaled to the run temperature |
| `.size_excess_ohm_m` | Ω·m | `ρsize(Tref) − ρbulk(Tref)`, added to it once; 0 under `bulk` |
| `.effective_resistivity_ohm_m` | Ω·m | their sum: the resistivity the segment was solved with |
| `.effective_sigma_s_per_m` | S/m | its reciprocal: the σ the segment was solved with |

## Validation of the MAT and SPICE formats

`tests/roundtrip.rs` checks the MAT byte layout structurally; CI loads a
generated file with `scipy.io.loadmat` and compares against the JSON
output; the SPICE stamp is exercised end-to-end in CI (`tools/spice_check.py`):
the exported subcircuit is driven in ngspice with a 1 A AC source on each port
in turn, for a one-port deck (`spiral.inp`) and a two-port deck (`twobar.inp`,
which emits the `K` mutual and the off-diagonal `H` sources), and every `V(p_i)`
is compared with the JSON `Z_ij(1 GHz)` in both parts to a relative tolerance
of 1e-6.
`tools/spice_broadband_check.py` checks the broadband export the same way:
an AC sweep at every frequency of the JSON sweep for each driven port, with
all modes and with modes left out; a current-ramp transient against the
closed form of the modal circuit; and the `--spice` stamp as a negative
control that must fail the band check.
