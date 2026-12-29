import hashlib
import json
import os
import subprocess
import tempfile
import unittest
import zipfile
from pathlib import Path
from unittest.mock import patch

from scripts.package_source import build, snapshot


class SourcePackageTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.repo = Path(tmp.name).resolve()
        self.git("init", "-q")
        packages = []
        for folder, name in [("", "turnraft"), ("src-tauri", "turnraft-desktop")]:
            package = f'name="{name}"\nversion="1.0.0"\n'
            self.write(f"{folder}/Cargo.toml".lstrip("/"), "[package]\n" + package)
            packages.append("[[package]]\n" + package)
        self.write("Cargo.lock", "".join(packages))
        self.write(
            "src-tauri/tauri.conf.json", '{"version":"1.0.0","bundle":{"icon":[]}}'
        )
        self.write("ui/index.html", '<script src="main.js"></script>')
        self.write("ui/main.js", "// published")
        self.write("ui/pet.html", "")
        self.write("build.sh", "#!/bin/sh\n")
        self.write(".gitignore", "*.log\n")
        self.git("add", ".")
        self.git("update-index", "--chmod=+x", "build.sh")
        self.git("commit", "-qm", "Test source")

    def write(self, name, data):
        path = self.repo / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(data)

    def git(self, *args):
        return subprocess.check_output(
            [
                "git",
                "-c",
                "user.name=Fixture",
                "-c",
                "user.email=test@example.org",
                "-c",
                "commit.gpgsign=false",
                *args,
            ],
            cwd=self.repo,
            env={
                **os.environ,
                "GIT_CONFIG_GLOBAL": os.devnull,
                "GIT_CONFIG_NOSYSTEM": "1",
            },
        )

    def test_only_selected_git_bytes_are_shipped(self):
        self.write("ui/main.js", "// staged")
        self.git("add", "ui/main.js")
        self.write("ui/main.js", "// worktree")
        self.write("ui/draft.png", "private")
        self.write("ui/debug.log", "private")
        before = self.git("write-tree")
        build(self.repo)
        output = self.repo / "target/dist/Turnraft-1.0.0-source.zip"
        original = output.read_bytes()
        self.assertEqual(
            output.with_suffix(".zip.sha256").read_text(),
            f"{hashlib.sha256(original).hexdigest()}  {output.name}\n",
        )
        prefix = "Turnraft-1.0.0-source/"
        with zipfile.ZipFile(output) as package:
            self.assertEqual(package.read(prefix + "ui/main.js"), b"// published")
            self.assertEqual(
                package.getinfo(prefix + "build.sh").external_attr >> 16, 0o100755
            )
            self.assertIn(prefix + ".gitignore", package.namelist())
            self.assertFalse(
                any(n.endswith(("draft.png", "debug.log")) for n in package.namelist())
            )
        build(self.repo, staged=True)
        with zipfile.ZipFile(output) as package:
            self.assertEqual(package.read(prefix + "ui/main.js"), b"// staged")
        self.write("ui/main.js", "// other edits")
        build(self.repo)
        self.assertEqual(output.read_bytes(), original)
        self.assertEqual(self.git("write-tree"), before)
        self.assertEqual((self.repo / "ui/main.js").read_text(), "// other edits")

    def test_native_build_uses_only_the_selected_tree_and_records_its_archive(self):
        self.write("ui/main.js", "// staged")
        self.git("add", "ui/main.js")
        self.write("ui/main.js", "// not staged")
        self.write("ui/forgotten.png", "private")
        self.write("BUILD.json", "fake")
        for staged in [False, True]:
            tree, files = snapshot(self.repo, staged)
            destination = self.repo / ("staged" if staged else "committed")
            build(self.repo, staged=staged, directory=destination)
            stamp = json.loads((destination / "BUILD.json").read_text())
            self.assertEqual(stamp["version"], "1.0.0")
            self.assertEqual(stamp["git_tree"], tree)
            archive = self.repo / "target/dist" / stamp["source"]
            self.assertEqual(
                stamp["sha256"], hashlib.sha256(archive.read_bytes()).hexdigest()
            )
            self.assertEqual(
                {
                    p.relative_to(destination).as_posix()
                    for p in destination.rglob("*")
                    if p.is_file()
                },
                set(files) | {"BUILD.json"},
            )
            with zipfile.ZipFile(archive) as z:
                for name, (mode, data) in files.items():
                    entry = destination / name
                    self.assertEqual(entry.stat().st_mode, mode)
                    self.assertEqual(entry.read_bytes(), data)
                    self.assertEqual(z.read(archive.stem + "/" + name), data)
            with self.assertRaises(FileExistsError):
                build(self.repo, staged=staged, directory=destination)
        self.assertEqual((self.repo / "BUILD.json").read_text(), "fake")

    def test_digest_mismatch_prevents_launch_and_does_not_replace_artifacts(self):
        build(self.repo)
        archive = self.repo / "target/dist/Turnraft-1.0.0-source.zip"
        original = archive.read_bytes()
        expected = hashlib.sha256(original).hexdigest()
        self.write("ui/main.js", "// change after the source job")
        self.git("add", "ui/main.js")
        with patch("scripts.package_source.native_package") as launch:
            with self.assertRaisesRegex(ValueError, "SHA-256"):
                build(self.repo, staged=True, expected=expected, native=True)
            launch.assert_not_called()
            self.assertEqual(archive.read_bytes(), original)
            build(self.repo, expected=expected, native=True)
            launch.assert_called_once()
            self.assertFalse(launch.call_args.args[1].exists())

    def test_untracked_asset_cannot_hide_incomplete_snapshot(self):
        self.write("ui/index.html", '<img src="only-on-my-machine.png">')
        self.write("ui/only-on-my-machine.png", "test")
        self.git("add", "ui/index.html")
        with self.assertRaisesRegex(ValueError, "missing"):
            build(self.repo, staged=True)
        self.assertFalse(list((self.repo / "target/dist").iterdir()))

    def test_failure_cleanup_preserves_an_existing_staging_tree(self):
        occupied = self.repo / "target/dist/native-stage"
        occupied.mkdir(parents=True)
        marker = occupied / "other"
        marker.write_text("untouched")
        with patch(
            "scripts.package_source.native_package", side_effect=RuntimeError("failed")
        ) as launch:
            with self.assertRaisesRegex(RuntimeError, "failed"):
                build(self.repo, native=True)
            self.assertFalse(launch.call_args.args[1].exists())
        self.assertEqual(list(occupied.parent.iterdir()), [occupied])
        self.assertEqual(marker.read_text(), "untouched")

    def test_reject_links_credential_files_and_local_databases(self):
        for name in [
            "build.JSON",
            "ui/link",
            "scripts/.env.dev",
            "test.db",
            "demo.jsonl",
            "fixture.pem",
        ]:
            with self.subTest(name=name):
                if name == "ui/link":
                    (self.repo / name).symlink_to("../Cargo.lock")
                else:
                    self.write(name, "private")
                self.git("add", "-f", name)
                with self.assertRaisesRegex(ValueError, "Unsupported"):
                    snapshot(self.repo, staged=True)
                self.git("rm", "-qf", name)
