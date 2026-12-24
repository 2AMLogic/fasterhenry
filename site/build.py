#!/usr/bin/env python3
"""Build the fasterhenry.org static site into site/dist (stdlib only).

    python3 site/build.py

Pages are site/pages/*.html fragments carrying `<!-- title: ... -->` and
`<!-- description: ... -->` headers; layout.html wraps them. `index.html`
becomes /index.html, any other `name.html` becomes /name/index.html. The hero
figure is drawn from the Gallery's committed `spiral` entry
(site/assets/gallery/gallery.json, regenerate: tools/gallery_figures.py);
charts are drawn by site/charts.py and inlined so they follow the page theme.

NAV is the whole navigation. A listed page whose fragment does not exist yet
renders as plain text ("soon") until the fragment exists, then turns into a
link automatically.

A fragment whose body comes from a placeholder (benchmarks) names its document
with `<!-- origin: docs/x.md -->`; this yields the page's one
"Source: docs/x.md" footer line. Every page also ends with a "Next" link that
follows NAV (see page_sequence), and any page with TOC_MIN or more h2/h3
headings gets an "On this page" contents list (add_toc) built from the final
HTML, so placeholder-supplied bodies are covered too.

Doc-derived bodies (FastHenry users, validation) are rendered from the docs
with render_markdown, a small stdlib renderer for what the docs use: headings,
paragraphs, fenced code, tables, lists, inline code, links, emphasis, so the
docs stay the single source of truth. Relative links in a source become
{{repo}}/blob/main/<path> URLs; a link to a file that does not exist fails the
build. The inline level of that renderer -- spans, table-cell splitting,
heading ids and issue links -- is site/mdinline.py, shared with render.py and
compat.py so every page renders the same markdown the same way.

Copy rule: public wording follows the 2AMLogic/marketing POSITIONING.md (see
the About quote checked against marketing commit d3061f8, blob 7da7ca3e, and the
four home-page sentences quoted verbatim from marketing commit
07318b7f96fb2c9afd9447d763074b939493ee53, #311 / r7-q51).
Do not copy or paraphrase that file into this repository.
"""
import hashlib, json, re, shutil, sys
from html import escape, unescape
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import compat
import gen_hero
import mdinline
import render
import tablehtml

SITE = Path(__file__).resolve().parent
ROOT = SITE.parent
DIST = SITE / "dist"
REPO = "https://github.com/2AMLogic/fasterhenry"
NAV = [  # (label, slug)
    ("Workbench", "workbench"),
    ("Gallery", "gallery"),
    ("Validation", "validation"),
    ("Get started", "get-started"),
]


def slug_url(slug):
    return "/" if slug == "" else f"/{slug}/"


def nav_html(current, built):
    items = []
    for label, slug in NAV:
        if slug not in built:
            items.append(f'<li><span class="soon">{escape(label)} (soon)</span></li>')
        elif slug == current:
            items.append(f'<li><a href="{slug_url(slug)}" aria-current="page">{escape(label)}</a></li>')
        else:
            items.append(f'<li><a href="{slug_url(slug)}">{escape(label)}</a></li>')
    return "\n".join(items)


TOC_MIN = 8  # h2/h3 headings at which a page gets an "On this page" list
_HEADING = re.compile(r"<h([23])((?:\s[^>]*)?)>(.*?)</h\1>", re.S)


def page_sequence(built):
    """The one path through the site: home, then NAV order, skipping unbuilt pages."""
    return [("Home", "")] + [(label, slug) for label, slug in NAV if slug in built]


def next_html(current, built):
    if current == "workbench":
        return ""
    seq = page_sequence(built)
    slugs = [slug for _, slug in seq]
    if current not in slugs or slugs.index(current) == len(seq) - 1:
        return ""
    label, slug = seq[slugs.index(current) + 1]
    return f'<p class="next"><a href="{slug_url(slug)}" rel="next"><span>Next</span> {escape(label)}</a></p>\n'


