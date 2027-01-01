//! Full share-link & subscription parser in pure Rust.
//!
//! Supports `vless://`, `vmess://`, `trojan://`, `ss://`, `hysteria2://`, `hy2://`,
//! `tuic://`, plus base64-encoded subscription bodies. Preserves every Reality,
//! TLS, WS, gRPC, xhttp, ALPN, fingerprint, and obfs parameter for Xray/sing-box.

use std::collections::BTreeMap;

use base64::Engine as _;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::engine::modifiers::{ModifierId, ModifierSpec};
use crate::engine::registry::Registry;
use crate::engine::supervisor::{ChainSpec, LinkSpec};
use crate::engine::{EngineId, Protocol};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredConfig {
    pub id: String,
    pub name: String,
    pub cc: String,
    pub addr: String,
    pub port: u16,
    pub pass: String,
    pub protocol: Protocol,
    pub proto_label: String,
    pub network: String,
    pub tls: String,
    pub sni: String,
    pub path: String,
    pub flow: String,
    pub allow_insecure: bool,
    #[serde(default)]
    pub extra: BTreeMap<String, String>,
    #[serde(default)]
    pub ping_ms: Option<i32>,
    #[serde(default)]
    pub sub_url: Option<String>,
    #[serde(default)]
    pub raw_uri: Option<String>,
}

fn canonical_extra_key(key: &str) -> &str {
    match key {
        "pbk" => "publicKey",
        "sid" => "shortId",
        "fp" => "fingerprint",
        "spx" => "spiderX",
        "mode" => "xhttpMode",
        "scy" => "vmessSecurity",
        "aid" => "vmessAlterId",
        "obfs-password" => "obfsPassword",
        "pinSHA256" => "certSha256",
        "congestion_control" => "congestionControl",
        "udp_relay_mode" => "udpRelayMode",
        other => other,
    }
}

impl StoredConfig {
    pub fn display_name(&self) -> String {
        let (_, clean) = extract_flag_and_clean_name(&self.name);
        if clean.is_empty() {
            format!("{} — {}", self.proto_label, self.addr)
        } else {
            clean
        }
    }

    pub fn resolved_cc(&self) -> String {
        let (detected, _) = extract_flag_and_clean_name(&self.name);
        if !detected.is_empty() {
            detected
        } else {
            self.cc.clone()
        }
    }

    /// Reconstructs a standard share link (or returns the preserved raw URI) for clipboard copy.
    pub fn to_share_link(&self) -> String {
        if let Some(raw) = &self.raw_uri {
            let t = raw.trim();
            if !t.is_empty() {
                return t.to_owned();
            }
        }
        if let Some(raw_json) = self.extra.get("rawJson") {
            return raw_json.clone();
        }
        if let Some(raw_conf) = self.extra.get("rawConf") {
            return raw_conf.clone();
        }
        if let Some(raw_ovpn) = self.extra.get("rawOvpn") {
            return raw_ovpn.clone();
        }
        let host = if self.addr.contains(':') && !self.addr.starts_with('[') {
            format!("[{}]", self.addr)
        } else {
            self.addr.clone()
        };
        let frag = pct_encode(&self.name);
        match self.protocol {
            Protocol::VMess => {
                let obj = json!({
                    "v": "2",
                    "ps": self.name,
                    "add": self.addr,
                    "port": self.port,
                    "id": self.pass,
                    "aid": self.extra.get("vmessAlterId").cloned().unwrap_or_else(|| "0".into()),
                    "scy": self.extra.get("vmessSecurity").cloned().unwrap_or_else(|| "auto".into()),
                    "net": if self.network == "raw" { "tcp" } else { &self.network },
                    "type": "none",
                    "host": self.extra.get("host").cloned().unwrap_or_else(|| self.sni.clone()),
                    "path": self.path,
                    "tls": if self.tls == "none" { "" } else { &self.tls },
                    "sni": self.sni,
                });
                let encoded = base64::engine::general_purpose::STANDARD.encode(obj.to_string());
                format!("vmess://{encoded}")
            }
            Protocol::Shadowsocks => {
                let method = self
                    .extra
                    .get("method")
                    .map(String::as_str)
                    .unwrap_or("aes-256-gcm");
                let creds = base64::engine::general_purpose::STANDARD
                    .encode(format!("{method}:{}", self.pass));
                format!("ss://{creds}@{host}:{}#{frag}", self.port)
            }
            _ => {
                let scheme = match self.protocol {
                    Protocol::Vless => "vless",
                    Protocol::Trojan => "trojan",
                    Protocol::Hysteria2 => "hysteria2",
                    Protocol::Hysteria => "hysteria",
                    Protocol::AnyTls => "anytls",
                    Protocol::Tuic => "tuic",
                    Protocol::SocksHttp => "socks5",
                    Protocol::Ssh => "ssh",
                    Protocol::WireGuard => "wireguard",
                    Protocol::Dnstt => "dnstt",
                    Protocol::DnsttSsh => "dnstt+ssh",
                    Protocol::Slipstream => "slipstream",
                    Protocol::MasterDns => "masterdns",
                    Protocol::VayDns => "vaydns",
                    Protocol::Mhrv => "mhrv",
                    _ => "vless",
                };
                let mut params: Vec<(String, String)> = Vec::new();
                if !self.network.is_empty() {
                    let net = if self.network == "raw" { "tcp" } else { &self.network };
                    params.push(("type".into(), net.into()));
                }
                if !self.tls.is_empty() && self.tls != "none" {
                    params.push(("security".into(), self.tls.clone()));
                }
                if !self.sni.is_empty() {
                    params.push(("sni".into(), self.sni.clone()));
                }
                if !self.path.is_empty() && self.path != "/" {
                    params.push(("path".into(), self.path.clone()));
                }
                if !self.flow.is_empty() && self.flow != "none" {
                    params.push(("flow".into(), self.flow.clone()));
                }
                if self.allow_insecure {
                    params.push(("allowInsecure".into(), "1".into()));
                }
                for (k, v) in &self.extra {
                    let key = match k.as_str() {
                        "publicKey" => "pbk",
                        "shortId" => "sid",
                        "fingerprint" => "fp",
                        "spiderX" => "spx",
                        "xhttpMode" => "mode",
                        "obfsPassword" => "obfs-password",
                        "certSha256" => "pinSHA256",
                        other => other,
                    };
                    if !v.is_empty() {
                        params.push((key.into(), v.clone()));
                    }
                }
                let query = if params.is_empty() {
                    String::new()
                } else {
                    let q: Vec<String> = params
                        .into_iter()
                        .map(|(k, v)| format!("{}={}", pct_encode(&k), pct_encode(&v)))
                        .collect();
                    format!("?{}", q.join("&"))
                };
                let user = if self.pass.is_empty() {
                    String::new()
                } else {
                    format!("{}@", pct_encode(&self.pass))
                };
                format!("{scheme}://{user}{host}:{}{query}#{frag}", self.port)
            }
        }
    }

