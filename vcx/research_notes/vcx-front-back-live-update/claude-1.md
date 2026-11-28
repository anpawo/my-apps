# claude-1: VCX Rust, keeping windows on screen through every update

Read-only investigation, 28/11/2026 16:10-16:20 CET. Paths are relative to `/Users/mr/self/my-apps/vcx` unless they start with `~`.
Line numbers are from the working tree as it stood at that time; other sessions have uncommitted edits in
`rust/crates/vcx-shell/src/session.rs` and other files.

## 1. How the split works today

### Processes

- **One frontend process**, `vcx-rust` (`Contents/MacOS/vcx-rust`). It owns every NSWindow (tao) and every WKWebView
  (wry, one per window: `pane.rs:418-450`, `WebViewBuilder::build(window)`), one replica per session
  (`vcx-shell/src/session.rs:83-112`, a thread per session), the menus, the control socket (`app.rs:274`), Fleet
  presence, Spaces bookkeeping, and an exclusive `flock` on the state folder (`app.rs:336-352`). PROGRESS.md line 56
  measured 13 windows at 42 MB for the app plus 684 MB in 13 WebContent processes, so there is one WebContent
  process per window. Live at 16:13 there were 18 WebContent processes system-wide (that count includes other apps).
- **One `vcx-worker` per session.** Each runs on its own socket under `~/.local/state/vcx-rust/runtime/*.sock` and is
  started by the app (`app.rs:508-518`). Its agents are its children. A frontend attaches and gets a lease, and an
  attach from another peer steals the lease and sends `session/leaseLost` to the previous one
  (`vcx-worker/src/server.rs:396-401`).
- **The page**, the `rust/template` folder. It is installed outside the bundle at
  `~/Library/Application Support/VCX Rust/page` (`build-rust.sh:22`) and used when settings.json names no template
  (`settings.rs:32-33`). Each pane reads the whole folder into its own in-memory `Store` (`template.rs:134-142`) and
  serves it over `vcx://template/` with `no-store` (`template.rs:176-191`). Each pane also runs its own recursive
  watcher on the folder (`pane.rs:111-118`, `template.rs:224-236`, with a 120 ms settle at `template.rs:25`).
- **The same template is also compiled into the app binary.** `template.rs:31-48` lists every page file under
  `include_bytes!("../../../template/…")`, and `chart::BUILT_IN` adds more. This matters for question 2.

### The three update paths (`build-rust.sh --install [page] [worker] [app]`; no part named means all three, `build-rust.sh:39`)

