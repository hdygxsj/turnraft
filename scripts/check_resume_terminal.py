"""Opt-in PTY check with installed native clients and a synthetic profile.

Renders the two copied turns. No prompt, shell startup files or real credentials
are supplied. The model provider points to a closed local port.
"""

import argparse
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
import tempfile
import termios
import time

from check_clients import PAIRS, sample


def inspect_tui(args, home, env, agent):
    child, fd = pty.fork()
    if child == 0:
        try:
            os.chdir(home)
            fcntl.ioctl(0, termios.TIOCSWINSZ, struct.pack("HHHH", 54, 156, 0, 0))
            os.execve(args[0], args, env)
        finally:
            os._exit(127)

    data = bytearray()
    try:
        end = time.monotonic() + 20
        rendered = None
        while time.monotonic() < end and len(data) < 2_000_000:
            if rendered and time.monotonic() - rendered > 0.75:
                return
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
            if b"\x1b[?6n" in chunk:
                os.write(fd, b"\x1b[?1;1R")
            text = re.sub(
                r"\x1b\[[\d;:?]*[ -/]*[@-~]", "", data.decode("utf-8", "replace")
            )
            compact = "".join(text.split())
            if agent == "opencode" and re.search(r"Model.{1,256}isnotvalid", compact):
                raise RuntimeError("OpenCode rejected the copied model")
            if not rendered and all("".join(line.split()) in compact for _, line in PAIRS):
                # Keep reading for late warnings after the first render.
                rendered = time.monotonic()
        raise RuntimeError(f"{agent} did not display both copied turns and stay open")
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