    pub fn to_chain(
        &self,
        socks_port: u16,
        http_port: Option<u16>,
        sniffing: bool,
        core_log_level: &str,
        sni_spoof: Option<(&str, Option<&str>)>,
        tls_fragment: Option<(&str, &str, &str)>,
        preferred_core: Option<EngineId>,
        is_core_available: impl Fn(EngineId) -> bool,
    ) -> ChainSpec {
        let mut params = serde_json::Map::new();
        for (k, v) in &self.extra {
            if k == "rawJson" {
                if let Ok(parsed) = serde_json::from_str::<Value>(v) {
                    params.insert("rawJson".into(), parsed);
                    continue;
                }
            }
            let canon = canonical_extra_key(k);
            params
                .entry(canon.to_owned())
                .or_insert_with(|| Value::String(v.clone()));
        }
        params.insert("alias".into(), json!(self.name));
        params.insert("addr".into(), json!(self.addr));
        params.insert("port".into(), json!(self.port));
        params.insert("pass".into(), json!(self.pass));
        params.insert("network".into(), json!(self.network));
        params.insert("tls".into(), json!(self.tls));
        params.insert("flow".into(), json!(self.flow));
        params.insert("path".into(), json!(self.path));
        if !self.sni.is_empty() {
            params.insert("sni".into(), json!(self.sni));
        }
        params.insert("allowInsecure".into(), json!(self.allow_insecure));
        params.insert("sniffing".into(), json!(sniffing));
        params.insert("coreLogLevel".into(), json!(core_log_level));

        let is_zurvan_dns = self
            .extra
            .get("dnsTunnelEngine")
            .map(String::as_str)
            == Some("zurvan")
            || self.extra.contains_key("dnsTunnelProtocol")
            || (matches!(
                self.protocol,
                Protocol::Dnstt | Protocol::VayDns | Protocol::Slipstream | Protocol::MasterDns
            ) && self.network.eq_ignore_ascii_case("dns"));

        let mut engines = if is_zurvan_dns {
            vec![EngineId::Zurvan]
        } else {
            Registry::chain_for(self.protocol)
        };
        if let Some(pref) = preferred_core {
            if let Some(last_eng) = engines.last_mut() {
                let supported = match pref {
                    EngineId::Zurvan => matches!(
                        self.protocol,
                        Protocol::Vless
                            | Protocol::VMess
                            | Protocol::Trojan
                            | Protocol::Shadowsocks
                            | Protocol::Hysteria2
                            | Protocol::Tuic
                    ),
                    EngineId::SingBox => matches!(
                        self.protocol,
                        Protocol::Hysteria2
                            | Protocol::Hysteria
                            | Protocol::AnyTls
                            | Protocol::Tuic
                            | Protocol::ShadowTls
                            | Protocol::Vless
                            | Protocol::Trojan
                            | Protocol::Shadowsocks
                    ),
                    EngineId::Xray => matches!(
                        self.protocol,
                        Protocol::Vless
                            | Protocol::VMess
                            | Protocol::Trojan
                            | Protocol::Shadowsocks
                            | Protocol::SocksHttp
                            | Protocol::CustomJson
                    ),
                    _ => false,
                };
                if supported && is_core_available(pref) {
                    *last_eng = pref;
                }
            }
        } else {
            // Default / Auto mode: prefer Zurvan core whenever it supports the protocol
            // and is installed (unless TLS Fragment is explicitly enabled, which requires Xray).
            // Runtime stability fallback to Xray is handled in `start_selected_connection` / `CoreExited`.
            let zurvan_supported = matches!(
                self.protocol,
                Protocol::Vless
                    | Protocol::VMess
                    | Protocol::Trojan
                    | Protocol::Shadowsocks
                    | Protocol::Hysteria2
                    | Protocol::Tuic
            );
            let needs_xray_fragment = tls_fragment.is_some()
                && matches!(
                    self.protocol,
                    Protocol::Vless | Protocol::VMess | Protocol::Trojan | Protocol::Shadowsocks
                )
                && (self.tls.eq_ignore_ascii_case("tls")
                    || self.tls.eq_ignore_ascii_case("reality"));

            if zurvan_supported && !needs_xray_fragment && is_core_available(EngineId::Zurvan) {
                if let Some(last_eng) = engines.last_mut() {
                    *last_eng = EngineId::Zurvan;
                }
            } else if self.allow_insecure
                && self.tls.eq_ignore_ascii_case("tls")
                && !params.contains_key("certSha256")
                && engines.last() == Some(&EngineId::Xray)
            {
                // Xray 26+ removed `allowInsecure` without a SHA-256 cert pin.
                // Automatically route insecure TLS links to sing-box or Zurvan when available.
                if matches!(
                    self.protocol,
                    Protocol::Vless | Protocol::Trojan | Protocol::Shadowsocks
                ) && is_core_available(EngineId::SingBox)
                {
                    if let Some(last_eng) = engines.last_mut() {
                        *last_eng = EngineId::SingBox;
                    }
                } else if matches!(
                    self.protocol,
                    Protocol::Vless | Protocol::VMess | Protocol::Trojan | Protocol::Shadowsocks
                ) && is_core_available(EngineId::Zurvan)
                {
                    if let Some(last_eng) = engines.last_mut() {
                        *last_eng = EngineId::Zurvan;
                    }
                }
            }
        }
        let terminal_engine = engines.last().copied();
        let mut modifiers = Vec::new();
        let tls_proto = matches!(
            self.protocol,
            Protocol::Vless | Protocol::VMess | Protocol::Trojan | Protocol::Shadowsocks
        );
        let is_tls = self.tls.eq_ignore_ascii_case("tls");
        let is_reality = self.tls.eq_ignore_ascii_case("reality");
        if tls_proto && is_tls {
            if matches!(
                terminal_engine,
                Some(EngineId::Xray | EngineId::SingBox | EngineId::Zurvan)
            ) {
                if let Some((host, fake_domain)) = sni_spoof {
                    if !host.trim().is_empty() {
                        let mut m = json!({ "sniHost": host.trim() });
                        if let Some(fake) = fake_domain.map(str::trim).filter(|s| !s.is_empty()) {
                            m["fakeDomain"] = json!(fake);
                        }
                        modifiers.push(ModifierSpec {
                            id: ModifierId::SniSpoof,
                            params: m,
                        });
                    }
                }
            }
        }
        if tls_proto && (is_tls || is_reality) && terminal_engine == Some(EngineId::Xray) {
            if let Some((packets, len, intv)) = tls_fragment {
                let packets = if packets.trim().is_empty() {
                    "tlshello"
                } else {
                    packets.trim()
                };
                modifiers.push(ModifierSpec {
                    id: ModifierId::TlsFragment,
                    params: json!({
                        "packets": packets,
                        "length": len.trim(),
                        "interval": intv.trim(),
                    }),
                });
            }
        }

        let last = engines.len().saturating_sub(1);
        let links = engines
            .into_iter()
            .enumerate()
            .map(|(i, engine)| LinkSpec {
                engine,
                protocol: self.protocol,
                params: Value::Object(params.clone()),
                modifiers: if i == last { modifiers.clone() } else { vec![] },
            })
            .collect();

        ChainSpec {
            links,
            socks_port: Some(socks_port),
            http_port,
        }
    }
}

