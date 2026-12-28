"""Real OpenCode lead, member and tools. Only the model is a local fixture."""
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import signal
import subprocess
import sys
import tempfile
import threading


def check(home, cli):
    project = home / "Shared 工作区"
    project.mkdir()
    artifact = project / "member.txt"
    outside = home / "outside.txt"
    env = dict(HOME=str(home), PATH=os.environ["PATH"], LANG="en_US.UTF-8",
               HTTP_PROXY="http://127.0.0.1:1", HTTPS_PROXY="http://127.0.0.1:1",
               NO_PROXY="127.0.0.1,localhost", OPENCODE_DISABLE_AUTOUPDATE="1",
               OPENCODE_DISABLE_MODELS_FETCH="1", OPENCODE_DISABLE_DEFAULT_PLUGINS="1",
               OPENCODE_DISABLE_LSP_DOWNLOAD="1", OPENCODE_DISABLE_AUTO_COMPACT="1")
    version = subprocess.check_output(["opencode", "--version"], env=env, cwd=project,
                                      text=True, timeout=10).strip().removeprefix("opencode v")
    if version not in ("1.3.3", "2.6.7"):
        raise RuntimeError("Use OpenCode 1.3.3 or 2.6.7")
    v2 = version == "2.6.7"
    protocol = "turnraft/v1"
    requests = []
    waiting = threading.Event()
    release = threading.Event()

    def response(index, tools):
        if index == 0:
            return json.dumps(dict(protocol=protocol, type="delegate", to="opencode:2",
                                   task="Write a one-line fixture to member.txt."))
        if index in (7, 8, 11, 12):
            return f"Private answer {index}"
        if index in (1, 2, 4):
            tool = "read" if index == 4 else "write"
            keys = tools[tool]["parameters"]["properties"]
            path = outside if index == 2 else artifact
            args = {"path" if "path" in keys else "filePath": str(path)}
            if tool == "write":
                args["content"] = "should be blocked" if index == 2 else "fixture-928\n"
            return dict(index=0, id=f"call_{index}", type="function",
                        function=dict(name=tool, arguments=json.dumps(args)))
        if index == 3:
            return "Member report: assignment complete."
        return json.dumps(dict(protocol=protocol, type="reply",
                               text="Checked fixture-928" if index == 5 else "Remembered fixture-928"))

    class Local(BaseHTTPRequestHandler):
        def do_POST(self):
            body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
            tools = {t["function"]["name"]: t["function"] for t in body.get("tools", [])}
            index = len(requests)
            requests.append((set(tools), body["messages"]))
            if index == 10:
                waiting.set()
                release.wait(30)
                return
            answer = response(index, tools)
            self.send_response(200)
            self.send_header("Content-Type", "text/event-stream")
            self.end_headers()
            # Narration before a tool must never be joined to the routing JSON.
            if isinstance(answer, dict):
                parts = [(dict(role="assistant", content="Checking workspace."), None),
                         (dict(tool_calls=[answer]), None), ({}, "tool_calls")]
            else:
                parts = [(dict(role="assistant", content=answer), None), ({}, "stop")]
            for delta, reason in parts:
                chunk = dict(id="chatcmpl-local", object="chat.completion.chunk", created=1,
                             model="fixture", choices=[dict(index=0, delta=delta, finish_reason=reason)])
                if reason:
                    chunk["usage"] = dict(prompt_tokens=35, completion_tokens=11, total_tokens=46)
                self.wfile.write(("data: " + json.dumps(chunk) + "\n\n").encode())
            self.wfile.write(b"data: [DONE]\n\n")

        def log_message(self, *args):
            pass

    def run(*args):
        proc = subprocess.run([cli, "teams", *args, "--json"], cwd=project, env=env,
                              capture_output=True, text=True, timeout=60)
        assert not proc.returncode, (proc.stderr[-350:], proc.stdout[-650:], [sorted(t) for t, _ in requests])
        return json.loads(proc.stdout)

    with ThreadingHTTPServer(("127.0.0.1", 0), Local) as server:
        threading.Thread(target=server.serve_forever, daemon=True).start()
        options = dict(baseURL=f"http://127.0.0.1:{server.server_port}/v1", apiKey="fixture")
        models = dict(fixture=dict(name="fixture"))
        # A permissive project default must not expand either team role.
        if v2:
            provider = dict(name="Local", package="@opencode/ai/providers/openai-compatible",
                            settings=options, models=models)
            build = dict(permissions=[dict(action=action, effect="allow", resource="*")
                                      for action in ("shell", "edit")])
            config = dict(model="local/fixture", providers=dict(local=provider), agents=dict(build=build))
        else:
            provider = dict(npm="@ai-sdk/openai-compatible", name="Local", options=options, models=models)
            build = dict(permission=dict(bash="allow", edit="allow"))
            config = dict(enabled_providers=["local"], model="local/fixture", small_model="local/fixture",
                          provider=dict(local=provider), agent=dict(build=build))
        native = project / "opencode.json"
        config["$schema"] = "https://opencode.ai/config.json"
        env["OPENCODE_CONFIG_CONTENT"] = json.dumps({"model": config.pop("model")})
        original = json.dumps(config)
        native.write_text(original)
        try:
            team = run("create", "fixture", "--workspace", project, "--lead", "opencode",
                       "--members", "opencode:2", "--write", "opencode:2")
            plan = run("chat", team["id"], "Please delegate the sample task.")
            assert plan["state"] == "review" and not artifact.exists() and len(requests) == 1
            job = run("approve", plan["id"], "--version", plan["version"])
            assert job["state"] == "done" and job["summary"] == "Checked fixture-928"
            assert artifact.read_text().strip() == "fixture-928"
            assert not outside.exists()
            assert len(requests) == 6, [sorted(t) for t, _ in requests]
            rejected = requests[3][1][-1]
            assert rejected["role"] == "tool" and rejected["tool_call_id"] == "call_2"
            assert "external_directory" in rejected["content"]
            assert ("permission.rejected" if v2 else "prevents you") in rejected["content"]
            report = job["chat"]["events"][2]
            assert report["from"] == "opencode:2" and report["text"] == "Member report: assignment complete."
            followup = run("say", plan["id"], "What did we check?", "--version", job["version"])
            assert followup["summary"] == "Remembered fixture-928" and len(requests) == 7
            for index, (tools, _) in enumerate(requests):
                assert "read" in tools and not (tools & {"bash", "shell", "execute", "task", "subagent"}), tools
                if index in (1, 2, 3):
                    assert "write" in tools
                else:
                    assert not (tools & {"write", "edit", "patch", "opencode_worktree_remove"}), tools
            assert "Please delegate" not in str(requests[1][1])
            assert report["text"] in str(requests[4][1])
            assert "fixture-928" in str(requests[5][1][-1])
            assert "Checked fixture-928" in str(requests[6][1])
            link = job["chat"]["opencode_threads"]["1"]
            assert link["write"] and link["id"].startswith("ses_")
            history = ["member-history", job["id"], "--call", "1"]
            page = run(*history)
            assert page["thread_id"] == link["id"] and not page["busy"] and not page["turns"]
            first = page["member_version"]
            for index in (7, 8):
                message = f"Private question {index}"
                page = run("member-say", job["id"], "--call", "1", message, "--version", page["member_version"])
                assert page["thread_id"] == link["id"] and page["total"] == index - 6
                assert page["turns"][-1]["messages"] == [
                    dict(type="user", text=message), dict(type="reply", text=f"Private answer {index}")]
                assert report["text"] in str(requests[index][1])
                assert "write" in requests[index][0] and not requests[index][0] & {"shell", "bash", "execute"}
            assert "Private answer 7" in str(requests[8][1])
            stale = subprocess.run([cli, "teams", "member-say", job["id"], "--call", "1",
                                    "Do not send", "--version", first], env=env, cwd=project,
                                   text=True, timeout=10, capture_output=True)
            assert stale.returncode and len(requests) == 9 and "Refresh first" in stale.stderr
            assert run(*history, "--before", "2")["turns"] == page["turns"][:1]
            latest = run("show", job["id"])
            assert "Private" not in str(latest) and latest["version"] == followup["version"]
            run("say", job["id"], "What did we check?", "--version", latest["version"])
            assert len(requests) == 10 and "Private" not in str(requests[9][1])
            # Stop a real client after the new user message is on disk. No
            # automatic retry. A new question requires an explicit acknowledgement.
            args = [cli, "teams", "member-say", job["id"], "--call", "1",
                    "Private interrupted request", "--version", page["member_version"]]
            child = subprocess.Popen(args, cwd=project, env=env,
                                     stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
            try:
                assert waiting.wait(25)
                busy = run(*history)
                assert busy["busy"] and "member_version" not in busy
                overlap = subprocess.run(args, cwd=project, env=env, capture_output=True, text=True, timeout=5)
                assert overlap.returncode and "Another team" in overlap.stderr and len(requests) == 11
                child.send_signal(signal.SIGINT)
                _, error = child.communicate(timeout=10)
                assert child.returncode and "Cancelled" in error and len(requests) == 11
            finally:
                release.set()
                if child.poll() is None:
                    child.kill()
                    child.wait(5)
            stopped = run(*history)
            assert stopped["after_stop"] and not stopped["busy"] and stopped["thread_id"] == link["id"], stopped
            assert stopped["total"] == 3 and stopped["turns"][-1]["aborted"]
            assert stopped["turns"][-1]["messages"] == [dict(type="user", text="Private interrupted request")]
            args[-1] = stopped["member_version"]
            refused = subprocess.run(args, cwd=project, env=env, capture_output=True, text=True, timeout=5)
            assert refused.returncode and "--after-stop" in refused.stderr and len(requests) == 11
            page = run("member-say", job["id"], "--call", "1", "Private new message", "--after-stop",
                       "--version", stopped["member_version"])
            assert not page["busy"] and not page["after_stop"] and page["thread_id"] == link["id"]
            assert page["turns"][:3] == stopped["turns"] and page["total"] == 4
            assert page["turns"][-1]["messages"][1]["text"] == "Private answer 11"
            assert "Private new message" in str(requests[11][1][-1]) and len(requests) == 12
            assert "Private interrupted request" in str(requests[11][1])
            assert "write" in requests[11][0] and not requests[11][0] & {"shell", "bash", "execute"}
            page = run("member-say", job["id"], "--call", "1", "Private normal follow-up",
                       "--version", page["member_version"])
            assert page["total"] == 5 and page["turns"][:3] == stopped["turns"]
            assert "Private" not in str(run("show", job["id"])) and len(requests) == 13
            for record in (home / ".turnraft" / "teams").glob("*.stops"):
                assert "Private" not in record.read_text()
            print(version, "interrupt, overlap, explicit continuation and next normal turn in same session OK")
            # The original assignment remains readable even after the current
            # roster no longer permits the write scope that was granted then.
            roster = home / ".turnraft" / "teams" / (team["id"] + ".team")
            stored = json.loads(roster.read_text())
            stored["writers"] = []
            roster.write_text(json.dumps(stored))
            restricted = run(*history)
            assert "member_version" not in restricted and restricted["turns"] == page["turns"]
            revoked = subprocess.run([cli, "teams", "member-say", job["id"], "--call", "1",
                                      "Do not send", "--version", page["member_version"]],
                                     env=env, cwd=project, text=True, timeout=10, capture_output=True)
            assert revoked.returncode and len(requests) == 13 and "Refresh first" in revoked.stderr
            print(version, "revoked member permission blocked follow-up, history preserved")
            print(version, "member resumed twice in original session, stale command blocked, no private text in lead")
            assert native.read_text() == original
            print(version, "review → member write → lead read → reply → follow-up, isolated role permissions OK")
        finally:
            server.shutdown()


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as directory:
        check(Path(directory).resolve(), Path(sys.argv[1]).resolve())