def source_html(meta):
    src = meta.get("origin")
    if not src:
        return ""
    return f'<p class="source">Source: <a href="{{{{repo}}}}/blob/main/{escape(src, quote=True)}"><code>{escape(src)}</code></a></p>\n'


def page_list_html(built):
    """Every built page, for the 404 page (derived from NAV so it cannot drift)."""
    return "<ul class=\"links\">\n" + "\n".join(
        f'<li><a href="{slug_url(slug)}">{escape(label)}</a></li>' for label, slug in NAV if slug in built) + "\n</ul>"


def add_toc(body):
    """Give every h2/h3 an id and, at TOC_MIN or more, put an 'On this page' nav after the h1.

    Returns (body, has_toc). One <nav>: a closed <details> below the wide breakpoint,
    a plain list in a sticky rail above it (site.css picks one; no JavaScript)."""
    seen = set(re.findall(r'\bid="([^"]*)"', body))
    entries = []

    def tag(m):
        lvl, attrs, inner = m.group(1), m.group(2), m.group(3)
        text = re.sub(r"<[^>]+>", "", inner)
        idm = re.search(r'\bid="([^"]*)"', attrs)
        if idm:
            hid = idm.group(1)
        else:
            hid = mdinline.slug(unescape(text), seen)
            attrs += f' id="{hid}"'
        entries.append((lvl, hid, text))
        return f"<h{lvl}{attrs}>{inner}</h{lvl}>"

    body = _HEADING.sub(tag, body)
    if len(entries) < TOC_MIN or "</h1>" not in body:
        return body, False
    items = "\n".join(f'<li class="l{lvl}"><a href="#{hid}">{text}</a></li>' for lvl, hid, text in entries)
    toc = ('<nav class="toc" aria-label="On this page">\n'
           f'<details><summary>On this page</summary>\n<ol>\n{items}\n</ol>\n</details>\n'
           f'<div class="toc-rail"><p>On this page</p>\n<ol>\n{items}\n</ol></div>\n</nav>\n')
    head, _, rest = body.partition("</h1>")
    return head + "</h1>\n" + toc + rest.lstrip("\n"), True


def parse(path):
    text = path.read_text()
    meta = dict(re.findall(r"<!--\s*(title|description|origin):\s*(.*?)\s*-->", text))
    body = re.sub(r"<!--\s*(?:title|description|origin):.*?-->\n?", "", text)
    for k in ("title", "description"):
        if k not in meta:
            sys.exit(f"{path}: missing <!-- {k}: ... --> header")
    return meta, body


# ---- markdown rendering (stdlib only; covers what docs/*.md use) -----------

_FENCE = re.compile(r"^(\s*)```(.*)$")
_ITEM = re.compile(r"^(\s*)([-*+]|\d+\.)\s+(.*)$")
_SEP = re.compile(r"^\s*\|?\s*:?-+:?\s*(\|\s*:?-+:?\s*)*\|?\s*$")


def _starts_block(line):
    m = _ITEM.match(line)
    return bool(_FENCE.match(line) or line.startswith("#") or (m and m.group(2) in ("-", "*", "+", "1.")))


