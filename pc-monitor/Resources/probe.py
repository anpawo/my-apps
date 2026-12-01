#!/usr/bin/env python3
"""Runs on the PC (ssh mr-pc python3 - < probe.py) and prints one JSON snapshot: memory, GPU, disks, the long-lived
services, the jobs started with systemd-run, the processes left running outside any unit, downloads in progress and
the jobs that ended and the passive hours. It changes nothing on the PC but its history on the data disk
(HISTORY_DIR), where each finished run is kept once."""
import fcntl
import glob
import itertools
import json
import os
import pwd
import re
import struct
import subprocess
import sys
import time

SERVICES = ["llama-cpp", "llama-gemma4", "ollama", "idle-rotation", "claude-session"]
MODEL_DIRS = ["/srv/models"]
ROTATION = "/srv/idle"
IDLE_USER = "idle"
# The journal lines searched for a server's last speed, and the characters of a task brief's first paragraph sent.
SPEED_LINES = 400
ABOUT_CHARS = 420
# The History tab: finished jobs and passive hours of this many days (the journal read takes 0.35 s for 30 days on
# 01/12), each passive hour with its last review's verdict cut to this many characters.
HISTORY_DAYS = 30
HISTORY_SINCE = f"-{HISTORY_DAYS}d"
VERDICT_CHARS = 240
# The last review of an hour lands about 30 s after it ends: an hour is kept only once this has passed.
REVIEW_AFTER_S = 300
# Where every finished run is kept, on the data disk (D:, NTFS through ntfs-3g: no ':' in names, and its locks are
# not relied on): one JSON line per job run or passive hour, its details (journal lines, review) in details/<id>.txt.
HISTORY_DIR = "/mnt/d/pc-history"
HISTORY_LOCK = "/tmp/pcmonitor-history.lock"
DETAIL_LINES = 80
LOG_TAIL_LINES = 3
SSH_COMMAND_MIN_AGE_S = 30
SHELLS = {"bash", "sh", "sleep", "sudo", "nohup", "setsid", "timeout", "env", "tail", "tee", "flock"}
# The one queue's order (~/self/ai-research/pc-big-models/queue): jobs that call its `turn` wait there.
QUEUE_DIR = "/srv/queue"
TASK_JOB_PREFIX = "idle-task-"
ROTATION_UNIT = "idle-rotation.service"
# an idle task runs an hour unless its minutes file says otherwise (rotation.sh, task-job.sh)
TASK_MINUTES = 60
CLK_TCK = os.sysconf("SC_CLK_TCK")
BOOT = time.time() - float(open("/proc/uptime").read().split()[0])


def run(args, timeout=10):
    try:
        return subprocess.run(args, capture_output=True, text=True, errors="replace", timeout=timeout).stdout
    except (OSError, subprocess.TimeoutExpired):
        return ""


def read(path):
    try:
        with open(path, errors="replace") as f:
            return f.read()
    except OSError:
        return None


def processes():
    out = {}
    for d in os.listdir("/proc"):
        if not d.isdigit():
            continue
        stat, cmd, cg, status = (read(f"/proc/{d}/{n}") for n in ("stat", "cmdline", "cgroup", "status"))
        if not stat or cmd is None:
            continue
        fields = stat[stat.rfind(")") + 2:].split()
        rss = re.search(r"VmRSS:\s+(\d+)", status or "")
        uid = re.search(r"Uid:\s+(\d+)", status or "")
        out[int(d)] = {
            "pid": int(d), "ppid": int(fields[1]), "comm": stat[stat.find("(") + 1:stat.rfind(")")],
            "args": cmd.replace("\0", " ").strip(), "start": BOOT + int(fields[19]) / CLK_TCK,
            "rss": int(rss.group(1)) * 1024 if rss else 0, "uid": int(uid.group(1)) if uid else -1,
            "cgroup": (cg or "").strip().split("::", 1)[-1],
        }
    return out


def gpu():
    head = run(["nvidia-smi", "--query-gpu=name,memory.total,memory.used,utilization.gpu",
                "--format=csv,noheader,nounits"]).strip().splitlines()
    if not head:
        return None
    name, total, used, util = [x.strip() for x in head[0].split(",")]
    procs = {}
    for line in run(["nvidia-smi", "--query-compute-apps=pid,used_memory", "--format=csv,noheader,nounits"]).splitlines():
        pid, mib = [x.strip() for x in line.split(",")]
        procs[int(pid)] = int(mib) * 2**20
    return {"name": name, "total": int(total) * 2**20, "used": int(used) * 2**20, "util": int(util), "procs": procs}