def check(cli, root, agent, long_project=False):
    home, profile = root / "home", root / "work profile"
    parent = root / ("nested-" * 18) / ("shelf-" * 17) if long_project else root
    project = parent / "book store 中文 🚤"
    project.mkdir(parents=True)
    home.mkdir()
    claude = root / "claude profile"
    claude.mkdir()
    data = root / "work data"
    env = dict(
        HOME=str(home),
        CODEX_HOME=str(profile),
        CLAUDE_CONFIG_DIR=str(claude),
        CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC="1",
        ANTHROPIC_BASE_URL="http://127.0.0.1:1",
        ANTHROPIC_AUTH_TOKEN="fixture",
        DISABLE_AUTOUPDATER="1",
        XDG_DATA_HOME=str(data),
        XDG_CONFIG_HOME=str(root / "work config"),
        OPENCODE_DISABLE_AUTOUPDATE="1",
        OPENCODE_DISABLE_MODELS_FETCH="1",
        OPENCODE_DISABLE_DEFAULT_PLUGINS="1",
        OPENCODE_DISABLE_LSP_DOWNLOAD="1",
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
        f'[projects.{json.dumps(str(project), ensure_ascii=False)}]\ntrust_level="trusted"\n'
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

    def copy_reviewed(key, target, *flags):
        args = ["copy", key, "--to", target, "--skip-sensitive", *flags]
        preview = run(*args, "--dry-run")
        assert preview["would_create"] and preview["review"]["options"]["skip_sensitive"]
        receipt = run(*args, "--review", preview["review"]["token"])
        assert receipt["created"] and receipt["app"] == target
        return receipt

    storage = profile
    source_key = "codex:" + session
    if agent == "codex":
        interim = copy_reviewed(source_key, "claude", "--if-new")
        source_key = "claude:" + interim["id"]
    elif agent == "claude":
        storage = claude
        settings = dict(
            theme="dark", hasCompletedOnboarding=True, lastOnboardingVersion="2.1.86",
            projects={str(project): dict(hasTrustDialogAccepted=True, hasCompletedProjectOnboarding=True)},
        )
        (claude / ".claude.json").write_text(json.dumps(settings), encoding="utf8")
    else:
        storage = data / "opencode/opencode.db"
        provider = dict(
            npm="@ai-sdk/openai-compatible", name="Local",
            options=dict(baseURL="http://127.0.0.1:1/v1", apiKey="fixture"),
            models=dict(fixture=dict(name="fixture", attachment=True)),
        )
        config = dict(
            enabled_providers=["local"], model="local/fixture", small_model="local/fixture",
            provider=dict(local=provider), permission={"*": "deny"},
        )
        (project / "opencode.json").write_text(json.dumps(config), encoding="utf8")
        version = subprocess.check_output(
            ["opencode", "--version"], env=env, cwd=project, timeout=10, text=True
        ).strip()
        if not version.startswith("1."):
            raise RuntimeError("This terminal fixture requires OpenCode 1.x")
        listing = subprocess.check_output(
            ["opencode", "session", "list", "--format", "json"],
            cwd=project, env=env, timeout=15, stdin=subprocess.DEVNULL,
        )
        if listing.strip() and json.loads(listing) != []:
            raise RuntimeError("Expected an empty OpenCode profile")
    copied = copy_reviewed(source_key, agent)
    if agent == "claude" and long_project:
        # Simulate a pre-fix directory without changing any transcript bytes.
        old = Path(copied["path"])
        misplaced = old.parent.parent / "former-project" / old.name
        misplaced.parent.mkdir()
        old.rename(misplaced)
        history = misplaced.read_bytes()
        batch = ["copy-project", str(project), "--from", "codex", "--to", agent, "--misplaced-only"]
        plan = run(*batch, "--dry-run")
        assert plan["selected"] == [source_key]
        report = run(*batch, "--review", plan["review"]["token"])
        copied = report["results"][0]["receipt"]
        assert Path(copied["path"]).parent == old.parent and copied["id"] != old.stem
        assert misplaced.read_bytes() == history and not old.exists()
        print("Claude Code replacement created in the reviewed project folder")
    key = agent + ":" + copied["id"]
    review = run("resume", key)
    if agent == "claude":
        assert review["project_folder"] == "matched"
        run("copy-check", key, "--require-project-folder", "--require-intact")
    if (
        Path(review["storage"]) != storage
        or Path(review["project"]) != project
        or copied["id"] == session
    ):
        raise RuntimeError("Wrong session, profile or project")
    print(
        subprocess.check_output(
            [review["program"], "--version"], text=True, env=env, cwd=home, timeout=10
        ).strip()
    )
    inspect_tui([str(cli), "resume", key, "--review", review["token"]], home, env, agent)
    if agent == "codex":
        config = profile / "config.toml"
        original_config = config.read_text(encoding="utf8")
        other = original_config.replace("loopback", "other").replace("127.0.0.1:1/", "127.0.0.1:2/")
        config.write_text(other, encoding="utf8")
        named = profile / "office.config.toml"
        named.write_text(original_config, encoding="utf8")
        copied = copy_reviewed(source_key, "codex", "--profile", "office")
        key = "codex:" + copied["id"]
        missing = run("resume", key)["codex"]
        assert missing["provider_missing"] and missing["recorded_provider"] == "loopback"
        args = ["resume", key, "--profile", "office"]
        plan = run(*args)
        route = plan["codex"]
        assert route["recorded_provider"] == route["configured_provider"] == "loopback"
        assert not route["provider_missing"] and route["recorded_origin"] == "http://127.0.0.1:1"
        inspect_tui([str(cli), *args, "--review", plan["token"]], home, env, agent)
        assert config.read_text(encoding="utf8") == other
        assert named.read_text(encoding="utf8") == original_config
        print("Codex TUI recovered the original provider via a one-off named profile")
    if source.read_bytes() != original:
        raise RuntimeError("Source conversation changed")
    print(f"{agent} TUI displayed both copied turns from the selected non-default profile")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("cli", type=Path)
    clients = ("codex", "claude", "opencode")
    parser.add_argument("--agent", choices=(*clients, "all"), default="codex")
    parser.add_argument("--long-project", action="store_true",
                        help="Exercise Claude Code npm project shortening beyond 200 UTF-16 units")
    options = parser.parse_args()
    if options.long_project and options.agent != "claude":
        parser.error("--long-project requires --agent claude")
    for agent in clients if options.agent == "all" else (options.agent,):
        with tempfile.TemporaryDirectory() as tmp:
            check(options.cli.resolve(), Path(tmp).resolve(), agent, options.long_project)