def _blocks(lines, src, seen, hook=None):
    out, i, n = [], 0, len(lines)
    while i < n:
        line = lines[i]
        if not line.strip():
            i += 1
            continue
        fm = _FENCE.match(line)
        if fm:
            code, i = [], i + 1
            while i < n and not _FENCE.match(lines[i]):
                code.append(lines[i][min(len(fm.group(1)), len(lines[i]) - len(lines[i].lstrip())):])
                i += 1
            i += 1
            lang = fm.group(2).strip().split(" ")[0]
            cls = f' class="language-{escape(lang)}"' if lang else ""
            out.append(f"<pre><code{cls}>{escape(chr(10).join(code))}\n</code></pre>")
            continue
        hm = re.match(r"^(#{1,6})\s+(.*?)\s*#*\s*$", line)
        if hm:
            lvl, title = len(hm.group(1)), hm.group(2)
            out.append(f'<h{lvl} id="{mdinline.slug(title, seen)}">{mdinline.inline(title, src)}</h{lvl}>')
            i += 1
            continue
        if line.lstrip().startswith("|") and i + 1 < n and _SEP.match(lines[i + 1]) and "|" in lines[i + 1]:
            head, aligns = mdinline.cells(line), []
            for c in mdinline.cells(lines[i + 1]):
                aligns.append("center" if c.startswith(":") and c.endswith(":") else "right" if c.endswith(":") else "")
            i += 2
            rows = []
            while i < n and lines[i].lstrip().startswith("|"):
                rows.append(mdinline.cells(lines[i]))
                i += 1

            special = hook(head, rows) if hook else None
            out.append(special or tablehtml.render_table(head, rows, lambda c: mdinline.inline(c, src), aligns))
            continue
        im = _ITEM.match(line)
        if im:
            ordered = im.group(2)[0].isdigit()
            items = []
            while i < n:
                im = _ITEM.match(lines[i])
                if not im or im.group(1) or im.group(2)[0].isdigit() != ordered:
                    break
                width = len(lines[i]) - len(im.group(3))
                item, i = [im.group(3)], i + 1
                while i < n:
                    cur = lines[i]
                    if not cur.strip():
                        j = i
                        while j < n and not lines[j].strip():
                            j += 1
                        if j < n and (len(lines[j]) - len(lines[j].lstrip())) >= 2:
                            item.append("")
                            i += 1
                            continue
                        break
                    if cur.startswith("  "):
                        item.append(cur[min(width, len(cur) - len(cur.lstrip())):])
                    elif _ITEM.match(cur) or _FENCE.match(cur) or cur.startswith("#"):
                        break
                    else:  # lazy paragraph continuation
                        item.append(cur)
                    i += 1
                body = _blocks(item, src, seen, hook)
                if len(body) >= 1 and body[0].startswith("<p>") and len(body) == 1:
                    body = [body[0][3:-4]]
                items.append("<li>" + "\n".join(body) + "</li>")
                nxt = _ITEM.match(lines[i + 1]) if i + 1 < n else None
                if i < n and not lines[i].strip() and nxt and not nxt.group(1) and nxt.group(2)[0].isdigit() == ordered:
                    i += 1
            tag = "ol" if ordered else "ul"
            out.append(f"<{tag}>\n" + "\n".join(items) + f"\n</{tag}>")
            continue
        para = [line.strip()]
        i += 1
        while i < n and lines[i].strip() and not _starts_block(lines[i]):
            para.append(lines[i].strip())
            i += 1
        out.append("<p>" + mdinline.inline(" ".join(para), src) + "</p>")
    return out


def render_markdown(text, src, seen=None, hook=None):
    """Render markdown `text` read from repo path `src` to an HTML fragment.

    `seen` is the set of heading ids already used on the page; `hook(head, rows)`
    may return replacement HTML for a table (None keeps the normal table)."""
    return "\n".join(_blocks(text.expandtabs(4).split("\n"), src, set() if seen is None else seen, hook)) + "\n"


# ---- the FastHenry-users page ------------------------------------------------

def _chunks(text):
    """Split a document at its `## ` headings and its `### Decision:` headings (outside code fences).
    -> (preface lines without the H1, [(level, title, body lines)])."""
    pre, chunks, fenced = [], [], False
    for line in text.expandtabs(4).split("\n"):
        if _FENCE.match(line):
            fenced = not fenced
        m = None if fenced else re.match(r"^(#{2,3}) (.*?)\s*$", line)
        if m and (len(m.group(1)) == 2 or m.group(2).startswith("Decision:")):
            chunks.append((len(m.group(1)), m.group(2), []))
        elif chunks:
            chunks[-1][2].append(line)
        elif not line.startswith("# "):
            pre.append(line)
    return pre, chunks


