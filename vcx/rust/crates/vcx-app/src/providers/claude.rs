use crate::quota::{CACHE_LIFE, Line, NO_WINDOW, Quota, READING, Sources, account_name, line};
use serde_json::Value;
use std::path::Path;
use vcx_agents::claude::usage;
use vcx_config::{Account, Provider};

pub(crate) struct Own;

fn accounts<'a>(sources: &Sources<'a>) -> impl Iterator<Item = &'a Account> + use<'a> {
    sources.accounts.iter().filter(|account| account.provider == Provider::Claude)
}

fn whole(rate: &Value) -> bool {
    ["primary", "secondary"].iter().all(|key| rate.get(*key).is_some())
}

/// The usage the keychain login reports is another account's: an account on a token shows only what its own turns
/// reported.
fn on_token(sources: &Sources, account: &Account) -> bool {
    sources.settings.account_token_ending(&account.id).is_some()
}

/// The sessions' last shared read.
fn shared(sources: &Sources, account: &Account) -> Line {
    let name = account_name(account);
    match vcx_config::usage::read(sources.state, &account.id) {
        Some((rate, _)) => line(&name, &rate, sources.now),
        None if on_token(sources, account) => Line::new(&name, NO_WINDOW, NO_WINDOW),
        None => Line::new(&name, READING, ""),
    }
}

/// A shared read younger than `CACHE_LIFE` and holding both windows stands for the endpoint, which answers HTTP 429
/// when polled; a fresh read is shared back, and a failed one falls back on the last shared read.
async fn asked(sources: &Sources<'_>, account: &Account) -> Line {
    let known = vcx_config::usage::read(sources.state, &account.id);
    if on_token(sources, account) || known.as_ref().is_some_and(|(rate, at)| sources.now - at < CACHE_LIFE.as_secs_f64() && whole(rate)) {
        return shared(sources, account);
    }
    let name = account_name(account);
    let reported = usage::read_usage(account.home.as_deref().map(Path::new), &sources.home.join(account.provider.facts().home)).await;
    match (reported.and_then(|reported| usage::rate_limits(&reported)), known) {
        (Ok(rate), _) => {
            vcx_config::usage::record(sources.state, &account.id, &rate, sources.now);
            line(&name, &rate, sources.now)
        }
        (Err(_), Some((rate, _))) => line(&name, &rate, sources.now),
        (Err(problem), None) => Line::new(&name, problem.replace("Usage unavailable: ", ""), ""),
    }
}

impl Quota for Own {
    fn quick(&self, sources: &Sources) -> Vec<Line> {
        accounts(sources).map(|account| shared(sources, account).of(&account.id)).collect()
    }

    fn read(&self, sources: &Sources) -> Vec<Line> {
        let Ok(runtime) = tokio::runtime::Builder::new_current_thread().enable_all().build() else { return Vec::new() };
        runtime.block_on(async {
            let mut lines = Vec::new();
            for account in accounts(sources) {
                lines.push(asked(sources, account).await.of(&account.id));
            }
            lines
        })
    }
}
