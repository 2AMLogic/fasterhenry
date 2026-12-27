#!/usr/bin/env python3
"""Check an exported SPICE subcircuit against the JSON impedance in ngspice.

Usage: spice_check.py DECK.json DECK.cir FREQ_HZ [--expect-lines REGEX]...

Instantiates the subcircuit from the `.cir`, ties every `n<i>` to ground,
drives `p<j>` with a 1 A AC current source (one run per port, the others
open), runs a one-point `.ac` in `ngspice -b`, and compares `V(p<i>)` with
`Z_ij` from the JSON (`impedance_ohm[0][i][j]`) in both real and imaginary
parts.  Driving j = 1 alone cannot see the H_i_j (j > 1) sources.  Prints
`ngspice stamp vs JSON: N ports checked` only after every port has matched.
"""
import json
import re
import sys
import tempfile
from pathlib import Path

from spice_testbench import ac_deck, ngspice, port_voltages, subckt

RTOL = 1e-6


def main() -> int:
    args = sys.argv[1:]
    json_path, cir_path, freq = Path(args[0]), Path(args[1]), float(args[2])
    patterns = [args[i + 1] for i, a in enumerate(args) if a == "--expect-lines"]
    cir = cir_path.read_text()
    for pat in patterns:
        if not re.search(pat, cir, re.M):
            print(f"::error::{cir_path}: no line matching {pat!r}")
            return 1

    name, _, n = subckt(cir)

    z = json.loads(json_path.read_text())["impedance_ohm"][0]
    for j in range(n):  # drive port j (column j of Z); the others stay open
        deck = ac_deck(cir, "stamp check", j, [freq])
        with tempfile.TemporaryDirectory() as tmp:
            log = ngspice(deck, tmp)
        for i in range(n):
            got = port_voltages(log, i)
            if not got:
                print(log)
                print(f"::error::ngspice printed no v(p{i + 1})")
                return 1
            want = complex(z[i][j]["re"], z[i][j]["im"])
            for part, g, w in (("re", got[0].real, want.real), ("im", got[0].imag, want.imag)):
                if abs(g - w) > RTOL * abs(w):
                    print(f"::error::{name}: V(p{i + 1}) {part} {g!r} != Z_{i + 1}{j + 1} {w!r}")
                    return 1
    print(f"ngspice stamp vs JSON: {n} ports checked ({n * n} entries)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
