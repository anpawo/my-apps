//! What his settings hold for Qwen: its endpoint, proxy, model and the servers he added.

use crate::json::Json;
use crate::provider::Servers;
use crate::settings::Settings;

pub const URL: &str = "http://100.100.151.8:8087/v1/chat/completions";
pub const PROXY: &str = "socks5h://127.0.0.1:1056";
pub const MODEL: &str = "qwen4-35b-a3b";
/// The PC's models and the server each is on: Qwen4 35B A3B NVFP4 on extensa (`qwen4 start`, the default: it is the
/// one worth the PC's GPU), Qwen3.6 with MTP on llama-server, and the weaker 9B abliterated one on Ollama.
pub const PC_MODELS: [(&str, &str); 3] =
    [(MODEL, URL), ("qwen3.6-35b-a3b", "http://100.100.151.8:8080/v1/chat/completions"), ("qwen3.5-9b-abl", "http://100.100.151.8:11434/api/chat")];
/// The PC's model servers, in the order the model menu lists them: name, base URL, and the shape it answers in
/// (`openai` `/v1/models` and `/v1/chat/completions`, or `ollama` `/api/tags` and `/api/chat`). What each one serves is
/// asked of it, never kept here.
pub const PC_SERVICES: [(&str, &str, &str); 4] = [
    ("extensa", "http://100.100.151.8:8087", "openai"),
    ("llama-server", "http://100.100.151.8:8080", "openai"),
    ("gemma", "http://100.100.151.8:8090", "openai"),
    ("ollama", "http://100.100.151.8:11434", "ollama"),
];
/// The `/qwen` host: the PC through the tailnet's SOCKS (on the server of its model); the Mac runs no model.
pub const HOSTS: [(&str, &str, &str); 1] = [("pc", URL, PROXY)];

/// A hosted service: https, asked with the API key his Keychain holds for it, reached directly rather than through the
/// PC's proxy, and offering only the models listed here (OpenRouter serves 471, 18/12/2026).
pub struct Hosted {
    pub name: &'static str,
    /// Its OpenAI chat URL.
    pub url: &'static str,
    /// The Keychain service its API key is saved under (`security add-generic-password -s <it> -a <it> -w`).
    pub keychain: &'static str,
    pub models: &'static [&'static str],
}

/// The open-weight coding models he asked for on 18/12/2026, newest release of each family on OpenRouter.
pub const HOSTED: [Hosted; 1] = [Hosted {
    name: "openrouter",
    url: "https://openrouter.ai/api/v1/chat/completions",
    keychain: "vcx-openrouter",
    models: &[
        "z-ai/glm-5.3",
        "moonshotai/kimi-k3.1-pro",
        "moonshotai/kimi-k3",
        "qwen/qwen3.8-2.4t-a95b",
        "qwen/qwen3.8-27b",
        "deepseek/deepseek-v4-pro-0813",
        "deepseek/deepseek-v4.1-flash",
        "minimax/minimax-m4",
        "minimax/minimax-m3",
    ],
}];

/// The hosted service `url` is one of.
pub fn hosted(url: &str) -> Option<&'static Hosted> {
    HOSTED.iter().find(|hosted| url.trim().trim_end_matches('/').eq_ignore_ascii_case(hosted.url))
}

/// The hosted service that serves `model`.
pub fn hosted_model(model: &str) -> Option<&'static Hosted> {
    HOSTED.iter().find(|hosted| hosted.models.contains(&model))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Qwen {
    pub url: String,
    pub proxy: String,
    pub model: String,
    pub wake: bool,
    /// His own endpoints (`/qwen server add`), asked beside the PC's services for the models they serve.
    pub servers: Vec<String>,
}

impl Qwen {
    /// `pc`, or `custom` for any other endpoint.
    pub fn host(&self) -> &'static str {
        let on_pc = |name: &str| name == "pc" && PC_MODELS.iter().any(|(_, url)| *url == self.url);
        HOSTS.iter().find(|(name, url, proxy)| (*url == self.url || on_pc(name)) && *proxy == self.proxy).map_or("custom", |host| host.0)
    }
}

