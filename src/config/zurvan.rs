//! `NeutralConfig` → Zurvan Core JSON.
//!
//! Zurvan (`Zurvan-Core/Zurvan`) is a pure-Rust universal proxy core supporting
//! VLESS (+Reality/Vision), VMess, Trojan, Shadowsocks, Hysteria2, and TUIC v5,
//! with native SOCKS5/HTTP inbounds and `detour` chaining.

use serde_json::{json, Value};

use super::neutral::{Network, NeutralConfig, TlsMode};
use crate::engine::ports::PortLease;
use crate::engine::{EngineId, EngineSpec, Protocol, UpstreamKind, UpstreamProxy};
use crate::error::{Error, Result};

const TAG_PROXY: &str = "proxy";
const TAG_UPSTREAM: &str = "upstream";
const TAG_DIRECT: &str = "direct";

pub struct ZurvanRender {
    pub json: Value,
    pub socks: UpstreamProxy,
}

pub fn build(spec: &EngineSpec, lease: &PortLease, log_level: &str) -> Result<ZurvanRender> {
    let cfg = NeutralConfig::from_spec(spec)?;

    let socks = UpstreamProxy {
        host: "127.0.0.1".into(),
        port: lease.socks_port()?,
        kind: UpstreamKind::Socks5,
    };

    let sniff = spec.params["sniffing"].as_bool().unwrap_or(true);

    let mut inbounds = vec![json!({
        "tag": "socks-in",
        "type": "socks",
        "listen": "127.0.0.1",
        "listen_port": socks.port,
        "sniff": sniff
    })];

    if let Some(http_port) = lease.http {
        inbounds.push(json!({
            "tag": "http-in",
            "type": "http",
            "listen": "127.0.0.1",
            "listen_port": http_port,
            "sniff": sniff
        }));
    }

    let mut outbounds = Vec::new();
    let is_dns_tunnel = zurvan_protocol(spec.protocol) == Some("dns-tunnel");
    let dns_backend = spec
        .params
        .get("backend")
        .and_then(Value::as_str)
        .unwrap_or("custom");

    if is_dns_tunnel && (dns_backend == "shadowsocks" || dns_backend == "ss") {
        let mut tunnel_ob = build_dns_tunnel_outbound(spec, &cfg);
        tunnel_ob["tag"] = "dns-transport".into();
        if spec.upstream.is_some() {
            tunnel_ob["detour"] = TAG_UPSTREAM.into();
        }
        let ss_method = spec
            .params
            .get("method")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .unwrap_or("aes-256-gcm");
        let ss_password = spec
            .params
            .get("password")
            .and_then(Value::as_str)
            .unwrap_or("");
        let ss_port = spec
            .params
            .get("ssPort")
            .and_then(|v| v.as_u64().or_else(|| v.as_str().and_then(|s| s.parse().ok())))
            .unwrap_or(443);
        let ss_ob = json!({
            "tag": TAG_PROXY,
            "type": "shadowsocks",
            "server": "127.0.0.1",
            "server_port": ss_port,
            "method": ss_method,
            "password": ss_password,
            "detour": "dns-transport"
        });
        outbounds.push(ss_ob);
        outbounds.push(tunnel_ob);
    } else {
        let mut proxy = main_outbound(spec, &cfg)?;
        if spec.upstream.is_some() {
            proxy["detour"] = TAG_UPSTREAM.into();
        }
        outbounds.push(proxy);
    }
    if let Some(up) = &spec.upstream {
        outbounds.push(upstream_outbound(up));
    }
    outbounds.push(json!({
        "tag": TAG_DIRECT,
        "type": "direct"
    }));

    let log_setting = spec.params["coreLogLevel"].as_str();
    let level = match log_setting {
        Some("none") => "error",
        Some("warning") => "warn",
        Some(l @ ("error" | "warn" | "info" | "debug" | "trace")) => l,
        _ => log_level,
    };

    let root = json!({
        "log": {
            "level": level,
            "format": "pretty",
            "timestamp": true
        },
        "inbounds": inbounds,
        "outbounds": outbounds,
        "route": {
            "rules": [],
            "final": TAG_PROXY
        }
    });

    Ok(ZurvanRender { json: root, socks })
}

