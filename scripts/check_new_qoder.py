"""Exercise direct New Qoder writes in an empty copy of the installed schema.

The explicitly selected database is opened read-only. Only schema definitions
are queried. All data, including the conversation and CLI homes, is temporary.
"""
import argparse
import json
import os
from contextlib import closing
from pathlib import Path
import sqlite3
import subprocess
import tempfile
import uuid


def empty_schema(source, db):
    with closing(sqlite3.connect(source.as_uri() + "?mode=ro", uri=True)) as original:
        original.execute("PRAGMA query_only=ON")
        original.execute("BEGIN")
        shadow = {
            name for _, name, kind, *_ in original.execute("PRAGMA table_list")
            if kind == "shadow"
        }
        definitions = original.execute(
            """SELECT name, sql FROM sqlite_schema WHERE sql IS NOT NULL
               AND name NOT GLOB 'sqlite_*'
               ORDER BY CASE type WHEN 'table' THEN 1 WHEN 'index' THEN 2
                         WHEN 'view' THEN 3 WHEN 'trigger' THEN 4 END"""
        )
        for name, sql in definitions:
            if name not in shadow:
                db.execute(sql)
    db.commit()
    for table in ("chat_sessions", "chat_session_messages", "workspaces"):
        if db.execute(f"SELECT 1 FROM {table} LIMIT 1").fetchone():
            raise RuntimeError("Expected a clean fixture")


def check_claude(home, project, session, result_order):
    from check_clients import capture_requests

    question = "Check the six fixture results."
    with capture_requests() as (requests, endpoint):
        env = dict(HOME=str(home), CLAUDE_CONFIG_DIR=str(home / ".claude"),
                   PATH=os.environ["PATH"], LANG="en_US.UTF-8", ANTHROPIC_BASE_URL=endpoint,
                   ANTHROPIC_API_KEY="local-test", CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC="1",
                   HTTP_PROXY="http://127.0.0.1:1", HTTPS_PROXY="http://127.0.0.1:1",
                   NO_PROXY="127.0.0.1,localhost")
        subprocess.run(
            ["claude", "--resume", session, "-p", question, "--tools", "", "--strict-mcp-config"],
            env=env, cwd=project, capture_output=True, timeout=40, check=False,
        )
    messages = next((req["messages"] for req in requests
                     if "messages" in req and question in json.dumps(req["messages"])), None)
    assert messages, "No Claude history observed on loopback"
    blocks = [part for msg in messages if isinstance(msg.get("content"), list)
              for part in msg["content"]]
    calls = [b for b in blocks if b.get("type") == "tool_use"]
    outputs = [b for b in blocks if b.get("type") == "tool_result"]
    assert [b["id"] for b in calls] == [f"job_{turn}_{i}" for turn in range(2) for i in range(3)]
    assert [b["input"] for b in calls] == [{"index": i} for _ in range(2) for i in range(3)]
    expected = [(turn, i) for turn in range(2) for i in result_order]
    assert [b["tool_use_id"] for b in outputs] == [f"job_{turn}_{i}" for turn, i in expected]
    for block, (turn, i) in zip(outputs, expected):
        assert bool(block.get("is_error")) == (i == 2)
        assert f"示例结果 {turn}.{i}" in str(block["content"])
    print("Claude Code --resume sent all six pairs in order to the local test endpoint")


def check(binary, source, home, resume):
    store = home / "fixture.sqlite"
    with closing(sqlite3.connect(store)) as db:
        empty_schema(source, db)
    project = home / "demo"
    project.mkdir()
    (home / ".claude").mkdir()
    folder = home / ".codex/sessions/2026/01/01"
    folder.mkdir(parents=True)
    session = str(uuid.uuid4())
    rows = [dict(type="session_meta", payload=dict(id=session, cwd=str(project)))]
    result_order = [2, 0, 1]
    for turn in range(2):
        def add(kind, **data):
            rows.append(dict(type="response_item", payload=dict(type=kind, **data)))

        add("message", role="user", content=f"Review folder {turn}")
        for i in range(3):
            add("function_call", call_id=f"job_{turn}_{i}", name=f"Lookup{i}",
                arguments=json.dumps({"index": i}))
        for i in result_order:
            add("function_call_output", call_id=f"job_{turn}_{i}",
                output=f"示例结果 {turn}.{i}", is_error=i == 2)
        add("message", role="assistant", content=f"Done {turn}")
    transcript = folder / f"rollout-demo-{session}.jsonl"
    original = "\n".join(map(json.dumps, rows)).encode()
    transcript.write_bytes(original)

    def cli(*args):
        return json.loads(subprocess.check_output(
            [binary, *args, "--json"], cwd=home, timeout=30,
            env={"PATH": "/usr/bin:/bin", "HOME": str(home),
                 "TURNRAFT_NEW_QODER_DB": str(store)},
        ))

    def history(key):
        messages = cli("preview", key)["chat"]["messages"]
        return [(m["role"], m.get("detail"), m["text"]) for m in messages]

    key = "codex:" + session
    expected = history(key)
    assert len(expected) == 16
    receipt = cli("copy", key, "--to", "new-qoder")
    assert receipt["preservation"]["native_pairs"] == 6
    imported = "new-qoder:" + receipt["id"]
    assert [r["key"] for r in cli("list", "--agent", "new-qoder")["sessions"]] == [imported]
    assert history(imported) == expected
    with closing(sqlite3.connect(store)) as db:
        assert db.execute("PRAGMA integrity_check").fetchone() == ("ok",)
        assert not db.execute("PRAGMA foreign_key_check").fetchall()
        assert db.execute("SELECT count(*) FROM chat_session_messages").fetchone() == (6,)
        assert db.execute("SELECT count(*) FROM chat_session_search_segments").fetchone() == (10,)
    returned = cli("copy", imported, "--to", "claude")
    assert history("claude:" + returned["id"]) == expected
    if resume:
        check_claude(home, project, returned["id"], result_order)
    assert transcript.read_bytes() == original
    print("New Qoder schema passed: 2 turns, 6 native pairs, out-of-order results, Claude round trip")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--schema-from", required=True, type=Path)
    parser.add_argument("--check-claude", action="store_true", help="Inspect a local Claude Code resume request")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="turnraft-qoder-") as tmp:
        check(args.binary.resolve(strict=True), args.schema_from.resolve(strict=True), Path(tmp).resolve(), args.check_claude)
