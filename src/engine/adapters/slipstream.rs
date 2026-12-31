//! Slipstream DNS client adapter.

use async_trait::async_trait;

use super::common;
use crate::engine::ports::PortLease;
use crate::engine::{
    Engine, EngineCaps, EngineHandle, EngineId, EngineRole, EngineSpec, Protocol, RenderedConfig,
    RunCtx, StatsApi,
};
use crate::error::{Error, Result};

pub struct SlipstreamEngine;

#[async_trait]
impl Engine for SlipstreamEngine {
    fn id(&self) -> EngineId {
        EngineId::Slipstream
    }

    fn caps(&self) -> EngineCaps {
        EngineCaps {
            protocols: &[Protocol::Slipstream],
            role: EngineRole::PreStage,
            accepts_upstream: false,
            provides_tun: false,
            stats_api: StatsApi::None,
            accepts_modifiers: &[],
        }
    }

    fn build_config(&self, spec: &EngineSpec, lease: &PortLease) -> Result<RenderedConfig> {
        let domain =
            common::opt_str(spec, "domain").map_or_else(|| common::req_str(spec, "addr"), Ok)?;
        let resolver = common::opt_str(spec, "resolver").unwrap_or_else(|| "1.1.1.1:53".into());
        if resolver.parse::<std::net::SocketAddr>().is_err() {
            return Err(Error::Other(
                "Slipstream needs a resolver in IP:port format".into(),
            ));
        }
        let socks = common::socks_on(lease, self.id())?;
        let args = vec![
            "--domain".into(),
            domain,
            "--resolver".into(),
            resolver,
            "--tcp-listen-host".into(),
            "127.0.0.1".into(),
            "--tcp-listen-port".into(),
            socks.port.to_string(),
        ];
        Ok(RenderedConfig {
            engine: self.id(),
            body: common::opt_str(spec, "certificate").unwrap_or_default(),
            extension: "pem",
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
        let has_certificate = !cfg.body.is_empty();
        common::spawn_with_config(
            self.id(),
            cfg,
            lease,
            ctx,
            common::READY_TIMEOUT_SLOW_MS,
            |path| {
                if has_certificate {
                    vec!["--cert".into(), path.display().to_string()]
                } else {
                    Vec::new()
                }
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

    #[test]
    fn renders_the_upstream_client_arguments() {
        let lease = PortAllocator::new()
            .lease(PortWish::Ephemeral, PortWish::None, PortWish::None)
            .unwrap();
        let spec = EngineSpec {
            engine: EngineId::Slipstream,
            protocol: Protocol::Slipstream,
            params: serde_json::json!({ "addr": "t.example.org", "resolver": "9.9.9.9:53" }),
            modifiers: vec![],
            upstream: None,
        };
        let cfg = SlipstreamEngine.build_config(&spec, &lease).unwrap();
        assert_eq!(
            &cfg.args[..4],
            ["--domain", "t.example.org", "--resolver", "9.9.9.9:53"]
        );
    }
}
