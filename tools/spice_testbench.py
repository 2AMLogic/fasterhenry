"""The ngspice testbench shared by `spice_check.py` and `spice_broadband_check.py`.

`subckt` parses the `.subckt` header's numbered pins (`p1 n1 p2 n2 ...`),
`ac_deck` builds the testbench that drives `p<j>` with a 1 A AC current source
while every `n<i>` is grounded and the other ports stay open, `ngspice` runs a
deck in `ngspice -b`, and `port_voltages` reads the complex `v(p<i>)` values
back from the log.
"""
import re
import subprocess
from pathlib import Path


def subckt(cir):
    header = re.search(r"^\.subckt[ \t]+(\S+)[ \t]+(.*)$", cir, re.M)
    if header is None:
        raise ValueError("missing .subckt header with numbered pins")
    name, nodes = header.group(1), header.group(2).split()
    n = len(nodes) // 2
    if not n or nodes != [x for i in range(n) for x in (f"p{i + 1}", f"n{i + 1}")]:
        raise ValueError(f"{name}: invalid .subckt pins (expected p1 n1 p2 n2 ...)")
    return name, nodes, n


def ac_deck(cir, label, drive, freqs, setup=()):
    name, nodes, n = subckt(cir)
    deck = [f"* {label} {name}, drive p{drive + 1}", cir, f"X1 {' '.join(nodes)} {name}"]
    deck.append(f"I1 0 p{drive + 1} DC 0 AC 1")  # 1 A flowing into p<drive + 1>
    deck += [f"Vg{i + 1} n{i + 1} 0 0" for i in range(n)]  # n<i> to ground
    deck += [".control", *setup]
    for f in freqs:
        deck.append(f"ac lin 1 {f!r} {f!r}")
        deck += [f"print v(p{i + 1})" for i in range(n)]
    deck += ["quit", ".endc", ".end"]
    return deck


def ngspice(deck, tmp, cwd=None):
    tb = Path(tmp) / "tb.cir"
    tb.write_text("\n".join(deck) + "\n")
    out = subprocess.run(["ngspice", "-b", str(tb)], capture_output=True, text=True, cwd=cwd)
    return out.stdout + out.stderr


def port_voltages(log, i):
    return [
        complex(float(re_), float(im))
        for re_, im in re.findall(
            rf"v\(p{i + 1}\)\s*=\s*([-+0-9.eE]+),\s*([-+0-9.eE]+)", log, re.I
        )
    ]