| Path | Trigger | What runs | What a window shows |
|---|---|---|---|
| page | `diff -rq` differs, then `ditto` (`build-rust.sh:135-149`) | Every pane's watcher fires. `Store::reload` returns `Styles` (only `.css` files changed) or `Page` (`template.rs:92-100`). `Styles` calls `vcx.restyle(n)`, which swaps the `<link>` hrefs in place (`pane.rs:332-336`, `app.js:629-636`). `Page` calls `Pane::reload` (`pane.rs:349-360`): `PageGone` to the session, then `load_url(HOME)`. | For `Styles`, no blank. For `Page`, a new document: the static `index.html` (`index.html:16-39`: empty `#rows`, the status line "Starting", the composer) until the page posts `ready` (`app.js:868`). The session then sends `full` (`session.rs:148-151`, `248-256`), and `app.js:590-596` draws all rows. The transcript is empty between the first paint of the new document and that `full`. Scroll is not carried: the new page starts with `atEnd = true` (`app.js:44`), and the app ignores `Note::Reloading` (`app.rs:779`), so a reader scrolled up is sent to the end. All windows do this at once, each with its own watcher. |
| worker | `same_signature` differs (CDHash/Authority/Identifier, `build-rust.sh:117-122`, `161`) | SIGUSR1 to each running worker of the bundle (`build-rust.sh:201-202`). The worker freezes, asks the new image `--adopt-check`, announces `Swapping`, and execs, keeping its socket, lock and agents (`swap.rs:53-71`). | The window stays up. The session shows link state "reconnecting", "The session runtime is moving to a new build…" (`session.rs:16`, `201`). On `Disconnected` it reconnects (`session.rs:202-206`, with retries every 200 ms up to 50 times in `link.rs:12-13`). On attach it sends `full` (`session.rs:211-219`). The page keeps its old rows until `full`. `full` clears and redraws in one synchronous JS task (`app.js:590-596`), so nothing blank is painted. This path already meets 3a on its own. |
| app | `same_code` differs (bytes with signatures removed), or Info.plist or background.py differ (`build-rust.sh:124-133`, `162-164`); also a first page install (`build-rust.sh:140`, `203`) | SIGUSR1 to `vcx-rust` (`build-rust.sh:203-204`). The handler sets a flag (`relaunch.rs:27-40`), which the 2 s Tasks tick reads (`tasks.rs:12`, `app.rs:613-622`). `relaunch()` reads each page's scroll anchor (≤ 500 ms, `app.rs:48`, `1067-1078`), `save_now()` writes `windows.json` (`app.rs:1095-1108`), the preflight runs `--version` on the new image (≤ 10 s, `relaunch.rs:77-93`), and then `execve` hands over the lock fd (`relaunch.rs:44-75`). | Every window disappears at the `execve`. The new image's `restore()` (`app.rs:377-404`) opens each window. `open_window` builds it hidden and then calls `placement::show` (`app.rs:543-545`) before the web view even exists (`app.rs:555`). So a white window comes first, then the static page with its composer, then the transcript once both the worker attach and the page's `ready` are in. Restored windows are first stacked with `orderFront` on the current Space (`placement.rs:80-87`, `app.rs:399-402`) and only then moved back to their saved desktops asynchronously (`app.rs:424-430`, `desktops.rs:41-51`). This is the only path that destroys windows. |

The Swift app did the app path differently. `Sources/VCX/main.swift:302-359` (`replaceFrontend`) launches a *second
instance* (`createsNewApplicationInstance = true`, `main.swift:330`) with a restore ticket. It waits for that instance
to write `<ticket>.ready.json` (`main.swift:361-395`) and only then quits, so the old windows stay on screen until the
new ones are attached. If anything fails, it kills the replacement and keeps its own windows
(`main.swift:337-355`). The Rust port swapped that overlap for an in-place `execve` (`relaunch.rs:1-3` names it
"Swift `replaceFrontend`"). That is exactly where the gap opens.

## 2. Why one update blanked every window at once

**The path that ran: a full `build-rust.sh --install` (all three parts) at 16:09, whose app part changed. The app was
sent SIGUSR1 and exec'd, and every window was destroyed and reopened.**

Evidence, read live:

- A session in `~/.claude/projects` ran `build-rust.sh --install` with no part named at 15:09:01Z (16:09:01 CET).
  Its tool result, at 15:09:49Z, reads `page: installed`, `worker: replaced`, `app: replaced`,
  `3 files replaced`, `updating app 8065`, and `updating worker` for ten pids. The ten pids are 31385, 49583, 54675,
  69309, 71780, 74927, 75666, 85017, 88809 and 97996.
- `pid 8065` is the running `vcx-rust` (lstart Fri 27/11 15:08:41; exec keeps it).
- `~/.local/state/vcx-rust/control.sock` has mtime 28/11 16:09:49. The control socket is bound at app start
  (`app.rs:274`), so the image restarted at 16:09:49. `app.lock` still has mtime 27/11 15:08:41, which means the lock
  was inherited and not re-created.
- The installed `vcx-rust`, `vcx-worker` and `_CodeSignature/CodeResources` have mtime 16:09:48. The page folder's
  directory mtime is also 16:09:48: `ditto` ran because the page differed.

**The reason it ran: the default install names every part, and the app binary really did change bytes.** There are
two causes, and the commits of that hour hit both:

1. **Template files are compiled into `vcx-rust`** (`template.rs:31-48`, `include_bytes!`). Any edit to
   `rust/template/*.{js,css,html}` therefore changes the app binary, and `same_code` correctly reports it as
   different. A page-only change shipped through a full `--install` (or `--install app`) execs the app, even though
   the installed page folder, not the built-in copy, is what the windows display. Of the five commits between 16:01
   and 16:09, three touch the app only through the template. 0637cdd and c00ea3e change only `template/chrome.*`.
   01783ae changes `template/*` and worker files.
