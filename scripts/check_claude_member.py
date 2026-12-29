"""Optional integration test. Real Claude Code CLI, temporary HOME, loopback model."""

import http.server
import json
import os
import sys
import signal
import threading
import time
import uuid
import tempfile
import subprocess as sp
from pathlib import Path


class Server(http.server.BaseHTTPRequestHandler):
    def do_POST(self):
        req = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        if self.path.startswith("/v1/messages/count_tokens"):
            self.send_response(200)
            self.send_header("Content-Type", "application/json")
            self.end_headers()
            self.wfile.write(b'{"input_tokens":5}')
            return
        if not self.path.startswith("/v1/messages"):
            self.send_error(404)
            return
        base = dict(
            id="msg_" + uuid.uuid4().hex,
            type="message",
            model=req["model"],
            role="assistant",
            content=[],
            stop_reason=None,
            stop_sequence=None,
            usage=dict(input_tokens=12, output_tokens=0),
        )
        body = str(req["messages"][-1]["content"])
        read_file = False
        if permission_replies:
            observed_tools.append({tool["name"] for tool in req.get("tools", [])})
            reply = permission_replies.pop(0)
        elif "TURNRAFT BRIDGE" in body:
            leads.append(body)
            if "member result" in body:
                reply = json.dumps(
                    dict(protocol="turnraft/v1", type="reply", text="lead complete")
                )
            else:
                reply = json.dumps(
                    dict(
                        protocol="turnraft/v1",
                        type="delegate",
                        to="claude:2",
                        task="check the discount",
                    )
                )
        elif "TURNRAFT MEMBER" in body:
            read_file = True
            reply = ""
        elif "hold this follow-up" in body:
            waiting.set()
            release.wait(20)
            return
        elif "resume interrupted work" in body:
            context = str(req["messages"])
            reply = (
                "continued"
                if "local fixture value" in context and "TURNRAFT MEMBER" in context
                else "missing assignment"
            )
        elif "tool_result" in body and "local fixture value" in body:
            if outcome == "failed":
                self.send_response(400)
                self.send_header("Content-Type", "application/json")
                self.end_headers()
                self.wfile.write(
                    b'{"type":"error","error":{"type":"invalid_request_error","message":"model unavailable"}}'
                )
                return
            if outcome == "cancelled":
                waiting.set()
                release.wait(20)
                return
            reply = "member result"
        elif "private refund" in body:
            context = str(req["messages"])
            reply = "refund verified" if "tax result" in context and "local fixture value" in context else "context lost"
        elif "check tax" in body and "member result" in str(req["messages"]):
            reply = "tax result"
        else:
            reply = "fixture"
        self.send_response(200)
        self.send_header(
            "Content-Type",
            "text/event-stream" if req.get("stream") else "application/json",
        )
        self.end_headers()
        if not req.get("stream"):
            base.update(stop_reason="end_turn", content=[dict(type="text", text=reply)])
            self.wfile.write(json.dumps(base).encode())
            return
        for part in [
            dict(type="message_start", message=base),
            dict(
                type="content_block_start",
                index=0,
                content_block=dict(
                    type="tool_use", id="toolu_read", name="Read", input={}
                )
                if read_file
                else dict(type="text", text=""),
            ),
            dict(
                type="content_block_delta",
                index=0,
                delta=dict(
                    type="input_json_delta",
                    partial_json=json.dumps(dict(file_path=str(work / "test.txt"))),
                )
                if read_file
                else dict(type="text_delta", text=reply),
            ),
            dict(type="content_block_stop", index=0),
            dict(
                type="message_delta",
                delta=dict(
                    stop_reason="tool_use" if read_file else "end_turn",
                    stop_sequence=None,
                ),
                usage=dict(output_tokens=4),
            ),
            dict(type="message_stop"),
        ]:
            self.wfile.write(
                f"event: {part['type']}\ndata: {json.dumps(part)}\n\n".encode()
            )
            self.wfile.flush()

    def log_message(self, *_):
        pass


