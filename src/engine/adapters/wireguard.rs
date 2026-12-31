//! WireGuard.
//!
//! A `FullTunnel`: it takes over the route through a virtual adapter instead of
//! exposing a local SOCKS. That has two consequences the supervisor enforces —
//! nothing may chain after it, and it must be the only link.
//!
//! It also means there is no port to wait on for readiness, so `start` cannot
//! use the shared `spawn_with_config` path the SOCKS-exposing engines share.

use async_trait::async_trait;

use crate::config::wg;
use crate::engine::ports::PortLease;
use crate::engine::{
    Engine, EngineCaps, EngineHandle, EngineId, EngineRole, EngineSpec, Protocol, RenderedConfig,
    RunCtx, StatsApi,
};
use crate::error::{Error, Result};

pub struct WireGuardEngine;

const PROTOCOLS: &[Protocol] = &[Protocol::WireGuard];

#[async_trait]
impl Engine for WireGuardEngine {
    fn id(&self) -> EngineId {
        EngineId::WireGuard
    }

    fn caps(&self) -> EngineCaps {
        EngineCaps {
            protocols: PROTOCOLS,
            role: EngineRole::FullTunnel,
            // A kernel/wintun tunnel dials from the adapter, not through a local
            // proxy, so it cannot sit after another link.
            accepts_upstream: false,
            provides_tun: true,
            stats_api: StatsApi::AdapterCounters,
            accepts_modifiers: &[],
        }
    }

    fn build_config(&self, spec: &EngineSpec, _lease: &PortLease) -> Result<RenderedConfig> {
        let render = wg::build(spec)?;
        Ok(RenderedConfig {
            engine: EngineId::WireGuard,
            body: render.conf,
            extension: "conf",
            args: vec![],
            // No local inbound — this is what makes it a FullTunnel.
            exposes: None,
        })
    }

    async fn start(
        &self,
        cfg: RenderedConfig,
        lease: PortLease,
        ctx: RunCtx,
    ) -> Result<EngineHandle> {
        if !crate::sys::tun::is_admin() {
            return Err(Error::TunAdminRequired);
        }
        let program = ctx.binaries.require(EngineId::WireGuard)?;
        let instance = uuid::Uuid::new_v4();
        let service = tunnel_name(instance);
        let path = ctx.run_dir.join(format!("{service}.conf"));
        std::fs::create_dir_all(&ctx.run_dir)?;
        std::fs::write(&path, cfg.body)?;
        let mut install = crate::engine::process::command(&program);
        install
            .arg("/installtunnelservice")
            .arg(&path)
            .kill_on_drop(true);
        let result = async {
            let output = tokio::time::timeout(std::time::Duration::from_secs(15), install.output())
                .await
                .map_err(|_| Error::Other("WireGuard service installation timed out".into()))??;
            if !output.status.success() {
                return Err(Error::Other(format!(
                    "WireGuard service installation failed: {}",
                    String::from_utf8_lossy(&output.stderr).trim()
                )));
            }
            let system = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
            let sc = std::path::PathBuf::from(system).join("System32/sc.exe");
            let name = format!("WireGuardTunnel${service}");
            for _ in 0..30 {
                let status = crate::engine::process::command(&sc)
                    .args(["query", &name])
                    .output()
                    .await?;
                if status.status.success()
                    && String::from_utf8_lossy(&status.stdout)
                        .lines()
                        .any(|line| line.contains("RUNNING"))
                {
                    return Ok(());
                }
                tokio::time::sleep(std::time::Duration::from_millis(250)).await;
            }
            Err(Error::Other(
                "Windows did not start the WireGuard tunnel service".into(),
            ))
        }
        .await;
        if let Err(error) = result {
            let _ = uninstall(&program, &service).await;
            let _ = std::fs::remove_file(path);
            return Err(error);
        }
        Ok(EngineHandle {
            engine: EngineId::WireGuard,
            instance,
            pid: None,
            exposes: None,
            lease,
        })
    }

    async fn stop(&self, handle: &EngineHandle, ctx: &RunCtx) -> Result<()> {
        let service = tunnel_name(handle.instance);
        let program = ctx.binaries.require(EngineId::WireGuard)?;
        uninstall(&program, &service).await?;
        let _ = std::fs::remove_file(ctx.run_dir.join(format!("{service}.conf")));
        Ok(())
    }
}

fn tunnel_name(instance: uuid::Uuid) -> String {
    format!("BterNet-{}", &instance.simple().to_string()[..16])
}

async fn uninstall(program: &std::path::Path, service: &str) -> Result<()> {
    let output = tokio::time::timeout(
        std::time::Duration::from_secs(12),
        crate::engine::process::command(program)
            .args(["/uninstalltunnelservice", service])
            .kill_on_drop(true)
            .output(),
    )
    .await
    .map_err(|_| Error::Other("WireGuard service removal timed out".into()))??;
    if !output.status.success() {
        return Err(Error::Other(format!(
            "Could not remove the WireGuard service: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    Ok(())
}