pub enum PasteKind {
    Empty,
    Subscription(String),
    Configs(Vec<StoredConfig>),
}

pub fn classify_paste(input: &str) -> PasteKind {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return PasteKind::Empty;
    }
    if !trimmed.contains('\n')
        && (trimmed.starts_with("https://") || trimmed.starts_with("http://"))
    {
        return PasteKind::Subscription(trimmed.to_owned());
    }
    let configs = parse_many(trimmed, None);
    if configs.is_empty() {
        PasteKind::Empty
    } else {
        PasteKind::Configs(configs)
    }
}

pub const ALL_PROTOCOLS: &[(Protocol, &str, &str)] = &[
    (Protocol::Vless, "VLESS", "Xray · Reality / TLS / WS / gRPC"),
    (Protocol::VMess, "VMess", "Xray · TLS / WS / TCP"),
    (Protocol::Trojan, "Trojan", "Xray · TLS / gRPC"),
    (Protocol::Shadowsocks, "Shadowsocks", "Xray / sing-box · AEAD"),
    (Protocol::ShadowTls, "ShadowTLS", "sing-box · ShadowTLS v3"),
    (Protocol::Hysteria2, "Hysteria2", "sing-box · QUIC"),
    (Protocol::Hysteria, "Hysteria", "sing-box · QUIC v1"),
    (Protocol::AnyTls, "AnyTLS", "sing-box · AnyTLS"),
    (Protocol::Tuic, "TUIC", "sing-box · QUIC v5"),
    (Protocol::WireGuard, "WireGuard", "تونل کامل / Xray"),
    (Protocol::OpenVpn, "OpenVPN", "تونل کامل OpenVPN"),
    (Protocol::Ssh, "SSH", "تونل SOCKS روی SSH"),
    (Protocol::SocksHttp, "SOCKS / HTTP", "پروکسی استاندارد"),
    (Protocol::Dnstt, "DNSTT", "تونل DNS"),
    (Protocol::DnsttSsh, "DNSTT + SSH", "زنجیره DNS + SSH"),
    (Protocol::MasterDns, "MasterDNS", "تونل DNS پیشرفته"),
    (Protocol::VayDns, "VayDNS", "تونل DNS"),
    (Protocol::Slipstream, "Slipstream", "تونل ضدسانسور"),
    (Protocol::Mhrv, "MasterHttpRelayVPN", "رله HTTP"),
    (Protocol::CustomJson, "Custom JSON", "کانفیگ کامل Xray JSON"),
];

pub fn parse_many(body: &str, sub_url: Option<&str>) -> Vec<StoredConfig> {
    let trimmed = body.trim();
    // Raw Xray JSON config
    if trimmed.starts_with('{') && serde_json::from_str::<Value>(trimmed).is_ok() {
        let mut extra = BTreeMap::new();
        extra.insert("rawJson".into(), trimmed.to_owned());
        return vec![StoredConfig {
            id: uuid::Uuid::new_v4().to_string(),
            name: "Custom Xray JSON".into(),
            cc: String::new(),
            addr: "custom.json".into(),
            port: 443,
            pass: String::new(),
            protocol: Protocol::CustomJson,
            proto_label: "Custom JSON".into(),
            network: "raw".into(),
            tls: "none".into(),
            sni: String::new(),
            path: "/".into(),
            flow: "none".into(),
            allow_insecure: false,
            extra,
            ping_ms: None,
            sub_url: sub_url.map(str::to_owned),
            raw_uri: None,
        }];
    }
    // Raw WireGuard .conf
    if trimmed.contains("[Interface]") && trimmed.contains("[Peer]") {
        let mut extra = BTreeMap::new();
        extra.insert("rawConf".into(), trimmed.to_owned());
        let endpoint = trimmed
            .lines()
            .find_map(|l| l.trim().strip_prefix("Endpoint").and_then(|r| r.split_once('=')).map(|(_, v)| v.trim().to_owned()))
            .unwrap_or_else(|| "wireguard:51820".into());
        let (addr, port) = endpoint
            .rsplit_once(':')
            .map(|(h, p)| (h.to_owned(), p.parse().unwrap_or(51820)))
            .unwrap_or((endpoint, 51820));
        return vec![StoredConfig {
            id: uuid::Uuid::new_v4().to_string(),
            name: format!("WireGuard — {addr}"),
            cc: String::new(),
            addr,
            port,
            pass: String::new(),
            protocol: Protocol::WireGuard,
            proto_label: "WireGuard".into(),
            network: "udp".into(),
            tls: "none".into(),
            sni: String::new(),
            path: "/".into(),
            flow: "none".into(),
            allow_insecure: false,
            extra,
            ping_ms: None,
            sub_url: sub_url.map(str::to_owned),
            raw_uri: None,
        }];
    }
    // Raw OpenVPN .ovpn
    if trimmed.contains("remote ") && (trimmed.contains("client") || trimmed.contains("<ca>")) {
        let mut extra = BTreeMap::new();
        extra.insert("rawOvpn".into(), trimmed.to_owned());
        let (addr, port) = trimmed
            .lines()
            .find_map(|l| {
                let mut parts = l.trim().split_whitespace();
                (parts.next() == Some("remote")).then(|| {
                    let h = parts.next().unwrap_or("openvpn").to_owned();
                    let p = parts.next().and_then(|s| s.parse().ok()).unwrap_or(1194);
                    (h, p)
                })
            })
            .unwrap_or_else(|| ("openvpn".into(), 1194));
        return vec![StoredConfig {
            id: uuid::Uuid::new_v4().to_string(),
            name: format!("OpenVPN — {addr}"),
            cc: String::new(),
            addr,
            port,
            pass: String::new(),
            protocol: Protocol::OpenVpn,
            proto_label: "OpenVPN".into(),
            network: "udp".into(),
            tls: "tls".into(),
            sni: String::new(),
            path: "/".into(),
            flow: "none".into(),
            allow_insecure: false,
            extra,
            ping_ms: None,
            sub_url: sub_url.map(str::to_owned),
            raw_uri: None,
        }];
    }

    let direct: Vec<StoredConfig> = body
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .filter_map(|l| parse_one(l, sub_url))
        .collect();
    if !direct.is_empty() {
        return direct;
    }
    // Subscription bodies are commonly base64-encoded.
    if let Some(decoded) = decode_b64_text(trimmed) {
        return decoded
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .filter_map(|l| parse_one(l, sub_url))
            .collect();
    }
    Vec::new()
}

