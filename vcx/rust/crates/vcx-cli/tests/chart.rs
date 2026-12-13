//! `vcx --chart` on CSV files of a scratch folder: the page it saves, the reference it prints and what it refuses.

use serde_json::{Value, json};
use std::fs;
use std::path::PathBuf;
use vcx_cli::chart;

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        let folder = std::env::temp_dir().join(format!("vcx-chart-{}", uuid::Uuid::new_v4()));
        fs::create_dir(&folder).unwrap();
        Self(folder)
    }

    /// What the command prints for `csv`, on its output and its errors.
    fn run(&self, csv: &str, arguments: &[&str]) -> (String, String) {
        let file = self.0.join("prices.csv");
        fs::write(&file, csv).unwrap();
        let words: Vec<String> = [file.to_str().unwrap()].iter().chain(arguments).map(|word| (*word).to_owned()).collect();
        let (mut out, mut err) = (Vec::new(), Vec::new());
        chart::run(&self.0.join("charts"), &words, &mut out, &mut err);
        (String::from_utf8(out).unwrap(), String::from_utf8(err).unwrap())
    }

    fn drawn(&self, csv: &str, arguments: &[&str]) -> Value {
        let (out, err) = self.run(csv, arguments);
        assert_eq!(err, "");
        let id = out.strip_prefix("```chart file\n").unwrap().strip_suffix("\n```\n").unwrap();
        let page = fs::read_to_string(self.0.join(format!("charts/{id}.html"))).unwrap();
        assert!(page.is_ascii() && page.matches('<').count() == 2, "{page}");
        serde_json::from_str(page.strip_prefix("<script>vcx.chart(").unwrap().strip_suffix(")</script>\n").unwrap()).unwrap()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

const CLOSE: [&str; 4] = ["--time", "Date", "--series", "Close"];

#[test]
fn draws_each_column_sorted_by_time_with_gaps_where_a_value_is_missing() {
    let scratch = Scratch::new();
    let csv = "\u{feff}Date,Close,Index\n2026-01-02,10.5,\n2026-01-01,9,300\n";

    let options = scratch.drawn(csv, &["--time", "Date", "--series", "Close", "--series=Index", "--scale", "log", "--title", "Café </script>"]);

    assert_eq!(options, json!({
        "title": "Café </script>", "scale": "log", "name": "Close",
        "data": [{"time": 1_767_225_600, "value": 9.0}, {"time": 1_767_312_000, "value": 10.5}],
        "lines": [{"name": "Index", "data": [{"time": 1_767_225_600, "value": 300.0}, {"time": 1_767_312_000}]}],
    }));
}

#[test]
fn reads_dates_and_times_as_utc_unless_they_name_an_offset() {
    let scratch = Scratch::new();
    let csv = "Date,Close\n1970-01-01,1\n1970-01-01 00:00:10.9,2\n1970-01-01T02:00:20+02:00,3\n1970-01-01T00:00:30Z,4\n1969-12-31T23:59:59.5Z,5\n1970-01-01T00:01,6\n";

    let options = scratch.drawn(csv, &CLOSE);

    let times: Vec<i64> = options["data"].as_array().unwrap().iter().map(|point| point["time"].as_i64().unwrap()).collect();
    assert_eq!(times, [-1, 0, 10, 20, 30, 60]);
}

#[test]
fn names_the_chart_after_the_file_when_no_title_is_given() {
    let scratch = Scratch::new();

    let options = scratch.drawn("Date,Close\n2026-01-01,1\n", &CLOSE);

    assert_eq!(options["title"], "prices");
}

#[test]
fn refuses_rows_it_cannot_draw_and_names_their_line() {
    let scratch = Scratch::new();
    let cases = [
        ("Date,Close\n2026-01-01,1\nsoon,2\n", "CSV line 3: Invalid ISO date or time: 'soon'."),
        ("Date,Close\n2026-01-01,1\n2026-01-01T00:00Z,2\n", "CSV line 3: Duplicate timestamp."),
        ("Date,Close\n2026-01-01,1,2\n", "CSV line 2: Row does not match the CSV header."),
        ("Date,Close\n2026-01-01,high\n", "CSV line 2: 'high' is not a number."),
        ("Date,Close\n2026-01-01,inf\n", "CSV line 2: Invalid value for the linear scale in 'Close'."),
        ("Date,Close\n2026-01-01,\n", "Series 'Close' has no values."),
        ("Date,Close,Close\n2026-01-01,1,1\n", "CSV must have unique headers and contain the selected columns."),
        ("Date,Open\n2026-01-01,1\n", "CSV must have unique headers and contain the selected columns."),
    ];

    for (csv, problem) in cases {
        assert_eq!(scratch.run(csv, &CLOSE), (String::new(), format!("vcx --chart: {problem}\n")), "{csv}");
    }
    assert!(!scratch.0.join("charts").exists(), "nothing is saved for a refused file");
}

#[test]
fn refuses_a_value_a_log_scale_cannot_hold() {
    let scratch = Scratch::new();

    let (_, err) = scratch.run("Date,Close\n2026-01-01,0\n", &["--time", "Date", "--series", "Close", "--scale", "log"]);

    assert_eq!(err, "vcx --chart: CSV line 2: Invalid value for the log scale in 'Close'.\n");
}

#[test]
fn tells_how_it_is_used_when_a_flag_is_missing_or_unknown() {
    let scratch = Scratch::new();
    let refused = |arguments: &[&str]| scratch.run("", arguments).1.lines().last().unwrap().to_owned();

    let problems = [refused(&["--time", "Date"]), refused(&["--colour", "red"]), refused(&["--scale", "cubic"])];

    assert_eq!(problems, [
        "vcx --chart: error: the following arguments are required: --series",
        "vcx --chart: error: unrecognized arguments: --colour",
        "vcx --chart: error: argument --scale: invalid choice: 'cubic' (choose from 'linear', 'log')",
    ]);
}