def memory():
    info = dict(re.findall(r"(\w+):\s+(\d+)", read("/proc/meminfo") or ""))
    kb = lambda k: int(info.get(k, 0)) * 1024
    return {"total": kb("MemTotal"), "available": kb("MemAvailable"),
            "swap_total": kb("SwapTotal"), "swap_used": kb("SwapTotal") - kb("SwapFree")}


def disks():
    out = []
    for mount in ["/", "/mnt/d"]:
        try:
            s = os.statvfs(mount)
        except OSError:
            continue
        out.append({"mount": mount, "total": s.f_blocks * s.f_frsize, "free": s.f_bavail * s.f_frsize})
    return out


def show(unit):
    keys = "Id,Description,ExecStart,ActiveState,SubState,ActiveEnterTimestamp,ExecMainStartTimestamp,MainPID,NRestarts,Result,Transient"
    props = dict(line.split("=", 1) for line in run(["systemctl", "show", "-p", keys, unit]).splitlines() if "=" in line)
    return props


def stamp(text):
    """systemd's 'Sun 2026-11-29 22:48:58 CET' to epoch seconds, None when empty."""
    if not text or text == "n/a":
        return None
    out = run(["date", "-d", text, "+%s"]).strip()
    return int(out) if out.isdigit() else None


def tree(procs, roots):
    kids = {}
    for p in procs.values():
        kids.setdefault(p["ppid"], []).append(p["pid"])
    seen, todo = [], list(roots)
    while todo:
        pid = todo.pop()
        if pid in procs and pid not in seen:
            seen.append(pid)
            todo += kids.get(pid, [])
    return [procs[p] for p in seen]


def aria2(control):
    """(total, done) bytes from an aria2 control file (format version 1, big-endian); None when unreadable."""
    try:
        with open(control, "rb") as f:
            head = f.read(10)
            hash_len = struct.unpack(">I", head[6:10])[0]
            f.read(hash_len)
            piece, total, _, bits = struct.unpack(">IQQI", f.read(24))
            done = sum(bin(b).count("1") for b in f.read(bits)) * piece
        return total, min(done, total)
    except (OSError, struct.error):
        return None


def model_files(text):
    names = set(re.findall(r"[\w.+-]+\.gguf\b", text))
    out = []
    for name in sorted(names):
        size = None
        for d in MODEL_DIRS:
            path = os.path.join(d, name)
            if os.path.isfile(path):
                size = os.path.getsize(path)
                break
            progress = aria2(path + ".part.aria2")
            if progress:
                size = progress[0]
                break
        out.append({"name": name, "size": size, "partial": size is not None and not os.path.isfile(path)})
    return out


def ports(text):
    found = re.findall(r"(?:--port[ =]|PORT=)(\d{2,5})", text)
    return sorted({int(p) for p in found})


def tail(path, n=LOG_TAIL_LINES):
    text = read(path)
    if text is None:
        return None
    return {"path": path, "lines": [l[-200:] for l in text.rstrip("\n").splitlines()[-n:]],
            "mtime": os.path.getmtime(path)}


def unit_procs(procs, unit):
    return [p for p in procs.values() if p["cgroup"].endswith(f"/{unit}")]


def gpu_of(members, g):
    return sum((g or {}).get("procs", {}).get(p["pid"], 0) for p in members)


def service_names():
    """SERVICES, plus any other llama-server unit the PC defines (one started by hand, such as llama-qwen36-heretic)."""
    found = [line.split()[0].removesuffix(".service") for line in
             run(["systemctl", "list-unit-files", "--no-legend", "llama-*.service"]).splitlines() if line.strip()]
    return SERVICES + [n for n in found if n not in SERVICES]


def services(procs, g):
    out = []
    for name in service_names():
        props = show(f"{name}.service")
        if not props.get("Id"):
            continue
        members = unit_procs(procs, f"{name}.service")
        main = next((p for p in members if str(p["pid"]) == props.get("MainPID")), None)
        # A stopped server has no process: its unit's command line still names its model and port.
        cmd = main["args"] if main else run(["systemctl", "show", "-p", "ExecStart", "--value", f"{name}.service"])
        out.append({
            "unit": name, "description": props.get("Description", ""), "active": props.get("ActiveState", ""),
            "sub": props.get("SubState", ""), "since": stamp(props.get("ActiveEnterTimestamp")),
            "restarts": int(props.get("NRestarts") or 0), "rss": sum(p["rss"] for p in members),
            "gpu": gpu_of(members, g), "models": model_files(cmd), "ports": ports(cmd),
            "alias": (re.search(r"--alias (\S+)", cmd) or [None, None])[1], "pid": main["pid"] if main else None,
            "speed": speed(f"{name}.service") if main and main["comm"] == "llama-server" else None,
        })
    return out


