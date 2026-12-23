#!/usr/bin/env python3
"""Tests for governance/docs_check.py (#49). Run: python3 governance/test_docs_check.py"""
import importlib.util
import pathlib
import tempfile
import unittest

HERE = pathlib.Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("docs_check", HERE / "docs_check.py")
docs_check = importlib.util.module_from_spec(spec)
spec.loader.exec_module(docs_check)

GH = "https://github.com/sussurrante/whisper/blob/main"
MEASURED = """| model | RSS loaded MiB | RSS after first call MiB |
|---|---|---|
| tiny | 112 | 177 |
| base | 191 | 284 |

| model | self at load (1x) MB | cross MB |
|---|---|---|
| base | 6.29 | 18.87 |
"""


def tree(files):
    d = tempfile.TemporaryDirectory()
    root = pathlib.Path(d.name)
    for name, text in files.items():
        p = root / name
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_text(text)
    return d, root


class DocsCheck(unittest.TestCase):
    def run_check(self, files):
        d, root = tree(files)
        with d:
            return docs_check.check_docs(root)

    def base(self, **extra):
        files = {
            "README.md": "# x\n",
            "php/README.md": "# php\n",
            "laravel/README.md": "# laravel\n",
            "docs/measurements/37/README.md": MEASURED,
            "docs/operations.md": MEASURED,
            "bench/README.md": "# bench\n",
        }
        files.update(extra)
        return files

    def test_clean_tree_passes(self):
        self.assertEqual(self.run_check(self.base()), [])

    def test_package_readme_relative_link_fails(self):
        f = self.run_check(self.base(**{"laravel/README.md": "[sdk](../php) [d](../docs/x.md)\n"}))
        self.assertEqual(len([m for m in f if "relative link" in m]), 2)

    def test_package_readme_anchor_and_absolute_links_pass(self):
        files = self.base(**{"laravel/README.md": f"[a](#top) [b]({GH}/docs/operations.md#x) [c](https://example.com)\n"})
        self.assertEqual(self.run_check(files), [])

    def test_absolute_link_to_missing_file_fails(self):
        f = self.run_check(self.base(**{"php/README.md": f"[x]({GH}/docs/nope.md)\n"}))
        self.assertTrue(any("docs/nope.md" in m for m in f))

    def test_relative_link_in_docs_must_resolve(self):
        f = self.run_check(self.base(**{"docs/a.md": "[ok](operations.md) [bad](missing.md#x)\n"}))
        self.assertEqual(len(f), 1)
        self.assertIn("missing.md", f[0])

    def test_banned_comparison_wording_fails(self):
        f = self.run_check(self.base(**{"README.md": "It is faster than the rest.\n"}))
        self.assertTrue(any("faster than" in m for m in f))

    def test_package_overhead_must_link_bench(self):
        f = self.run_check(self.base(**{"docs/operations.md": MEASURED + "\nPackage overhead is pending.\n"}))
        self.assertTrue(any("Package overhead" in m for m in f))
        ok = self.run_check(self.base(**{"docs/operations.md": MEASURED + f"\nPackage overhead is pending ([bench]({GH}/bench/README.md)).\n"}))
        self.assertEqual(ok, [])

    def test_operations_figures_must_match_measurement(self):
        wrong = MEASURED.replace("| 284 |", "| 290 |")
        f = self.run_check(self.base(**{"docs/operations.md": wrong}))
        self.assertTrue(any("base" in m and "290" in m for m in f))

    def test_operations_table_with_unmeasured_model_fails(self):
        extra = MEASURED + "| huge | 1 | 2 |\n"
        f = self.run_check(self.base(**{"docs/operations.md": extra}))
        self.assertTrue(any("huge" in m for m in f))

    def test_kv_cache_table_must_match_measurement(self):
        files = {"docs/operations.md": MEASURED.replace("6.29", "6.30")}
        f = self.run_check(self.base(**files))
        self.assertTrue(any("base" in m and "6.30" in m for m in f))

    def test_renamed_header_fails_instead_of_going_silent(self):
        renamed = MEASURED.replace("RSS after first call MiB", "RSS after the first call MiB")
        f = self.run_check(self.base(**{"docs/operations.md": renamed}))
        self.assertTrue(any("RSS after first call" in m and "operations.md" in m for m in f))
        f = self.run_check(self.base(**{"docs/measurements/37/README.md": renamed}))
        self.assertTrue(any("RSS after first call" in m and "measurements/37" in m for m in f))

    def test_laravel_readme_memory_list_must_match(self):
        ok = "- **Memory** uses: `tiny` 177 MiB, `base` 284 MiB, per worker.\n"
        self.assertEqual(self.run_check(self.base(**{"laravel/README.md": ok})), [])
        f = self.run_check(self.base(**{"laravel/README.md": ok.replace("284", "300")}))
        self.assertTrue(any("laravel/README.md" in m and "base" in m and "300" in m for m in f))

    def test_mb_label_on_an_rss_figure_fails(self):
        f = self.run_check(self.base(**{"laravel/README.md": "- **Memory**: `tiny` 177 MB, per worker.\n"}))
        self.assertTrue(any("MiB" in m for m in f))

    def test_register_row_must_point_at_an_existing_draft(self):
        row = "| gap | laravel-rust; not yet reported (draft: `docs/upstream-drafts/a.md`) | w | r |\n"
        ok = self.base(**{"docs/upstream.md": row, "docs/upstream-drafts/a.md": "# a\n", "docs/upstream-drafts/README.md": "[a](a.md)\n"})
        self.assertEqual(self.run_check(ok), [])
        del ok["docs/upstream-drafts/a.md"]
        f = self.run_check(ok)
        self.assertTrue(any("docs/upstream-drafts/a.md" in m and "does not exist" in m for m in f))

    def test_register_row_with_two_drafts_checks_both(self):
        row = "| gap | x; not yet reported (drafts: `docs/upstream-drafts/a.md`, `docs/upstream-drafts/b.md`) | w | r |\n"
        files = self.base(**{"docs/upstream.md": row, "docs/upstream-drafts/a.md": "# a\n", "docs/upstream-drafts/README.md": "[a](a.md)\n"})
        f = self.run_check(files)
        self.assertTrue(any("b.md" in m and "does not exist" in m for m in f))

    def test_register_row_still_waiting_for_its_draft_fails(self):
        row = "| gap | x; not yet reported (draft to be written by [#68](https://github.com/sussurrante/whisper/issues/68)) | w | r |\n"
        f = self.run_check(self.base(**{"docs/upstream.md": row}))
        self.assertTrue(any("draft to be written" in m for m in f))

    def test_index_must_link_the_draft_not_just_contain_its_name(self):
        files = self.base(**{"docs/upstream-drafts/a.md": "# a\n", "docs/upstream-drafts/README.md": "see laravel-a.md\n"})
        self.assertTrue(any("a.md" in m for m in self.run_check(files)))

    def test_draft_missing_from_the_drafts_index_fails(self):
        files = self.base(**{"docs/upstream-drafts/a.md": "# a\n", "docs/upstream-drafts/README.md": "# index\n"})
        f = self.run_check(files)
        self.assertTrue(any("a.md" in m and "README" in m for m in f))


if __name__ == "__main__":
    unittest.main()
