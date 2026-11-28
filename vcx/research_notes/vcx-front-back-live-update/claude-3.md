# claude-3: sign-off on reports/vcx-front-back-live-update.md

## Answer bullets

- What happened: AGREE.
- Why the app counted as changed: DISAGREE on one figure only. "20 of 41 changed it in total" should read 36 of 41: 20 commits touch native crates linked into the app, and another 16 change it only through the page (claude-2 E2, `git log --since 2026-11-28`). 36 is an upper bound, since byte changes per commit were not measured. The rest of the bullet is right.
- What already works: AGREE.

## Ranked changes

- Rank 1, page out of the binary, `background.py` out of `app_changed`, Info.plist at the next launch: AGREE. I did not read `chart.rs:20` or `test_install_parts.py:199`.
- Rank 2, match rows by ID on `full`: AGREE with the page-side part (`app.js:590-596`). The core-side "skip the redraw when the state is equal" needs the replica to keep its old state, but `Replica::detach` drops it (`vcx-model/src/replica.rs:72-75`). Treat it as an optional extra.
- Rank 3, never exec while he can see a window: AGREE. I concede Codex's point on my trigger: a window covered by another app fails `on_screen` (`app.rs:181-187`) yet is one ⌘-Tab away. So the "all occluded" trigger goes, and the safe triggers are screen locked, display asleep, all windows minimized, or "Update now".
- Rank 4, double-buffered web view: AGREE.
- Rank 5, side-by-side handoff: DISAGREE with "the old one keeps the leases … until every window is ready" as written. The new image cannot draw a transcript without attaching, and an attach steals the lease and sends `leaseLost` to the old one (`vcx-worker/src/server.rs:396-401`). There are two workable versions:
  - the new image attaches window by window, and the old one ignores `leaseLost` and keeps its frozen picture until that window swaps;
  - the old one hands its replica state in the ticket, and the new one attaches only at the swap.

  The rest of the rank is fine. Two additions: the new window goes above the old one at alpha 0, not below, because a covered window is not visible to WebKit (`PageClientImplMac.mm:211-234`). Rollback is as Swift does it (`main.swift:337-355`).
- Rank 6, pick up the first page folder live: AGREE.
- "With 1 to 3 … 4 and 5 make page and app updates instant": AGREE.

## Disputed points

- D1, when to apply a native update: AGREE that it is still disputed. My position, narrowed: no exec while any window is visible or one switch away. "No window exists" still never fires (pid 8065 up since 27/11 15:08 with 11 windows).
- D2, long-lived window host: AGREE (overlap handoff first).
- D3, two views before the snapshot: AGREE.
- D4, signal workers before the app: AGREE (dropped).
- D5, page reload loses scroll: AGREE.
- D6, windows reopened on one desktop: AGREE (not a cause).
- D7, worker reconnect redraw: AGREE, with the replica caveat from rank 2.
- D8, `background.py` and Info.plist triggers: AGREE.
- D9, first page install restart: AGREE.
