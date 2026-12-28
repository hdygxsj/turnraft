"""Opt-in compatibility check with installed Codex and Claude Code CLIs.

Uses a synthetic conversation, temporary homes and a loopback test endpoint.
The local endpoint intentionally refuses generation after observing the history.
"""
from contextlib import contextmanager
import http.server
import json
import os
from pathlib import Path
import signal
import subprocess
import sys
import tempfile
import threading
import uuid

PAIRS = [
    ("user", "Remember the project label SUNSET-74."),
    ("assistant", "The label is SUNSET-74."),
    ("user", "Which color goes with it?"),
    ("assistant", "The project color is teal."),
]
PNG = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII="
IMAGE_URL = "data:image/png;base64," + PNG
VISUAL = [dict(type="input_text", text="BEFORE-74"), dict(type="input_image", image_url=IMAGE_URL),
          dict(type="input_text", text="AFTER-74")]
SECOND_VISUAL = [VISUAL[1], dict(type="input_text", text="SECOND-IMAGE-74")]
STAMP = "2026-12-18T01:22:09.000Z"


def sample(store, project):
    session = str(uuid.uuid4())
    folder = store / "sessions/2026/12/18"
    folder.mkdir(parents=True)
    path = folder / f"rollout-2026-12-18T01-22-09-{session}.jsonl"
    with path.open("w", encoding="utf8") as output:
        def emit(kind, **payload):
            record = dict(timestamp=STAMP, type=kind, payload=payload)
            print(json.dumps(record), file=output)

        emit("session_meta", id=session, source="cli", cwd=str(project), timestamp=STAMP)
        for index, (role, text) in enumerate(PAIRS):
            if index == 1:
                emit("response_item", type="function_call", name="Bash",
                     arguments=json.dumps({"command":"echo TOOL-INPUT-74"}), call_id="call_fixture74")
                emit("response_item", type="function_call", name="Read",
                     arguments=json.dumps({"file_path": "/sample.png"}), call_id="call_visual74")
                emit("response_item", type="function_call_output", call_id="call_visual74", output=VISUAL)
                emit("response_item", type="function_call_output", call_id="call_fixture74",
                     output="TOOL-OUTPUT-74")
            if index == 3:
                # A second turn reuses an ID from the first and includes one
                # that cannot pass through the portable ID alphabet verbatim.
                emit("response_item", type="function_call", name="Read",
                     arguments=json.dumps({"file_path": "/second.png"}), call_id="call_visual74")
                emit("response_item", type="function_call", name="Read",
                     arguments=json.dumps({"file_path": "/report"}), call_id="service:job.02")
                emit("response_item", type="function_call_output", call_id="service:job.02",
                     output="SECOND-REPORT")
                emit("response_item", type="function_call_output", call_id="call_visual74", output=SECOND_VISUAL)
            block = "input_text" if role == "user" else "output_text"
            emit("response_item", type="message", role=role, content=[dict(type=block, text=text)])
            kind = "user_message" if role == "user" else "agent_message"
            emit("event_msg", type=kind, message=text)
        emit("event_msg", type="token_count", info=dict(
            total_token_usage=dict(input_tokens=100, cached_input_tokens=25, output_tokens=17,
                                   reasoning_output_tokens=0, total_tokens=117)))
    return session, path


def check_order(data):
    text = json.dumps(data)
    offset = 0
    for _, line in PAIRS:
        offset = text.index(line, offset) + len(line)


@contextmanager
def codex_server(options):
    server = subprocess.Popen(
        ["codex", "app-server"], **options, stdin=subprocess.PIPE, stdout=subprocess.PIPE
    )

    def rpc(i, name, params):
        request = dict(id=i, method=name, params=params)
        print(json.dumps(request), file=server.stdin, flush=True)
        for line in server.stdout:
            reply = json.loads(line)
            if reply.get("id") == i:
                if "error" in reply:
                    raise RuntimeError(reply["error"])
                return reply["result"]
        raise RuntimeError("Codex app-server closed its output")

    try:
        signal.alarm(30)
        rpc(1, "initialize", dict(clientInfo=dict(name="turnraft_test", version="1.0")))
        yield rpc
    finally:
        signal.alarm(0)
        server.terminate()
        try:
            server.wait(timeout=5)
        except subprocess.TimeoutExpired:
            server.kill()
            server.wait()