fn parse_one(line: &str, sub_url: Option<&str>) -> Option<StoredConfig> {
    let mut parsed = if line.starts_with("vless://") {
        parse_url_like(line, Protocol::Vless, "VLESS", sub_url)
    } else if line.starts_with("trojan://") {
        parse_url_like(line, Protocol::Trojan, "Trojan", sub_url)
    } else if line.starts_with("hysteria2://") || line.starts_with("hy2://") {
        parse_url_like(line, Protocol::Hysteria2, "Hysteria2", sub_url)
    } else if line.starts_with("hysteria://") {
        parse_url_like(line, Protocol::Hysteria, "Hysteria", sub_url)
    } else if line.starts_with("anytls://") {
        parse_url_like(line, Protocol::AnyTls, "AnyTLS", sub_url)
    } else if line.starts_with("tuic://") {
        parse_url_like(line, Protocol::Tuic, "TUIC", sub_url)
    } else if line.starts_with("socks://") || line.starts_with("socks5://") || line.starts_with("http://") {
        parse_url_like(line, Protocol::SocksHttp, "SOCKS / HTTP", sub_url)
    } else if line.starts_with("ssh://") {
        parse_url_like(line, Protocol::Ssh, "SSH", sub_url)
    } else if line.starts_with("wireguard://") || line.starts_with("wg://") {
        parse_url_like(line, Protocol::WireGuard, "WireGuard", sub_url)
    } else if line.starts_with("vmess://") {
        parse_vmess(line, sub_url)
    } else if line.starts_with("ss://") {
        parse_ss(line, sub_url)
    } else if line.starts_with("dnst://") {
        parse_zurvan_dnst(line, sub_url)
    } else if line.starts_with("dnstt://") {
        parse_dnstt(line, Protocol::Dnstt, "DNSTT", sub_url)
    } else if line.starts_with("dnstt+ssh://") || line.starts_with("dnstt-ssh://") {
        parse_dnstt(line, Protocol::DnsttSsh, "DNSTT + SSH", sub_url)
    } else if line.starts_with("slipstream://") {
        parse_url_like(line, Protocol::Slipstream, "Slipstream", sub_url)
    } else if line.starts_with("masterdns://") {
        parse_url_like(line, Protocol::MasterDns, "MasterDNS", sub_url)
    } else if line.starts_with("vaydns://") {
        parse_url_like(line, Protocol::VayDns, "VayDNS", sub_url)
    } else if line.starts_with("mhrv://") {
        parse_url_like(line, Protocol::Mhrv, "MasterHttpRelayVPN", sub_url)
    } else {
        None
    }?;
    parsed.raw_uri = Some(line.to_owned());
    Some(parsed)
}

fn parse_zurvan_dnst(line: &str, sub_url: Option<&str>) -> Option<StoredConfig> {
    let url = reqwest::Url::parse(line).ok()?;
    let domain = url.host_str()?.trim_matches(&['[', ']'][..]).to_owned();
    if domain.is_empty() {
        return None;
    }
    let port = url.port().unwrap_or(53);

    let segments: Vec<&str> = url
        .path_segments()
        .map(|s| s.filter(|seg| !seg.is_empty()).collect())
        .unwrap_or_default();

    let raw_proto = segments
        .first()
        .copied()
        .unwrap_or("dnstt")
        .to_ascii_lowercase();
    let (dns_proto, protocol, label) = match raw_proto.as_str() {
        "vaydns" => ("vaydns", Protocol::VayDns, "VayDNS"),
        "slipstream" => ("slipstream", Protocol::Slipstream, "SlipStream"),
        "masterdns" | "masterdnsvpn" => ("masterdns", Protocol::MasterDns, "MasterDNS"),
        "noizdns" => ("noizdns", Protocol::Dnstt, "NoizDNS"),
        "iodine" => ("iodine", Protocol::Dnstt, "Iodine"),
        _ => ("dnstt", Protocol::Dnstt, "DNSTT"),
    };
    let backend = segments.get(1).copied().unwrap_or("custom").to_owned();

    let mut q = BTreeMap::new();
    for (k, v) in url.query_pairs() {
        q.insert(k.into_owned(), v.into_owned());
    }

    let mut extra = BTreeMap::new();
    extra.insert("dnsTunnelEngine".into(), "zurvan".into());
    extra.insert("dnsTunnelProtocol".into(), dns_proto.into());
    extra.insert("domain".into(), domain.clone());
    extra.insert("nameserver".into(), domain.clone());
    if !backend.is_empty() {
        extra.insert("backend".into(), backend);
    }

    let auth_token = q
        .get("token")
        .or_else(|| q.get("auth_token"))
        .filter(|s| !s.is_empty())
        .cloned();
    if let Some(t) = &auth_token {
        extra.insert("auth_token".into(), t.clone());
    }
    if let Some(pk) = q
        .get("pubkey")
        .or_else(|| q.get("publicKey"))
        .or_else(|| q.get("pbk"))
        .filter(|s| !s.is_empty())
    {
        extra.insert("pubkey".into(), pk.clone());
        extra.insert("publicKey".into(), pk.clone());
    }
    if let Some(res) = q
        .get("resolvers")
        .or_else(|| q.get("resolver"))
        .filter(|s| !s.is_empty())
    {
        extra.insert("resolvers".into(), res.clone());
    }
    if let Some(rt) = q
        .get("record-type")
        .or_else(|| q.get("record_type"))
        .filter(|s| !s.is_empty())
    {
        extra.insert("record_type".into(), rt.clone());
    }
    if let Some(cid) = q
        .get("clientid-size")
        .or_else(|| q.get("clientid_size"))
        .filter(|s| !s.is_empty())
    {
        extra.insert("clientid_size".into(), cid.clone());
    }
    if let Some(ql) = q
        .get("qname-len")
        .or_else(|| q.get("max_qname_len"))
        .filter(|s| !s.is_empty())
    {
        extra.insert("max_qname_len".into(), ql.clone());
    }
    if let Some(dc) = q
        .get("dnstt-compat")
        .or_else(|| q.get("dnstt_compat"))
        .filter(|s| !s.is_empty())
    {
        extra.insert("dnstt_compat".into(), dc.clone());
    }
    for key in ["cert", "alpn", "sni", "mkey", "encryption", "schedule", "method", "password"] {
        if let Some(val) = q.get(key).filter(|s| !s.is_empty()) {
            extra.insert(key.into(), val.clone());
        }
    }
    if let Some(ss_port) = q.get("port").filter(|s| !s.is_empty()) {
        extra.insert("ssPort".into(), ss_port.clone());
    }

    let raw_remark = url
        .fragment()
        .map(pct_decode)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| format!("{label} — {domain}"));
    let (cc, clean_name) = extract_flag_and_clean_name(&raw_remark);
    let remark = if clean_name.is_empty() {
        format!("{label} — {domain}")
    } else {
        clean_name
    };

    Some(StoredConfig {
        id: uuid::Uuid::new_v4().to_string(),
        cc,
        name: remark,
        addr: domain,
        port,
        pass: auth_token.unwrap_or_default(),
        protocol,
        proto_label: label.into(),
        network: "dns".into(),
        tls: "none".into(),
        sni: q.get("sni").cloned().unwrap_or_default(),
        path: url.path().to_owned(),
        flow: "none".into(),
        allow_insecure: false,
        extra,
        ping_ms: None,
        sub_url: sub_url.map(str::to_owned),
        raw_uri: None,
    })
}

