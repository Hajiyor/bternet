//! Adapter for the MasterDnsVPN client CLI.

use async_trait::async_trait;
use serde::Deserialize;

use super::common;
use crate::engine::ports::PortLease;
use crate::engine::{
    Engine, EngineCaps, EngineHandle, EngineId, EngineRole, EngineSpec, Protocol, RenderedConfig,
    RunCtx, StatsApi,
};
use crate::error::{Error, Result};

pub struct MasterDnsEngine;

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MasterDnsParams {
    /// Relay hostname, e.g. `relay1.betrnet.io`.
    #[serde(alias = "addr")]
    pub relay: String,
    /// Poll interval in milliseconds. The design's default is 120.
    #[serde(default = "default_poll")]
    pub poll_ms: u32,
    /// Shared token, from the config's password field.
    #[serde(default)]
    #[serde(alias = "pass")]
    pub token: Option<String>,
    #[serde(default)]
    pub encryption_method: Option<u8>,
}

fn default_poll() -> u32 {
    120
}

impl MasterDnsParams {
    fn validate(&self) -> Result<()> {
        if self.relay.trim().is_empty() {
            return Err(Error::MissingParam {
                engine: EngineId::MasterDns,
                field: "relay",
            });
        }
        // A poll tighter than ~20ms is a flood, not a tunnel: it will look like
        // an attack to the relay and burn battery for no throughput gain.
        if self.poll_ms < 20 {
            return Err(Error::BadParams {
                engine: EngineId::MasterDns,
                reason: format!(
                    "pollMs = {} is too aggressive; 20 is the floor",
                    self.poll_ms
                ),
            });
        }
        if self.encryption_method.is_some_and(|method| method > 5) {
            return Err(Error::Other(
                "MasterDnsVPN encryption method must be between 0 and 5".into(),
            ));
        }
        Ok(())
    }
}

const PROTOCOLS: &[Protocol] = &[Protocol::MasterDns];

#[async_trait]
impl Engine for MasterDnsEngine {
    fn id(&self) -> EngineId {
        EngineId::MasterDns
    }

    fn caps(&self) -> EngineCaps {
        EngineCaps {
            protocols: PROTOCOLS,
            role: EngineRole::PreStage,
            accepts_upstream: false,
            provides_tun: false,
            stats_api: StatsApi::None,
            accepts_modifiers: &[],
        }
    }

    fn build_config(&self, spec: &EngineSpec, lease: &PortLease) -> Result<RenderedConfig> {
        let p: MasterDnsParams =
            serde_json::from_value(spec.params.clone()).map_err(|e| Error::BadParams {
                engine: EngineId::MasterDns,
                reason: e.to_string(),
            })?;
        p.validate()?;

        let socks = common::socks_on(lease, EngineId::MasterDns)?;

        let encryption_method = p.encryption_method.unwrap_or(1);
        let token = p.token.unwrap_or_default();
        if token.is_empty() && encryption_method != 0 {
            return Err(Error::MissingParam {
                engine: EngineId::MasterDns,
                field: "pass",
            });
        }
        let domain = serde_json::to_string(&p.relay)?;
        let key = serde_json::to_string(&token)?;
        let body = format!(
            concat!(
                "DOMAINS = [{}]\n",
                "DATA_ENCRYPTION_METHOD = {}\n",
                "ENCRYPTION_KEY = {}\n",
                "PROTOCOL_TYPE = \"SOCKS5\"\n",
                "LISTEN_IP = \"127.0.0.1\"\n",
                "LISTEN_PORT = {}\n"
            ),
            domain, encryption_method, key, socks.port
        );

        Ok(RenderedConfig {
            engine: EngineId::MasterDns,
            body,
            extension: "toml",
            args: vec![],
            exposes: Some(socks),
        })
    }

    async fn start(
        &self,
        cfg: RenderedConfig,
        lease: PortLease,
        ctx: RunCtx,
    ) -> Result<EngineHandle> {
        let resolvers = ctx
            .binaries
            .asset(EngineId::MasterDns, "client_resolvers.txt")
            .ok_or_else(|| {
                Error::Other(
                    "MasterDnsVPN requires a client_resolvers.txt list alongside its executable"
                        .into(),
                )
            })?;
        common::spawn_with_config(
            EngineId::MasterDns,
            cfg,
            lease,
            ctx,
            common::READY_TIMEOUT_SLOW_MS,
            |path| {
                vec![
                    "-config".into(),
                    path.display().to_string(),
                    "-resolvers".into(),
                    resolvers.display().to_string(),
                ]
            },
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
            engine: EngineId::MasterDns,
            protocol: Protocol::MasterDns,
            params,
            modifiers: vec![],
            upstream: None,
        }
    }

    /// The design's Master-DNS-01 sample and card defaults.
    #[test]
    fn builds_from_the_cards_defaults() {
        let cfg = MasterDnsEngine
            .build_config(
                &spec(
                    serde_json::json!({ "relay": "relay1.betrnet.io", "token": "mdns-token-8821" }),
                ),
                &lease(),
            )
            .unwrap();
        assert!(cfg.body.contains("relay1.betrnet.io"));
        assert!(cfg.body.contains("mdns-token-8821"));
    }

    #[test]
    fn a_flooding_poll_interval_is_refused() {
        let e = MasterDnsEngine.build_config(
            &spec(serde_json::json!({ "relay": "r.io", "pollMs": 5 })),
            &lease(),
        );
        assert!(matches!(e, Err(Error::BadParams { .. })));
    }

    #[test]
    fn a_missing_relay_is_named() {
        let e = MasterDnsEngine.build_config(&spec(serde_json::json!({ "relay": " " })), &lease());
        assert!(matches!(e, Err(Error::MissingParam { field: "relay", .. })));
    }
}
