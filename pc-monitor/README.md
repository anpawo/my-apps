# PC Monitor

What the Linux PC is doing, read from the Mac: what runs there and since when, what is queued and whether it will fit, what holds its RAM and VRAM, what fills its disks, its model servers and the jobs that finished today.

![PC Monitor: the side panel of sections, then what runs now, what is queued, and what uses the memory and disks](docs/screenshot.png)

Every 10 s it runs `Resources/probe.py` on the PC over `ssh mr-pc` (one shared connection) and draws what it prints. Nothing is started, stopped or changed on the PC.

- **Side panel**: one row per section with its count or share, and a line under its name; a red block above them when the PC does not answer or its SSD is 90 % full, an orange one when jobs run outside the one queue. A row clicked scrolls to its section; ↑ ↓ move between them.
- **Top line**: a live dot, the PC's uptime and load and when it was last read; **Read now** (⌘R) reads it at once. Under it, RAM, swap, VRAM, GPU and the disks, each as used of its total.
- **Running now**: the queue's jobs at work (`systemd-run` units: what they do right now, since when, the RAM and VRAM they hold, their log's last line), processes left from a closed ssh session (**Outside the queue**), downloads and the models loaded in a server. Nothing: says the PC is idle.
- **Up next**: each queued job (its script waits for another), what it waits for, and whether its peak fits once that one ends, judged on RAM plus VRAM (the largest model its script names, plus its drafter). Then the room left for one more model.
- **Ideas to try**: experiments to maybe run later, one line each in `~/self/ai-research/pc-big-models/ideas.md` (read on the Mac, `PC_MONITOR_IDEAS` names another file), with the day each was added and why.
- **What uses the memory**: RAM and VRAM each as a bar split between the servers, jobs and processes holding them, then everything else.
- **What fills the disks**: each disk split between its biggest folders (`du`, measured in the background every 10 min), then every model file, where it is and which server or job uses it.
- **Model servers**: loaded, asleep (loads on the first request), stopped while a job runs, restarts; Ollama; the idle rotation and why it waits.
- **Finished today**: the jobs that ended in the last 24 h, from the journal, with their last log line; NixOS rebuilds and agents' quick checks are only counted.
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