def _section(path, heading):
    """Body lines of the `## heading` section of a markdown file, up to the next `## `."""
    pre, chunks = _chunks((ROOT / path).read_text())
    for _, title, body in chunks:
        if title.startswith(heading):
            return body
    sys.exit(f"{path}: no '## {heading}' section")


def fasthenry_users_body():
    """Three tiers, all rendered from committed docs: the migration quick answer
    (CLI README + docs/output-formats.md), a per-family tally counted from the
    audit's Status columns, then the audit itself as entry lists."""
    cli, outs, compat_src = "fasterhenry-cli/README.md", "docs/output-formats.md", "docs/fasthenry-compat.md"
    seen = set()

    # Tier 1: migration quick answer
    migrating = _section(cli, "Migrating from FastHenry")
    cut = next((i for i, l in enumerate(migrating) if l.startswith("### ")), len(migrating))
    # the quick answer is the opening paragraph, code block and bullet list; the rest folds away
    items = [i for i, l in enumerate(migrating[:cut]) if re.match(r"- ", l)]
    split = next((i for i in range(items[-1] + 1, cut) if not migrating[i].strip()), cut) if items else cut
    flag = re.search(r"^ {6}(--fasthenry-compat\n(?: {10}.*\n)+)", (ROOT / cli).read_text().expandtabs(4), re.M)
    if not flag:
        sys.exit(f"{cli}: no --fasthenry-compat option in the --help block")
    flag_text = "\n".join(l[10:] if l.startswith(" " * 10) else l for l in flag.group(1).splitlines())
    o_pre, o_chunks = _chunks((ROOT / outs).read_text())
    t1 = ['<section id="quick-answer">', '<h2 id="quick-answer-title">Migration quick answer</h2>',
          render_markdown("\n".join(migrating[:split]), cli, seen)
          + (f'<details class="doc" id="migration-more"><summary>More: what is not claimed, solver choice, version output</summary>\n'
             + render_markdown("\n".join(migrating[split:cut]), cli, seen) + "</details>" if split < cut else ""),
          '<h3 id="compat-flag">What <code>--fasthenry-compat</code> changes</h3>',
          f'<p>From <code>fasterhenry --help</code>, in <a href="{{{{repo}}}}/blob/main/{cli}">{cli}</a>:</p>',
          f"<pre><code>{escape(flag_text)}\n</code></pre>",
          '<h3 id="output-mapping">How outputs map</h3>',
          render_markdown("\n".join(o_pre), outs, seen)]
    for _, title, body in o_chunks:
        t1.append(f'<details class="doc" id="{mdinline.slug(title, seen)}"><summary>{mdinline.inline(title, outs)}</summary>\n'
                  + render_markdown("\n".join(body), outs, seen) + "</details>")
    t1.append("</section>")

    # Tier 3: the audit (rendered first so tier 2 can count it)
    pre, chunks = _chunks((ROOT / compat_src).read_text())
    families, t3 = [], ['<section id="full-reference">', '<h2 id="full-reference-title">Full reference</h2>',
                        render_markdown("\n".join(pre), compat_src, seen)]
    cur = None  # (title, id, kinds) of the family being rendered

    def close():
        nonlocal cur
        if cur:
            t3.append("</section>")
            if cur[2]:
                families.append(cur)
        cur = None

    for level, title, body in chunks:
        if level == 3:  # a "Decision:" essay, kept inside the family it belongs to
            t3.append(f'<details class="doc decision" id="{mdinline.slug(title, seen)}"><summary>{mdinline.inline(title, compat_src)}</summary>\n'
                      + render_markdown("\n".join(body), compat_src, seen) + "</details>")
        elif title.startswith("Follow-ups filed"):
            close()
            t3.append(f'<details class="doc" id="{mdinline.slug(title, seen)}"><summary>{mdinline.inline(title, compat_src)}</summary>\n'
                      + render_markdown("\n".join(body), compat_src, seen) + "</details>")
        else:
            close()
            kinds = []

            def hook(head, rows, title=title, kinds=kinds):
                if not compat.is_audit_table(head):
                    return None
                html, ks = compat.entries_html(head, rows, lambda c: mdinline.inline(c, compat_src), re.sub(r"[`]", "", title), seen)
                kinds.extend(ks)
                return html

            html = render_markdown("\n".join([f"### {title}"] + body), compat_src, seen, hook)
            fid = re.match(r'<h3 id="([^"]+)"', html).group(1)
            t3.append(f'<section class="family" id="{fid}-family">\n' + html)
            cur = (mdinline.inline(title, compat_src), fid, kinds)
    close()
    t3.append("</section>")

    glance = ['<section id="at-a-glance">', '<h2 id="at-a-glance-title">Support at a glance</h2>',
              compat.glance_html(families), "</section>"]
    return mdinline.link_issues("\n".join(t1 + glance + t3))


