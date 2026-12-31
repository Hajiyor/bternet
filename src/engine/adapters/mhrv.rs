//! MasterHttpRelayVPN — an HTTP/2 tunnel over CDN relays.
//!
//! The design's card: Relay and Path, with the subtitle "HTTP/2 tunnel over CDN
//! relays — looks like web traffic". The MHRV-CDN-04 sample points at
//! `cdn-relay.betrnet.io` with SNI `cdn.jsdelivr.net`, which is the whole idea:
//! the traffic is indistinguishable from fetching a JavaScript library.
//!
//! **Binary not supplied yet.**

use async_trait::async_trait;
use serde::Deserialize;

use super::common;
use crate::engine::ports::PortLease;
use crate::engine::{
    Engine, EngineCaps, EngineHandle, EngineId, EngineRole, EngineSpec, Protocol, RenderedConfig,
    RunCtx, StatsApi,
};
use crate::error::{Error, Result};

pub struct MhrvEngine;

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MhrvParams {
    /// Relay hostname, e.g. `cdn-relay.betrnet.io`.
    pub relay: String,
    #[serde(default = "default_port")]
    pub port: u16,
    /// Tunnel path. The design's default is `/v2/tunnel`.
    #[serde(default = "default_path")]
    pub path: String,
    /// The domain to present as SNI — a real CDN host, not the relay.
    #[serde(default)]
    pub sni: Option<String>,
    /// Host header, when it must differ from the SNI.
    #[serde(default)]
    pub host: Option<String>,
    #[serde(default)]
    pub key: Option<String>,
}

fn default_port() -> u16 {
    443
}
fn default_path() -> String {
    "/v2/tunnel".into()
}

impl MhrvParams {
    fn validate(&self) -> Result<()> {
        if self.relay.trim().is_empty() {
            return Err(Error::MissingParam {
                engine: EngineId::Mhrv,
                field: "relay",
            });
        }
        if !self.path.starts_with('/') {
            return Err(Error::BadParams {
                engine: EngineId::Mhrv,
                reason: format!("path must start with `/`, got `{}`", self.path),
            });
        }
        // The point of this method is looking like ordinary HTTPS. On a
        // non-standard port it stops looking ordinary, so warn loudly rather
        // than silently shipping a method that defeats itself.
        if self.port != 443 && self.port != 8443 {
            tracing::warn!(
                port = self.port,
                "MHRV on a non-standard port is easy to fingerprint; 443 is the point of the method"
            );
        }
        Ok(())
    }
}

const PROTOCOLS: &[Protocol] = &[Protocol::Mhrv];

#[async_trait]
impl Engine for MhrvEngine {
    fn id(&self) -> EngineId {
        EngineId::Mhrv
    }

    fn caps(&self) -> EngineCaps {
        EngineCaps {
            protocols: PROTOCOLS,
            role: EngineRole::PreStage,
            accepts_upstream: true,
            provides_tun: false,
            stats_api: StatsApi::None,
            accepts_modifiers: &[],
        }
    }

    fn build_config(&self, spec: &EngineSpec, lease: &PortLease) -> Result<RenderedConfig> {
        let p: MhrvParams =
            serde_json::from_value(spec.params.clone()).map_err(|e| Error::BadParams {
                engine: EngineId::Mhrv,
                reason: e.to_string(),
            })?;
        p.validate()?;

        let socks = common::socks_on(lease, EngineId::Mhrv)?;

        let mut args: Vec<String> = vec![
            "--relay".into(),
            format!("{}:{}", p.relay, p.port),
            "--path".into(),
            p.path,
            "--listen".into(),
            format!("127.0.0.1:{}", socks.port),
            // HTTP/2 is the card's stated transport.
            "--http2".into(),
        ];

        if let Some(sni) = p.sni.filter(|s| !s.trim().is_empty()) {
            args.push("--sni".into());
            args.push(sni);
        }
        if let Some(host) = p.host.filter(|h| !h.trim().is_empty()) {
            args.push("--host".into());
            args.push(host);
        }
        if let Some(k) = p.key.filter(|k| !k.trim().is_empty()) {
            args.push("--key".into());
            args.push(k);
        }
        if let Some(up) = &spec.upstream {
            args.push("--upstream".into());
            args.push(format!("socks5://{}:{}", up.host, up.port));
        }

        Ok(RenderedConfig {
            engine: EngineId::Mhrv,
            body: String::new(),
            extension: "txt",
            args,
            exposes: Some(socks),
        })
    }

    async fn start(
        &self,
        cfg: RenderedConfig,
        lease: PortLease,
        ctx: RunCtx,
    ) -> Result<EngineHandle> {
        common::spawn_with_config(
            EngineId::Mhrv,
            cfg,
            lease,
            ctx,
            common::READY_TIMEOUT_SLOW_MS,
            |_| Vec::new(),
        )
        .await
    }

    async fn stop(&self, handle: &EngineHandle, ctx: &RunCtx) -> Result<()> {
        common::stop_handle(handle, ctx).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::ports::{PortAllocator, PortWish};

    fn lease() -> PortLease {
        PortAllocator::new()
            .lease(PortWish::Ephemeral, PortWish::None, PortWish::None)
            .unwrap()
    }

    fn spec(params: serde_json::Value) -> EngineSpec {
        EngineSpec {
            engine: EngineId::Mhrv,
            protocol: Protocol::Mhrv,
            params,
            modifiers: vec![],
            upstream: None,
        }
    }

    /// The design's MHRV-CDN-04 sample.
    #[test]
    fn builds_with_a_cdn_sni() {
        let cfg = MhrvEngine
            .build_config(
                &spec(serde_json::json!({
                    "relay": "cdn-relay.betrnet.io",
                    "sni": "cdn.jsdelivr.net",
                    "key": "mhrv-key-9930"
                })),
                &lease(),
            )
            .unwrap();
        assert!(cfg.args.contains(&"cdn-relay.betrnet.io:443".to_string()));
        assert!(cfg.args.contains(&"/v2/tunnel".to_string()));
        assert!(cfg.args.contains(&"cdn.jsdelivr.net".to_string()));
        assert!(cfg.args.contains(&"--http2".to_string()));
    }

    #[test]
    fn a_path_without_a_slash_is_refused() {
        let e = MhrvEngine.build_config(
            &spec(serde_json::json!({ "relay": "r.io", "path": "tunnel" })),
            &lease(),
        );
        assert!(matches!(e, Err(Error::BadParams { .. })));
    }
}
