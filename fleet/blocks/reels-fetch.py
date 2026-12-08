#!/usr/bin/env python3
"""Transcript and stills of a YouTube video or an Instagram Reel, for Fleet.s Reel analyser.

    reels-fetch.py <url> [--whisper] [--threads N]
                                   meta.txt, transcript.txt, still-HH-MM-SS.jpg (and slide-N.jpg for the
                                   photos of a carousel) in ~/Library/Caches/analyse/<id>/
    reels-fetch.py --search <words>      the ten YouTube results, one per line
    reels-fetch.py --test                self-check of the caption parser and the still picker

YouTube: its own subtitles first (seconds); none, or refused → whisper.cpp on the audio.
Instagram: whisper on the Reel, or on each video of a carousel.
Stills: the video cut in equal slices of time, the stillest frame of each, repeats dropped.
"""
import json
import re
import subprocess
import sys
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

YTDLP = "/opt/homebrew/bin/yt-dlp"
FFMPEG = "/opt/homebrew/bin/ffmpeg"
WHISPER = "/opt/homebrew/bin/whisper-cli"
MODELS = Path.home() / ".local/share/whisper"
# Named: left to itself yt-dlp takes the profile last written to, as often the work one.
FIREFOX = "firefox:77xcox0v.default-release"
CACHE = Path.home() / "Library/Caches/analyse"
GRAPH = Path.home() / "self/reels/graph.jsonl"
# whisper large-v3 runs at ~3.5x real time here: past this much audio it outlasts a 10-min tool call.
LONG = 20 * 60
LARGE_MODEL = "ggml-large-v3-q5_0.bin"
SMALLER_MODEL = "ggml-medium-q5_0.bin"
LARGE_FOOTPRINT_MB = 2048
# mac-guard (~/.local/bin/mac-guard.sh, HEADROOM) stops a 2 GB process once free memory is at or under 20%:
# large-v3 was stopped there on 08/12/2026, so it runs only when its load leaves more than that free.
GUARD_FREE_PERCENT = 20
THUMB = 64 * 36
# Mean grey-level gap (0-255) between two 64x36 thumbnails under which they are one picture.
# Measured 17/10/2026: distinct shots of a 22-min video came out 3.7 to 145 apart.
SAME = 3
MAX_STILLS = 40


def run(args, dir, step):
    with open(dir / f"{step}.log", "w") as log:
        return subprocess.run([str(a) for a in args], cwd=dir, stdout=log, stderr=subprocess.STDOUT).returncode


def probe(url, signed):
    out = subprocess.run([YTDLP, *signed, "-J", "--no-warnings", "--ignore-no-formats-error", url],
                         capture_output=True, text=True)
    return json.loads(out.stdout) if out.returncode == 0 else None


def stamp(seconds):
    return time.strftime("%H:%M:%S", time.gmtime(seconds))


def cues(vtt):
    """(start, line), each line once: auto-captions repeat the previous line in every cue."""
    lines, start = [], 0.0
    for raw in vtt.splitlines():
        if m := re.match(r"(?:(\d+):)?(\d+):([\d.]+) -->", raw):
            start = int(m[1] or 0) * 3600 + int(m[2]) * 60 + float(m[3])
            continue
        text = re.sub(r"<[^>]+>", "", raw).strip()
        if text and text != "WEBVTT" and not re.match(r"(Kind|Language|NOTE)\b", text) \
                and not (lines and lines[-1][1] == text):
            lines.append((start, text))
    return lines


def paragraphs(lines, every=30):
    out = []
    for t, text in lines:
        if not out or t - out[-1][0] >= every:
            out.append([t, text])
        else:
            out[-1][1] += " " + text
    return "\n".join(f"[{stamp(t)}] {text}" for t, text in out)


