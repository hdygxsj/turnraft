"""Opt-in Codex provider test, with disposable profiles and loopback-only generation."""
import http.server
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import threading
import uuid


class Capture(http.server.BaseHTTPRequestHandler):
    def do_POST(self):
        body = self.rfile.read(int(self.headers["content-length"]))
        self.server.requests.append(json.loads(body))
        self.send_response(400)
        self.send_header("Content-Type", "application/json")
        self.end_headers()
        self.wfile.write(b'{"error":{"type":"invalid_request_error","message":"local test stopped"}}')

    def log_message(self, *args):
        pass


def check(cli, home, server):
    directory = home / ".codex"
    profiles = home / ".turnraft"
    work = home / "bookstore"
    base = home / ".claude/projects/test"
    for folder in (directory, profiles, work, base):
        folder.mkdir(parents=True)
    key = str(uuid.uuid4())
    message = dict(role="user", content="test-private-message")
    source = base / (key + ".jsonl")
    source.write_text(json.dumps(dict(uuid=str(uuid.uuid4()), cwd=str(work), message=message, type="user")))
    conf = directory / "config.toml"
    original = ('model_provider="alpha"\nmodel="gpt-5.4"\n[model_providers.alpha]\n'
                'name="Test"\nbase_url="http://127.0.0.1:1/v1"\nwire_api="responses"\n')
    conf.write_text(original)
    items = []
    for i, port in enumerate([1, server.server_port]):
        profile = dict(id=f"dev{i}", protocol="openai-responses", name=f"Gateway{i}",
                       endpoint=f"http://127.0.0.1:{port}/v1", model="gpt-5.4")
        items.append(dict(profile=profile, secret=f"fake-key-demo-{i}"))
    (profiles / "codex.json").write_text(json.dumps(dict(profiles=items, backup=None, pending=None)))
    env = dict(HOME=str(home), CODEX_HOME=str(directory), PATH=os.environ["PATH"],
               HTTP_PROXY="http://127.0.0.1:1", HTTPS_PROXY="http://127.0.0.1:1",
               NO_PROXY="127.0.0.1,localhost")

    def run(*args):
        out = subprocess.check_output([cli, *args, "--json"], env=env, cwd=work, timeout=30, encoding="utf8")
        assert "fake-key-demo" not in out and "test-private-message" not in out
        return json.loads(out)

    def preview(args, leaving, returning, rerouted):
        before = conf.read_bytes()
        plan = run(*args)
        summary = plan["codex_history"]
        assert "projects" not in summary and str(work) not in json.dumps(plan)
        assert summary == dict(mode="endpoint_changed" if rerouted else "provider_changed",
                               leaving=leaving, returning=returning, rerouted=rerouted,
                               unchecked=0, project_count=1), summary
        full = run(*args, "--projects")
        assert full["version"] == plan["version"]
        assert full["codex_history"]["projects"] == [
            dict(path=str(work), leaving=leaving, returning=returning, rerouted=rerouted)]
        assert conf.read_bytes() == before
        return plan["version"]

    def change(args, *counts):
        version = preview(args, *counts)
        result = run(*args, "--version", version)
        assert result["applied"] and "codex_history" not in result

    def copy():
        return "codex:" + run("copy", "claude:" + key, "--to", "codex")["id"]

    def status(session):
        return run("codex-check", session, "--refresh")["status"]

    def files():
        return {p: p.read_bytes() for p in [source, *directory.glob("sessions/**/*.jsonl")]}

    backup = run("backups", "create", "codex")["id"]
    a = copy()
    assert status(a) == "listed"
    saved = files()
    change(["api", "switch", "codex", "dev0"], 1, 0, 0)
    assert saved == files()
    b = copy()
    assert (status(a), status(b)) == ("provider_filtered", "listed")
    saved = files()
    change(["api", "switch", "codex", "dev1"], 0, 0, 1)
    assert (status(a), status(b)) == ("provider_filtered", "listed")
    preview(["backups", "restore", "codex", backup], 1, 1, 0)
    assert saved == files() and not server.requests
    print("Provider filter and endpoint previews match Codex lists. No requests or session writes.")

    # Only this explicit, synthetic resume should send historical messages.
    probe = subprocess.run(["codex", "exec", "resume", "--skip-git-repo-check",
                            b.split(":")[1], "next-sample-question"],
                           env=env, cwd=work, capture_output=True, timeout=40)
    assert any("test-private-message" in str(r.get("input")) and "next-sample-question" in str(r.get("input"))
               for r in server.requests), probe.stderr[-400:]
    print("Explicit Codex resume sent both turns to the new loopback endpoint.")
    saved = files()
    change(["api", "restore", "codex"], 1, 1, 0)
    assert conf.read_text() == original and saved == files()
    assert (status(a), status(b)) == ("listed", "provider_filtered")
    print("Restoring settings reversed the provider filter and preserved session files.")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as tmp, http.server.HTTPServer(("127.0.0.1", 0), Capture) as server:
        server.requests = []
        threading.Thread(target=server.serve_forever, daemon=True).start()
        try:
            check(Path(sys.argv[1]).resolve(), Path(tmp).resolve(), server)
        finally:
            server.shutdown()
