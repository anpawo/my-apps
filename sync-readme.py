#!/usr/bin/env python3
"""Rebuilds the end of README.md: a table of every app (icon, name, one line), then each app's name and the first
picture of its README, both linking to its folder."""
import re
from pathlib import Path

root = Path(__file__).parent
START, END = "<!-- apps:start -->", "<!-- apps:end -->"
# the tables, and each app's line in its own, short enough to stay on one line: a new app needs its line
TABLES = {
    "macOS apps, reworked for my needs": {
        "alt-tab": "The ⌘Tab switcher, one tile per window (its screenshot, no Finder).",
        "opener": "Spotlight for apps only, on ⌘Space (no constant indexing of my files).",
        "screenshot": "A ⌘⇧5 replacement (copied + saved, pinned a few sec in the top right corner).",
    },
    "My own apps": {
        "autocorrect": "Fixes the word you just typed, in French and in English.",
        "desks": "Desk: ⌥⌘← and ⌥⌘→ send the window to the next desktop, and desktops from the command line.",
        "mac-guard": "Stops the processes that take the Mac down.",
        "one-text": "One conversation per person, across WhatsApp, Instagram, Discord and more.",
        "screen-link": "A screen plugged into another computer, used as the Mac's second display.",
        "scribe": "Writes what you say in any app, French and English mixed, on the left ⌘S.",
        "tally": "My month in three columns: salary, monthly payments, one-time payments.",
        "viewer": "Images, videos, GIFs, music, PDFs and code in one window: arrows to switch, speed, an editor for text.",
        "watcher": "Watches what you are waiting for: mail answers, PR reviews and more...",
    },
}


def table(title, says):
    rows = [f'| <img src="{app}/docs/icon.png" width="40" alt=""> | [{app}]({app}) | {line} |' for app, line in says.items()]
    return f"#### {title}\n\n| | App | What it does |\n|:-:|---|---|\n" + "\n".join(rows)


def card(readme):
    app = readme.parent.name
    picture = re.search(r"!\[([^\]]*)\]\(([^)]+)\)", readme.read_text())
    if not picture:
        return f"### [{app}]({app})"
    alt, src = picture.groups()
    return f"### [{app}]({app})\n\n[![{alt}]({app}/{src})]({app})"


page = root / "README.md"
head, rest = page.read_text().split(START)
apps = [r for r in sorted(root.glob("*/README.md")) if not r.parent.is_symlink()]
listed = [app for says in TABLES.values() for app in says]
assert sorted(listed) == [r.parent.name for r in apps], f"apps and TABLES differ: {sorted(listed)}"
assert all((root / app / "docs/icon.png").exists() for app in listed), "an app has no docs/icon.png"
tables = "\n\n".join(table(title, says) for title, says in TABLES.items())
cards = "\n\n".join(card(r) for r in apps)
page.write_text(f"{head}{START}\n{tables}\n\n{cards}\n{END}{rest.split(END)[1]}")
