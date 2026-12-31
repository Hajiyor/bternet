//! sing-box — the second proxy core.
//!
//! Covers what Xray does not: Hysteria2, TUIC and ShadowTLS, plus its own
//! Reality implementation. Those four are exactly the chips the design puts on
//! the sing-box card.
//!
//! Also `Terminal`, and also accepts an upstream — so `DNSTT → sing-box` is a
//! valid chain, same as with Xray.

use async_trait::async_trait;

use super::common;
use crate::config::singbox;
use crate::engine::ports::PortLease;
use crate::engine::{
    Engine, EngineCaps, EngineHandle, EngineId, EngineRole, EngineSpec, Protocol, RenderedConfig,
    RunCtx, StatsApi, TrafficStats, UpstreamKind, UpstreamProxy,
};
use crate::error::Result;

pub struct SingBoxEngine;

pub(crate) async fn start_http_bridge(
    socks: &UpstreamProxy,
    http: u16,
    lease: PortLease,
    ctx: RunCtx,
) -> Result<EngineHandle> {
    let config = serde_json::json!({
        "log": { "level": "warn" },
        "inbounds": [{ "type": "http", "listen": "127.0.0.1", "listen_port": http }],
        "outbounds": [{
            "type": "socks", "tag": "core", "server": socks.host, "server_port": socks.port,
            "version": "5"
        }],
        "route": { "final": "core" }
    });
    let rendered = RenderedConfig {
        engine: EngineId::SingBox,
        body: config.to_string(),
        extension: "json",
        args: vec![],
        exposes: Some(UpstreamProxy { host: "127.0.0.1".into(), port: http, kind: UpstreamKind::Http }),
    };
    SingBoxEngine.start(rendered, lease, ctx).await
}

const PROTOCOLS: &[Protocol] = &[
    Protocol::Hysteria2,
    Protocol::Hysteria,
    Protocol::AnyTls,
    Protocol::Tuic,
    Protocol::ShadowTls,
    Protocol::Vless,
    Protocol::Trojan,
    Protocol::Shadowsocks,
];

#[async_trait]
impl Engine for SingBoxEngine {
    fn id(&self) -> EngineId {
        EngineId::SingBox
    }

    fn caps(&self) -> EngineCaps {
        EngineCaps {
            protocols: PROTOCOLS,
            role: EngineRole::Terminal,
            accepts_upstream: true,
            // sing-box does have a `tun` inbound, but wiring it needs Wintun and
            // the elevated helper. Reported as false until that exists, so the
            // UI does not offer a TUN toggle that cannot work.
            provides_tun: false,
            stats_api: StatsApi::ClashApi,
            // No SNI Spoof / Fragment: the design puts both cards under the Xray
            // core, and sing-box has no `fragment` outbound.
            accepts_modifiers: &[],
        }
    }

    fn build_config(&self, spec: &EngineSpec, lease: &PortLease) -> Result<RenderedConfig> {
        // TODO: thread Settings → Core → "Log level" through.
        // sing-box levels: trace|debug|info|warn|error|fatal|panic.
        let render = singbox::build(spec, lease, "warn")?;

        Ok(RenderedConfig {
            engine: EngineId::SingBox,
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
            EngineId::SingBox,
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

    async fn stats(&self, handle: &EngineHandle, _ctx: &RunCtx) -> Result<TrafficStats> {
        let Some(port) = handle.lease.api else { return Ok(TrafficStats::default()); };
        #[derive(serde::Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Totals {
            download_total: u64,
            upload_total: u64,
        }
        static CLIENT: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
        let client = CLIENT.get_or_init(|| reqwest::Client::builder().no_proxy()
            .timeout(std::time::Duration::from_secs(2)).build().expect("Clash API HTTP client"));
        let response = client.get(format!("http://127.0.0.1:{port}/connections")).send().await
            .and_then(reqwest::Response::error_for_status)
            .map_err(|e| crate::error::Error::Other(format!("sing-box stats: {e}")))?;
        let totals: Totals = serde_json::from_slice(&response.bytes().await
            .map_err(|e| crate::error::Error::Other(format!("sing-box stats: {e}")))?)?;
        Ok(TrafficStats { down_bytes: totals.download_total, up_bytes: totals.upload_total })
    }
}
