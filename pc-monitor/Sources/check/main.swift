import Foundation
import PCCore

var failures = 0
func expect(_ ok: Bool, _ what: String) {
    if !ok { failures += 1; print("FAIL: \(what)") }
}

let GiB: Int64 = 1_073_741_824

// Shaped like the PC on 30/11 00:40: two model servers asleep, a job downloading before its benchmark, a second job
// queued behind it, a loose download and a loose search.
let fixture = """
{"now": 1000, "host": "pc", "boot": 0, "load": [0.1, 0.2, 0.3], "cpus": 12,
 "memory": {"total": \(32 * GiB), "available": \(28 * GiB), "swap_total": \(16 * GiB), "swap_used": \(2 * GiB)},
 "disks": [{"mount": "/", "total": \(128 * GiB), "free": \(20 * GiB)}],
 "services": [
  {"unit": "llama-cpp", "description": "", "active": "active", "sub": "running", "since": 10, "restarts": 0,
   "rss": 262000000, "gpu": 113000000, "models": [{"name": "Qwen.gguf", "size": \(22 * GiB)}], "ports": [8080],
   "alias": "qwen", "pid": 1},
  {"unit": "llama-gemma4", "description": "", "active": "active", "sub": "running", "since": 20, "restarts": 20,
   "rss": 750000000, "gpu": 104000000, "models": [{"name": "gemma.gguf", "size": \(16 * GiB)},
   {"name": "gemma-assistant.Q8_0.gguf", "size": \(GiB / 2)}], "ports": [8090], "alias": "gemma", "pid": 2},
  {"unit": "ollama", "description": "", "active": "active", "sub": "running", "since": 5, "restarts": 0,
   "rss": 100, "gpu": 0, "models": [], "ports": [], "alias": null, "pid": 3}],
 "jobs": [
  {"unit": "heretic", "description": "[systemd-run] /srv/bench/heretic.sh", "script": "/srv/bench/heretic.sh",
   "since": 100, "pid": 10, "rss": 27000000, "gpu": 0, "waits": [], "stops": ["llama-cpp", "llama-gemma4"],
   "models": [{"name": "gemma-assistant.Q8_0.gguf", "size": \(GiB / 2)},
   {"name": "heretic.gguf", "size": \(16 * GiB), "partial": true}], "ports": [8091],
   "phase": {"kind": "download", "what": "heretic.gguf.part"}, "log": null, "processes": 2},
  {"unit": "np2", "description": "[systemd-run] /srv/bench/np2.sh", "script": "/srv/bench/np2.sh",
   "since": 200, "pid": 11, "rss": 8000000, "gpu": 0, "waits": ["heretic"], "stops": ["llama-cpp", "llama-gemma4"],
   "models": [{"name": "Qwen.gguf", "size": \(22 * GiB)}, {"name": "gemma.gguf", "size": \(16 * GiB)},
   {"name": "gemma-assistant.Q8_0.gguf", "size": \(GiB / 2)}], "ports": [8091], "phase": null, "log": null,
   "processes": 2}],
 "loose": [
  {"pid": 20, "since": 300, "args": "bash -c aria2c", "rss": 21000000, "gpu": 0,
   "phase": {"kind": "download", "what": "big.gguf.part"}, "models": [{"name": "big.gguf", "size": \(20 * GiB)}],
   "ports": [], "log": null},
  {"pid": 21, "since": 400, "args": "bash -c atsa", "rss": 286000000, "gpu": 0,
   "phase": {"kind": "process", "what": "/home/u/atsa/venv/bin/python3 /home/u/atsa/venv/bin/atsa run --symbols X"},
   "models": [], "ports": [], "log": {"path": "/x/run2.log", "lines": ["gen 1"], "mtime": 900}}],
 "ssh": [], "downloads": [{"name": "big.gguf", "mtime": 1000, "total": 2000, "done": 1000}],
 "models": [], "clients": [], "ollama": [], "rotation": null, "history": [],
 "gpu": {"name": "RTX", "total": \(6 * GiB), "used": 236000000, "util": 0, "procs": [{"pid": 1, "bytes": 113000000}]}}
"""

