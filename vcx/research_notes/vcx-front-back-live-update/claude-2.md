# claude-2: round 2, D1 to D9 checked against new evidence

Read-only, 28/11/2026 16:20-16:35 CET. "New" means read in this round. Repo paths are relative to
`/Users/mr/self/my-apps/vcx`. WebKit sources were fetched from `raw.githubusercontent.com/WebKit/WebKit/main` on
28/11/2026 at 16:22.

## New evidence that bears on several points

- **E1. The install that ran, in order.** The other session's tool result for its `build-rust.sh --install`
  (15:09:01Z call, 15:09:49Z result), extracted in its printed order, reads: `page: installed`, `worker: replaced`,
  `app: replaced`, `3 files replaced`, `updating app 8065`, then `updating worker` for ten pids. This settles what
  codex-1 left "unconfirmed": a full install with all three parts, and the app part really changed.
- **E2. How often the app binary changes.** Today (`git log --since 2026-11-28`) there are 41 commits under `rust/`:
  - 25 touch `rust/template`;
  - 20 touch the sources of a crate linked into `vcx-rust` (`vcx-app`, `vcx-shell/src`, `vcx-config`, `vcx-model`,
    `vcx-proto`, `vcx-agents`, `vcx-cli`) or `Cargo.lock`;
  - 16 touch the template and none of those, so they change `vcx-rust` only through `include_bytes!`.

  Files touched by the 20 native commits: `vcx-app/src/app.rs` 8, `vcx-shell/src/session.rs` 3,
  `vcx-model/src/view.rs` 3, `vcx-config/src/usage.rs` 3, `vcx-app/src/quota.rs` 3, `vcx-shell/src/summary.rs` 2,
  `vcx-shell/src/pane.rs` 2, `vcx-config/src/settings.rs` 2, `vcx-app/src/tasks.rs` 2, `vcx-app/src/requests.rs` 2,
  and one each for `link.rs`, `bridge.rs`, `check.rs`, `menus.rs`, `scroll.rs`, `fleet.rs` and others.
- **E3. The app runs for days with windows open.** `vcx-rust` pid 8065 started 27/11 15:08:41, and `windows.json`
  lists 11 windows now. The app has not been without windows for at least 25 h.
- **E4. When WebKit counts a view as visible.** WebKit `Source/WebKit/UIProcess/mac/PageClientImplMac.mm:211-234`,
  `PageClientImpl::isViewVisible`, returns false when:
  - the view has no window;
  - the view `isHiddenOrHasHiddenAncestor`;
  - the window is not `isVisible`;
  - occlusion detection is on and the window's `occlusionState` lacks `Visible`.

  Being covered by a *sibling view inside the same window* is not checked.
  https://raw.githubusercontent.com/WebKit/WebKit/main/Source/WebKit/UIProcess/mac/PageClientImplMac.mm (read
  28/11/2026).
- **E5. How wry places its views.** wry 0.58.1 `set_visible` is `setHidden(!visible)`
  (`src/wkwebview/mod.rs:1130-1133`). A top-level `build` replaces the window's content view with a
  `WryWebViewParent` holding the web view (`mod.rs:722-743`). `build_as_child` does `addSubview` on the handle's
  `ns_view` (`mod.rs:722-724`). tao 0.38's handle hands `self.ns_view()`, its own stored view
  (`tao-0.38.0/src/platform_impl/macos/window.rs:461-474`), which is no longer the content view once wry's `build` has
  run. That last link is an inference from the two sources; I did not run it.
- **E6. Every `full` rebuilds rows and replays their entry animation.** `app.js:591` clears the `rows` map on `full`.
  `draw` then creates every node anew with class `row enter` (`app.js:383-387`). `style.css:47-48` gives
  `.row.enter { animation: rise 240ms }` with `@keyframes rise { from { opacity: 0; … } }`, and nothing removes the
  class.
- **E7. A reconnect drops the replica's state.** `Replica::detach` sets `state = None` (`vcx-model/src/replica.rs:72-75`)
  and is called on `Connecting` and `Disconnected` (`vcx-shell/src/session.rs:161-166`, `202-206`).
