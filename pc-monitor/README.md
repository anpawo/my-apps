# PC Monitor

What the Linux PC is doing, read from the Mac: the jobs running and queued and since when, whether two of them fit in its memory at the same time, its model servers, downloads and what ended today.

![PC Monitor: the side panel of sections with their counts, then memory and disks, the jobs running and queued, and whether they fit together](docs/screenshot.png)

Every 10 s it runs `Resources/probe.py` on the PC over `ssh mr-pc` (one shared connection) and draws what it prints. Nothing is started, stopped or changed on the PC.

- **Side panel**: one row per section with its count, coloured by its worst state, and a line under its name; a red block above them when the PC does not answer, an orange one when jobs run outside the one queue. A row clicked scrolls to its section; ↑ ↓ move between them.
- **Top line**: a live dot, the PC's uptime and load and when it was last read; **Read now** (⌘R) reads it at once. Under it, RAM, swap, VRAM, GPU and the disks.
- **Jobs**: each `systemd-run` unit (the queue's jobs), with when it started, what it does right now (downloading a model and how far, a `llama-server` on which model, a script) and its log's last line. A unit whose script waits for another (`while systemctl is-active …`) and does nothing yet is **Queued**. Processes left running from a closed ssh session (`nohup`, `setsid`) show as **Outside the queue**.
- **Can they run at the same time?**: each pair of model servers and jobs, judged on RAM plus VRAM at their peaks (the largest model a job's script names, plus its drafter): fits, too big, one after the other, never together (one stops the other), or the same port. Above them, the room left for one more model.
- **Servers**: `llama-server` units (asleep, loaded, starting, stopped by a job, restarts), Ollama's loaded models, the idle rotation's task and why it yields.
- **Downloads**, from aria2's own progress file, with the speed once a minute and a half of readings is in.
- **Ended in the last 24 h**, from the journal, with each job's last log line.
- **This Mac**: the ssh tunnels to the PC and `forever.py`.

When the PC does not answer, it shows ssh's error and the `pc` skill's layer-by-layer verdict.

| Key | Does |
|---|---|
| ⌘R | Read the PC now |
| ↑ ↓ | Previous or next section |

Tauri 2: `src-tauri/` runs ssh and `ps`, `ui/` is plain HTML, CSS and JS in the look of One Text and my-daily-trading (black page, Inter, floating side panel), with the status pill and resource gauges of `~/self/templates/web`.

```sh
./install.sh                                    # check, build, copy to ~/Applications
node tests/ui.mjs [out dir]                     # the fit logic and the page, headless WebKit on a made-up reading
node tests/capture.mjs reading.json out.png     # draw a saved reading, no window shown
```

`PC_MONITOR_HOST` names another ssh host than `mr-pc`.

The app serves `ui/` from this folder while it exists (`PC_MONITOR_UI` names another) and reloads the page when a file there changes: a front edit shows without rebuilding or restarting. Without the folder it uses the copy built in.