def script_of(props):
    """The file a unit runs: a .sh or .py among its command's words, else its program unless that is a shell running
    an inline command."""
    argv = re.search(r"argv\[\]=([^;]+)", props.get("ExecStart", ""))
    words = argv.group(1).split() if argv else []
    named = next((w for w in words if w.endswith((".sh", ".py"))), None)
    return named or (words[0] if words and os.path.basename(words[0]) not in SHELLS else None)


def title_of(props):
    """The name given with `systemd-run --description`, None when systemd made it up."""
    d = props.get("Description", "")
    return None if not d or d.startswith("[systemd-run]") or d.endswith(".service") else d


def header_of(text):
    """What a script says it does: the comment lines under its shebang."""
    lines = (text or "").splitlines()
    head = [l.lstrip("# ").strip() for l in itertools.takewhile(lambda l: l.startswith("#"), lines[1:]) if not l.startswith("#!")]
    return " ".join(x for x in head if x)[:ABOUT_CHARS] or None


def waits_and_stops(text):
    waits = set(re.findall(r"while systemctl is-active[^;\n]*?\s([\w@.-]+)\s*(?:;|\|)", text))
    waits |= set(re.findall(r"^\s*wait_unit\s+([\w@.-]+)", text, re.M))
    units = re.search(r"UNITS=\(([^)]*)\)", text)
    stops = set(re.findall(r"systemctl stop ([\w@.-]+)", text))
    if units and re.search(r"systemctl stop \"?\$u\"?", text):
        stops |= set(units.group(1).split())
    stops |= set(re.findall(r"STOP_UNIT=([\w@.-]+)", text))
    return sorted(waits), sorted(stops)


def phase(members):
    """What a job is doing now, from its busiest process that is not a shell."""
    work = [p for p in members if p["comm"] not in SHELLS]
    if not work:
        return None
    p = max(work, key=lambda p: p["rss"])
    if p["comm"].startswith("aria2c"):
        out = re.search(r"-o (\S+)", p["args"])
        return {"kind": "download", "what": out.group(1) if out else p["args"][-80:], "since": p["start"]}
    if p["comm"] == "llama-server":
        model = re.search(r"(?:-m|--model) (\S+)", p["args"])
        return {"kind": "model", "what": os.path.basename(model.group(1)) if model else "llama-server", "since": p["start"]}
    return {"kind": "process", "what": p["args"][:160], "since": p["start"]}


def jobs(procs, g):
    out = []
    listing = run(["systemctl", "list-units", "--type=service", "--all", "--no-legend", "--plain"])
    for line in listing.splitlines():
        unit = line.split()[0] if line.split() else ""
        props = show(unit)
        if props.get("Transient") != "yes" or props.get("ActiveState") not in ("active", "activating", "reloading"):
            continue
        script = script_of(props)
        text = read(script) if script else None
        members = unit_procs(procs, unit)
        waits, stops = waits_and_stops(text or "")
        logs = os.path.splitext(script)[0] + ".log" if script else None
        name = unit.removesuffix(".service")
        # an idle task moved into Priority (/srv/queue/move priority) runs as unit idle-task-<task>
        task = name.removeprefix(TASK_JOB_PREFIX) if name.startswith(TASK_JOB_PREFIX) else None
        task = task if task and os.path.isdir(f"{ROTATION}/tasks/{task}") else None
        info = task_info(f"{ROTATION}/tasks/{task}") if task else None
        out.append({
            "unit": name, "description": props.get("Description", ""), "script": script, "task": task,
            "title": info["title"] if info else title_of(props), "about": info["about"] if info else header_of(text),
            # its length: a task's minutes and when task-job.sh ends it, or a plain job's limit (/srv/queue/set-minutes)
            "minutes": info["minutes"] if info else whole(read(os.path.join(QUEUE_DIR, "limits", name))),
            "until": whole(read(f"{ROTATION}/job-until/{task}")) if task else None,
            "since": stamp(props.get("ActiveEnterTimestamp")), "pid": int(props.get("MainPID") or 0),
            "rss": sum(p["rss"] for p in members), "gpu": gpu_of(members, g), "waits": waits, "stops": stops,
            "models": model_files(text or ""), "ports": ports(text or ""), "phase": phase(members),
            "log": tail(logs) if logs else None, "processes": len(members),
        })
    return queued_in_order(out)


