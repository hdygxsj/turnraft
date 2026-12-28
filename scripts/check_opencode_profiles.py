"""Check real OpenCode provider routing against a loopback-only test endpoint."""
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import threading


def check(home, cli):
    project = home / "workspace"
    project.mkdir()
    env = dict(HOME=str(home), PATH=os.environ["PATH"], LANG="en_US.UTF-8",
               HTTP_PROXY="http://127.0.0.1:1", HTTPS_PROXY="http://127.0.0.1:1",
               NO_PROXY="127.0.0.1,localhost", OPENCODE_DISABLE_AUTOUPDATE="1",
               OPENCODE_DISABLE_MODELS_FETCH="1", OPENCODE_DISABLE_DEFAULT_PLUGINS="1",
               OPENCODE_DISABLE_LSP_DOWNLOAD="1", OPENCODE_DISABLE_AUTO_COMPACT="1")
    version = subprocess.check_output(["opencode", "--version"], env=env, cwd=project,
                                      text=True, timeout=10).strip().removeprefix("opencode v")
    if version not in ("1.3.3", "2.6.7"):
        raise RuntimeError("Use OpenCode 1.3.3 or 2.6.7 for this compatibility check")
    v2 = version == "2.6.7"
    routes = {"openai": "/v1/chat/completions", "anthropic": "/v1/messages"}
    if v2:
        routes["openai-responses"] = "/v1/responses"
    seen = []
    secret = "local-only-fixture-key"

    class Probe(BaseHTTPRequestHandler):
        def do_POST(self):
            body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
            seen.append((self.path, body.get("model"),
                         self.headers.get("authorization") == "Bearer " + secret,
                         self.headers.get("x-api-key") == secret))
            self.send_response(400)
            self.send_header("Content-Type", "application/json")
            self.end_headers()
            self.wfile.write(b'{"error":{"type":"invalid_request_error","message":"test stopped"}}')

        def log_message(self, *args):
            pass

    path = home / ".config/opencode/opencode.jsonc"
    path.parent.mkdir(parents=True, exist_ok=True)
    original = b'{\n  // Keep this comment\n  "$schema": "https://opencode.ai/config.json",\n  "model": "original/default"\n}\n'
    path.write_bytes(original)
    state = home / ".turnraft/opencode.json"
    state.parent.mkdir()

    def api(*args):
        proc = subprocess.run([cli, "api", *args, "--json"], cwd=project, env=env,
                              capture_output=True, text=True, timeout=10)
        assert secret not in proc.stdout + proc.stderr
        assert proc.returncode == 0, proc.stderr
        return json.loads(proc.stdout)

    def change(*args):
        before = path.read_bytes()
        preview = api(*args)
        assert not preview["applied"] and before == path.read_bytes()
        assert preview["opencode_format"] == ("v2" if v2 else "v1")
        assert api(*args, "--version", preview["version"])["applied"]

    with ThreadingHTTPServer(("127.0.0.1", 0), Probe) as server:
        endpoint = f"http://127.0.0.1:{server.server_port}/v1"
        profiles = [dict(profile=dict(id=k, name=k, protocol=k, endpoint=endpoint,
                                      model="test-model", models=["extra"]), secret=secret)
                    for k in routes]
        state.write_text(json.dumps(dict(profiles=profiles, backup=None, pending=None)))
        threading.Thread(target=server.serve_forever, daemon=True).start()
        try:
            for index, (protocol, route) in enumerate(routes.items()):
                fmt = ["--format", "v2" if v2 else "v1"] if not index else []
                change("switch", "opencode", protocol, *fmt)
                assert api("status", "opencode")["active"] == protocol
                for model in (["test-model", "extra"] if not index else ["test-model"]):
                    seen.clear()
                    cmd = ["opencode", *(["--standalone"] if v2 else []),
                           "run", "--title", "Smoke", "--format", "json"]
                    if model == "extra":
                        cmd.extend(["--model", "turnraft/extra"])
                    subprocess.run([*cmd, "Check"], env=env, cwd=project,
                                   capture_output=True, stdin=subprocess.DEVNULL, timeout=30)
                    expected = (route, model, protocol != "anthropic", protocol == "anthropic")
                    assert seen and all(item == expected for item in seen), (version, expected, seen)
                    print(version, protocol, model, route, "auth OK")
            change("restore", "opencode")
            assert path.read_bytes() == original
            assert api("status", "opencode")["active"] is None
            print(version, "original JSONC restored byte for byte")
        finally:
            server.shutdown()


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as directory:
        check(Path(directory).resolve(), Path(sys.argv[1]).resolve())