/// The PC server `model` is on, or the default one for a model it does not serve.
fn pc_url(model: &str) -> &'static str {
    PC_MODELS.iter().find(|(name, _)| *name == model).map_or(URL, |(_, url)| url)
}

pub(super) const SERVERS: Servers = Servers { listed: |settings| settings.qwen().servers, remove: Settings::remove_qwen_server };

/// Its endpoint, proxy, model and the servers he left enabled.
pub(super) fn start(settings: &Settings) -> Vec<String> {
    let qwen = settings.qwen();
    [qwen.url, qwen.proxy, qwen.model].into_iter().chain(settings.enabled_qwen_servers()).collect()
}

pub(super) fn page(settings: &Settings) -> serde_json::Value {
    let qwen = settings.qwen();
    serde_json::json!({"host": qwen.host(), "url": qwen.url, "proxy": qwen.proxy, "model": qwen.model, "wake": qwen.wake, "servers": qwen.servers})
}

impl Settings {
    pub fn qwen(&self) -> Qwen {
        Qwen {
            url: self.text("qwenURL", URL),
            proxy: self.text("qwenProxy", PROXY),
            model: self.text("qwenModel", MODEL),
            wake: self.get("qwenWake").and_then(Json::as_bool).unwrap_or(false),
            servers: self.get("qwenServers").and_then(Json::as_array).map(|list| list.iter().filter_map(Json::as_str).map(str::to_owned).collect()).unwrap_or_default(),
        }
    }

    /// Writes only the fields that differ, so an untouched field keeps its bytes.
    pub fn set_qwen(&mut self, qwen: &Qwen) {
        let current = self.qwen();
        if qwen.url != current.url {
            self.set("qwenURL", Json::from(qwen.url.as_str()));
        }
        if qwen.proxy != current.proxy {
            self.set("qwenProxy", Json::from(qwen.proxy.as_str()));
        }
        if qwen.model != current.model {
            self.set("qwenModel", Json::from(qwen.model.as_str()));
        }
        if qwen.wake != current.wake {
            self.set("qwenWake", Json::from(qwen.wake));
        }
        if qwen.servers != current.servers {
            self.set("qwenServers", Json::Array(qwen.servers.iter().map(|url| Json::from(url.as_str())).collect()));
        }
    }

    /// Adds `url` to his own Qwen servers; false when it is already one, so `/qwen server add` can say so.
    pub fn add_qwen_server(&mut self, url: &str) -> bool {
        let current = self.qwen();
        if current.servers.iter().any(|server| server == url) {
            return false;
        }
        let servers = current.servers.iter().cloned().chain([url.to_owned()]).collect();
        self.set_qwen(&Qwen { servers, ..current });
        true
    }

    /// Takes `url` out of his own Qwen servers; false when it is not one.
    pub fn remove_qwen_server(&mut self, url: &str) -> bool {
        let current = self.qwen();
        if !current.servers.iter().any(|server| server == url) {
            return false;
        }
        let servers = current.servers.iter().filter(|server| *server != url).cloned().collect();
        self.set_qwen(&Qwen { servers, ..current });
        true
    }

    /// Points Qwen at `pc`; returns whether the host is known.
    pub fn set_qwen_host(&mut self, host: &str) -> bool {
        let Some((_, url, proxy)) = HOSTS.iter().find(|(name, _, _)| *name == host) else { return false };
        let current = self.qwen();
        let url = if host == "pc" { pc_url(&current.model) } else { url };
        self.set_qwen(&Qwen { url: url.into(), proxy: (*proxy).into(), ..current });
        true
    }

    /// Picks `model`; Qwen moves to the hosted service or the PC server that model is on.
    pub fn set_qwen_model(&mut self, model: &str) {
        let current = self.qwen();
        let on_pc = PC_MODELS.iter().any(|(name, _)| *name == model);
        let url = match hosted_model(model) {
            Some(hosted) => hosted.url.to_owned(),
            None if on_pc && (current.host() == "pc" || hosted(&current.url).is_some()) => pc_url(model).to_owned(),
            None => current.url.clone(),
        };
        self.set_qwen(&Qwen { url, model: model.to_owned(), ..current });
    }