def get_started_body(hero):
    """Rendered from committed fasterhenry-cli/README.md (Install & Usage),
    fasterhenry-cli/tests/data/spiral.inp, and docs/output-formats.md."""
    cli = "fasterhenry-cli/README.md"
    outs = "docs/output-formats.md"
    deck_rel = hero["deck"]
    seen = set()

    install_lines = _section(cli, "Install")
    usage_lines = _section(cli, "Usage")
    # Keep the concise two-spelling explanation before the long --help dump
    help_idx = next((i for i, l in enumerate(usage_lines) if l.lstrip().startswith("```text")), len(usage_lines))
    deck_lines = [ln for ln in (ROOT / deck_rel).read_text().splitlines()
                  if ln.strip() and not ln.lstrip().startswith("*")]
    s0, s1 = hero["series"][0], hero["series"][-1]

    o_pre, o_chunks = _chunks((ROOT / outs).read_text())
    kept_formats = [c for c in o_chunks if c[1].startswith("`--")]

    parts = [
        '<p class="lede">Install the binary from crates.io, run a committed FastHenry <code>.inp</code> deck, '
        'and export JSON, MAT v4 <code>Zc.mat</code>, an <code>ngspice</code> subcircuit, or filament currents, '
        'or solve directly in your browser in the <a href="/workbench/">3-D PEEC Workbench</a>.</p>',
        '<h2 id="install">1. Install</h2>',
        render_markdown("\n".join(install_lines), cli, seen),
        '<h2 id="first-run">2. Run your first extraction</h2>',
        render_markdown("\n".join(usage_lines[:help_idx]), cli, seen).replace(
            'href="#migrating-from-fasthenry"', 'href="/fasthenry-users/#quick-answer"'
        ),
        f'<p>Save the committed two-turn square spiral (<a href="{{{{repo}}}}/blob/main/{escape(deck_rel)}"><code>{escape(deck_rel)}</code></a>) as <code>spiral.inp</code>:</p>',
        f'<pre><code>{escape(chr(10).join(deck_lines))}\n</code></pre>',
        '<p>Sweep from 1&nbsp;MHz to 1&nbsp;GHz at 10 points per decade and write both JSON and a 1&nbsp;GHz SPICE subcircuit:</p>',
        '<pre><code class="language-bash">fasterhenry run spiral.inp --freq 1e6 1e9 10 --json spiral.json --spice spiral.cir --spice-freq 1e9\n</code></pre>',
        '<h2 id="reading-the-json">3. Reading the JSON result</h2>',
        '<p>Every run emits a versioned JSON object (<code>schema_version: 1</code>) with <code>ports</code>, '
        '<code>frequencies_hz</code>, <code>impedance_ohm[k][i][j] = {"re": R, "im": X}</code> in SI ohms '
        '(so <code>L = im / (2&pi;f)</code> in henries), and <code>provenance</code> (engine version, filament/loop counts, and stage wall times). '
        f'On <code>spiral.inp</code> ({hero["filaments"]} filaments, fasterhenry {escape(hero["fasterhenry_version"])}), '
        f'port 1 goes from <code>R = {s0["r_ohm"]*1e3:.2f} m&Omega;, L = {s0["l_h"]*1e9:.2f} nH</code> at 1&nbsp;MHz '
        f'to <code>R = {s1["r_ohm"]*1e3:.2f} m&Omega;, L = {s1["l_h"]*1e9:.2f} nH</code> at 1&nbsp;GHz.</p>',
        '<h2 id="output-formats">4. Interop output formats</h2>',
        render_markdown("\n".join(o_pre), outs, seen),
    ]
    for _, title, body in kept_formats:
        parts.append(f'<h3 id="{mdinline.slug(title, seen)}">{mdinline.inline(title, outs)}</h3>')
        parts.append(render_markdown("\n".join(body), outs, seen))
    parts.extend([
        '<h2 id="rust-library">5. Use as a Rust library</h2>',
        '<p>Add <code>fasterhenry = "0.2"</code> to <code>Cargo.toml</code> to build geometries programmatically, '
        'run dense or matrix-free pFFT + GMRES sweeps, and inspect per-filament current density via '
        '<code>MeshSystem::currents</code>. Full API reference and runnable examples: '
        '<a href="https://docs.rs/fasterhenry">docs.rs/fasterhenry</a>.</p>',
    ])
    return mdinline.link_issues("\n".join(parts))


