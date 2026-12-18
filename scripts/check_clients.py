"""Opt-in compatibility check with installed Codex and Claude Code CLIs.

Uses a synthetic conversation, temporary homes and a loopback test endpoint.
The local endpoint intentionally refuses generation after observing the history.
"""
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
        for role, text in PAIRS:
            block = "input_text" if role == "user" else "output_text"
            emit("response_item", type="message", role=role, content=[dict(type=block, text=text)])
            kind = "user_message" if role == "user" else "agent_message"
            emit("event_msg", type=kind, message=text)
    return session, path


def check_order(data):
    text = json.dumps(data)
    offset = 0
    for _, line in PAIRS:
        offset = text.index(line, offset) + len(line)


def check_codex(options, session):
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
        for i, name in enumerate(["thread/read", "thread/resume"], 2):
            params = dict(threadId=session)
            if name == "thread/read":
                params["includeTurns"] = True
            turns = rpc(i, name, params)["thread"]["turns"]
            assert len(turns) == 2
            check_order(turns)
            print(f"Codex {name} returned both turns")
    finally:
        signal.alarm(0)
        server.terminate()
        try:
            server.wait(timeout=5)
        except subprocess.TimeoutExpired:
            server.kill()
            server.wait()


def check_claude(options, session):
    requests = []

    class Capture(http.server.BaseHTTPRequestHandler):
        def do_POST(self):
            body = self.rfile.read(int(self.headers["content-length"]))
            requests.append(json.loads(body).get("messages", []))
            self.send_response(400)
            self.send_header("Content-Type", "application/json")
            self.end_headers()
            self.wfile.write(b'{"type":"error","error":{"type":"invalid_request_error","message":"local test stopped"}}')

        def log_message(self, *args):
            pass

    with http.server.HTTPServer(("127.0.0.1", 0), Capture) as srv:
        threading.Thread(target=srv.serve_forever, daemon=True).start()
        env = dict(options["env"], ANTHROPIC_BASE_URL=f"http://127.0.0.1:{srv.server_port}",
                   ANTHROPIC_API_KEY="local-test", CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC="1")
        try:
            subprocess.run(
                ["claude", "--resume", session, "-p", "Next sample question",
                 "--tools", "", "--strict-mcp-config"],
                **{**options, "env": env}, capture_output=True, timeout=40, check=False
            )
        finally:
            srv.shutdown()
    request = next(r for r in requests if "Next sample question" in json.dumps(r))
    check_order(request)
    print("Claude Code --resume included all four messages in the loopback request")


def timed_out(*_):
    raise TimeoutError("Codex app-server did not reply")


def main(root, cli):
    home = root / "home"
    project = root / "示例项目"
    project.mkdir()
    (home / ".claude").mkdir(parents=True)
    env = dict(HOME=str(home), PATH=os.environ["PATH"], LANG="en_US.UTF-8",
               CLAUDE_CONFIG_DIR=str(home / ".claude"), CODEX_HOME=str(home / ".codex"))
    options = dict(env=env, cwd=project, text=True)

    def migrate(key, to):
        return json.loads(subprocess.check_output(
            [cli, "migrate", key, "--to", to, "--json"], **options, timeout=15
        ))

    session, path = sample(home / ".codex", project)
    original = path.read_bytes()
    claude = migrate("codex:" + session, "claude")
    codex = migrate("claude:" + claude["id"], "codex")
    assert path.read_bytes() == original and claude["count"] == codex["count"] == 4
    check_codex(options, codex["id"])
    check_claude(options, claude["id"])


if __name__ == "__main__":
    signal.signal(signal.SIGALRM, timed_out)
    binary = Path(sys.argv[1] if len(sys.argv) > 1 else "target/debug/turnraft").resolve()
    with tempfile.TemporaryDirectory(prefix="turnraft-") as temp:
        main(Path(temp).resolve(), binary)