fn parse_dnstt(
    line: &str,
    protocol: Protocol,
    label: &str,
    sub_url: Option<&str>,
) -> Option<StoredConfig> {
    let rest = line
        .strip_prefix("dnstt://")
        .or_else(|| line.strip_prefix("dnstt+ssh://"))
        .or_else(|| line.strip_prefix("dnstt-ssh://"))?;

    // Format 1: Base64-encoded JSON payload (e.g. dnstt://<base64-json>#remark)
    let (main_part, frag_part) = match rest.split_once('#') {
        Some((m, f)) => (m.trim(), pct_decode(f)),
        None => (rest.trim(), String::new()),
    };
    if !main_part.contains('?') && !main_part.contains('@') && !main_part.contains('.') {
        if let Some(decoded) = decode_b64_text(main_part) {
            if let Ok(v) = serde_json::from_str::<Value>(&decoded) {
                let ns = v["nameserver"]
                    .as_str()
                    .or_else(|| v["domain"].as_str())
                    .or_else(|| v["ns"].as_str())
                    .or_else(|| v["host"].as_str())
                    .or_else(|| v["addr"].as_str())
                    .unwrap_or_default()
                    .to_owned();
                let pubkey = v["publicKey"]
                    .as_str()
                    .or_else(|| v["pubkey"].as_str())
                    .or_else(|| v["pbk"].as_str())
                    .or_else(|| v["key"].as_str())
                    .unwrap_or_default()
                    .to_owned();
                if !ns.is_empty() || !pubkey.is_empty() {
                    let mut extra = BTreeMap::new();
                    if !ns.is_empty() {
                        extra.insert("nameserver".into(), ns.clone());
                    }
                    if !pubkey.is_empty() {
                        extra.insert("publicKey".into(), pubkey.clone());
                    }
                    if let Some(t) = v["transport"].as_str().filter(|s| !s.is_empty()) {
                        extra.insert("transport".into(), t.to_lowercase());
                    }
                    if let Some(r) = v["resolver"]
                        .as_str()
                        .or_else(|| v["doh"].as_str())
                        .or_else(|| v["dot"].as_str())
                        .or_else(|| v["udp"].as_str())
                        .filter(|s| !s.is_empty())
                    {
                        extra.insert("resolver".into(), r.to_owned());
                    }
                    let raw_remark = v["ps"]
                        .as_str()
                        .or_else(|| v["name"].as_str())
                        .or_else(|| v["remark"].as_str())
                        .filter(|s| !s.trim().is_empty())
                        .map(str::to_owned)
                        .or_else(|| (!frag_part.trim().is_empty()).then_some(frag_part.clone()))
                        .unwrap_or_else(|| format!("{label} — {ns}"));
                    let (cc, clean_name) = extract_flag_and_clean_name(&raw_remark);
                    let remark = if clean_name.is_empty() {
                        format!("{label} — {ns}")
                    } else {
                        clean_name
                    };
                    let port = v["port"]
                        .as_u64()
                        .or_else(|| v["port"].as_str().and_then(|s| s.parse().ok()))
                        .unwrap_or(53) as u16;
                    return Some(StoredConfig {
                        id: uuid::Uuid::new_v4().to_string(),
                        cc,
                        name: remark,
                        addr: ns,
                        port,
                        pass: pubkey,
                        protocol,
                        proto_label: label.into(),
                        network: extra
                            .get("transport")
                            .cloned()
                            .unwrap_or_else(|| "doh".into()),
                        tls: "none".into(),
                        sni: String::new(),
                        path: "/".into(),
                        flow: "none".into(),
                        allow_insecure: false,
                        extra,
                        ping_ms: None,
                        sub_url: sub_url.map(str::to_owned),
                        raw_uri: None,
                    });
                }
            }
        }
    }

    // Format 2: Standard URL-like form:
    //   dnstt://<pubkey>@<nameserver>[:port]?transport=doh&resolver=...#remark
    //   dnstt://<nameserver>?pubkey=<key>&doh=...#remark
    let normalized = if line.starts_with("dnstt+ssh://") {
        line.replacen("dnstt+ssh://", "dnstt://", 1)
    } else if line.starts_with("dnstt-ssh://") {
        line.replacen("dnstt-ssh://", "dnstt://", 1)
    } else {
        line.to_owned()
    };
    let url = reqwest::Url::parse(&normalized).ok()?;
    let host = url
        .host_str()
        .map(|h| h.trim_matches(&['[', ']'][..]).to_owned())
        .unwrap_or_default();
    let port = url.port().unwrap_or(53);

    let mut q = BTreeMap::new();
    for (k, v) in url.query_pairs() {
        q.insert(k.into_owned(), v.into_owned());
    }

    let nameserver = q
        .get("nameserver")
        .or_else(|| q.get("domain"))
        .or_else(|| q.get("ns"))
        .filter(|s| !s.is_empty())
        .cloned()
        .unwrap_or_else(|| host.clone());
    if nameserver.is_empty() {
        return None;
    }

    let user = pct_decode(url.username());
    let pubkey = q
        .get("publicKey")
        .or_else(|| q.get("pubkey"))
        .or_else(|| q.get("pbk"))
        .or_else(|| q.get("key"))
        .filter(|s| !s.is_empty())
        .cloned()
        .unwrap_or(user);

    let (transport, resolver) = if let Some(doh) = q.get("doh").filter(|s| !s.is_empty()) {
        ("doh".to_string(), Some(doh.clone()))
    } else if let Some(dot) = q.get("dot").filter(|s| !s.is_empty()) {
        ("dot".to_string(), Some(dot.clone()))
    } else if let Some(udp) = q.get("udp").filter(|s| !s.is_empty()) {
        ("udp".to_string(), Some(udp.clone()))
    } else {
        let t = q
            .get("transport")
            .or_else(|| q.get("mode"))
            .or_else(|| q.get("type"))
            .map(|s| s.to_lowercase())
            .filter(|s| matches!(s.as_str(), "doh" | "dot" | "udp"))
            .unwrap_or_else(|| "doh".into());
        let r = q
            .get("resolver")
            .or_else(|| q.get("dns"))
            .filter(|s| !s.is_empty())
            .cloned();
        (t, r)
    };

    let mut extra = BTreeMap::new();
    extra.insert("nameserver".into(), nameserver.clone());
    if !pubkey.is_empty() {
        extra.insert("publicKey".into(), pubkey.clone());
    }
    extra.insert("transport".into(), transport.clone());
    if let Some(res) = resolver {
        extra.insert("resolver".into(), res);
    }

    let raw_remark = url
        .fragment()
        .map(pct_decode)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| format!("{label} — {nameserver}"));
    let (cc, clean_name) = extract_flag_and_clean_name(&raw_remark);
    let remark = if clean_name.is_empty() {
        format!("{label} — {nameserver}")
    } else {
        clean_name
    };

    Some(StoredConfig {
        id: uuid::Uuid::new_v4().to_string(),
        cc,
        name: remark,
        addr: nameserver,
        port,
        pass: pubkey,
        protocol,
        proto_label: label.into(),
        network: transport,
        tls: "none".into(),
        sni: String::new(),
        path: "/".into(),
        flow: "none".into(),
        allow_insecure: false,
        extra,
        ping_ms: None,
        sub_url: sub_url.map(str::to_owned),
        raw_uri: None,
    })
}

