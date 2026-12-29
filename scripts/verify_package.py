"""Check a Turnraft package against a trusted digest without extracting or running it."""

import argparse
import hashlib
import json
import platform
import plistlib
import re
import stat
import tarfile
import zipfile
from pathlib import Path
from xml.parsers.expat import ExpatError

TARGETS = ("macos-arm64", "macos-x86_64", "linux-aarch64-cli", "linux-x86_64-cli")
CONTENTS = "Turnraft.app/Contents/"
DESKTOP = CONTENTS + "MacOS/turnraft-desktop"
HELPER = CONTENTS + "Helpers/turnraft"
PLIST = CONTENTS + "Info.plist"


def local_target():
    system, arch = platform.system(), platform.machine().lower()
    if system == "Darwin":
        return "macos-" + arch
    if system == "Linux":
        return "linux-" + arch + "-cli"
    raise ValueError(
        "Unsupported host. Use --target to check a package for another machine."
    )


def check_digest(stream, expected, label):
    if not re.fullmatch(r"[0-9a-fA-F]{64}", expected):
        raise ValueError(f"Expected a 64-digit SHA-256 for {label}")
    if hashlib.file_digest(stream, "sha256").hexdigest() != expected.lower():
        raise ValueError(f"SHA-256 mismatch for {label}")


def entries(archive):
    if isinstance(archive, zipfile.ZipFile):
        for item in archive.infolist():
            mode = item.external_attr >> 16
            if item.orig_filename != item.filename or (
                stat.S_IFMT(mode)
                and not (stat.S_ISDIR(mode) if item.is_dir() else stat.S_ISREG(mode))
            ):
                raise ValueError("Unexpected ZIP entry type")
            yield item.filename, item.is_dir(), mode, item.file_size, item
    else:
        for item in archive:
            if not (item.isdir() or item.isreg()) or item.issparse():
                raise ValueError("Unexpected tar entry type")
            yield item.name, item.isdir(), item.mode, item.size, item


def unique_object(pairs):
    obj = dict(pairs)
    if len(obj) != len(pairs):
        raise ValueError("Duplicate key in BUILD.json")
    return obj


def check_executable(header, target):
    # Check the CPU in each executable, not just the filename or build stamp.
    intel = "x86_64" in target
    if target.startswith("macos"):
        cpu = 0x01000007 if intel else 0x0100000C
        ok = (
            header[:4] == b"\xcf\xfa\xed\xfe"
            and int.from_bytes(header[4:8], "little") == cpu
            and int.from_bytes(header[12:16], "little") == 2
        )
    else:
        ok = (
            header[:6] == b"\x7fELF\x02\x01"
            and int.from_bytes(header[16:18], "little") in (2, 3)
            and int.from_bytes(header[18:20], "little") == (62 if intel else 183)
        )
    if len(header) < 32 or not ok:
        raise ValueError(f"Unexpected executable format or architecture for {target}")


def inspect_archive(archive, folder, target):
    mac = target.startswith("macos")
    binaries = {"turnraft", HELPER, DESKTOP} if mac else {"turnraft"}
    required = binaries | {"BUILD.json", "README.md", "LICENSE", "pricing.json"}
    if mac:
        required.add(PLIST)
    seen, data = set(), {}
    total = 0
    read = archive.open if mac else archive.extractfile
    for name, directory, mode, size, entry in entries(archive):
        if directory:
            name = name.removesuffix("/")
        parts = name.split("/")
        if (
            parts[0] != folder
            or (len(parts) == 1 and not directory)
            or any(s in (".", "..") or not re.fullmatch(r"[\w.@+-]+", s) for s in parts)
            or name.casefold() in seen
        ):
            raise ValueError("Unexpected or duplicate archive path")
        seen.add(name.casefold())
        total += size
        if len(seen) > 4096 or size < 0 or total > 384 * 1024 * 1024:
            raise ValueError("Package exceeds inspection limits")
        path = "/".join(parts[1:])
        if directory or path not in required:
            continue
        required.remove(path)
        with read(entry) as stream:
            if path in binaries:
                if not mode & 0o100:
                    raise ValueError("Missing executable permission")
                header = stream.read(32)
                check_executable(header, target)
                if mac and path != DESKTOP:
                    digest = hashlib.sha256(header)
                    for chunk in iter(lambda: stream.read(1024 * 1024), b""):
                        digest.update(chunk)
                    data[path] = digest.digest()
            elif path in ("BUILD.json", PLIST):
                if size > 65536:
                    raise ValueError("Oversized package metadata")
                data[path] = stream.read()
    if required:
        raise ValueError("Missing package files: " + ", ".join(sorted(required)))
    if mac and data[HELPER] != data["turnraft"]:
        raise ValueError("Bundled CLI differs from standalone CLI")
    return data


