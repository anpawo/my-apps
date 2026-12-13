//! What a run prints: the answer as text, one JSON result, or the events of each turn.

use crate::options::Format;
use std::io::Write;
use vcx_agents::background::{Failure, events, text, truthy, worded};
use vcx_config::Json;

/// A turn as it is told.
pub struct Told {
    pub result: Json,
    pub events: Vec<Json>,
    /// Whether the events were printed as they came.
    pub streamed: bool,
}

/// Prints one line at once, so a program reading the run sees it as it happens.
pub fn line(text: &str) -> Result<(), Failure> {
    let mut out = std::io::stdout().lock();
    out.write_all(format!("{text}\n").as_bytes()).and_then(|()| out.flush()).map_err(|error| Failure::Failed(worded(&error)))
}

pub fn event(event: &Json) -> Result<(), Failure> {
    line(&event.dumps())
}

pub fn tell(told: &Told, format: Format) -> Result<(), Failure> {
    let said = text(&told.result, "result");
    if truthy(told.result.get("is_error")) {
        eprintln!("{}", said.unwrap_or("VCX failed."));
    }
    match format {
        Format::Text => return line(said.unwrap_or_default()),
        Format::Json => return event(&told.result),
        Format::Stream => {}
    }
    for told in told.events.iter().filter(|event| !told.streamed && text(event, "type") != Some("result")) {
        event(told)?;
    }
    if let Some(answer) = said.filter(|said| !said.is_empty() && !told.streamed && !told.events.iter().any(answers)) {
        let delta = Json::from([("type", "text_delta".into()), ("text", answer.into())]);
        let part = Json::from([("type", "content_block_delta".into()), ("index", 0.into()), ("delta", delta)]);
        event(&Json::from([("type", "stream_event".into()), ("event", part)]))?;
        event(&events::said(answer))?;
    }
    let mut result = told.result.clone();
    result.set("type", "result".into());
    event(&result)
}

fn answers(event: &Json) -> bool {
    text(event, "type") == Some("assistant") && events::content(event).iter().any(|piece| text(piece, "type") == Some("text"))
}