def subtitles(info, url, dir):
    """The track in the video's own language, written by a person before a machine."""
    lang = info.get("language") or ""
    manual, auto = info.get("subtitles") or {}, info.get("automatic_captions") or {}
    orig = [k for k in auto if k.endswith("-orig")]
    for key, pool, flag in [(lang, manual, "--write-subs"), (f"{lang}-orig", auto, "--write-auto-subs"),
                            (lang, auto, "--write-auto-subs"), (orig[0] if orig else "", auto, "--write-auto-subs"),
                            ("en", manual, "--write-subs"), ("en", auto, "--write-auto-subs")]:
        if key and key in pool:
            run([YTDLP, "--skip-download", "--no-warnings", flag, "--sub-langs", key, "--sub-format", "vtt",
                 "-o", "sub", url], dir, "subs")
            vtt = dir / f"sub.{key}.vtt"
            # A PO-token refusal writes nothing and still exits 0.
            return (vtt, key) if vtt.exists() else (None, None)
    return None, None


def media(dir):
    return sorted(p for p in dir.iterdir() if p.name.startswith("media-") and p.suffix not in (".part", ".jpg"))


def whisper_model():
    pressure = subprocess.run(["/usr/bin/memory_pressure", "-Q"], capture_output=True, text=True).stdout
    found = re.search(r"free percentage: (\d+)%", pressure)
    total_mb = int(subprocess.run(["/usr/sbin/sysctl", "-n", "hw.memsize"], capture_output=True, text=True).stdout) // 2**20
    free_mb = total_mb * int(found.group(1)) // 100 if found else 0
    left = (free_mb - LARGE_FOOTPRINT_MB) * 100 // total_mb
    return LARGE_MODEL if left > GUARD_FREE_PERCENT else SMALLER_MODEL


def whisper(info, url, signed, dir, threads):
    youtube = info.get("extractor_key") == "Youtube"
    # A carousel mixes videos and photos. A photo's thumbnail is the photo, and yt-dlp exits 1 on
    # each one having downloaded the videos beside it: what was written decides, not the exit code.
    extra = ["-f", "bestaudio/best"] if youtube else \
        ["--ignore-no-formats-error", "--write-thumbnail", "--convert-thumbnails", "jpg"]
    run([YTDLP, *signed, "-q", "--no-warnings", *extra, "-o", "media-%(autonumber)s.%(ext)s", url],
        dir, "download")
    videos = media(dir)
    for thumb in dir.glob("media-*.jpg"):
        if not any(v.stem == thumb.stem for v in videos):
            thumb.rename(dir / thumb.name.replace("media-", "slide-"))
    if not videos and not any(dir.glob("slide-*.jpg")):
        sys.exit(f"download failed: {(dir / 'download.log').read_text()[-500:]}")
    lang = (info.get("language") or "auto").split("-")[0]
    said = []
    for n, video in enumerate(videos):
        if run([FFMPEG, "-loglevel", "error", "-y", "-i", video, "-vn", "-ac", "1", "-ar", "16000",
                "-c:a", "pcm_s16le", "audio.wav"], dir, "ffmpeg"):
            continue  # no audio track: nothing is said
        model = whisper_model()
        print(f"whisper model: {model}", flush=True)
        run([WHISPER, "-m", MODELS / model, "-f", "audio.wav", "-l", lang,
             "--vad", "-vm", MODELS / "ggml-silero-v5.1.2.bin", "-t", threads, "-np",
             "--prompt", info.get("title") or "", "-ovtt", "-of", f"whisper-{n}"], dir, "whisper")
        vtt = dir / f"whisper-{n}.vtt"
        if vtt.exists():
            said.append(paragraphs(cues(vtt.read_text())))
    (dir / "audio.wav").unlink(missing_ok=True)
    return "\n\n".join(t for t in said if t)


def gap(a, b):
    return sum(map(abs, map(int.__sub__, a, b))) / len(a)


