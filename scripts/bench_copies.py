"""Compare project previews against the same temporary, populated copy history."""

import argparse
import json
import statistics
import subprocess
import tempfile
import time
from pathlib import Path
from uuid import UUID


def run(binary, home, *args):
    output = subprocess.check_output(
        [binary, *args, "--json"], cwd=home, timeout=180,
        env={"HOME": str(home), "PATH": "/usr/bin:/bin", "LANG": "en_US.UTF-8"},
    )
    return json.loads(output)


def fixture(binary, home, count, pairs):
    project = home / "example"
    sessions = home / ".codex/sessions/2026/01/01"
    project.mkdir()
    sessions.mkdir(parents=True)
    (home / ".claude").mkdir()
    (home / ".qoder").mkdir()
    keys = []
    for i in range(count):
        uid = str(UUID(int=i + 1))
        keys.append("codex:" + uid)
        path = sessions / f"rollout-example-{uid}.jsonl"
        with path.open("w", encoding="utf-8") as out:
            def emit(kind, **payload):
                item = dict(type=kind, **payload)
                print(json.dumps(dict(type="response_item", payload=item)), file=out)

            meta = dict(id=uid, cwd=str(project))
            print(json.dumps(dict(type="session_meta", payload=meta)), file=out)
            emit("message", role="user", content=f"check order {i}")
            for j in range(pairs):
                emit("function_call", name="read", arguments="{}", call_id=f"check_{j}")
                emit("function_call_output", call_id=f"check_{j}", output="order " * 80)
            emit("message", role="assistant", content="done")

    def batch(to, *args):
        return run(binary, home, "copy-project", project, "--from", "codex", "--to", to, *args)

    for agent in ["qoder-cli", "claude"]:
        rows = batch(agent)["results"]
        if len(rows) != count or any(
            not r["receipt"] or r["receipt"]["preservation"]["native_pairs"] != pairs
            for r in rows
        ):
            raise ValueError(f"Could not prepare {agent} copies")
    # Include one missing destination, then a genuine improvement through a
    # lossy hop. Both must remain distinguishable from unchanged copies.
    missing = Path(next(r["receipt"]["path"] for r in rows if r["key"] == keys[0]))
    if not missing.resolve().is_relative_to(home / ".claude"):
        raise ValueError("Expected a temporary Claude Code copy")
    missing.unlink()
    uid = str(UUID(int=count + 1))
    source = "codex:" + uid
    image = "data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///ywAAAAAAQABAAACAUwAOw=="
    content = [dict(type="input_text", text="check receipt"), dict(type="input_image", image_url=image)]
    records = [
        dict(type="session_meta", payload=dict(id=uid, cwd=str(project))),
        dict(type="response_item", payload=dict(type="message", role="user", content=content)),
    ]
    (sessions / f"rollout-example-{uid}.jsonl").write_text(
        "".join(json.dumps(r) + "\n" for r in records), encoding="utf-8"
    )
    hop = run(binary, home, "copy", source, "--to", "qoder-cli")
    run(binary, home, "copy", "qoder-cli:" + hop["id"], "--to", "claude")
    return keys, source


def measure(binaries, seed, home, options):
    keys, source = fixture(seed, home, options.count, options.pairs)
    journal = home / ".turnraft/copies.sqlite"
    before = journal.read_bytes()
    samples = {binary: [] for binary in binaries}
    reference = None
    for i in range(options.runs + 1):
        for binary in (binaries if i % 2 == 0 else reversed(binaries)):
            start = time.perf_counter()
            result = run(
                binary, home, "copy-project", home / "example",
                "--from", "codex", "--to", "claude", "--dry-run",
            )
            elapsed = (time.perf_counter() - start) * 1000
            # The confirmation token is intentionally scoped to a release.
            review = result.pop("review", None)
            if review is not None and len(review["token"]) != 64:
                raise ValueError("Expected a review token")
            # Before 0.64 there was no explicit list of selected source keys.
            if result.pop("selected", []):
                raise ValueError("Previously copied sessions must be unselected")
            rows = {row["key"]: row for row in result["items"]}
            if (
                result["ready"] or set(result["previous"]) != set(keys + [source])
                or rows[keys[0]]["listed"]["claude"]
                or not all(rows[key]["listed"]["claude"] for key in keys[1:])
                or any(rows[key].get("improvements") for key in keys)
                or rows[source]["improvements"]["claude"]["gain"] != {"images": 1, "native_pairs": 0}
                or (reference is not None and reference != result)
            ):
                raise ValueError(f"{binary} returned inconsistent copy reviews")
            reference = result
            if i:
                samples[binary].append(elapsed)
    if before != journal.read_bytes():
        raise ValueError("Preview changed the copy journal")
    for binary, timings in samples.items():
        print(f"{binary} repeat preview: {statistics.median(timings):.1f} ms")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binaries", nargs="+", type=Path)
    parser.add_argument("--seed", type=Path, help="CLI to create copies (default last binary)")
    parser.add_argument("--count", type=int, default=60)
    parser.add_argument("--pairs", type=int, default=80)
    parser.add_argument("--runs", type=int, default=5)
    args = parser.parse_args()
    if min(args.count, args.pairs, args.runs) < 1:
        parser.error("Expected positive fixture sizes and run count")
    binaries = [binary.resolve() for binary in args.binaries]
    with tempfile.TemporaryDirectory() as tmp:
        measure(binaries, (args.seed or binaries[-1]).resolve(), Path(tmp).resolve(), args)


if __name__ == "__main__":
    main()
