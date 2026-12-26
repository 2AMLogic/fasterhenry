#!/usr/bin/env python3
"""Check a broadband SPICE subcircuit (`--spice-broadband`) in ngspice.

Usage:
  spice_broadband_check.py ac DECK.json DECK.cir TOL [--expect-dropped]
  spice_broadband_check.py ac DECK.json STAMP.cir TOL --expect-fail
  spice_broadband_check.py tran DECK.cir

`ac` ties every `n<i>` to ground, drives each `p<j>` in turn with a 1 A AC
current source (the others open) and compares `V(p<i>)` with `Z_ij` from the
JSON at every frequency of its sweep.  The error is the netlist header's,
`|dZ_ij| / sqrt(|Z_ii Z_jj|)`, and must not exceed TOL.  `--expect-dropped`
also requires the header to report fewer modes kept than the reduction has.
`--expect-fail` is the negative control: it passes only if ngspice ran and
the error exceeds TOL.

`tran` drives a one-port export with a current ramp `i = s t` and compares
`v(t)` with the closed form of the modal circuit,
`s [R_dc t + L_dc - sum_i (v_i^2 / lambda_i) exp(-t / lambda_i)]`, with
`v_i = w_i - lambda_i u_i`, the modes read from the netlist.

Each mode prints its marker only after everything has matched.
"""
import json
import math
import re
import subprocess
import sys
import tempfile
from pathlib import Path

TRAN_RTOL = 1e-6


def subckt(cir):
    header = re.search(r"^\.subckt\s+(\S+)\s+(.*)$", cir, re.M)
    name, nodes = header.group(1), header.group(2).split()
    n = len(nodes) // 2
    assert nodes == [x for i in range(n) for x in (f"p{i + 1}", f"n{i + 1}")]
    return name, nodes, n


def ngspice(deck, tmp):
    tb = Path(tmp) / "tb.cir"
    tb.write_text("\n".join(deck) + "\n")
    out = subprocess.run(
        ["ngspice", "-b", str(tb)], capture_output=True, text=True, cwd=tmp
    )
    return out.stdout + out.stderr


def ac(json_path, cir_path, tol, flags):
    cir = Path(cir_path).read_text()
    name, nodes, n = subckt(cir)
    if "--expect-dropped" in flags:
        m = re.search(r"kept (\d+) of (\d+) modes", cir)
        if not m or int(m.group(1)) >= int(m.group(2)):
            print(f"::error::{cir_path}: the export leaves no mode out")
            return 1
    result = json.loads(Path(json_path).read_text())
    freqs = result["frequencies_hz"]
    z = [[[complex(e["re"], e["im"]) for e in row] for row in m] for m in result["impedance_ohm"]]
    assert len(freqs) == len(z) and freqs and min(freqs) > 0

    worst = 0.0
    for j in range(n):
        deck = [f"* broadband check {name}, drive p{j + 1}", cir, f"X1 {' '.join(nodes)} {name}"]
        deck.append(f"I1 0 p{j + 1} DC 0 AC 1")
        deck += [f"Vg{i + 1} n{i + 1} 0 0" for i in range(n)]
        deck += [".control", "set numdgt=15"]
        for f in freqs:
            deck.append(f"ac lin 1 {f!r} {f!r}")
            deck += [f"print v(p{i + 1})" for i in range(n)]
        deck += ["quit", ".endc", ".end"]
        with tempfile.TemporaryDirectory() as tmp:
            log = ngspice(deck, tmp)
        for i in range(n):
            got = re.findall(rf"v\(p{i + 1}\)\s*=\s*([-+0-9.eE]+),\s*([-+0-9.eE]+)", log, re.I)
            if len(got) != len(freqs):
                print(log)
                print(f"::error::ngspice printed {len(got)} of {len(freqs)} values of v(p{i + 1})")
                return 1
            for k, (re_, im) in enumerate(got):
                scale = math.sqrt(abs(z[k][i][i]) * abs(z[k][j][j]))
                error = abs(complex(float(re_), float(im)) - z[k][i][j]) / scale
                # A NaN must not pass.
                worst = math.inf if math.isnan(error) else max(worst, error)
    if "--expect-fail" in flags:
        if worst <= tol:
            print(f"::error::{name}: negative control passed the band check ({worst:.3e})")
            return 1
        print(f"ngspice broadband negative control: fails as it must ({worst:.3e} > {tol:e})")
        return 0
    if worst > tol:
        print(f"::error::{name}: error {worst:.3e} over the sweep exceeds {tol:e}")
        return 1
    print(
        f"ngspice broadband vs JSON: {n} ports, {len(freqs)} frequencies, "
        f"error {worst:.3e} <= {tol:e}"
    )
    return 0


