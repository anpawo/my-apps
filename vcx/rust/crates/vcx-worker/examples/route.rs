//! Runs the project router on real prompts, for the router evaluation (reports/router-eval/).
//! Reads JSON lines `{"id": …, "prompts": ["first", "later", …]}` on stdin and writes `{"id", "route", "ms"}` lines.
//! `VCX_ROUTER` replaces Haiku's command (space-separated), `VCX_ROUTE_JOBS` sets how many run at once.

use serde_json::{Value, json};
use std::io::BufRead;
use std::sync::Arc;
use std::time::Instant;
use tokio::sync::Semaphore;
use vcx_worker::{project, provider};

const DEFAULT_JOBS: usize = 6;

fn main() {
    let router: Vec<String> = std::env::var("VCX_ROUTER").map_or_else(|_| project::ROUTER.map(str::to_owned).to_vec(), |text| text.split(' ').map(str::to_owned).collect());
    let jobs = std::env::var("VCX_ROUTE_JOBS").ok().and_then(|text| text.parse().ok()).unwrap_or(DEFAULT_JOBS);
    let cases: Vec<Value> = std::io::stdin().lock().lines().map_while(Result::ok).filter_map(|line| serde_json::from_str(&line).ok()).collect();
    let home = vcx_config::homes::home_directory();
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let local = tokio::task::LocalSet::new();
    local.block_on(&runtime, async move {
        let (account, slots) = (provider::built_in("claude"), Arc::new(Semaphore::new(jobs)));
        let mut running = Vec::new();
        for case in cases {
            let (router, account, home, slots) = (router.clone(), account.clone(), home.clone(), Arc::clone(&slots));
            running.push(tokio::task::spawn_local(async move {
                let _slot = slots.acquire().await.unwrap();
                let prompts: Vec<String> = case["prompts"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_owned).collect();
                let started = Instant::now();
                let route = project::route(&router, &prompts, &account, &home).await.ok().flatten();
                println!("{}", json!({"id": case["id"], "route": route, "ms": started.elapsed().as_millis()}));
            }));
        }
        for task in running {
            let _ = task.await;
        }
    });
}