2. **Crates shared with the worker.** `vcx-app` depends on `vcx-config`, `vcx-agents`, `vcx-model` and `vcx-proto`
   (its `Cargo.toml`). e27d2a2 (16:08:43, the commit right before the install) changed
   `vcx-config/src/settings.rs`, which the app links, together with `template/chrome.*` and worker files. af9b18b
   changed `vcx-app` itself. So this install would have exec'd the app even without cause 1.

Three disruptions overlapped in that one second. The page install comes first (`build-rust.sh:136-149`): within
~120 ms every pane's watcher sees `chrome.js` changed and starts a `Page` reload, which blanks transcripts already in
the old image. The signal loop (`build-rust.sh:200-206`) walks `ps` in pid order, so the app (8065, the lowest pid)
got SIGUSR1 before the ten workers. All ten workers then started their swaps while the app was waiting for its next
tick, its anchors and its preflight. The scroll anchors were therefore read from pages that might have been
mid-reload, which risks a stale scroll. After the exec, the new image reopened twelve windows. Each window was shown
white at once (`app.rs:543-545`), all of them stacked on the current Space (`placement.rs:80-87`), each loading the
page in a fresh WebContent process and attaching to a worker that might itself still be adopting. Until both the
attach and the page's `ready` came in, each window showed exactly what the screenshot shows: the composer bar and an
empty transcript.

Two points are assumptions, not read:

- That the overview showed all eleven windows on one desktop because of the `orderFront` before `put_back`. This
  fits the code, but I have not seen the screenshot.
- Whether WebKit kept the old document's pixels until the new one's first paint during the old image's page reload.
  The exec made that moot anyway.

Commit 49a0812 (16:13:44, "sends the SESSIONS list again to a page that reloads after a page install") shows another
session is already patching side effects of the reload path. It does not address the blanking.

## 3. Design

The principle: **a window on screen is only ever replaced by something that has already drawn the full state.**
That gives three mechanisms, one per layer.

### 3a. A worker update never restarts or blanks the front

The worker path already keeps windows (above). What broke 3a at 16:09 was the coupling with the app part. The
changes:

- **W1. Decouple the signals in `build-rust.sh:196-206`.** Signal the workers first. Wait until each worker's socket
  answers its hello again, or a 10 s cap passes. Only then signal the app, and only if it changed. Risk: low, and it
  only adds a few seconds to an install. It avoids reopening windows onto workers that are mid-adopt.
- **W2. Skip the redundant `full` after a reconnect** (`session.rs:211-219`). If the replica held revision R before
  `Connecting`, and the new attachment has the same revision and an equal state, send nothing (or `view::patch` of
  the difference), instead of `full`, which rebuilds every row node. Risk: low to medium. A wrong equality check
  could leave a stale row, so compare the revision plus a hash of the snapshot and fall back to `full` on any doubt.
  This removes a redraw, not a blank. It matters for scroll and for selection inside the transcript.
- **W3. Keep shared crates from moving the app binary by accident.** `same_code` is the truth, but it cannot say
  *why* the app changed. Make `build-rust.sh` print which workspace crates were rebuilt for `vcx-rust` (cargo's JSON
  `compiler-artifact` messages with `fresh: false`), so that a "worker-only" commit that also re-links the app is
  visible. Risk: none, it is diagnostic. Assumption, unmeasured: an edit to a `vcx-config` function the app does not
  call may still leave `vcx-rust` byte-identical after dead-stripping. PROGRESS.md line 87 shows rebuilds are
  byte-for-byte when sources are unchanged.

### 3b. A front update is instant with no blank or half-drawn display

**Page assets (the `Page` branch of `pane.rs:337-341`).** There are two options, in order of preference:

