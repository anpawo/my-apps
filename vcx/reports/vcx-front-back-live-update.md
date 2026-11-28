# VCX Rust: keeping the windows on screen through every update

Deep debate, 28/11/2026. Question from Marius: an upgrade at 16:09 blanked every VCX window at once; how does the
front/back split work, and how can back updates never restart the front, front updates be instant, and an
unchanged front never close its windows. Notes and every round: `research_notes/vcx-front-back-live-update/`.

## Answer

- **What happened.** At 16:09 another session ran `build-rust.sh --install` (all parts). Its output read
  `app: replaced` and `updating app 8065`; `control.sock` was re-created at 16:09:49. The app got SIGUSR1 and
  `execve`d itself (`relaunch.rs:44-75`, `app.rs:1065-1093`). An exec destroys every NSWindow and WKWebView; the new
  image reopens each window white, then the bare page with its composer, then the transcript once the worker attach
  and the page's `ready` both arrive (`app.rs:377-404`, `543-555`). That is the screenshot; the same install also
  reloaded every page (`pane.rs:349`), which shows the same composer-only view, so the picture alone cannot tell
  the two apart.
- **Why the app counted as changed although "the front" did not.** Every page file is compiled into `vcx-rust`
  (`vcx-shell/src/template.rs:31-48`, `include_bytes!`), so any CSS or JS edit changes the app binary and
  `same_code` (`build-rust.sh:124-133`) reports it, rightly, as different. By the paths they touch, 16 of the 41
  commits under `rust/` on 28/11 reach the app binary only that way and 36 of 41 at most change it in total (an upper
  bound: bytes per commit were not compared). Shared crates (`vcx-config` in e27d2a2) also
  re-link it.
- **What already works.** A worker update keeps the window: the worker execs keeping its socket and agents
  (`vcx-worker/src/swap.rs:53-71`), the front reconnects (`vcx-shell/src/session.rs:200-219`). But each reconnect
  sends `full`, which recreates every row with a fade from opacity 0, 240 ms (120 ms under Reduce Motion)
  (`app.js:383-387`, `style.css:47-48`, `style.css:307`): the whole transcript fades in again (read in code, not
  filmed). A CSS-only page change is live (`vcx.restyle`, `pane.rs:332-336`); any
  other page change reloads the document (`pane.rs:349-360`), empty transcript until `full`, scroll sent to the end
  (`app.js:44`, `app.rs:779` ignores `Note::Reloading`).

## Changes, ranked by blanking removed for least risk (agreed by both successful legs)

| Rank | Change | Where | Removes | Risk |
|---|---|---|---|---|
| 1 | Page out of the binary (packaged fallback in `Contents/Resources/template/`, a tiny embedded error page); `background.py` out of `app_changed` (the CLI and the worker run it, never the app process); Info.plist kept for the next launch | `template.rs:31-48`, `chart.rs:20`, `build-rust.sh:162-164`, `test_install_parts.py:199` | Every app exec from a page-only commit (16 of 41 on 28/11 by path) | Low |
| 2 | Match rows by ID on `full` in the page; skipping an equal redraw is optional (`Replica::detach` drops the old state, `replica.rs:72-75`) | `app.js:383-387`, `session.rs:211-219`, `replica.rs` | The whole-transcript flash on every worker swap | Low to medium |
| 3 | Never exec the app while a window is visible or one switch away: apply when the screen is locked, the display asleep, every window minimized, or on "Update now"; an "Update ready" chip meanwhile; installs coalesce (Codex dissents: next launch or no window only) | Tasks tick `app.rs:613-622`, `update.rs` | The visible blank of every remaining native exec | Low (fixes wait) |
| 4 | Double-buffered web view per window for page reloads: a second child view, unhidden, under the live one, promoted after a real paint, carrying scroll, draft, selection and focus; snapshot overlay as fallback | `pane.rs:349-360`, `418-450` | The blank and lost scroll of every page reload | Medium (keyboard routing, memory: stagger) |
| 5 | Side-by-side handoff for native updates (spawn, not exec): an attach steals the lease (`server.rs:396-401`), so either the new image attaches window by window while the old one ignores `leaseLost` and keeps its last picture, or the old one hands its replica state in the ticket and the new one attaches at the swap; the new window goes above the old at alpha 0 (a covered window does not paint); the old process keeps control until all are ready; rollback as Swift (`main.swift:337-355`) | `relaunch.rs`, `app.rs` restore/save, `placement.rs`, `desktops.rs` | Makes app updates instant instead of deferred | Medium to high (focus, Spaces, two Dock icons, lease transfer) |
| 6 | Pick up the first installed page folder live (watch its parent) instead of restarting | `pane.rs:104`, `settings.rs:31`, `build-rust.sh:140,203` | The one restart per machine on first page install | Low |

