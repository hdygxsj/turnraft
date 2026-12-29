"""Build and verify a local, ad-hoc signed macOS archive. Never publishes."""

import hashlib
import json
import os
import platform
import re
import shutil
import subprocess
import tempfile
from pathlib import Path

from check_source import ROOT, check_docs, validate


def run(*args, **kwargs):
    subprocess.run(args, cwd=ROOT, check=True, **kwargs)


def compiler_env():
    # Rust embeds dependency source locations in panic messages. Keep builder
    # home paths out of both binaries, including when HOME contains spaces.
    env = os.environ.copy()
    key = "CARGO_ENCODED_RUSTFLAGS"
    flags = env[key].split("\x1f") if env.get(key) else env.get("RUSTFLAGS", "").split()
    flags.extend(
        [
            f"--remap-path-prefix={Path.home()}=/builder",
            f"--remap-path-prefix={ROOT}=/turnraft",
        ]
    )
    env[key] = "\x1f".join(flags)
    return env


def build():
    if platform.system() != "Darwin":
        raise SystemExit("Packaging requires macOS")
    version = validate()
    metadata = subprocess.check_output(
        ["cargo", "metadata", "--locked", "--format-version", "1", "--no-deps"],
        cwd=ROOT,
    )
    target = Path(json.loads(metadata)["target_directory"])
    output = target / "dist"
    output.mkdir(parents=True, exist_ok=True)
    name = f"Turnraft-{version}-macos-{platform.machine()}"
    run(
        "cargo",
        "build",
        "--release",
        "--workspace",
        "--locked",
        "--features",
        "turnraft-desktop/custom-protocol",
        env=compiler_env(),
    )
    run("cargo", "tauri", "bundle", "--bundles", "app", "--ci", "--no-sign")
    release = target / "release"
    with tempfile.TemporaryDirectory(dir=output) as tmp:
        stage = Path(tmp)
        folder = stage / name
        folder.mkdir()
        app = folder / "Turnraft.app"
        run("ditto", release / "bundle/macos/Turnraft.app", app)
        run("codesign", "--force", "--sign", "-", app)
        shutil.copy2(release / "turnraft", folder)
        for file in [
            "LICENSE",
            "SECURITY.md",
            "CONTRIBUTING.md",
            "pricing.json",
            "ui/icons/LICENSE.txt",
        ]:
            dest = folder / file
            dest.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(ROOT / file, dest)
        # Only distribute documented assets. Do not sweep logs, draft screenshots
        # or local pet imports into a release.
        files = set()
        for doc in ["docs/guide.md", "docs/bridge.md", "docs/linux.md", "README.md", "README.en.md"]:
            source = ROOT / doc
            files.add(source)
            for ref in re.findall(r"\]\(([^)\s]+\.png)\)", source.read_text()):
                files.add(source.parent / ref)
        kit = ROOT / "skills/turnraft-pet"
        files.update(
            kit / name
            for name in [
                "SKILL.md",
                "GAMEPLAY.md",
                "agents/openai.yaml",
                "assets/example/pet.json",
                "assets/example/spritesheet.png",
                "assets/gameplay.json",
                "scripts/draw.mjs",
            ]
        )
        for src in files:
            dest = folder / src.relative_to(ROOT)
            dest.parent.mkdir(parents=True, exist_ok=True)
            if src.is_symlink() or not src.resolve().is_relative_to(ROOT):
                raise ValueError(f"Unexpected release input {src.name}")
            shutil.copyfile(src, dest)
        archive = stage / (name + ".zip")
        run("ditto", "-c", "-k", "--keepParent", "--norsrc", folder, archive)
        extracted = stage / "unpacked"
        run("ditto", "-x", "-k", archive, extracted)
        unpacked = extracted / name
        packaged = unpacked / "Turnraft.app"
        run("codesign", "--verify", "--deep", "--strict", packaged)
        check_docs(unpacked)
        for binary in (
            unpacked / "turnraft",
            packaged / "Contents/MacOS/turnraft-desktop",
        ):
            if os.fsencode(Path.home()) + b"/" in binary.read_bytes():
                raise ValueError(f"Builder home directory embedded in {binary.name}")
        app_version = subprocess.check_output(
            [
                "plutil",
                "-extract",
                "CFBundleShortVersionString",
                "raw",
                packaged / "Contents/Info.plist",
            ],
            text=True,
        ).strip()
        home = stage / "home"
        home.mkdir()
        report = json.loads(
            subprocess.check_output(
                [unpacked / "turnraft", "doctor", "--json"],
                env={"HOME": str(home), "PATH": "/usr/bin:/bin"},
                timeout=20,
            )
        )
        if (
            app_version != version
            or report["version"] != version
            or any(home.iterdir())
        ):
            raise ValueError("Unexpected package version or writes during doctor")
        run("bash", ROOT / "scripts/check_copy.sh", unpacked / "turnraft")
        with archive.open("rb") as stream:
            digest = hashlib.file_digest(stream, "sha256").hexdigest()
        checksum = stage / (archive.name + ".sha256")
        checksum.write_text(f"{digest}  {archive.name}\n")
        archive.replace(output / archive.name)
        checksum.replace(output / checksum.name)
        print(output / archive.name)
        print(output / checksum.name)


if __name__ == "__main__":
    build()
