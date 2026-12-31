//! VayDNS client adapter.

use async_trait::async_trait;

use super::common;
use crate::engine::ports::PortLease;
use crate::engine::{
    Engine, EngineCaps, EngineHandle, EngineId, EngineRole, EngineSpec, Protocol, RenderedConfig,
    RunCtx, StatsApi,
};
use crate::error::{Error, Result};

pub struct VayDnsEngine;

#[async_trait]
impl Engine for VayDnsEngine {
    fn id(&self) -> EngineId {
        EngineId::VayDns
    }

    fn caps(&self) -> EngineCaps {
        EngineCaps {
            protocols: &[Protocol::VayDns],
            role: EngineRole::PreStage,
            accepts_upstream: false,
            provides_tun: false,
            stats_api: StatsApi::None,
            accepts_modifiers: &[],
        }
    }

    fn build_config(&self, spec: &EngineSpec, lease: &PortLease) -> Result<RenderedConfig> {
        let domain = common::opt_str(spec, "domain")
            .or_else(|| common::opt_str(spec, "relay"))
            .map_or_else(|| common::req_str(spec, "addr"), Ok)?;
        let public_key =
            common::opt_str(spec, "publicKey").map_or_else(|| common::req_str(spec, "pass"), Ok)?;
        if public_key.len() != 64 || !public_key.bytes().all(|ch| ch.is_ascii_hexdigit()) {
            return Err(Error::Other(
                "VayDNS requires a 32-byte server public key in hexadecimal".into(),
            ));
        }
        let (flag, default_resolver) = match common::opt_str(spec, "transport").as_deref() {
            Some("udp") => ("-udp", "1.1.1.1:53"),
            Some("dot") => ("-dot", "one.one.one.one:853"),
            _ => ("-doh", "https://cloudflare-dns.com/dns-query"),
        };
        let resolver = common::opt_str(spec, "resolver").unwrap_or_else(|| default_resolver.into());
        let socks = common::socks_on(lease, self.id())?;
        let args = vec![
            flag.into(),
            resolver,
            "-domain".into(),
            domain,
            "-pubkey".into(),
            public_key,
            "-listen".into(),
            format!("127.0.0.1:{}", socks.port),
        ];
        Ok(RenderedConfig {
            engine: self.id(),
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
            self.id(),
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

    #[test]
    fn renders_the_upstream_client_arguments() {
        let lease = PortAllocator::new()
            .lease(PortWish::Ephemeral, PortWish::None, PortWish::None)
            .unwrap();
        let spec = EngineSpec {
            engine: EngineId::VayDns,
            protocol: Protocol::VayDns,
            params: serde_json::json!({ "addr": "t.example.org", "publicKey": "ab".repeat(32), "transport": "udp" }),
            modifiers: vec![],
            upstream: None,
        };
        let cfg = VayDnsEngine.build_config(&spec, &lease).unwrap();
        assert_eq!(
            &cfg.args[..4],
            ["-udp", "1.1.1.1:53", "-domain", "t.example.org"]
        );
    }
}
