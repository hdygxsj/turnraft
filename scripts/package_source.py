"""Export and verify one Git tree, independent of the builder's working files."""

import argparse
import hashlib
import io
import re
import subprocess
import tempfile
import zipfile
from pathlib import Path

if __package__:
    from .check_source import ROOT, validate
else:
    from check_source import ROOT, validate


def snapshot(repo, staged=False):
    """Read Git objects directly. Never follow a checkout link or a smudge filter."""

    def git(*args, data=None):
        return subprocess.check_output(["git", *args], cwd=repo, input=data)

    if git("rev-parse", "--show-prefix").strip():
        raise ValueError("Run from a Turnraft repository root")
    tree = (
        git("write-tree") if staged else git("rev-parse", "--verify", "HEAD^{tree}")
    ).strip()
    entries = git("ls-tree", "-r", "-z", "--long", tree).split(b"\0")
    files = []
    seen = set()
    size = 0
    for record in entries[:-1]:
        header, path = record.split(b"\t", 1)
        mode, kind, oid, length = header.split()
        name = path.decode("utf-8")
        parts = name.lower().split("/")
        if (
            kind != b"blob"
            or mode not in (b"100644", b"100755")
            or not re.fullmatch(r"[\w.@+-]+(?:/[\w.@+-]+)*", name)
            or any(
                p
                in {
                    ".",
                    "..",
                    ".git",
                    ".turnraft",
                    "node_modules",
                    "__pycache__",
                    "target",
                }
                or p.startswith(".env")
                for p in parts
            )
            or name.lower().endswith(
                (".jsonl", ".log", ".sqlite", ".db", ".vscdb", ".pem", ".key")
            )
            or name.casefold() in seen
        ):
            raise ValueError(f"Unsupported release path or file type: {name!r}")
        seen.add(name.casefold())
        size += int(length)
        if size > 128 * 1024 * 1024:
            raise ValueError("Source tree exceeds 128 MiB. Check staged artifacts.")
        files.append((name, int(mode, 8), oid, int(length)))
    batch = io.BytesIO(
        git("cat-file", "--batch", data=b"".join(f[2] + b"\n" for f in files))
    )
    blobs = {}
    for name, mode, oid, length in files:
        if batch.readline().split() != [oid, b"blob", str(length).encode()]:
            raise ValueError(f"Unexpected Git object for {name}")
        content = batch.read(length)
        if batch.read(1) != b"\n" or content.startswith(
            b"version https://git-lfs.github.com/spec/"
        ):
            raise ValueError(f"Missing source content: {name}")
        blobs[name] = (mode, content)
    return tree.decode("ascii"), blobs


def write_archive(archive, prefix, blobs):
    # Stored entries, fixed timestamps and Unix mode bits make archives of
    # the same tree identical across OSes, time zones and zlib versions.
    with zipfile.ZipFile(archive, "w", compression=zipfile.ZIP_STORED) as output:
        for name, (mode, content) in sorted(blobs.items()):
            item = zipfile.ZipInfo(prefix + name, date_time=(1980, 1, 1, 0, 0, 0))
            item.create_system = 3
            item.external_attr = mode << 16
            output.writestr(item, content)
    with zipfile.ZipFile(archive) as check:
        if check.namelist() != [prefix + name for name in sorted(blobs)]:
            raise ValueError("Archive file list differs from Git tree")
        for name, (mode, content) in blobs.items():
            entry = check.getinfo(prefix + name)
            if entry.external_attr >> 16 != mode or check.read(entry) != content:
                raise ValueError(f"Archive verification failed: {name}")


def build(repo=ROOT, staged=False):
    tree, blobs = snapshot(repo, staged)
    output = repo / "target/dist"
    output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=output) as tmp:
        stage = Path(tmp)
        source = stage / "source"
        for name, (_, content) in blobs.items():
            path = source / name
            path.parent.mkdir(parents=True, exist_ok=True)
            with path.open("xb") as dest:
                dest.write(content)
        version = validate(source)
        if not re.fullmatch(r"\d+\.\d+\.\d+", version):
            raise ValueError("Expected a numeric Turnraft version")
        name = f"Turnraft-{version}-source"
        archive = stage / (name + ".zip")
        write_archive(archive, name + "/", blobs)
        with archive.open("rb") as stream:
            digest = hashlib.file_digest(stream, "sha256").hexdigest()
        checksum = stage / (archive.name + ".sha256")
        checksum.write_text(f"{digest}  {archive.name}\n", encoding="ascii")
        archive.replace(output / archive.name)
        checksum.replace(output / checksum.name)
    print(f"Verified {len(blobs)} files from Git tree {tree}")
    print(output / archive.name)
    print(output / checksum.name)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--index", action="store_true", help="export staged files instead of HEAD"
    )
    build(staged=parser.parse_args().index)
