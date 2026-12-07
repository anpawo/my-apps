//! What the services on his PC — and the endpoints he adds — put out: the models `/model` offers for Qwen, each with
//! the chat URL of the service that serves it. One model fits the PC's GPU, so the services trade places; asking them
//! beats a list kept here.

use crate::http;
use serde_json::Value;
use std::time::Duration;

/// One model a service serves, and where to ask that service for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PcModel {
    pub id: String,
    pub url: String,
    pub server: String,
}

/// One service's model list may take this long before it counts as not answering: a stopped service (its port refused)
/// fails at once, and a hung one must not hold the window's model menu.
const PROBE_LIMIT: Duration = Duration::from_secs(3);
/// A server he added is off the tailnet often enough to deserve less of the window's time than the PC's own.
const ADDED_LIMIT: Duration = Duration::from_secs(2);

/// The shapes a model server answers in: OpenAI's `/v1/models` and `/v1/chat/completions`, or Ollama's `/api/tags` and
/// `/api/chat`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shape {
    OpenAi,
    Ollama,
}

/// Every service in `vcx_config::settings::QWEN_PC_SERVICES` asked at once, then each of `added` in turn, all through
/// `proxy`. A service that does not answer adds nothing rather than failing: the PC may be off, or run only some of
/// them.
pub async fn discover(proxy: &str, added: &[String]) -> Vec<PcModel> {
    let via = http::proxy(proxy).ok().flatten();
    let [one, two, three, four] = vcx_config::settings::QWEN_PC_SERVICES;
    let (one, two, three, four) = tokio::join!(
        probe(one.0, one.1, Some(shape_of(one.2)), via.as_ref(), PROBE_LIMIT),
        probe(two.0, two.1, Some(shape_of(two.2)), via.as_ref(), PROBE_LIMIT),
        probe(three.0, three.1, Some(shape_of(three.2)), via.as_ref(), PROBE_LIMIT),
        probe(four.0, four.1, Some(shape_of(four.2)), via.as_ref(), PROBE_LIMIT),
    );
    let mut models: Vec<PcModel> = one.into_iter().chain(two).chain(three).chain(four).collect();
    for url in added {
        let name = name_of(url);
        models.extend(probe(&name, url, None, via.as_ref(), ADDED_LIMIT).await);
    }
    // A model two services both serve is one row: the PC's own service speaks first.
    let mut seen = std::collections::HashSet::new();
    models.retain(|model| seen.insert(model.id.clone()));
    models
}

fn shape_of(api: &str) -> Shape {
    if api == "ollama" { Shape::Ollama } else { Shape::OpenAi }
}

/// A URL he gave, as the two endpoints of each shape it may answer in: `(shape, chat url, model list url)`.
fn shapes(url: &str) -> [(Shape, String, String); 2] {
    let trimmed = url.trim().trim_end_matches('/');
    let base = trimmed.strip_suffix("/v1/chat/completions").or_else(|| trimmed.strip_suffix("/api/chat")).unwrap_or(trimmed);
    [
        (Shape::OpenAi, format!("{base}/v1/chat/completions"), format!("{base}/v1/models")),
        (Shape::Ollama, format!("{base}/api/chat"), format!("{base}/api/tags")),
    ]
}

/// The name a menu shows for a server he added: its host and port, without the shape's path.
fn name_of(url: &str) -> String {
    let rest = url.trim().split_once("://").map_or(url.trim(), |(_, rest)| rest);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if authority.is_empty() { url.trim().to_owned() } else { authority.to_owned() }
}

/// What one service reports, or nothing; `shape` is the one it was declared with, `None` for one of his own, whose
/// shape is tried both ways.
async fn probe(server: &str, url: &str, shape: Option<Shape>, via: Option<&(String, u16)>, limit: Duration) -> Vec<PcModel> {
    for (candidate, chat, list) in shapes(url) {
        if shape.is_some_and(|declared| declared != candidate) {
            continue;
        }
        let Ok(endpoint) = http::endpoint(&list) else { continue };
        let report = async {
            let mut response = http::get(&endpoint, via).await.ok()?;
            let body = response.all().await.ok()?;
            (response.status == 200).then_some(body)
        };
        let Some(body) = tokio::time::timeout(limit, report).await.ok().flatten() else { continue };
        let served = models(candidate, &body);
        if served.is_empty() {
            continue;
        }
        return served.into_iter().map(|id| PcModel { id, url: chat.clone(), server: server.to_owned() }).collect();
    }
    Vec::new()
}

/// The model ids in a `/v1/models` (`data[].id`) or `/api/tags` (`models[].name`) answer; Ollama's `:latest` tag is
/// left out, as the settings name it.
fn models(shape: Shape, body: &[u8]) -> Vec<String> {
    let Ok(value): Result<Value, _> = serde_json::from_slice(body) else { return Vec::new() };
    let ids = match shape {
        Shape::Ollama => value["models"].as_array().map(|models| models.iter().filter_map(|model| model["name"].as_str()).collect::<Vec<_>>()),
        Shape::OpenAi => value["data"].as_array().map(|models| models.iter().filter_map(|model| model["id"].as_str()).collect::<Vec<_>>()),
    };
    ids.unwrap_or_default().into_iter().map(|id| id.strip_suffix(":latest").unwrap_or(id).to_owned()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_openai_and_ollama_model_lists() {
        assert_eq!(models(Shape::OpenAi, br#"{"object":"list","data":[{"id":"qwen4-35b-a3b"},{"id":"gemma-4-26b-a4b"}]}"#), ["qwen4-35b-a3b", "gemma-4-26b-a4b"]);
        assert_eq!(models(Shape::Ollama, br#"{"models":[{"name":"qwen3.5-9b-abl:latest"},{"name":"qwen3.5-9b-abl-q3:latest"}]}"#), ["qwen3.5-9b-abl", "qwen3.5-9b-abl-q3"]);
    }

    #[test]
    fn a_server_that_answers_another_shape_offers_nothing() {
        assert!(models(Shape::OpenAi, b"<html>404</html>").is_empty());
        assert!(models(Shape::Ollama, br#"{"data":[]}"#).is_empty());
    }

    #[test]
    fn a_url_he_gave_is_read_with_or_without_its_shape_path() {
        let base = shapes("http://10.0.0.5:9000");
        assert_eq!(base, shapes("http://10.0.0.5:9000/v1/chat/completions"));
        assert_eq!(base[0].2, "http://10.0.0.5:9000/v1/models");
        assert_eq!(base[1].1, "http://10.0.0.5:9000/api/chat");
        assert_eq!(shapes("http://10.0.0.5:9000/api/chat")[1].2, "http://10.0.0.5:9000/api/tags");
        assert_eq!(name_of("http://10.0.0.5:9000/v1/chat/completions"), "10.0.0.5:9000");
        assert_eq!(name_of("https://models.example.com/"), "models.example.com");
    }
}
