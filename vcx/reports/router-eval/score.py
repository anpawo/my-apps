"""Scores router results against cases: exact, near (parent/child of the expected), none, wrong, and timeouts among the nones.

    python3 -I build_cases.py                                    # data/cases.jsonl
    ../../rust/target/debug/examples/route < data/cases.jsonl > data/after-1.jsonl
    python3 -I score.py data/cases.jsonl data/after-*.jsonl
"""
import collections, json, os, sys

SELF = os.path.expanduser("~/self") + "/"
ROUTE_TIMEOUT_MS = 9_900
cases = {json.loads(line)["id"]: json.loads(line) for line in open(sys.argv[1])}
tally, wrong = collections.Counter(), []
for path in sys.argv[2:]:
    for line in open(path):
        result = json.loads(line)
        expected = cases[result["id"]]["expected"]
        route = result["route"][len(SELF):] if result["route"] else None
        if expected is None:
            kind = "exact" if route is None else "wrong"
        elif route is None:
            kind = "none"
        elif route == expected:
            kind = "exact"
        elif route.startswith(expected + "/") or expected.startswith(route + "/"):
            kind = "near"
        else:
            kind = "wrong"
        tally[kind] += 1
        tally["timeout"] += route is None and result["ms"] >= ROUTE_TIMEOUT_MS
        if kind == "wrong" and "-v" in os.environ.get("SCORE", ""):
            wrong.append(f"{result['id']} expected {expected} got {route}")
total = sum(tally[kind] for kind in ("exact", "near", "none", "wrong"))
print(f"{total} answers: exact {tally['exact']} ({tally['exact'] / total:.0%}), near {tally['near']}, none {tally['none']}, "
      f"wrong {tally['wrong']} ({tally['wrong'] / total:.0%}), timeouts {tally['timeout']}")
for item in sorted(wrong):
    print(item)