fn parse_url_like(
    line: &str,
    protocol: Protocol,
    label: &str,
    sub_url: Option<&str>,
) -> Option<StoredConfig> {
    let url = reqwest::Url::parse(line).ok()?;
    let addr = url.host_str()?.trim_matches(&['[', ']'][..]).to_owned();
    let port = url.port().unwrap_or(443);
    let user = pct_decode(url.username());
    let pass = match url.password() {
        Some(pw) if !pw.is_empty() => format!("{user}:{}", pct_decode(pw)),
        _ => user,
    };

    let mut q = BTreeMap::new();
    for (k, v) in url.query_pairs() {
        q.insert(k.into_owned(), v.into_owned());
    }

    let network = q
        .get("type")
        .or_else(|| q.get("net"))
        .cloned()
        .unwrap_or_else(|| "tcp".into());
    let sec = q.get("security").cloned().unwrap_or_else(|| {
        if matches!(protocol, Protocol::Trojan | Protocol::Hysteria2 | Protocol::Tuic) {
            "tls".into()
        } else {
            "none".into()
        }
    });
    let sni = q
        .get("sni")
        .or_else(|| q.get("peer"))
        .cloned()
        .unwrap_or_default();
    let path = q
        .get("path")
        .or_else(|| q.get("serviceName"))
        .cloned()
        .unwrap_or_else(|| "/".into());
    let flow = q.get("flow").cloned().unwrap_or_else(|| "none".into());
    let allow_insecure = q
        .get("allowInsecure")
        .or_else(|| q.get("insecure"))
        .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));

    let mut extra = BTreeMap::new();
    for key in [
        "pbk", "sid", "fp", "spx", "host", "alpn", "mode", "authority", "obfs",
        "obfs-password", "pinSHA256", "congestion_control", "udp_relay_mode", "encryption",
        "publicKey", "shortId", "fingerprint", "spiderX", "xhttpMode", "certSha256",
    ] {
        if let Some(val) = q.get(key).filter(|s| !s.is_empty()) {
            extra.insert(canonical_extra_key(key).to_owned(), val.clone());
        }
    }

    let raw_remark = url
        .fragment()
        .map(pct_decode)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| format!("{label} — {addr}"));
    let (cc, clean_name) = extract_flag_and_clean_name(&raw_remark);
    let remark = if clean_name.is_empty() {
        format!("{label} — {addr}")
    } else {
        clean_name
    };

    Some(StoredConfig {
        id: uuid::Uuid::new_v4().to_string(),
        cc,
        name: remark,
        addr,
        port,
        pass,
        protocol,
        proto_label: label.into(),
        network,
        tls: sec,
        sni,
        path,
        flow,
        allow_insecure,
        extra,
        ping_ms: None,
        sub_url: sub_url.map(str::to_owned),
        raw_uri: None,
    })
}

fn parse_vmess(line: &str, sub_url: Option<&str>) -> Option<StoredConfig> {
    let encoded = line.strip_prefix("vmess://")?.trim();
    let text = decode_b64_text(encoded)?;
    let v: Value = serde_json::from_str(&text).ok()?;
    let addr = v["add"].as_str()?.to_owned();
    let port = v["port"]
        .as_u64()
        .or_else(|| v["port"].as_str().and_then(|s| s.parse().ok()))
        .unwrap_or(443) as u16;
    let pass = v["id"].as_str().unwrap_or_default().to_owned();
    let network = v["net"].as_str().unwrap_or("tcp").to_owned();
    let tls = v["tls"].as_str().unwrap_or("none").to_owned();
    let sni = v["sni"]
        .as_str()
        .filter(|s| !s.is_empty())
        .or_else(|| v["host"].as_str())
        .unwrap_or_default()
        .to_owned();
    let path = v["path"].as_str().unwrap_or("/").to_owned();
    let raw_remark = v["ps"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| format!("VMess — {addr}"));
    let (cc, clean_name) = extract_flag_and_clean_name(&raw_remark);
    let remark = if clean_name.is_empty() {
        format!("VMess — {addr}")
    } else {
        clean_name
    };
    let mut extra = BTreeMap::new();
    if let Some(h) = v["host"].as_str().filter(|s| !s.is_empty()) {
        extra.insert("host".into(), h.to_owned());
    }
    if let Some(scy) = v["scy"].as_str().filter(|s| !s.is_empty()) {
        extra.insert("vmessSecurity".into(), scy.to_owned());
    }
    if let Some(aid) = v["aid"]
        .as_u64()
        .map(|n| n.to_string())
        .or_else(|| v["aid"].as_str().filter(|s| !s.is_empty()).map(str::to_owned))
    {
        extra.insert("vmessAlterId".into(), aid);
    }
    if let Some(fp) = v["fp"].as_str().filter(|s| !s.is_empty()) {
        extra.insert("fingerprint".into(), fp.to_owned());
    }
    if let Some(alpn) = v["alpn"].as_str().filter(|s| !s.is_empty()) {
        extra.insert("alpn".into(), alpn.to_owned());
    }

    Some(StoredConfig {
        id: uuid::Uuid::new_v4().to_string(),
        cc,
        name: remark,
        addr,
        port,
        pass,
        protocol: Protocol::VMess,
        proto_label: "VMess".into(),
        network,
        tls: if tls.is_empty() { "none".into() } else { tls },
        sni,
        path,
        flow: "none".into(),
        allow_insecure: false,
        extra,
        ping_ms: None,
        sub_url: sub_url.map(str::to_owned),
        raw_uri: None,
    })
}

