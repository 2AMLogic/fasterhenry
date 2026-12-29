"""Tests for the markdown renderer in build.py. Run: python3 -m unittest discover -s site"""
import json, re, subprocess, sys, unittest
from html import escape
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import build, charts, compat, mdinline, tablehtml

SRC = "docs/validation.md"


def md(text):
    return build.render_markdown(text, SRC)


class Render(unittest.TestCase):
    def test_heading_paragraph_inline(self):
        h = md("# Title `x`\n\nOne **bold** and *em*\nwrapped <b> & `a<b`.\n")
        self.assertIn('<h1 id="title-x">Title <code>x</code></h1>', h)
        self.assertIn("<p>One <strong>bold</strong> and <em>em</em> wrapped &lt;b&gt; &amp; <code>a&lt;b</code>.</p>", h)

    def test_fenced_code_is_escaped(self):
        h = md("```rust\nlet a = 1 < 2;\n```\n")
        self.assertIn('<pre><code class="language-rust">let a = 1 &lt; 2;\n</code></pre>', h)

    def test_table_escaped_pipe_and_code_pipe(self):
        h = md("| a | b |\n|---|--:|\n| `x\\|y` | `|t|` |\n")
        self.assertIn("<th>a</th>", h)
        self.assertIn('<th style="text-align:right">b</th>', h)
        self.assertIn("<td><code><span class=\"tok\">x|y</span></code></td><td style=\"text-align:right\"><code><span class=\"tok\">|t|</span></code></td>", h)

    def test_tables_use_one_wrapper_and_classify_columns(self):
        h = md("| k | n | note |\n|---|---|---|\n| a | 1 000 | " + "x" * 90 + " |\n| b | 2.5 ms | y |\n| c | — | y |\n")
        self.assertIn('<div class="tablewrap" role="region" tabindex="0" aria-label="Table: k, n, note">', h)
        self.assertIn('<th class="num">n</th>', h)
        self.assertIn('<td class="num">1 000</td>', h)
        self.assertIn('<td class="num na">—</td>', h)
        self.assertIn('<th class="prose">note</th>', h)
        self.assertNotIn("table-wrap", h)

    def test_wide_only_without_prose_and_six_columns(self):
        six = "| a | b | c | d | e | f |\n|---|---|---|---|---|---|\n| 1 | 2 | 3 | 4 | 5 | 6 |\n"
        self.assertIn('class="tablewrap wide"', md(six))
        self.assertNotIn(" wide", md("| a | b |\n|---|---|\n| 1 | 2 |\n"))

    def test_lists_with_continuation_and_nested_code(self):
        h = md("- one\n  more\n- two\n\n1. a\n\n   ```\n   x\n   ```\n2. b\n")
        self.assertIn("<ul>\n<li>one more</li>\n<li>two</li>\n</ul>", h)
        self.assertIn("<ol>", h)
        self.assertIn("<li><p>a</p>\n<pre><code>x\n</code></pre></li>", h)
        self.assertIn("<li>b</li>", h)

    def test_relative_links_become_github_urls(self):
        h = md("[o](output-formats.md) [t](../tools/fasthenry_compare.py#L1) [u](https://example.com/a.md) [a](#frag)")
        self.assertIn('href="{{repo}}/blob/main/docs/output-formats.md"', h)
        self.assertIn('href="{{repo}}/blob/main/tools/fasthenry_compare.py#L1"', h)
        self.assertIn('href="https://example.com/a.md"', h)
        self.assertIn('href="#frag"', h)

    def test_directory_link_uses_tree(self):
        self.assertIn('href="{{repo}}/tree/main/docs"', md("[d](.)"))

    def test_broken_relative_link_fails_the_build(self):
        with self.assertRaises(SystemExit):
            md("[x](no-such-file.md)")


class Classify(unittest.TestCase):
    def test_numeric_forms(self):
        for c in ("0.63746 nH", "19\u202f600", "2 497 MB", "<0.001 %", "−0.46 / +0.39", "~250", "1.7e-2", "0.5 pp (~10 %)", "**0.84**", "—"):
            self.assertTrue(tablehtml.is_numeric(c) or tablehtml.is_empty(c), c)
        for c in ("spiral", "Supported", "t/δ = 0.3", "graded(36, 10, 1.2)"):
            self.assertFalse(tablehtml.is_numeric(c), c)


