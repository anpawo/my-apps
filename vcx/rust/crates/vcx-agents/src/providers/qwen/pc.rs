//! What the services on his PC — and the endpoints he adds — put out: the models `/model` offers for Qwen, each with
//! the chat URL of the service that serves it, and every service's own answer (the Settings sheet lists them). One
//! model fits the PC's GPU, so the services trade places; asking them beats a list kept here.

use crate::http;
use serde_json::Value;
use std::collections::HashSet;
use std::time::Duration;

/// One model a service serves, and where to ask that service for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PcModel {
    pub id: String,
    pub url: String,
    pub server: String,
}

/// One service asked, whether it answered, and what it serves.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Service {
    pub name: String,
    /// The chat URL it answers on; the URL he gave when it did not answer.
    pub url: String,
    pub answering: bool,
    pub models: Vec<String>,
}

/// Every service asked, and the models they put out.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub models: Vec<PcModel>,
    pub services: Vec<Service>,
}

/// One service's model list may take this long before it counts as not answering: a stopped service (its port refused)
/// fails at once, and a hung one must not hold the window's model menu.
const PROBE_LIMIT: Duration = Duration::from_secs(3);

/// The shapes a model server answers in: OpenAI's `/v1/models` and `/v1/chat/completions`, or Ollama's `/api/tags` and
/// `/api/chat`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shape {
    OpenAi,
    Ollama,
}

/// `current` (the endpoint this window talks to), every service in `vcx_config::provider::qwen::PC_SERVICES`, then each
/// of `added`, all asked at once through `proxy`. A service that does not answer is reported as such rather than
/// failing: the PC may be off, or run only some of them.
pub async fn discover(proxy: &str, current: &str, added: &[String]) -> Report {
    let via = http::proxy(proxy).ok().flatten();
    let mut targets: Vec<(String, String, Option<Shape>)> = vec![(name_for(current), current.to_owned(), None)];
    for (name, base, api) in vcx_config::provider::qwen::PC_SERVICES {
        targets.push((name.to_owned(), base.to_owned(), Some(shape_of(api))));
    }
    for url in added {
        targets.push((name_for(url), url.clone(), None));
    }
    // One probe each: the endpoint he set is often one of the PC's own, or added twice by hand.
    let mut seen = HashSet::new();
    targets.retain(|(_, url, _)| seen.insert(base_of(url)));

    let mut set = tokio::task::JoinSet::new();
    for (index, (name, url, shape)) in targets.into_iter().enumerate() {
        let via = via.clone();
        set.spawn_local(async move {
            let found = probe(&url, shape, via.as_ref(), PROBE_LIMIT).await;
            (index, name, url, found)
        });
    }
    let mut asked = Vec::new();
    while let Some(result) = set.join_next().await {
        if let Ok(found) = result {
            asked.push(found);
        }
    }
    // The menu lists the endpoint in use first, then the PC's own services, then his.
    asked.sort_by_key(|(index, ..)| *index);

    let mut report = Report::default();
    let mut models = HashSet::new();
    // A hosted service is never asked what it serves: its own list holds hundreds of models, and asking costs a call.
    for hosted in vcx_config::provider::qwen::HOSTED {
        let keyed = crate::token::hosted_key(hosted.keychain).is_some();
        let served: Vec<String> = if keyed { hosted.models.iter().map(|model| (*model).to_owned()).collect() } else { Vec::new() };
        report.services.push(Service { name: hosted.name.to_owned(), url: hosted.url.to_owned(), answering: keyed, models: served.clone() });
        for id in served {
            if models.insert(id.clone()) {
                report.models.push(PcModel { id, url: hosted.url.to_owned(), server: hosted.name.to_owned() });
            }
        }
    }
    for (_, name, given, found) in asked {
        let (chat, served) = match found {
            Some((chat, served)) => (chat, served),
            None => (given, Vec::new()),
        };
        report.services.push(Service { name: name.clone(), url: chat.clone(), answering: !served.is_empty(), models: served.clone() });
        // A model two services both serve is one row: the first to answer speaks for it.
        for id in served {
            if models.insert(id.clone()) {
                report.models.push(PcModel { id, url: chat.clone(), server: name.clone() });
            }
        }
    }
    report
}

fn shape_of(api: &str) -> Shape {
    if api == "ollama" { Shape::Ollama } else { Shape::OpenAi }
}

