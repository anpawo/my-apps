import argparse
import csv
import json
import math
import sys
from datetime import datetime, timezone
from hashlib import sha256
from pathlib import Path
from tempfile import NamedTemporaryFile

MAX_PAGE_BYTES = 8 * 1024 * 1024


def timestamp(text):
    text = text.strip()
    if text.endswith("Z"):
        text = text[:-1] + "+00:00"
    date = datetime.fromisoformat(text)
    if date.tzinfo is None:
        date = date.replace(tzinfo=timezone.utc)
    return math.floor(date.timestamp())


def read_series(path, time_column, columns, scale):
    if len(set(columns)) != len(columns):
        raise ValueError("Series column names must be distinct.")
    series = [{"name": name, "data": []} for name in columns]
    with path.open(encoding="utf-8-sig", newline="") as source:
        reader = csv.DictReader(source, strict=True)
        header = reader.fieldnames or []
        if len(set(header)) != len(header) or not {time_column, *columns}.issubset(header):
            raise ValueError("CSV must have unique headers and contain the selected columns.")
        times = set()
        for row in reader:
            try:
                time = timestamp(row[time_column] or "")
                if time in times:
                    raise ValueError("Duplicate timestamp.")
                times.add(time)
                if None in row or None in row.values():
                    raise ValueError("Row does not match the CSV header.")
                append_values(series, row, time, scale)
            except ValueError as error:
                raise ValueError(f"CSV line {reader.line_num}: {error}") from error
    for line in series:
        if not any("value" in point for point in line["data"]):
            raise ValueError(f"Series {line['name']!r} has no values.")
        line["data"].sort(key=lambda point: point["time"])
    return series


def append_values(series, row, time, scale):
    for line in series:
        point = {"time": time}
        text = row[line["name"]].strip()
        if text:
            value = float(text)
            if not math.isfinite(value) or (scale == "log" and value <= 0):
                raise ValueError(f"Invalid value for the {scale} scale in {line['name']!r}.")
            point["value"] = value
        line["data"].append(point)


def save_page(folder, options):
    payload = json.dumps(options, separators=(",", ":"), ensure_ascii=True).replace("<", "\\u003c")
    page = f"<script>vcx.chart({payload})</script>\n".encode("utf-8")
    if len(page) > MAX_PAGE_BYTES:
        raise ValueError("Chart exceeds the 8 MiB limit.")
    chart_id = sha256(page).hexdigest()
    folder.mkdir(mode=0o700, parents=True, exist_ok=True)
    pending = NamedTemporaryFile(dir=folder, delete=False)
    path = Path(pending.name)
    try:
        with pending:
            pending.write(page)
        path.replace(folder / f"{chart_id}.html")
    finally:
        path.unlink(missing_ok=True)
    return chart_id


def main(folder, arguments):
    parser = argparse.ArgumentParser(prog="vcx --chart")
    parser.add_argument("csv", type=Path)
    parser.add_argument("--time", required=True, help="column with ISO dates or timestamps (UTC if no offset)")
    parser.add_argument("--series", action="append", required=True, help="numeric column, once per series")
    parser.add_argument("--title")
    parser.add_argument("--scale", choices=("linear", "log"), default="linear")
    args = parser.parse_args(arguments)
    try:
        first, *lines = read_series(args.csv, args.time, args.series, args.scale)
        options = {"title": args.title or args.csv.stem, "scale": args.scale, **first, "lines": lines}
        chart_id = save_page(folder, options)
    except (OSError, ValueError, csv.Error) as error:
        parser.exit(1, f"vcx --chart: {error}\n")
    print(f"```chart file\n{chart_id}\n```")


if __name__ == "__main__":
    main(Path(sys.argv[1]), sys.argv[2:])
