#!/usr/bin/env python3
"""Build and run VCX's project router against local evaluation cases."""

import argparse
from collections import Counter
import json
from pathlib import Path
import subprocess


HERE = Path(__file__).resolve().parent
RUST = HERE.parents[1] / "rust"
SELF = Path.home() / "self"
PREVIEW_CHARS = 72
TIMEOUT_MS = 9_900


def project(path):
    if path is None:
        return None
    folder = Path(path).expanduser()
    return str(folder.relative_to(SELF)) if folder.is_relative_to(SELF) else str(folder)


def cause(expected, got, elapsed):
    if got == expected:
        return "exact"
    if got is None:
        return "apparent timeout" if elapsed >= TIMEOUT_MS else "no route"
    if expected is None:
        return "unexpected project"
    if got.startswith(expected + "/") or expected.startswith(got + "/"):
        return "parent or child"
    return "different project"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("cases", type=Path, nargs="?", default=HERE / "data/project-routing.jsonl")
    parser.add_argument("--binary", type=Path, help="Use an already-built router example")
    parser.add_argument("--summary-only", action="store_true", help="Suppress private case details")
    args = parser.parse_args()
    cases = [json.loads(line) for line in args.cases.read_text().splitlines() if line.strip()]
    if not cases:
        parser.error("The case file is empty")
    requests = "".join(json.dumps({"id": i, "prompts": row["prompts"]}) + "\n" for i, row in enumerate(cases))
    binary = args.binary
    if binary is None:
        queue = Path.home() / ".local/bin/build-stack"
        command = ["cargo", "build", "--locked", "-p", "vcx-worker", "--example", "route"]
        subprocess.run(([str(queue)] if queue.is_file() else []) + command, cwd=RUST, check=True)
        binary = RUST / "target/debug/examples/route"
    result = subprocess.run([binary.resolve()], input=requests, text=True, stdout=subprocess.PIPE, check=True)
    answers = [json.loads(line) for line in result.stdout.splitlines()]
    if sorted(row["id"] for row in answers) != list(range(len(cases))):
        raise SystemExit("The router did not return exactly one answer per case")

    tally = Counter()
    for row in sorted(answers, key=lambda answer: answer["id"]):
        case = cases[row["id"]]
        expected, got = project(case["expected"]), project(row["route"])
        kind = cause(expected, got, row["ms"])
        tally[kind] += 1
        if kind != "exact" and not args.summary_only:
            preview = " ".join(case["prompts"][0].split())[:PREVIEW_CHARS]
            print(f"{preview!r} | expected {expected} | got {got} | {kind}")
    print(f"Accuracy {tally['exact']}/{len(cases)} ({tally['exact'] / len(cases):.1%})")
    for kind in sorted(tally.keys() - {"exact"}):
        print(f"{kind}: {tally[kind]}")


if __name__ == "__main__":
    main()
