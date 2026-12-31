//! OpenVPN.
//!
//! A `FullTunnel`, same shape as WireGuard: virtual adapter, no local SOCKS,
//! must be the only link.
//!
//! Unlike WireGuard, `openvpn.exe` can be spawned as a normal process — but the
//! TAP adapter it needs still requires the driver to be installed and the route
//! changes still require elevation, so the same helper gate applies.

use async_trait::async_trait;

use super::common;
use crate::config::ovpn;
use crate::engine::ports::PortLease;
use crate::engine::{
    Engine, EngineCaps, EngineHandle, EngineId, EngineRole, EngineSpec, Protocol, RenderedConfig,
    RunCtx, StatsApi,
};
use crate::error::{Error, Result};

pub struct OpenVpnEngine;

const PROTOCOLS: &[Protocol] = &[Protocol::OpenVpn];

#[async_trait]
impl Engine for OpenVpnEngine {
    fn id(&self) -> EngineId {
        EngineId::OpenVpn
    }

    fn caps(&self) -> EngineCaps {
        EngineCaps {
            protocols: PROTOCOLS,
            role: EngineRole::FullTunnel,
            accepts_upstream: false,
            provides_tun: true,
            stats_api: StatsApi::AdapterCounters,
            accepts_modifiers: &[],
        }
    }

    fn build_config(&self, spec: &EngineSpec, _lease: &PortLease) -> Result<RenderedConfig> {
        let render = ovpn::build(spec)?;

        if render.passthrough {
            // Worth knowing at a glance when reading logs of a failed connect:
            // a passthrough profile means none of our settings were applied.
            tracing::debug!("openvpn: using the user's imported profile verbatim");
        }

        Ok(RenderedConfig {
            engine: EngineId::OpenVpn,
            body: render.conf,
            extension: "ovpn",
            args: vec![],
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
        common::spawn_with_config(
            EngineId::OpenVpn,
            cfg,
            lease,
            ctx,
            common::READY_TIMEOUT_SLOW_MS,
            |path| {
                vec![
                    "--config".into(),
                    path.display().to_string(),
                    "--script-security".into(),
                    "1".into(),
                    "--verb".into(),
                    "3".into(),
                ]
            },
        )
        .await
    }

    async fn stop(&self, handle: &EngineHandle, ctx: &RunCtx) -> Result<()> {
        common::stop_handle(handle, ctx).await
    }
}
