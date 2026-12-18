//! Whether Qwen can serve now: its server answers, woken when it must be, and the PC it runs on does nothing for
//! research.

use super::openai::is_openai;
use crate::background::command::{Call, Output};
use crate::background::{Failure, text, truthy};
use crate::http;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use vcx_config::Json;
use vcx_config::homes::home_directory;

const LOCAL: [&str; 3] = ["localhost", "127.0.0.1", "::1"];
const PROBE: Duration = Duration::from_secs(3);
const PROBE_STOP: Duration = Duration::from_secs(5);
const WAKE_HELPER: &str = ".local/bin/wake-pc";
const WAKE_STOP: Duration = Duration::from_secs(150);
const WOKEN_WITHIN: Duration = Duration::from_secs(60);
const WOKEN_POLL: Duration = Duration::from_secs(2);

/// The PC: its tailnet address in his Qwen URL, its ssh host, and the llama-server ports that hold its GPU. Only one
/// model fits its 6 GB, so a server awake there blocks the others.
const PC_ADDRESS: &str = "100.100.151.8";
const PC_SSH: &str = "mr-pc";
const PC_LLAMA: [(u16, &str); 3] = [(8080, "Qwen3.6"), (8090, "Gemma (the evolve loop)"), (8091, "Qwen3.6 heretic")];
const PC_CHECK_STOP: Duration = Duration::from_secs(15);
const PC_UNREADABLE: &str = "VCX could not check that the PC is free";
const PC_EXTENSA: u16 = 8087;
/// extensa serves /health on its accept thread but /metrics on the thread that generates, so while it answers a request
/// /health comes back at once and /metrics not within this many seconds (idle, it answers in milliseconds; 09/12).
const PC_METRICS_SECONDS: u8 = 2;

/// Returns once Qwen can serve the endpoint of his settings.
pub(super) fn ready(settings: &Json) -> Result<(), Failure> {
    let helper = home_directory().join(WAKE_HELPER);
    let mut run = |command: &[String], limit| Call { limit: Some(limit), ..Call::new(command) }.run();
    Machine { run: &mut run, sleep: &std::thread::sleep, helper }.ready(settings)
}

/// What the checks run their commands with.
struct Machine<'a> {
    run: &'a mut dyn FnMut(&[String], Duration) -> Result<Output, Failure>,
    sleep: &'a dyn Fn(Duration),
    helper: PathBuf,
}

/// `curl` on `url` through his proxy, given up on after `limit`.
pub(super) fn curl(settings: &Json, url: &str, limit: Duration) -> Result<Vec<String>, Failure> {
    address(url)?;
    let limit = limit.as_secs().to_string();
    let mut command = ["/usr/bin/curl", "--silent", "--show-error", "--fail-with-body", "--max-time", &limit].map(str::to_owned).to_vec();
    let proxy = text(settings, "qwenProxy").unwrap_or_default();
    if http::proxy(proxy).map_err(|_| Failure::Failed("Invalid Qwen proxy.".into()))?.is_some() {
        command.extend(["--proxy".to_owned(), proxy.to_owned()]);
    }
    command.push(url.to_owned());
    Ok(command)
}

pub(super) fn url(settings: &Json) -> &str {
    text(settings, "qwenURL").unwrap_or_default()
}

/// Where the authority of a URL starts and ends.
fn authority(url: &str) -> Option<(usize, usize)> {
    let start = ["http://", "https://"].iter().find(|scheme| url.get(..scheme.len()).is_some_and(|start| start.eq_ignore_ascii_case(scheme)))?.len();
    let end = url[start..].find(['/', '?', '#']).map_or(url.len(), |end| start + end);
    Some((start, end))
}

/// The host a URL names, and its port where it says one.
fn address(url: &str) -> Result<http::Endpoint, Failure> {
    let invalid = || Failure::Failed("Invalid Qwen endpoint.".into());
    let (start, end) = authority(url).ok_or_else(invalid)?;
    if url[start..end].contains('@') {
        return Err(invalid());
    }
    http::endpoint(&format!("http://{}", &url[start..end])).map_err(|_| invalid())
}