class Build(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        subprocess.run([sys.executable, str(build.SITE / "build.py")], check=True, capture_output=True)

    def test_sources_render_into_pages_without_md_hrefs(self):
        subprocess.run([sys.executable, str(build.SITE / "build.py")], check=True, capture_output=True)
        for slug in ("validation", "fasthenry-users"):
            html = (build.DIST / slug / "index.html").read_text()
            self.assertIn("<table>" if slug == "validation" else "<dl", html)
            self.assertNotRegex(html, r'href="(?!https?://)[^"]*\.md')
            self.assertNotIn("{{", html)
        home = (build.DIST / "index.html").read_text()
        self.assertNotRegex(home, r"(Validation|FastHenry users) \(soon\)")


    def test_doc_pages_lead_with_the_doc_h1_then_a_provenance_line(self):
        for slug in ("validation",):
            html = (build.DIST / slug / "index.html").read_text()
            main = html[html.index("<main"):]
            self.assertEqual(main.count("<h1"), 1)
            self.assertLess(main.index("<h1"), main.index('class="provenance"'))
            self.assertNotIn('class="lede"', main)
            self.assertLess(main.index('class="provenance"'), main.index("<h2"))

    def test_footer_and_header_links(self):
        html = (build.DIST / "about" / "index.html").read_text()
        for s in ("docs.rs/fasterhenry", "crates.io/crates/fasterhenry", build.crate_version(), "MIT license", "2AM Logic", "2amlogic.com"):
            self.assertIn(s, html.split("<footer")[1])
        self.assertIn('class="gh-link"', html)
        for brand in ("2am.webp", "owl-hero.webp", "owl-hero-blink.webp"):
            self.assertTrue((build.DIST / "assets/brand" / brand).is_file(), brand)


def headings(n):
    return "<h1 id=\"t\">T</h1>\n" + "".join(f"<h2>Same</h2>\n" for _ in range(n))


class Toc(unittest.TestCase):
    def test_toc_at_eight_headings_not_at_seven(self):
        body, has = build.add_toc(headings(8))
        self.assertTrue(has)
        self.assertEqual(body.count('aria-label="On this page"'), 1)
        self.assertLess(body.index("</h1>"), body.index("<nav"))
        self.assertFalse(build.add_toc(headings(7))[1])
        self.assertNotIn("<nav", build.add_toc(headings(7))[0])

    def test_duplicate_heading_text_gets_distinct_linked_ids(self):
        body, _ = build.add_toc(headings(8))
        ids = re.findall(r'<h2 id="([^"]+)">', body)
        self.assertEqual(len(set(ids)), 8)
        for i in ids:
            self.assertIn(f'<a href="#{i}">Same</a>', body)

    def test_existing_ids_are_kept_and_h3_is_listed(self):
        body, _ = build.add_toc('<h1>T</h1><h2 id="a">A</h2>' + '<h3 id="b">B <code>x</code></h3>' + "<h2>C</h2>" * 6)
        self.assertIn('<li class="l3"><a href="#b">B x</a></li>', body)

    def test_next_chain_suppresses_workbench_and_chains_doc_pages(self):
        built = {"", "404"} | {slug for _, slug in build.NAV}
        self.assertIn('href="/workbench/"', build.next_html("", built))
        self.assertEqual(build.next_html("workbench", built), "")
        seen, cur = ["gallery"], "gallery"
        while True:
            m = re.search(r'href="([^"]+)" rel="next"', build.next_html(cur, built))
            if not m:
                break
            cur = m.group(1).strip("/")
            seen.append(cur)
        self.assertEqual(seen, ["gallery", "validation", "get-started"])

    def test_next_skips_unbuilt_pages(self):
        self.assertIn('href="/gallery/"', build.next_html("", {"", "gallery"}))


class BuiltPages(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        subprocess.run([sys.executable, str(build.SITE / "build.py")], check=True, capture_output=True)

    def page(self, slug):
        return (build.DIST / slug / "index.html").read_text()

    def test_long_pages_have_a_toc_and_short_ones_do_not(self):
        for slug in ("validation", "fasthenry-users"):
            self.assertEqual(self.page(slug).count('aria-label="On this page"'), 1, slug)
        for slug in ("about", "gallery", "workbench"):
            self.assertNotIn('aria-label="On this page"', self.page(slug), slug)

    def test_landing_proof_strip_and_missing_figure_fails_the_build(self):
        import render
        v_doc = (build.ROOT / "docs/validation.md").read_text()
        b_doc = (build.ROOT / "docs/benchmarks.md").read_text()
        strip = render.proof_strip(v_doc, b_doc)
        self.assertIn("7.3e-4", strip)
        self.assertIn("99 224 filaments", strip)
        self.assertIn("0.47 %", strip)
        with self.assertRaises(KeyError):
            render.proof_strip(v_doc.replace("| L vs PyPEEC |", "| L vs Missing |"), b_doc)
        with self.assertRaises(KeyError):
            render.proof_strip(v_doc, b_doc.replace("| spiral |", "| absent |"))
        with self.assertRaises(KeyError):
            render.proof_strip(v_doc, b_doc.replace("| filaments |", "| unknown |"))

    def test_workbench_cache_busting_and_third_party_licenses_shipped(self):
        wb = self.page("workbench")
        self.assertRegex(wb, r'/site\.css\?v=[0-9a-f]{12}')
        self.assertRegex(wb, r'/assets/workbench\.js\?v=[0-9a-f]{12}')
        self.assertRegex(wb, r'/assets/workbench-worker\.js\?v=[0-9a-f]{12}')
        self.assertRegex(wb, r'/assets/wasm/fasterhenry_wasm\.wasm\?v=[0-9a-f]{12}')
        self.assertTrue((build.DIST / "THIRD_PARTY_LICENSES.md").is_file())
        self.assertTrue((build.DIST / "assets/wasm/THIRD_PARTY_LICENSES.md").is_file())

    def test_source_line_replaces_provenance_in_the_lede(self):
        for slug, src in (("validation", "docs/validation.md"), ("fasthenry-users", "docs/fasthenry-compat.md"),
                          ("benchmarks", "docs/benchmarks.md")):
            html = self.page(slug)
            self.assertEqual(html.count('class="source"'), 1, slug)
            self.assertIn(f"blob/main/{src}", html.split('class="source"')[1])
            self.assertNotIn("rendered at build time", html)

    def test_404_lists_every_nav_page(self):
        html = (build.DIST / "404.html").read_text()
        for _, slug in build.NAV:
            self.assertIn(f'href="/{slug}/"', html)
        self.assertNotIn('rel="next"', html)

    def test_hero_assets_and_caption_come_from_the_gallery_entry(self):
        import gen_hero
        entries = json.loads((build.SITE / "assets/gallery/gallery.json").read_text())["entries"]
        spiral, = [e for e in entries if e["id"] == "spiral"]
        served = json.loads((build.DIST / "assets/hero-spiral.json").read_text())
        for k, v in (("deck", spiral["deck"]), ("command", spiral["command"]),
                     ("fasterhenry_version", spiral["fasterhenry_version"]),
                     ("filaments", spiral["counts"]["filaments"]), ("series", spiral["series"])):
            self.assertEqual(served[k], v, k)
        self.assertEqual(sorted(served), ["command", "deck", "fasterhenry_version", "filaments", "series"])
        self.assertEqual((build.DIST / "assets/hero-spiral.svg").read_text(),
                         gen_hero.figure(spiral, standalone=True) + "\n")
        caption = re.search(r"<figcaption>(.*?)</figcaption>", self.page(""), re.S).group(1)
        self.assertIn(f'({spiral["counts"]["filaments"]} filaments, fasterhenry {spiral["fasterhenry_version"]})', caption)
        self.assertIn(f'produced by <code>{escape(spiral["command"])}</code>', caption)


class Compat(unittest.TestCase):
    TABLE = ["Field", "Status", "Notes"]

    def test_status_words_stay_in_the_badge_and_qualifiers_beside_it(self):
        c = compat.classify_status
        self.assertEqual(c("Supported"), ("Supported", "supported", ""))
        self.assertEqual(c("Supported, differs (opt-in)"), ("Supported", "differs", "differs (opt-in)"))
        self.assertEqual(c("Supported, extended"), ("Supported", "extended", "extended"))
        self.assertEqual(c("Supported (compat only)"), ("Supported", "compat", "compat only"))
        self.assertEqual(c("Not supported, permanent"), ("Not supported", "not-supported", "permanent"))
        self.assertEqual(c("Error, warns under `--fasthenry-compat`")[:2], ("Error", "error"))

    def test_unknown_status_fails_the_build(self):
        with self.assertRaises(SystemExit):
            compat.classify_status("Mostly works")

    def test_tally_is_counted_from_the_status_column(self):
        rows = [["a", "Supported", "n"], ["b", "Supported", "n"], ["c", "Supported, differs", "n"], ["d", "Not supported", "n"]]
        html, kinds = compat.entries_html(self.TABLE, rows, build.escape, "Fam", set())
        self.assertEqual(compat.tally(kinds), {"supported": 2, "differs": 1, "not-supported": 1})
        self.assertIn("<b>2</b> supported", compat.tally_html(compat.tally(kinds)))
        self.assertIn("<b>1</b> not supported", compat.tally_html(compat.tally(kinds)))
        self.assertNotIn("<table", html)
        self.assertEqual(html.count('<div class="entry" id="'), 4)

    def test_entry_ids_are_unique_and_a_long_note_folds_after_a_sentence(self):
        note = "First sentence here is long enough to be the lead of this note. " + "More detail follows in this sentence. " * 8
        html, _ = compat.entries_html(self.TABLE, [["`x`", "Supported", note], ["`x`", "Supported", "short"]], build.escape, "Fam", set())
        ids = re.findall(r'<div class="entry" id="([^"]+)"', html)
        self.assertEqual(len(set(ids)), 2)
        self.assertIn('<details class="more">', html)
        self.assertEqual(html.count('<details class="more">'), 1)

    def test_split_note_never_cuts_a_code_span(self):
        lead, rest = compat.split_note("Start of a note `a. b` and more text here. " + "tail words " * 40)
        self.assertEqual(lead.count("`") % 2, 0)

    def test_issue_refs_become_links_but_not_inside_links_code_or_pre(self):
        out = mdinline.link_issues('<p>see #72 and <a href="x">#5</a></p><pre><code>#9</code></pre>'
                                   '<p><code>#14</code> and ##18 and post-#18</p>')
        self.assertIn('<a href="{{repo}}/issues/72">#72</a>', out)
        self.assertIn('<a href="x">#5</a>', out)
        self.assertIn("<pre><code>#9</code></pre>", out)
        self.assertIn("<code>#14</code>", out)                                  # a code span is text, not a ref
        self.assertIn("##18", out)                                              # not an issue reference
        self.assertIn('post-<a href="{{repo}}/issues/18">#18</a>', out)         # but this one is

    def test_page_has_three_tiers_in_order_no_tables_for_the_audit_and_no_bare_issue_numbers(self):
        html = (build.DIST / "fasthenry-users" / "index.html").read_text()
        main = html[html.index("<main"):]
        order = [main.index(f'id="{i}"') for i in ("quick-answer", "at-a-glance", "full-reference")]
        self.assertEqual(order, sorted(order))
        self.assertEqual(main.count("<h1"), 1)
        self.assertIn("<h1>FastHenry users</h1>", main)
        for kind in ("supported", "differs", "not-supported"):
            self.assertIn(f'class="badge s-{kind}"', main)
        # no audit table is left as a <table>: the remaining tables are output-formats.md's
        self.assertNotRegex(main, r"<th[^>]*>Notes</th>")
        text = re.sub(r"<pre\b.*?</pre>|<a\b.*?</a>|<code\b[^>]*>.*?</code>|<[^>]*>", "", main, flags=re.S)
        self.assertEqual(re.findall(r".{0,20}(?<![\w&/#])#\d+", text), [])
        # every Decision essay and the follow-ups list sit inside a collapsed <details>
        self.assertEqual(main.count('<details class="doc decision"'), 7)
        self.assertRegex(main, r'<details class="doc" id="follow-ups-filed"')

    def test_glance_tally_matches_the_entries_on_the_page(self):
        html = (build.DIST / "fasthenry-users" / "index.html").read_text()
        total = int(re.search(r'class="glance-total">(\d+) audited entries', html).group(1))
        self.assertEqual(total, html.count('<div class="entry" id="'))


class SharedInline(unittest.TestCase):
    """site/mdinline.py is the only copy of the inline helpers (issue #347).

    Each of these used to exist twice -- once in build.py/compat.py and once in
    render.py -- with two behaviours, so docs/benchmarks.md and
    docs/validation.md rendered the same markdown differently.
    """

    def test_render_and_compat_define_no_second_copy(self):
        import render
        for mod, names in ((render, ("inline", "note_html", "_link_issues", "_ISSUE_REF")),
                           (compat, ("slug", "link_issues"))):
            for name in names:
                self.assertFalse(hasattr(mod, name),
                                 f"{mod.__name__}.{name} is a second copy of an mdinline helper")

    def test_a_code_span_holding_a_bar_is_one_table_cell(self):
        import render
        head, rows = render.tables("| a | `|tan θ|` |\n|---|---|\n| x | y |")[0]
        self.assertEqual(head, ["a", "`|tan θ|`"])          # not cut at each bar
        self.assertEqual(rows, [["x", "y"]])
        self.assertEqual(render.table_html(head, rows).count("<code>"), 1)

    def test_a_relative_link_in_the_benchmarks_source_becomes_a_repo_url(self):
        import render
        self.assertEqual(mdinline.inline("see [doc](validation.md)", render.BENCH_SRC),
                         'see <a href="{{repo}}/blob/main/docs/validation.md">doc</a>')

    def test_a_link_that_does_not_resolve_fails_the_build(self):
        with self.assertRaises(SystemExit):
            mdinline.inline("[gone](no-such-file.md)", "docs/benchmarks.md")

    def test_slug_is_unique_and_has_one_fallback_word(self):
        seen = set()
        self.assertEqual([mdinline.slug("Takeaway", seen), mdinline.slug("Takeaway", seen)],
                         ["takeaway", "takeaway-2"])
        self.assertEqual(mdinline.slug("", set()), "section")


class Benchmarks(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        import render
        cls.render = render
        cls.doc = (build.SITE.parent / "docs/benchmarks.md").read_text()
        cls.html, cls.svg = render.benchmarks_body(cls.doc)

    def test_single_asterisk_renders_as_emphasis(self):
        bench = lambda md: mdinline.inline(md, self.render.BENCH_SRC)
        self.assertEqual(bench("so *both* arms and **bold**"), "so <em>both</em> arms and <strong>bold</strong>")
        self.assertEqual(bench("2*3*4 stays"), "2*3*4 stays")
        self.assertNotRegex(self.html, r"(?<![*\w])\*[A-Za-z]")

    def test_section_order(self):
        h = self.html
        order = ["Takeaway", "Scaling: dense vs pFFT", "Speed against FastHenry",
                 "Accuracy against FastHenry", "How this was measured"]
        pos = [h.index(f"<h2>{t}") for t in order]
        self.assertEqual(pos, sorted(pos))
        self.assertLess(h.index("<figure"), h.index("<table>"))
        # the per-thread caveat sits right under the speed table
        self.assertRegex(h, r"</table></div>\n<p><strong>Per thread")

    def test_accuracy_table_is_rendered_from_the_doc(self):
        self.assertIn("relative difference", self.html)
        self.assertIn("7.3e-4", self.html)

    def test_solve_profile_tables_contain_only_rows_before_the_repeat_note(self):
        tables = re.findall(r"^\| stage \|[^\n]*\n(.*?)(?=^Shown: repeat )",
                            self.doc, flags=re.M | re.S)
        self.assertEqual(len(tables), 6)
        for table in tables:
            for row in table.rstrip().splitlines():
                self.assertTrue(row.startswith("|") and row.endswith("|"), row)

    def test_empty_criterion_block_is_omitted(self):
        synthetic = re.sub(
            r"<!-- bench-table:begin -->.*?<!-- bench-table:end -->",
            "<!-- bench-table:begin -->\n_Not yet regenerated by CI._\n<!-- bench-table:end -->",
            self.doc,
            flags=re.S,
        )
        html, _ = self.render.benchmarks_body(synthetic)
        self.assertNotIn("Not yet regenerated", html)
        self.assertNotIn("Criterion bench suite", html)

    def test_criterion_section_appears_with_a_table(self):
        self.assertNotIn("Not yet regenerated", self.html)
        self.assertIn("<h2>Criterion bench suite</h2>", self.html)
        self.assertIn("assembly (mean)", self.html)

    def test_chart_ticks_are_compact_and_inside_the_canvas(self):
        for t in ("1k", "10k", "100k"):
            self.assertIn(f">{t}</text>", self.svg)
        self.assertNotIn("100,000", self.svg)
        self.assertEqual(charts.compact_count(100000), "100k")
        self.assertEqual(charts.compact_count(10), "10")
        W = int(re.search(r'viewBox="0 0 (\d+) (\d+)"', self.svg).group(1))
        H = int(re.search(r'viewBox="0 0 (\d+) (\d+)"', self.svg).group(2))
        for x in re.findall(r'<text class="tx" x="([\d.]+)" y="[\d.]+" text-anchor="middle">\d+k?</text>', self.svg):
            self.assertLess(float(x) + 20, W)
        axis = re.search(r'<text class="tx" x="[\d.]+" y="([\d.]+)" text-anchor="middle">filaments', self.svg)
        self.assertLess(float(axis.group(1)), H)


class Validation(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        import render
        cls.render = render
        cls.doc = (build.SITE.parent / "docs/validation.md").read_text()
        cls.bench = (build.SITE.parent / "docs/benchmarks.md").read_text()
        cls.html = render.validation_body(cls.doc, cls.bench, build.render_markdown)

    def test_summary_comes_first_with_values_from_the_docs(self):
        h = self.html
        self.assertLess(h.index("What was checked"), h.index("<h2 id="))
        rows = self.render.validation_summary(self.doc, self.bench)
        self.assertGreaterEqual(len(rows), 5)
        for r in rows:
            self.assertTrue(all(r), r)
        self.assertIn("4.97 %", h)
        self.assertIn("5.5 %", h)

    def test_maintainer_material_is_not_rendered(self):
        for s in ("<pre", "How CI asserts", "Margin is thin", "36162393794", "venv", "Regenerate everything"):
            self.assertNotIn(s, self.html)

    def test_issue_tags_are_dropped_from_headings_and_refs_are_links(self):
        for hd in re.findall(r"<h[23][^>]*>.*?</h[23]>", self.html):
            self.assertNotIn("issue #", hd)
        self.assertNotRegex(re.sub(r"<a [^>]*>.*?</a>|<code>.*?</code>", "", self.html), r"#\d+")

    def test_missing_summary_value_fails_the_build(self):
        with self.assertRaises(KeyError):
            self.render.validation_summary(self.doc.replace("| L vs Greenhouse |", "| L vs Gone |"), self.bench)
        with self.assertRaises(KeyError):
            self.render.validation_summary(self.doc, self.bench.replace("| spiral |", "| coil |"))

    def test_dropped_block_that_moved_fails_the_build(self):
        with self.assertRaises(KeyError):
            self.render.validation_body(self.doc.replace("**Margin is thin", "**Margin"), self.bench, build.render_markdown)

    def test_reproduce_links_the_fasthenry_row_to_the_benchmark_doc_not_the_oracle_workflow(self):
        d = re.search(r"<details><summary>Reproduce</summary>(.*?)</details>", self.html, re.S).group(1)
        self.assertIn(f'<a href="{self.render.BLOB}/docs/validation.md"><code>docs/validation.md</code></a>', d)
        self.assertNotIn("fasthenry-oracle.yml", d)
        self.assertNotIn("fasthenry_compare.py", d)
        self.assertIn("operator-run", d)
        m = re.search(rf'href="{re.escape(self.render.BLOB)}/docs/benchmarks\.md#([^"]+)"', d)
        self.assertIsNotNone(m, d)
        heading = re.search(r"^## Accuracy.*$", self.bench, re.M).group(0)[3:]
        self.assertEqual(m.group(1), self.render.mdinline.slug(heading, set()))
        self.assertIn(("Spiral impedance at 1 MHz", "FastHenry (operator-run)"),
                      [(r[0], r[1]) for r in self.render.validation_summary(self.doc, self.bench)])


class Charts(unittest.TestCase):
    """The shared chart module and the inline figures (issue #307)."""

    @classmethod
    def setUpClass(cls):
        import charts, gen_hero
        cls.charts, cls.gen_hero = charts, gen_hero
        cls.hero = build.hero_data(json.loads((build.SITE / "assets/gallery/gallery.json").read_text())["entries"])

    def test_hero_series_is_committed_once_and_the_readme_figure_is_drawn_from_it(self):
        """No second solver run, no second committed copy: the hero reads the Gallery's
        spiral entry, and the committed SVG README.md embeds is that entry redrawn."""
        spiral, = [e for e in json.loads((build.SITE / "assets/gallery/gallery.json").read_text())["entries"] if e["id"] == "spiral"]
        self.assertEqual(self.hero["series"], spiral["series"])
        self.assertEqual(self.hero["command"], spiral["command"])
        self.assertFalse((build.SITE / "assets/hero-spiral.json").exists(), "a committed hero JSON drifts from the Gallery entry")
        self.assertEqual((build.SITE / "assets/hero-spiral.svg").read_text(),
                         self.gen_hero.figure(self.hero, standalone=True) + "\n")

    def test_a_missing_or_failed_spiral_entry_fails_the_build(self):
        for entries in ([{"id": "twobar", "status": "ok"}], [{"id": "spiral", "status": "failed", "error": "parse error"}]):
            with self.assertRaises(SystemExit):
                build.hero_data(entries)

    def test_series_colours_meet_3_to_1_on_the_nocturnal_background(self):
        P = self.charts.PALETTE
        for k in ("s1", "s2"):
            self.assertGreaterEqual(self.charts.contrast(P[k], P["bg"]), 3.0, k)

    def test_site_css_tokens_match_the_palette(self):
        css = (build.SITE / "site.css").read_text()
        P = self.charts.PALETTE
        for key, var in (("fg", "fog-200"), ("muted", "fog-400"), ("grid", "night-700"),
                         ("s1", "neon-orange"), ("s2", "neon-cyan"), ("bg", "night-950")):
            self.assertIn(f"--{var}: {P[key]};", css, key)

    def test_inline_has_no_background_or_style_and_standalone_has_nocturnal_style(self):
        inline = self.gen_hero.figure(self.hero)
        self.assertNotIn("<rect width=", inline)
        self.assertNotIn("<style", inline)
        self.assertNotIn("#ffffff", inline)
        alone = self.gen_hero.figure(self.hero, standalone=True)
        self.assertIn("<style>", alone)
        self.assertIn("#ffa028", alone)
        self.assertNotIn("<rect width=", alone)   # transparent: no white box on a dark page

    def test_ids_are_unique_across_a_page_and_charts_are_named(self):
        for page in ("index", "gallery", "benchmarks"):
            html = (build.DIST / ("index.html" if page == "index" else f"{page}/index.html")).read_text()
            ids = re.findall(r'\bid="([^"]+)"', html)
            self.assertEqual(len(ids), len(set(ids)), page)
            for svg in re.findall(r"<svg[^>]*class=\"chart[^>]*>", html):
                self.assertIn("aria-labelledby=", svg)
                self.assertIn("aria-describedby=", svg)

    def test_units_are_in_panel_titles_not_a_rotated_label(self):
        svg = self.gen_hero.figure(self.hero)
        self.assertIn(">R, mΩ<", svg)
        self.assertIn(">L, nH<", svg)
        self.assertNotIn("rotate(", svg)

    def test_compact_text_is_at_least_11px_at_phone_width(self):
        # a 412 px phone gives a content column of about 330 px >= the 300 unit viewBox
        self.assertGreaterEqual(self.charts.COMPACT["fs"] * 330 / self.charts.COMPACT["W"], 11)
        svg = self.gen_hero.figure(self.hero, self.charts.COMPACT)
        self.assertIn('font-size="11"', svg)
        self.assertNotRegex(svg, r"font-size=\"(?:[0-9]|10)\"")

    def test_compact_text_stays_inside_the_canvas(self):
        svg = self.gen_hero.figure(self.hero, self.charts.COMPACT)
        for x, anchor in re.findall(r'<text class="tx" x="([\d.]+)" y="[\d.]+" text-anchor="(\w+)"', svg):
            self.assertLess(float(x), 300 - 18 + 1)


if __name__ == "__main__":
    unittest.main()
