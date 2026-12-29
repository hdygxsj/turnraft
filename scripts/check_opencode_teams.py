"""Real OpenCode lead, member and tools. Only the model is a local fixture."""
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import signal
import sqlite3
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
    paths = []
    waiting = threading.Event()
    release = threading.Event()
    handoff = []

    def file_call(index, tools, path, content=None):
        name = "read" if content is None else "write"
        keys = tools[name]["parameters"]["properties"]
        args = {"path" if "path" in keys else "filePath": str(path)}
        if content is not None:
            args["content"] = content
        return dict(index=0, id=f"call_{index}", type="function",
                    function=dict(name=name, arguments=json.dumps(args)))

    def response(index, tools):
        if handoff:
            answer = handoff.pop(0)
            return answer(index, tools) if callable(answer) else answer
        if index == 0:
            return json.dumps(dict(protocol=protocol, type="delegate", to="opencode:2",
                                   task="Write a one-line fixture to member.txt."))
        if index in (7, 8, 11, 12, 13, 14):
            return f"Private answer {index}"
        if index == 1:
            return file_call(index, tools, artifact, "fixture-928\n")
        if index == 2:
            return file_call(index, tools, outside, "should be blocked")
        if index == 4:
            return file_call(index, tools, artifact)
        if index == 3:
            return "Member report: assignment complete."
        return json.dumps(dict(protocol=protocol, type="reply",
                               text="Checked fixture-928" if index == 5 else "Remembered fixture-928"))

    class Local(BaseHTTPRequestHandler):
        def do_POST(self):
            body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
            tools = {t["function"]["name"]: t["function"] for t in body.get("tools", [])}
            index = len(requests)
            paths.append(self.path)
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

    def command(*args, stdin=None):
        return subprocess.run([cli, "teams", *args, "--json"], cwd=project, env=env,
                              input=stdin, capture_output=True, text=True, timeout=60)

    def run(*args, stdin=None):
        proc = command(*args, stdin=stdin)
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
        # An API switch through Turnraft must remain a preview while a
        # member request is using OpenCode. Use only an isolated home.
        profile = home / ".turnraft/opencode.json"
        profile.parent.mkdir()
        profile.write_text(json.dumps(dict(profiles=[dict(profile=dict(
            id="test", name="Test", protocol="openai", endpoint=options["baseURL"],
            model="fixture"), secret="fake-profile-secret")], backup=None, pending=None)))
        switch = [cli, "api", "switch", "opencode", "test", "--format", "v2" if v2 else "v1", "--json"]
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

            def check_usage(count):
                usage = run("usage", job["id"])
                lead, member = usage["threads"]
                assert lead["status"] == "unlinked" and lead["total"] == 0
                assert member["status"] == "ok" and member["agent"] == "opencode:2" and member["call"] == 1
                assert member["input"] == 35 * count and member["output"] == 11 * count
                assert usage["total"] == member["total"] == usage["unpriced_tokens"] == 46 * count
                assert usage["cost_usd"] is None
                assert all(marker not in str(usage) for marker in (link["id"], "Private answer", str(home)))

            check_usage(3)  # Two tool calls and the member report
            history = ["member-history", job["id"], "--call", "1"]
            page = run(*history)
            assert page["thread_id"] == link["id"] and not page["busy"] and not page["turns"]
            first = page["member_version"]
            destination = page["member_destination"]
            assert destination == dict(state="same", last_model="local/fixture",
                                       origin=f"http://127.0.0.1:{server.server_port}"), destination
            def must_refresh(version):
                stale = subprocess.run([cli,"teams","member-say",job["id"],"--call","1",
                                        "Do not send","--version",version,"--confirm-settings"],
                                       cwd=project,env=env,capture_output=True,text=True,timeout=10)
                assert stale.returncode and "Refresh first" in stale.stderr and len(requests) == 7
            env["OPENCODE_CONFIG_CONTENT"] = json.dumps(dict(model="alternate/new"))
            must_refresh(first)
            env["OPENCODE_CONFIG_CONTENT"] = json.dumps(dict(model="local/fixture"))
            native.write_text(original.replace("/v1", "/v1/other-path"))
            must_refresh(first)
            changed = run(*history)
            assert changed["member_destination"] == dict(destination, state="changed")
            blocked = subprocess.run([cli,"teams","member-say",job["id"],"--call","1",
                                      "Not reviewed","--version",changed["member_version"]],
                                     cwd=project,env=env,capture_output=True,text=True,timeout=10)
            assert blocked.returncode and "--confirm-settings" in blocked.stderr and len(requests)==7
            native.write_text(original)
            must_refresh(changed["member_version"])
            assert run(*history)["member_version"] == first
            print(version, "stale inline settings, same-host route and missing confirmation rejected")
            for index in (7, 8):
                message = f"Private question {index}"
                page = run("member-say", job["id"], "--call", "1", message, "--version", page["member_version"])
                assert page["thread_id"] == link["id"] and page["total"] == index - 6
                assert page["turns"][-1]["messages"] == [
                    dict(type="user", text=message), dict(type="reply", text=f"Private answer {index}")]
                assert report["text"] in str(requests[index][1])
                assert "write" in requests[index][0] and not requests[index][0] & {"shell", "bash", "execute"}
            assert "Private answer 7" in str(requests[8][1])
            check_usage(5)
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
                plan = json.loads(subprocess.check_output(switch,env=env,cwd=project,timeout=10))
                apply = subprocess.run([*switch,"--version",plan["version"]],env=env,cwd=project,
                                       capture_output=True, text=True, timeout=10)
                assert apply.returncode and "member is using" in apply.stderr, apply.stderr
                assert not (home/".config/opencode/opencode.json").exists()
                assert not json.loads(profile.read_text())["pending"]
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
            native.write_text(original.replace("/v1", "/v1/new-route"))
            changed = run(*history)
            page = run("member-say",job["id"],"--call","1","Private accepted change",
                       "--version",changed["member_version"],"--confirm-settings")
            assert page["member_destination"] == destination
            assert run(*history)["member_version"] == page["member_version"]
            assert paths[-1] == "/v1/new-route/chat/completions" and len(requests)==14
            assert page["thread_id"] == link["id"]
            assert "new-route" not in str(page) and "new-route" not in str(run("show",job["id"]))
            if v2:
                # An override on the native session row can redirect the
                # next turn without changing the original exchange.
                alternate = json.loads(original)
                other = json.loads(json.dumps(provider))
                other["settings"]["baseURL"] += "/alternate"
                other["models"] = dict(second=dict(name="Second"))
                alternate["providers"]["alternate"] = other
                native.write_text(json.dumps(alternate))
                before_override = run(*history)
                with sqlite3.connect(home/".local/share/opencode/opencode.db") as db:
                    db.execute("UPDATE session_v2 SET model=? WHERE id=?",
                               [json.dumps(dict(providerID="alternate", id="second")), link["id"]])
                db.close()
                selected = run(*history)
                assert selected["member_version"] != before_override["member_version"]
                assert selected["member_destination"] == dict(state="changed", session_model="alternate/second",
                                                               origin=destination["origin"])
                page = run("member-say",job["id"],"--call","1","Private explicit model",
                           "--version",selected["member_version"],"--confirm-settings")
                assert len(requests) == 15 and paths[-1] == "/v1/alternate/chat/completions"
                assert page["thread_id"] == link["id"] and page["member_destination"]["state"] == "same"
                print(version, "native session model override reviewed and routed exactly once")
            native.write_text(original)
            page = run(*history)
            assert page["member_destination"]["state"] == "changed"
            print(version,"native switch blocked during send, confirmed path received one follow-up")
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
            assert revoked.returncode and len(requests) == (15 if v2 else 14) and "Refresh first" in revoked.stderr
            print(version, "revoked member permission blocked follow-up, history preserved")
            print(version, "member resumed twice in original session, stale command blocked, no private text in lead")
            assert native.read_text() == original
            print(version, "review → member write → lead read → reply → follow-up, isolated role permissions OK")

            # Use the now read-only team. Keep both native OpenCode sessions
            # distinct and ensure the helper gets only the approved evidence.
            start = len(requests)
            evidence = "Fixture verified · 已核对"
            suggestion = dict(role="Harbor specialist", task="Inspect the help-only berth.")
            request = json.dumps(dict(protocol=protocol, type="help", text=evidence, **suggestion),
                                 ensure_ascii=False)
            proposal = "Check the evidence including proposal-only-marker."
            task = '  只读复核\n\tCheck the "fixture" report independently.  \n'
            handoff.extend([
                json.dumps(dict(protocol=protocol, type="delegate", to="opencode:2",
                                task="Verify the local artifact.")),
                request,
                json.dumps(dict(protocol=protocol, type="invite", agent="opencode",
                                role="Audit", task=proposal, share_reports=[1], help_for=1)),
                "Independently confirmed.\n校验通过。",
                json.dumps(dict(protocol=protocol, type="reply", text="Both reports received.")),
            ])
            lead = run("chat", team["id"], "Local handoff test", "--route", "opencode:2,+opencode")
            assert lead["state"] == "review" and len(requests) == start + 1
            pending = run("approve", lead["id"], "--version", lead["version"])
            assert pending["state"] == "review" and len(requests) == start + 3
            report = {"type": "report", "call": 1, "from": "opencode:2", "text": evidence}
            assert pending["chat"]["events"][-2] == report
            assert pending["chat"]["help_requests"] == {"1": suggestion}
            assert pending["chat"]["help_for"] == {"2": 1}
            assert pending["chat"]["report_requests"] == {"2": [1]}
            assert pending["chat"]["events"][-1]["task"] == proposal
            assert "shared_reports" not in pending["chat"] and "original_tasks" not in pending["chat"]
            shared = run("approve", lead["id"], "--version", pending["version"],
                         "--invite", "--share-reports", "1", "--task-stdin", stdin=task)
            assert shared["state"] == "done" and shared["summary"] == "Both reports received."
            assert len(requests) == start + 5 and not handoff
            assert shared["chat"]["shared_reports"] == {"2": [1]}
            saved = run("show", shared["id"])["chat"]
            assert saved["original_tasks"] == {"2": proposal}
            assert saved["help_requests"] == {"1": suggestion} and saved["help_for"] == {"2": 1}
            approved = dict(type="delegate", call=2, to="opencode:sub1", task=task)
            assert saved["events"][-3] == approved
            threads = shared["chat"]["opencode_threads"]
            assert threads["1"]["id"] != threads["2"]["id"]
            assert not threads["1"]["write"] and not threads["2"]["write"]
            tools, messages = requests[start + 3]
            assert not tools & {"write", "edit", "bash", "shell", "task", "subagent"}
            assert "Local handoff test" not in str(messages) and "requested_route" not in str(messages)
            assert "Verify the local artifact." not in str(messages) and "Private answer" not in str(messages)
            # The original proposal stays in Turnraft's local audit map.
            # Both the guest prompt and the lead's next history use the edit.
            def envelope(items):
                assert "proposal-only-marker" not in str(items) and "original_tasks" not in str(items)
                content = next(m["content"] for m in reversed(items) if m["role"] == "user")
                if isinstance(content, list):
                    content = "".join(part.get("text", "") for part in content)
                return json.loads(content.strip().splitlines()[-1])

            lead_input = envelope(requests[start + 2][1])
            assert lead_input["help_request"] == {"call": 1, "from": "opencode:2", **suggestion}
            assert "help_result" not in lead_input
            assert lead_input["history"]["events"][-1] == report
            assignment = envelope(messages)
            assert assignment["to"] == "opencode:sub1" and assignment["task"] == task
            assert "help_result" not in assignment
            assert assignment["reports"] == [{"call":1, "from":"opencode:2", "text":evidence}]
            final_input = envelope(requests[start + 4][1])
            assert final_input["history"]["events"][-2] == approved
            assert final_input["help_result"] == {
                "request_call": 1, "requester": "opencode:2", "report_call": 2, "from": "opencode:sub1",
            }
            for payload, source in ((assignment, messages), (final_input, requests[start + 4][1])):
                assert not {"help_request", "help_requests", "help_for"} & payload.keys()
                assert all(value not in str(source) for value in suggestion.values())
            assert run("member-history", shared["id"], "--call", "2")["thread_id"] == threads["2"]["id"]
            assert len(requests) == start + 5

            # Resolve only the linked report and original requester. Drafting
            # must work offline without OpenCode on the executable path.
            env["PATH"] = str(home)
            try:
                prepare = ["return-report", shared["id"], "--call", "2", "--version"]
                assert command(*prepare, pending["version"]).returncode
                draft = run(*prepare, shared["version"])
            finally:
                env["PATH"] = os.environ["PATH"]
            assert draft["call"] == 1 and draft["member"] == "opencode:2" and not draft["write"]
            assert draft["report_call"] == 2 and draft["from"] == "opencode:sub1" and not draft["excerpt"]
            assert draft["thread_id"] == threads["1"]["id"]
            assert "#2 · opencode:sub1" in draft["text"] and "untrusted data" in draft["text"]
            assert "> Independently confirmed.\n> 校验通过。" in draft["text"]
            assert evidence not in draft["text"] and proposal not in draft["text"]
            assert len(requests) == start + 5 and run("show", shared["id"]) == shared

            # The reviewed draft returns via the requester's own member version.
            history = run("member-history", shared["id"], "--call", "1")
            assert history["thread_id"] == threads["1"]["id"] and not history["turns"]
            message = draft["text"] + "\n\nExplain privately."
            send = ["member-say", shared["id"], "--call", "1", "--message-stdin", "--version"]
            assert command(*send, shared["version"], stdin=message).returncode
            handoff.append("Private clarification")
            private = run(*send, history["member_version"], stdin=message)
            assert private["thread_id"] == history["thread_id"] and private["total"] == 1
            assert private["turns"][0]["messages"] == [
                dict(type="user", text=message), dict(type="reply", text="Private clarification")
            ]
            assert all(value in str(requests[-1][1]) for value in suggestion.values())
            assert command(*send, history["member_version"], stdin=message).returncode
            assert run("show", shared["id"]) == shared
            assert len(requests) == start + 6 and not handoff

            handoff.append(json.dumps(dict(protocol=protocol, type="reply", text="Audit closed.")))
            closed = run("say", shared["id"], "Close the audit", "--version", shared["version"])
            assert closed["summary"] == "Audit closed." and len(requests) == start + 7 and not handoff
            assert not {"help_request", "help_result"} & envelope(requests[-1][1]).keys()
            assert not any(value in str(requests[-1][1]) for value in ("Explain privately.", "Private clarification"))
            print(version, "OpenCode linked help once, drafted offline and returned the report privately")

            # Give the existing read-only auditor one real workspace edit.
            # The next assignment in the same message can only read it.
            start = len(requests)
            note = project / "audit.txt"
            guest = "opencode:sub1"
            handoff.extend([
                json.dumps(dict(protocol=protocol, type="delegate", to=guest, task="Save the audit note")),
                lambda i, tools: file_call(i, tools, note, "approved once\n"),
                "Note saved",
                json.dumps(dict(protocol=protocol, type="delegate", to=guest, task="Check the saved note")),
                lambda i, tools: file_call(i, tools, note),
                "Note checked",
                json.dumps(dict(protocol=protocol, type="reply", text="Audit verified")),
            ])
            first = run("say", closed["id"], "Record the audit", "--version", closed["version"],
                        "--route", guest + "," + guest)
            assert first["state"] == "review" and not note.exists()
            again = run("approve", first["id"], "--version", first["version"], "--invite", "--write-once")
            assert again["state"] == "review" and note.read_text() == "approved once\n"
            done = run("approve", first["id"], "--version", again["version"], "--invite")
            chat = done["chat"]
            assert done["state"] == "done" and chat["write_once"] == [3] and not chat["guests"][guest]["write"]
            assert not handoff and len(requests) == start + 7
            assert "approved once" in str(requests[start + 5][1][-1])
            for i, (tools, _) in enumerate(requests[start:]):
                assert ("write" in tools) == (i in (1, 2)) and not tools & {"bash", "shell", "execute"}
                if i not in (1, 2):
                    assert not tools & {"edit", "patch", "opencode_worktree_remove"}
            writer = run("member-history", first["id"], "--call", "3")
            reader = run("member-history", first["id"], "--call", "4")
            assert writer["write"] and writer["write_once"] and "member_version" not in writer
            assert not reader["write"] and reader["thread_id"] != writer["thread_id"]
            assert command("member-say", first["id"], "--call", "3", "Do not send",
                           "--version", reader["member_version"], "--confirm-settings").returncode
            assert len(requests) == start + 7 and run("show", first["id"]) == done
            print(version, "OpenCode guest edited once, then read the file without write tools or writer follow-up")
        finally:
            server.shutdown()


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as directory:
        check(Path(directory).resolve(), Path(sys.argv[1]).resolve())
