# Fleet

A macOS background app that shows you every session open in Vibe Code X (VCX) the moment you
stop working, so you come back from a coffee and immediately see which sessions finished, which
are still grinding, and which are sitting there waiting for you to answer something.

![A bare desktop, then Fleet's panel after 45 s idle or ⌘⌥L: ten sessions in project groups (portfolio, atlas, video-code, my-hub, then fleet and siege on a second desktop under a rule), each card coloured by its state, between MEMORY, DISK and MONEY on the left and MAIL, TODO and MESSAGES on the right; atlas finishes its turn and turns green, portfolio asks a question and turns blue, then each side block unfolds in turn: MEMORY's kernel, GPU and top apps, the folders DISK saw grow, MONEY's accounts and spending pie, MAIL with a starred sender first, the TODO list and unread chats, and esc brings the desktop back](docs/demo.gif)

Go idle for 45 seconds and a panel appears. One tile per running session, each bordered
by what it's doing:

| Border | Meaning |
|--------|---------|
| 🟩 **green** | finished its turn, ready for a new prompt |
| 🟥 **red** | a tool is running right now |
| 🟦 **blue** | blocked on you: a question or a permission approval |
| ⬜ **white** | just started, nothing asked of it yet |

A tile is deliberately close to empty: the project name, the border colour, the state, and
(only while it's working) the one step in flight. When a session has handed work to a sub-agent
there's one more line, in orange: which sub-agent, and what it's doing right now. That one is
worth its space because nothing else on the tile would move while it runs. The directory is shown only when it isn't
just the project name again. This is a thing you read in half a second from across the desk,
not a dashboard; `--scan` is there when you want the details.

Click a tile and the panel disappears, and the VCX window of that session comes to the
front with your cursor ready to type. Press <kbd>Esc</kbd>, or click the background, to just
dismiss it.

Sessions you can type into come first: ready, then the ones blocked on a question, then the
ones still working, which need nothing from you at all.

The grid keeps two columns for as long as they fit in three rows, so up to six sessions sit in a
2 × 3 block; past that it goes to three across, and past nine it pages sideways a screenful at a
time rather than running off the bottom of the display.

And because the panel only appears when you go idle, a session that asks you something while
you're working in another window would otherwise say nothing until you happened to look, so
that one state also posts a notification. Clicking it goes straight to the window that asked.
Only that state: every turn of every session ends, and a banner for each would teach you to
ignore all of them.

## Opening it yourself

Waiting to go idle is the point, but not when you just want to check on things. Any of these
brings the panel up immediately:

- **<kbd>⌘</kbd><kbd>⌥</kbd><kbd>L</kbd>**: a system-wide hotkey; raises the panel from wherever
  you are. It needs no Accessibility permission, but it does need the chord to be free: if
  another app already owns it, Fleet says so in `/tmp/fleet.log` and the other two still work.
- **Spotlight**: <kbd>⌘</kbd><kbd>Space</kbd>, type `Fleet`, <kbd>↵</kbd>
- **the `fleet` command**: installed to `~/.local/bin/fleet`
- **the menu bar plane**: click it

## The menu bar

Fleet's only permanent presence is a small paper plane at the right of the menu bar. The plane
itself stays plain; a tiny dot at its tail carries the colour of the session that most wants
your attention: blue when one is waiting on an answer, green when one has finished its turn,
red when they are all still working. With nothing running there is no dot at all. A glance tells
you whether anything needs you without opening the panel.

Clicking it toggles the panel. Right-clicking gives the session count broken down by state, plus a quit item,
which unloads the LaunchAgent, since `KeepAlive` would otherwise restart Fleet a second later.
It comes back at the next login.

Spotlight and `fleet` toggle: repeating either puts the panel away. The hotkey only ever brings
it to the front, so hitting it twice is harmless; dismiss with <kbd>Esc</kbd>.

All three reach the copy that's already running rather than starting a second one, so there's
never more than one agent scanning.

## Talking to it

The panel comes up with a text field under the tiles, empty and **already holding the caret**.
No key opens it, on purpose: a key to open it is a key you'd have to press before your dictation
shortcut, and the shortcut should be the only thing you touch. Open the panel, hit your
dictation key, talk.

It is an ordinary text field and nothing else. **Fleet has no microphone**: it opens no audio
input, records nothing, starts nothing listening, and asks for no microphone or speech
permission. If you dictate, that is between you and whatever tool you dictate with: it pastes
into the focused field the same way it would into any other app, and the field cannot tell that
from typing.

**Nothing is sent until you send it.** What lands in the field is a draft: fix the word that
came out wrong, add a sentence, press <kbd>↵</kbd> to send, <kbd>⇧↵</kbd> for a second line,
<kbd>Esc</kbd> to throw it away, and <kbd>Esc</kbd> again, on an empty field, to dismiss the
panel. Whatever comes back appears on a line under the field, which never moves or disappears
while you are aiming at it. That step earns its keep with dictated text, where project
names are what gets mangled most, and the project name is the word that decides which session
your prompt lands in.

What happens next depends on what you asked for. A small model reads the sentence once and picks
one of three destinations:

- **An existing project.** "In fleet, the two self tiles are swapped" opens a terminal in
  `~/self/my-apps/fleet` and starts a Claude Code session with that as its first prompt. The project is
  matched against the directories under `~/self` plus wherever your live sessions are running,
  so you can name one however you normally say it.
- **A new project.** "Start me a CLI that renames photos by their EXIF date" asks first, with the
  proposed directory name editable, then creates it and opens a session there.
- **Anything else.** A question that isn't about code is answered on the panel, rather than
  starting a session that has nowhere to go.

That decision is a model call rather than a keyword list, because keywords get it wrong in both
directions: "the thing where the tiles swap" is code work with no code words in it.

There is no API key to set up. Fleet runs `claude -p` (the same binary it spends its life
watching), so the routing goes through the Claude Code subscription already installed on the
machine rather than prepaid API credits, which are a separate bill. The cost is a couple of
seconds of process startup: about five seconds from pressing <kbd>↵</kbd> to a terminal
opening.

To see where a sentence would go without sending it:

```bash
fleet --route "the tiles in fleet are showing each other's conversations"
#   kind:    existing_project
#   project: fleet
#   prompt:  Fix the tiles showing each other's conversations
```


## When it stays out of the way

Idle time alone can't tell a finished day from a film: both are minutes without a keystroke.
So before the idle trigger fires, Fleet checks whether anything is holding the display awake:
a video playing, a presentation, a screen share. Firefox names its assertion `video-playing`,
which is as direct a statement of intent as you could ask for. If something is, the panel waits.

Only the *idle* trigger defers. The hotkey, the menu bar item and `fleet` all open the panel
mid-film, because those are you asking for it.

This is deliberately typed on **display** sleep rather than system sleep: `caffeinate`, a long
download and an overnight build all keep the machine awake with nobody looking at it, and those
are exactly the moments the panel is welcome. Audio-only playback lands the same way: the panel
is silent, so a podcast is no reason to suppress it.

`fleet --scan` says so when it is deferring:

```
idle: 34s (threshold 45s)
display held awake by "video-playing": the idle trigger is deferred
```

## Install

```bash
git clone https://github.com/anpawo/my-apps.git && cd my-apps/fleet
./install.sh
```

That builds the app, installs it to `~/apps` (else `~/Applications`), registers a LaunchAgent so it starts at
every login and restarts if it ever dies, and drops a `fleet` command in `~/.local/bin`. Nothing
else to configure.

Then, once:

```bash
fleet --install-hooks
```

That is what makes the tile colours right rather than merely likely (see below). It is also
offered from the menu bar, and undone with `fleet --uninstall-hooks`.

If you rebuild Fleet (and you will, it's yours now), run this once:

```bash
./make-signing-identity.sh
```

macOS attaches a granted permission to the app's *signing identity*. The default ad-hoc
signature has no identity: its fingerprint is a hash of the binary, so every rebuild is a new
application as far as macOS is concerned, and every permission is asked for again. The script
creates a self-signed certificate in your login keychain, trusted for code signing and nothing
else; `build.sh` uses it automatically from then on. Approve the permissions one final time
after the next build and they stick. Undo it by deleting **Fleet Self-Signed** from Keychain
Access.

Requires macOS 14+ and the Xcode Command Line Tools (`xcode-select --install`).

To remove it entirely: `./uninstall.sh`

## Battery

This runs all day, so it's built to cost as close to nothing as possible.

**It does no work when you have no sessions open.** Every 60 seconds it asks the kernel for the
process list and checks whether anything named `claude` is alive. If not, it stops there: no
file reads, no UI, no allocations. That check is a couple of syscalls.

When sessions *are* alive it refreshes the whole picture every 5 seconds, so the panel is
current the instant it opens rather than as of whenever it last appeared. That refresh is
cheap: it reads the one small record each VCX process keeps of its windows. While the panel is on screen
the same refresh runs every second, and tiles track their sessions live.

Measured on six live sessions, several of them actively writing: about 1% of one core while
hidden.

The specific things it refuses to do:

- **Never shells out.** No `ps`, no `lsof`, no `pgrep`. Everything comes from `libproc` and
  `sysctl` directly. Forking a process on a timer is the most expensive thing a background agent
  can do, and it's completely avoidable.
- **Never screenshots.** Capturing terminal windows would need ScreenCaptureKit, the Screen
  Recording permission, and real GPU work every refresh. Everything on a tile comes from
  VCX's own record of the session instead, which is cheaper to read, sharper at tile size, and
  needs no permission at all.
- **Timers carry 50% tolerance**, so macOS coalesces the wakeups with other timers instead of
  waking the CPU on our behalf.
- **Stops dead on sleep.** All timers are torn down on sleep or display-off and rebuilt on wake.
- **No live blur.** The panel backdrop is a flat scrim; a full-screen material would be
  continuous GPU work on a window whose entire purpose is to save power.
- Runs as an `Interactive` LaunchAgent: the process that sleeps between ticks is also the one
  that draws the panel, and as `Background` every thread of it ran at priority 4. Only the
  hourly Reels job is `Background` / `LowPriorityIO`.

While the panel is actually on screen it refreshes every 3 seconds. That's the only period where
it does meaningful work, and it ends as soon as you click.

## How it figures things out

**Finding sessions.** Fleet shows the sessions of Vibe Code X and nothing else: a Claude
session started in a bare terminal has no tile. Each VCX process writes one record of its
windows to `~/.local/state/vcx-rust/fleet/<pid>.json`, and Fleet reads those files; a record
whose process is gone is ignored.

**What a tile says.** All of it is VCX's own word, the same one its window shows: the state
(waiting on you, working, background work still out, ready, fresh), the session's name, the
folder its status bar writes, the last prompt and the last few rows of the conversation. Fleet
reads no Claude transcript.

**Background work.** A session whose turn ended while an agent or a background shell still
runs is not ready. VCX lists those tasks in its record as Claude Code reports them: each
agent with its type, its task and its latest step, each shell with the time it went out. The
tile shows the agents on an orange line and counts the wait from the oldest shell.

**A desktop of its own.** A session Fleet starts gets one, which is the point of starting it
from the panel: you write the sentence, and the session opens in front of you with nothing else
on screen.
macOS has no public API for creating a Space (the private one costs a partly disabled SIP), so
this is native fullscreen, which creates a desktop and switches to it, and disposes of it when
the window closes, so nothing is left behind.

Two things make that harder than it sounds, and both were silent failures rather than errors.
The window to enlarge cannot be found by asking which one has focus: if any terminal window is
already fullscreen (which is what the *previous* Fleet-started session leaves behind), that one
holds the focus, and the new session ends up sharing its desktop or getting none. So the windows
are listed before the launch and the new one is found by elimination. And the terminal cannot be
looked up by bundle identifier alone: two copies of the same terminal run more often than you
would think, they are separate processes with separate windows, and the one `NSWorkspace` lists
first owned no windows at all here while four sat in the other. Every instance is checked.

Raising the app is not the same as taking you to the window. If the terminal sits on another
desktop (or on a second display running its own Spaces, which is where this turned up),
`activate` makes it frontmost and leaves you exactly where you were, so the click looks like it
did nothing. `AXRaise` on the window is the gesture macOS honours by switching to the desktop
the window is on, so that runs after activation, once the app is frontmost and its focused
window is the one holding the tab. It needs the Accessibility grant; without it a click still
raises the app and selects the tab, it just can't cross a desktop.

The host app is found by walking the process's parent chain until something owns a GUI app. That
walk reads the process table through `sysctl(KERN_PROC_ALL)` rather than `proc_pidinfo`,
because a terminal session's ancestry runs `claude → shell → login → Terminal` and `login` is
setuid root: `proc_pidinfo` returns nothing for it to an unprivileged caller, which stopped the
walk one step short of the terminal every time. If you run two instances of the same terminal
application, AppleScript can only address one of them, so sessions in the other get the app
raised without the tab being selected.

## Checking it works

```bash
fleet --scan
```

Prints every session it can see, with the VCX record it came from and its state:

```
2 session(s):

  [READY    ] portfolio  pid=40776  tty=  cpu=0.0%
      path:  ~/self/portfolio
      topic: smoother project effects
      file:  40776.json

  [WORKING  ] fleet  pid=40776  tty=  cpu=0.0%
      path:  ~/self/my-apps/fleet
      topic: idle activity monitor
      file:  40776.json
```

## Blocks from other programs

Any program can put a block on the panel without touching Fleet: it writes
`~/.local/state/fleet/blocks/<name>.json`, and the block shows in the right column, folded to its
title until the pointer is on it (S14 and MESSAGES stay open, on their first five items, five
words each; ⌘ shows them all). Whatever gathers the data runs on its own schedule, and if it
dies the block keeps its last state.

```json
{
  "title": "Deploys",
  "tint": "#2E7D6B",
  "layout": "rows",
  "groups": [
    { "title": "Today", "items": [ { "text": "api", "detail": "09:12", "help": "green" } ] }
  ]
}
```

`layout` is `rows` (one line per item, `detail` at the right), `board` (a card per item, washed
in the item's `tint`) or `faces` (three to a line, a
round `image` over the `text`; `image` is a path relative to the blocks folder, and a 14pt
icon before the line in `rows`). `help` shows
under the pointer. An item's `tint` (`#RRGGBB`) is a dot before it in `rows`; its `open`
(`{"cwd": …, "prompt": …}`) makes a click start a Vibe Code X session there, the prompt as its
first message. A top-level `notify` (`[{"id", "title", "body"}]`) is posted as a banner, each id
once; those already in the folder when Fleet starts are not.

Two such programs ship with Fleet (`blocks/`, installed by `install.sh` with their agents):
`fleet.messages` writes MESSAGES every minute from Beeper's local index (the three unread chats
heard from last, each after its app's icon from `blocks/icons/`, and a banner for what came in), `fleet.s14` writes S14 every 15 minutes from the
recon site's digest of the MO mailbox (to answer, maybe missed, waiting on them, settled). A group with no items is drawn only while ⌘ is held over the block, a block
with none is not drawn, and a file that does not parse is logged to `/tmp/fleet.log`. Blocks are
ordered by file name.

With ⌘ held over a block, an item follows the pointer from a press and moves to the end of the
group it is let go over, and ⌘⌫ removes the item under the pointer. Fleet then writes the file
itself, keeping every key it does not know.

## Options

`fleet` with no arguments toggles the panel. Anything else is passed to the binary:

| Flag | Effect |
|------|--------|
| `--scan` | print detected sessions and exit |
| `--idle <seconds>` | override the idle threshold (default 45) |
| `--show` | toggle the panel immediately, ignoring the idle timer |
| `--demo` | same as `--show` |
| `--focus <pid>` | run just the tab-raising path for one session and report what happened |
| `--route "<sentence>"` | run one sentence through the classifier and print where it would go |
| `--render <path.png>` | draw the panel offscreen to a PNG; the mail and the todos are the ones the app last read, kept in `~/.claude/fleet/hub`; a render never reads Firestore itself |
| `--render-demo <dir>` | draw the GIF above as frames and `list.txt`, with `--fake 3,2,1,1/2,1 --live`; `docs/make-demo.sh` runs it and makes the GIF |
| `--fake <n>` | draw a fleet of n invented sessions, with `--render` or `--demo`, to see the grid at a size you don't have running, or `--fake 4,2,1`, one count per directory, to see it with groups; with `--render` the side columns are invented too, so the picture holds nothing of yours |
| `--start <dir> ["<prompt>"]` | open a session the way the panel does (new window, own desktop) without the classifier |
| `--install-hooks` | let Claude Code report each session's state to Fleet (edits `~/.claude/settings.json`, backing it up first) |
| `--uninstall-hooks` | take those hooks back out |
| `--windows [bundle-id]` | list a terminal's windows on this desktop and whether each has it to itself |

Other tunables (poll cadences, the idle threshold) are all in
`Sources/Fleet/Models.swift`, deliberately in one place so the battery profile is
auditable at a glance.

## Also starting it when Claude Code launches

The LaunchAgent already keeps it running from login onward, which covers this. If you'd rather
it also self-heal whenever you start a session, add a `SessionStart` hook to
`~/.claude/settings.json`:

```json
{
  "hooks": {
    "SessionStart": [
      {
        "hooks": [
          {
            "type": "command",
            "command": "launchctl kickstart gui/$UID/app.fleet"
          }
        ]
      }
    ]
  }
}
```

`kickstart` starts the agent if it's stopped and does nothing if it's already up. Don't use
`open` here: opening the bundle is the manual "show me the panel" gesture, so a hook that ran
it would put the panel on screen every time you started a session.

## License

MIT
