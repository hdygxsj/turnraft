"""Exercise project and selected Codex list refresh with isolated data.

Uses an installed Codex CLI with a loopback-only provider. No turn is sent.
"""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
from time import perf_counter
from uuid import uuid4


def check(binary, home):
    store = home / ".codex"
    project = home / "bookstore"
    other = project / "other"
    source = home / ".claude/projects/library"
    for folder in (store, other, source):
        folder.mkdir(parents=True)
    env = dict(HOME=str(home), CODEX_HOME=str(store), PATH=os.environ["PATH"],
               HTTP_PROXY="http://127.0.0.1:1", HTTPS_PROXY="http://127.0.0.1:1",
               LANG="en_US.UTF-8")
    (store / "config.toml").write_text(
        'model_provider="sample"\n[model_providers.sample]\nname="Local"\n'
        'wire_api="responses"\nbase_url="http://127.0.0.1:1/v1"\n'
    )

    def cli(*args):
        reply = subprocess.check_output([binary, *args, "--json"], cwd=home, env=env, timeout=60)
        if args[0] == "codex-check":
            assert b"private-marker" not in reply and str(project).encode() not in reply
        return json.loads(reply)

    # An existing index should not need a backfill at first server startup.
    cli("codex-check", "codex:" + str(uuid4()))
    for index in range(116):
        path = project if index < 115 else other
        line = dict(type="user", cwd=str(path), uuid=str(uuid4()),
                    message=dict(role="user", content=f"private-marker {index}"))
        (source / f"{uuid4()}.jsonl").write_text(json.dumps(line) + "\n")
    files = {}
    ids = []
    for path in [project, other]:
        receipts = cli("copy-project", path, "--from", "claude", "--to", "codex")["results"]
        assert len(receipts) == (115 if path == project else 1)
        for row in receipts:
            receipt = row["receipt"]
            file = Path(receipt["path"])
            ids.append("codex:" + receipt["id"])
            files[file] = file.read_bytes()

    def expect(args, keys, listed, attempted):
        start = perf_counter()
        data = cli("codex-check", *args)
        duration = perf_counter() - start
        assert set(data) == set(keys)
        seen = {k for k, v in data.items() if v["status"] == "listed"}
        pending = {k for k, v in data.items() if v["status"] == "unindexed"}
        touched = {k for k, v in data.items() if v["refresh_attempted"]}
        assert seen == set(listed), (len(seen), len(listed), list(data.values())[:2])
        assert pending == set(keys) - seen
        assert touched == set(attempted), (len(touched), len(attempted))
        print(f"{len(keys)} threads, {len(seen)} listed, {len(touched)} refreshed, {duration:.2f}s")

    keys = ids[:-1]
    scope = ["--project", project]
    expect(scope, keys, [], [])
    expect([*keys[:3], "--refresh"], keys[:3], keys[:3], keys[:3])
    expect(scope, keys, keys[:3], [])
    expect([*scope, "--refresh"], keys, keys, keys[3:])
    expect([*scope, "--refresh"], keys, keys, [])
    expect(["--project", other], ids[-1:], [], [])
    assert set((store / "sessions").rglob("*.jsonl")) == set(files)
    assert all(file.read_bytes() == original for file, original in files.items())
    print("Exact project, selective refresh, repeat and byte preservation passed")


if __name__ == "__main__":
    cli = Path(sys.argv[1] if len(sys.argv) > 1 else "target/debug/turnraft").resolve()
    with tempfile.TemporaryDirectory(prefix="turnraft-project-") as temp:
        check(cli, Path(temp).resolve())