- **E8. `background.py` never runs inside the app process.** `-p` and its kin are parsed by `vcx_cli`
  (`vcx-cli/src/parse.rs:15`, `106`) and run by a separate short-lived `vcx-rust` CLI process (`vcx-app/src/main.rs:27`).
  That process execs the script from `Contents/Resources/background.py` at each call
  (`vcx-cli/src/commands.rs:59`, `113-119`). The long-running app never reads it.
- **E9. All saved windows are on one desktop.** `windows.json` now: 11 entries, every one with `desktop: 0`.

## D1. Deferring the app exec: Codex "never while any window exists", Claude A2 "when unseen or idle"

**Partly verified for both, and both are refined.** E3 shows that "apply when no window remains, or at the next
ordinary launch" would have held every native change since 27/11 15:08 (20 native commits today alone, E2). That
contradicts his request that front updates be instant. As the *only* policy it is not acceptable. As a safety rule
it is right: no exec while a window may be seen.

My A2 trigger "not frontmost and no input for N s" is weak. He watches a streaming turn without typing, so idle
input does not mean unseen. Corrected A2: exec only when he cannot see a window, which means any of:

- the screen is locked;
- the display is asleep;
- every VCX window is minimized or reports an occlusion state without `Visible` (the existing `on_screen`,
  `app.rs:181-187`, uses that same AppKit state);
- he clicks an "Update now" chip.

Until then the chip says an update is ready. This is a stopgap until A1 and A1's fallback afterwards.

## D2. A long-lived window host plus a helper (Codex) against a side-by-side handoff (Claude A1)

**My rejection stands, on new evidence. My supporting claim was overstated, and A1 needed a correction.**

My round-1 line, "nearly all of vcx-app touches tao Window directly", is too strong. A grep for AppKit, tao or
web view calls finds about 145 matching lines in 10 of the 27 `vcx-app` files (app.rs 63, placement.rs 24, menus.rs
13, takeover.rs 12, requests.rs 11, terminate.rs 9, others under 7). Quota, login, progress, tasks, update, fleet,
metrics, worker and windows do not touch AppKit. A split is more feasible than I said.

The decisive point is what the host would hold. Codex's host keeps "NSWindows, WKWebViews, input routing and worker
leases", so the session replica and link stay in it. By E2, the native files that changed today include
`vcx-shell/src/session.rs` (3), `pane.rs` (2), `link.rs`, `bridge.rs`, `vcx-model/src/view.rs` (3), `menus.rs` and
`scroll.rs`. Those sit on the host's side of that boundary, so the "rare" host update would land several times a
day. Codex defers host updates until no window remains, and E3 shows that is effectively never. The host design
therefore still needs an A1-style handoff for its own updates, and once A1 exists the host adds a large IPC layer
for little extra.

**Correction to A1 (from E4).** I proposed ordering the new window *below* the old one, opaque. A fully covered
window's `occlusionState` lacks `Visible`, so WebKit counts it as not visible (E4, the `windowIsOccluded` branch).
Its page would be the "hidden" case I flagged. Corrected mechanism:

1. Put the new window at the same frame, *above* the old one, at `alphaValue` 0, with `ignoresMouseEvents`. It is
   on screen and not covered, so it passes all four tests in E4.
2. Wait until it has drawn (see D3 for the check).
3. Set alpha to 1, then have the old process order out its window.

It is still an assumption that the window server ignores a window's own alpha when computing its occlusion state.
A windowless test can read `occlusionState` on such a window.

Further open risk: spawning a second instance with `posix_spawn` (to inherit the lock and listener fds) instead of
through `NSWorkspace.openApplication(createsNewApplicationInstance:)`, as Swift did (`main.swift:327-332`). Whether
LaunchServices registers a directly spawned second instance properly (Dock tile, activation) is untested. The
fallback is the Swift way, with the lock fd passed over the control socket (SCM_RIGHTS).

## D3. Page reload: snapshot overlay first (Claude P2) or double-buffered child web view (Codex)