def check_codex(options, session):
    with codex_server(options) as rpc:
        for i, name in enumerate(["thread/read", "thread/resume"], 2):
            params = dict(threadId=session)
            if name == "thread/read":
                params["includeTurns"] = True
            turns = rpc(i, name, params)["thread"]["turns"]
            assert len(turns) == 2
            check_order(turns)
            print(f"Codex {name} returned both turns")


@contextmanager
def capture_requests():
    """Collect the client history locally and reject generation."""
    requests = []

    class Capture(http.server.BaseHTTPRequestHandler):
        def do_POST(self):
            body = self.rfile.read(int(self.headers["content-length"]))
            requests.append(json.loads(body))
            self.send_response(400)
            self.send_header("Content-Type", "application/json")
            self.end_headers()
            self.wfile.write(b'{"type":"error","error":{"type":"invalid_request_error","message":"local test stopped"}}')

        def log_message(self, *args):
            pass

    with http.server.HTTPServer(("127.0.0.1", 0), Capture) as srv:
        threading.Thread(target=srv.serve_forever, daemon=True).start()
        try:
            yield requests, f"http://127.0.0.1:{srv.server_port}"
        finally:
            srv.shutdown()


def check_links(calls, outputs):
    assert len(calls) == len(set(calls)) == 4
    assert calls[:2] == ["call_fixture74", "call_visual74"]
    assert "service:job.02" not in calls
    assert outputs == [calls[1], calls[0], calls[3], calls[2]]


def resumed_history(options, claude_id, codex_id):
    with capture_requests() as (requests, endpoint):
        env = dict(options["env"], ANTHROPIC_BASE_URL=endpoint,
                   ANTHROPIC_API_KEY="local-test", CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC="1")
        config = Path(env["CODEX_HOME"]) / "config.toml"
        config.write_text(
            'model="gpt-5.4"\nmodel_provider="loopback"\n'
            '[model_providers.loopback]\nname="Local"\nwire_api="responses"\n'
            f'base_url="{endpoint}/v1"\n', encoding="utf8"
        )
        probe = subprocess.run(
            ["codex", "exec", "resume", "--skip-git-repo-check", codex_id, "Next sample question"],
            **options, capture_output=True, timeout=40, check=False
        )
        history = next((r["input"] for r in requests if "input" in r and "Next sample question" in json.dumps(r)), None)
        assert history, f"Missing Codex loopback request: {probe.stderr[-500:]}"
        check_order(history)
        requests.clear()
        subprocess.run(
            ["claude", "--resume", claude_id, "-p", "Next sample question",
             "--tools", "", "--strict-mcp-config"],
            **{**options, "env": env}, capture_output=True, timeout=40, check=False
        )
    request = next(r["messages"] for r in requests if "messages" in r and "Next sample question" in json.dumps(r))
    check_order(request)
    blocks = [block for msg in request if isinstance(msg.get("content"), list)
              for block in msg["content"]]
    return history, blocks