- **P1. A double-buffered web view per window.** On `Change::Page`, build a second wry web view in the same window
  with `WebViewBuilder::build_as_child` (wry 0.58.1, `lib.rs:1580`), using the same custom protocol, IPC and
  drag-drop handlers and a bounds equal to the content view. Keep it behind the live one, or invisible
  (`set_visible`, `lib.rs:2327`). Then:
  1. Read the live page's `scroll::READ` (`scroll.rs:10-20`, which already carries the details toggle and composer
     selection), plus the composer's current text.
  2. Point the session's output at the new page. `PageGone` and `PageReady` already reset and resend `full`
     (`session.rs:148-156`).
  3. Wait for `Rendered(serial)` of that `full`, and for `scroll::restore` to answer `true` (the existing loop at
     `app.rs:702-711`).
  4. Swap: show the new view, make it first responder, drop the old one.

  The old page stays live and typeable until the swap. Cost: about 150-250 lines in `pane.rs` (two `WebView`
  fields, an output gate on the session) and a second WebContent process per window for the swap's duration
  (~50 MB each, after PROGRESS.md's 684 MB / 13).

  Risks:
  - **Focus and keystrokes.** The first responder has to move to the new web view, and keys typed in the last
    milliseconds must be carried over with the composer text.
  - **Popover, find bar and other transient UI are lost.** They are page-local, so this is acceptable; say it in a
    notice.
  - **Memory spike** when all windows swap at once. Stagger them to 2-3 at a time, the visible windows first.
  - **Untested assumption:** whether WebKit lays out and paints a web view that is hidden or occluded. wry's
    `BackgroundThrottlingPolicy::Disabled` sets `inactiveSchedulingPolicy = none` (wry `wkwebview/mod.rs:515-535`).
    Apple's page says that policy covers "a web view that's not in a window" (macOS 14+). A hidden child in a
    visible window is a different case. So keep the new view at the same frame, *below* the old one, and opaque,
    rather than hidden, and verify with a windowless test that `Rendered` arrives while it is covered.
- **P2 (cheaper stopgap). A snapshot overlay.** Before `load_url`, take
  `WKWebView takeSnapshotWithConfiguration:completionHandler:` (macOS 10.13+). It needs no Screen Recording grant,
  unlike a window capture. Put the image in an `NSImageView` over the web view and remove it on `Rendered` of the
  first `full` after the scroll restore. Also carry the scroll anchor across reloads, which today are not carried at
  all. Cost: ~60 lines using objc2 on `WebViewExtMacOS::webview()`. Risks:
  - The picture is frozen for the reload time: a streaming turn pauses visibly for ~0.3-1 s, an estimate I have not
    measured.
  - Keystrokes during the overlay land in a document that may not have loaded `composer.js` yet. Block them: the
    overlay view swallows key and mouse events.
  - The snapshot is asynchronous. If it arrives after navigation has started, it shows the new blank page. So
    navigate only in the snapshot's completion handler.
- **P3, either way.** Make page edits *not* reload when they need not. `Change::Styles` is already live. A JS-only
  change still needs a new document, since an in-place module swap is not safe with this code's closures.

**App binary.** This is the big one: an `execve` cannot keep windows (the process image owns the NSWindows and the
WindowServer connection), so the only way to keep pixels on screen is an *overlap handoff* between two processes, as
Swift does:

- **A1. Spawn and hand over instead of exec, gating each window on "drawn".** In `relaunch.rs`, replace `execve` with
  `posix_spawn` of the new image plus `--take-over <ticket>`. Pass the lock fd as today
  (`LOCK_VARIABLE`/`inherited_lock`, `relaunch.rs:19`, `95-111`), which works the same through spawn because both
  processes hold one open file description. Also pass the control socket's listening fd, mirroring the worker's
  `listener` handover (`swap.rs:55-57`), so no control request is refused in between.
  - **The old image** writes the ticket. It holds `windows.json`'s fields plus window number, Space index, the anchor,
    composer text and selection, the focused window, and `NSApp.isActive`. It then enters `handing_over`:
    - `save_now` becomes a no-op;
    - `Note::Closed(TAKEN)` from `leaseLost` is ignored instead of `drop_window` (`app.rs:717-719`), so each window
      keeps its last picture;
    - focus notifications and control requests are not acted on.
  - **The new image** opens each window with `with_visible(false)` at the saved frame, skipping `placement::show` and
    `placement::stack`, and attaches. That steals the lease (`server.rs:396-401`), so the old window freezes on its
    last frame, which is acceptable for well under a second. It then waits for `Rendered` of the first `full` and for
    `scroll::restore` to answer `true`. For each window that is ready:
    1. `orderFront` at alpha 0 with `ignoresMouseEvents`, so the window gets a window number. Today's `put_back`
       refuses number ≤ 0 (`desktops.rs:42`).
    2. Move it to the saved Space.
    3. Order it directly below the old window's number (`orderWindow:relativeTo:` with the old process's window
       number, which cross-process is an assumption to test) and set alpha 1.
    4. Tell the old image to order out that window. The old image's windows are gone one by one, each replaced by
       one already drawn.
  - **Activation:** if the old image was active, it calls `yieldActivationToApplication:` with the new instance
    (macOS 14+), and the new one calls `activate` and makes the saved front window key. Per Apple's docs, neither
    call alone activates.
  - **Failure:** the new image does not start, or a window is not drawn within a deadline (for example 8 s). The old
    image steals the leases back and stays, with today's "Automatic update paused" notice (`app.rs:1086-1092`).
    This is the same as Swift's catch at `main.swift:337-355`.

  Cost: medium to large. Roughly 300-500 lines across `relaunch.rs`, `app.rs` restore/open/save, `placement.rs` and
  `desktops.rs`, plus a test in `tests/app.rs` that relaunches windowless and asserts that no window ever reported a
  page without rows.

  Risks:
  - **Two Dock icons** for the overlap, since a second instance of the same bundle registers. Mitigate by starting
    the new image as `Accessory` and switching to `Regular` at the swap.
  - **Memory:** up to twice the WebContent processes (~700 MB) for a few seconds. Stagger the window opens.
  - **Fleet presence** changes pid (`app.rs:1110-1117`): the old image must unpublish at exit, and the new one
    publish.
  - **Spaces moves** are asynchronous: a window on another Space can be swapped later, since nobody sees it.
  - **Keystrokes** typed into the old window between its last draft checkpoint and the swap. Carry the composer text
    in the ticket and again at the per-window swap message.
  - **Signing:** a spawn of an image whose seal is being rewritten. The install renames each file
    (`build-rust.sh:177-184`) and the preflight already checks that the image starts. Keep the preflight.
  - **A build that fails to start** leaves the old image running, which is better than today. Today the preflight
    passes and then a crash after the exec loses every window until the next launch.
