#!/usr/bin/env python3
"""Independent PyPEEC reference for the fasterhenry validation fixture.

Builds the M0 validation fixture — the 2-turn square spiral also used by
klayout-tools (docs/design/mom-validation.md §5) — as a PyPEEC voxel
geometry (1 µm voxels), solves it with a 1 A current source across the
terminals at DC and at 1 kHz, and writes the terminal impedance as JSON:

    {"pypeec_version": ..., "r_ohm": ..., "l_h": ..., ...}

Usage:
    python3 tools/pypeec_reference.py [--out OUT.json] [--voxel-um 1.0]
                                      [--fixture FIXTURE]

`--fixture` selects what is built: the `spiral` above (the default), the
`plane` / `plane-solid` pair behind the ground-plane slot differential, or
the `contact` / `contact-near` pair behind the graded contact-region
differential (issue #36), or the `coupled` two-port impedance sweep.

The fasterhenry test `tests/spiral_validation.rs` reads that JSON and
asserts agreement within 2 % on L; `tests/plane_validation.rs` reads the
plane and contact pairs. The coupled fixture records a row-major 2 × 2
matrix in ohms per frequency for the library and Touchstone gates. CI
regenerates the references.

Each file also carries a `geometry` object stating the fixture geometry this
script solved (`fixture_geometry`). The Rust gates assert it against their
own constants before comparing impedances, so the two hand-kept definitions
of a fixture cannot drift apart unnoticed (issue #369).

PyPEEC is MPL-2.0 (Thomas Guillod, Dartmouth College); this script is an
independent consumer of its public solver API.
"""

from __future__ import annotations

import argparse
from copy import deepcopy
import json
import time

import numpy as np

import pypeec
from pypeec.run import mesher, solver

# ---------------------------------------------------------------------------
# The fixture. This is a *copy*, in a second language, of the definition in
# `fasterhenry/tests/common/mod.rs` — `square_spiral_segments` and the
# `SPIRAL_*` / `W_UM` / `T_UM` / `COPPER` constants beside it. (The same
# construction klayout-tools validates its MoM PEEC against, as
# `square_spiral_segments(2, 60, 15)`.) The copy exists because the
# reference has to stay an independent discretization and solve, so it
# cannot import the Rust fixture.
#
# The agreement is no longer left to prose: `fixture_geometry` below writes
# the geometry this run solved into the reference JSON, and the Rust gates
# assert it equals their own constants before comparing any impedance
# (issue #369).
# ---------------------------------------------------------------------------


def square_spiral_segments(turns: int, start_len_um: float, pitch_um: float):
    """Right-angle square spiral centrelines, in winding order (µm)."""
    directions = [(1.0, 0.0), (0.0, 1.0), (-1.0, 0.0), (0.0, -1.0)]
    pos = (0.0, 0.0)
    length = start_len_um
    segments = []
    for k in range(turns * 4):
        direction = directions[k % 4]
        end = (pos[0] + direction[0] * length, pos[1] + direction[1] * length)
        segments.append((pos, end))
        pos = end
        if k % 2 == 1:
            length += pitch_um
    return segments


# The spiral's construction: 2 turns, 60 µm starting side, 15 µm pitch
# growth per turn (segment lengths 60, 60, 75, 75, 90, 90, 105, 105 µm).
SPIRAL_TURNS = 2
SPIRAL_START_UM = 60.0
SPIRAL_PITCH_UM = 15.0
W_UM = 2.0  # trace width
T_UM = 2.0  # trace thickness
MATERIAL = "copper"
SIGMA = 5.8e7  # S/m
FREQ_AC = 1.0e3  # low-frequency solve for L (skin depth 2.09 mm >> cross-section)


# The plane-with-hole fixture: 1.2 x 0.8 x 0.02 mm copper sheet with a
# 0.2 x 0.64 mm slot, current driven across the short ends (around the
# slot). Everything in metres.
PLANE_LO = [0.0, 0.0]
PLANE_HI = [1.2e-3, 0.8e-3]
PLANE_T = 20e-6
PLANE_HOLE = ([0.5e-3, 0.0], [0.7e-3, 0.64e-3])


