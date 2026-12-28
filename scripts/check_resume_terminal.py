"""Opt-in PTY check with the installed Codex CLI and a synthetic profile.

Renders the two copied turns. No prompt, shell startup files or real credentials
are supplied. The model provider points to a closed local port.
"""

import contextlib
import fcntl
import json
import os
from pathlib import Path
import pty
import re
import select
import signal
import struct
import subprocess
import sys
import tempfile
import termios
import time

from check_clients import sample


def inspect_tui(args, home, env):
    child, fd = pty.fork()
    if child == 0:
        try:
            os.chdir(home)
            fcntl.ioctl(0, termios.TIOCSWINSZ, struct.pack("HHHH", 52, 144, 0, 0))
            os.execve(args[0], args, env)
        finally:
            os._exit(127)

    data = bytearray()
    try:
        end = time.monotonic() + 20
        while time.monotonic() < end and len(data) < 2_000_000:
            if not select.select([fd], [], [], 0.25)[0]:
                continue
            try:
                chunk = os.read(fd, 65536)
            except OSError:
                break
            if not chunk:
                break
            data.extend(chunk)
            if b"\x1b[6n" in chunk:
                # Answer only the cursor position query, never approval prompts.
                os.write(fd, b"\x1b[1;1R")
            text = re.sub(
                r"\x1b\[[\d;:?]*[ -/]*[@-~]", "", data.decode("utf-8", "replace")
            )
            compact = "".join(text.split())
            if all(
                marker in compact
                for marker in (
                    "SUNSET-74",
                    "Whichcolorgoeswithit?",
                    "projectcoloristeal.",
                )
            ):
                return
        raise RuntimeError("The Codex TUI did not show both copied turns")
    finally:
        with contextlib.suppress(ProcessLookupError):
            os.killpg(child, signal.SIGTERM)
        os.close(fd)
        for _ in range(40):
            if os.waitpid(child, os.WNOHANG)[0]:
                break
            time.sleep(0.05)
        else:
            with contextlib.suppress(ProcessLookupError):
                os.killpg(child, signal.SIGKILL)
            os.waitpid(child, 0)


def check(cli, root):
    home, project, profile = root / "home", root / "book store", root / "work profile"
    project.mkdir()
    (home / ".claude").mkdir(parents=True)
    env = dict(
        HOME=str(home),
        CODEX_HOME=str(profile),
        PATH=os.environ["PATH"],
        TERM="xterm-256color",
        LANG="en_US.UTF-8",
        HTTP_PROXY="http://127.0.0.1:1",
        HTTPS_PROXY="http://127.0.0.1:1",
        NO_PROXY="127.0.0.1,localhost",
    )
    session, source = sample(profile, project)
    original = source.read_bytes()
    (profile / "config.toml").write_text(
        'model="gpt-5.4"\nmodel_provider="loopback"\ncheck_for_update_on_startup=false\n'
        f'[projects.{json.dumps(str(project))}]\ntrust_level="trusted"\n'
        '[model_providers.loopback]\nname="Local"\nwire_api="responses"\n'
        'base_url="http://127.0.0.1:1/v1"\n',
        encoding="utf8",
    )

    def run(*args):
        return json.loads(
            subprocess.check_output(
                [cli, *args, "--json"], env=env, cwd=home, timeout=15
            )
        )

    claude = run("copy", "codex:" + session, "--to", "claude")
    copied = run("copy", "claude:" + claude["id"], "--to", "codex")
    key = "codex:" + copied["id"]
    review = run("resume", key)
    if (
        Path(review["storage"]) != profile
        or Path(review["project"]) != project
        or copied["id"] == session
    ):
        raise RuntimeError("Wrong session, profile or project")
    print(
        subprocess.check_output(
            [review["program"], "--version"], text=True, env=env, cwd=home, timeout=10
        ).strip()
    )
    inspect_tui([str(cli), "resume", key, "--review", review["token"]], home, env)
    if source.read_bytes() != original:
        raise RuntimeError("Source conversation changed")
    print("Codex TUI displayed both copied turns from the selected non-default profile")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as tmp:
        check(Path(sys.argv[1]).resolve(), Path(tmp).resolve())
