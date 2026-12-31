//! Zurvan Core (`Zurvan-Core/Zurvan`) — pure-Rust universal proxy core.
//!
//! `Terminal` engine accepting an upstream proxy via `detour`, supporting
//! VLESS (+Reality/Vision), VMess, Trojan, Shadowsocks, Hysteria2, and TUIC v5.

use async_trait::async_trait;

use super::common;
use crate::config::zurvan;
use crate::engine::modifiers::ModifierId;
use crate::engine::ports::PortLease;
use crate::engine::{
    Engine, EngineCaps, EngineHandle, EngineId, EngineRole, EngineSpec, Protocol, RenderedConfig,
    RunCtx, StatsApi,
};
use crate::error::Result;

pub struct ZurvanEngine;

const PROTOCOLS: &[Protocol] = &[
    Protocol::Vless,
    Protocol::VMess,
    Protocol::Trojan,
    Protocol::Shadowsocks,
    Protocol::Hysteria2,
    Protocol::Tuic,
    Protocol::Dnstt,
    Protocol::VayDns,
    Protocol::Slipstream,
    Protocol::MasterDns,
];

const MODIFIERS: &[ModifierId] = &[ModifierId::SniSpoof];

#[async_trait]
impl Engine for ZurvanEngine {
    fn id(&self) -> EngineId {
        EngineId::Zurvan
    }

    fn caps(&self) -> EngineCaps {
        EngineCaps {
            protocols: PROTOCOLS,
            role: EngineRole::Terminal,
            accepts_upstream: true,
            provides_tun: false,
            stats_api: StatsApi::None,
            accepts_modifiers: MODIFIERS,
        }
    }

    fn build_config(&self, spec: &EngineSpec, lease: &PortLease) -> Result<RenderedConfig> {
        let render = zurvan::build(spec, lease, "warn")?;

        Ok(RenderedConfig {
            engine: EngineId::Zurvan,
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
            EngineId::Zurvan,
            cfg,
            lease,
            ctx,
            common::READY_TIMEOUT_MS,
            |path| {
                vec![
                    "run".into(),
                    "-c".into(),
                    path.display().to_string(),
                    "--format".into(),
                    "json".into(),
                ]
            },
        )
        .await
    }

    async fn stop(&self, handle: &EngineHandle, ctx: &RunCtx) -> Result<()> {
        common::stop_handle(handle, ctx).await
    }
}
