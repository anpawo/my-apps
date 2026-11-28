# Points where the round-1 answers differ or only one makes the claim

Both agree: the 16:09 blanking came from `build-rust.sh --install` taking `app_changed`, SIGUSR1 to vcx-rust, execve;
the app binary changes on page-only commits because `template.rs:31-48` embeds the page with `include_bytes!`.

D1. Codex ranks first: never exec the app automatically while any window exists; apply a native change only at the
    next ordinary launch or when no window remains. Claude ranks "defer until no window is on screen, or the app is
    not frontmost and the user idle for N s, or the screen locked" (A2), with an "Update ready" chip.
D2. Codex proposes a long-lived window host plus a separately signed, hot-swappable helper over versioned IPC (its
    rank 3). Claude rejects it (nearly all of vcx-app touches tao Window directly; the host would still need a
    handoff when tao/wry/AppKit glue changes) and proposes instead A1: spawn the new image beside the old one
    (posix_spawn + ticket, lock fd and control socket fd passed), each new window opened hidden, ordered below the
    old one and shown only once its transcript has rendered, as Swift's replaceFrontend (main.swift:302-395) did.
D3. For page reloads Codex goes straight to a double-buffered child web view (build_as_child) promoted after a native
    rendered check. Claude ranks a WKWebView takeSnapshot overlay (P2) first as the cheap stopgap and the
    double-buffered view (P1) later; Claude flags as untested whether WebKit paints a hidden or occluded web view.
D4. Only Claude: build-rust.sh signals the app (lowest pid) before the workers; signal the workers first and wait
    for their sockets to answer before signalling the app (W1).
D5. Only Claude: a page reload today loses the scroll position (app.js:44 atEnd = true, app.rs:779 ignores
    Note::Reloading), so the reader is sent to the end.
D6. Only Claude: restored windows are ordered front on the current Space (placement.rs:80-87) before being moved back
    to their saved desktops asynchronously (app.rs:424-430), which would put all windows on one desktop at once.
D7. Only Codex: after a worker reconnect, keep the transcript and reconcile rows by ID rather than redraw; Claude
    proposes skipping the redundant `full` when revision and snapshot hash match (W2). Same goal, different method.
D8. Only Codex: give background.py its own resource version and keep Info.plist changes for the next launch;
    move the embedded page to a versioned fallback resource. Claude: move BUILT_IN to Contents/Resources/template/,
    keep a minimal embedded error page.
D9. Only Claude: the first page install (page_created) restarts the app; watch the page folder's parent instead (C3).
    Codex mentions the trigger but proposes "discover the first installed page generation live" in template.rs.
