"""Export and verify one Git tree, independent of the builder's working files."""

import argparse
import hashlib
import io
import json
import os
import platform
import re
import shutil
import subprocess
import sys
import tempfile
import zipfile
from contextlib import contextmanager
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
            or name.casefold() == "build.json"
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


def prepare(source, blobs, tree, output, expected):
    # Both archive and native builds start with precisely these Git blobs.
    # Never reuse a directory: Tauri embeds even unreferenced files under ui/.
    source.mkdir(mode=0o700)
    for name, (mode, content) in blobs.items():
        path = source / name
        path.parent.mkdir(parents=True, exist_ok=True)
        with path.open("xb") as dest:
            dest.write(content)
        path.chmod(mode & 0o777)
    version = validate(source)
    if not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", version):
        raise ValueError("Expected a numeric Turnraft version")
    name = f"Turnraft-{version}-source"
    archive = output / (name + ".zip")
    write_archive(archive, name + "/", blobs)
    with archive.open("rb") as stream:
        digest = hashlib.file_digest(stream, "sha256").hexdigest()
    if expected is not None and expected != digest:
        raise ValueError("Source archive differs from the expected SHA-256")
    checksum = output / (archive.name + ".sha256")
    checksum.write_text(f"{digest}  {archive.name}\n", encoding="ascii")
    # Kept outside the source ZIP, so the digest never covers itself.
    with (source / "BUILD.json").open("x", encoding="utf-8") as info:
        json.dump(
            {
                "version": version,
                "git_tree": tree,
                "source": archive.name,
                "sha256": digest,
            },
            info,
            indent=2,
        )
        info.write("\n")
    return archive, checksum


def native_package(repo, source):
    system = platform.system()
    if system == "Darwin":
        command = [sys.executable, "-B", "scripts/package_macos.py", "--prepared"]
    elif system == "Linux":
        command = ["bash", "scripts/package_linux.sh", "--prepared"]
    else:
        raise ValueError("Native packaging requires macOS or Linux")
    env = os.environ.copy()
    target = Path(env.get("CARGO_TARGET_DIR") or "target")
    env["CARGO_TARGET_DIR"] = str((repo / target).resolve())
    subprocess.run(command, cwd=source, env=env, check=True)


@contextmanager
def workspace(output, native):
    # The source path is part of --remap-path-prefix. A new random path on
    # every build invalidates the Cargo cache for all dependencies. Never
    # reuse, overwrite or remove a staging directory from another run.
    if native:
        path = output / "native-stage"
        try:
            path.mkdir(mode=0o700)
        except FileExistsError:
            pass
        else:
            try:
                yield path
            finally:
                shutil.rmtree(path)
            return
    with tempfile.TemporaryDirectory(dir=output) as tmp:
        yield Path(tmp)


def build(repo=ROOT, staged=False, *, native=False, directory=None, expected=None):
    if directory is not None and native:
        raise ValueError("Choose either a prepared directory or a native package")
    tree, blobs = snapshot(repo, staged)
    output = repo / "target/dist"
    output.mkdir(parents=True, exist_ok=True)
    with workspace(output, native) as stage:
        source = stage / "source"
        archive, checksum = prepare(source, blobs, tree, stage, expected)
        if directory is not None:
            if directory.exists() or directory.is_symlink():
                raise FileExistsError("Choose a build path that does not already exist")
            source.rename(directory)
        if native:
            native_package(repo, source)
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
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument(
        "--native",
        action="store_true",
        help="also package the native app or CLI from this tree",
    )
    mode.add_argument(
        "--prepare",
        type=Path,
        metavar="DIR",
        help="also stage an isolated native build in a new directory",
    )
    parser.add_argument(
        "--expect-sha256",
        help="require this exact source archive SHA-256 before building",
    )
    args = parser.parse_args()
    build(
        staged=args.index,
        native=args.native,
        directory=args.prepare,
        expected=args.expect_sha256,
    )
