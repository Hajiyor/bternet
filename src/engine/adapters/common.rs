//! Shared adapter plumbing.
//!
//! Thirteen adapters doing "write config to a temp file, spawn, wait for the
//! port, register the child" thirteen times would be thirteen places to get the
//! process bookkeeping wrong. This module holds that sequence once.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use parking_lot::Mutex;
use tokio::process::Child;

use crate::engine::ports::PortLease;
use crate::engine::process;
use crate::engine::{
    EngineHandle, EngineId, EngineSpec, RenderedConfig, RunCtx, UpstreamKind, UpstreamProxy,
};
use crate::error::{Error, Result};

/// How long a core gets to open its inbound before we call it a failure.
///
/// DNS tunnels are slow to establish by nature — the design's own DNSTT card is
/// tagged "slow, always" — so the budget is generous rather than snappy.
pub const READY_TIMEOUT_MS: u64 = 15_000;
pub const READY_TIMEOUT_SLOW_MS: u64 = 45_000;

// ---------------------------------------------------------------------------
// Child process table
// ---------------------------------------------------------------------------

/// Live children, keyed by instance id.
///
/// `EngineHandle` is `Clone` and crosses await points, so it cannot own a
/// `Child`. The handle carries the uuid; the child lives here.
static CHILDREN: once_cell::sync::Lazy<Arc<Mutex<HashMap<uuid::Uuid, (Child, PathBuf)>>>> =
    once_cell::sync::Lazy::new(|| Arc::new(Mutex::new(HashMap::new())));

/// Stop a handle's process. Safe to call twice — the second call finds nothing
/// and returns Ok, which is what `Engine::stop`'s idempotency requires.
pub fn handle_running(handle: &EngineHandle) -> bool {
    CHILDREN
        .lock()
        .get_mut(&handle.instance)
        .is_some_and(|(child, _)| matches!(child.try_wait(), Ok(None)))
}

pub async fn stop_handle(handle: &EngineHandle, ctx: &RunCtx) -> Result<()> {
    let child = CHILDREN.lock().remove(&handle.instance);
    match child {
        Some((child, path)) => {
            let stopped = process::stop(child, handle.engine, &ctx.logs).await;
            let _ = std::fs::remove_file(path);
            stopped
        }
        None => Ok(()),
    }
}

// ---------------------------------------------------------------------------
// Config files
// ---------------------------------------------------------------------------

/// Write a rendered config into the run directory.
///
/// Files are named by instance id so two links of the same engine (a chained
/// Xray, say) never overwrite each other.
pub fn write_config(ctx: &RunCtx, instance: uuid::Uuid, cfg: &RenderedConfig) -> Result<PathBuf> {
    std::fs::create_dir_all(&ctx.run_dir)?;
    let path = ctx.run_dir.join(format!(
        "{}-{}.{}",
        cfg.engine.slug(),
        instance,
        cfg.extension
    ));
    std::fs::write(&path, &cfg.body)?;
    Ok(path)
}

// ---------------------------------------------------------------------------
// The standard start sequence
// ---------------------------------------------------------------------------

