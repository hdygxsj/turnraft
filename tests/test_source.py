import tempfile
import unittest
from pathlib import Path

from scripts.check_source import Page, check_docs, reference


class SourceTests(unittest.TestCase):
    def test_missing_or_outside_asset(self):
        with tempfile.TemporaryDirectory() as tmp:
            ui = Path(tmp).resolve() / "ui"
            ui.mkdir()
            (ui.parent / "private.png").touch()
            for url in ("absent.png", "../private.png", "%2e%2e/private.png"):
                with self.assertRaises(ValueError):
                    reference(ui / "index.html", url, ui)

    def test_docs_resolve_relative_links(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp).resolve()
            (root / "docs").mkdir()
            (root / "docs/guide.md").write_text("[Home](../README.md#intro)")
            with self.assertRaises(ValueError):
                check_docs(root)
            (root / "README.md").write_text("# Intro")
            check_docs(root)

    def test_localized_heading_links(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp).resolve()
            doc = root / "guide.md"
            doc.write_text("## 跨 Agent 协作\n[Jump](#跨-agent-协作)")
            check_docs(root)
            doc.write_text("## New heading\n[Jump](#跨-agent-协作)")
            with self.assertRaises(ValueError):
                check_docs(root)

    def test_duplicate_html_ids_and_native_pickers(self):
        for content in ['<img id="a"><div id="a">', "<select></select>"]:
            with self.assertRaises(ValueError):
                Page().feed(content)
