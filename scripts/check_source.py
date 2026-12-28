"""Validate local release inputs without installing third-party Python packages."""

import json
import re
import tomllib
from html.parser import HTMLParser
from pathlib import Path
from urllib.parse import unquote, urlsplit

ROOT = Path(__file__).resolve().parents[1]


class Page(HTMLParser):
    def __init__(self):
        super().__init__()
        self.assets = []
        self.ids = set()

    def handle_starttag(self, tag, attrs):
        attrs = dict(attrs)
        if tag == "select":
            raise ValueError("Use the shared picker instead of a native select")
        if key := attrs.get("id"):
            if key in self.ids:
                raise ValueError(f"Duplicate HTML ID {key}")
            self.ids.add(key)
        if tag in ("link", "img", "script"):
            if path := attrs.get("href" if tag == "link" else "src"):
                self.assets.append(path)


def reference(source, url, root):
    ref = urlsplit(url)
    if ref.scheme in {"https", "http", "mailto", "data"}:
        return
    target = (source.parent / unquote(ref.path)).resolve() if ref.path else source
    if not target.is_relative_to(root) or not target.is_file():
        raise ValueError(
            f"{source.relative_to(root)} references missing or external file {url}"
        )

    if ref.fragment and target.suffix == ".md":
        headings = re.findall(r"^#{1,6} (.+)$", target.read_text(), re.MULTILINE)
        anchors = {
            re.sub(r"[^\w -]", "", title.lower()).strip().replace(" ", "-")
            for title in headings
        }
        if unquote(ref.fragment) not in anchors:
            raise ValueError(
                f"{source.relative_to(root)} references missing heading {url}"
            )


def check_docs(root):
    for path in [
        *root.glob("*.md"),
        *root.glob("docs/*.md"),
        *root.glob("skills/**/*.md"),
    ]:
        for url in re.findall(r"\]\(([^)\s]+)\)", path.read_text()):
            reference(path, url, root)


def validate(root=ROOT):
    cfg = root / "src-tauri/tauri.conf.json"
    bundle = json.loads(cfg.read_text())
    version = bundle["version"]
    lock = tomllib.loads((root / "Cargo.lock").read_text())["package"]
    for directory in (root, cfg.parent):
        package = tomllib.loads((directory / "Cargo.toml").read_text())["package"]
        name = package["name"]
        locked = [p["version"] for p in lock if p["name"] == name and "source" not in p]
        if locked != [version] or package["version"] != version:
            raise ValueError(f"Expected {name} {version} in Cargo.toml and Cargo.lock")
    for icon in bundle["bundle"]["icon"]:
        reference(cfg, icon, root)
    check_docs(root)
    ui = root / "ui"
    for path in (ui / "index.html", ui / "pet.html"):
        page = Page()
        page.feed(path.read_text())
        for url in page.assets:
            reference(path, url, ui)
    for css in ui.glob("*.css"):
        for url in re.findall(r"url\(([^)]+)\)", css.read_text()):
            reference(css, url.strip("'\" "), ui)
    return version


if __name__ == "__main__":
    print(f"Turnraft {validate()} · manifests, local links and UI assets checked")
