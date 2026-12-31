//! `NeutralConfig` → WireGuard `.conf`.
//!
//! WireGuard is a `FullTunnel`: it owns the route through a virtual adapter
//! rather than exposing a local SOCKS, so nothing can chain after it. That is
//! enforced in the supervisor; here it just means there is no upstream to wire.
//!
//! The design's Helsinki-WG sample stores the private key base64-encoded in the
//! `pass` field, and Settings exposes MTU and keepalive — which is exactly the
//! set of knobs this emits.

use crate::engine::{EngineSpec, Protocol};
use crate::error::{Error, Result};

use super::neutral::NeutralConfig;

/// Settings → Tunnels → WireGuard defaults, matching the design's `txt` state
/// (`wgMtu: '1420'`, `wgKeep: '25'`).
pub const DEFAULT_MTU: u32 = 1420;
pub const DEFAULT_KEEPALIVE: u32 = 25;

pub struct WgRender {
    pub conf: String,
}

pub fn build(spec: &EngineSpec) -> Result<WgRender> {
    if spec.protocol != Protocol::WireGuard {
        return Err(Error::UnsupportedProtocol {
            engine: spec.engine,
            protocol: spec.protocol,
        });
    }

    if let Some(conf) = opt_param(spec, "inlineProfile") {
        validate_profile(&conf)?;
        return Ok(WgRender { conf });
    }

    let cfg = NeutralConfig::from_spec(spec)?;

    let private_key = cfg.pass.trim();
    if private_key.is_empty() {
        return Err(Error::MissingParam {
            engine: spec.engine,
            field: "pass",
        });
    }

    // These live outside the neutral config's common fields because only
    // WireGuard has them.
    let peer_public_key = str_param(spec, "peerPublicKey")?;
    let address = opt_param(spec, "address").unwrap_or_else(|| "172.16.0.2/32".into());
    let dns = opt_param(spec, "dns").unwrap_or_else(|| "1.1.1.1".into());
    let allowed_ips = opt_param(spec, "allowedIps").unwrap_or_else(|| "0.0.0.0/0, ::/0".into());
    let preshared_key = opt_param(spec, "presharedKey");

    let mtu = num_param(spec, "mtu").unwrap_or(DEFAULT_MTU);
    let keepalive = num_param(spec, "keepalive").unwrap_or(DEFAULT_KEEPALIVE);

    let mut conf = String::new();
    conf.push_str("[Interface]\n");
    conf.push_str(&format!("PrivateKey = {private_key}\n"));
    conf.push_str(&format!("Address = {address}\n"));
    conf.push_str(&format!("DNS = {dns}\n"));
    conf.push_str(&format!("MTU = {mtu}\n"));

    conf.push_str("\n[Peer]\n");
    conf.push_str(&format!("PublicKey = {peer_public_key}\n"));
    if let Some(psk) = preshared_key.filter(|s| !s.trim().is_empty()) {
        conf.push_str(&format!("PresharedKey = {psk}\n"));
    }
    let host = if cfg.addr.parse::<std::net::Ipv6Addr>().is_ok() {
        format!("[{}]", cfg.addr)
    } else {
        cfg.addr
    };
    conf.push_str(&format!("Endpoint = {host}:{}\n", cfg.port));
    conf.push_str(&format!("AllowedIPs = {allowed_ips}\n"));
    conf.push_str(&format!("PersistentKeepalive = {keepalive}\n"));

    validate_profile(&conf)?;
    Ok(WgRender { conf })
}

fn validate_profile(conf: &str) -> Result<()> {
    if conf.contains('\0')
        || conf
            .lines()
            .filter_map(|line| line.split_once('='))
            .any(|(key, _)| {
                matches!(
                    key.trim().to_ascii_lowercase().as_str(),
                    "preup" | "postup" | "predown" | "postdown"
                )
            })
    {
        return Err(Error::Other(
            "WireGuard profiles cannot contain script hooks or NUL bytes".into(),
        ));
    }
    Ok(())
}

fn str_param(spec: &EngineSpec, field: &'static str) -> Result<String> {
    spec.params
        .get(field)
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .ok_or(Error::MissingParam {
            engine: spec.engine,
            field,
        })
}

fn opt_param(spec: &EngineSpec, field: &str) -> Option<String> {
    spec.params
        .get(field)
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn num_param(spec: &EngineSpec, field: &str) -> Option<u32> {
    let v = spec.params.get(field)?;
    v.as_u64()
        .or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()))
        .and_then(|n| u32::try_from(n).ok())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::EngineId;

    fn spec(params: serde_json::Value) -> EngineSpec {
        EngineSpec {
            engine: EngineId::WireGuard,
            protocol: Protocol::WireGuard,
            params,
            modifiers: vec![],
            upstream: None,
        }
    }

    /// The design's Helsinki-WG sample.
    #[test]
    fn renders_a_complete_conf() {
        let r = build(&spec(serde_json::json!({
            "addr": "hel.betrnet.io", "port": 51820,
            "pass": "cGtleTpoZWxzaW5raS13Zw==",
            "peerPublicKey": "SERVERPUBKEY="
        })))
        .unwrap();

        assert!(r.conf.contains("[Interface]"));
        assert!(r.conf.contains("PrivateKey = cGtleTpoZWxzaW5raS13Zw=="));
        assert!(r.conf.contains("Endpoint = hel.betrnet.io:51820"));
        assert!(r.conf.contains("PublicKey = SERVERPUBKEY="));
        assert!(r.conf.contains(&format!("MTU = {DEFAULT_MTU}")));
        assert!(r
            .conf
            .contains(&format!("PersistentKeepalive = {DEFAULT_KEEPALIVE}")));
    }

    #[test]
    fn settings_override_mtu_and_keepalive() {
        let r = build(&spec(serde_json::json!({
            "addr": "h.io", "port": 51820, "pass": "k",
            "peerPublicKey": "p", "mtu": "1280", "keepalive": 15
        })))
        .unwrap();
        assert!(r.conf.contains("MTU = 1280"));
        assert!(r.conf.contains("PersistentKeepalive = 15"));
    }

    #[test]
    fn a_missing_peer_key_is_named() {
        let e = build(&spec(serde_json::json!({
            "addr": "h.io", "port": 51820, "pass": "k"
        })));
        assert!(matches!(
            e,
            Err(Error::MissingParam {
                field: "peerPublicKey",
                ..
            })
        ));
    }

    #[test]
    fn preshared_key_is_optional() {
        let without = build(&spec(serde_json::json!({
            "addr": "h.io", "port": 1, "pass": "k", "peerPublicKey": "p"
        })))
        .unwrap();
        assert!(!without.conf.contains("PresharedKey"));

        let with = build(&spec(serde_json::json!({
            "addr": "h.io", "port": 1, "pass": "k", "peerPublicKey": "p", "presharedKey": "psk"
        })))
        .unwrap();
        assert!(with.conf.contains("PresharedKey = psk"));
    }
}