fn unavailable<T>(reason: &str) -> Result<T, Failure> {
    Err(Failure::Unavailable(reason.to_owned()))
}

fn busy(reason: &str) -> Failure {
    Failure::Busy(format!("Qwen is not used: {reason}, so the PC stays free for research."))
}

impl Machine<'_> {
    fn ready(&mut self, settings: &Json) -> Result<(), Failure> {
        // A hosted service answers for itself, and a turn on it says so when it does not.
        if vcx_config::provider::qwen::hosted(url(settings)).is_some() {
            return Ok(());
        }
        self.reach(settings)?;
        self.pc_busy(url(settings))?.map_or(Ok(()), |reason| Err(busy(&reason)))
    }

    fn succeeds(&mut self, command: &[String], limit: Duration) -> Result<bool, Failure> {
        (self.run)(command, limit).map(|output| output.status == 0)
    }

    fn reach(&mut self, settings: &Json) -> Result<(), Failure> {
        let url = url(settings);
        let endpoint = address(url)?;
        // llama-server serves no /api/tags; its /health answers while the model sleeps.
        let route = if is_openai(url) { "/health" } else { "/api/tags" };
        let server = authority(url).map_or(url, |(_, end)| &url[..end]);
        let probe = curl(settings, &format!("{server}{route}"), PROBE)?;
        if self.succeeds(&probe, PROBE_STOP)? {
            return Ok(());
        }
        if LOCAL.iter().any(|local| endpoint.host.eq_ignore_ascii_case(local)) {
            return unavailable("The local Qwen server is unavailable.");
        }
        if endpoint.host == PC_ADDRESS {
            // A PC that answers ssh is on: its Qwen server is stopped or cannot load (another model holds the GPU),
            // which waking it would not change.
            match self.pc_busy(url)?.as_deref() {
                Some(PC_UNREADABLE) => {}
                Some(reason) => return Err(busy(reason)),
                None => return unavailable("Qwen is unavailable: the PC is on, but its Qwen server is stopped."),
            }
        }
        if !truthy(settings.get("qwenWake")) {
            return unavailable("Qwen is unavailable. Automatic Windows wake is disabled.");
        }
        self.wake(&probe)
    }

    fn wake(&mut self, probe: &[String]) -> Result<(), Failure> {
        if !self.helper.is_file() {
            return unavailable("Qwen is unavailable and the Windows wake helper is missing.");
        }
        let wake = ["/opt/homebrew/bin/python3".to_owned(), self.helper.to_string_lossy().into_owned()];
        if !self.succeeds(&wake, WAKE_STOP)? {
            return unavailable("The Windows wake request failed. Check the Freebox wake setup.");
        }
        let until = Instant::now() + WOKEN_WITHIN;
        while Instant::now() < until {
            if self.succeeds(probe, PROBE_STOP)? {
                return Ok(());
            }
            (self.sleep)(WOKEN_POLL);
        }
        unavailable("Windows was sent a wake request, but Qwen did not become ready.")
    }

    /// Why the PC is not fully free for a VCX Qwen request; one that cannot be read counts as busy.
    fn pc_busy(&mut self, url: &str) -> Result<Option<String>, Failure> {
        let endpoint = address(url)?;
        if endpoint.host != PC_ADDRESS {
            return Ok(None);
        }
        let command = ["/usr/bin/ssh", "-o", "BatchMode=yes", "-o", "ConnectTimeout=5", PC_SSH, &pc_check()].map(str::to_owned);
        let output = (self.run)(&command, PC_CHECK_STOP)?;
        let printed = String::from_utf8_lossy(&output.out);
        let report = Report::read(&printed).filter(|_| output.status == 0);
        Ok(report.map_or_else(|| Some(PC_UNREADABLE.to_owned()), |report| report.busy(is_openai(url).then_some(endpoint.port))))
    }
}