def pick(thumbs, slices):
    """One frame per slice of time, the stillest in it: a held slide rather than a transition."""
    n = len(thumbs)
    motion = [gap(thumbs[max(i - 1, 0)], thumbs[i]) + gap(thumbs[i], thumbs[min(i + 1, n - 1)])
              for i in range(n)]
    kept = []
    for s in range(slices):
        span = range(s * n // slices, (s + 1) * n // slices)
        if span:
            i = min(span, key=motion.__getitem__)
            # Against every kept one, not the last: a two-camera interview alternates A, B, A, B.
            if all(gap(thumbs[i], thumbs[k]) > SAME for k in kept):
                kept.append(i)
    return kept


def stills(info, url, dir):
    """Picked on a 144p copy, grabbed at 720p from the stream: 8 MB downloaded instead of 350."""
    file = lambda prefix: next((p for p in dir.iterdir()
                                if p.name.startswith(prefix) and not p.name.endswith(".part")), None)
    youtube = info.get("extractor_key") == "Youtube"
    if youtube:
        run([YTDLP, "-q", "--no-warnings", "-f", "bv*[height<=144]/wv*", "-o", "low.%(ext)s", url], dir, "download-low")
        low = file("low.")
        out = subprocess.run([YTDLP, "-g", "--no-warnings", "-f",
                              "bv*[height<=720][protocol=https]/bv*[height<=720]", url], capture_output=True, text=True)
        sources = [(low, out.stdout.split("\n")[0] or low)] if low else []
    else:
        low, sources = None, [(v, v) for v in media(dir)]
    rate = 2 if (info.get("duration") or 0) <= 180 else 1
    times = {}
    for n, (small, src) in enumerate(sources):
        raw = subprocess.run([FFMPEG, "-loglevel", "error", "-i", small, "-vf", f"fps={rate},scale=64:36,format=gray",
                              "-f", "rawvideo", "-"], capture_output=True).stdout
        thumbs = [raw[i:i + THUMB] for i in range(0, len(raw) - THUMB + 1, THUMB)]
        slices = min(MAX_STILLS, max(6, len(thumbs) // (2 * rate)))
        prefix = f"still-{n + 1:02d}-" if len(sources) > 1 else "still-"
        # Two picks in the same second share a name: the later one, a near twin, replaces the first.
        times.update({f"{prefix}{stamp(i / rate).replace(':', '-')}.jpg": (src, i / rate)
                      for i in (pick(thumbs, slices) if thumbs else [])})

    def grab(item):
        name, (src, at) = item
        subprocess.run([FFMPEG, "-loglevel", "error", "-y", "-ss", f"{at:.2f}", "-i", str(src),
                        "-frames:v", "1", "-vf", "scale=960:960:force_original_aspect_ratio=decrease",
                        "-q:v", "3", str(dir / name)], capture_output=True)

    with ThreadPoolExecutor(4) as pool:
        list(pool.map(grab, times.items()))
    if low:
        low.unlink()
    return sorted(p.name for p in dir.iterdir() if p.name.startswith("still-"))


def fetch(url, force, threads):
    signed = []
    info = probe(url, signed)
    if info is None:
        # Instagram keeps some Reels behind the login; one signed request per refusal, never by default.
        signed = ["--cookies-from-browser", FIREFOX]
        info = probe(url, signed)
    if info is None:
        sys.exit("yt-dlp could not read this link, signed out or in")
    dir = CACHE / info["id"]
    dir.mkdir(parents=True, exist_ok=True)
    page = info.get("webpage_url") or url
    duration = int(info.get("duration") or 0)
    print(f"dir: {dir}")
    print(f"{info.get('title')} · {info.get('channel') or info.get('uploader')} · "
          f"{stamp(duration) if duration else 'length unknown'} · {info.get('upload_date')} · {page}")
    if GRAPH.exists():
        for line in GRAPH.read_text().splitlines():
            if f'"{info["id"]}"' in line:
                seen = json.loads(line)
                print(f"already in the notes: {seen.get('date')} · {seen.get('note') or 'graph only'}")

    transcript = dir / "transcript.txt"
    if transcript.exists():
        print(f"transcript (cached): {transcript}")
    else:
        (dir / "meta.txt").write_text(
            f"title: {info.get('title')}\nchannel: {info.get('channel') or info.get('uploader')}\n"
            f"url: {page}\nduration: {stamp(duration)}\nuploaded: {info.get('upload_date')}\n"
            f"language: {info.get('language')}\n\n{info.get('description') or ''}\n")
        vtt, key = subtitles(info, page, dir) if info.get("extractor_key") == "Youtube" else (None, None)
        if vtt:
            text, source = paragraphs(cues(vtt.read_text())), f"subtitles {key}"
        else:
            if duration > LONG and not force:
                print(f"no subtitles: {duration // 60} min of audio for whisper, about {duration / 60 / 3.5:.0f} "
                      f"min of work. Run again with --whisper, in the background.")
                sys.exit(2)
            text, source = whisper(info, page, signed, dir, threads), "whisper"
        transcript.write_text(f"[{source}]\n{text}\n")
        print(f"transcript ({source}, {len(text.split())} words): {transcript}")
        if len(text.split()) < 8:
            print("almost nothing said: the stills are the content")
    print(f"meta + description: {dir / 'meta.txt'}")

    shots = sorted(p.name for p in dir.iterdir() if p.name.startswith("still-")) or stills(info, page, dir)
    print(f"stills ({len(shots)}, the stillest frame of each slice of time, repeats dropped): "
          f"{', '.join(s[6:-4].replace('-', ':') for s in shots)} → {dir}/still-*.jpg")
    if slides := sorted(dir.glob("slide-*.jpg")):
        print(f"photo slides ({len(slides)}): {dir}/slide-*.jpg")


def search(words):
    out = subprocess.run([YTDLP, "--flat-playlist", "--no-warnings", "--print",
                          "%(duration_string)s\t%(channel)s\t%(title)s\thttps://www.youtube.com/watch?v=%(id)s",
                          f"ytsearch10:{words}"], capture_output=True, text=True)
    print(out.stdout or out.stderr)


def test():
    vtt = """WEBVTT
Kind: captions
Language: fr

00:00:00.320 --> 00:00:02.750 align:start position:0%

Ce<00:00:00.520><c> mardi</c><00:00:01.000><c> 6</c>

00:00:02.750 --> 00:00:02.760 align:start position:0%
Ce mardi 6

00:00:02.760 --> 00:00:05.749 align:start position:0%
Ce mardi 6
octobre, OpenAI

01:00:31.000 --> 01:00:33.000
a publié
"""
    lines = cues(vtt)
    assert lines == [(0.32, "Ce mardi 6"), (2.76, "octobre, OpenAI"), (3631.0, "a publié")], lines
    assert paragraphs(lines) == "[00:00:00] Ce mardi 6 octobre, OpenAI\n[01:00:31] a publié", paragraphs(lines)
    assert cues("00:05.000 --> 00:06.000\nhi") == [(5.0, "hi")]
    # black, a flash, a held grey, black again: the held grey is kept, the flash and the repeat are not
    black, flash, grey = bytes(THUMB), bytes([100]) * THUMB, bytes([200]) * THUMB
    frames = [black] * 4 + [flash] + [grey] * 3 + [black] * 4
    assert pick(frames, 3) == [0, 6], pick(frames, 3)
    print("ok")


if __name__ == "__main__":
    args = sys.argv[1:]
    if args[:1] == ["--test"]:
        test()
    elif args[:1] == ["--search"]:
        search(" ".join(args[1:]))
    elif args and args[0].startswith("http"):
        fetch(args[0], "--whisper" in args, args[args.index("--threads") + 1] if "--threads" in args else 6)
    else:
        sys.exit(__doc__)