do {
    let s = try Snapshot.decode(Data(fixture.utf8))
    let list = consumers(s)
    let byID = Dictionary(uniqueKeysWithValues: list.map { ($0.id, $0) })

    // a job with no working process, waiting on an active one, is queued
    expect(byID["np2"]?.state == .queued, "queued when it waits for an active job and does nothing")
    expect(byID["heretic"]?.state == .working, "working while it downloads")
    // its peak counts the model it will load, plus its drafter
    expect(byID["heretic"]?.need == 16 * GiB + GiB / 2, "job peak is its largest model plus drafter")
    expect(byID["np2"]?.need == 22 * GiB + GiB / 2, "job peak takes the largest model, not their sum")
    // a loose download holds no model in memory
    expect(byID["download big.gguf"]?.usesModel == false, "a download is not a model in memory")
    expect(byID["atsa run"] != nil, "a loose python job is named after its program and verb")
    // servers asleep still need their weights back when a request comes
    expect(byID["llama-cpp"]?.state == .sleeping, "a server under 2 GB is asleep")
    expect(byID["llama-gemma4"]?.need == 16 * GiB + GiB / 2, "server need is its model and drafter")
    var starting = s
    starting.services[0].active = "activating"
    expect(consumers(starting).contains { $0.id == "llama-cpp" }, "a server still starting counts toward the fit")
    expect(byID["ollama"] == nil, "ollama with no model loaded holds nothing worth judging")

    let cap = capacity(s)
    expect(cap == 38 * GiB, "capacity is RAM plus VRAM")
    let both = verdict(byID["llama-cpp"]!, byID["llama-gemma4"]!, capacity: cap)
    expect(both.kind == .tooBig, "both servers awake exceed RAM plus VRAM")
    expect(verdict(byID["np2"]!, byID["heretic"]!, capacity: cap).kind == .sequential, "a waiting job is sequential")
    expect(verdict(byID["heretic"]!, byID["llama-cpp"]!, capacity: cap).kind == .exclusive, "a job that stops a server never overlaps it")
    expect(verdict(byID["atsa run"]!, byID["llama-cpp"]!, capacity: cap).kind == .fits, "a small job fits beside a server")

    let clash = Consumer(id: "x", kind: .job, state: .working, now: 0, need: GiB, ports: [8091], usesModel: true)
    expect(verdict(clash, byID["heretic"]!, capacity: cap).kind == .portClash, "two jobs on one port clash")

    let all = pairs(list, capacity: cap)
    expect(!all.contains { $0.a == "download big.gguf" && $0.b == "atsa run" }, "no pair between two jobs without a model")
    expect(working(list).map(\.id) == ["heretic", "download big.gguf", "atsa run"], "working lists the busy jobs")

    // the working job stops both servers, so its own peak and the loose jobs are what is held
    let held = 16 * GiB + GiB / 2 + 21_000_000 + 286_000_000
    expect(room(s, list) == cap - systemReserveBytes - Int64(held), "room leaves out servers a working job stops")
} catch {
    failures += 1
    print("FAIL: fixture does not decode: \(error)")
}

expect(commandName("/usr/bin/python3 -u /a/b/forever.py --x") == "forever.py", "a script is named by its file")
expect(duration(3 * 3600 + 5 * 60) == "3 h 05 min", "hours keep two-digit minutes")
expect(duration(90000) == "1 d 1 h", "days show hours")

let r = rate(previous: Download(name: "a", mtime: 0, total: 1000, done: 100), previousAt: 0,
             current: Download(name: "a", mtime: 0, total: 1000, done: 300), at: 10)
expect(r?.perSecond == 20 && r?.left == 35, "rate and time left from two readings")
expect(gb(300 * 1_048_576) == "300 MB", "under a gigabyte shows megabytes")

let ps = """
  101 01:49 /usr/bin/ssh ssh -N -o ExitOnForwardFailure=yes -R 8765:127.0.0.1:8765 mr-pc
  102 05:00 /usr/bin/ssh ssh -o ControlPath=/tmp/pcmonitor-%C mr-pc python3 -
  103 2-01:00:00 /opt/python3.12 /opt/python3.12 -u /x/fischer-entry/forever.py
  104 00:01 /bin/zsh zsh -c echo forever.py
  105 00:10 /usr/bin/ssh ssh -o BatchMode=yes mr-pc uptime
"""
let mac = macProcesses(ps: ps, own: "pcmonitor")
expect(mac.map(\.pid) == [101, 103], "Mac side lists tunnels and forever.py, not this app's ssh, a shell or a one-off ssh")
expect(elapsedSeconds("2-01:00:05") == 176405 && elapsedSeconds("01:49") == 109, "ps elapsed time in seconds")
expect(mac.first?.what == "ssh tunnel -R 8765:127.0.0.1:8765", "a tunnel shows its forward")

if failures > 0 { print("\(failures) failed"); exit(1) }
print("check: all passed")
