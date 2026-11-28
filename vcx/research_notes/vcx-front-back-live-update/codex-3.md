DISAGREE — Answer 1, What happened. The reported installer output and socket recreation support the app relaunch. The composer-only screenshot cannot distinguish a reopened window from the page reload triggered by the same install. [pane.rs:349](/Users/mr/self/my-apps/vcx/rust/crates/vcx-shell/src/pane.rs:349), [app.rs:543](/Users/mr/self/my-apps/vcx/rust/crates/vcx-app/src/app.rs:543).

DISAGREE — Answer 2, Why the app counted as changed. The template embeds an explicit asset list, and commit-path counts cannot establish that 16 or 20 commits changed the executable bytes. [template.rs:31](/Users/mr/self/my-apps/vcx/rust/crates/vcx-shell/src/template.rs:31), [build-rust.sh:124](/Users/mr/self/my-apps/vcx/build-rust.sh:124).

DISAGREE — Answer 3, What already works. The worker and page mechanisms are correct, but 240 ms is not universal. Reduce Motion uses a 120 ms fade, and code inspection establishes the animation rather than a visible flash on every reconnect. [app.js:588](/Users/mr/self/my-apps/vcx/rust/template/app.js:588), [style.css:307](/Users/mr/self/my-apps/vcx/rust/template/style.css:307).

DISAGREE — Rank 1. Agree with separating the resources, but the Rust worker also invokes `background.py` for Qwen wake, and the claimed count of avoided execs needs binary comparisons. [provider.rs:118](/Users/mr/self/my-apps/vcx/rust/crates/vcx-worker/src/provider.rs:118), [provider.rs:156](/Users/mr/self/my-apps/vcx/rust/crates/vcx-worker/src/provider.rs:156), [build-rust.sh:124](/Users/mr/self/my-apps/vcx/build-rust.sh:124).

AGREE — Rank 2. Skip a redraw when the same page already holds equal state, and reuse row IDs when the state changes.

DISAGREE — Rank 3. Occluded or minimized windows still have live state. Defer to the next launch or until no windows or pending closes remain. Ranks 1–3 also leave the page-navigation blank in place. [app.rs:181](/Users/mr/self/my-apps/vcx/rust/crates/vcx-app/src/app.rs:181), [app.rs:247](/Users/mr/self/my-apps/vcx/rust/crates/vcx-app/src/app.rs:247), [pane.rs:349](/Users/mr/self/my-apps/vcx/rust/crates/vcx-shell/src/pane.rs:349).

AGREE — Rank 4. Stage the second view under the live one, verify the visual cutover on macOS, and keep the snapshot overlay as a fallback.

AGREE — Rank 5. Prototype the overlap and rollback. Treat instant native cutover as an acceptance criterion for the prototype.

AGREE — Rank 6. Watch the installed page’s parent and preserve explicit template overrides.

AGREE — D1 remains disputed. A long-lived PID does not establish that a zero-window interval never occurred.

AGREE — D2. Prototype overlap before extracting a host. A host remains relevant when the original native window objects must survive.

AGREE — D3. Two views first, with a snapshot fallback. The WebKit visibility check makes this plausible, and frame sampling still has to establish paint continuity.

AGREE — D4. Drop signal reordering as a standalone fix. A bare `hello` cannot establish that a candidate worker generation took over.

AGREE — D5. Full page navigation currently loses the reader’s scroll position.

DISAGREE — D6. “Not a cause” is stronger than the evidence. Saved desktop indices do not establish placement at screenshot time, and the restore code orders windows before moving them. [app.rs:397](/Users/mr/self/my-apps/vcx/rust/crates/vcx-app/src/app.rs:397), [desktops.rs:31](/Users/mr/self/my-apps/vcx/rust/crates/vcx-app/src/desktops.rs:31).

AGREE — D7. Skip equal reconnect redraws first, then reconcile changed rows by ID.

AGREE — D8. Remove the `background.py` relaunch trigger and apply plist changes at the next launch.

AGREE — D9. Discover the first installed page through its parent and keep explicit user templates on their own watcher.