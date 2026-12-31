//! Xray-core — the primary connection core.
//!
//! The design calls it exactly that (`xrayCoreSub: "هسته اصلی اتصال"` / "Primary
//! connection core") and notes that the free methods all run on top of it. In
//! chain terms Xray is `Terminal`: it exposes the SOCKS/HTTP the system proxy
//! or TUN points at, and nothing runs after it.
//!
//! It is also the only engine that accepts both modifiers — SNI Spoof and TLS
//! Fragment — which is why `accepts_modifiers` lists both here and nowhere else.

use async_trait::async_trait;

use super::common;
use crate::config::xray;
use crate::engine::modifiers::ModifierId;
use crate::engine::ports::PortLease;
use crate::engine::{
    Engine, EngineCaps, EngineHandle, EngineId, EngineRole, EngineSpec, Protocol, RenderedConfig,
    RunCtx, StatsApi, TrafficStats,
};
use crate::error::Result;

pub struct XrayEngine;

const PROTOCOLS: &[Protocol] = &[
    Protocol::Vless,
    Protocol::VMess,
    Protocol::Trojan,
    Protocol::Shadowsocks,
    Protocol::SocksHttp,
    Protocol::WireGuard,
    Protocol::CustomJson,
];

const MODIFIERS: &[ModifierId] = &[ModifierId::SniSpoof, ModifierId::TlsFragment];

#[async_trait]
impl Engine for XrayEngine {
    fn id(&self) -> EngineId {
        EngineId::Xray
    }

    fn caps(&self) -> EngineCaps {
        EngineCaps {
            protocols: PROTOCOLS,
            role: EngineRole::Terminal,
            accepts_upstream: true,
            provides_tun: false,
            stats_api: StatsApi::XrayGrpc,
            accepts_modifiers: MODIFIERS,
        }
    }

    fn build_config(&self, spec: &EngineSpec, lease: &PortLease) -> Result<RenderedConfig> {
        let render = xray::build(spec, lease, "warning")?;

        Ok(RenderedConfig {
            engine: EngineId::Xray,
            body: serde_json::to_string_pretty(&render.json)?,
            extension: "json",
            args: vec![],
            exposes: Some(render.socks),
        })
    }

    async fn start(
        &self,
        cfg: RenderedConfig,
        lease: PortLease,
        ctx: RunCtx,
    ) -> Result<EngineHandle> {
        common::spawn_with_config(
            EngineId::Xray,
            cfg,
            lease,
            ctx,
            common::READY_TIMEOUT_MS,
            |path| vec!["run".into(), "-c".into(), path.display().to_string()],
        )
        .await
    }

    async fn stop(&self, handle: &EngineHandle, ctx: &RunCtx) -> Result<()> {
        common::stop_handle(handle, ctx).await
    }

    async fn stats(&self, handle: &EngineHandle, ctx: &RunCtx) -> Result<TrafficStats> {
        let Some(port) = handle.lease.api else { return Ok(TrafficStats::default()); };
        let core = ctx.binaries.require(EngineId::Xray)?;
        let mut cmd = crate::engine::process::command(&core);
        cmd.args(["api", "statsquery", &format!("--server=127.0.0.1:{port}"), "-pattern", "inbound>>>"])
            .kill_on_drop(true);
        let response = tokio::time::timeout(std::time::Duration::from_secs(2), cmd.output())
            .await.map_err(|_| crate::error::Error::Other("Xray stats timed out".into()))??;
        if !response.status.success() {
            return Err(crate::error::Error::Other("Xray stats query failed".into()));
        }
        let response: serde_json::Value = serde_json::from_slice(&response.stdout)?;
        let mut stats = TrafficStats::default();
        for entry in response["stat"].as_array().into_iter().flatten() {
            let Some(name) = entry["name"].as_str() else { continue; };
            let value = entry["value"].as_u64()
                .or_else(|| entry["value"].as_str().and_then(|value| value.parse().ok()))
                .unwrap_or_default();
            match name {
                "inbound>>>socks-in>>>traffic>>>uplink" | "inbound>>>http-in>>>traffic>>>uplink" =>
                    stats.up_bytes = stats.up_bytes.saturating_add(value),
                "inbound>>>socks-in>>>traffic>>>downlink" | "inbound>>>http-in>>>traffic>>>downlink" =>
                    stats.down_bytes = stats.down_bytes.saturating_add(value),
                _ => {}
            }
        }
        Ok(stats)
    }
}