def verify(
    path: Path,
    sha256: str,
    *,
    source: Path | None = None,
    git_tree: str | None = None,
    target: str | None = None,
):
    target = target or local_target()
    if target not in TARGETS:
        raise ValueError(f"Unsupported target {target}")
    suffix = ".zip" if target.startswith("macos") else ".tar.gz"
    match = re.fullmatch(
        r"Turnraft-([0-9]+\.[0-9]+\.[0-9]+)-" + re.escape(target + suffix), path.name
    )
    if not match:
        raise ValueError(f"Expected a Turnraft {target} package ending in {suffix}")
    version = match[1]
    try:
        # Compare the digest first and reuse this open file for inspection.
        with path.open("rb") as stream:
            check_digest(stream, sha256, path.name)
            stream.seek(0)
            package = (
                zipfile.ZipFile(stream)
                if suffix == ".zip"
                else tarfile.open(fileobj=stream, mode="r|gz")
            )
            with package:
                data = inspect_archive(package, path.name.removesuffix(suffix), target)
        stamp = json.loads(data["BUILD.json"], object_pairs_hook=unique_object)
        if (
            not isinstance(stamp, dict)
            or not all(isinstance(s, str) for s in stamp.values())
            or stamp.get("version") != version
            or stamp.get("source") != f"Turnraft-{version}-source.zip"
            or not re.fullmatch(r"[a-f0-9]{40}", stamp.get("git_tree", ""))
            or not re.fullmatch(r"[a-f0-9]{64}", stamp.get("sha256", ""))
        ):
            raise ValueError("Invalid or mismatched BUILD.json")
        if PLIST in data:
            info = plistlib.loads(data[PLIST])
            if (
                not isinstance(info, dict)
                or info.get("CFBundleShortVersionString") != version
                or info.get("CFBundleVersion") != version
                or info.get("CFBundleIdentifier") != "dev.turnraft.desktop"
                or info.get("CFBundleExecutable") != "turnraft-desktop"
            ):
                raise ValueError("Unexpected application identity or version")
        if git_tree is not None and stamp["git_tree"] != git_tree:
            raise ValueError("Package does not match the selected Git tree")
        if source is not None:
            if source.name != stamp["source"]:
                raise ValueError("Source filename does not match BUILD.json")
            with source.open("rb") as stream:
                check_digest(stream, stamp["sha256"], source.name)
    except (
        tarfile.TarError,
        zipfile.BadZipFile,
        EOFError,
        ExpatError,
        plistlib.InvalidFileException,
    ) as e:
        raise ValueError("Invalid archive or application metadata") from e
    return stamp


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("package", type=Path)
    parser.add_argument(
        "--sha256", required=True, help="package SHA-256 from a trusted build summary"
    )
    parser.add_argument(
        "--source", type=Path, help="also compare the downloaded source ZIP"
    )
    parser.add_argument("--git-tree", help="also compare the expected Git tree ID")
    parser.add_argument(
        "--target", choices=TARGETS, help="default: local OS and architecture"
    )
    args = parser.parse_args()
    try:
        stamp = verify(
            args.package,
            args.sha256,
            source=args.source,
            git_tree=args.git_tree,
            target=args.target,
        )
    except (ValueError, OSError) as exc:
        parser.error(str(exc))
    print(f"Verified {args.package.name} against the supplied SHA-256")
    print(
        f"Git tree {stamp['git_tree']}"
        + (" (matched)" if args.git_tree else " (declared)")
    )
    print(
        f"{stamp['source']}  {stamp['sha256']}"
        + (" (matched)" if args.source else " (declared)")
    )