def marks(kind):
    path = os.path.join(QUEUE_DIR, kind)
    return set(os.listdir(path)) if os.path.isdir(path) else set()


def queued_in_order(out):
    """Jobs that wait their turn in QUEUE_DIR/order (/srv/queue/turn): each waits for the units above it, and its
    place, counted among the waiting ones, orders the side panel. A unit marked started has taken its turn; one
    marked passive waits for the idle rotation instead (PC Monitor moved it to Passive); one marked shareable
    (turn --shareable) may run beside other shareable ones, any other is a monolith and runs alone."""
    order = [u for u in (read(os.path.join(QUEUE_DIR, "order")) or "").split() if u]
    started, passive, shareable = marks("started"), marks("passive"), marks("shareable")
    live = {j["unit"] for j in out}
    order = [u for u in order if u in live and u not in passive]
    waiting = [u for u in order if u not in started]
    for j in out:
        j["passive"] = j["unit"] in passive and j["unit"] not in started
        j["shareable"] = j["unit"] in shareable
        mark = os.path.join(QUEUE_DIR, "started", j["unit"])
        if j["unit"] in started and os.path.exists(mark):
            j["turn"] = os.path.getmtime(mark)
        if j["unit"] in waiting:
            i = order.index(j["unit"])
            j["waits"] = sorted(set(j["waits"]) | set(order[:i]))
            j["place"] = waiting.index(j["unit"]) + 1
            j["after"] = order[i - 1] if i else None
    return out


def log_of(args, cwd_guess):
    m = re.search(r">\s*(\S+\.log)", args)
    if not m:
        return None
    path = m.group(1)
    if not path.startswith("/"):
        cd = re.search(r"cd (\S+?)\s*(?:&&|;)", args)
        base = os.path.expanduser(cd.group(1)) if cd else cwd_guess
        path = os.path.normpath(os.path.join(base, path))
    return tail(path)


def loose(procs, g, own_scope):
    """Processes left running in a closed ssh session (nohup, setsid): jobs outside the systemd-run queue."""
    out = []
    for p in procs.values():
        cg = p["cgroup"]
        if "/session-" not in cg or cg == own_scope or p["ppid"] != 1:
            continue
        members = tree(procs, [p["pid"]])
        work = phase(members)
        if work is None:
            continue
        top = max(members, key=lambda m: len(m["args"]))
        out.append({"pid": p["pid"], "since": p["start"], "args": top["args"][:300], "tree": [m["pid"] for m in members],
                    "rss": sum(m["rss"] for m in members), "gpu": gpu_of(members, g), "phase": work,
                    "models": model_files(" ".join(m["args"] for m in members)),
                    "ports": ports(" ".join(m["args"] for m in members)),
                    "log": log_of(" ".join(m["args"] for m in members), os.path.expanduser("~"))})
    return out


def over_ssh(procs, own_scope, now, skip):
    """Commands another live ssh session is running right now (an agent's long command)."""
    out = []
    for p in procs.values():
        if "/session-" not in p["cgroup"] or p["cgroup"] == own_scope or p["comm"] in SHELLS or p["pid"] in skip:
            continue
        parent = procs.get(p["ppid"])
        if not parent or parent["comm"] not in SHELLS | {"sshd", "sshd-session"} or now - p["start"] < SSH_COMMAND_MIN_AGE_S:
            continue
        if p["comm"].startswith("sshd") or p["ppid"] == 1:
            continue
        out.append({"pid": p["pid"], "since": p["start"], "args": p["args"][:200], "rss": p["rss"]})
    return out


def downloads(procs):
    writing = " ".join(p["args"] for p in procs.values() if p["comm"].startswith("aria2c"))
    out = []
    for d in MODEL_DIRS:
        for part in glob.glob(os.path.join(d, "*.part")):
            progress = aria2(part + ".aria2")
            out.append({"name": os.path.basename(part).removesuffix(".part"), "mtime": os.path.getmtime(part),
                        "total": progress[0] if progress else None,
                        "done": progress[1] if progress else os.path.getsize(part),
                        "active": os.path.basename(part) in writing})
    return out


def models():
    out = []
    for d in MODEL_DIRS:
        for f in sorted(glob.glob(os.path.join(d, "*.gguf"))):
            out.append({"name": os.path.basename(f), "size": os.path.getsize(f)})
    return out


