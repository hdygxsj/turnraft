"""Compare release CLIs on the same isolated, synthetic library. No copying."""

import argparse
import json
import statistics
import subprocess
import tempfile
import time
from pathlib import Path
from uuid import UUID


def fixture(home, count, cursor, messages):
    project = home / "example"
    sessions = home / ".codex/sessions/2026/01/01"
    project.mkdir()
    sessions.mkdir(parents=True)
    (home / ".claude").mkdir()
    for index in range(count):
        uid = UUID(int=index + 1)
        path = sessions / f"rollout-example-{uid}.jsonl"
        with path.open("w") as file:
            meta = dict(id=str(uid), cwd=str(project))
            print(json.dumps(dict(type="session_meta", payload=meta)), file=file)
            for j in range(messages if index == 0 else 2):
                payload = dict(
                    type="agent_message" if j % 2 else "user_message",
                    message=f"render {index} / {j} " + "abc " * 30,
                )
                if j == messages - 1 and index == 0:
                    payload["message"] += "long-chat-end"
                print(json.dumps(dict(type="event_msg", payload=payload)), file=file)
    for index in range(cursor):
        uid = str(UUID(int=index + 1))
        folder = home / ".cursor/projects/demo/agent-transcripts" / uid
        folder.mkdir(parents=True)
        content = [dict(type="text", text=f"cursor example {index}")]
        (folder / f"{uid}.jsonl").write_text(
            json.dumps(dict(role="user", message=dict(content=content)))
        )


def run(binary, home, options):
    env = {"HOME": str(home), "PATH": "/usr/bin:/bin", "LANG": "en_US.UTF-8"}
    for label, args, valid in [
        (
            "list",
            ["list"],
            lambda x: len(x["sessions"]) == options.count + options.cursor,
        ),
        (
            "preview",
            ["preview", f"codex:{UUID(int=1)}"],
            lambda x: len(x["chat"]["messages"]) == options.messages,
        ),
        (
            "search",
            ["search", "long-chat-end"],
            lambda x: (
                len(x["items"]) == 1
                and x["items"][0]["index"] == options.messages - 1
                and not x["unreadable"]
            ),
        ),
        (
            "batch",
            [
                "copy-project",
                str(home / "example"),
                "--from",
                "codex",
                "--to",
                "claude",
                "--dry-run",
            ],
            lambda x: x["ready"] == options.count,
        ),
    ]:
        timings = []
        for _ in range(options.runs):
            start = time.perf_counter()
            output = subprocess.check_output(
                [binary, *args, "--json"], env=env, cwd=home, timeout=180
            )
            timings.append((time.perf_counter() - start) * 1000)
            if not valid(json.loads(output)):
                raise ValueError(f"{binary.name} returned incorrect {label} results")
        print(f"{binary} {label}: {statistics.median(timings):.1f} ms", flush=True)


    if options.pages:
        # Common-term queries must also reach matches beyond the first page.
        size = 50
        users = (options.messages + 1) // 2 + options.count - 1
        last = (users + size - 1) // size
        args = [binary, "search", "render", "--agent", "codex", "--kind", "user",
                "--page-size", str(size)]
        first = json.loads(subprocess.check_output(args, env=env, cwd=home, timeout=180))
        if first["total"] != users or first["pages"] != last:
            raise ValueError("Search counts did not cover the entire library")
        timings = []
        for _ in range(options.runs):
            start = time.perf_counter()
            result = json.loads(subprocess.check_output(
                [*args, "--snapshot", first["snapshot"], "--page", str(last)],
                env=env, cwd=home, timeout=180,
            ))
            timings.append((time.perf_counter() - start) * 1000)
            if (result["page"] != last or result["truncated"] or result["unreadable"]
                    or len(result["items"]) != users - size * (last - 1)
                    or any(hit["kind"] != "user" for hit in result["items"])):
                raise ValueError("Incorrect filtered last page")
        print(f"{binary} search page {last}: {statistics.median(timings):.1f} ms", flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binaries", nargs="+", type=Path)
    parser.add_argument("--count", type=int, default=500)
    parser.add_argument("--cursor", type=int, default=150)
    parser.add_argument("--messages", type=int, default=8000)
    parser.add_argument("--runs", type=int, default=3)
    parser.add_argument("--pages", action="store_true", help="Check filtered, paginated searches (0.73+)")
    args = parser.parse_args()
    if min(args.count, args.messages, args.runs) < 1 or args.cursor < 0:
        parser.error("Invalid fixture size")
    with tempfile.TemporaryDirectory() as temp:
        home = Path(temp).resolve()
        fixture(home, args.count, args.cursor, args.messages)
        for binary in args.binaries:
            run(binary.resolve(), home, args)


if __name__ == "__main__":
    main()