def tran(cir_path):
    cir = Path(cir_path).read_text()
    name, nodes, n = subckt(cir)
    assert n == 1, "the transient check takes a one-port export"

    def values(pattern):
        return {m[0]: float(m[1]) for m in re.findall(pattern, cir, re.M)}

    l_port = values(r"^(L1) \S+ \S+ (\S+)$")["L1"]
    r_port = values(r"^(H_1_1) \S+ \S+ \S+ (\S+)$")["H_1_1"]
    u = values(r"^Hm_1_(\d+) \S+ \S+ \S+ (\S+)$")
    lam = values(r"^Lm(\d+) \S+ \S+ (\S+)$")
    k = values(r"^Km_(\d+)_1 \S+ \S+ (\S+)$")
    modes = re.findall(r"^Rm(\d+) ", cir, re.M)
    assert modes, "no modes: nothing to check"

    r_dc, l_dc, decays = r_port, l_port, []
    for i in modes:
        ui, li = u.get(i, 0.0), lam.get(i, 0.0)
        wi = k.get(i, 0.0) * math.sqrt(li * l_port)
        r_dc -= ui * ui
        l_dc -= 2 * ui * wi - li * ui * ui
        if li > 0:
            decays.append(((wi - li * ui) ** 2 / li, li))
    # The mode that changes the inductance most sets the time windows.
    weight, tau = max(decays)

    checked, worst = 0, 0.0
    for stop in (5 * tau, 50 * tau):
        step = stop / 20000
        slope = 1.0 / stop
        deck = [f"* broadband ramp {name}", cir, f"X1 p1 0 {name}"]
        deck.append(f"I1 0 p1 PWL(0 0 {stop!r} 1)")
        deck += [".options reltol=1e-6", ".control", "set numdgt=15"]
        deck += [f"tran {step!r} {stop!r} 0 {step!r}", "wrdata wave.txt v(p1)"]
        deck += ["quit", ".endc", ".end"]
        with tempfile.TemporaryDirectory() as tmp:
            log = ngspice(deck, tmp)
            wave = Path(tmp) / "wave.txt"
            if not wave.exists():
                print(log)
                print("::error::ngspice wrote no waveform")
                return 1
            rows = [tuple(map(float, line.split()[:2])) for line in wave.read_text().splitlines()]
        if not rows or rows[-1][0] < 0.999 * stop:
            print(log)
            print("::error::the transient run stopped early")
            return 1
        for t, got in rows:
            # The integrator settles over its first steps after the corner.
            if t < 50 * step:
                continue
            want = slope * (r_dc * t + l_dc - sum(a * math.exp(-t / li) for a, li in decays))
            error = abs(got - want) / abs(want)
            worst = math.inf if math.isnan(error) else max(worst, error)
            checked += 1
    if checked < 1000 or worst > TRAN_RTOL:
        print(f"::error::{name}: transient error {worst:.3e} over {checked} points")
        return 1
    print(
        f"ngspice broadband transient: {checked} points, error {worst:.3e} <= {TRAN_RTOL:e} "
        f"(dominant mode {weight / l_dc:.2%} of L_dc, tau {tau:.3e} s)"
    )
    return 0


def main():
    args = sys.argv[1:]
    if args[:1] == ["tran"]:
        return tran(args[1])
    if args[:1] == ["ac"]:
        return ac(args[1], args[2], float(args[3]), args[4:])
    print(__doc__)
    return 2


if __name__ == "__main__":
    sys.exit(main())