def clients():
    """Established connections to the model ports, from outside the PC."""
    out = []
    for line in run(["ss", "-Htn", "state", "established"]).splitlines():
        cols = line.split()
        if len(cols) < 4:
            continue
        local, peer = cols[2], cols[3]
        port = local.rsplit(":", 1)[-1]
        if port in ("8080", "8090", "8091", "11434") and not peer.startswith(("127.0.0.1", "[::1]", "[::ffff:127.0.0.1]")):
            out.append({"port": int(port), "peer": peer.rsplit(":", 1)[0]})
    return out


def ollama():
    out = run(["curl", "-s", "--max-time", "2", "http://127.0.0.1:11434/api/ps"])
    try:
        return [{"name": m["name"], "size": m.get("size", 0), "vram": m.get("size_vram", 0)}
                for m in json.loads(out).get("models", [])]
    except (ValueError, AttributeError):
        return None


def speed(unit):
    """The last request's decode and prompt speed (tokens/s) from a llama-server's journal, None when none is logged."""
    out, found = run(["sudo", "-n", "journalctl", "-u", unit, "-n", str(SPEED_LINES), "-o", "short-unix", "--no-pager"]), {}
    for line in reversed(out.splitlines()):
        m = re.search(r"(prompt eval|\beval) time = .*?([\d.]+) tokens per second", line)
        key = m and ("prefill" if m.group(1) == "prompt eval" else "decode")
        if key and key not in found:
            found[key] = float(m.group(2))
            found.setdefault("at", float(line.split()[0]))
        if len(found) == 3:
            return found
    return found or None


def aliases_in(text):
    return sorted(set(re.findall(r"\b((?:qwen|gemma)[\w.:-]*\d[\w.:-]*)", text or "")))


def task_info(path):
    brief = read(f"{path}/brief.md") or ""
    title = re.search(r"^# (.+)$", brief, re.M)
    after = brief[title.end():] if title else brief
    about = next((p.strip() for p in re.split(r"\n\s*\n", after) if p.strip()), "")
    script = read(f"{path}/run.sh") if os.access(f"{path}/run.sh", os.X_OK) else None
    minutes = re.search(r"^review_minutes: *(\d+)", brief, re.M)
    return {"name": os.path.basename(path), "title": title.group(1).strip() if title else os.path.basename(path),
            "about": " ".join(about.split())[:ABOUT_CHARS], "runner": "script" if script else "agent",
            "models": aliases_in(script), "review_minutes": int(minutes.group(1)) if minutes else None,
            "minutes": whole(read(f"{path}/minutes")) or TASK_MINUTES}


def whole(text):
    """A positive whole number written in a file, else None."""
    text = (text or "").strip()
    return int(text) if text.isdigit() and int(text) > 0 else None


def rotation_log(now):
    """The rotation's hours of the last HISTORY_DAYS (task, start, end, how it ended, its review's verdict) and what
    it waits for now, from its log."""
    text = read(f"{ROTATION}/rotation.log") or ""
    hours, open_, stamps, waits, deadline = [], {}, {}, None, None
    for line in text.splitlines():
        m = re.match(r"(\d{4}-\d\d-\d\d \d\d:\d\d:\d\d) (.*)", line)
        if not m:
            continue
        at, msg = time.mktime(time.strptime(m.group(1), "%Y-%m-%d %H:%M:%S")), m.group(2)
        if r := re.match(r"task \S+ now ends at (\d\d:\d\d:\d\d)", msg):
            # its length set from PC Monitor while it runs (/srv/queue/set-minutes)
            deadline = time.mktime(time.strptime(f"{m.group(1)[:10]} {r.group(1)}", "%Y-%m-%d %H:%M:%S"))
            deadline += 86400 if deadline < at else 0
        elif r := re.match(r"task (\S+) runs until (\d\d:\d\d:\d\d)(?: \(stamp (\S+),)?", msg):
            open_[r.group(1)] = at
            stamps[r.group(1)] = r.group(3)
            deadline = time.mktime(time.strptime(f"{m.group(1)[:10]} {r.group(2)}", "%Y-%m-%d %H:%M:%S"))
            deadline += 86400 if deadline < at else 0
            waits = None
        elif r := re.match(r"(?:busy|yielded to): (.+?)(?: \((\S+), .*)?$", msg):
            waits = r.group(1)
            if r.group(2) in open_:
                hours.append({"task": r.group(2), "start": open_.pop(r.group(2)), "end": at, "result": "yielded", "why": waits,
                              "stamp": stamps.get(r.group(2))})
        elif msg.startswith("free since"):
            waits = None
        elif r := re.match(r"worker of (\S+) ended early", msg):
            if r.group(1) in open_:
                hours.append({"task": r.group(1), "start": open_.pop(r.group(1)), "end": at, "result": "early",
                              "stamp": stamps.get(r.group(1))})
        elif r := re.match(r"task (\S+) done for this hour", msg):
            if r.group(1) in open_:
                hours.append({"task": r.group(1), "start": open_.pop(r.group(1)), "end": at, "result": "done",
                              "stamp": stamps.get(r.group(1))})
    hours = [h for h in hours if now - h["end"] <= HISTORY_DAYS * 86400]
    for h in hours:
        h.update(kind="hour", id=f"hour-{h['task']}-{int(h['start'])}")
        follow_rename(h)
        v = verdict(h["task"], h["stamp"], h["end"])
        h.update(verdict=v and v["text"], review=v and v["path"])
    return hours, waits, deadline