fn parse_ss(line: &str, sub_url: Option<&str>) -> Option<StoredConfig> {
    let rest = line.strip_prefix("ss://")?;
    let (main, frag) = match rest.split_once('#') {
        Some((m, f)) => (m, pct_decode(f)),
        None => (rest, String::new()),
    };
    let main = main.split('?').next().unwrap_or(main);
    let (userinfo, hostport) = if let Some((u, h)) = main.rsplit_once('@') {
        let decoded = decode_b64_text(u).unwrap_or_else(|| pct_decode(u));
        (decoded, h.to_owned())
    } else {
        let decoded = decode_b64_text(main)?;
        let (u, h) = decoded.rsplit_once('@')?;
        (u.to_owned(), h.to_owned())
    };
    let (method, password) = userinfo.split_once(':')?;
    let (addr, port) = hostport.rsplit_once(':')?;
    let port: u16 = port.parse().ok()?;
    let addr = addr.trim_matches(&['[', ']'][..]).to_owned();
    let raw_remark = if frag.trim().is_empty() {
        format!("SS — {addr}")
    } else {
        frag
    };
    let (cc, clean_name) = extract_flag_and_clean_name(&raw_remark);
    let remark = if clean_name.is_empty() {
        format!("SS — {addr}")
    } else {
        clean_name
    };
    let mut extra = BTreeMap::new();
    extra.insert("method".into(), method.to_owned());

    Some(StoredConfig {
        id: uuid::Uuid::new_v4().to_string(),
        cc,
        name: remark,
        addr,
        port,
        pass: password.to_owned(),
        protocol: Protocol::Shadowsocks,
        proto_label: "Shadowsocks".into(),
        network: "tcp".into(),
        tls: "none".into(),
        sni: String::new(),
        path: "/".into(),
        flow: "none".into(),
        allow_insecure: false,
        extra,
        ping_ms: None,
        sub_url: sub_url.map(str::to_owned),
        raw_uri: None,
    })
}

fn decode_b64_text(input: &str) -> Option<String> {
    let cleaned: String = input.chars().filter(|c| !c.is_whitespace()).collect();
    let padded = match cleaned.len() % 4 {
        0 => cleaned,
        2 => format!("{cleaned}=="),
        3 => format!("{cleaned}="),
        _ => cleaned,
    };
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(&padded)
        .or_else(|_| base64::engine::general_purpose::URL_SAFE.decode(&padded))
        .or_else(|_| base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(input.trim()))
        .ok()?;
    String::from_utf8(bytes).ok()
}

fn pct_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for b in input.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            use std::fmt::Write;
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}

fn pct_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(val) = u8::from_str_radix(hex, 16) {
                    out.push(val);
                    i += 3;
                    continue;
                }
            }
        } else if bytes[i] == b'+' {
            out.push(b' ');
            i += 1;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn is_regional_indicator(c: char) -> bool {
    ('\u{1F1E6}'..='\u{1F1FF}').contains(&c)
}

/// Detect country code from Unicode flag emojis (e.g. `🇫🇷🇮🇷` -> `"FR"`) or country
/// keywords, and strip all flag emojis from the display name.
pub fn extract_flag_and_clean_name(raw: &str) -> (String, String) {
    let chars: Vec<char> = raw.chars().collect();
    let mut flags: Vec<String> = Vec::new();
    let mut cleaned = String::with_capacity(raw.len());

    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if is_regional_indicator(c) {
            if i + 1 < chars.len() && is_regional_indicator(chars[i + 1]) {
                let a = (c as u32 - 0x1F1E6 + b'A' as u32) as u8 as char;
                let b = (chars[i + 1] as u32 - 0x1F1E6 + b'A' as u32) as u8 as char;
                flags.push(format!("{a}{b}"));
                i += 2;
                continue;
            }
            i += 1;
            continue;
        }
        // Strip stray variation selectors / zero-width joiners left over from emoji flags
        if matches!(c, '\u{FE0F}' | '\u{FE0E}' | '\u{200D}') {
            i += 1;
            continue;
        }
        cleaned.push(c);
        i += 1;
    }

    // Collapse repeated whitespace and trim stray edge separators
    let mut normalized = String::with_capacity(cleaned.len());
    let mut prev_space = false;
    for ch in cleaned.trim().chars() {
        if ch.is_whitespace() {
            if !prev_space {
                normalized.push(' ');
                prev_space = true;
            }
        } else {
            normalized.push(ch);
            prev_space = false;
        }
    }
    let clean_name = normalized
        .trim_matches(|c: char| c.is_whitespace() || matches!(c, '·' | '|' | '-' | '–' | '—'))
        .trim()
        .to_owned();

    // If multiple flags (e.g. FR + IR tunnel), prefer the non-IR exit country.
    let cc = flags
        .iter()
        .find(|f| f.as_str() != "IR")
        .or_else(|| flags.first())
        .cloned()
        .unwrap_or_else(|| detect_cc(&clean_name));

    (cc, clean_name)
}