fn zurvan_protocol(p: Protocol) -> Option<&'static str> {
    match p {
        Protocol::Vless => Some("vless"),
        Protocol::VMess => Some("vmess"),
        Protocol::Trojan => Some("trojan"),
        Protocol::Shadowsocks => Some("shadowsocks"),
        Protocol::Hysteria2 => Some("hysteria2"),
        Protocol::Tuic => Some("tuic"),
        Protocol::Dnstt | Protocol::VayDns | Protocol::Slipstream | Protocol::MasterDns => {
            Some("dns-tunnel")
        }
        _ => None,
    }
}

fn build_dns_tunnel_outbound(spec: &EngineSpec, cfg: &NeutralConfig) -> Value {
    let proto = spec
        .params
        .get("dnsTunnelProtocol")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or(match spec.protocol {
            Protocol::VayDns => "vaydns",
            Protocol::Slipstream => "slipstream",
            Protocol::MasterDns => "masterdns",
            _ => "dnstt",
        });

    let domain = spec
        .params
        .get("domain")
        .or_else(|| spec.params.get("nameserver"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or(&cfg.addr);

    let resolvers: Vec<String> = spec
        .params
        .get("resolvers")
        .or_else(|| spec.params.get("resolver"))
        .and_then(Value::as_str)
        .map(|raw| {
            raw.split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();

    let mut ob = json!({
        "tag": TAG_PROXY,
        "type": "dns-tunnel",
        "protocol": proto,
        "domain": domain,
        "resolvers": resolvers,
    });

    if let Some(pk) = spec
        .params
        .get("pubkey")
        .or_else(|| spec.params.get("publicKey"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
    {
        ob["pubkey"] = pk.into();
    }
    if let Some(token) = spec
        .params
        .get("auth_token")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
    {
        ob["auth_token"] = token.into();
    }
    for key in ["record_type", "cert", "alpn", "sni", "mkey", "encryption", "schedule", "backend"] {
        if let Some(v) = spec.params.get(key).and_then(Value::as_str).filter(|s| !s.is_empty()) {
            ob[key] = v.into();
        }
    }
    for key in ["clientid_size", "max_qname_len"] {
        if let Some(n) = spec
            .params
            .get(key)
            .and_then(|v| v.as_u64().or_else(|| v.as_str().and_then(|s| s.parse().ok())))
        {
            ob[key] = n.into();
        }
    }
    if let Some(dc) = spec.params.get("dnstt_compat").and_then(|v| {
        v.as_bool().or_else(|| {
            v.as_str()
                .map(|s| s == "1" || s.eq_ignore_ascii_case("true") || s.eq_ignore_ascii_case("yes"))
        })
    }) {
        ob["dnstt_compat"] = dc.into();
    }
    ob
}

fn main_outbound(spec: &EngineSpec, cfg: &NeutralConfig) -> Result<Value> {
    let kind = zurvan_protocol(spec.protocol).ok_or(Error::UnsupportedProtocol {
        engine: EngineId::Zurvan,
        protocol: spec.protocol,
    })?;

    if kind == "dns-tunnel" {
        return Ok(build_dns_tunnel_outbound(spec, cfg));
    }

    let mut ob = json!({
        "tag": TAG_PROXY,
        "type": kind,
        "server": cfg.addr,
        "server_port": cfg.port
    });

    match spec.protocol {
        Protocol::Vless => {
            ob["uuid"] = cfg.pass.clone().into();
            if let Some(flow) = cfg.flow.xray_value() {
                ob["flow"] = flow.into();
            }
            if let Some(enc) = cfg.encryption.as_deref().filter(|e| !e.is_empty() && *e != "none") {
                ob["encryption"] = enc.into();
            }
            if let Some(t) = transport_block(cfg) {
                ob["transport"] = t;
            }
        }
        Protocol::VMess => {
            ob["uuid"] = cfg.pass.clone().into();
            ob["security"] = cfg.vmess_security.as_deref().unwrap_or("auto").into();
            if let Some(t) = transport_block(cfg) {
                ob["transport"] = t;
            }
        }
        Protocol::Trojan => {
            ob["password"] = cfg.pass.clone().into();
            if let Some(t) = transport_block(cfg) {
                ob["transport"] = t;
            }
        }
        Protocol::Shadowsocks => {
            let (method, password) = if let Some(m) = cfg.method.as_deref().filter(|s| !s.is_empty()) {
                (m.to_string(), cfg.pass.clone())
            } else if let Some((m, p)) = cfg.pass.split_once(':') {
                (m.to_string(), p.to_string())
            } else {
                ("aes-256-gcm".into(), cfg.pass.clone())
            };
            ob["method"] = method.into();
            ob["password"] = password.into();
            return Ok(ob);
        }
        Protocol::Hysteria2 => {
            ob["password"] = cfg.pass.clone().into();
            if let Some(up) = cfg.up_mbps.as_deref().and_then(|s| s.parse::<u32>().ok()) {
                ob["up_mbps"] = up.into();
            }
            if let Some(down) = cfg.down_mbps.as_deref().and_then(|s| s.parse::<u32>().ok()) {
                ob["down_mbps"] = down.into();
            }
            if let Some(ports) = &cfg.server_ports {
                ob["ports"] = ports.clone().into();
            }
            if let Some(interval) = cfg
                .hop_interval
                .as_deref()
                .and_then(|s| s.trim_end_matches('s').parse::<u64>().ok())
            {
                ob["hop_interval"] = interval.into();
            }
            if let Some(kind) = &cfg.obfs {
                ob["obfs"] = json!({
                    "type": kind,
                    "password": cfg.obfs_password.as_deref().unwrap_or("")
                });
            }
        }
        Protocol::Tuic => {
            let (uuid, password) = match cfg.pass.split_once(':') {
                Some((u, p)) => (u.to_string(), p.to_string()),
                None => (cfg.pass.clone(), String::new()),
            };
            ob["uuid"] = uuid.into();
            ob["password"] = password.into();
            ob["congestion_control"] = cfg.congestion_control.as_deref().unwrap_or("bbr").into();
        }
        _ => {
            return Err(Error::UnsupportedProtocol {
                engine: EngineId::Zurvan,
                protocol: spec.protocol,
            });
        }
    }

    let force_tls = matches!(spec.protocol, Protocol::Hysteria2 | Protocol::Tuic);
    if force_tls || cfg.tls != TlsMode::None {
        let sni = cfg
            .sni
            .as_deref()
            .filter(|s| !s.is_empty())
            .unwrap_or(&cfg.addr);
        let alpn: Vec<String> = cfg
            .alpn
            .as_deref()
            .map(|a| {
                a.split(',')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();

        let mut tls = json!({
            "enabled": true,
            "server_name": sni,
            "alpn": alpn,
            "insecure": cfg.allow_insecure
        });
        if let Some(fp) = cfg.fingerprint.as_deref().filter(|s| !s.is_empty()) {
            tls["fingerprint"] = fp.into();
        }
        if cfg.tls == TlsMode::Reality {
            tls["reality"] = json!({
                "enabled": true,
                "public_key": cfg.public_key.as_deref().unwrap_or(""),
                "short_id": cfg.short_id.as_deref().unwrap_or("")
            });
        }
        ob["tls"] = tls;
    }

    Ok(ob)
}

fn transport_block(cfg: &NeutralConfig) -> Option<Value> {
    match cfg.network {
        Network::Raw | Network::Kcp => None,
        Network::Ws => {
            let mut t = json!({
                "type": "ws",
                "path": cfg.path
            });
            if let Some(h) = cfg.host.as_deref().filter(|s| !s.is_empty()) {
                t["host"] = h.into();
            }
            Some(t)
        }
        Network::Grpc => {
            let svc = cfg.path.trim_start_matches('/');
            Some(json!({
                "type": "grpc",
                "service_name": svc
            }))
        }
        Network::HttpUpgrade => {
            let mut t = json!({
                "type": "http-upgrade",
                "path": cfg.path
            });
            if let Some(h) = cfg.host.as_deref().filter(|s| !s.is_empty()) {
                t["host"] = h.into();
            }
            Some(t)
        }
        Network::Xhttp => {
            let mut t = json!({
                "type": "xhttp",
                "path": cfg.path
            });
            if let Some(h) = cfg.host.as_deref().filter(|s| !s.is_empty()) {
                t["host"] = h.into();
            }
            if let Some(mode) = cfg.xhttp_mode.as_deref().filter(|s| !s.is_empty()) {
                t["mode"] = mode.into();
            }
            Some(t)
        }
    }
}

fn upstream_outbound(up: &UpstreamProxy) -> Value {
    match up.kind {
        UpstreamKind::Socks5 => json!({
            "tag": TAG_UPSTREAM,
            "type": "socks",
            "server": up.host,
            "server_port": up.port
        }),
        UpstreamKind::Http => json!({
            "tag": TAG_UPSTREAM,
            "type": "http",
            "server": up.host,
            "server_port": up.port
        }),
    }
}