with (
    tempfile.TemporaryDirectory() as temp,
    http.server.HTTPServer(("127.0.0.1", 0), Server) as server,
):
    threading.Thread(target=server.serve_forever, daemon=True).start()
    home = Path(temp).resolve()
    work = home / "Shared 工作区"
    work.mkdir()
    (work / "test.txt").write_text("local fixture value\n")
    config = home / ".claude"
    config.mkdir()
    env = dict(
        HOME=str(home),
        CLAUDE_CONFIG_DIR=str(config),
        PATH=os.environ["PATH"],
        LANG="en_US.UTF-8",
        ANTHROPIC_BASE_URL=f"http://127.0.0.1:{server.server_port}",
        ANTHROPIC_API_KEY="local-turnraft-test",
        CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC="1",
        HTTP_PROXY="http://127.0.0.1:1",
        HTTPS_PROXY="http://127.0.0.1:1",
        NO_PROXY="localhost,127.0.0.1",
    )
    binary = Path(
        sys.argv[1] if len(sys.argv) > 1 else "target/debug/turnraft"
    ).resolve()
    leads = []
    permission_replies = []
    observed_tools = []
    waiting = threading.Event()
    release = threading.Event()
    outcome = "done"

    def teams(*args, fail=False):
        result = sp.run(
            [binary, "teams", *args],
            cwd=work,
            env=env,
            capture_output=True,
            text=True,
            timeout=60,
        )
        if fail:
            assert (
                result.returncode
                and not result.stdout
                and "tax result" not in result.stderr
            )
            return result.stderr
        assert result.returncode == 0, (result.stdout[:1500], result.stderr[:300])
        return json.loads(result.stdout)

    team = teams(
        "create",
        "Bookstore",
        "--workspace",
        work,
        "--lead",
        "claude",
        "--members",
        "claude:2",
    )
    review = teams("chat", team["id"], "ask a colleague")
    run = review["id"]
    assert review["state"] == "review" and "claude_threads" not in review["chat"]
    job = teams("approve", run, "--version", review["version"])
    assert job["summary"] == "lead complete" and "member_turns" not in job["chat"]
    link = job["chat"]["claude_threads"]["1"]
    session = link["id"]
    assert not link["write"] and len(leads) == 2 and session not in str(leads)

    def check_usage(requests):
        usage = teams("usage", run)
        lead, member = usage["threads"]
        assert lead["status"] == "unlinked" and lead["total"] == 0
        assert member["status"] == "ok" and member["agent"] == "claude:2" and member["call"] == 1
        assert member["input"] == 12 * requests and member["output"] == 4 * requests
        assert usage["total"] == member["total"] == 16 * requests
        assert all(marker not in str(usage) for marker in (session, "tax result", "private refund", str(home)))

    check_usage(2)  # Read tool and final response
    query = ("member-history", run, "--call", "1")
    assert teams(*query)["total"] == 0
    result = sp.run(
        [
            "claude",
            "--print",
            "--output-format",
            "text",
            "--strict-mcp-config",
            "--tools",
            "Read,Glob,Grep",
            "--permission-mode",
            "dontAsk",
            "--resume",
            session,
        ],
        input="check tax",
        cwd=work,
        env=env,
        capture_output=True,
        text=True,
        timeout=30,
    )
    assert result.returncode == 0 and result.stdout.strip() == "tax result", result
    follow = teams(*query)
    assert follow["total"] == 1 and not follow["busy"]
    assert follow["member"] == "claude:2" and follow["thread_id"] == session
    assert follow["turns"][0]["messages"] == [
        dict(type="user", text="check tax"),
        dict(type="reply", text="tax result"),
    ]
    assert follow["member_destination"]["state"] == "unknown", follow.keys()
    assert follow["member_destination"]["origin"] == env["ANTHROPIC_BASE_URL"]
    send = ("member-say", run, "--call", "1", "private refund", "--version", follow["member_version"])
    teams(*send, fail=True)
    sent = teams(*send, "--confirm-settings")
    assert sent["thread_id"] == session and sent["member_destination"]["state"] == "same"
    assert sent["turns"][-1]["messages"] == [
        dict(type="user", text="private refund"),
        dict(type="reply", text="refund verified"),
    ], sent["turns"][-1]
    check_usage(4)  # External resume and one private question
    teams(*send, "--confirm-settings", fail=True)
    assert sent == teams(*query)
    older = teams(*query, "--before", "2")
    assert len(older["turns"]) == 1 and "member_version" not in older
    roster = home / ".turnraft" / "teams" / (team["id"] + ".team")
    saved = roster.read_text()
    roster.write_text(json.dumps(dict(json.loads(saved), members=["codex"], writers=[])))
    revoked = teams(*query)
    assert revoked["turns"] == sent["turns"] and "member_version" not in revoked
    teams(*send[:-1], sent["member_version"], "--confirm-settings", fail=True)
    roster.write_text(saved)
    assert sent == teams(*query)
    assert job == teams("show", run)
    (path,) = config.rglob(session + ".jsonl")
    original = path.read_text()
    assert "check the discount" in original and "local fixture value" in original
    path.write_text(original.replace("check the discount", "different task"))
    teams(*query, fail=True)
    path.write_text(original)
    teams("say", run, "finish", "--version", job["version"])
    assert len(leads) == 3 and all(
        term not in leads[-1] for term in ["check tax", "tax result", "private refund", "refund verified", session]
    )
    print(
        "Claude Code member session, resume, local history, origin checks and lead isolation passed"
    )

    # One failed member and one cancelled reassignment. Both have read the
    # fixture file, neither has returned a report to the lead.
    review = teams("chat", team["id"], "check twice")
    run = review["id"]
    original_leads = list(leads)
    histories = []
    for call, outcome in enumerate(("failed", "cancelled"), 1):
        waiting.clear()
        release.clear()
        with sp.Popen(
            [binary, "teams", "approve", run, "--version", review["version"]],
            env=env,
            cwd=work,
            stdout=sp.PIPE,
            stderr=sp.PIPE,
            text=True,
        ) as child:
            try:
                if outcome == "cancelled":
                    assert waiting.wait(25)
                    teams("cancel", run)
                out, err = child.communicate(timeout=30)
                assert child.returncode != 0, err
            finally:
                release.set()
                if child.poll() is None:
                    child.send_signal(signal.SIGINT)
                    child.communicate(timeout=10)
        job = json.loads(out)
        assert job["state"] == outcome and "member_turns" not in job["chat"]
        assert all(event["type"] != "report" for event in job["chat"]["events"])
        assert leads == original_leads
        session = job["chat"]["claude_threads"][str(call)]["id"]
        query = ("member-history", run, "--call", str(call))
        empty = teams(*query)
        assert empty["total"] == 0 and not empty["busy"]
        if outcome == "failed":
            # Interrupt a subsequent native follow-up while the model is busy.
            waiting.clear()
            release.clear()
            hold = (
                "member-say", run, "--call", str(call), "hold this follow-up",
                "--version", empty["member_version"], "--after-stop", "--confirm-settings",
            )
            with sp.Popen(
                [binary, "teams", *hold],
                cwd=work,
                env=env,
                stdin=sp.DEVNULL,
                stdout=sp.PIPE,
                stderr=sp.PIPE,
            ) as client:
                try:
                    assert waiting.wait(25)
                    # Claude buffers JSONL writes. Observe the pending row before
                    # signalling the process so the test also covers live sessions.
                    for _ in range(80):
                        if teams(*query)["busy"]:
                            break
                        time.sleep(0.05)
                    else:
                        raise AssertionError(
                            "Claude did not publish the pending user row"
                        )
                    assert "Another team" in teams(*hold, fail=True)
                    client.send_signal(signal.SIGINT)
                    stdout, stderr = client.communicate(timeout=10)
                    assert client.returncode and not stdout and b"hold this follow-up" not in stderr
                finally:
                    release.set()
                    if client.poll() is None:
                        client.kill()
            stopped = teams(*query)
            assert not stopped["busy"] and stopped["turns"][0]["aborted"]
            assert not stopped["turns"][0]["messages"]
        pending = teams(*query)
        assert pending["after_stop"] and "member_version" in pending, pending.keys()
        resume = ("member-say", run, "--call", str(call), "resume interrupted work",
                  "--version", pending["member_version"], "--confirm-settings")
        teams(*resume, fail=True)
        resumed = teams(*resume, "--after-stop")
        history = teams(*query)
        assert not history["after_stop"] and history == resumed
        assert not history["busy"] and history["thread_id"] == session
        assert history["total"] == (2 if outcome == "failed" else 1)
        assert history["turns"][-1]["messages"] == [
            dict(type="user", text="resume interrupted work"),
            dict(type="reply", text="continued"),
        ]
        assert all(
            s not in str(history)
            for s in [
                "local fixture value",
                "model unavailable",
                "TURNRAFT MEMBER",
                "hold this follow-up",
            ]
        )
        assert job == teams("show", run) and leads == original_leads
        histories.append(history)
        if outcome == "failed":
            review = teams(
                "reassign", run, "--to", "claude:2", "--version", job["version"]
            )
            assert review["state"] == "review" and not review["chat"]["auto"]
    assert histories[0]["thread_id"] != histories[1]["thread_id"]
    assert histories[0] == teams("member-history", run, "--call", "1")
    print(
        "Claude failed and cancelled assignments, SIGINT, reassignment and verified native continuation passed"
    )

    # Capture the native Claude tool lists, including both lead resumptions.
    guest = "claude:sub1"
    permission_replies.extend([
        json.dumps(dict(protocol="turnraft/v1", type="invite", agent="claude", role="Editor",
                        task="Draft the note")),
        "Note drafted",
        json.dumps(dict(protocol="turnraft/v1", type="delegate", to=guest, task="Review the note")),
        "Note checked",
        json.dumps(dict(protocol="turnraft/v1", type="reply", text="Done")),
    ])
    review = teams("chat", team["id"], "Prepare and review a note", "--route", "+claude,@1")
    run = review["id"]
    again = teams("approve", run, "--version", review["version"], "--invite", "--write-once")
    assert again["state"] == "review" and not again["chat"]["guests"][guest]["write"]
    done = teams("approve", run, "--version", again["version"], "--invite")
    assert done["state"] == "done" and done["chat"]["write_once"] == [1]
    assert not permission_replies and len(observed_tools) == 5
    for i, tools in enumerate(observed_tools):
        assert "Read" in tools and "Bash" not in tools
        assert tools & {"Edit", "Write"} == ({"Edit", "Write"} if i == 1 else set())
    writer = teams("member-history", run, "--call", "1")
    reader = teams("member-history", run, "--call", "2")
    assert writer["write"] and writer["write_once"] and "member_version" not in writer
    assert not reader["write"] and reader["thread_id"] != writer["thread_id"]
    teams("member-say", run, "--call", "1", "Do not send",
          "--version", reader["member_version"], "--confirm-settings", fail=True)
    assert teams("show", run) == done
    print("Claude Code exposed edit tools only on the approved assignment and prevented writer follow-up")