def voxel_geometry(n, d, c, idx: dict, connections=None) -> dict:
    """The mesher input for a voxel grid `n` of pitch `d` centred on `c`."""
    if connections is None:
        connections = {"conductor": {"domain_group": [["src", "wire", "sink"]], "connected": True}}
    return {
        "mesh_type": "voxel",
        "data_voxelize": {"param": {"n": list(n), "d": list(d), "c": list(c)},
                          "domain_index": idx},
        "data_point": {"check_cloud": False, "filter_cloud": False, "pts_cloud": []},
        "data_resampling": {"use_reduce": False, "use_resample": False,
                            "resampling_factor": [1, 1, 1]},
        "data_conflict": {"resolve_rules": False, "resolve_random": False,
                          "conflict_rules": []},
        "data_integrity": {
            "check_integrity": True,
            "domain_connected": connections,
            "domain_adjacent": {},
        },
    }


def build_plane_geometry(voxel_m: float, slotted: bool = True) -> dict:
    (x0, y0), (x1, y1) = PLANE_LO, PLANE_HI
    if slotted:
        (h0x, h0y), (h1x, h1y) = PLANE_HOLE
    else:
        (h0x, h0y), (h1x, h1y) = ([-1.0, -1.0], [-1.0, -1.0])  # no hole
    nx = int(round((x1 - x0) / voxel_m))
    ny = int(round((y1 - y0) / voxel_m))
    nz = max(1, int(round(PLANE_T / voxel_m)))
    d = (voxel_m, voxel_m, PLANE_T / nz)
    c = ((x0 + x1) / 2, (y0 + y1) / 2, PLANE_T / 2)

    idx = {"src": [], "sink": [], "wire": []}
    pad = 0.6 * voxel_m  # single-column contacts, matching the fh cell-node port
    for j in range(ny):
        for i in range(nx):
            x = x0 + (i + 0.5) * voxel_m
            y = y0 + (j + 0.5) * voxel_m
            if not (h0x < x < h1x and h0y < y < h1y):
                if x - x0 <= pad:
                    idx["src"].append(i + nx * j + nx * ny * 0)
                elif x1 - x <= pad:
                    idx["sink"].append(i + nx * j + nx * ny * (nz - 1))
                else:
                    idx["wire"].append(i + nx * j)
                    # every z layer carries the wire
                    for k in range(1, nz):
                        idx["wire"].append(i + nx * j + nx * ny * k)
    # src/sink pads span all layers too.
    src_flat = [v - nx * ny * 0 for v in idx["src"]]
    sink_flat = [v - nx * ny * (nz - 1) for v in idx["sink"]]
    idx["src"] = [v + nx * ny * k for v in src_flat for k in range(nz)]
    idx["sink"] = [v + nx * ny * k for v in sink_flat for k in range(nz)]
    return voxel_geometry([nx, ny, nz], d, c, idx)


# The contact fixture (issue #36): the same unslotted sheet, driven between
# two square via landings inside it rather than across its short ends, so
# the port impedance is dominated by the current crowding under the
# contacts. The landing side matches the fine cell of fasterhenry's graded
# contact region (25 µm), and every landing centre is a voxel centre of the
# 5 µm grid as well as a cell centre of every fasterhenry mesh under test.
# `far` and `near` differ only in the separation, so the pad terms the two
# solvers model differently cancel in `L(far) − L(near)`.
CONTACT_PAD = 25e-6
CONTACT_FAR = ([0.1875e-3, 0.3875e-3], [1.0125e-3, 0.3875e-3])
CONTACT_NEAR = ([0.4875e-3, 0.3875e-3], [0.7125e-3, 0.3875e-3])