- **A2. Defer the switch while he is looking**, the cheap alternative or companion. When SIGUSR1 arrives, run the
  relaunch only when no VCX window is on screen (`on_screen`, `app.rs:181-187`), or the app is not frontmost and
  there has been no input for N s (`CGEventSourceSecondsSinceLastEventType`), or the screen is locked. Meanwhile show
  an "Update ready" chip, which already exists for builds (`update.rs`). Cost: ~40 lines in the Tasks tick
  (`app.rs:613-622`), with named constants. Risk: low. The blank still happens but unseen, and several installs
  coalesce into one relaunch. It is not "instant", so it is a stopgap until A1, and later the fallback when A1's
  deadline fails.

**Why not a separate long-lived window-host process?** That would be a host owning NSWindows and WKWebViews over IPC,
with the logic in a restartable process. Nearly all of `vcx-app` touches `tao::window::Window` directly: frames,
Spaces, ordering, menus, activation, the terminate delegate, `evaluate_script` per patch. The host would still need
A1 whenever wry, tao or the AppKit glue changes. It costs much more than A1 for the same visible result, so it is
worth considering only if A1 proves fragile.

### 3c. An unchanged front binary never closes or blanks its windows

- **C1. Take the template out of the app binary.** Move `BUILT_IN` (`template.rs:31-48`, and `chart::BUILT_IN`)
  from `include_bytes!` into `Contents/Resources/template/`, read at runtime as the fallback. It is sealed in the
  bundle, but `same_code` strips signatures, so a Resources change does not count as an app change. Keep a minimal
  embedded error page for a missing Resources folder.
  - Effect: a template-only commit no longer changes `vcx-rust`, so even a full `--install` only reloads pages.
    Three of the five commits of 16:01-16:09 would have caused no app exec.
  - Cost: ~30 lines plus the `build-rust.sh` copy step.
  - Risks: tests that rely on the built-in template must point at the resource folder. A Resources template out of
    step with the page folder is already handled by the contract check (`template.rs:77-90`).