    /// His Qwen servers left enabled: the ones asked for the models they serve.
    pub fn enabled_qwen_servers(&self) -> Vec<String> {
        self.qwen().servers.into_iter().filter(|url| self.kept_enabled(url)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Account, Provider};

    #[test]
    fn moves_qwen_to_the_pc_server_of_the_model_picked() {
        let mut settings = Settings::parse(b"").unwrap();

        settings.set_qwen_model("qwen3.5-9b-abl");
        let small = settings.qwen();
        settings.set_qwen_model(MODEL);

        assert_eq!((small.url.as_str(), small.host()), ("http://100.100.151.8:11434/api/chat", "pc"));
        assert_eq!((settings.qwen().url.as_str(), settings.qwen().model.as_str()), (URL, MODEL));
    }

    #[test]
    fn moves_qwen_to_openrouter_for_a_hosted_model_and_back_to_the_pc() {
        let mut settings = Settings::parse(b"").unwrap();

        settings.set_qwen_model("z-ai/glm-5.3");
        let hosted = settings.qwen().url;
        settings.set_qwen_model(MODEL);

        assert_eq!(hosted, HOSTED[0].url);
        assert_eq!((settings.qwen().url.as_str(), settings.qwen().host()), (URL, "pc"));
    }

    #[test]
    fn keeps_a_custom_endpoint_when_a_model_is_picked() {
        let mut settings = Settings::parse(br#"{"qwenURL":"http:\/\/box:9000\/api\/chat"}"#).unwrap();

        settings.set_qwen_model("qwen3.5-9b-abl");

        assert_eq!((settings.qwen().url.as_str(), settings.qwen().host()), ("http://box:9000/api/chat", "custom"));
    }

    #[test]
    fn points_the_pc_host_at_the_server_of_the_current_model() {
        let mut settings = Settings::parse(br#"{"qwenURL":"http:\/\/localhost:11434\/api\/chat","qwenProxy":"","qwenModel":"qwen3.5-9b-abl"}"#).unwrap();

        settings.set_qwen_host("pc");

        assert_eq!((settings.qwen().url.as_str(), settings.qwen().proxy.as_str()), ("http://100.100.151.8:11434/api/chat", PROXY));
    }

    #[test]
    fn names_a_qwen_endpoint_off_the_pc_custom_and_refuses_a_mac_host() {
        let mut settings = Settings::default();

        assert!(settings.set_qwen_host("pc"));
        let pc = settings.qwen().host();
        settings.set_qwen(&Qwen { url: "http://localhost:11434/api/chat".into(), ..settings.qwen() });

        assert_eq!((pc, settings.qwen().host(), settings.set_qwen_host("mac")), ("pc", "custom", false));
    }

    #[test]
    fn renames_disables_and_deletes_a_qwen_server_he_added_like_an_account() {
        const SERVER: &str = "http://10.0.0.5:9000";
        let mut settings = Settings::parse(br#"{"mode":"bypass"}"#).unwrap();
        assert!(settings.add_qwen_server(SERVER));

        let changed = (settings.set_account_name(SERVER, "Lab"), settings.set_account_enabled(SERVER, false));
        let (shown, asked) = (settings.connections().pop(), settings.enabled_qwen_servers());
        let removed = (settings.remove_account(SERVER), settings.remove_account(SERVER));

        assert_eq!(changed, (true, true));
        assert_eq!(shown, Some(Account { enabled: false, ..Account::new(SERVER, "Lab", Provider::Qwen) }));
        assert!(asked.is_empty());
        assert_eq!(removed, (true, false));
        assert!(settings.qwen().servers.is_empty());
        assert_eq!(settings.page(0.0)["connections"][SERVER], serde_json::json!({}));
    }
}
