# PC Monitor

What the Linux PC is doing, read from the Mac: what runs there and since when, what is queued and whether it will fit, its RAM, VRAM and disks, its model servers and the runs of the last 30 days.

![PC Monitor: the Priority, Passive and Ideas blocks in the side panel, the gauges, and the running task with why its model](docs/screenshot.png)

Every 10 s it runs `Resources/probe.py` on the PC over `ssh mr-pc` (one shared connection) and draws what it prints. Nothing is started or stopped on the PC; the only changes it makes there are the order of the waiting jobs and of the passive tasks, and the history it keeps on the data disk.

- **Side panel, four blocks**: **Running**, what works on the PC now: the jobs at work, processes left from a closed ssh session in orange, downloads, a server answering a client, and the passive task at work or paused; never empty, it says when the PC is idle. **Priority**, the one queue of `systemd-run` jobs: what is queued and whether it fits. Jobs that wait their turn through `/srv/queue/turn` (`~/self/ai-research/pc-big-models/queue`) come as a priority list: drag one to another place and the PC runs them in that order (`/srv/queue/reorder`). A job is a monolith and runs alone, unless it waits with `turn --shareable` (no model, no timing): then it runs beside other shareable jobs and the idle rotation, and its block has a green edge. **Passive**: the idle rotation's tasks (`/srv/idle/tasks`), one hour each in turn while Priority is empty (the one at work shows in Running); drag them into another order and the rotation runs them that way, one hour each, before its usual schedule resumes (`/srv/idle/bin/next-order`). Each row of Running, Priority and Passive says how long it runs: a task its minutes (an hour unless set), at work the minutes left of them; a plain job until done unless given a limit. Its chip clicked sets it (presets or any minutes, 0 for the default) through `/srv/queue/set-minutes`: a task's length is read again while it runs, so a shorter one ends it and a longer one keeps it going; a job's limit stops it once up, counted from its turn. **Ideas**: experiments to maybe run later, one line each in `~/self/ai-research/pc-big-models/ideas.md` (read on the Mac, `PC_MONITOR_IDEAS` names another file), with the day each was added and why. A red block above them when the PC does not answer or its SSD is 90 % full, an orange one when jobs run outside the one queue.
- **An item clicked**, its page in blocks: what it is (a task's brief, a job's script and step), its figures (hour used, sessions, Claude's next review, RAM and VRAM held, its peak against the room left), its model with the server's last decode and prompt speed, and why that model, in measured figures from `mr-pc.nix`, then its own history: the task's past hours or the job's past runs, each opening its details (**Esc** goes back to the item). Clicked again, or **Esc**, gives the columns back.
- **Top line**: a live dot, the PC's uptime and load and when it was last read; **Read now** (⌘R) reads it at once. Under it, RAM, swap, VRAM, GPU and the disks, each as used of its total.
- **Columns** under the gauges, side by side, each scrolling on its own, each server or run a block of its own, with nothing clicked:
  - **Models**: the room left for one more model when there is some, then each server (loaded, asleep, stopped while a job runs, restarts) with its last speed and why its model; Ollama; the idle rotation.
  - **History**: the last 30 days. First the passive hours: done, ended early, or gave way to a job, each with its review's verdict. Then the jobs that ended, with their description or last log line; a job run again and again (a backfill every 9 min) is one row with its count. NixOS rebuilds and agents' quick checks are only counted. A row clicked opens its details: the hour's review, or the job's command and its last log lines.
- **History kept on D:** each finished run is written once to `/mnt/d/pc-history` on the PC: `runs.jsonl`, one line per run, and `details/<id>.txt`, its review or log copied at the time, so it outlives the journal and the reviews the idle tasks delete.

When the PC does not answer, it shows ssh's error and the `pc` skill's layer-by-layer verdict.

The keys, also under the gear beside the name:

| Key | Does |
|---|---|
| ⌘R | Read the PC now |
| ↑ ↓ | Previous or next item in the blocks |
| Esc | Back to the columns |

Tauri 2: `src-tauri/` runs ssh, `ui/` is plain HTML, CSS and JS in the look of One Text and Trading (black page, Inter, floating side panel), with the status pill and resource gauges of `~/self/templates/web`.

```sh
./install.sh                                    # check, build, copy to ~/Applications
node tests/ui.mjs [out dir]                     # the fit logic and the page, headless WebKit on a made-up reading
node tests/capture.mjs reading.json out.png     # draw a saved reading, no window shown
```

`PC_MONITOR_HOST` names another ssh host than `mr-pc`.

The app serves `ui/` from this folder while it exists (`PC_MONITOR_UI` names another) and reloads the page when a file there changes: a front edit shows without rebuilding or restarting. Without the folder it uses the copy built in.
