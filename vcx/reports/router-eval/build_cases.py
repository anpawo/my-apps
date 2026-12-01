#!/usr/bin/env python3 -I
"""Router eval cases from chats.sqlite: a session's first typed prompt, labelled with the ~/self project its replies worked in.

The label comes from the paths the assistant cited (absolute ~/self paths, and relative `file:line` references counted
for the folder the session started in), not from where the session started: half of his sessions start at / and many
start in the wrong folder. A session with no ~/self evidence that started at / or home is labelled none (general).
Sessions whose evidence is split between projects are left out. Writes data/cases.jsonl (gitignored: his prompts).
Once reviewed-ids.txt exists (the hand-reviewed set, labels.json holding the corrections) only those sessions are kept,
so a rebuild gives the same cases.
"""
import collections, json, os, random, re, sqlite3, sys

HOME = os.path.expanduser("~")
SELF = HOME + "/self"
HERE = os.path.dirname(os.path.abspath(__file__))
SINCE, UNTIL = "2026-10-01", "2026-12-01T19:00:00Z"
PER_PROJECT = 6
NONE_CASES = 15
MIN_EVIDENCE = 3
MIN_SHARE = 0.75
MAX_CHARS = 1500
NOTE = "\nVCX note, not part of the request"
ABSOLUTE = re.compile(r"(?:/Users/mr|~)/self/[\w.@+-]+(?:/[\w.@+-]+)*")
RELATIVE = re.compile(r"(?<![\w/~])[\w.-]+(?:/[\w.-]+)*\.\w+:\d+")


def project(path):
    """Nearest git root or .fleet sub-folder under ~/self, as the router names folders."""
    path = path.replace("~/", HOME + "/", 1).rstrip(".")
    if not path.startswith(SELF + "/"):
        return None
    folder = path
    while folder.startswith(SELF + "/"):
        if os.path.exists(folder + "/.git"):
            try:
                subs = [line.strip() for line in open(folder + "/.fleet") if line.strip()]
            except OSError:
                subs = []
            for sub in subs:
                full = folder + "/" + sub
                if path == full or path.startswith(full + "/"):
                    return full[len(SELF) + 1:]
            return folder[len(SELF) + 1:]
        folder = os.path.dirname(folder)
    return None


def label(cwd, replies):
    """The project the replies worked in, "" for none, or None when the evidence is split or too thin."""
    votes = collections.Counter()
    for text in replies:
        votes.update(filter(None, map(project, ABSOLUTE.findall(text))))
        if cwd.startswith(SELF + "/"):
            votes.update([project(cwd)] * len(RELATIVE.findall(text)))
    votes.pop(None, None)
    total = sum(votes.values())
    if not total:
        return "" if cwd in ("/", HOME) else None
    top, count = votes.most_common(1)[0]
    return top if count >= MIN_EVIDENCE and count / total >= MIN_SHARE else None


def typed(prompt, seen):
    # Automations repeat one template; skills, slash commands, pasted tags and other sessions' briefs are not typed requests.
    return seen[prompt[:200]] == 1 and len(prompt) <= MAX_CHARS and prompt[:1] not in "</" and not prompt.startswith(("Caveat", "Marius asked"))


def main():
    db = sqlite3.connect(f"file:{HOME}/.local/share/memory/chats.sqlite?mode=ro", uri=True)
    sessions = db.execute(
        "select s.id, s.cwd, s.started, (select m.text from messages m where m.session_id = s.id and m.role = 'user' order by m.n limit 1) "
        "from sessions s where s.started >= ? and s.started < ? and (s.cwd in ('/', ?) or s.cwd like ?)", (SINCE, UNTIL, HOME, SELF + "/%")).fetchall()
    first = {sid: (text or "").split(NOTE)[0].strip() for sid, _, _, text in sessions}
    seen = collections.Counter(prompt[:200] for prompt in first.values() if prompt)
    by_label = collections.defaultdict(list)
    for sid, cwd, _, _ in sessions:
        prompt = first[sid]
        if not prompt or not typed(prompt, seen):
            continue
        replies = [text for (text,) in db.execute("select text from messages where session_id = ? and role = 'assistant'", (sid,))]
        found = label(cwd, replies)
        if found is not None and (not found or os.path.isdir(SELF + "/" + found)):
            by_label[found].append({"id": sid[:8], "prompts": [prompt], "started_in": cwd, "expected": found or None})
    random.seed(7)
    cases = []
    for found, items in sorted(by_label.items()):
        random.shuffle(items)
        # Prompts typed at / first: those are the ones the router actually sees.
        items.sort(key=lambda case: case["started_in"] not in ("/", HOME))
        cases += items[:NONE_CASES if not found else PER_PROJECT]
    if os.path.exists(HERE + "/reviewed-ids.txt"):
        kept = set(open(HERE + "/reviewed-ids.txt").read().split())
        cases = [case for items in by_label.values() for case in items if case["id"] in kept]
    reviewed = json.load(open(HERE + "/labels.json"))
    for case in cases:
        case["expected"] = reviewed.get(case["id"], case["expected"])
    cases = [case for case in cases if case["expected"] != "drop"]
    os.makedirs(HERE + "/data", exist_ok=True)
    with open(HERE + "/data/cases.jsonl", "w") as out:
        for case in cases:
            out.write(json.dumps(case, ensure_ascii=False) + "\n")
    print(len(cases), "cases:", dict(sorted(collections.Counter(case["expected"] or "none" for case in cases).items())), file=sys.stderr)


main()
