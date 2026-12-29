"""Check Qoder CLI project discovery with an empty temporary profile, without sending a prompt."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import tempfile

from check_clients import PAIRS, sample


def check(cli, root, length):
    project = root / "book store 中文 🚤"
    if length:
        parent = root / ("book" * 24)
        project = parent / ("s" * (length - len(str(parent).encode("utf-16-le")) // 2 - 1))
        assert len(str(project).encode("utf-16-le")) == length * 2
    project.mkdir(parents=True)
    alias = root / "alias"
    alias.symlink_to(project, target_is_directory=True)
    profile = root / "work profile"
    profile.mkdir()
    source = root / "codex"
    session, path = sample(source, alias)
    original = path.read_bytes()
    env = dict(HOME=str(root), TMPDIR=str(root) + "/", CODEX_HOME=str(source),
               QODER_CONFIG_DIR=str(profile), LANG="en_US.UTF-8", PATH=os.environ["PATH"],
               HTTP_PROXY="http://127.0.0.1:1", HTTPS_PROXY="http://127.0.0.1:1")

    def run(*args):
        return subprocess.check_output(args, env=env, cwd=alias, stdin=subprocess.DEVNULL,
                                       text=True, timeout=20)

    def preview():
        return json.loads(run(cli, "preview", "codex:" + session, "--json"))

    if length > 200:
        assert "qoder-cli" in preview()["project_required"]
        assert not (profile / "projects").exists()
        run("qodercli", "--list-sessions")
    assert "qoder-cli" in preview()["targets"]
    args = [cli, "copy", "codex:" + session, "--to", "qoder-cli", "--json"]
    plan = json.loads(run(*args, "--dry-run"))
    copy = json.loads(run(*args, "--review", plan["review"]["token"]))
    listing = run("qodercli", "--list-sessions")
    assert copy["id"] in listing and PAIRS[0][1] in listing, "Missing copy in Qoder CLI"
    assert path.read_bytes() == original and Path(copy["project"]) == alias
    print("Qoder CLI listed the copied ID and title via a symlink,", length or "emoji", "case")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("cli", type=Path)
    options = parser.parse_args()
    for length in (0, 200, 201, 260):
        with tempfile.TemporaryDirectory() as tmp:
            check(options.cli.resolve(), Path(tmp).resolve(), length)
