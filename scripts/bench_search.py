"""Measure Codex search peak RSS on macOS or Linux using only synthetic data."""

import argparse
import json
import os
import statistics
import subprocess
import sys
import tempfile
import time
from pathlib import Path
from uuid import UUID


def fixture(home, pairs):
    project = home / "project"
    project.mkdir()
    folder = home / ".codex/sessions/2026/01/01"
    folder.mkdir(parents=True)
    uid = str(UUID(int=1))
    with (folder / f"rollout-example-{uid}.jsonl").open("w") as out:

        def emit(record, **payload):
            print(json.dumps(dict(type=record, payload=payload)), file=out)

        emit("session_meta", id=uid, cwd=str(project))
        emit("event_msg", type="user_message", message="search logs")
        body = "logline " + "x" * (512 * 1024)
        for i in range(pairs):
            emit(
                "response_item",
                type="function_call",
                name="read",
                call_id=str(i),
                arguments="{}",
            )
            emit(
                "response_item",
                type="function_call_output",
                call_id=str(i),
                output=body + (" last-record" if i == pairs - 1 else ""),
            )
        emit("event_msg", type="agent_message", message="summary")


def measure(binary, home, query):
    env = dict(HOME=str(home), PATH="/usr/bin:/bin")
    args = [binary, "search", query, "--page-size", "10", "--json"]
    # wait4 reports this process only. RUSAGE_CHILDREN would mix CLI versions.
    with tempfile.TemporaryFile() as output:
        start = time.monotonic()
        with subprocess.Popen(args, env=env, cwd=home, stdout=output) as process:
            _, status, usage = os.wait4(process.pid, 0)
            process.returncode = os.waitstatus_to_exitcode(status)
            if process.returncode:
                raise subprocess.CalledProcessError(process.returncode, args)
        elapsed = time.monotonic() - start
        output.seek(0)
        rss = usage.ru_maxrss / (1024**2 if sys.platform == "darwin" else 1024)
        return json.load(output), elapsed * 1000, rss


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("cli", type=Path, nargs="+")
    parser.add_argument("--mib", type=int, default=96)
    parser.add_argument("--runs", type=int, default=3)
    parser.add_argument("--max-rss-mib", type=int)
    args = parser.parse_args()
    if not 1 <= args.mib <= 250 or args.runs < 1:
        parser.error("Expected 1–250 MiB and at least one run")
    pairs = args.mib * 2
    with tempfile.TemporaryDirectory() as tmp:
        home = Path(tmp)
        fixture(home, pairs)
        for query, total in [("absent", 0), ("last-record", 1), ("logline", pairs)]:
            reference = None
            for cli in args.cli:
                times, peaks = [], []
                for _ in range(args.runs):
                    result, ms, rss = measure(cli.resolve(), home, query)
                    items = result["items"]
                    indices = (
                        [2 * pairs]
                        if total == 1
                        else list(range(2, 2 * min(10, total) + 1, 2))
                    )
                    if (
                        result["unreadable"]
                        or result["total"] != total
                        or [item["index"] for item in items] != indices
                        or any(item["kind"] != "result" for item in items)
                    ):
                        raise SystemExit(f"Unexpected hits for {query} with {cli}")
                    if reference is not None and result != reference:
                        raise SystemExit(
                            f"Search results changed for {query} with {cli}"
                        )
                    reference = result
                    times.append(ms)
                    peaks.append(rss)
                print(
                    f"{cli} {query}: {statistics.median(times):.1f} ms, "
                    f"peak RSS {max(peaks):.1f} MiB"
                )
                if args.max_rss_mib is not None and max(peaks) > args.max_rss_mib:
                    raise SystemExit("Search exceeded the peak RSS limit")


if __name__ == "__main__":
    main()
