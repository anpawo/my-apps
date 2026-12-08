#!/usr/bin/env python3
"""His newest saved Instagram posts, newest save first, read with the Firefox session.

    reels-saved.py [N]      N lines (default 10): new|filed · code · posted · kind · account · caption · link

`new` = not in ~/self/reels/graph.jsonl yet. One load of the saved page in headless WebKit
(playwright-cli): the same route answers the home page to curl. Read-only; the cookies go
into a private scratch folder that is removed at the end.
"""
import json
import shutil
import sqlite3
import subprocess
import sys
import tempfile
import time
from pathlib import Path

PROFILE = Path.home() / "Library/Application Support/Firefox/Profiles/77xcox0v.default-release"
GRAPH = Path.home() / "self/reels/graph.jsonl"
CLI = "playwright-cli"
SESSION = "reels-saved"
DEFAULT_LINES = 10
CAPTION_CHARS = 100
SAME_SITE = {0: "None", 1: "Lax", 2: "Strict"}
# Firefox writes a cookie's expiry in milliseconds; Playwright wants seconds.
MILLISECONDS_FROM = 10 ** 11

PAGE = r"""async page => {
  const GRID_MS = 20000
  const SETTLE_MS = 2000
  const found = new Map()
  const walk = node => {
    if (!node || typeof node !== 'object') return
    if (typeof node.code === 'string' && node.user && node.taken_at) {
      found.set(node.code, {
        code: node.code, user: node.user.username, taken: node.taken_at, product: node.product_type,
        caption: (node.caption?.text ?? '').replace(/\s+/g, ' '),
      })
    }
    for (const value of Array.isArray(node) ? node : Object.values(node)) walk(value)
  }
  page.on('response', async response => {
    if (!/graphql|api\/v1/.test(new URL(response.url()).pathname)) return
    try { walk(JSON.parse(await response.text())) } catch {}
  })
  await page.goto('https://www.instagram.com/accounts/edit/', { waitUntil: 'domcontentloaded' })
  // Since 2026-12 web_form_data answers the home page's HTML: the edit page itself names the account.
  const me = await page.evaluate(() => {
    const html = document.documentElement.innerHTML
    if (!/"actorID":"[1-9]/.test(html)) return null
    return html.match(/"username":"([^"]+)"/)?.[1] ?? null
  })
  if (!me) return { error: 'the Firefox session is not logged in to Instagram' }
  found.clear()
  await page.goto(`https://www.instagram.com/${me}/saved/all-posts/`, { waitUntil: 'domcontentloaded' })
  // A fixed wait alone came back with an empty grid once: wait for its first link.
  await page.waitForSelector('a[href*="/p/"], a[href*="/reel/"]', { timeout: GRID_MS }).catch(() => {})
  await page.waitForTimeout(SETTLE_MS)
  // The grid's own links give the order of saving, which the answers do not promise.
  const order = await page.evaluate(() => [...document.querySelectorAll('a[href*="/p/"], a[href*="/reel/"]')].map(a => a.getAttribute('href').split('/').filter(Boolean).pop()))
  await page.context().clearCookies()
  return { order, posts: [...found.values()] }
}
"""


def state(scratch):
    for suffix in ("", "-wal", "-shm"):
        source = PROFILE / f"cookies.sqlite{suffix}"
        if source.exists():
            shutil.copy(source, scratch / f"cookies.sqlite{suffix}")
    db = sqlite3.connect(f"file:{scratch / 'cookies.sqlite'}?mode=ro", uri=True)
    rows = db.execute("select name, value, host, path, expiry, isSecure, isHttpOnly, sameSite from moz_cookies "
                      "where host like '%instagram.com'").fetchall()
    db.close()
    if not any(row[0] == "sessionid" for row in rows):
        sys.exit("no Instagram session in the Firefox profile")
    cookies = [{"name": name, "value": value, "domain": host, "path": path,
                "expires": expiry / 1000 if expiry > MILLISECONDS_FROM else expiry,
                "secure": bool(secure), "httpOnly": bool(http_only), "sameSite": SAME_SITE.get(same_site, "None")}
               for name, value, host, path, expiry, secure, http_only, same_site in rows]
    (scratch / "state.json").write_text(json.dumps({"cookies": cookies, "origins": []}))


def cli(scratch, *args):
    return subprocess.run([CLI, f"-s={SESSION}", *args], cwd=scratch, capture_output=True, text=True).stdout


def read(scratch):
    (scratch / "saved.js").write_text(PAGE)
    cli(scratch, "open")
    try:
        cli(scratch, "state-load", "state.json")
        out = cli(scratch, "--raw", "run-code", "--filename=saved.js")
    finally:
        cli(scratch, "close")
    start = out.find("{")
    if start < 0:
        sys.exit("the saved page gave no answer")
    return json.loads(out[start:])


def main(lines):
    scratch = Path(tempfile.mkdtemp(prefix="reels-saved-"))
    scratch.chmod(0o700)
    try:
        state(scratch)
        data = read(scratch)
    finally:
        shutil.rmtree(scratch, ignore_errors=True)
    if "error" in data:
        sys.exit(data["error"])
    filed = {json.loads(line).get("id") for line in GRAPH.read_text().splitlines() if line.strip()}
    posts = {post["code"]: post for post in data["posts"]}
    if not data["order"]:
        sys.exit("the saved page showed no post: run it again")
    for code in data["order"][:lines]:
        post = posts.get(code, {})
        posted = time.strftime("%Y-%m-%d", time.localtime(post["taken"])) if post else "?"
        kind = "reel" if post.get("product") == "clips" else "post"
        print(" · ".join(["filed" if code in filed else "new", code, posted, kind, str(post.get("user", "?")),
                          post.get("caption", "")[:CAPTION_CHARS], f"https://www.instagram.com/{'reel' if kind == 'reel' else 'p'}/{code}/"]))


if __name__ == "__main__":
    main(int(sys.argv[1]) if len(sys.argv) > 1 else DEFAULT_LINES)
