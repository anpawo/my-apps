#!/usr/bin/env python3
"""Runs on the PC (ssh mr-pc python3 - < probe.py) and prints one JSON snapshot: memory, GPU, disks, the long-lived
services, the jobs started with systemd-run, the processes left running outside any unit, downloads in progress and
the jobs that ended in the last day. Read-only."""
import glob
import json
import os
import re
import struct
import subprocess
import sys
import time

SERVICES = ["llama-cpp", "llama-gemma4", "ollama", "idle-rotation", "claude-session"]
MODEL_DIRS = ["/srv/models"]
ROTATION = "/srv/idle"
HISTORY_SINCE = "-24h"
LOG_TAIL_LINES = 3
SSH_COMMAND_MIN_AGE_S = 30
SHELLS = {"bash", "sh", "sleep", "sudo", "nohup", "setsid", "timeout", "env", "tail", "tee"}
CLK_TCK = os.sysconf("SC_CLK_TCK")
# What fills each disk is measured in the background (du over 100 GB takes too long for a 10 s reading) and kept here.
SPACE_ROOTS = ["/", "/mnt/d"]
SPACE_CACHE = "/tmp/pcmonitor-space.json"
SPACE_LOCK = "/tmp/pcmonitor-space.lock"
SPACE_TTL_S = 600
# A measure still running after this is taken for dead and started again.
SPACE_LOCK_S = 1800
MODEL_SEARCH_DEPTH = 4
SPACE_SCRIPT = r"""
import json, os, subprocess, sys
roots, out, depth, lock = json.loads(sys.argv[1]), sys.argv[2], int(sys.argv[3]), sys.argv[4]
mounts, models = {}, []
for r in roots:
    try:
        text = subprocess.run(["du", "-x", "-B1", "-d2", r], capture_output=True, text=True, timeout=900).stdout
    except Exception:
        continue
    mounts[r] = [{"path": p, "size": int(n)} for n, p in (l.split("\t", 1) for l in text.splitlines() if "\t" in l)]
    dev, top = os.stat(r).st_dev, r.rstrip("/").count("/")
    for d, subs, files in os.walk(r):
        subs[:] = [x for x in subs if not x.startswith(".") and d.count("/") - top < depth
                   and os.path.join(d, x) not in ("/nix", "/proc", "/sys", "/dev", "/run")
                   and os.lstat(os.path.join(d, x)).st_dev == dev]
        models += [{"path": os.path.join(d, f), "size": os.path.getsize(os.path.join(d, f))} for f in files
                   if f.endswith(".gguf") and not os.path.islink(os.path.join(d, f))]
with open(out + ".new", "w") as f:
    json.dump({"mounts": mounts, "models": models}, f)
os.chmod(out + ".new", 0o644)
os.replace(out + ".new", out)
try:
    os.remove(lock)
except OSError:
    pass
"""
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


def space(now):
    """The biggest folders on each disk and every model file, from the last background measure; starts the next one
    when that is older than SPACE_TTL_S."""
    try:
        at = os.path.getmtime(SPACE_CACHE)
        with open(SPACE_CACHE) as f:
            cached = dict(json.load(f), at=at)
    except (OSError, ValueError):
        cached = None
    lock_age = now - os.path.getmtime(SPACE_LOCK) if os.path.exists(SPACE_LOCK) else None
    if (cached is None or now - cached["at"] > SPACE_TTL_S) and (lock_age is None or lock_age > SPACE_LOCK_S):
        open(SPACE_LOCK, "w").close()
        args = ["-c", SPACE_SCRIPT, json.dumps(SPACE_ROOTS), SPACE_CACHE, str(MODEL_SEARCH_DEPTH), SPACE_LOCK]
        root = subprocess.run(["sudo", "-n", "true"], capture_output=True).returncode == 0
        subprocess.Popen((["sudo", "-n"] if root else []) + [sys.executable] + args, stdin=subprocess.DEVNULL,
                         stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, start_new_session=True)
    return cached


