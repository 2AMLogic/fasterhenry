"""The landing-page hero figure: the Gallery's spiral series on fixed axes.

The data is the `spiral` entry of site/assets/gallery/gallery.json, the
committed output of tools/gallery_figures.py: one solver run feeds the Gallery
and the hero, so the two cannot drift apart. `ENTRY` names that entry.

`figure` is the one drawing of that series. build.py inlines it in the landing
page (wide and compact; CSS shows one) and writes the standalone
site/dist/assets/hero-spiral.svg; tools/gallery_figures.py writes the
committed site/assets/hero-spiral.svg that README.md embeds, which
site/test_build.py checks against the entry. The axes are fixed here, not
computed, so the small change in L stays legible.

Drawn by site/charts.py, the same code the Gallery figures use (stdlib only,
no plotting library). No FastHenry output is overlaid: the repository commits
agreement numbers against FastHenry (docs/benchmarks.md) but not FastHenry's
curves.
"""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import charts

ENTRY = "spiral"   # the Gallery entry the hero figure draws

# Fixed axis ranges (mOhm, nH) so the small L change is legible; ticks are round.
R_AXIS = (45, 65, [45, 50, 55, 60, 65])
L_AXIS = (14.2, 14.8, [14.2, 14.4, 14.6, 14.8])
UID = "hero"


def figure(data, layout=charts.WIDE, standalone=False, uid=UID):
    """The hero figure of `data`, of which only `series` is read (a Gallery entry,
    or the dict build.py derives from one). Also used by build.py to inline it,
    so the page and the standalone file cannot differ."""
    s = data["series"]
    r, l = s[0]["r_ohm"] * 1e3, s[0]["l_h"] * 1e9
    r1, l1 = s[-1]["r_ohm"] * 1e3, s[-1]["l_h"] * 1e9
    return charts.rl_figure(
        s, "Resistance and inductance of a 2-turn square spiral, 1 MHz to 1 GHz",
        f"Computed by fasterhenry. Resistance rises from {r:.1f} to {r1:.1f} milliohms; "
        f"inductance falls from {l:.1f} to {l1:.1f} nanohenries.",
        uid, layout, standalone, R_AXIS, L_AXIS)


def inline_figure(data):
    """Wide and compact drawings for the landing page (CSS shows one)."""
    return charts.both_layouts(lambda layout, uid: figure(data, layout, False, uid), UID)