- **C2. `build-rust.sh` decides "changed" on the code, as it does.** Make the app part's signal also require that a
  window would see a difference: `same_code` false, or Info.plist or background.py changed (today's rule). With C1,
  "front binary did not change" really means byte-identical once signatures are stripped, which the script already
  tests (`build-rust.sh:124-133`). Keep `--install page` free of cargo.
- **C3. The first page install** still restarts the app (`build-rust.sh:140`, `203`), because the folder is read
  only at launch. Instead, let the app watch for the page folder's creation, by watching its parent. The window
  would then switch through P1 or P2 like any page edit. Risk: low, and it happens once per machine.

## Ranking, most blanking removed for least risk

| Rank | Change | Removes | Cost | Risk |
|---|---|---|---|---|
| 1 | C1: template out of `vcx-rust` | Every app exec caused by page-only commits (3 of the 5 commits before 16:09) | Small | Low (fallback path, tests) |
| 2 | W1: workers before app, then wait | Reopens racing worker adopts; shorter blanks | Small | Low (slower install) |
| 3 | A2: defer the app switch until unseen or idle | The visible blank of every remaining app exec, and coalesces installs | Small | Low (not instant; stale UI until idle) |
| 4 | P2: snapshot overlay plus scroll carried on page reload | The visible blank of page reloads (all windows at once); lost scroll | Small to medium | Medium (frozen picture ~1 s, key input during overlay) |
| 5 | A1: overlap handoff, spawn not exec, swap each window once drawn | The blank of app updates, made instant, with a safe fallback | Medium to large | Medium to high (two Dock icons, memory, activation, Spaces, cross-process ordering untested) |
| 6 | P1: double-buffered web view, replacing P2 | The frozen picture and lost keystrokes of P2; page updates live to the swap | Medium | Medium (focus, memory, hidden-view rendering untested) |
| 7 | W2: no redundant `full` after a worker reconnect | A full DOM rebuild per worker swap (scroll and selection jitter) | Small | Low to medium |
| 8 | W3: print which crates re-linked the app | Diagnostic only: shows why "worker-only" commits touch the app | Small | None |

With 1 to 3 alone, the 16:09 event would have reloaded pages in place and deferred one app exec until he was away.
Steps 4 to 6 make both page and app updates instant without a blank.

## External sources (read 28/11/2026)

- Apple, `NSApplication.yieldActivation(to:)` and `yieldActivation(toApplicationWithBundleIdentifier:)`, macOS 14.0:
  "Calling this method doesn't deactivate the yielding app, nor does it activate the app you yield to."
  https://developer.apple.com/documentation/appkit/nsapplication/yieldactivation(to:) (read via its JSON at
  https://developer.apple.com/tutorials/data/documentation/appkit/nsapplication/yieldactivation(to:).json)
- Apple, `NSApplication.activate()`, macOS 14.0, cooperative activation:
  https://developer.apple.com/documentation/appkit/nsapplication/activate()
- Apple, `WKWebView.takeSnapshot(with:completionHandler:)`, macOS 10.13, "Generates a platform-native image from the
  web view's contents asynchronously.":
  https://developer.apple.com/documentation/webkit/wkwebview/takesnapshot(with:completionhandler:)
- Apple, `WKPreferences.inactiveSchedulingPolicy`, macOS 14.0, "how a web view that's not in a window handles
  tasks": https://developer.apple.com/documentation/webkit/wkpreferences/inactiveschedulingpolicy-swift.property
- wry 0.58.1 source in `~/.cargo/registry`: `build_as_child` (`src/lib.rs:1580`), `set_visible` (`src/lib.rs:2327`),
  and the background throttling mapped to `inactiveSchedulingPolicy` (`src/wkwebview/mod.rs:515-535`).

Not verified, treat as assumptions to test:

- Cross-process `orderWindow:relativeTo:` with another app's window number.
- Whether WebKit paints a hidden or occluded web view.
- Whether an alpha-0 window counts as visible for occlusion.
- Whether WebKit holds the previous document's pixels until the next one's first paint.