def follow_rename(h):
    """An hour of a task whose folder was renamed since: its stamp's files moved with the folder, so the folder
    holding them is the task now; the old name stays as `was`."""
    if not h.get("stamp") or os.path.isdir(f"{ROTATION}/tasks/{h['task']}"):
        return
    found = glob.glob(f"{ROTATION}/tasks/*/results/{h['stamp']}[-.]*")
    if found:
        h.update(was=h.get("was") or h["task"], task=found[0].split("/")[-3])


def verdict(task, stamp, end):
    """The first bold line of the last review written for this stretch of the task's hour (review.sh names each
    <stamp>-<HHMM>.review.md and writes its last one just after the hour ends)."""
    if not stamp:
        return None
    reviews = [(os.path.getmtime(f), f) for f in glob.glob(f"{ROTATION}/tasks/{task}/results/{stamp}-*.review.md")]
    reviews = [r for r in reviews if r[0] <= end + REVIEW_AFTER_S]
    if not reviews:
        return None
    last = max(reviews)[1]
    line = next((l for l in (read(last) or "").splitlines() if l.startswith("**")), None)
    text = re.sub(r"^Verdict:\s*", "", " ".join(line.replace("**", "").split())) if line else None
    return {"text": text[:VERDICT_CHARS] if text else None, "path": last}


def rotation(procs, now, jobs):
    state = read(f"{ROTATION}/state")
    if state is None:
        return None
    values = dict(re.findall(r"(\w+)=(\S*)", state))
    # the tasks PC Monitor took out of the rotation (/srv/queue/move remove) keep their folders
    retired = set((read(f"{ROTATION}/retired") or "").split())
    paths = sorted(t for t in glob.glob(f"{ROTATION}/tasks/*") if os.path.isdir(t) and os.path.basename(t) not in retired)
    by_name = {os.path.basename(t): task_info(t) for t in paths}
    # rotation.sh writes its hour-by-hour schedule (speed-up tasks every other hour); task_i indexes it
    schedule = [n for n in (read(f"{ROTATION}/schedule") or "").split() if n in by_name] or list(by_name)
    i = int(values.get("task_i") or 0)
    i = i if i < len(schedule) else 0
    # queue jobs moved to Passive wait in next as job:<unit>, released to the queue when the rotation reaches them
    for j in jobs:
        if j["passive"]:
            by_name["job:" + j["unit"]] = {"name": "job:" + j["unit"], "job": j["unit"], "title": j["title"] or j["unit"],
                                           "about": j["about"] or "", "runner": "job", "models": [], "review_minutes": None}
    # the tasks dragged first in PC Monitor (next) run before the schedule resumes at resume_i
    picked = [n for n in (read(f"{ROTATION}/next") or "").split() if n in by_name]
    picked += [n for n in by_name if n.startswith("job:") and n not in picked]
    r = values.get("resume_i")
    r = int(r) % len(schedule) if r and schedule else (i + 1) % max(1, len(schedule))
    # a task moved into Priority shows there, as its job, until that job ends
    moved = {j["task"] for j in jobs if j.get("task")}
    ahead = schedule[i:i + 1] + [n for n in picked + schedule[r:] + schedule[:r] if n not in moved]
    tasks = [by_name[n] for n in dict.fromkeys(ahead)]
    log = tail(f"{ROTATION}/rotation.log", 1)
    try:
        uid = pwd.getpwnam(IDLE_USER).pw_uid
    except KeyError:
        uid = None
    # its own worker only: a task job's or a night job's workers are the idle user too, in their own units
    worker = [p for p in unit_procs(procs, ROTATION_UNIT) if p["uid"] == uid]
    hours, waits, deadline = rotation_log(now)
    titles = {}
    for h in hours:
        h["title"] = titles.get(h["task"]) or titles.setdefault(h["task"], task_info(f"{ROTATION}/tasks/{h['task']}")["title"])
    model = re.search(r"^MODEL=(\S+)", read(f"{ROTATION}/worker.sh") or "", re.M)
    stamp = values.get("stamp") or ""
    current = schedule[i] if schedule else None
    sessions = len(glob.glob(f"{ROTATION}/tasks/{current}/results/{stamp}.prompt-*.txt")) if current and stamp else 0
    return {"task": current, "tasks": len(tasks), "list": tasks, "used": int(values.get("used") or 0),
            "hold": os.path.exists(f"{ROTATION}/HOLD"), "last": log["lines"][-1] if log and log["lines"] else None,
            "working": bool(worker), "since": min((p["start"] for p in worker), default=None),
            "rss": sum(p["rss"] for p in worker), "deadline": deadline if worker else None, "waits": waits,
            "worker_model": model.group(1) if model else None, "sessions": sessions, "hours": hours,
            "next_review": int(values.get("next_review") or 0) or None}