fn detect_cc(name: &str) -> String {
    let lower = name.to_lowercase();
    for (cc, kws) in [
        ("DE", &["آلمان", "المان", "germany", "frankfurt", "berlin", "munich"][..]),
        ("FR", &["فرانسه", "france", "paris", "marseille"][..]),
        ("CA", &["کانادا", "canada", "toronto", "montreal", "vancouver"][..]),
        ("NL", &["هلند", "netherlands", "amsterdam"][..]),
        ("US", &["آمریکا", "امریکا", "united states", "usa", "new york", "dallas", "los angeles", "miami", "seattle", "chicago"][..]),
        ("GB", &["انگلستان", "انگلیس", "بریتانیا", "united kingdom", "london", "uk"][..]),
        ("TR", &["ترکیه", "turkey", "istanbul", "ankara"][..]),
        ("FI", &["فنلاند", "finland", "helsinki"][..]),
        ("SE", &["سوئد", "sweden", "stockholm"][..]),
        ("CH", &["سوئیس", "سوییس", "switzerland", "zurich"][..]),
        ("AE", &["امارات", "دبی", "dubai", "uae"][..]),
        ("SG", &["سنگاپور", "singapore"][..]),
        ("JP", &["ژاپن", "japan", "tokyo", "osaka"][..]),
        ("PL", &["لهستان", "poland", "warsaw"][..]),
        ("IT", &["ایتالیا", "italy", "milan", "rome"][..]),
        ("ES", &["اسپانیا", "spain", "madrid"][..]),
        ("AT", &["اتریش", "austria", "vienna"][..]),
        ("RU", &["روسیه", "russia", "moscow"][..]),
        ("HK", &["هنگ کنگ", "هنگ‌کنگ", "hong kong"][..]),
        ("KR", &["کره", "korea", "seoul"][..]),
        ("AU", &["استرالیا", "australia", "sydney"][..]),
        ("IE", &["ایرلند", "ireland", "dublin"][..]),
        ("UA", &["اوکراین", "ukraine", "kyiv"][..]),
        ("RO", &["رومانی", "romania", "bucharest"][..]),
        ("BE", &["بلژیک", "belgium", "brussels"][..]),
        ("BG", &["بلغارستان", "bulgaria", "sofia"][..]),
        ("NO", &["نروژ", "norway", "oslo"][..]),
        ("IN", &["هند", "india", "mumbai"][..]),
        ("BR", &["برزیل", "brazil", "sao paulo"][..]),
    ] {
        if kws.iter().any(|kw| lower.contains(kw)) {
            return cc.into();
        }
    }
    let upper = name.to_uppercase();
    for token in upper.split(|c: char| !c.is_ascii_alphabetic()) {
        match token {
            "DE" | "FR" | "CA" | "NL" | "US" | "GB" | "TR" | "FI" | "SE" | "CH" | "AE"
            | "SG" | "JP" | "PL" | "IT" | "ES" | "AT" | "RU" | "HK" | "KR" | "AU" | "IE"
            | "UA" | "RO" | "BE" | "BG" | "NO" | "IN" | "BR" => return token.into(),
            "UK" => return "GB".into(),
            _ => {}
        }
    }
    String::new()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::xray;
    use crate::engine::modifiers;
    use crate::engine::ports::{PortAllocator, PortWish};
    use crate::engine::EngineSpec;

    #[test]
    fn vless_reality_link_builds_valid_xray_config() {
        let link = "vless://11111111-2222-3333-4444-555555555555@example.com:443?type=tcp&security=reality&pbk=AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA&fp=chrome&sni=www.google.com&sid=01ab&spx=%2F&flow=xtls-rprx-vision#Germany-Reality";
        let items = parse_many(link, None);
        assert_eq!(items.len(), 1);
        let cfg = &items[0];
        assert_eq!(cfg.extra.get("publicKey").map(String::as_str), Some("AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"));
        assert_eq!(cfg.extra.get("shortId").map(String::as_str), Some("01ab"));
        assert_eq!(cfg.extra.get("fingerprint").map(String::as_str), Some("chrome"));

        let chain = cfg.to_chain(
            10808,
            Some(10809),
            true,
            "warning",
            None,
            Some(("tlshello", "100-200", "10-20")),
            None,
            |_| true,
        );
        let link_spec = &chain.links[0];
        let mut spec = EngineSpec {
            engine: link_spec.engine,
            protocol: link_spec.protocol,
            params: link_spec.params.clone(),
            modifiers: link_spec.modifiers.clone(),
            upstream: None,
        };
        modifiers::apply_all(&mut spec).unwrap();
        let lease = PortAllocator::new()
            .lease(PortWish::Ephemeral, PortWish::Ephemeral, PortWish::None)
            .unwrap();
        let rendered = xray::build(&spec, &lease, "warning").unwrap();
        let reality = &rendered.json["outbounds"][0]["streamSettings"]["realitySettings"];
        assert_eq!(reality["password"], "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA");
        assert_eq!(reality["shortId"], "01ab");
        assert_eq!(reality["fingerprint"], "chrome");
    }

    #[test]
    fn insecure_tls_vless_auto_routes_to_zurvan_by_default_and_singbox_when_zurvan_missing() {
        let link = "vless://11111111-2222-3333-4444-555555555555@example.com:443?type=ws&security=tls&allowInsecure=1&sni=example.com#InsecureWS";
        let items = parse_many(link, None);
        assert_eq!(items.len(), 1);
        let chain_default = items[0].to_chain(10808, None, true, "warning", None, None, None, |_| true);
        assert_eq!(chain_default.links[0].engine, EngineId::Zurvan);
        let chain_no_zurvan = items[0].to_chain(
            10808,
            None,
            true,
            "warning",
            None,
            None,
            None,
            |id| id != EngineId::Zurvan,
        );
        assert_eq!(chain_no_zurvan.links[0].engine, EngineId::SingBox);
    }

    #[test]
    fn custom_json_parses_raw_json_as_object() {
        let raw = r#"{"inbounds":[],"outbounds":[]}"#;
        let items = parse_many(raw, None);
        assert_eq!(items.len(), 1);
        let chain = items[0].to_chain(10808, None, true, "warning", None, None, None, |_| true);
        assert!(chain.links[0].params["rawJson"].is_object());
    }

    #[test]
    fn extracts_exit_flag_and_strips_emoji_from_name() {
        let (cc1, name1) = extract_flag_and_clean_name("🇫🇷🇮🇷 فرانسه [VLESS WS Tunnel]");
        assert_eq!(cc1, "FR");
        assert_eq!(name1, "فرانسه [VLESS WS Tunnel]");

        let (cc2, name2) = extract_flag_and_clean_name("🇨🇦🇮🇷 کانادا [VLESS XHTTP Tunnel]");
        assert_eq!(cc2, "CA");
        assert_eq!(name2, "کانادا [VLESS XHTTP Tunnel]");
    }

    #[test]
    fn parses_dnstt_url_and_builds_chain() {
        let link = "dnstt://abcdef0123456789@t.example.com:53?transport=udp&resolver=8.8.8.8:53#test";
        let items = parse_many(link, Some("https://panel.example.com/sub"));
        assert_eq!(items.len(), 1);
        let cfg = &items[0];
        assert_eq!(cfg.protocol, Protocol::Dnstt);
        assert_eq!(cfg.name, "test");
        assert_eq!(cfg.addr, "t.example.com");
        assert_eq!(cfg.extra.get("publicKey").map(String::as_str), Some("abcdef0123456789"));
        assert_eq!(cfg.extra.get("transport").map(String::as_str), Some("udp"));
        assert_eq!(cfg.extra.get("resolver").map(String::as_str), Some("8.8.8.8:53"));
    }

    #[test]
    fn parses_dnstt_query_pubkey_and_doh() {
        let link = "dnstt://t.example.com?pubkey=deadbeef&doh=https://cloudflare-dns.com/dns-query#DNSTT%20Test";
        let items = parse_many(link, None);
        assert_eq!(items.len(), 1);
        let cfg = &items[0];
        assert_eq!(cfg.protocol, Protocol::Dnstt);
        assert_eq!(cfg.name, "DNSTT Test");
        assert_eq!(cfg.extra.get("publicKey").map(String::as_str), Some("deadbeef"));
        assert_eq!(cfg.extra.get("transport").map(String::as_str), Some("doh"));
    }

    #[test]
    fn parses_zurvan_dnst_uri_and_routes_to_zurvan() {
        let link = "dnst://t.example.com/dnstt/custom?token=ltwjn98pp8zulau8&resolvers=8.8.8.8%3A53%2C1.1.1.1%3A53&record-type=TXT&schedule=round-robin#test%20-%20hy";
        let items = parse_many(link, Some("https://panel.example.com/sub"));
        assert_eq!(items.len(), 1);
        let cfg = &items[0];
        assert_eq!(cfg.protocol, Protocol::Dnstt);
        assert_eq!(cfg.name, "test - hy");
        assert_eq!(cfg.addr, "t.example.com");
        assert_eq!(cfg.extra.get("auth_token").map(String::as_str), Some("ltwjn98pp8zulau8"));
        assert_eq!(cfg.extra.get("resolvers").map(String::as_str), Some("8.8.8.8:53,1.1.1.1:53"));
        assert_eq!(cfg.extra.get("record_type").map(String::as_str), Some("TXT"));
        assert_eq!(cfg.extra.get("schedule").map(String::as_str), Some("round-robin"));
        let chain = cfg.to_chain(10808, None, true, "warning", None, None, None, |_| true);
        assert_eq!(chain.links[0].engine, EngineId::Zurvan);
    }
}
