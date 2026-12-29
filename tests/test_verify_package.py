import hashlib
import io
import json
import plistlib
import struct
import tarfile
import tempfile
import unittest
import warnings
import zipfile
from pathlib import Path
from unittest.mock import patch

from scripts.verify_package import verify


MAC, LINUX = "macos-arm64", "linux-aarch64-cli"
INTEL_MAC, INTEL_LINUX = "macos-x86_64", "linux-x86_64-cli"
VERSION = "1.2.3"
PREFIX = f"Turnraft-{VERSION}-"
DOCS = {"LICENSE": b"License\n", "README.md": b"# Turnraft\n", "pricing.json": b"[]\n"}
# Git tree of DOCS, with each file tracked as 100644.
TREE = "64590ce8d62921279d918a7962143d57f275dc5b"
APP = "Turnraft.app/Contents/"
DESKTOP = APP + "MacOS/turnraft-desktop"
HELPER = APP + "Helpers/turnraft"
PLIST = APP + "Info.plist"
INFO = {
    "CFBundleIdentifier": "dev.turnraft.desktop",
    "CFBundleName": "Turnraft",
    "CFBundleExecutable": "turnraft-desktop",
    "CFBundlePackageType": "APPL",
    "CFBundleShortVersionString": VERSION,
    "CFBundleVersion": VERSION,
}


def header(target):
    # Only the first 32 bytes of a thin Mach-O executable or a 64-bit ELF PIE.
    if target in (MAC, INTEL_MAC):
        cpu, subtype = (0x0100000C, 0) if target == MAC else (0x01000007, 3)
        return struct.pack("<8I", 0xFEEDFACF, cpu, subtype, 2, 19, 0x8D8, 0xA00085, 0)
    machine = 183 if target == LINUX else 62
    return struct.pack("<16sHHIQ", b"\x7fELF\x02\x01\x01", 3, machine, 1, 0x9CF00)


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


class VerifyPackageTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.folder = Path(tmp.name)
        self.source = self.folder / (PREFIX + "source.zip")
        with zipfile.ZipFile(self.source, "w") as archive:
            for name, data in DOCS.items():
                item = zipfile.ZipInfo(self.source.stem + "/" + name)
                item.create_system = 3
                item.external_attr = 0o100644 << 16
                archive.writestr(item, data)
        self.stamp = {
            "version": VERSION,
            "git_tree": TREE,
            "source": self.source.name,
            "sha256": digest(self.source),
        }

    def files(self, target):
        cli = header(target) + b"cli"
        files = {**DOCS, "BUILD.json": json.dumps(self.stamp).encode(), "turnraft": cli}
        if target in (MAC, INTEL_MAC):
            files[HELPER] = cli
            files[DESKTOP] = header(target) + b"desktop"
            files[PLIST] = plistlib.dumps(INFO)
        return files

    def package(self, target, files=None, extra=(), no_exec=None):
        root = PREFIX + target
        mac = target in (MAC, INTEL_MAC)
        path = self.folder / (root + (".zip" if mac else ".tar.gz"))
        entries = list((self.files(target) if files is None else files).items())
        entries.extend(extra)
        executables = {"turnraft", HELPER, DESKTOP} - {no_exec}
        output = zipfile.ZipFile(path, "w") if mac else tarfile.open(path, "w:gz")
        with output:
            for name, data in entries:
                mode = 0o755 if name in executables else 0o644
                member = root + "/" + name
                if mac:
                    item = zipfile.ZipInfo(member)
                    item.create_system = 3
                    bits = 0o120777 if data is None else 0o100000 | mode
                    item.external_attr = bits << 16
                    output.writestr(item, b"turnraft" if data is None else data)
                else:
                    item = tarfile.TarInfo(member)
                    item.mode = mode
                    if data is None:
                        item.type = tarfile.SYMTYPE
                        item.linkname = "turnraft"
                        data = b""
                    item.size = len(data)
                    output.addfile(item, io.BytesIO(data))
        return path

    def reject(self, target, files=None, extra=(), no_exec=None, **options):
        # Re-hash even malformed archives so the inner checks are exercised.
        path = self.package(target, files, extra, no_exec)
        with self.assertRaises(ValueError):
            verify(path, digest(path), target=target, **options)

    def test_all_targets_with_and_without_source(self):
        for target in (MAC, LINUX, INTEL_MAC, INTEL_LINUX):
            with self.subTest(target=target):
                path = self.package(target)
                self.assertEqual(verify(path, digest(path), target=target), self.stamp)
                stamp = verify(
                    path, digest(path), target=target, source=self.source, git_tree=TREE
                )
                self.assertEqual(stamp, self.stamp)

    def test_implicit_host_and_explicit_target(self):
        path = self.package(LINUX)
        with (
            patch("platform.system", return_value="Linux"),
            patch("platform.machine", return_value="aarch64"),
        ):
            self.assertEqual(verify(path, digest(path)), self.stamp)
        with self.assertRaises(ValueError):
            verify(path, digest(path), target=INTEL_LINUX)

    def test_archive_and_source_have_independent_checksums(self):
        path = self.package(MAC)
        for bad in ("", "0" * 64, self.stamp["sha256"]):
            with self.subTest(sha=bad), self.assertRaises(ValueError):
                verify(path, bad, target=MAC)
        self.reject(MAC, git_tree="a" * 40)
        renamed = self.folder / "renamed.zip"
        renamed.write_bytes(self.source.read_bytes())
        self.reject(MAC, source=renamed)
        with zipfile.ZipFile(self.source, "a") as archive:
            archive.writestr(self.source.stem + "/extra", b"unexpected")
        self.reject(LINUX, source=self.source)

    def test_reject_invalid_stamp(self):
        for field, value in (
            ("version", "1.2.4"),
            ("source", "../" + self.source.name),
            ("git_tree", "z" * 40),
            ("sha256", "f" * 63),
        ):
            with self.subTest(field=field):
                files = self.files(LINUX)
                files["BUILD.json"] = json.dumps({**self.stamp, field: value}).encode()
                self.reject(LINUX, files)
        stamp = json.dumps(self.stamp).encode()
        duplicate = stamp[:-1] + b", " + stamp[1:]
        for invalid in (b"{", b"[]", b"{}", duplicate):
            with self.subTest(invalid=invalid):
                self.reject(MAC, {**self.files(MAC), "BUILD.json": invalid})

    def test_reject_incomplete_package(self):
        for target in (MAC, LINUX):
            for name in self.files(target):
                with self.subTest(target=target, name=name):
                    files = self.files(target)
                    del files[name]
                    self.reject(target, files)

    def test_reject_unsafe_members_even_outside_required_files(self):
        for target in (MAC, LINUX):
            for name, data in (
                ("../escape", b""),
                ("docs/../../escape", b""),
                ("link", None),
            ):
                with self.subTest(target=target, name=name):
                    self.reject(target, extra=[(name, data)])
            with self.subTest(target=target, duplicate=True), warnings.catch_warnings():
                warnings.filterwarnings("ignore", "Duplicate name:", UserWarning)
                self.reject(target, extra=[("README.md", DOCS["README.md"])])

    def test_reject_missing_executable_permission(self):
        for target, name in (
            (LINUX, "turnraft"),
            (MAC, "turnraft"),
            (MAC, HELPER),
            (MAC, DESKTOP),
        ):
            with self.subTest(target=target, name=name):
                self.reject(target, no_exec=name)

    def test_reject_wrong_binary_format_architecture_and_type(self):
        for target, other in ((MAC, INTEL_MAC), (LINUX, INTEL_LINUX)):
            valid = header(target)
            offset = 12 if target == MAC else 16
            invalid_type = valid[:offset] + b"\x01" + valid[offset + 1 :]
            for bad in (b"", b"bad!" + valid[4:], header(other), invalid_type):
                with self.subTest(target=target, header=bad):
                    files = self.files(target)
                    files["turnraft"] = bad
                    if target == MAC:
                        files[HELPER] = bad
                    self.reject(target, files)
        self.reject(MAC, {**self.files(MAC), DESKTOP: header(INTEL_MAC)})

    def test_reject_different_helper_or_inconsistent_app_identity(self):
        self.reject(MAC, {**self.files(MAC), HELPER: header(MAC) + b"alt"})
        for invalid in (b"not a plist", b'<?xml version="1.0"?><plist>'):
            with self.subTest(invalid=invalid):
                self.reject(MAC, {**self.files(MAC), PLIST: invalid})
        for field in (
            "CFBundleExecutable",
            "CFBundleIdentifier",
            "CFBundleShortVersionString",
            "CFBundleVersion",
        ):
            with self.subTest(field=field):
                plist = plistlib.dumps({**INFO, field: "other"})
                self.reject(MAC, {**self.files(MAC), PLIST: plist})
