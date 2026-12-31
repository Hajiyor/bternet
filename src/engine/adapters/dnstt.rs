//! DNSTT — a tunnel carried inside DNS queries.
//!
//! The slowest method in the app and the design says so: its card carries a
//! permanent "slow, always" badge in orange. It exists for the case where
//! nothing else gets through, because DNS is the last protocol a network
//! blocks.
//!
//! In chain terms it is a `PreStage`: `dnstt-client` listens on a local port and
//! forwards everything through the DNS tunnel, so the next link — usually Xray
//! or SSH — dials through it. `DNSTT + SSH` in the design's protocol list is
//! exactly this engine followed by [`super::ssh`].
//!
//! Config is entirely command-line flags, so there is no module in `config/`.

use async_trait::async_trait;

use super::common;
use crate::engine::ports::PortLease;
use crate::engine::{
    Engine, EngineCaps, EngineHandle, EngineId, EngineRole, EngineSpec, Protocol, RenderedConfig,
    RunCtx, StatsApi,
};
use crate::error::Result;

pub struct DnsttEngine;

const PROTOCOLS: &[Protocol] = &[Protocol::Dnstt, Protocol::DnsttSsh];

#[async_trait]
impl Engine for DnsttEngine {
    fn id(&self) -> EngineId {
        EngineId::Dnstt
    }

    fn caps(&self) -> EngineCaps {
        EngineCaps {
            protocols: PROTOCOLS,
            role: EngineRole::PreStage,
            // DNSTT talks to a resolver directly; it has no upstream-proxy
            // option, so it can only ever be the first link.
            accepts_upstream: false,
            provides_tun: false,
            stats_api: StatsApi::None,
            accepts_modifiers: &[],
        }
    }

    fn build_config(&self, spec: &EngineSpec, lease: &PortLease) -> Result<RenderedConfig> {
        // The design's DNSTT card shows two value boxes: Nameserver and Public
        // Key. Settings → Tunnels → DNSTT holds the same two under `dnsttResolver`
        // and `dnsttKey`.
        let nameserver = common::opt_str(spec, "nameserver")
            .map_or_else(|| common::req_str(spec, "addr"), Ok)?;
        let pubkey = common::req_str(spec, "publicKey")?;
        let socks = common::socks_on(lease, EngineId::Dnstt)?;

        // dnstt-client picks its transport from which flag is present:
        //   -doh <url>   DNS over HTTPS
        //   -dot <addr>  DNS over TLS
        //   -udp <addr>  plain UDP
        // DoH is the default because a plain-UDP DNS tunnel is the easiest of
        // the three for a network to spot and drop.
        let mut args: Vec<String> = Vec::new();
        match common::opt_str(spec, "transport").as_deref() {
            Some("udp") => {
                args.push("-udp".into());
                args.push(common::opt_str(spec, "resolver").unwrap_or_else(|| "1.1.1.1:53".into()));
            }
            Some("dot") => {
                args.push("-dot".into());
                args.push(
                    common::opt_str(spec, "resolver").unwrap_or_else(|| "1.1.1.1:853".into()),
                );
            }
            _ => {
                args.push("-doh".into());
                args.push(
                    common::opt_str(spec, "resolver")
                        .unwrap_or_else(|| "https://cloudflare-dns.com/dns-query".into()),
                );
            }
        }

        args.push("-pubkey".into());
        args.push(pubkey);
        // Positional: the tunnel domain, then the local listen address.
        args.push(nameserver);
        args.push(format!("127.0.0.1:{}", socks.port));

        Ok(RenderedConfig {
            engine: EngineId::Dnstt,
            // Everything is argv; the config file stays empty on purpose.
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
        // A DNS tunnel takes far longer to establish than a TCP proxy — every
        // handshake packet is a DNS round trip. Hence the slow budget; using
        // the normal one would time out a tunnel that was about to work.
        common::spawn_with_config(
            EngineId::Dnstt,
            cfg,
            lease,
            ctx,
            common::READY_TIMEOUT_SLOW_MS,
            // No config file flag — dnstt-client is argv only.
            |_path| vec![],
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
            engine: EngineId::Dnstt,
            protocol: Protocol::Dnstt,
            params,
            modifiers: vec![],
            upstream: None,
        }
    }

    /// The design's Relay-DNSTT sample.
    #[test]
    fn builds_a_doh_command_line() {
        let l = lease();
        let port = l.socks.unwrap();
        let cfg = DnsttEngine
            .build_config(
                &spec(serde_json::json!({
                    "nameserver": "t.betrnet.io",
                    "publicKey": "a1b2c3d4e5f6"
                })),
                &l,
            )
            .unwrap();

        assert!(cfg.args.contains(&"-doh".to_string()));
        assert!(cfg.args.contains(&"-pubkey".to_string()));
        assert!(cfg.args.contains(&"t.betrnet.io".to_string()));
        assert!(cfg.args.contains(&format!("127.0.0.1:{port}")));
        assert_eq!(cfg.exposes.unwrap().port, port);
    }

    #[test]
    fn udp_transport_switches_the_flag() {
        let cfg = DnsttEngine
            .build_config(
                &spec(serde_json::json!({
                    "nameserver": "t.io", "publicKey": "k",
                    "transport": "udp", "resolver": "8.8.8.8:53"
                })),
                &lease(),
            )
            .unwrap();
        assert!(cfg.args.contains(&"-udp".to_string()));
        assert!(cfg.args.contains(&"8.8.8.8:53".to_string()));
        assert!(!cfg.args.contains(&"-doh".to_string()));
    }

    #[test]
    fn a_missing_public_key_is_named() {
        let e =
            DnsttEngine.build_config(&spec(serde_json::json!({ "nameserver": "t.io" })), &lease());
        assert!(matches!(
            e,
            Err(crate::error::Error::MissingParam {
                field: "publicKey",
                ..
            })
        ));
    }

    /// It must be able to carry the stacked protocol, or `Registry::chain_for`
    /// would build a chain this engine refuses.
    #[test]
    fn claims_the_stacked_protocol() {
        assert!(DnsttEngine.caps().protocols.contains(&Protocol::DnsttSsh));
    }
}