**I change position, on new evidence: P1 (double-buffered) goes first and P2 becomes the fallback only.** My reason
for ranking P2 first was the open question of whether WebKit paints a hidden or occluded web view. E4 answers it: a
second web view that is *not hidden* and sits *below* the live one in the same window counts as visible, because
sibling coverage is not checked. It keeps laying out and painting. `set_visible(false)` must not be used, because it
is `setHidden` (E5), which WebKit treats as not visible.

Implementation detail from E5: a child built with `build_as_child` lands in tao's original view, which wry's `build`
already took out of the window. Two ways around it:

- build both views as children (`build_as_child` with full bounds and autoresizing) and give up wry's
  `setContentView` path. That path exists so the web view gets keyboard events (wry issue 739, the comment at
  `mod.rs:741-742`), so keyboard handling must be re-tested;
- re-parent the new `WKWebView` by objc2 into the live `WryWebViewParent`, with
  `addSubview:positioned:NSWindowBelow relativeTo:`.

I agree with Codex that today's `rendered` (`app.js:625`) is posted after DOM work, not after a paint. Promote on a
real paint: either the page posts after two `requestAnimationFrame`s, which run since the view is visible by E4, or
the core runs `takeSnapshot` with `afterScreenUpdates` (Codex's Apple source). P2's own flaws stay as stated in
round 1: a frozen picture, and keystrokes landing in a half-loaded document. That makes it the worse option once P1
is feasible.

## D4. The app is signalled before the workers (Claude W1)

**Fact verified, my proposal's value refuted.** E1 confirms the order: app 8065 first, then the ten workers.
`ps -axo` lists by pid, and 8065 is the lowest. But the order barely matters:

- the app acts only at its next 2 s tick (`tasks.rs:12`, `app.rs:619-621`), then waits up to 500 ms for anchors
  (`app.rs:48`), then runs the preflight;
- a worker retries its swap every 100 ms (`vcx-worker/src/lib.rs:46`, `179-188`) and is done in milliseconds when
  idle;
- a busy worker (a turn under way, `swap.rs:54`) waits until the turn ends, which can be minutes. Making the app wait
  for it would delay the app update by that long, and an unswapped worker serves the new app normally anyway.

W1 removes no blank. I demote it to ordering hygiene: workers first, with no wait.

## D5. A page reload loses the scroll position

**Verified, still true after this afternoon's commits.**

- `app.js:44` `let atEnd = true`, and `app.js:613-623` scrolls to the end on the first `full`.
- `Pane::reload` (`pane.rs:349-360`) reads no anchor.
- `app.rs:779` still ignores `Note::Reloading`.
- The reload fixes since 16:13 (49a0812, b7fd4f7, read with `git show`) only reset `open` in `session.rs` and add a
  test; none carries scroll.

P1 carries the anchor by design: it reads `scroll::READ` from the old view before the swap.

## D6. Restored windows ordered front on the current Space before being moved back

**The code path is verified, but it cannot explain the screenshot, so I withdraw it as a cause.** E9: all 11 saved
windows are on desktop 0, so "all on one desktop" is their normal state and not an artefact of the relaunch. It
remains a real flaw: `placement.rs:80-87` runs before `app.rs:424-430`, so windows saved on other desktops pass
through the current one. It is relevant to A1, whose new windows must reach their Space before alpha 1. It is not
part of this event.

## D7. After a worker reconnect, reconcile rows by ID (Codex) or skip a redundant `full` (Claude W2)

**I change position, on new evidence: Codex's page-side method is better, and the problem is worse than I said.**

- Round 1 said the worker path "already meets 3a": no blank paint, because `full` redraws in one JS task. E6
  refutes that. Every `full` recreates every row with the `enter` class, so after every worker swap (and every
  reload or attach) the whole transcript fades in from opacity 0 over 240 ms. That is a visible half-drawn display
  on the path that was meant to be seamless.
- My W2 assumed the replica keeps its pre-reconnect state to compare against. E7 shows it does not
  (`detach` sets `state = None`).

Fix in the page, which ships hot through the page part: in `apply` for `full` (`app.js:590-596`), keep existing
nodes, redraw only rows whose data differ from `data.get(id)`, and drop rows that are gone. Only nodes that are
truly new get `enter`. This needs no change to the core, covers every `full`, and keeps scroll and selection.

## D8. `background.py` and Info.plist as triggers; where the embedded page goes

**Agreement, made stronger by E8.**

- `background.py` is read only by separate CLI processes at each call (E8), so the `background.py` clause of
  `app_changed` (`build-rust.sh:164`) is a false trigger. Drop it from the app signal; it needs no version of its own
  either.
- Info.plist is read by LaunchServices at launch. Keeping its change for the next launch is right. That the running
  app needs nothing from a new plist is my assumption, not read.
- The embedded page moves to `Contents/Resources/template/`, which is Codex's "versioned fallback resource". By E2
  that removes 16 of today's 41 commits as app execs.

## D9. The first page install restarts the app

**Verified, low stakes.** `Settings::or_installed_page` runs once at launch (`app.rs:258`, `settings.rs:31-36`), and
`build-rust.sh:140` and `203` signal the app when the folder is created. Codex's "discover live in `template.rs`" and
my "watch the parent folder" are the same thing. It happens once per machine; this Mac already has the folder.

## My round-1 claims I now reject or correct

| Round-1 claim | Now | Evidence |
|---|---|---|
| The worker path already meets 3a, with no blank paint | Wrong: every `full` fades in every row over 240 ms | E6 |
| W1 gives "shorter blanks" | Refuted: the order does not change the blank | `tasks.rs:12`, `lib.rs:46`, `swap.rs:54` |
| Windows all on one desktop likely explain the screenshot | Withdrawn | E9 |
| "Nearly all of vcx-app touches tao Window" | Overstated: 10 of 27 files, about 145 lines | grep in this round |
| A1 orders the new window below the old one | Wrong: it would be occluded and so not visible to WebKit. Use above at alpha 0 | E4 |
| P2 before P1 | Reversed: P1's risk is answered | E4, E5 |
| W2 compares against the replica's old state | Not possible as written; replaced by D7's page-side fix | E7 |

## Final ranked list (most blanking removed for least risk)

| Rank | Change | Where | Removes | Risk |
|---|---|---|---|---|
| 1 | Page out of the binary; `background.py` out of `app_changed`; Info.plist kept for the next launch | `template.rs:31-48` to `Contents/Resources/template/`, `build-rust.sh:162-164` | App execs from page-only commits: 16 of today's 41 | Low (fallback path and tests that use the built-in template) |
| 2 | `full` reconciles rows by ID, so only new rows get `enter` | `app.js:590-596`, `383-395` | The whole-transcript fade after every worker swap, attach or reload | Low; ships through the page part, no exec |
| 3 | Exec only while unseen: screen locked, display asleep, all windows minimized or occluded, or "Update now" | Tasks tick `app.rs:613-622`, `on_screen` `app.rs:181-187`, chip as in `update.rs` | Every visible blank from the remaining native execs (20 of 41 today) | Low; the update waits |
| 4 | Double-buffered child web view per window: unhidden, below the live one, promoted after a real paint, carrying scroll, draft, selection and focus | `pane.rs:349-360`, `418-450`; objc2 re-parenting under `WryWebViewParent` | The blank of every page reload, and its lost scroll (D5) | Medium: keyboard routing after re-parenting, memory per window (stagger) |
| 5 | Side-by-side handoff for native updates: new window above at alpha 0, render-gated, then reveal, then the old one orders out; rank 3 stays as its fallback | `relaunch.rs`, `app.rs` restore/open/save, `placement.rs`, `desktops.rs` | Makes native updates instant without a blank | Medium to high: LaunchServices registration of a spawned instance, two Dock icons, activation via `yieldActivation`/`activate`, Spaces before reveal, alpha-0 occlusion (untested) |
| 6 | Discover the first page folder live | `app.rs:258`, `template.rs` | The one app restart at a first page install | Low |
| 7 | Signal workers before the app, no wait | `build-rust.sh:200-206` | Nothing visible; ordering hygiene | None |
| Rejected | Long-lived window host plus helper | | | The host would hold `session.rs`, `pane.rs`, `link.rs`, `view.rs` and `menus.rs`, changed several times today (E2), so it still needs rank 5 |