/// Prints how many benchmarks run, then what each model server of the PC says, a line each.
fn pc_check() -> String {
    let ask = |address: String, seconds: u8| format!("curl -s -m {seconds} http://127.0.0.1:{address} | tr -d '\\n'; echo");
    let ports = PC_LLAMA.map(|(port, _)| port.to_string()).join(" ");
    let quick = 2;
    let parts = [
        "ps -eo args | grep -E '[/]srv/bench/|[b]ench[.]sh' | grep -v 'extensa serve' | wc -l".to_owned(),
        format!("for p in {ports}; do {}; {}; done", ask("$p/props".into(), quick), ask("$p/slots".into(), quick)),
        ask("11434/api/ps".into(), quick),
        ask(format!("{PC_EXTENSA}/health"), quick),
        ask(format!("{PC_EXTENSA}/metrics"), PC_METRICS_SECONDS),
    ];
    parts.join("; ")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Llama {
    Off,
    Asleep,
    Idle,
    /// Answering, or loading a model onto the GPU.
    Busy,
}

/// From a llama-server's /props and /slots.
fn llama(props: &str, slots: &str) -> Llama {
    if props.trim().is_empty() {
        return Llama::Off;
    }
    let Some(props) = Json::loads_text(props).ok().filter(|props| props.get("error").is_none()) else { return Llama::Busy };
    if truthy(props.get("is_sleeping")) {
        return Llama::Asleep;
    }
    let slots = Json::loads_text(slots).ok();
    let idle = slots.as_ref().and_then(Json::as_array).is_some_and(|slots| !slots.iter().any(|slot| truthy(slot.get("is_processing"))));
    if idle { Llama::Idle } else { Llama::Busy }
}

/// What `pc_check` printed.
struct Report<'a> {
    benchmarks: u64,
    llama: Vec<Llama>,
    ollama: &'a str,
    health: &'a str,
    metrics: &'a str,
}

impl<'a> Report<'a> {
    fn read(printed: &'a str) -> Option<Self> {
        let mut lines = printed.split('\n');
        let benchmarks = lines.next()?.trim().parse().ok()?;
        let llama = PC_LLAMA.iter().map(|_| Some(llama(lines.next()?, lines.next()?))).collect::<Option<_>>()?;
        Some(Self { benchmarks, llama, ollama: lines.next()?, health: lines.next()?, metrics: lines.next()? })
    }