def check_models(options, claude_id, codex_id):
    history, blocks = resumed_history(options, claude_id, codex_id)
    assert any(i.get("type") == "function_call" and "TOOL-INPUT-74" in str(i) for i in history)
    assert any(i.get("type") == "function_call_output" and "TOOL-OUTPUT-74" in str(i) for i in history)
    calls = [i["call_id"] for i in history if i.get("type") == "function_call"]
    outputs = [i for i in history if i.get("type") == "function_call_output"]
    check_links(calls, [i["call_id"] for i in outputs])
    assert outputs[0]["output"] == VISUAL and outputs[3]["output"] == SECOND_VISUAL
    assert outputs[2]["output"] == "SECOND-REPORT"
    print("Codex resumed two parallel batches with unique IDs, reversed results and nested PNGs")
    assert any(b.get("type")=="tool_use" and b.get("id")=="call_fixture74"
               and "TOOL-INPUT-74" in str(b.get("input")) for b in blocks)
    assert any(b.get("type")=="tool_result" and b.get("tool_use_id")=="call_fixture74"
               and "TOOL-OUTPUT-74" in str(b.get("content")) for b in blocks)
    calls = [b["id"] for b in blocks if b.get("type") == "tool_use"]
    outputs = [b for b in blocks if b.get("type") == "tool_result"]
    check_links(calls, [b["tool_use_id"] for b in outputs])
    assert "SECOND-REPORT" in str(outputs[2]["content"])
    assert outputs[3]["content"] == [
        dict(type="image", source=dict(type="base64", media_type="image/png", data=PNG)),
        dict(type="text", text="SECOND-IMAGE-74"),
    ]
    assert outputs[0]["content"] == [
        dict(type="text", text="BEFORE-74"),
        dict(type="image", source=dict(type="base64", media_type="image/png", data=PNG)),
        dict(type="text", text="AFTER-74"),
    ]
    print("Claude Code resumed two parallel batches with unique IDs, reversed results and nested PNGs")
    print("Claude Code --resume included all four messages in the loopback request")


def check_hosted(options, home, migrate, *, failed=False, image_only=False):
    # Only the fixture represents server-side activity. Neither client should
    # need its service state to resume a copy with ordinary tool responses.
    session = str(uuid.uuid4())
    folder = home / ".claude/projects/server-fixture"
    folder.mkdir(parents=True, exist_ok=True)
    path = folder / f"{session}.jsonl"
    records = []
    for i, (role, text) in enumerate(PAIRS):
        content = [dict(type="text", text=text)]
        if i == 1:
            content[:0] = [
                dict(type="server_tool_use", id="srvtoolu_search82", name="web_search",
                     input=dict(query="sample manual")),
                dict(type="web_search_tool_result", tool_use_id="srvtoolu_search82", content=[
                    dict(type="web_search_result", title="GUIDE-82", url="https://example.test/guide",
                         encrypted_content="opaque-marker")])]
        if i == 3:
            content[:0] = [
                dict(type="server_tool_use", id="srvtoolu_tools82", name="tool_search_tool_regex",
                     input=dict(pattern="lookup")),
                dict(type="tool_search_tool_result", tool_use_id="srvtoolu_tools82", content=dict(
                    type="tool_search_tool_search_result", tool_references=[
                        dict(type="tool_reference", tool_name="FindNotes82", extra="opaque-marker")])),
                dict(type="mcp_tool_use", id="mcptoolu_view82", name="view",
                     server_name="manual", input=dict(page=2)),
                dict(type="mcp_tool_result", tool_use_id="mcptoolu_view82", is_error=failed, content=[
                    dict(type="text", text="MCP-PAGE-82"),
                    dict(type="image", source=dict(type="base64", media_type="image/png", data=PNG))])]
            if image_only:
                content[3]["content"].pop(0)
        records.append(dict(type=role, uuid=str(uuid.uuid4()), cwd=str(options["cwd"]),
                            parentUuid=records[-1]["uuid"] if records else None,
                            message=dict(role=role, content=content)))
    path.write_text("\n".join(map(json.dumps, records)), encoding="utf8")
    before = path.read_bytes()
    codex = migrate("claude:" + session, "codex")
    assert set(codex["preservation"]["structured_results"]) == {"web_search", "tool_search", "mcp"}
    claude = migrate("codex:" + codex["id"], "claude")
    assert path.read_bytes() == before
    if failed:
        assert codex["preservation"]["tool_failures"]["codex_marker"]["count"] == 1
        assert claude["preservation"]["tool_failures"]["flag"]["count"] == 1
    assert claude["preservation"].get("resume_limited_images", 0) == int(failed)
    saved = Path(claude["path"]).read_text(encoding="utf8")
    assert saved.count(PNG) == 1 and ("turnraft_image_notes" in saved) == image_only
    history, blocks = resumed_history(options, claude["id"], codex["id"])
    assert "turnraft_tool_error" not in json.dumps([history, blocks])
    assert "turnraft_image_notes" not in json.dumps([history, blocks])
    tool_result = next(r for r in blocks if r.get("tool_use_id") == "mcptoolu_view82")
    assert bool(tool_result.get("is_error")) == failed and "[Tool error]" not in str(tool_result["content"])
    assert json.dumps(history).count("[Tool error]") == int(failed)
    for rows, call, result, call_id, result_id, output in [
        (history, "function_call", "function_call_output", "call_id", "call_id", "output"),
        (blocks, "tool_use", "tool_result", "id", "tool_use_id", "content"),
    ]:
        assert "opaque-marker" not in json.dumps(rows)
        calls = [(r[call_id], r["name"]) for r in rows if r.get("type") == call]
        assert calls == [
            ("srvtoolu_search82", "web_search"),
            ("srvtoolu_tools82", "tool_search_tool_regex"),
            ("mcptoolu_view82", "mcp__manual__view"),
        ], calls
        results = [(r[result_id], str(r[output])) for r in rows if r.get("type") == result]
        assert [key for key, _ in results] == [key for key, _ in calls]
        assert "GUIDE-82" in results[0][1] and "https://example.test/guide" in results[0][1]
        assert "FindNotes82" in results[1][1]
        if not image_only:
            assert "MCP-PAGE-82" in results[2][1]
        if call == "function_call" or not failed:
            assert PNG in results[2][1]
        else:
            # The client may filter failed screenshots. Require meaningful text
            # and the actual failure flag even when no image reaches the model.
            text = "locally stored images" if image_only else "MCP-PAGE-82"
            assert text in results[2][1]
            print("Claude Code failed MCP result:", "image forwarded" if PNG in results[2][1]
                  else "image stored locally only", "with", text)
    if failed:
        print("Codex resumed the failed result with a screenshot and a single error label")
    else:
        print("Codex and Claude Code resumed hosted search, tool references and an MCP screenshot")


