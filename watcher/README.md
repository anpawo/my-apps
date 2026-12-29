# watcher

What the answers you are waiting for brought back, one line at a time, on ⌘⌥K.

![⌘⌥K over a desktop with 4 in the menu bar: the panel fades in on the first of four lines, the groups they belong to named above; → shows the next and ← comes back; ↑ goes to the next group; ↓ asks to set the line aside and ↵ does it, the count dropping to 3; S shows the watch list, the checks still watched and those done this week, each with the logo of what it reads; S again goes back, esc closes, and a new line brings the count back to 4](docs/demo.gif)

It runs the checker (`checker.mjs sweep` every minute: a new mail sends the checks it concerns at once; the full `checker.mjs check` at :10) and reads its state (`~/.local/state/watcher`): a
headless follow-up that finished something, or stopped on something that needs you. The menu bar shows how
many lines wait, a line and the older ones fused under it counting as one; ⌘⌥K opens them Spotlight-style.

A check that arrives, and each line a follow-up leaves, also pops up a macOS banner; a click on it opens the panel there.

A job launchd runs on a schedule leaves a line too once it has stayed failed for ten minutes: ↵ opens a session on it, and
the line goes by itself when a run passes. Watcher starts nothing again and repairs nothing.

`Watcher --banner <title> <body> [<job> | --open <file or URL>]` posts a banner for a script: a click opens the file or the
page, or the session that started the job.

![The panel: the groups that hold a line, the one shown in white, then one line waiting, its subject, what the follow-up left, its age, and the buttons to move, open, set aside](docs/panel.png)

The groups that hold a line are named above it with their counts: Human action, Errors, News, Answers, Money, Mac upkeep.
Which tool's lines go to which group is in `Sources/watcher/Topic.swift`; a line no tool there claims goes to Human action
when it waits on you, else to Answers.

| Key | Does |
|---|---|
| ← → | move through the lines, group after group, none is dropped |
| ↑ | go to the next group |
| ↵ | resume the line's session in Vibe Code X, and set the line aside |
| ↓ then ↵ | set the line aside as done, without opening it |
| S | the watch list: the checks still watched, and under them those done in the last 7 days (newest first: the pointer on one shows Add back, which brings back the line its follow-up left, set aside or not, shown and ↵ away from its session; a check that left none is watched again from now, and stays listed here); a click on a check opens its session: the one its follow-up ended in, else the one that asked, brought to the front when it still runs, resumed in a new window when not; S again goes back to the lines, or closes Watcher when none waits |
| ⎋ | close |

With no line waiting, ⌘⌥K opens on the watch list.

## Checking it without a window

`watcher --render out.png` draws the panel offscreen (also `out-asking.png`, `-empty`, `-checks`, and `-own` on your own lines).
`docs/make-demo.sh` draws the GIF above again: the app renders each frame offscreen (`--render-demo`), on
made-up lines and checks over a stock wallpaper, and ffmpeg puts them together.
