"""Unit tests for the offline Markdown link, anchor and index checker."""

import importlib.util
from pathlib import Path
import tempfile
import unittest


HERE = Path(__file__).resolve().parent
SPEC = importlib.util.spec_from_file_location("check_docs", HERE / "check-docs.py")
docs = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(docs)


class CheckDocsTests(unittest.TestCase):
    def make_repo(self, files):
        temp = tempfile.TemporaryDirectory(prefix="pobr-check-docs-")
        self.addCleanup(temp.cleanup)
        root = Path(temp.name)
        for rel, content in files.items():
            path = root / rel
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(content, encoding="utf-8")
        return root

    def test_github_slug_preserves_angle_brackets_inside_code_spans(self):
        self.assertEqual(
            docs.github_slug("重新生成配方：`release/regenerate/<patch>[-<n>].json`"),
            "重新生成配方releaseregeneratepatch-njson",
        )
        self.assertEqual(docs.github_slug("0.5.5.8 `foo` and `1`"), "0558-foo-and-1")
        self.assertEqual(docs.github_slug("[`schema/`](schema/README.md)"), "schema")
        self.assertEqual(docs.github_slug("Foo / Bar"), "foo--bar")
        self.assertEqual(docs.github_slug("<span>Hello</span> World"), "hello-world")

    def test_valid_links_anchors_images_fences_and_indexes_pass(self):
        root = self.make_repo({
            "README.md": "\n".join([
                "# Repo",
                "",
                "See [docs](docs/README.md#guide-1), [custom](docs/guide.md#explicit-anchor),",
                "[encoded](docs/guide.md#%E4%B8%AD%E6%96%87%E6%A0%87%E9%A2%98),",
                "[nested](docs/guide.md#repeated-1), [dir](docs/),",
                "[![badge](docs/img.png)](docs/guide.md),",
                "[ref-label]: docs/guide.md#repeated",
                '[^footnote-1]: Prose citation with [inline link](docs/guide.md) and https://example.invalid',
                "Inline code `[broken](nope.md)` and `` `also [broken](nope.md)` `` are ignored.",
                "",
                "````markdown",
                "```",
                "[ignored-in-nested-fence](missing.md)",
                "```",
                "````",
                "",
                "~~~text",
                "[ignored-in-tilde-fence](missing.md)",
                "~~~",
            ]),
            "docs/README.md": "# Guide\n\n## Guide\n\n- [Guide](guide.md)\n- [Mech](mechanics/README.md)\n",
            "docs/guide.md": "\n".join([
                '<a id="explicit-anchor"></a>',
                "# 中文标题",
                "",
                "## Repeated",
                "",
                "## Repeated",
            ]),
            "docs/img.png": "png",
            "docs/mechanics/README.md": "# Mechanics\n\n- [Armour](armour.md)\n",
            "docs/mechanics/armour.md": "# Armour\n",
        })
        self.assertEqual(docs.check_repo(root), [])

    def test_reports_missing_targets_anchors_escapes_and_unindexed_docs(self):
        root = self.make_repo({
            "README.md": "\n".join([
                "[missing-file](docs/nope.md)",
                "[missing-anchor](docs/guide.md#does-not-exist)",
                "[escape](../outside.md)",
                "[dir-anchor](docs/#section)",
                "[root-rel](/docs/guide.md)",
                "![missing-image](docs/missing.png)",
            ]),
            "docs/README.md": "# Docs\n\nMentions guide.md in prose without linking it.\n",
            "docs/guide.md": "# Guide\n",
            "docs/mechanics/README.md": "# Mechanics\n",
            "docs/mechanics/unindexed.md": "# Unindexed\n",
        })
        errors = docs.check_repo(root)
        joined = "\n".join(errors)
        self.assertIn("missing target (docs/nope.md)", joined)
        self.assertIn("missing anchor #does-not-exist in docs/guide.md", joined)
        self.assertIn("link escapes repository root (../outside.md)", joined)
        self.assertIn("anchor on directory target (docs/#section)", joined)
        self.assertIn("root-relative link not allowed (/docs/guide.md)", joined)
        self.assertIn("missing target (docs/missing.png)", joined)
        self.assertIn("docs/README.md: unindexed document guide.md", joined)
        self.assertIn("docs/mechanics/README.md: unindexed document unindexed.md", joined)

    def test_inline_triple_backticks_do_not_start_code_fence(self):
        root = self.make_repo({
            "README.md": "```inline```\n[broken](missing.md)\n",
            "docs/README.md": "# Docs\n",
            "docs/mechanics/README.md": "# Mechanics\n",
        })
        errors = docs.check_repo(root)
        self.assertTrue(any("missing target (missing.md)" in err for err in errors))

    def test_live_repository_passes(self):
        self.assertEqual(docs.check_repo(docs.ROOT), [])

    def test_check_workflows_runs_docs_checker(self):
        script = (docs.ROOT / "devs/scripts/check-workflows.sh").read_text(encoding="utf-8")
        self.assertIn("python3 devs/scripts/check-docs.py", script)


if __name__ == "__main__":
    unittest.main()