def show(unit):
    keys = "Id,Description,ActiveState,SubState,ActiveEnterTimestamp,ExecMainStartTimestamp,MainPID,NRestarts,Result,Transient"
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
        })
    return out


def script_of(props):
    m = re.search(r"\[systemd-run\] (.+)", props.get("Description", ""))
    return m.group(1).split()[0] if m else None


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
        out.append({
            "unit": unit.removesuffix(".service"), "description": props.get("Description", ""), "script": script,
            "since": stamp(props.get("ActiveEnterTimestamp")), "pid": int(props.get("MainPID") or 0),
            "rss": sum(p["rss"] for p in members), "gpu": gpu_of(members, g), "waits": waits, "stops": stops,
            "models": model_files(text or ""), "ports": ports(text or ""), "phase": phase(members),
            "log": tail(logs) if logs else None, "processes": len(members),
        })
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


def rotation():
    state = read(f"{ROTATION}/state")
    if state is None:
        return None
    values = dict(re.findall(r"(\w+)=(\S*)", state))
    tasks = sorted(os.path.basename(t) for t in glob.glob(f"{ROTATION}/tasks/*") if os.path.isdir(t))
    i = int(values.get("task_i") or 0)
    log = tail(f"{ROTATION}/rotation.log", 1)
    return {"task": tasks[i] if i < len(tasks) else None, "tasks": len(tasks), "used": int(values.get("used") or 0),
            "hold": os.path.exists(f"{ROTATION}/HOLD"), "last": log["lines"][-1] if log and log["lines"] else None}


def history():
    out = run(["sudo", "-n", "journalctl", "_PID=1", "--since", HISTORY_SINCE, "-o", "json",
               "--output-fields=MESSAGE,UNIT"], timeout=20)
    # A unit name comes back when a job is started again: each end closes the run started last under that name.
    started, runs = {}, []
    for line in out.splitlines():
        try:
            d = json.loads(line)
        except ValueError:
            continue
        msg, unit, ts = d.get("MESSAGE"), d.get("UNIT"), int(d.get("__REALTIME_TIMESTAMP", 0)) / 1e6
        if not isinstance(msg, str) or not unit:
            continue
        if msg.startswith("Started [systemd-run]"):
            started[unit] = (ts, msg.removeprefix("Started [systemd-run] ").rstrip("."))
        elif unit in started and ("Deactivated successfully" in msg or "Failed with result" in msg):
            result = "ok" if "Deactivated" in msg else re.sub(r".*result '([^']*)'.*", r"\1", msg)
            runs.append((unit, started.pop(unit), (ts, result)))
    out = []
    for u, (start, what), (end, result) in runs:
        script = what.split()[0]
        # The log's last line belongs to this run only if nothing wrote it since.
        log = tail(os.path.splitext(script)[0] + ".log", 1) if script.endswith(".sh") else None
        if log and log["mtime"] > end + 5:
            log = None
        out.append({"unit": u.removesuffix(".service"), "description": what, "start": start, "end": end,
                    "result": result, "log": log})
    return out


def main():
    now = time.time()
    procs = processes()
    own_scope = procs.get(os.getpid(), {}).get("cgroup")
    g = gpu()
    load = (read("/proc/loadavg") or "0 0 0").split()[:3]
    loose_jobs = loose(procs, g, own_scope)
    skip = {pid for job in loose_jobs for pid in job.pop("tree")}
    snap = {
        "now": now, "host": os.uname().nodename, "boot": BOOT, "load": [float(x) for x in load],
        "cpus": os.cpu_count(), "memory": memory(), "disks": disks(), "services": services(procs, g),
        "jobs": jobs(procs, g), "loose": loose_jobs, "ssh": over_ssh(procs, own_scope, now, skip),
        "downloads": downloads(procs), "models": models(), "clients": clients(), "ollama": ollama(),
        "rotation": rotation(), "history": history(), "space": space(now),
    }
    if g:
        g["procs"] = [{"pid": p, "bytes": b} for p, b in g["procs"].items()]
    snap["gpu"] = g
    print(json.dumps(snap))


if __name__ == "__main__":
    main()