def history():
    out = run(["sudo", "-n", "journalctl", "_PID=1", "--since", HISTORY_SINCE, "-o", "json",
               "--output-fields=MESSAGE,UNIT"], timeout=20)
    # A job started with --description logs "Started <description>." like any service: a job is a unit with no unit
    # file (systemd-run's are transient), a template's instance counts as its template's.
    files = {l.split()[0] for l in run(["systemctl", "list-unit-files", "--type=service", "--no-legend"]).splitlines() if l.strip()}
    transient = lambda u: u not in files and re.sub(r"@.*\.service$", "@.service", u) not in files
    # A unit name comes back when a job is started again: each end closes the run started last under that name.
    started, runs = {}, []
    for line in out.splitlines():
        try:
            d = json.loads(line)
        except ValueError:
            continue
        msg, unit, ts = d.get("MESSAGE"), d.get("UNIT"), int(d.get("__REALTIME_TIMESTAMP", 0)) / 1e6
        if not isinstance(msg, str) or not unit or not unit.endswith(".service"):
            continue
        if msg.startswith("Started ") and transient(unit):
            started[unit] = (ts, msg.removeprefix("Started ").rstrip("."))
        elif unit in started and ("Deactivated successfully" in msg or "Failed with result" in msg):
            result = "ok" if "Deactivated" in msg else re.sub(r".*result '([^']*)'.*", r"\1", msg)
            runs.append((unit, started.pop(unit), (ts, result)))
    out = []
    for u, (start, what), (end, result) in runs:
        what = what.removeprefix("[systemd-run] ")
        script = what.split()[0]
        # The log's last line belongs to this run only if nothing wrote it since.
        log = tail(os.path.splitext(script)[0] + ".log", 1) if script.endswith(".sh") else None
        if log and log["mtime"] > end + 5:
            log = None
        unit = u.removesuffix(".service")
        out.append({"kind": "job", "id": f"job-{unit}-{int(start)}", "unit": unit, "description": what, "start": start,
                    "end": end, "result": result, "log": log["lines"][-1] if log and log["lines"] else None})
    return out


def job_detail(job):
    text = run(["sudo", "-n", "journalctl", "-u", job["unit"] + ".service", "--since", f"@{int(job['start'])}",
                "--until", f"@{int(job['end']) + 1}", "-n", str(DETAIL_LINES), "-o", "short-iso", "--no-pager"])
    return f"{job['description']}\n\nThe unit's last {DETAIL_LINES} journal lines:\n\n{text.strip() or '(none)'}\n"


def hour_detail(hour):
    review = read(hour["review"]) if hour.get("review") else None
    files = sorted(os.path.basename(f) for f in glob.glob(f"{ROTATION}/tasks/{hour['task']}/results/{hour['stamp']}*")) if hour.get("stamp") else []
    return (review or "No review was written for this stretch.\n") + "\n\nFiles of this hour in results/:\n" + "\n".join(files) + "\n"


