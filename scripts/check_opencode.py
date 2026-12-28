"""Exercise installed OpenCode against a private fixture and local HTTP responder.

Only the initial fixture turn requests a tool. Resumes must include a stored
image even after its source file has been removed, without running a tool.
"""
import base64
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import threading

from check_clients import IMAGE_URL, PNG, SECOND_VISUAL, VISUAL, check_links, check_order, sample


def check(home, cli):
    project = home / "workspace"
    project.mkdir()
    image = project / "screen.png"
    image.write_bytes(base64.b64decode(PNG))
    (home / ".claude").mkdir()
    env = dict(HOME=str(home), PATH=os.environ["PATH"], LANG="en_US.UTF-8",
               HTTP_PROXY="http://127.0.0.1:1", HTTPS_PROXY="http://127.0.0.1:1",
               NO_PROXY="127.0.0.1,localhost", OPENCODE_DISABLE_AUTOUPDATE="1",
               OPENCODE_DISABLE_MODELS_FETCH="1", OPENCODE_DISABLE_DEFAULT_PLUGINS="1",
               OPENCODE_DISABLE_LSP_DOWNLOAD="1", OPENCODE_DISABLE_AUTO_COMPACT="1")
    requests = []

    class Local(BaseHTTPRequestHandler):
        def do_POST(self):
            if self.path != "/v1/chat/completions":
                self.send_error(404)
                return
            body = json.loads(self.rfile.read(int(self.headers["content-length"])))
            messages = body["messages"]
            requests.append(messages)
            self.send_response(200)
            self.send_header("Content-Type", "text/event-stream")
            self.end_headers()
            if len(requests) == 1:
                call = dict(index=0, id="call_read74", type="function",
                            function=dict(name="read", arguments=json.dumps(dict(filePath=str(image)))))
                answer = dict(role="assistant", tool_calls=[call])
                finish = "tool_calls"
            else:
                answer = dict(role="assistant", content="Fixture response")
                finish = "stop"
            for delta, reason in [(answer, None), ({}, finish)]:
                chunk = dict(id="chatcmpl-local", object="chat.completion.chunk", created=1,
                             model="fixture", choices=[dict(index=0, delta=delta, finish_reason=reason)])
                self.wfile.write(("data: " + json.dumps(chunk) + "\n\n").encode())
            self.wfile.write(b"data: [DONE]\n\n")

        def log_message(self, *args):
            pass

    def run(*args):
        proc = subprocess.run(args, env=env, cwd=project, capture_output=True, text=True,
                              stdin=subprocess.DEVNULL, timeout=35)
        assert proc.returncode == 0, proc.stderr[-500:]
        return proc.stdout

    def copy(key, target, images=1):
        result = json.loads(run(cli, "copy", key, "--to", target, "--json"))
        assert result["preservation"]["images"] == images
        assert result["preservation"]["omitted_images"] == 0
        return result

    def turn(*args):
        data = run("opencode", "run", "--model", "local/fixture", "--format", "json", *args)
        events = [json.loads(line) for line in data.splitlines() if line.strip()]
        assert any(e["type"] == "text" and e["part"]["text"] == "Fixture response" for e in events)
        return events

    def resume(session, images=1):
        count = len(requests)
        events = turn("--session", session, "Follow-up-74")
        assert all(e["sessionID"] == session and e["type"] != "tool_use" for e in events)
        assert len(requests) == count + 1
        messages = requests[-1]
        check = json.loads(run(cli, "copy-check", "opencode:" + session, "--json", "--require-intact"))[0]
        assert check["status"] == "extended" and check["added"]["messages"] == 2, check
        assert check["saved"]["images"] == images
        added = json.loads(run(cli, "preview", "opencode:" + session, "--added-only", "--json"))
        assert added["image_offset"] == images
        assert added["first_record"] == check["saved"]["records"] + 1
        assert [m["text"].rstrip("\n") for m in added["messages"]] == ["Follow-up-74", "Fixture response"]
        assert "Follow-up-74" in str(messages[-1])
        assert json.dumps(messages).count(IMAGE_URL) == images
        return messages

    with ThreadingHTTPServer(("127.0.0.1", 0), Local) as server:
        threading.Thread(target=server.serve_forever, daemon=True).start()
        model = dict(name="fixture", attachment=True, modalities=dict(input=["text", "image"], output=["text"]))
        options = dict(baseURL=f"http://127.0.0.1:{server.server_port}/v1", apiKey="fixture")
        local = dict(npm="@ai-sdk/openai-compatible", name="Local", options=options, models=dict(fixture=model))
        config = dict(enabled_providers=["local"], model="local/fixture", small_model="local/fixture",
                      provider=dict(local=local), permission={"*": "deny", "read": "allow"})
        (project / "opencode.json").write_text(json.dumps(config), encoding="utf8")
        try:
            print("OpenCode", run("opencode", "--version").strip())
            source_id, path = sample(home / ".codex", project)
            original = path.read_bytes()
            events = turn("--title", "Local PNG", "Read screen.png")
            tool = next(e for e in events if e["type"] == "tool_use")
            assert tool["part"]["state"]["attachments"][0]["url"] == IMAGE_URL
            image.unlink()
            origin = "opencode:" + tool["sessionID"]
            preview = run(cli, "preview", origin, "--json")
            assert PNG not in preview and json.loads(preview)["preservation"]["codex"]["images"] == 1
            codex = copy(origin, "codex")
            back = copy("codex:" + codex["id"], "opencode")
            messages = resume(back["id"])
            results = [m for m in messages if m["role"] == "tool"]
            assert len(results) == 1 and results[0]["tool_call_id"] == "call_read74"
            assert results[0]["content"] == tool["part"]["state"]["output"]
            print("Native read → Codex → OpenCode resumed with stored PNG, no file or replay")

            parallel = copy("codex:" + source_id, "opencode", images=2)
            assert parallel["preservation"]["native_pairs"] == 4
            assert parallel["preservation"]["tool_attachments"] == 2
            key = "opencode:" + parallel["id"]
            exported = json.loads(run("opencode", "export", parallel["id"]))
            parts = [p for m in exported["messages"] for p in m["parts"] if p["type"] == "tool"]
            ids = [p["callID"] for p in parts]
            assert len(set(ids)) == len(ids) == 4
            assert parts[0]["messageID"] == parts[1]["messageID"]
            assert parts[2]["messageID"] == parts[3]["messageID"] != parts[1]["messageID"]
            for i in [1, 2]:
                assert parts[i]["state"]["attachments"][0]["messageID"] == parts[i]["messageID"]
            history = resume(parallel["id"], images=2)
            check_order(history)
            assert {m["tool_call_id"]: m["content"] for m in history if m["role"] == "tool"} == {
                "call_fixture74": "TOOL-OUTPUT-74", "call_visual74": "BEFORE-74\nAFTER-74",
                ids[2]: "SECOND-IMAGE-74", ids[3]: "SECOND-REPORT",
            }
            final = copy(key, "codex", images=2)
            rows = [json.loads(line)["payload"] for line in Path(final["path"]).read_text().splitlines()]
            outputs = [p for p in rows if p.get("type") == "function_call_output"]
            check_links(ids, [p["call_id"] for p in outputs])
            assert outputs[0]["output"] == VISUAL and outputs[3]["output"] == SECOND_VISUAL
            assert path.read_bytes() == original
            print("Parallel calls exported together, resumed, and returned in original image and result order")
        finally:
            server.shutdown()


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as tmp:
        check(Path(tmp).resolve(), Path(sys.argv[1]).resolve())