With 1 to 3, the 16:09 install would have reloaded pages in place, flashed nothing on the worker swaps, and waited
to restart the app until no window was visible. 4 and 5 make page and app updates instant.

## Disputed points

| Point | Claude (Opus 5.5) | Codex (gpt-6.2-sol) | Outcome | Decided by |
|---|---|---|---|---|
| D1 When to apply a native update | Only while no window can be seen (locked, display asleep, all occluded or minimized), or "Update now" | Round 1: only when no window exists or at next launch; round 2 kept it, noting `on_screen` is an occlusion test that can miss live windows | Still disputed. Claude: the app ran 25 h with windows open, so "no window" never fires | E3 in claude-2 (pid 8065 up since 27/11 15:08) vs `app.rs:181` |
| D2 Long-lived window host | Rejected: the code it would keep (`session.rs`, `pane.rs`, `view.rs`, `link.rs`) changed several times on 28/11 | Round 1 rank 3; round 2 moved it last, after an overlap prototype | Converged on overlap first; host only if native logic must update live | `main.swift:302-395`, git log |
| D3 Page reload: two views or snapshot first | Round 2 changed to two views first, with evidence | Two views first, snapshot as fallback | Agreed | WebKit `PageClientImplMac.mm:211-234` (an unhidden view covered by a sibling counts as visible) |
| D4 Signal workers before the app | Withdrawn: the app waits for its 2 s tick anyway | Ordering incidental, a bare `hello` proves nothing | Dropped | `tasks.rs:12`, `ps(1)` |
| D5 Page reload loses scroll | Found | Confirmed round 2 | Agreed | `app.js:44`, `app.rs:779` |
| D6 Windows reopened on one desktop | Withdrawn: all 11 saved windows are on desktop 0 | Ordering confirmed, attribution unverified | Unproven either way | `windows.json`, `app.rs:397` |
| D7 Worker reconnect redraw | Adopted row-ID matching (every `full` fades all rows in 240 ms) | Equality first, then reconcile changed rows | Agreed | `app.js:383-387`, `style.css:47-48` |
| D8 `background.py` and Info.plist triggers | Drop `background.py`, Info.plist at next launch | Same, plus versioned resources and a regression check | Agreed | `commands.rs:114`, `provider.rs:118` |
| D9 First page install restart | Watch the parent | Same, keep explicit user templates on their own watcher | Agreed | `settings.rs:31`, `pane.rs:104` |

## Roster

| Provider / model | Result |
|---|---|
| Claude Opus 5.5 (native subagent) | rounds 1 and 2 |
| Codex gpt-6.2-sol | rounds 1 and 2 |
| agy gemini-3.8-flash-high | failed: 429 quota, resets in 119 h |
| Gemini, Grok, Muse, Meta AI (web) | not run: the question is about local code they cannot read |
| Qwen (PC) | not run: cannot read the repository |

Two independent providers answered. Proposals only: nothing here is implemented or measured yet.

## Sign-off (round 3)

- Claude: AGREE on all but two. Commit count corrected to 36 of 41 at most (applied). Rank 5 lease wording corrected
  (applied). Conceded Codex's point that a window covered by another app is one switch away (rank 3 narrowed).
- Codex: AGREE on ranks 2, 4, 5, 6 and D1 to D5, D7 to D9. DISAGREE, applied: the screenshot cannot tell the relaunch
  from the page reload; commit counts are path-based, not byte-compared; the fade is 120 ms under Reduce Motion and was
  read, not filmed; the worker also runs `background.py`; D6 unproven. DISAGREE, standing: rank 3 should wait for the
  next launch or zero windows, since minimized windows still hold live state.

