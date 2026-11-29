# PC Monitor

What the Linux PC is doing, read from the Mac: the jobs running and queued and since when, whether two of them fit in its memory at the same time, its model servers, downloads and what ended today.

![PC Monitor: memory and disks, a benchmark job running beside a download started outside the queue, whether they fit together, the servers, downloads and the jobs that ended in the last day](docs/screenshot.png)

Every 10 s it runs `Resources/probe.py` on the PC over `ssh mr-pc` (one shared connection) and draws what it prints. Nothing is started, stopped or changed on the PC.

- **Jobs**: each `systemd-run` unit (the queue's jobs), with when it started, what it does right now (downloading a model and how far, a `llama-server` on which model, a script) and its log's last line. A unit whose script waits for another (`while systemctl is-active …`) and does nothing yet is **Queued**. Processes left running from a closed ssh session (`nohup`, `setsid`) show as **Outside the queue**, and an orange line says when more than one job works at once.
- **Can they run at the same time?**: each pair of model servers and jobs, judged on RAM plus VRAM at their peaks (the largest model a job's script names, plus its drafter): fits, would swap, one waits for the other, one stops the other while it runs, or both use the same port. Above them, the room left for one more model.
- **Servers**: `llama-server` units (asleep, loaded, starting, stopped by a job, restarts), Ollama's loaded models, the idle rotation's task and why it yields.
- **Downloads**, from aria2's own progress file, with the speed once a minute and a half of readings is in.
- **Ended in the last 24 h**, from the journal, with each job's last log line.
- **This Mac**: the ssh tunnels to the PC and `forever.py`.

When the PC does not answer, it shows ssh's error and the `pc` skill's layer-by-layer verdict.

| Key | Does |
|---|---|
| ⌘R | Read the PC now |

```sh
./install.sh                                   # build, copy to ~/Applications
"PC Monitor.app/Contents/MacOS/PCMonitor" --render out.png   # draw the window into a PNG, no window shown
swift run check                                # the fit and parsing checks
```

`PC_MONITOR_HOST` names another ssh host than `mr-pc`.
