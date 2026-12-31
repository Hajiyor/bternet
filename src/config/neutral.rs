//! BterNet's own config shape — the one the UI edits.
//!
//! The design's config detail editor has exactly these fields: alias, address,
//! port, password/UUID, path, SNI, ALPN, fingerprint, flow, network
//! (`raw|ws|grpc|xhttp`), camouflage, TLS (`none|tls|reality`), mux,
//! allow-insecure. This struct is that form, and it is deliberately *neutral*:
//! it belongs to no core.
//!
//! Each core's builder in this module takes a `NeutralConfig` and emits that
//! core's own format. Without this middle layer, the editor would have to know
//! whether the user picked Xray or sing-box, and switching a config between
//! cores would mean re-typing it.

use serde::{Deserialize, Serialize};

use crate::engine::{EngineSpec, Protocol};
use crate::error::{Error, Result};

/// Transport network. Matches the `dNet` select: `raw | ws | grpc | xhttp`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Network {
    /// Plain TCP. The design calls this `raw`, Xray calls it `tcp`.
    #[default]
    #[serde(alias = "tcp", alias = "udp", alias = "dns", alias = "doh", alias = "dot", alias = "")]
    Raw,
    Ws,
    Grpc,
    #[serde(alias = "splithttp")]
    Xhttp,
    #[serde(rename = "httpupgrade")]
    HttpUpgrade,
    #[serde(alias = "mkcp")]
    Kcp,
}

impl Network {
    /// Xray's own name for this network.
    pub const fn xray_name(self) -> &'static str {
        match self {
            Network::Raw => "tcp",
            Network::Ws => "ws",
            Network::Grpc => "grpc",
            Network::Xhttp => "xhttp",
            Network::HttpUpgrade => "httpupgrade",
            Network::Kcp => "kcp",
        }
    }
}

/// TLS mode. Matches the `dTls` select: `none | tls | reality`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TlsMode {
    #[default]
    #[serde(alias = "")]
    None,
    #[serde(alias = "xtls")]
    Tls,
    Reality,
}

/// Header camouflage. Matches the `dCam` select: `none | http | srtp`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Camouflage {
    #[default]
    None,
    Http,
    Srtp,
}

/// VLESS flow control. Matches the `dFlow` select: `none | vision`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Flow {
    #[default]
    #[serde(alias = "")]
    None,
    #[serde(alias = "xtls-rprx-vision", alias = "xtls-rprx-vision-udp443")]
    Vision,
}

impl Flow {
    pub const fn xray_value(self) -> Option<&'static str> {
        match self {
            Flow::None => None,
            Flow::Vision => Some("xtls-rprx-vision"),
        }
    }
}

/// TLS fragmentation settings, written here by the `TlsFragment` modifier.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FragmentSettings {
    pub packets: String,
    pub length: String,
    pub interval: String,
}

