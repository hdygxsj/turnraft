"""Produce a real, disposable Codex rollout with two local MCP tool results.

The loopback provider issues only calls to this script's read-only fixture.
No model account, installed MCP service or existing project is used.
"""
import json
import os
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path
import subprocess
import sys
import tempfile
from threading import Thread

from check_clients import PNG


def serve_tool():
    for line in sys.stdin:
        req = json.loads(line)
        if "id" not in req:
            continue
        method = req["method"]
        result = {}
        if method == "initialize":
            result = dict(protocolVersion=req["params"]["protocolVersion"],
                          serverInfo=dict(name="fixture", version="1.0"), capabilities=dict(tools={}))
        elif method == "tools/list":
            result = dict(tools=[dict(
                name="inspect", description="Inspect a synthetic image",
                annotations=dict(readOnlyHint=True, destructiveHint=False, openWorldHint=False),
                inputSchema={"type": "object", "properties": {"fail": {"type": "boolean"}}},
            )])
        elif method == "tools/call":
            assert req["params"]["name"] == "inspect"
            result = dict(content=[dict(type="text", text="Before"),
                                   dict(type="image", mimeType="image/png", data=PNG),
                                   dict(type="text", text="After")],
                          isError=req["params"]["arguments"]["fail"],
                          _meta=dict(note="opaque-marker"))
        print(json.dumps(dict(jsonrpc="2.0", id=req["id"], result=result)), flush=True)


class Model(BaseHTTPRequestHandler):
    def do_POST(self):
        self.rfile.read(int(self.headers.get("Content-Length", "0")))
        if not self.path.endswith("/responses"):
            self.send_error(404)
            return
        n = self.server.turn
        self.server.turn += 1
        if n < 2:
            item = dict(type="function_call", name="inspect", namespace="mcp__fixture",
                        arguments=json.dumps(dict(fail=n == 1)), call_id=f"call_{n}",
                        id=f"fc_{n}", status="completed")
        else:
            item = dict(type="message", id="msg_done", role="assistant", phase="final_answer",
                        content=[dict(type="output_text", text="Complete")], status="completed")
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.end_headers()
        for event in [
            dict(type="response.created", response=dict(id=f"resp_{n}", status="in_progress")),
            dict(type="response.output_item.done", output_index=0, item=item),
            dict(type="response.completed", response=dict(id=f"resp_{n}", status="completed", output=[item])),
        ]:
            self.wfile.write(f"event: {event['type']}\ndata: {json.dumps(event)}\n\n".encode())
            self.wfile.flush()

    def log_message(self, *args):
        pass


def check(home, binary):
    store, project = home / ".codex", home / "sample"
    for folder in [store, project, home / ".claude"]:
        folder.mkdir()
    env = dict(HOME=str(home), CODEX_HOME=str(store), PATH=os.environ["PATH"], LANG="en_US.UTF-8",
               HTTP_PROXY="http://127.0.0.1:1", HTTPS_PROXY="http://127.0.0.1:1",
               NO_PROXY="127.0.0.1,localhost")
    with HTTPServer(("127.0.0.1", 0), Model) as server:
        server.turn = 0
        (store / "config.toml").write_text(f'''model="gpt-5.4"
model_provider="loopback"
[model_providers.loopback]
name="Local"
wire_api="responses"
base_url="http://127.0.0.1:{server.server_port}/v1"
[mcp_servers.fixture]
command={json.dumps(sys.executable)}
args=[{json.dumps(str(Path(__file__).resolve()))}, "--serve"]
[projects.{json.dumps(str(project))}]
trust_level="trusted"
''', encoding="utf8")
        Thread(target=server.serve_forever, daemon=True).start()
        try:
            subprocess.run(["codex", "exec", "--skip-git-repo-check", "--sandbox", "read-only",
                            "Inspect sample"], env=env, cwd=project, capture_output=True, timeout=45, check=True)
        finally:
            server.shutdown()

    def cli(*args):
        return json.loads(subprocess.check_output([binary, *args, "--json"], cwd=project, env=env, timeout=15))

    path, = (store / "sessions").rglob("rollout-*.jsonl")
    original = path.read_bytes()
    key = "codex:" + path.stem[-36:]
    for target in ("claude", "codex", None):
        plan = cli("preview", key)
        messages = plan["chat"]["messages"]
        results = [m for m in messages if m.get("detail", {}).get("kind") == "result"]
        assert [m["detail"]["error"] for m in results] == [False, True]
        assert "opaque-marker" not in str(plan) and PNG not in str(plan)
        for m in results:
            assert m["text"].endswith("Before\n[Image · image/png]\nAfter")
        if target:
            receipt = cli("copy", key, "--to", target)
            assert receipt["preservation"]["images"] == 2
            assert receipt["preservation"].get("resume_limited_images", 0) == int(target == "claude")
            assert Path(receipt["path"]).read_text().count(PNG) == 2
            key = target + ":" + receipt["id"]
            assert cli("copy-check", key, "--require-intact")[0]["status"] == "match"
    assert path.read_bytes() == original
    print("Native Codex → Claude Code → Codex preserved both outcomes and both ordered screenshots")


if __name__ == "__main__":
    if sys.argv[1:] == ["--serve"]:
        serve_tool()
    else:
        cli = Path(sys.argv[1] if len(sys.argv) > 1 else "target/debug/turnraft").resolve()
        with tempfile.TemporaryDirectory(prefix="turnraft-outcomes-") as tmp:
            check(Path(tmp).resolve(), cli)