    /// `target` is the port of an OpenAI server; none for Ollama's.
    fn busy(&self, target: Option<u16>) -> Option<String> {
        if self.benchmarks > 0 {
            return Some("a benchmark runs on the PC".into());
        }
        for ((port, name), state) in PC_LLAMA.iter().zip(&self.llama) {
            match state {
                Llama::Busy if target == Some(*port) => return Some(format!("{name} is answering another request")),
                Llama::Idle | Llama::Busy if target != Some(*port) => return Some(format!("{name} holds the GPU")),
                _ => {}
            }
        }
        if target.is_some() && self.ollama.contains("\"name\"") {
            return Some("ollama holds a model on the GPU".into());
        }
        let answering = target == Some(PC_EXTENSA) && !self.health.trim().is_empty() && self.metrics.trim().is_empty();
        answering.then(|| "Qwen4 is answering another request".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PC_QWEN: &str = "http://100.100.151.8:8080/v1/chat/completions";
    const OTHER_OLLAMA: &str = "http://192.0.2.1:11434/api/chat";
    const OFF: (&str, &str) = ("", "");
    const ASLEEP: (&str, &str) = (r#"{"is_sleeping":true}"#, "");
    const IDLE: (&str, &str) = (r#"{"is_sleeping":false}"#, r#"[{"id":0,"is_processing":false}]"#);
    const WORKING: (&str, &str) = (r#"{"is_sleeping":false}"#, r#"[{"id":0,"is_processing":true}]"#);
    const LOADING: (&str, &str) = (r#"{"error":{"code":503,"message":"Loading model"}}"#, "");
    const EMPTY_OLLAMA: &str = r#"{"models":[]}"#;

    fn settings(url: &str, wakes: bool) -> Json {
        Json::from([("qwenURL", url.into()), ("qwenProxy", "".into()), ("qwenWake", wakes.into())])
    }

    fn printed(benchmarks: u8, llama: [(&str, &str); 3], ollama: &str, extensa: (&str, &str)) -> String {
        let servers = llama.map(|(props, slots)| format!("{props}\n{slots}")).join("\n");
        format!("       {benchmarks}\n{servers}\n{ollama}\n{}\n{}\n", extensa.0, extensa.1)
    }

    fn exits(status: i32, printed: &str) -> Output {
        Output { status, out: printed.as_bytes().to_vec(), err: Vec::new() }
    }

    /// What `ready` gives when its commands end as `answers`, and those it ran.
    fn ensured(settings: &Json, helper: &str, answers: Vec<Output>) -> (Result<(), Failure>, Vec<Vec<String>>) {
        let (mut answers, mut commands) = (answers.into_iter(), Vec::new());
        let mut run = |command: &[String], _| {
            commands.push(command.to_vec());
            Ok(answers.next().expect("one more command than expected"))
        };
        let outcome = Machine { run: &mut run, sleep: &|_| {}, helper: helper.into() }.ready(settings);
        (outcome, commands)
    }

    fn pc_busy(url: &str, output: Output) -> Option<String> {
        let mut output = Some(output);
        let mut run = |_: &[String], _| Ok(output.take().unwrap());
        Machine { run: &mut run, sleep: &|_| {}, helper: PathBuf::new() }.pc_busy(url).unwrap()
    }

    #[test]
    fn wakes_the_pc_only_when_its_server_does_not_answer() {
        let (helper, settings) = ("/bin/sh", settings(OTHER_OLLAMA, true));

        let (woken, commands) = ensured(&settings, helper, vec![exits(1, ""), exits(0, ""), exits(0, "")]);
        let (answering, probes) = ensured(&settings, helper, vec![exits(0, "")]);

        assert_eq!((woken, answering, probes.len()), (Ok(()), Ok(()), 1));
        assert_eq!(commands[1], ["/opt/homebrew/bin/python3", helper]);
        assert_eq!(commands[2], commands[0]);
        assert_eq!(commands[0].last().unwrap(), "http://192.0.2.1:11434/api/tags");
    }

    #[test]
    fn never_wakes_for_a_local_server_nor_without_his_opt_in() {
        let (local, local_commands) = ensured(&settings("http://127.0.0.1:11434/api/chat", true), "/bin/sh", vec![exits(7, "")]);
        let (off, off_commands) = ensured(&settings(OTHER_OLLAMA, false), "/bin/sh", vec![exits(7, "")]);
        let (helpless, _) = ensured(&settings(OTHER_OLLAMA, true), "/no/helper", vec![exits(7, "")]);

        assert_eq!(local, unavailable("The local Qwen server is unavailable."));
        assert_eq!(off, unavailable("Qwen is unavailable. Automatic Windows wake is disabled."));
        assert_eq!(helpless, unavailable("Qwen is unavailable and the Windows wake helper is missing."));
        assert_eq!((local_commands.len(), off_commands.len()), (1, 1));
    }

    #[test]
    fn probes_a_llama_server_on_its_health_route() {
        let (_, commands) = ensured(&settings("http://192.0.2.1:8080/v1/chat/completions?x=1", false), "", vec![exits(0, "")]);

        assert_eq!(commands, [["/usr/bin/curl", "--silent", "--show-error", "--fail-with-body", "--max-time", "3", "http://192.0.2.1:8080/health"]]);
    }

    #[test]
    fn a_pc_whose_other_models_sleep_or_are_off_is_free() {
        let reasons = [ASLEEP, IDLE, OFF].map(|qwen| pc_busy(PC_QWEN, exits(0, &printed(0, [qwen, ASLEEP, OFF], EMPTY_OLLAMA, OFF))));

        assert_eq!(reasons, [None, None, None]);
    }

    #[test]
    fn a_pc_is_busy_with_a_benchmark_a_research_model_or_another_request() {
        let holds = |llama, ollama| exits(0, &printed(0, llama, ollama, OFF));
        let outputs = [
            exits(0, &printed(1, [OFF; 3], EMPTY_OLLAMA, OFF)), holds([OFF, IDLE, OFF], EMPTY_OLLAMA), holds([OFF, OFF, LOADING], EMPTY_OLLAMA), holds([WORKING, OFF, OFF], EMPTY_OLLAMA),
            holds([OFF; 3], r#"{"models":[{"name":"qwen3.5-9b-abl"}]}"#), exits(255, ""),
        ];

        let reasons = outputs.map(|output| pc_busy(PC_QWEN, output).unwrap());

        assert_eq!(reasons, [
            "a benchmark runs on the PC", "Gemma (the evolve loop) holds the GPU", "Qwen3.6 heretic holds the GPU", "Qwen3.6 is answering another request",
            "ollama holds a model on the GPU", PC_UNREADABLE,
        ]);
    }

    #[test]
    fn qwen4_is_busy_while_extensa_answers_its_health_but_not_its_metrics() {
        const HEALTH: &str = r#"{"status":"ok","sleeping":false}"#;
        let url = "http://100.100.151.8:8087/v1/chat/completions";

        let reasons = [(HEALTH, ""), (HEALTH, r#"{"status":"awake"}"#), OFF].map(|extensa| pc_busy(url, exits(0, &printed(0, [OFF; 3], EMPTY_OLLAMA, extensa))));

        assert_eq!(reasons, [Some("Qwen4 is answering another request".into()), None, None]);
    }

    #[test]
    fn a_model_on_the_pcs_ollama_needs_every_llama_server_asleep() {
        let reason = pc_busy("http://100.100.151.8:11434/api/chat", exits(0, &printed(0, [IDLE, OFF, OFF], EMPTY_OLLAMA, OFF)));

        assert_eq!(reason.as_deref(), Some("Qwen3.6 holds the GPU"));
    }

    #[test]
    fn a_pc_that_answers_ssh_is_told_busy_or_stopped_and_never_woken() {
        let down = |gemma| vec![exits(7, ""), exits(0, &printed(0, [OFF, gemma, OFF], EMPTY_OLLAMA, OFF))];

        let (held, _) = ensured(&settings(PC_QWEN, true), "/bin/sh", down(IDLE));
        let (stopped, _) = ensured(&settings(PC_QWEN, true), "/bin/sh", down(OFF));
        let (answering, _) = ensured(&settings(PC_QWEN, true), "/bin/sh", vec![exits(0, ""), exits(0, &printed(2, [OFF; 3], EMPTY_OLLAMA, OFF))]);

        assert_eq!(held, Err(Failure::Busy("Qwen is not used: Gemma (the evolve loop) holds the GPU, so the PC stays free for research.".into())));
        assert_eq!(stopped, unavailable("Qwen is unavailable: the PC is on, but its Qwen server is stopped."));
        assert_eq!(answering, Err(Failure::Busy("Qwen is not used: a benchmark runs on the PC, so the PC stays free for research.".into())));
    }

    #[test]
    fn refuses_an_endpoint_or_a_proxy_it_cannot_ask() {
        let endpoints = ["ftp://host/api/chat", "http://user:pass@host/api/chat", "http://", ""].map(|url| ensured(&settings(url, false), "", Vec::new()).0);
        let proxied = Json::from([("qwenURL", OTHER_OLLAMA.into()), ("qwenProxy", "http://127.0.0.1:1".into())]);

        assert_eq!(endpoints, [(); 4].map(|()| Err(Failure::Failed("Invalid Qwen endpoint.".into()))));
        assert_eq!(curl(&proxied, OTHER_OLLAMA, PROBE), Err(Failure::Failed("Invalid Qwen proxy.".into())));
    }
}