/// One server, as the user typed it.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NeutralConfig {
    /// Display name. Never reaches a core.
    #[serde(default)]
    pub alias: String,

    pub addr: String,
    pub port: u16,
    /// Password, UUID or pre-shared key, depending on protocol.
    #[serde(default)]
    pub pass: String,

    #[serde(default)]
    pub network: Network,
    #[serde(default)]
    pub tls: TlsMode,
    #[serde(default)]
    pub camouflage: Camouflage,
    #[serde(default)]
    pub flow: Flow,

    /// Request path for `ws` / `grpc` / `xhttp`.
    #[serde(default = "default_path")]
    pub path: String,
    /// TLS SNI. Also the target of the `SniSpoof` modifier.
    #[serde(default)]
    pub sni: Option<String>,
    /// Host header. The `SniSpoof` modifier's fake domain lands here.
    #[serde(default)]
    pub host: Option<String>,
    /// Comma-separated, e.g. `h2,http/1.1`.
    #[serde(default)]
    pub alpn: Option<String>,
    /// uTLS fingerprint, e.g. `chrome`.
    #[serde(default)]
    pub fingerprint: Option<String>,
    /// Reality public key.
    #[serde(default)]
    pub public_key: Option<String>,
    /// Reality short id.
    #[serde(default)]
    pub short_id: Option<String>,
    /// Reality spider path (`spx` in share links).
    #[serde(default)]
    pub spider_x: Option<String>,
    /// XHTTP mode (`auto`, `packet-up`, `stream-up`, `stream-one`).
    #[serde(default)]
    pub xhttp_mode: Option<String>,
    /// Shadowsocks cipher, when the link carried it separately from `pass`.
    #[serde(default)]
    pub method: Option<String>,
    /// VMess `security` (`auto`, `aes-128-gcm`, `chacha20-poly1305`, `none`).
    #[serde(default)]
    pub vmess_security: Option<String>,
    #[serde(default)]
    pub vmess_alter_id: Option<String>,
    #[serde(default)]
    pub encryption: Option<String>,
    #[serde(default)]
    pub authority: Option<String>,
    #[serde(default)]
    pub xhttp_extra: Option<String>,
    #[serde(default)]
    pub final_mask: Option<String>,
    #[serde(default)]
    pub ech: Option<String>,
    #[serde(default)]
    pub pqv: Option<String>,
    #[serde(default)]
    pub cert_sha256: Option<String>,
    #[serde(default)]
    pub verify_peer_name: Option<String>,
    #[serde(default)]
    pub header_type: Option<String>,
    #[serde(default)]
    pub seed: Option<String>,
    #[serde(default)]
    pub mtu: Option<String>,
    #[serde(default)]
    pub tti: Option<String>,
    #[serde(default)]
    pub proxy_type: Option<String>,
    #[serde(default)]
    pub ss_plugin: Option<String>,
    #[serde(default)]
    pub obfs: Option<String>,
    #[serde(default)]
    pub obfs_password: Option<String>,
    #[serde(default)]
    pub server_ports: Option<String>,
    #[serde(default)]
    pub hop_interval: Option<String>,
    #[serde(default)]
    pub congestion_control: Option<String>,
    #[serde(default)]
    pub udp_relay_mode: Option<String>,
    #[serde(default)]
    pub up_mbps: Option<String>,
    #[serde(default)]
    pub down_mbps: Option<String>,
    #[serde(default)]
    pub certificate_pin: Option<String>,
    #[serde(default)]
    pub shadow_tls_version: Option<String>,

    #[serde(default)]
    pub mux: bool,
    #[serde(default)]
    pub allow_insecure: bool,

    /// Set by the `TlsFragment` modifier. Absent means no fragmentation.
    #[serde(default)]
    pub fragment: Option<FragmentSettings>,

    /// Raw core JSON, for `Protocol::CustomJson`. Passed through untouched.
    #[serde(default)]
    pub raw_json: Option<serde_json::Value>,
}

fn default_path() -> String {
    "/".into()
}

impl NeutralConfig {
    /// Pull a `NeutralConfig` out of a spec's params.
    pub fn from_spec(spec: &EngineSpec) -> Result<Self> {
        let cfg: NeutralConfig =
            serde_json::from_value(spec.params.clone()).map_err(|e| Error::BadParams {
                engine: spec.engine,
                reason: e.to_string(),
            })?;
        cfg.validate(spec)?;
        Ok(cfg)
    }

    fn validate(&self, spec: &EngineSpec) -> Result<()> {
        if self.addr.trim().is_empty() {
            return Err(Error::MissingParam {
                engine: spec.engine,
                field: "addr",
            });
        }
        if self.port == 0 {
            return Err(Error::BadParams {
                engine: spec.engine,
                reason: "port must not be 0".into(),
            });
        }
        // Reality carries its key material outside the password field.
        if self.tls == TlsMode::Reality && self.public_key.is_none() {
            return Err(Error::MissingParam {
                engine: spec.engine,
                field: "publicKey",
            });
        }
        Ok(())
    }

    /// The SNI a core should actually present: explicit SNI, else the Host
    /// header (what every other client does for CDN-fronted configs), else
    /// the address.
    pub fn effective_sni(&self) -> &str {
        fn set(o: &Option<String>) -> Option<&str> {
            o.as_deref().filter(|s| !s.trim().is_empty())
        }
        set(&self.sni).or(set(&self.host)).unwrap_or(&self.addr)
    }

