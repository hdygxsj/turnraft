"""Exercise installed OpenCode against a private fixture and local HTTP responder.

New fixture turns request a local read. Resumes must retain the expected
images even after the original file is gone, without running a tool.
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
    version = subprocess.check_output(["opencode", "--version"], env=env, cwd=project,
                                      text=True, timeout=10).strip()
    print("OpenCode", version.removeprefix("opencode v"))
    v2 = version == "opencode v2.6.7"
    if not v2 and not version.startswith("1."):
        raise RuntimeError("Use OpenCode 1.x or 2.6.7 in an isolated environment")
    if v2:
        env["LOCAL_TEST_KEY"] = "fixture"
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
            if messages[-1]["role"] == "user" and (
                "Read screen.png" in str(messages[-1]) or (v2 and "Trigger missing file" in str(messages[-1]))
            ):
                call = dict(index=0, id="call_read74", type="function",
                            function=dict(name="read", arguments=json.dumps({"path" if v2 else "filePath": str(image)})))
                answer = dict(role="assistant", tool_calls=[call])
                finish = "tool_calls"
            else:
                answer = dict(role="assistant", content="Fixture response")
                finish = "stop"
            for delta, reason in [(answer, None), ({}, finish)]:
                chunk = dict(id="chatcmpl-local", object="chat.completion.chunk", created=1,
                             model="fixture", choices=[dict(index=0, delta=delta, finish_reason=reason)])
                if reason:
                    chunk["usage"] = dict(prompt_tokens=35, completion_tokens=11, total_tokens=46,
                                          prompt_tokens_details=dict(cached_tokens=6),
                                          completion_tokens_details=dict(reasoning_tokens=3))
                self.wfile.write(("data: " + json.dumps(chunk) + "\n\n").encode())
            self.wfile.write(b"data: [DONE]\n\n")

        def log_message(self, *args):
            pass

    def run(*args):
        if args[0] == "opencode" and v2:
            args = ("opencode", "--standalone", *args[1:])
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
        # No --model override: the client must resolve the destination itself.
        data = run("opencode", "run", "--format", "json", *args)
        events = [json.loads(line) for line in data.splitlines() if line.strip()]
        assert any(e["type"] == "text" and e["part"]["text"] == "Fixture response" for e in events)
        return events

    def resume(session, images=1):
        def review():
            plan = json.loads(run(cli, "resume", "opencode:" + session, "--json"))
            route = plan["opencode"]
            assert plan["project"] == str(project) and route["format"] == ("v2" if v2 else "v1")
            assert route["default_model"] == dict(model="local/fixture", origin=origin_url)
            assert not route["check_model"]
            return plan

        before = review()
        assert before["opencode"]["session_model"] is None
        recorded = before["opencode"]["recorded_model"]
        if v2:
            assert recorded is None
        else:
            assert recorded == before["opencode"]["default_model"]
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
        after = review()
        assert after["token"] != before["token"]
        assert after["opencode"]["recorded_model"] == after["opencode"]["default_model"]
        return messages

    with ThreadingHTTPServer(("127.0.0.1", 0), Local) as server:
        threading.Thread(target=server.serve_forever, daemon=True).start()
        model = dict(name="fixture", attachment=True, modalities=dict(input=["text", "image"], output=["text"]))
        origin_url = f"http://127.0.0.1:{server.server_port}"
        options = dict(baseURL=origin_url + "/v1", apiKey="fixture")
        local = dict(npm="@ai-sdk/openai-compatible", name="Local", options=options, models=dict(fixture=model))
        config = dict(enabled_providers=["local"], model="local/fixture", small_model="local/fixture",
                      provider=dict(local=local), permission={"*": "deny", "read": "allow"})
        if v2:
            provider = dict(name="Local", env=["LOCAL_TEST_KEY"], package="@opencode/ai/providers/openai-compatible",
                            settings=dict(baseURL=options["baseURL"]), models=dict(fixture=model))
            config = dict(model="local/fixture", providers=dict(local=provider))
        (project / "opencode.json").write_text(json.dumps(config), encoding="utf8")
        try:
            source_id, path = sample(home / ".codex", project)
            original = path.read_bytes()
            if not v2:
                listing = run("opencode", "session", "list", "--format", "json")
                assert not listing.strip() or json.loads(listing) == []
                first = copy("codex:" + source_id, "opencode", images=2)
                exported = json.loads(run("opencode", "export", first["id"]))
                users = [m["info"] for m in exported["messages"] if m["info"]["role"] == "user"]
                assert len(users) == 2 and all(
                    u["model"] == {"providerID": "local", "modelID": "fixture"} for u in users
                )
                check_order(resume(first["id"], images=2))
                print("First copy used the project default without a model override")
            extra = ["--file", str(image), "--"] if v2 else []
            events = turn("--title", "Local PNG", *extra, "Read screen.png")
            tool = next(e for e in events if e["type"] == "tool_use")
            if not v2:
                assert tool["part"]["state"]["attachments"][0]["url"] == IMAGE_URL
            image.unlink()
            origin = "opencode:" + tool["sessionID"]
            preview = run(cli, "preview", origin, "--json")
            images = 2 if v2 else 1
            assert PNG not in preview and json.loads(preview)["preservation"]["codex"]["images"] == images
            codex = copy(origin, "codex", images)
            back = copy("codex:" + codex["id"], "opencode", images)
            if v2:
                listed = json.loads(run("opencode", "session", "list", "--format", "json"))
                assert any(r["id"] == back["id"] and r["directory"] == str(project) for r in listed)
            messages = resume(back["id"], images)
            results = [m for m in messages if m["role"] == "tool"]
            assert len(results) == 1 and results[0]["tool_call_id"] == "call_read74"
            assert results[0]["content"] == tool["part"]["state"]["output"]
            print("Native read → Codex → OpenCode resumed with stored PNG, no file or replay")

            parallel = copy("codex:" + source_id, "opencode", images=2)
            assert parallel["preservation"]["native_pairs"] == 4
            assert parallel["preservation"]["tool_attachments"] == 2
            key = "opencode:" + parallel["id"]
            if v2:
                exported = json.loads(run("opencode", "session", "export", parallel["id"]))
                batches = [[p for p in m.get("content", []) if p["type"] == "tool"] for m in exported["messages"]]
                assert [len(b) for b in batches if b] == [2, 2]
                ids = [p["id"] for batch in batches for p in batch]
            else:
                exported = json.loads(run("opencode", "export", parallel["id"]))
                parts = [p for m in exported["messages"] for p in m["parts"] if p["type"] == "tool"]
                ids = [p["callID"] for p in parts]
                assert parts[0]["messageID"] == parts[1]["messageID"]
                assert parts[2]["messageID"] == parts[3]["messageID"] != parts[1]["messageID"]
                for i in [1, 2]:
                    assert parts[i]["state"]["attachments"][0]["messageID"] == parts[i]["messageID"]
            assert len(set(ids)) == len(ids) == 4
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
            if v2:
                failed = turn("--title", "Local error", "Trigger missing file")
                step = next(e for e in failed if e["type"] == "tool_use")
                assert step["part"]["state"]["status"] == "error"
                failed_codex = copy("opencode:" + step["sessionID"], "codex", images=0)
                failed_back = copy("codex:" + failed_codex["id"], "opencode", images=0)
                restored = resume(failed_back["id"], images=0)
                result = next(m for m in restored if m["role"] == "tool")
                assert result["tool_call_id"] == "call_read74" and "screen.png" in str(result)
                print("Failed read survived the return trip and continuation")
                turn("--fork", "--session", back["id"], "Branch follow-up")
                usage = json.loads(run(cli, "usage", "--by-session", "--json"))
                rows = [r for r in usage["rows"] if r["app"] == "opencode"]
                assert sum(r["total"] for r in rows) == 46 * len(requests), rows
                assert all(r["provider"] == "local" and r["model"] == "fixture" for r in rows)
                print("Native list, fork, usage and copy receipts verified")
        finally:
            server.shutdown()


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as tmp:
        check(Path(tmp).resolve(), Path(sys.argv[1]).resolve())