/// A URL he gave, as the two endpoints of each shape it may answer in: `(shape, chat url, model list url)`.
fn shapes(url: &str) -> [(Shape, String, String); 2] {
    let base = base_of(url);
    [
        (Shape::OpenAi, format!("{base}/v1/chat/completions"), format!("{base}/v1/models")),
        (Shape::Ollama, format!("{base}/api/chat"), format!("{base}/api/tags")),
    ]
}

/// The URL without the shape path it may carry: what both shapes are built from.
fn base_of(url: &str) -> String {
    let trimmed = url.trim().trim_end_matches('/');
    trimmed.strip_suffix("/v1/chat/completions").or_else(|| trimmed.strip_suffix("/api/chat")).unwrap_or(trimmed).to_owned()
}

/// The name a menu shows for a service: the PC's own name when the URL is one of its services, else the host and port
/// of what he added.
fn name_for(url: &str) -> String {
    let base = base_of(url);
    vcx_config::provider::qwen::PC_SERVICES.iter().find(|(_, service, _)| base_of(service) == base).map_or_else(|| name_of(url), |(name, _, _)| (*name).to_owned())
}

/// The name a menu shows for a server he added: its host and port, without the shape's path.
fn name_of(url: &str) -> String {
    let rest = url.trim().split_once("://").map_or(url.trim(), |(_, rest)| rest);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if authority.is_empty() { url.trim().to_owned() } else { authority.to_owned() }
}

/// What one service reports, or nothing; `shape` is the one it was declared with, `None` for one of his own, whose
/// shape is tried both ways. Answers the chat URL to use and the model ids it serves.
async fn probe(url: &str, shape: Option<Shape>, via: Option<&(String, u16)>, limit: Duration) -> Option<(String, Vec<String>)> {
    for (candidate, chat, list) in shapes(url) {
        if shape.is_some_and(|declared| declared != candidate) {
            continue;
        }
        let endpoint = http::endpoint(&list).ok()?;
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
        return Some((chat, served));
    }
    None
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

/// The context `model` is served with, from the OpenAI model list of the service at `chat_url`; `None` when the
/// service does not say (Ollama and llama-server list no `max_model_len`) or does not answer in time.
pub async fn context_window(chat_url: &str, model: &str, via: Option<&(String, u16)>) -> Option<usize> {
    let [(_, _, list), _] = shapes(chat_url);
    let endpoint = http::endpoint(&list).ok()?;
    let report = async {
        let mut response = http::get(&endpoint, via).await.ok()?;
        let body = response.all().await.ok()?;
        (response.status == 200).then_some(body)
    };
    context_of(&tokio::time::timeout(PROBE_LIMIT, report).await.ok().flatten()?, model)
}

/// `max_model_len` of `model` in a `/v1/models` answer, as extensa and vLLM report it, or OpenRouter's `context_length`.
fn context_of(body: &[u8], model: &str) -> Option<usize> {
    let value: Value = serde_json::from_slice(body).ok()?;
    let served = value["data"].as_array()?.iter().find(|served| served["id"] == model)?;
    usize::try_from(served["max_model_len"].as_u64().or_else(|| served["context_length"].as_u64())?).ok()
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
    fn reads_the_context_a_model_is_served_with() {
        let body = br#"{"object":"list","data":[{"id":"gemma-4-26b-a4b"},{"id":"qwen4-35b-a3b","max_model_len":131072}]}"#;

        let (served, unsaid, absent) = (context_of(body, "qwen4-35b-a3b"), context_of(body, "gemma-4-26b-a4b"), context_of(body, "other"));

        assert_eq!((served, unsaid, absent), (Some(131072), None, None));
        assert_eq!(context_of(br#"{"data":[{"id":"z-ai/glm-5.3","context_length":1048576}]}"#, "z-ai/glm-5.3"), Some(1048576));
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
        assert_eq!(base_of("http://10.0.0.5:9000/api/chat"), "http://10.0.0.5:9000");
        assert_eq!(name_of("http://10.0.0.5:9000/v1/chat/completions"), "10.0.0.5:9000");
        assert_eq!(name_of("https://models.example.com/"), "models.example.com");
        assert_eq!(name_for("http://100.100.151.8:8087/v1/chat/completions"), "extensa");
        assert_eq!(name_for("http://10.0.0.5:9000"), "10.0.0.5:9000");
    }
}