def sha256_short(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()[:12]


def crate_version():
    m = re.search(r'^version\s*=\s*"([^"]+)"', (ROOT / "Cargo.toml").read_text(), re.M)
    return m.group(1) if m else sys.exit("Cargo.toml: no version found")


def hero_data(entries):
    """The landing page's hero data: the Gallery's `spiral` entry (the committed output
    of tools/gallery_figures.py) in the shape the landing page reads. One solver run
    feeds the Gallery and the hero, so the two cannot drift apart."""
    e = next((e for e in entries if e["id"] == gen_hero.ENTRY), None)
    if e is None or e.get("status") != "ok":
        sys.exit(f"gallery.json: no successful '{gen_hero.ENTRY}' entry; the landing-page hero figure is drawn from it")
    return {"deck": e["deck"], "command": e["command"], "fasterhenry_version": e["fasterhenry_version"],
            "filaments": e["counts"]["filaments"], "series": e["series"]}


def main():
    # One solver run feeds the Gallery and the hero: both read the committed output of
    # tools/gallery_figures.py. Benchmarks are rendered from docs/benchmarks.md, the
    # scaling plot drawn from its own table.
    gallery = json.loads((SITE / "assets/gallery/gallery.json").read_text())
    hero = hero_data(gallery["entries"])
    validation_md = (ROOT / "docs/validation.md").read_text()
    bench_md = (ROOT / "docs/benchmarks.md").read_text()
    spiral_deck = (ROOT / hero["deck"]).read_text()
    subs = {
        "repo": REPO,
        "version": crate_version(),
        "hero_version": hero["fasterhenry_version"],
        "hero_filaments": str(hero["filaments"]),
        "hero_command": escape(hero["command"]),
        "hero_figure": gen_hero.inline_figure(hero),
        "proof_strip": render.proof_strip(validation_md, bench_md),
        "hero_example": render.hero_example(spiral_deck, hero),
        "get_started_body": get_started_body(hero),
        "css_hash": sha256_short(SITE / "site.css"),
        "workbench_js_hash": sha256_short(SITE / "assets/workbench.js"),
        "worker_hash": sha256_short(SITE / "assets/workbench-worker.js"),
        "wasm_hash": sha256_short(SITE / "assets/wasm/fasterhenry_wasm.wasm"),
    }
    subs["gallery_body"] = render.gallery_body(gallery)
    subs["benchmarks_body"], scaling_svg = render.benchmarks_body(bench_md)
    subs["fasthenry_users_body"] = fasthenry_users_body()
    subs["validation_body"] = render.validation_body(validation_md, bench_md, render_markdown)
    pages = {("" if p.stem == "index" else p.stem): p for p in sorted((SITE / "pages").glob("*.html"))}
    layout = (SITE / "layout.html").read_text()
    subs["page_list"] = page_list_html(set(pages))
    if DIST.exists():
        shutil.rmtree(DIST)
    DIST.mkdir()
    for slug, path in pages.items():
        meta, body = parse(path)
        out = layout
        # {{body}} placeholders (gallery, benchmarks, validation, page_list, etc.) are expanded first so
        # the contents list sees every heading on the final page
        body = re.sub(
            r"\{\{(page_list|gallery_body|benchmarks_body|validation_body|fasthenry_users_body|get_started_body|proof_strip|hero_example)\}\}",
            lambda m: subs[m.group(1)],
            body,
        )
        body, has_toc = add_toc(body)
        after = "" if slug in ("404", "workbench") else source_html(meta) + next_html(slug, set(pages))
        main_classes = []
        if has_toc:
            main_classes.append("has-toc")
        if slug == "workbench":
            main_classes.append("is-workbench")
        fill = {**subs, "title": escape(meta["title"]), "description": escape(meta["description"], quote=True),
                "nav": nav_html(slug, set(pages)), "body": body, "after": after,
                "mainclass": f' class="{" ".join(main_classes)}"' if main_classes else "",
                "bodyclass": ' class="wb-page"' if slug == "workbench" else ""}
        # body first; a body placeholder (e.g. the page body) takes a pass, its own {{repo}} the next
        for _ in range(3):
            out = re.sub(r"\{\{(\w+)\}\}", lambda m: fill[m.group(1)], out)
        # pages/404.html becomes /404.html, which Cloudflare Pages serves with
        # status 404 for unknown paths. Without it Pages answers every unknown
        # path with the landing page and status 200.
        if slug == "404":
            target = DIST / "404.html"
        else:
            target = DIST / slug / "index.html" if slug else DIST / "index.html"
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_text(out)
    shutil.copy(SITE / "site.css", DIST / "site.css")
    shutil.copytree(SITE / "assets", DIST / "assets")
    for brand_asset in ("2am.webp", "owl-hero.webp", "owl-hero-blink.webp"):
        if not (DIST / "assets/brand" / brand_asset).is_file():
            sys.exit(f"missing canonical brand asset: assets/brand/{brand_asset}")
    # The hero URLs stay where they are published (README image, site.yml check). Both
    # files are written from the Gallery entry, so dist ships no separately run copy.
    (DIST / "assets/hero-spiral.json").write_text(json.dumps(hero, indent=2) + "\n")
    (DIST / "assets/hero-spiral.svg").write_text(gen_hero.figure(hero, standalone=True) + "\n")
    # Ship THIRD_PARTY_LICENSES.md at the site root and beside the WASM binary (Apache-2.0 §4(a)).
    shutil.copy(ROOT / "THIRD_PARTY_LICENSES.md", DIST / "THIRD_PARTY_LICENSES.md")
    shutil.copy(ROOT / "THIRD_PARTY_LICENSES.md", DIST / "assets/wasm/THIRD_PARTY_LICENSES.md")
    (DIST / "assets/benchmarks").mkdir()
    (DIST / "assets/benchmarks/scaling.svg").write_text(scaling_svg + "\n")
    (DIST / "_headers").write_text(
        "/*\n"
        "  X-Content-Type-Options: nosniff\n"
        "  Referrer-Policy: strict-origin-when-cross-origin\n"
        "/assets/*\n"
        "  Cache-Control: public, max-age=3600\n"
        "/assets/wasm/*.wasm\n"
        "  Content-Type: application/wasm\n"
        "  Cache-Control: public, max-age=31536000, immutable\n"
    )
    left = [m for f in DIST.rglob("*.html") for m in re.findall(r"\{\{\w+\}\}", f.read_text())]
    if left:
        sys.exit(f"unexpanded placeholders: {sorted(set(left))}")
    print(f"built {len(pages)} page(s) to {DIST}", file=sys.stderr)


if __name__ == "__main__":
    main()