/// Write the config, spawn the binary, wait for the inbound, return a handle.
///
/// `arg_builder` turns the config path into the core's argv, because every core
/// disagrees about it: Xray wants `-c <path>`, sing-box wants `run -c <path>`,
/// OpenVPN wants `--config <path>`.
pub async fn spawn_with_config<F>(
    engine: EngineId,
    cfg: RenderedConfig,
    lease: PortLease,
    ctx: RunCtx,
    ready_timeout_ms: u64,
    arg_builder: F,
) -> Result<EngineHandle>
where
    F: FnOnce(&PathBuf) -> Vec<String>,
{
    let instance = uuid::Uuid::new_v4();
    let program = ctx.binaries.require(engine)?;

    let path = write_config(&ctx, instance, &cfg)?;
    let mut args = arg_builder(&path);
    args.extend(cfg.args.iter().cloned());

    let workdir = program.parent().map(|p| p.to_path_buf());
    let mut logs = ctx.logs.subscribe();
    let mut spawned =
        match process::spawn(engine, &program, &args, workdir.as_deref(), &ctx.logs).await {
            Ok(spawned) => spawned,
            Err(error) => {
                let _ = std::fs::remove_file(&path);
                return Err(error);
            }
        };

    // Readiness is "the port accepts", not "the log said ready" — see
    // `process::wait_for_port` for why.
    if let Some(exposed) = &cfg.exposes {
        let ready = tokio::select! {
            status = spawned.child.wait() => Err(Error::StartupFailed {
                engine,
                reason: status.map_or_else(|error| error.to_string(), |status| status.to_string()),
            }),
            ready = process::wait_for_port(engine, exposed.port, ready_timeout_ms) => ready,
        };
        match ready {
            Ok(()) => {}
            Err(e) => {
                // Do not leave the half-started core running.
                let _ = process::stop(spawned.child, engine, &ctx.logs).await;
                let _ = std::fs::remove_file(&path);
                return Err(e);
            }
        }
    } else if engine == EngineId::OpenVpn {
        let initialized = async {
            loop {
                match logs.recv().await {
                    Ok(line)
                        if line.tag == EngineId::OpenVpn.slug()
                            && line.text.contains("Initialization Sequence Completed") =>
                    {
                        return Ok(())
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => {
                        return Err(Error::Other("OpenVPN log stream closed".into()))
                    }
                    _ => {}
                }
            }
        };
        let ready = tokio::select! {
            status = spawned.child.wait() => Err(Error::StartupFailed {
                engine,
                reason: status.map_or_else(|error| error.to_string(), |status| status.to_string()),
            }),
            state = tokio::time::timeout(std::time::Duration::from_millis(ready_timeout_ms), initialized) =>
                state.unwrap_or(Err(Error::StartupTimeout { engine, timeout_ms: ready_timeout_ms })),
        };
        if let Err(error) = ready {
            let _ = process::stop(spawned.child, engine, &ctx.logs).await;
            let _ = std::fs::remove_file(path);
            return Err(error);
        }
    }

    CHILDREN.lock().insert(instance, (spawned.child, path));

    Ok(EngineHandle {
        engine,
        instance,
        pid: spawned.pid,
        exposes: cfg.exposes.clone(),
        lease,
    })
}

// ---------------------------------------------------------------------------
// Parameter helpers
// ---------------------------------------------------------------------------

/// Required string parameter.
pub fn req_str(spec: &EngineSpec, field: &'static str) -> Result<String> {
    spec.params
        .get(field)
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .ok_or(Error::MissingParam {
            engine: spec.engine,
            field,
        })
}

/// Optional string parameter.
pub fn opt_str(spec: &EngineSpec, field: &str) -> Option<String> {
    spec.params
        .get(field)
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

/// Required port. Accepts a number or a numeric string — the UI's port fields
/// are text inputs, so both shapes arrive in practice.
pub fn req_port(spec: &EngineSpec, field: &'static str) -> Result<u16> {
    let v = spec.params.get(field).ok_or(Error::MissingParam {
        engine: spec.engine,
        field,
    })?;

    let n = v
        .as_u64()
        .or_else(|| v.as_str().and_then(|s| s.trim().parse::<u64>().ok()))
        .ok_or_else(|| Error::BadParams {
            engine: spec.engine,
            reason: format!("`{field}` is not a port number"),
        })?;

    u16::try_from(n).map_err(|_| Error::BadParams {
        engine: spec.engine,
        reason: format!("`{field}` = {n} is out of port range"),
    })
}

/// Optional numeric parameter, same lenient parsing.
pub fn opt_u32(spec: &EngineSpec, field: &str) -> Option<u32> {
    let v = spec.params.get(field)?;
    v.as_u64()
        .or_else(|| v.as_str().and_then(|s| s.trim().parse::<u64>().ok()))
        .and_then(|n| u32::try_from(n).ok())
}

pub fn opt_bool(spec: &EngineSpec, field: &str) -> Option<bool> {
    spec.params.get(field).and_then(|v| v.as_bool())
}

/// The local SOCKS this link will expose.
pub fn socks_on(lease: &PortLease, engine: EngineId) -> Result<UpstreamProxy> {
    Ok(UpstreamProxy {
        host: "127.0.0.1".into(),
        port: lease
            .socks
            .ok_or_else(|| Error::Other(format!("{engine}: lease has no socks port")))?,
        kind: UpstreamKind::Socks5,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::Protocol;

    fn spec(params: serde_json::Value) -> EngineSpec {
        EngineSpec {
            engine: EngineId::Xray,
            protocol: Protocol::Vless,
            params,
            modifiers: vec![],
            upstream: None,
        }
    }

    #[test]
    fn port_accepts_both_shapes() {
        assert_eq!(
            req_port(&spec(serde_json::json!({ "port": 443 })), "port").unwrap(),
            443
        );
        assert_eq!(
            req_port(&spec(serde_json::json!({ "port": "8443" })), "port").unwrap(),
            8443
        );
    }

    #[test]
    fn port_rejects_out_of_range() {
        assert!(req_port(&spec(serde_json::json!({ "port": 70000 })), "port").is_err());
    }

    #[test]
    fn blank_strings_count_as_missing() {
        assert!(req_str(&spec(serde_json::json!({ "addr": "   " })), "addr").is_err());
        assert_eq!(
            opt_str(&spec(serde_json::json!({ "sni": " x " })), "sni"),
            Some("x".into())
        );
    }
}