def keep_history(runs, hours, now):
    """Adds the runs and hours not kept yet to HISTORY_DIR and returns everything kept, or None without the disk."""
    if not os.path.ismount("/mnt/d"):
        return None
    try:
        os.makedirs(f"{HISTORY_DIR}/details", exist_ok=True)
        with open(HISTORY_LOCK, "w") as lock:
            fcntl.flock(lock, fcntl.LOCK_EX)
            kept = []
            for line in (read(f"{HISTORY_DIR}/runs.jsonl") or "").splitlines():
                try:
                    kept.append(json.loads(line))
                except ValueError:
                    continue
            # an hour kept under a task's old name takes its new one, its details written again
            live = {h["id"]: h for h in hours}
            moved = [i for i, k in enumerate(kept) if k["kind"] == "hour" and k["id"] in live and live[k["id"]]["task"] != k["task"]]
            for i in moved:
                h = live[kept[i]["id"]]
                with open(f"{HISTORY_DIR}/details/{h['id']}.txt", "w") as d:
                    d.write(hour_detail(h))
                kept[i] = {k: v for k, v in h.items() if k != "review"}
            if moved:
                with open(f"{HISTORY_DIR}/runs.jsonl.new", "w") as f:
                    f.writelines(json.dumps(k) + "\n" for k in kept)
                os.replace(f"{HISTORY_DIR}/runs.jsonl.new", f"{HISTORY_DIR}/runs.jsonl")
            seen = {k["id"] for k in kept}
            new = [r for r in runs if r["id"] not in seen]
            new += [h for h in hours if h["id"] not in seen and now - h["end"] > REVIEW_AFTER_S]
            with open(f"{HISTORY_DIR}/runs.jsonl", "a") as f:
                for r in new:
                    with open(f"{HISTORY_DIR}/details/{r['id']}.txt", "w") as d:
                        d.write(job_detail(r) if r["kind"] == "job" else hour_detail(r))
                    r = {k: v for k, v in r.items() if k != "review"}
                    f.write(json.dumps(r) + "\n")
                    kept.append(r)
            return kept
    except OSError:
        return None


def fold(runs):
    """Runs of one job started again and again (a backfill every 9 min) fold into one row with their count."""
    out = []
    for r in sorted(runs, key=lambda r: r["end"]):
        prev = out[-1] if out else None
        if prev and prev["description"] == r["description"] and re.sub(r"-\d+$", "", prev["unit"]) == re.sub(r"-\d+$", "", r["unit"]):
            prev.update(end=r["end"], result=r["result"], log=r["log"], id=r["id"], count=prev["count"] + 1,
                        failed=prev["failed"] + (r["result"] != "ok"), unit=re.sub(r"-\d+$", "", prev["unit"]))
        else:
            out.append(dict(r, count=1, failed=int(r["result"] != "ok")))
    return out


def main():
    now = time.time()
    procs = processes()
    own_scope = procs.get(os.getpid(), {}).get("cgroup")
    g = gpu()
    load = (read("/proc/loadavg") or "0 0 0").split()[:3]
    loose_jobs = loose(procs, g, own_scope)
    skip = {pid for job in loose_jobs for pid in job.pop("tree")}
    job_list = jobs(procs, g)
    snap = {
        "now": now, "host": os.uname().nodename, "boot": BOOT, "load": [float(x) for x in load],
        "cpus": os.cpu_count(), "memory": memory(), "disks": disks(), "services": services(procs, g),
        "jobs": job_list, "loose": loose_jobs, "ssh": over_ssh(procs, own_scope, now, skip),
        "downloads": downloads(procs), "models": models(), "clients": clients(), "ollama": ollama(),
        "rotation": rotation(procs, now, job_list),
    }
    runs, hours = history(), (snap["rotation"] or {}).get("hours", [])
    kept = keep_history(runs, hours, now)
    shown = lambda r: now - r["end"] <= HISTORY_DAYS * 86400
    snap["kept"] = HISTORY_DIR if kept is not None else None
    snap["history"] = fold([r for r in (kept if kept is not None else runs) if r["kind"] == "job" and shown(r)])
    if snap["rotation"]:
        live = {h["id"] for h in hours}
        snap["rotation"]["hours"] = hours + [h for h in (kept or []) if h["kind"] == "hour" and h["id"] not in live and shown(h)]
        for h in snap["rotation"]["hours"]:
            follow_rename(h)
            h.pop("stamp", None), h.pop("review", None)
    if g:
        g["procs"] = [{"pid": p, "bytes": b} for p, b in g["procs"].items()]
    snap["gpu"] = g
    print(json.dumps(snap))


if __name__ == "__main__":
    main()
