# PC Monitor

What the Linux PC is doing, read from the Mac: what runs there and since when, what is queued and whether it will fit, what holds its RAM and VRAM, what fills its disks, its model servers and the jobs that finished today.

![PC Monitor: the Priority, Passive and Ideas blocks in the side panel, the gauges and tabs, and the running task with why its model](docs/screenshot.png)

Every 10 s it runs `Resources/probe.py` on the PC over `ssh mr-pc` (one shared connection) and draws what it prints. Nothing is started or stopped on the PC; the only change it makes there is the order of the waiting jobs and of the passive tasks.

- **Side panel, three blocks**: **Priority**, the one queue of `systemd-run` jobs: what runs (with processes left from a closed ssh session in orange, downloads, a server answering a client), then what is queued and whether it fits. Jobs that wait their turn through `/srv/queue/turn` (`~/self/ai-research/pc-big-models/queue`) come as a priority list: drag one to another place and the PC runs them in that order (`/srv/queue/reorder`). A job is a monolith and runs alone, unless it waits with `turn --shareable` (no model, no timing): then it runs beside other shareable jobs and the idle rotation, its page says which. **Passive**: the idle rotation's tasks (`/srv/idle/tasks`), one hour each in turn while Priority is empty, the current one first with its minutes left; drag the others into another order and the rotation runs them that way, one hour each, before its usual schedule resumes (`/srv/idle/bin/next-order`). **Ideas**: experiments to maybe run later, one line each in `~/self/ai-research/pc-big-models/ideas.md` (read on the Mac, `PC_MONITOR_IDEAS` names another file), with the day each was added and why. A red block above them when the PC does not answer or its SSD is 90 % full, an orange one when jobs run outside the one queue.
- **An item clicked**, its page in blocks: what it is (a task's brief, a job's script and step), its figures (hour used, sessions, Claude's next review, RAM and VRAM held, its peak against the room left), its model with the server's last decode and prompt speed, and why that model, in measured figures from `mr-pc.nix`. With nothing clicked, the page shows what runs.
- **Top line**: a live dot, the PC's uptime and load and when it was last read; **Read now** (⌘R) reads it at once. Under it, RAM, swap, VRAM, GPU and the disks, each as used of its total.
- **Tabs** under the gauges, each its own page:
  - **Models**: the room left for one more model, then each server (loaded, asleep, stopped while a job runs, restarts) with its last speed and why its model; Ollama; the idle rotation.
  - **History**: the last 30 days. First the passive hours: done, ended early, or gave way to a job, each with its review's verdict. Then the jobs that ended, with their description or last log line; a job run again and again (a backfill every 9 min) is one row with its count. NixOS rebuilds and agents' quick checks are only counted.
  - **Memory**: RAM and VRAM each as a bar split between the servers, jobs and processes holding them, then everything else.
  - **Disks**: each disk split between its biggest folders (`du`, measured in the background every 10 min), then every model file, where it is and which server or job uses it.
  - **This Mac**: the ssh tunnels to the PC and `forever.py`.

When the PC does not answer, it shows ssh's error and the `pc` skill's layer-by-layer verdict.

The keys, also under the gear beside the name:

| Key | Does |
|---|---|
| ⌘R | Read the PC now |
| ↑ ↓ | Previous or next item in the blocks |
| ⌘1 to ⌘5 | A tab |

Tauri 2: `src-tauri/` runs ssh and `ps`, `ui/` is plain HTML, CSS and JS in the look of One Text and Trading (black page, Inter, floating side panel), with the status pill and resource gauges of `~/self/templates/web`.

```sh
./install.sh                                    # check, build, copy to ~/Applications
node tests/ui.mjs [out dir]                     # the fit logic and the page, headless WebKit on a made-up reading
node tests/capture.mjs reading.json out.png     # draw a saved reading, no window shown
```

`PC_MONITOR_HOST` names another ssh host than `mr-pc`.

The app serves `ui/` from this folder while it exists (`PC_MONITOR_UI` names another) and reloads the page when a file there changes: a front edit shows without rebuilding or restarting. Without the folder it uses the copy built in.
