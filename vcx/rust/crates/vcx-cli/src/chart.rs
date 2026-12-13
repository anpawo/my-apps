//! `vcx --chart`: one page drawing the chosen columns of a CSV, saved in the app's chart pages under the hash of its
//! content. The reply holds that hash alone, so the rows stay out of the chat.

use crate::commands::USAGE_CODE;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const MAX_PAGE_BYTES: usize = 8 * 1024 * 1024;
const NANOSECONDS: i128 = 1_000_000_000;
const BYTE_ORDER_MARK: &str = "\u{feff}";
const SYNOPSIS: &str = "usage: vcx --chart [-h] --time TIME --series SERIES [--title TITLE] [--scale {linear,log}] csv";
const OPTIONS: &str = "
  csv              the file to draw
  --time TIME      column with ISO dates or timestamps (UTC if no offset)
  --series SERIES  numeric column, once per series
  --title TITLE    the chart's title, else the file's name
  --scale SCALE    linear (the default) or log";

#[derive(Default)]
struct Request {
    csv: Option<PathBuf>,
    time: Option<String>,
    series: Vec<String>,
    title: Option<String>,
    log: bool,
}

pub fn run(folder: &Path, arguments: &[String], out: &mut dyn Write, err: &mut dyn Write) -> ExitCode {
    if arguments.iter().any(|argument| argument == "-h" || argument == "--help") {
        let _ = writeln!(out, "{SYNOPSIS}\n{OPTIONS}");
        return ExitCode::SUCCESS;
    }
    let request = match parse(arguments) {
        Ok(request) => request,
        Err(problem) => {
            let _ = writeln!(err, "{SYNOPSIS}\nvcx --chart: error: {problem}");
            return ExitCode::from(USAGE_CODE);
        }
    };
    let drawn = draw(folder, &request).and_then(|id| writeln!(out, "```chart file\n{id}\n```").map_err(|error| error.to_string()));
    if let Err(problem) = drawn {
        let _ = writeln!(err, "vcx --chart: {problem}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

fn parse(arguments: &[String]) -> Result<Request, String> {
    let mut request = Request::default();
    let mut rest = arguments.iter();
    while let Some(argument) = rest.next() {
        if !argument.starts_with("--") {
            if request.csv.replace(argument.into()).is_some() {
                return Err(format!("unrecognized arguments: {argument}"));
            }
            continue;
        }
        let (flag, joined) = argument.split_once('=').map_or((argument.as_str(), None), |(flag, value)| (flag, Some(value.to_owned())));
        let mut value = || joined.clone().or_else(|| rest.next().cloned()).ok_or_else(|| format!("argument {flag}: expected one argument"));
        match flag {
            "--time" => request.time = Some(value()?),
            "--series" => request.series.push(value()?),
            "--title" => request.title = Some(value()?),
            "--scale" => request.log = match value()?.as_str() {
                "linear" => false,
                "log" => true,
                other => return Err(format!("argument --scale: invalid choice: '{other}' (choose from 'linear', 'log')")),
            },
            _ => return Err(format!("unrecognized arguments: {argument}")),
        }
    }
    let missing: Vec<&str> = [("csv", request.csv.is_none()), ("--time", request.time.is_none()), ("--series", request.series.is_empty())].into_iter().filter(|(_, missing)| *missing).map(|(name, _)| name).collect();
    if missing.is_empty() { Ok(request) } else { Err(format!("the following arguments are required: {}", missing.join(", "))) }
}

fn draw(folder: &Path, request: &Request) -> Result<String, String> {
    let file = request.csv.clone().unwrap_or_default();
    let text = fs::read_to_string(&file).map_err(|error| format!("{}: {error}", file.display()))?;
    let mut series = read(&text, request)?.into_iter();
    let first = series.next().unwrap_or_default();
    let title = request.title.clone().filter(|title| !title.is_empty()).unwrap_or_else(|| file.file_stem().unwrap_or_default().to_string_lossy().into_owned());
    let mut options = json!({"title": title, "scale": if request.log { "log" } else { "linear" }, "lines": series.collect::<Vec<_>>()});
    options["name"] = first["name"].clone();
    options["data"] = first["data"].clone();
    save(folder, &options)
}

/// One `{name, data: [{time, value}]}` per column asked, sorted by time.
fn read(text: &str, request: &Request) -> Result<Vec<Value>, String> {
    let mut reader = csv::ReaderBuilder::new().flexible(true).from_reader(text.trim_start_matches(BYTE_ORDER_MARK).as_bytes());
    let header = reader.headers().map_err(|error| error.to_string())?.clone();
    let time = request.time.as_deref().unwrap_or_default();
    if request.series.iter().collect::<HashSet<_>>().len() != request.series.len() {
        return Err("Series column names must be distinct.".into());
    }
    let place = |name: &str| header.iter().position(|column| column == name);
    let columns: Option<Vec<usize>> = request.series.iter().map(|name| place(name)).collect();
    let distinct = header.iter().collect::<HashSet<_>>().len() == header.len();
    let (Some(time), Some(columns), true) = (place(time), columns, distinct) else {
        return Err("CSV must have unique headers and contain the selected columns.".into());
    };
    let mut points: Vec<Vec<(i64, Option<f64>)>> = vec![Vec::new(); columns.len()];
    let mut times = HashSet::new();
    for row in reader.records() {
        let row = row.map_err(|error| error.to_string())?;
        let line = row.position().map_or(0, csv::Position::line);
        let values = values(&row, header.len(), time, &columns, request).map_err(|error| format!("CSV line {line}: {error}"))?;
        if !times.insert(values.0) {
            return Err(format!("CSV line {line}: Duplicate timestamp."));
        }
        points.iter_mut().zip(values.1).for_each(|(points, value)| points.push((values.0, value)));
    }
    request.series.iter().zip(points).map(|(name, points)| drawn(name, points)).collect()
}

fn drawn(name: &str, mut points: Vec<(i64, Option<f64>)>) -> Result<Value, String> {
    if points.iter().all(|(_, value)| value.is_none()) {
        return Err(format!("Series '{name}' has no values."));
    }
    points.sort_by_key(|(time, _)| *time);
    // A time without a value is a gap in the line.
    let data: Vec<Value> = points.into_iter().map(|(time, value)| value.map_or_else(|| json!({"time": time}), |value| json!({"time": time, "value": value}))).collect();
    Ok(json!({"name": name, "data": data}))
}

fn values(row: &csv::StringRecord, width: usize, time: usize, columns: &[usize], request: &Request) -> Result<(i64, Vec<Option<f64>>), String> {
    let at = timestamp(row.get(time).unwrap_or_default().trim())?;
    if row.len() != width {
        return Err("Row does not match the CSV header.".into());
    }
    let read = |(column, name): (&usize, &String)| match row[*column].trim() {
        "" => Ok(None),
        text => {
            let value: f64 = text.parse().map_err(|_| format!("'{text}' is not a number."))?;
            let drawable = value.is_finite() && (!request.log || value > 0.0);
            drawable.then_some(Some(value)).ok_or_else(|| format!("Invalid value for the {} scale in '{name}'.", if request.log { "log" } else { "linear" }))
        }
    };
    Ok((at, columns.iter().zip(&request.series).map(read).collect::<Result<_, String>>()?))
}

/// Whole seconds since 1970 of an ISO date or date and time, UTC when it names no offset.
fn timestamp(text: &str) -> Result<i64, String> {
    let zoned = text.parse::<jiff::Timestamp>();
    let at = zoned.or_else(|_| text.parse::<jiff::civil::DateTime>()?.to_zoned(jiff::tz::TimeZone::UTC).map(|date| date.timestamp()));
    let at = at.map_err(|_: jiff::Error| format!("Invalid ISO date or time: '{text}'."))?;
    i64::try_from(at.as_nanosecond().div_euclid(NANOSECONDS)).map_err(|error| error.to_string())
}

fn save(folder: &Path, options: &Value) -> Result<String, String> {
    let page = format!("<script>vcx.chart({})</script>\n", script_safe(&options.to_string()));
    if page.len() > MAX_PAGE_BYTES {
        return Err("Chart exceeds the 8 MiB limit.".into());
    }
    let id: String = Sha256::digest(&page).iter().map(|byte| format!("{byte:02x}")).collect();
    vcx_config::private_folder(folder)?;
    vcx_config::write_private(&folder.join(format!("{id}.html")), page.as_bytes())?;
    Ok(id)
}

/// JSON that closes no script element and reads the same in any charset.
fn script_safe(json: &str) -> String {
    let mut safe = String::with_capacity(json.len());
    for character in json.chars() {
        if character.is_ascii() && character != '<' {
            safe.push(character);
        } else {
            character.encode_utf16(&mut [0; 2]).iter().for_each(|unit| safe += &format!("\\u{unit:04x}"));
        }
    }
    safe
}