def build_contact_geometry(voxel_m: float, near: bool = False) -> dict:
    (x0, y0), (x1, y1) = PLANE_LO, PLANE_HI
    src_c, sink_c = CONTACT_NEAR if near else CONTACT_FAR
    nx = int(round((x1 - x0) / voxel_m))
    ny = int(round((y1 - y0) / voxel_m))
    nz = max(1, int(round(PLANE_T / voxel_m)))
    d = (voxel_m, voxel_m, PLANE_T / nz)
    c = ((x0 + x1) / 2, (y0 + y1) / 2, PLANE_T / 2)
    half = CONTACT_PAD / 2

    idx = {"src": [], "sink": [], "wire": []}
    for j in range(ny):
        for i in range(nx):
            x = x0 + (i + 0.5) * voxel_m
            y = y0 + (j + 0.5) * voxel_m
            if abs(x - src_c[0]) <= half and abs(y - src_c[1]) <= half:
                tag = "src"
            elif abs(x - sink_c[0]) <= half and abs(y - sink_c[1]) <= half:
                tag = "sink"
            else:
                tag = "wire"
            for k in range(nz):
                idx[tag].append(i + nx * j + nx * ny * k)
    pads = (len(idx["src"]) // nz, len(idx["sink"]) // nz)
    expected = round(CONTACT_PAD / voxel_m) ** 2
    if pads != (expected, expected):
        raise RuntimeError(
            f"contact pads are {pads} voxels, expected {expected} each: the "
            f"{CONTACT_PAD * 1e6:g} um landing does not tile the "
            f"{voxel_m * 1e6:g} um voxel grid"
        )
    return voxel_geometry([nx, ny, nz], d, c, idx)


def build_geometry(voxel_um: float) -> dict:
    segments = square_spiral_segments(SPIRAL_TURNS, SPIRAL_START_UM, SPIRAL_PITCH_UM)
    w = W_UM
    rects = []  # (x0, x1, y0, y1) in µm, conductor footprints
    for (x0, y0), (x1, y1) in segments:
        if abs(x1 - x0) > abs(y1 - y0):  # horizontal
            rects.append((min(x0, x1) - w / 2, max(x0, x1) + w / 2, y0 - w / 2, y0 + w / 2))
        else:  # vertical
            rects.append((x0 - w / 2, x0 + w / 2, min(y0, y1) - w / 2, max(y0, y1) + w / 2))

    # Voxel centres sit at half-integer multiples of the voxel size, spanning
    # the metal exactly: with integer-µm segment coordinates and w = 2 µm,
    # a 1 µm voxel pitch puts two full columns inside every trace and the
    # boundary-inclusiveness ambiguity disappears.
    i0, i1 = int(np.floor(min(r[0] for r in rects))), int(np.ceil(max(r[1] for r in rects)))
    j0, j1 = int(np.floor(min(r[2] for r in rects))), int(np.ceil(max(r[3] for r in rects)))
    nx, ny = i1 - i0, j1 - j0
    nz = max(1, int(round(T_UM / voxel_um)))

    def centre(along: int, base: int) -> float:
        return base + (along + 0.5) * voxel_um

    idx = {"src": [], "sink": [], "wire": []}
    r_src = (0.0, 0.0)  # spiral start
    r_sink = segments[-1][1]  # spiral end
    r_pad = 2.1 * voxel_um
    for j in range(ny):
        for i in range(nx):
            x = centre(i, i0)
            y = centre(j, j0)
            near_src = np.hypot(x - r_src[0], y - r_src[1]) <= r_pad
            near_sink = np.hypot(x - r_sink[0], y - r_sink[1]) <= r_pad
            in_wire = any(r[0] <= x <= r[1] and r[2] <= y <= r[3] for r in rects)
            if near_src and in_wire:
                tag = "src"
            elif near_sink and in_wire:
                tag = "sink"
            elif in_wire:
                tag = "wire"
            else:
                continue
            for k in range(nz):
                idx[tag].append(i + nx * j + nx * ny * k)

    return {
        "mesh_type": "voxel",
        "data_voxelize": {
            "param": {
                "n": [nx, ny, nz],
                "d": [voxel_um * 1e-6, voxel_um * 1e-6, T_UM * 1e-6 / nz],
                "c": [
                    (i0 + nx * voxel_um / 2) * 1e-6,
                    (j0 + ny * voxel_um / 2) * 1e-6,
                    T_UM * 1e-6 / 2,
                ],
            },
            "domain_index": idx,
        },
        "data_point": {"check_cloud": False, "filter_cloud": False, "pts_cloud": []},
        "data_resampling": {
            "use_reduce": False,
            "use_resample": False,
            "resampling_factor": [1, 1, 1],
        },
        "data_conflict": {"resolve_rules": False, "resolve_random": False, "conflict_rules": []},
        "data_integrity": {
            "check_integrity": True,
            "domain_connected": {
                "conductor": {"domain_group": [["src", "wire", "sink"]], "connected": True},
            },
            "domain_adjacent": {},
        },
    }


# Two unequal bars with opposite port directions. Dimensions and terminal
# centres are in µm. At every pitch, the first and last voxel centres lie
# on the terminal planes, keeping the length used for V/I fixed.
BAR_LENGTH = 128
BAR_WIDTHS = (8, 12)
BAR_GAP = 2
BAR_THICKNESS = 8
COUPLED_FREQS = (0.0, 250e3, 250e6)


def coupled_terminals():
    y1 = BAR_WIDTHS[0] / 2
    y2 = BAR_WIDTHS[0] + BAR_GAP + BAR_WIDTHS[1] / 2
    z = BAR_THICKNESS / 2
    return [
        {"positive": [0.0, y1, z], "negative": [BAR_LENGTH, y1, z]},
        {"positive": [BAR_LENGTH, y2, z], "negative": [0.0, y2, z]},
    ]


def build_coupled_geometry(pitch_um):
    def cells(length):
        n = round(length / pitch_um)
        if n < 1 or not np.isclose(n * pitch_um, length, rtol=0, atol=1e-10):
            raise ValueError(f"{pitch_um} µm voxels must tile {length} µm exactly")
        return n

    nx = cells(BAR_LENGTH) + 1
    nz = cells(BAR_THICKNESS)
    widths = [cells(w) for w in BAR_WIDTHS]
    gap = cells(BAR_GAP)
    ny = sum(widths) + gap
    domains = {}
    groups = []
    for port, (width, terminal) in enumerate(zip(widths, coupled_terminals())):
        pos, wire, neg = (f"{name}{port}" for name in ("pos", "bar", "neg"))
        groups.append([pos, wire, neg])
        domains.update({pos: [], wire: [], neg: []})
        y0 = round(terminal["positive"][1] / pitch_um - width / 2)
        slices = [wire] * nx
        slices[round(terminal["positive"][0] / pitch_um)] = pos
        slices[round(terminal["negative"][0] / pitch_um)] = neg
        for k in range(nz):
            for j in range(y0, y0 + width):
                for i, tag in enumerate(slices):
                    domains[tag].append(i + nx * (j + ny * k))

    pitch = pitch_um * 1e-6
    centre = (BAR_LENGTH * 0.5e-6, ny * pitch / 2, nz * pitch / 2)
    connections = {
        "separate_bars": {"domain_group": groups, "connected": False},
        **{f"bar{i}": {"domain_group": [[tag] for tag in group], "connected": True}
           for i, group in enumerate(groups)},
    }
    return voxel_geometry([nx, ny, nz], [pitch] * 3, centre, domains, connections)


def fixture_geometry(fixture: str) -> dict:
    """The geometry this run actually solved, as data.

    The spiral, plane and coupled Rust gates read this back and assert it
    equals the Rust constants they build their own mesh from, before
    comparing a single impedance. Without it a pitch, landing, thickness or
    conductivity edit on either side of the language boundary leaves a
    2 %-tolerance gate comparing two *different* problems, and the gate keeps
    passing until the drift happens to exceed the tolerance (issue #369).
    """
    if fixture == "spiral":
        return {
            "turns": SPIRAL_TURNS,
            "start_len_um": SPIRAL_START_UM,
            "pitch_um": SPIRAL_PITCH_UM,
            "width_um": W_UM,
            "thickness_um": T_UM,
            "sigma_s_per_m": SIGMA,
        }
    if fixture == "coupled":
        return {
            "length_um": BAR_LENGTH,
            "widths_um": BAR_WIDTHS,
            "material": MATERIAL,
            "gap_um": BAR_GAP,
            "thickness_um": BAR_THICKNESS,
            "sigma_s_per_m": SIGMA,
            "terminals_um": coupled_terminals(),
        }
    sheet = {
        "lo_m": list(PLANE_LO),
        "hi_m": list(PLANE_HI),
        "thickness_m": PLANE_T,
        "sigma_s_per_m": SIGMA,
    }
    if fixture in ("plane", "plane-solid"):
        # `slot_count` is what distinguishes the pair: the Rust gate checks
        # the slotted reference cut exactly one slot and the solid one none,
        # so neither can stand in for the other.
        if fixture == "plane-solid":
            return {**sheet, "slot_count": 0}
        (lo, hi) = PLANE_HOLE
        return {**sheet, "slot_count": 1, "slot_lo_m": list(lo), "slot_hi_m": list(hi)}
    if fixture in ("contact", "contact-near"):
        landings = CONTACT_NEAR if fixture == "contact-near" else CONTACT_FAR
        return {
            **sheet,
            "slot_count": 0,
            "pad_m": CONTACT_PAD,
            "landings_m": [list(centre) for centre in landings],
        }
    raise ValueError(f"no geometry declaration for fixture {fixture!r}")


TOLERANCE = {
    "parallel_sweep": {"n_jobs": 0, "n_threads": None},
    "integral_simplify": 20.0,
    "biot_savart": "face",
    "dense_options": {
        "method": "fft",
        "split": True,
        "fft_options": {
            "library": "SciPy",
            "scipy_worker": -1,
            "fftw_thread": -1,
            "fftw_cache": True,
            "fftw_timeout": 100.0,
            "fftw_byte_align": 16,
        },
    },
    "factorization_options": {
        "schur": True,
        "library": "SuperLU",
        "pyamg_options": {"tol": 1.0e-6, "solver": "root", "krylov": None},
        "pardiso_options": {"thread_pardiso": -1, "thread_mkl": -1},
    },
    "solver_options": {
        "coupling": "direct",
        "status_options": {
            "ignore_status": False,
            "ignore_res": True,
            "rel_tol": 1.0e-3,
            "abs_tol": 1.0e-9,
        },
        "power_options": {
            "stop": True,
            "n_min": 4,
            "n_cmp": 3,
            "rel_tol": 1.0e-4,
            "abs_tol": 1.0e-10,
        },
        "direct_options": {
            "solver": "gmres",
            "rel_tol": 1.0e-6,
            "abs_tol": 1.0e-12,
            "n_inner": 20,
            "n_outer": 20,
        },
        "segregated_options": {
            "rel_tol": 1.0e-6,
            "abs_tol": 1.0e-12,
            "relax_electric": 1.0,
            "relax_magnetic": 1.0,
            "n_min": 2,
            "n_max": 20,
            "iter_electric_options": {
                "solver": "gmres",
                "rel_tol": 1.0e-6,
                "abs_tol": 1.0e-12,
                "n_inner": 20,
                "n_outer": 20,
            },
            "iter_magnetic_options": {
                "solver": "gmres",
                "rel_tol": 1.0e-6,
                "abs_tol": 1.0e-12,
                "n_inner": 20,
                "n_outer": 20,
            },
        },
    },
    "condition_options": {
        "check": True,
        "tolerance_electric": 1.0e15,
        "tolerance_magnetic": 1.0e15,
        "norm_options": {"t_accuracy": 2, "n_iter_max": 25},
    },
}


def problem(domains, ports, sweeps):
    """Copper mesh with (tag, frequency, driven port, initial solution) sweeps."""
    material = {MATERIAL: {"rho_re": 1.0 / SIGMA, "rho_im": 0.0}}
    source_def = {}
    for pos, neg in ports:
        source_def[pos] = {"domain_list": [pos], "source_type": "current", "var_type": "lumped"}
        source_def[neg] = {"domain_list": [neg], "source_type": "voltage", "var_type": "lumped"}
    sweep_solver = {}
    for tag, freq, drive, init in sweeps:
        sources = {}
        for p, (pos, neg) in enumerate(ports):
            sources[pos] = {"I_re": float(p == drive), "I_im": 0.0, "Y_re": 0.0, "Y_im": 0.0}
            sources[neg] = {"V_re": 0.0, "V_im": 0.0, "Z_re": 0.0, "Z_im": 0.0}
        sweep_solver[tag] = {
            "init": init,
            "param": {"freq": freq, "material_val": material, "source_val": sources},
        }
    return {
        "material_def": {MATERIAL: {
            "domain_list": domains, "material_type": "electric",
            "orientation_type": "isotropic", "var_type": "lumped",
        }},
        "source_def": source_def,
        "sweep_solver": sweep_solver,
    }


def terminal_values(solution, tag):
    sweep = solution["data_sweep"][tag]
    if not sweep["solution_ok"]:
        raise RuntimeError(f"pypeec sweep {tag} did not converge: {sweep['solver_status']}")
    return sweep["source_values"]


def coupled_sweep(data_voxel):
    # Both isolated conductors need a potential reference. Each negative pad
    # is grounded; its positive pad has either a unit current source or zero
    # current with zero shunt admittance (an open port).
    ports = [(f"pos{p}", f"neg{p}") for p in range(2)]
    domains = [f"{tag}{p}" for p in range(2) for tag in ("pos", "bar", "neg")]
    sweeps = [
        (f"{k}_{drive}", freq, drive, None)
        for k, freq in enumerate(COUPLED_FREQS)
        for drive in range(2)
    ]
    model = problem(domains, ports, sweeps)
    options = deepcopy(TOLERANCE)
    # Each excitation is independent. Limit native threads per worker so
    # small SuperLU panels do not fan out to a full BLAS pool.
    options["parallel_sweep"] = {"n_jobs": 2, "n_threads": 1}
    options["dense_options"]["fft_options"]["scipy_worker"] = 1
    # The low-AC real mutual term is many orders of magnitude smaller than
    # the driven voltage. Require GMRES convergence and check its residual.
    options["solver_options"]["power_options"]["stop"] = False
    options["solver_options"]["status_options"].update(ignore_res=False, rel_tol=1e-10, abs_tol=1e-14)
    options["solver_options"]["direct_options"].update(rel_tol=1e-12, abs_tol=1e-15)
    solution = solver.run(data_voxel, model, options)
    matrices = []
    for k, freq in enumerate(COUPLED_FREQS):
        z = np.empty((2, 2), dtype=complex)
        for drive in range(2):
            values = terminal_values(solution, f"{k}_{drive}")
            for p, (positive, negative) in enumerate(ports):
                pos, neg = values[positive], values[negative]
                amps = float(p == drive)
                if not (abs(pos["I"] - amps) < 1e-8 and abs(neg["I"] + amps) < 1e-8):
                    raise RuntimeError(f"incorrect port {p} current at {freq} Hz, excitation {drive}")
                z[p, drive] = pos["V"] - neg["V"]
        matrices.append([[{"re": v.real, "im": v.imag} for v in row] for row in z])
    return {"frequencies_hz": COUPLED_FREQS, "impedance_ohm": matrices}


def single_port_sweep(data_voxel):
    model = problem(["src", "wire", "sink"], [("src", "sink")],
                    [("sim_dc", 0.0, 0, None), ("sim_ac", FREQ_AC, 0, "sim_dc")])
    solution = solver.run(data_voxel, model, TOLERANCE)
    dc = terminal_values(solution, "sim_dc")["src"]
    ac = terminal_values(solution, "sim_ac")["src"]
    z_dc = complex(dc["V"]) / complex(dc["I"])
    z_ac = complex(ac["V"]) / complex(ac["I"])
    inductance = z_ac.imag / (2.0 * np.pi * FREQ_AC)

    print(f"PyPEEC: R = {z_dc.real:.6e} ohm, L = {inductance:.6e} H ({inductance * 1e9:.4f} nH)")
    return {
        "freq_ac_hz": FREQ_AC,
        "z_dc_ohm": {"re": z_dc.real, "im": z_dc.imag},
        "z_ac_ohm": {"re": z_ac.real, "im": z_ac.imag},
        "r_ohm": z_dc.real,
        "l_h": inductance,
    }


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", default="tools/pypeec_reference.json")
    parser.add_argument("--voxel-um", type=float, default=1.0)
    parser.add_argument(
        "--fixture",
        choices=["spiral", "plane", "plane-solid", "contact", "contact-near", "coupled"],
        default="spiral",
    )
    args = parser.parse_args()

    started = time.time()
    builders = {
        "coupled": lambda: build_coupled_geometry(args.voxel_um),
        "plane": lambda: build_plane_geometry(args.voxel_um * 1e-6, True),
        "plane-solid": lambda: build_plane_geometry(args.voxel_um * 1e-6, False),
        "contact": lambda: build_contact_geometry(args.voxel_um * 1e-6, False),
        "contact-near": lambda: build_contact_geometry(args.voxel_um * 1e-6, True),
        "spiral": lambda: build_geometry(args.voxel_um),
    }
    geometry = builders[args.fixture]()
    data_voxel = mesher.run(geometry)
    n_voxel = sum(len(v) for v in geometry["data_voxelize"]["domain_index"].values())
    print(f"voxels: {n_voxel} conductor voxels in grid {geometry['data_voxelize']['param']['n']}")

    sweep = coupled_sweep(data_voxel) if args.fixture == "coupled" else single_port_sweep(data_voxel)
    result = {
        "pypeec_version": getattr(pypeec, "__version__", "unknown"),
        "fixture": args.fixture,
        "geometry": fixture_geometry(args.fixture),
        "voxel_size_um": args.voxel_um,
        "conductor_voxels": n_voxel,
        **sweep,
        "runtime_s": time.time() - started,
    }
    output = json.dumps(result, indent=2, allow_nan=False)
    with open(args.out, "w", encoding="utf-8") as stream:
        stream.write(output)
    print(f"wrote {args.out}")


if __name__ == "__main__":
    main()
