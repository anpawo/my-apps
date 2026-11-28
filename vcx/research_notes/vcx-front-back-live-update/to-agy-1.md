# Brief: VCX Rust, keeping the windows on screen through every update

## The question (Marius, 28/11/2026)

"An upgrade restarted all the windows, the front and back need to be dissociated. How does it work? And if the front
never changes (the binary behind it), it should never close all the tabs or close them for a split second while the
binary is waiting. You have to find a way for updates on the front (to be instant without buggy displays) and for the
back to not fully restart the front."

His screenshot (macOS window overview, about 16:10 on 28/11): eleven "Vibe Code X" windows at once, every one blank
except the composer bar, as if each page were reloading or waiting for its transcript.

Answer three things, each grounded in the code (file:line):

1. How the frontend/backend split works today: processes, what each update path does (page, worker, app), what a
   window shows during each.
2. Why one update blanked every window at once. Name the path that ran and the reason it ran.
3. A design, concrete enough to implement in this codebase, for:
   a. a backend (worker) update never restarting or blanking the front;
   b. a front update being instant with no blank or half-drawn display (page assets and the app binary alike);
   c. a front whose binary did not change never closing or blanking its windows, even for a split second.
   Say what to change, where, and what risk each change carries (lost window state, focus, Spaces, scroll, drafts,
   WebKit processes, signing, a build that fails to start). Rank the changes by what removes most of the blanking for
   least risk.

## The code (repo root `/Users/mr/self/my-apps/vcx`, Rust workspace in `rust/`)

- `build-rust.sh` (install section from line 111): `--install [page] [worker] [app]`. Page = the `rust/template`
  folder copied outside the bundle; worker = `Contents/MacOS/vcx-worker`; app = `Contents/MacOS/vcx-rust` plus
  Info.plist and background.py. A part is signalled only if it changed: worker changed by `same_signature`
  (CDHash/Authority/Identifier), app changed by `same_code` (bytes with the signature removed) or Info.plist or
  background.py differing. Lines ~196-206: SIGUSR1 to each running worker of the bundle when the worker changed, and
  to the running app when the app changed or the page folder was created.
- `rust/crates/vcx-app/src/relaunch.rs`: SIGUSR1 handler; `exec` runs `--version` on the new image (preflight) then
  `execve`s it, handing the state lock through `VCX_RUST_APP_LOCK_FD`.
- `rust/crates/vcx-app/src/app.rs` ~1065-1100: `relaunch()` reads each page's scroll anchor, `save_now()` writes
  `windows.json` (session id, worker socket, cwd, frame, record, desktop, scroll), then execs. The new image reopens
  every window from `windows.json` and reattaches to the live workers by their sockets
  (`~/.local/state/vcx-rust/runtime/*.sock`).
- `rust/crates/vcx-shell/src/pane.rs` ~320-380: a template edit that is CSS only calls `vcx.restyle` (live); any other
  page change calls `reload()`: `PageGone`, `load_url(HOME)`, then the session sends the whole state once the page is
  ready (`vcx-shell/src/session.rs` `PageGone`, `full`, test `opens_a_reloaded_page_again_once_it_holds_the_whole_state`).
- `rust/crates/vcx-shell/src/template.rs` ~149: `TemplateStore::reload` and `Change::{None, Styles, Page}`.
- `rust/crates/vcx-worker/src/swap.rs`, `lib.rs` line 4: the worker replaces itself on SIGUSR1 keeping sessions and
  agents; the front keeps its connection or reconnects (`vcx-shell/src/session.rs` reconnect tests).
- `auto-update.sh` (Swift app) and `install-native.py`: the Swift app's updater, for comparison (Swift
  `replaceFrontend`, `preflight`).
- `rust/PROGRESS.md`: the "Rust app" lines describe the update design as built.

## Facts read live on this Mac (28/11/2026 16:12 CET)

- Running frontend: one `vcx-rust` process, pid started Fri 27/11 15:08 (exec keeps the start time), path
  `~/apps/VCX Rust.app` (`~/Applications` is a symlink to `~/apps`). Twelve `vcx-worker` processes, start times
  from 28/11 00:08 to 16:11.
- Installed `Contents/MacOS/vcx-rust` and `vcx-worker` both have mtime 28/11 16:09: both were replaced at 16:09.
- Recent commits that touched the app crate: e27d2a2 (Settings split into side-bar panels), 01783ae (thoughts out of
  the chat). Nine sessions work in this tree at once and install often, so the app binary changes several times a day.
- `windows.json` holds 12 windows, each with its worker socket.

## Rules

- Read the code before claiming; cite file:line for every claim about current behaviour. Mark anything you did not
  read as an assumption.
- A proposal names the mechanism (e.g. keeping the NSWindow and WKWebView alive across a binary swap is impossible in
  one process image; a separate long-lived window host process, a page swapped in place with a hidden second web view,
  a snapshot image shown over the window until the new page has drawn, deferring an app exec until no window is on
  screen or the user is idle, etc.) and its cost. External claims (WebKit, AppKit, tao/wry behaviour) carry a source URL
  and the date read.
- Do not edit anything in the repository.

Do not read any file in this folder or its parent other than the ones this message names (the other agents' answers
land here too). Answer in plain prose for another agent: no ⟶ lines, no Done line, no Next line.