def timed_out(*_):
    raise TimeoutError("Codex app-server did not reply")


def main(root, cli):
    home = root / "home"
    project = root / "示例项目"
    project.mkdir()
    (home / ".claude").mkdir(parents=True)
    env = dict(HOME=str(home), PATH=os.environ["PATH"], LANG="en_US.UTF-8",
               HTTP_PROXY="http://127.0.0.1:1", HTTPS_PROXY="http://127.0.0.1:1",
               NO_PROXY="127.0.0.1,localhost",
               CLAUDE_CONFIG_DIR=str(home / ".claude"), CODEX_HOME=str(home / ".codex"))
    options = dict(env=env, cwd=project, text=True)

    def migrate(key, to, *flags):
        return json.loads(subprocess.check_output(
            [cli, "migrate", key, "--to", to, "--json", *flags], **options, timeout=15
        ))

    session, path = sample(home / ".codex", project)
    # Set the provider before migration so the imported session is bound to the fixture.
    (home / ".codex/config.toml").write_text(
        'model="gpt-5.4"\nmodel_provider="loopback"\n'
        '[model_providers.loopback]\nname="Local"\nwire_api="responses"\n'
        'base_url="http://127.0.0.1:1/v1"\n', encoding="utf8"
    )
    original = path.read_bytes()
    claude = migrate("codex:" + session, "claude")
    # Keep a separate client open with its index initialized before publication.
    with codex_server(options) as rpc:
        rpc(2, "thread/list", dict(cwd=str(project)))
        codex = migrate("claude:" + claude["id"], "codex")
        session_id = codex["id"]
        copied = Path(codex["path"])
        before = copied.read_bytes()
        files = set((home / ".codex/sessions").rglob("*.jsonl"))
        filters = dict(cwd=str(project), currentAccountOnly=True, useStateDbOnly=True,
                       includedThreadIds=[session_id])
        visible = rpc(3, "thread/list", filters)["data"]

        def check_index(*flags):
            raw = subprocess.check_output(
                [cli, "codex-check", "codex:" + session_id, "--json", *flags],
                **options, timeout=15,
            )
            assert "SUNSET" not in raw and str(project) not in raw
            return json.loads(raw)

        status = check_index()
        assert status["status"] in ("unindexed", "listed") and not status["refresh_attempted"]
        repaired = check_index("--refresh")
        assert repaired["status"] == "listed", repaired
        assert [row["id"] for row in rpc(4, "thread/list", filters)["data"]] == [session_id]
        assert check_index("--refresh") == dict(status="listed", refresh_attempted=False, custom_home=False)
        assert copied.read_bytes() == before
        assert set((home / ".codex/sessions").rglob("*.jsonl")) == files
        print("Open Codex index:", "listed" if visible else "absent", "→ listed,",
              "metadata refresh" if repaired["refresh_attempted"] else "no refresh needed",
              "with unchanged files")
    assert path.read_bytes() == original and claude["count"] == codex["count"] == 4
    for receipt in (claude, codex):
        assert receipt["preservation"]["native_pairs"] == 4
        assert receipt["preservation"]["images"] == 2
    assert {k: v["count"] for k, v in claude["preservation"]["tool_id_changes"].items()} == {
        "reused": 1, "non_portable": 1,
    }
    assert "tool_id_changes" not in codex["preservation"]
    def verify_copy_history():
        key = "codex:" + codex["id"]
        checks = json.loads(subprocess.check_output(
            [cli, "copy-check", key, "claude:" + claude["id"], "--require-intact", "--json"],
            **options, timeout=15,
        ))
        assert len(checks) == 2 and all(row["status"] == "match" for row in checks)
        assert all(row["saved"]["images"] == 2 and row["saved"]["results"] == 4 for row in checks)
        result = json.loads(subprocess.check_output(
            [cli, "copy-project", str(project), "--to", "claude", "--only", key, "--dry-run", "--json"],
            **options, timeout=15
        ))
        assert result["ready"] == 0 and result["previous"][key] == claude["id"]
        reverse = json.loads(subprocess.check_output(
            [cli, "copy", key, "--to", "claude", "--if-new", "--json"],
            **options, timeout=15
        ))
        assert reverse["created"] is False
        assert reverse["review"]["previous"] == dict(id=claude["id"], status="unchanged")
        origin = json.loads(subprocess.check_output(
            [cli, "copy", "claude:" + claude["id"], "--to", "codex", "--if-new", "--json"],
            **options, timeout=15
        ))
        assert origin["created"] is False
        assert origin["review"]["previous"] == dict(id=codex["id"], status="unchanged")
        assert origin["review"]["original"] == dict(id=session, status="unchanged")

    verify_copy_history()
    check_codex(options, codex["id"])
    verify_copy_history()
    print("Native Codex read and resume preserved the link to the Claude Code copy")
    check_models(options, claude["id"], codex["id"])
    check_hosted(options, home, migrate)
    check_hosted(options, home, migrate, failed=True)
    check_hosted(options, home, migrate, failed=True, image_only=True)

    def usage():
        return json.loads(subprocess.check_output(
            [cli, "usage", "--by-session", "--json"], **options, timeout=15
        ))

    # Copies must not charge the original usage a second time. Simulate a
    # metered follow-up in the disposable copy, then let Codex archive it.
    assert usage()["total"] == 117
    counts = dict(input_tokens=150, cached_input_tokens=20, output_tokens=23,
                  reasoning_output_tokens=5, total_tokens=173)
    with copied.open("a", encoding="utf8") as output:
        print(json.dumps(dict(timestamp=STAMP, type="event_msg", payload=dict(
            type="token_count", info=dict(total_token_usage=counts, last_token_usage=counts)
        ))), file=output)
    before_archive = usage()
    assert before_archive["total"] == 290
    # Only change the disposable provider and archive the synthetic copy.
    config = home / ".codex/config.toml"
    previous = config.read_text(encoding="utf8")
    config.write_text(previous.replace("loopback", "other"), encoding="utf8")
    filtered = check_index("--refresh")
    assert filtered["status"] == "provider_filtered" and not filtered["refresh_attempted"]
    config.write_text(previous, encoding="utf8")
    with codex_server(options) as rpc:
        rpc(2, "thread/archive", {"threadId": session_id})
    archived = check_index("--refresh")
    assert archived["status"] == "archived" and not archived["refresh_attempted"]
    assert not copied.exists()
    after_archive = usage()
    assert after_archive["total"] == 290, after_archive["total"]
    assert after_archive["cost_usd"] == before_archive["cost_usd"]
    assert sum(row["total"] for row in after_archive["rows"]
               if row["session"] == "codex:" + session_id and row["source"] == "archived") == 173
    print("Copied history was not billed twice and Codex archive retained follow-up usage")
    assert path.read_bytes() == original
    print("Provider change and Codex archive detected without an index refresh")

    # Capture the native CLI's actual provider choice for an independent copy.
    # Both endpoints are loopback-only and reject generation after observing it.
    with capture_requests() as (work, work_url), capture_requests() as (other, other_url):
        def settings(name, url):
            return (f'model="gpt-5.4"\nmodel_provider="{name}"\n'
                    f'[model_providers.{name}]\nname="Local"\nwire_api="responses"\n'
                    f'base_url="{url}/v1"\n')

        office = config.with_name("office.config.toml")
        office.write_text(settings("work", work_url), encoding="utf8")
        config.write_text(settings("other", other_url), encoding="utf8")
        receipt = migrate("claude:" + claude["id"], "codex", "--profile", "office")
        new_id = receipt["id"]
        with Path(receipt["path"]).open(encoding="utf8") as f:
            assert json.loads(f.readline())["payload"]["model_provider"] == "work"
        with codex_server(options) as rpc:
            check_order(rpc(2, "thread/read", dict(threadId=new_id, includeTurns=True))["thread"]["turns"])
            filters = dict(cwd=str(project), includedThreadIds=[new_id])
            assert not rpc(3, "thread/list", dict(filters, modelProviders=["other"]))["data"]
            rows = rpc(4, "thread/list", dict(filters, modelProviders=["work"]))["data"]
            assert [row["id"] for row in rows] == [new_id], rows
        print("Codex lists the new copy under the selected provider only")
        preview = [cli, "resume", "codex:" + new_id, "--json"]
        assert json.loads(subprocess.check_output(preview, **options, timeout=15))["codex"]["provider_missing"]
        plan = json.loads(subprocess.check_output(
            [*preview, "--profile", "office"], **options, timeout=15
        ))["codex"]
        assert plan["recorded_origin"] == plan["configured_origin"] == work_url
        assert not work and not other
        subprocess.run(
            ["codex", "--profile", plan["profile"], "exec", "resume",
             "--skip-git-repo-check", new_id, "Profile follow-up"],
            **options, capture_output=True, timeout=40, check=False,
        )
        check_order(next(r["input"] for r in work if "Profile follow-up" in json.dumps(r)))
        assert not other
        assert config.read_text(encoding="utf8") == settings("other", other_url)
        assert office.read_text(encoding="utf8") == settings("work", work_url)
        print("Only the selected Codex profile received the two copied turns and follow-up")



if __name__ == "__main__":
    signal.signal(signal.SIGALRM, timed_out)
    binary = Path(sys.argv[1] if len(sys.argv) > 1 else "target/debug/turnraft").resolve()
    with tempfile.TemporaryDirectory(prefix="turnraft-") as temp:
        main(Path(temp).resolve(), binary)