    /// ALPN split into a list, as cores want it.
    pub fn alpn_list(&self) -> Vec<String> {
        self.alpn
            .as_deref()
            .map(|s| {
                s.split(',')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn is_tls(&self) -> bool {
        matches!(self.tls, TlsMode::Tls | TlsMode::Reality)
    }
}

/// Protocol name as Xray writes it in an outbound.
pub fn xray_protocol(p: Protocol) -> Option<&'static str> {
    match p {
        Protocol::Vless => Some("vless"),
        Protocol::VMess => Some("vmess"),
        Protocol::Trojan => Some("trojan"),
        Protocol::Shadowsocks => Some("shadowsocks"),
        Protocol::SocksHttp => Some("socks"),
        Protocol::WireGuard => Some("wireguard"),
        _ => None,
    }
}

/// Protocol name as sing-box writes it in an outbound.
pub fn singbox_protocol(p: Protocol) -> Option<&'static str> {
    match p {
        Protocol::Hysteria2 => Some("hysteria2"),
        Protocol::AnyTls => Some("anytls"),
        Protocol::Hysteria => Some("hysteria"),
        Protocol::Tuic => Some("tuic"),
        Protocol::ShadowTls => Some("shadowtls"),
        Protocol::Vless => Some("vless"),
        Protocol::Trojan => Some("trojan"),
        Protocol::Shadowsocks => Some("shadowsocks"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::EngineId;

    fn spec(params: serde_json::Value) -> EngineSpec {
        EngineSpec {
            engine: EngineId::Xray,
            protocol: Protocol::Vless,
            params,
            modifiers: vec![],
            upstream: None,
        }
    }

    /// The design's own first sample config (`CFGS[0]`, Frankfurt-01).
    #[test]
    fn parses_a_reality_config_from_the_design() {
        let cfg = NeutralConfig::from_spec(&spec(serde_json::json!({
            "alias": "Frankfurt-01",
            "addr": "fra01.betrnet.io",
            "port": 443,
            "pass": "8f2c1d90-4b7a-4e11-9a02",
            "flow": "vision",
            "network": "raw",
            "tls": "reality",
            "sni": "www.speedtest.net",
            "publicKey": "kQx2…"
        })))
        .unwrap();

        assert_eq!(cfg.flow, Flow::Vision);
        assert_eq!(cfg.tls, TlsMode::Reality);
        assert_eq!(cfg.network.xray_name(), "tcp");
        assert_eq!(cfg.effective_sni(), "www.speedtest.net");
    }

    #[test]
    fn sni_falls_back_to_address() {
        let cfg = NeutralConfig::from_spec(&spec(serde_json::json!({
            "addr": "ams02.betrnet.io", "port": 2087
        })))
        .unwrap();
        assert_eq!(cfg.effective_sni(), "ams02.betrnet.io");
    }

    #[test]
    fn reality_without_a_public_key_is_rejected() {
        let e = NeutralConfig::from_spec(&spec(serde_json::json!({
            "addr": "x.io", "port": 443, "tls": "reality"
        })));
        assert!(matches!(e, Err(Error::MissingParam { field: "publicKey", .. })));
    }

    #[test]
    fn alpn_splits() {
        let cfg = NeutralConfig::from_spec(&spec(serde_json::json!({
            "addr": "x.io", "port": 443, "alpn": "h2, http/1.1"
        })))
        .unwrap();
        assert_eq!(cfg.alpn_list(), vec!["h2", "http/1.1"]);
    }

    #[test]
    fn defaults_match_the_editors_initial_state() {
        let cfg = NeutralConfig::from_spec(&spec(serde_json::json!({
            "addr": "x.io", "port": 1
        })))
        .unwrap();
        assert_eq!(cfg.path, "/");
        assert_eq!(cfg.network, Network::Raw);
        assert_eq!(cfg.tls, TlsMode::None);
        assert!(!cfg.mux);
    }
}
