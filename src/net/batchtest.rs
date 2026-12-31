//! Testing a whole group of configs at once.
//!
//! The per-config test (`conn_test_config`) brings a full chain up through the
//! supervisor, measures, and tears it down — one server at a time, a process
//! spawn each. For a subscription of fifty servers that is minutes.
//!
//! Every Xray-only config can instead be loaded into **one** Xray process: one
//! SOCKS inbound and one outbound per server, routed pairwise. Then all of them
//! are measured concurrently through their own inbound. This is what v2rayN
//! does, and it turns minutes into seconds. It also runs beside a live
//! connection rather than replacing it, because it never touches the
//! supervisor.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::config::xray;
use crate::engine::logbus::LogBus;
use crate::engine::ports::{PortAllocator, PortWish};
use crate::engine::supervisor::LinkSpec;
use crate::engine::{modifiers, process, EngineId, EngineSpec};
use crate::error::Result;

/// Servers measured at the same time. High enough that a group of fifty takes a
/// few rounds, low enough not to saturate a slow uplink and inflate every number.
const CONCURRENCY: usize = 12;

/// One config to test, keyed by the UI's own config id.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchItem {
    pub id: String,
    pub link: LinkSpec,
}

/// Emitted as `test:result` the moment each server is measured.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchResult {
    pub id: String,
    pub ms: Option<u32>,
    pub connect_ms: Option<u32>,
    pub error: Option<String>,
}

/// Rename every tag in one rendered config so it cannot collide with another's.
fn suffix_outbounds(rendered: &Value, n: usize) -> Vec<Value> {
    let mut out = Vec::new();
    for ob in rendered["outbounds"].as_array().into_iter().flatten() {
        let tag = ob["tag"].as_str().unwrap_or_default();
        // Shared plumbing, added once for the whole merged config.
        if matches!(tag, "direct" | "block" | "api") {
            continue;
        }
        let mut ob = ob.clone();
        ob["tag"] = format!("{tag}-{n}").into();
        if let Some(dp) = ob["streamSettings"]["sockopt"]["dialerProxy"].as_str() {
            let renamed = format!("{dp}-{n}");
            ob["streamSettings"]["sockopt"]["dialerProxy"] = renamed.into();
        }
        out.push(ob);
    }
    out
}

pub type OnResult = Arc<dyn Fn(BatchResult) + Send + Sync>;

/// Measure every item, calling `on_result` as each finishes.
///
/// Items that fail to render (bad parameters) are reported as `None` straight
/// away rather than failing the batch. One server Xray rejects at load time
/// would stop the shared process from starting at all, so a group that fails
/// to start is split in half and each half retried — the bad config ends up
/// alone and reported as failed, and everything else still gets a number.
pub fn run(
    items: Vec<BatchItem>,
    xray_bin: std::path::PathBuf,
    run_dir: std::path::PathBuf,
    logs: LogBus,
    on_result: OnResult,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>> {
    Box::pin(async move {
        if items.is_empty() {
            return;
        }
        let started = attempt(items.clone(), &xray_bin, &run_dir, &logs, on_result.clone()).await;
        if started {
            return;
        }
        if items.len() == 1 {
            on_result(BatchResult { id: items[0].id.clone(), ms: None, connect_ms: None, error: Some("Xray could not start this profile. Check the core logs.".into()) });
            return;
        }
        let mut first = items;
        let second = first.split_off(first.len() / 2);
        run(first, xray_bin.clone(), run_dir.clone(), logs.clone(), on_result.clone()).await;
        run(second, xray_bin, run_dir, logs, on_result).await;
    })
}

/// One shared Xray for `items`. False when the process would not come up, in
/// which case nothing has been reported for the rendered items yet.
async fn attempt(
    items: Vec<BatchItem>,
    xray_bin: &std::path::Path,
    run_dir: &std::path::Path,
    logs: &LogBus,
    on_result: OnResult,
) -> bool {
    let alloc = PortAllocator::new();
    let mut inbounds = Vec::new();
    let mut outbounds = Vec::new();
    let mut rules = Vec::new();
    let mut live = Vec::new();

    for (n, item) in items.into_iter().enumerate() {
        let rendered = (|| -> Result<(Value, crate::engine::ports::PortLease)> {
            let mut spec = EngineSpec {
                engine: EngineId::Xray,
                protocol: item.link.protocol,
                params: item.link.params.clone(),
                modifiers: item.link.modifiers.clone(),
                upstream: None,
            };
            modifiers::apply_all(&mut spec)?;
            let lease = alloc.lease(PortWish::Ephemeral, PortWish::None, PortWish::None)?;
            Ok((xray::build(&spec, &lease, "warning")?.json, lease))
        })();

        match rendered {
            Ok((json, lease)) => {
                let mut inbound = json["inbounds"][0].clone();
                inbound["tag"] = format!("in-{n}").into();
                inbound["settings"]["udp"] = false.into();
                inbounds.push(inbound);
                outbounds.extend(suffix_outbounds(&json, n));
                rules.push(json!({
                    "type": "field",
                    "inboundTag": [format!("in-{n}")],
                    "outboundTag": format!("proxy-{n}")
                }));
                live.push((item.id, lease));
            }
            Err(error) => on_result(BatchResult { id: item.id, ms: None, connect_ms: None, error: Some(error.to_string()) }),
        }
    }

    if live.is_empty() {
        return true;
    }

    outbounds.push(json!({ "tag": "direct", "protocol": "freedom" }));
    outbounds.push(json!({ "tag": "block", "protocol": "blackhole" }));
    let config = json!({
        "log": { "loglevel": "warning" },
        "inbounds": inbounds,
        "outbounds": outbounds,
        "routing": { "rules": rules }
    });

    let path = run_dir.join(format!("xray-batch-{}.json", uuid::Uuid::new_v4()));
    let written = std::fs::create_dir_all(run_dir)
        .and_then(|_| std::fs::write(&path, serde_json::to_vec(&config).unwrap_or_default()));
    if written.is_err() {
        return false;
    }

    let args = vec!["run".to_string(), "-c".to_string(), path.display().to_string()];
    let Ok(mut spawned) = process::spawn(EngineId::Xray, xray_bin, &args, xray_bin.parent(), logs).await else {
        let _ = std::fs::remove_file(&path);
        return false;
    };

    // The last inbound opening means every one before it has too.
    let last_port = live.last().and_then(|(_, lease)| lease.socks).unwrap_or_default();
    let ready = tokio::select! {
        _ = spawned.child.wait() => false,
        result = process::wait_for_port(EngineId::Xray, last_port, 8000) => result.is_ok(),
    };

    if ready {
        let gate = Arc::new(tokio::sync::Semaphore::new(CONCURRENCY));
        let mut set = tokio::task::JoinSet::new();
        for (id, lease) in live {
            let gate = gate.clone();
            let on_result = on_result.clone();
            set.spawn(async move {
                let _permit = gate.acquire().await;
                let port = lease.socks.expect("batch probe leased a SOCKS port");
                let (ms, connect_ms, error) = match crate::net::latency::through_proxy(port, 1).await {
                    Ok(result) => (result.ms, result.connect_ms, None),
                    Err(error) => (None, None, Some(error.to_string())),
                };
                on_result(BatchResult { id, ms, connect_ms, error });
            });
        }
        while set.join_next().await.is_some() {}
    }

    let _ = process::stop(spawned.child, EngineId::Xray, logs).await;
    // The config holds every server's credentials.
    let _ = std::fs::remove_file(&path);
    ready
}
