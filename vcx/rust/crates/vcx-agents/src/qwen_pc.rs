//! What the PC's model servers put out: the models `/model` offers for Qwen, each with the chat URL of the service
//! that serves it. One model fits the PC's GPU, so the services trade places; asking them beats a list kept here.

use crate::http;
use serde_json::Value;
use std::time::Duration;

/// One model a PC service serves, and where to ask that service for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PcModel {
    pub id: String,
    pub url: String,
    pub server: &'static str,
}

/// One service's model list may take this long before it counts as not answering: a stopped service (its port refused)
/// fails at once, and a hung one must not hold the window's model menu.
const PROBE_LIMIT: Duration = Duration::from_secs(3);

/// Every service in `vcx_config::settings::QWEN_PC_SERVICES`, asked at once through `proxy`. A service that does not
/// answer adds nothing rather than failing: the PC may be off, or run only some of them.
pub async fn discover(proxy: &str) -> Vec<PcModel> {
    let via = http::proxy(proxy).ok().flatten();
    let [one, two, three, four] = vcx_config::settings::QWEN_PC_SERVICES;
    let (one, two, three, four) = tokio::join!(
        probe(one.0, one.1, one.2, via.as_ref()),
        probe(two.0, two.1, two.2, via.as_ref()),
        probe(three.0, three.1, three.2, via.as_ref()),
        probe(four.0, four.1, four.2, via.as_ref()),
    );
    one.into_iter().chain(two).chain(three).chain(four).collect()
}

/// What one service reports, or nothing: `api` is the service's shape, openai (`/v1/models`) or ollama (`/api/tags`).
async fn probe(server: &'static str, base: &str, api: &str, via: Option<&(String, u16)>) -> Vec<PcModel> {
    let (list, chat) = match api {
        "ollama" => ("/api/tags", "/api/chat"),
        _ => ("/v1/models", "/v1/chat/completions"),
    };
    let Ok(endpoint) = http::endpoint(&format!("{base}{list}")) else { return Vec::new() };
    let report = async {
        let mut response = http::get(&endpoint, via).await.ok()?;
        let body = response.all().await.ok()?;
        (response.status == 200).then_some(body)
    };
    let Some(body) = tokio::time::timeout(PROBE_LIMIT, report).await.ok().flatten() else { return Vec::new() };
    models(api, &body).into_iter().map(|id| PcModel { id, url: format!("{base}{chat}"), server }).collect()
}

/// The model ids in a `/v1/models` (`data[].id`) or `/api/tags` (`models[].name`) answer; Ollama's `:latest` tag is
/// left out, as the settings name it.
fn models(api: &str, body: &[u8]) -> Vec<String> {
    let Ok(value): Result<Value, _> = serde_json::from_slice(body) else { return Vec::new() };
    let ids = match api {
        "ollama" => value["models"].as_array().map(|models| models.iter().filter_map(|model| model["name"].as_str()).collect::<Vec<_>>()),
        _ => value["data"].as_array().map(|models| models.iter().filter_map(|model| model["id"].as_str()).collect::<Vec<_>>()),
    };
    ids.unwrap_or_default().into_iter().map(|id| id.strip_suffix(":latest").unwrap_or(id).to_owned()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_openai_and_ollama_model_lists() {
        assert_eq!(models("openai", br#"{"object":"list","data":[{"id":"qwen4-35b-a3b"},{"id":"gemma-4-26b-a4b"}]}"#), ["qwen4-35b-a3b", "gemma-4-26b-a4b"]);
        assert_eq!(models("ollama", br#"{"models":[{"name":"qwen3.5-9b-abl:latest"},{"name":"qwen3.5-9b-abl-q3:latest"}]}"#), ["qwen3.5-9b-abl", "qwen3.5-9b-abl-q3"]);
    }

    #[test]
    fn a_server_that_answers_another_shape_offers_nothing() {
        assert!(models("openai", b"<html>404</html>").is_empty());
        assert!(models("ollama", br#"{"data":[]}"#).is_empty());
    }
}