## Outcome, 28/11/2026 (2914289)

Ranks 1 to 3 implemented, as Marius asked:

- Rank 1: the page ships in `Contents/Resources/template` and is read at run time (`template.rs`, `chart.rs`); only a
  changed `vcx-rust` signals the app (`build-rust.sh`). Observed: after a `chrome.css` edit cargo does not rebuild
  `vcx-rust` and the release binary is byte-identical; `test_install_parts.py` 6 of 6, including a new case where an
  app install changing only `background.py` and a page file replaces them and restarts nothing.
- Rank 2: a `full` keeps the row nodes already drawn (`app.js`). Observed: the new windowless case
  `keeps_the_drawn_rows_when_a_reconnect_sends_the_whole_session_again` fails without the change (row node replaced,
  fade replayed) and passes with it; transcript 31 of 31.
- Rank 3: SIGUSR1 marks the update ready; the exec runs at the next 2 s tick where every window is minimized, the screen
  locked or the display asleep (`relaunch::out_of_sight`), with an "installed, applies once VCX is out of sight" chip
  meanwhile; windowless runs exec at once. Not exercised on screen: the trigger conditions are read from code, not
  observed. `vcx-app` tests: 39 passed, 2 failed, the same 2 that fail at HEAD without the change.
- Transition: the running app predates this change, so the next install of the app part still restarts every window
  once, at once (the old image has no deferral).
- Not done: ranks 4 (second web view for page reloads) and 5 (side-by-side handoff); a JS page change still reloads
  each page with a short blank and loses the scroll position.

## Outcome, 28/11/2026 (a21a930)

Marius asked that each window take an update on its own once its agent has answered and waits for him. Done for page
edits: a page edit waits staged in the template store (the page on screen keeps its own files) and each window loads it
at the first 2 s tick where its turn is over, no permission waits and it is not the key window, its scroll anchor read
first and restored once drawn. Observed: the new windowless case `holds_a_page_edit_while_the_agent_works_and_keeps_the_page_on_screen`
fails without the hold and passes with it; `vcx-shell` unit 79. Correction: the `vcx-app` integration count given here (43 passed) was a run without `VCX_SWIFT_BINARY`, where most cases skip; run with the worker they read 42 passed, 2 failed, the same 2 that fail at HEAD. App binary updates still apply to
every window at once (rank 3's deferral); per-window app updates need rank 5's two-process handoff.

## Outcome, 28/11/2026 (de9cd05)

Rank 5, as Marius asked: app binary updates now reach each window on its own, once its agent has answered. SIGUSR1
spawns the new build beside the running one (sharing its single-instance lock) instead of exec'ing it. The old app hands
over one window at a time when its turn is over, no question or draft is pending, no queued message or close waits on it,
it is not the key window and it is not hidden with the app. The new app opens it transparent, ignoring clicks, ordered
right under the old window's number; once drawn, scrolled back and on the same desktops (or after 10 s) it is ordered
under the old window again and made opaque, and the old window closes. A minimized window arrives minimized. The old
app quits once it holds no window; the new one then binds `control.sock`, writes `windows.json` and restores anything
left. Until then the old app forwards `open`, `quit` and requests it cannot answer to the new one, merges both reports,
and the task bar lists both apps' sessions. If the new build dies, the old app reopens what it handed over.

- Observed: the new windowless case `moves_each_window_to_the_new_build_once_its_agent_is_idle_and_quits_once_none_is_left`
  passes and fails when busy windows are allowed to move; the relaunch case now checks a new pid on the same session.
  With `VCX_SWIFT_BINARY`: `vcx-app` lib 85, integration 42 passed and 2 failed (the same 2 as at HEAD), cutover 4. A
  second full run beside other builds failed 4 more timing cases, which pass alone.
- Not observed: the on-screen part (cross-process `orderWindow:relativeTo:`, the alpha reveal, Spaces) runs only with
  windows, which the tests do not open; it is read from AppKit's documented behaviour, not filmed.
- Transition: the running app predates this, so the next install of the app part still uses rank 3's deferred exec once.
