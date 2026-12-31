//! `NeutralConfig` → sing-box JSON.
//!
//! sing-box covers the protocols Xray does not: Hysteria2, TUIC and ShadowTLS —
//! exactly the chips on the sing-box card in the design's Methods tab.
//!
//! Chaining works differently here than in Xray. sing-box has a proper
//! `detour` field on outbounds, so an upstream link is one extra outbound plus
//! one string, rather than Xray's `sockopt.dialerProxy` dance.

use serde_json::{json, Value};

use super::neutral::{singbox_protocol, NeutralConfig, TlsMode};
use crate::engine::ports::PortLease;
use crate::engine::{EngineId, EngineSpec, Protocol, UpstreamKind, UpstreamProxy};
use crate::error::{Error, Result};

const TAG_PROXY: &str = "proxy";
const TAG_UPSTREAM: &str = "upstream";
const TAG_DIRECT: &str = "direct";

pub struct SingBoxRender {
    pub json: Value,
    pub socks: UpstreamProxy,
}

pub fn build(spec: &EngineSpec, lease: &PortLease, log_level: &str) -> Result<SingBoxRender> {
    let cfg = NeutralConfig::from_spec(spec)?;

    let socks = UpstreamProxy {
        host: "127.0.0.1".into(),
        port: lease.socks_port()?,
        kind: UpstreamKind::Socks5,
    };

    let mut inbounds = vec![json!({
        "type": "socks",
        "tag": "socks-in",
        "listen": "127.0.0.1",
        "listen_port": socks.port
    })];

    if let Some(http_port) = lease.http {
        inbounds.push(json!({
            "type": "http",
            "tag": "http-in",
            "listen": "127.0.0.1",
            "listen_port": http_port
        }));
    }

    let mut proxy = main_outbound(spec, &cfg)?;

    // One field, and the chain is wired.
    if spec.upstream.is_some() {
        proxy["detour"] = TAG_UPSTREAM.into();
    }

    let mut outbounds = vec![proxy];
    if let Some(up) = &spec.upstream {
        outbounds.push(upstream_outbound(up));
    }
    outbounds.push(json!({ "type": "direct", "tag": TAG_DIRECT }));

    let log_setting = spec.params["coreLogLevel"].as_str();
    let log_level = match log_setting {
        Some("warning") => "warn",
        Some(level @ ("error" | "info" | "debug")) => level,
        _ => log_level,
    };
    let mut rules = Vec::new();
    if spec.params["sniffing"].as_bool().unwrap_or(true) {
        rules.push(json!({ "action": "sniff" }));
    }
    rules.push(json!({ "ip_is_private": true, "outbound": TAG_DIRECT }));

    let mut root = json!({
        "log": { "disabled": log_setting == Some("none"), "level": log_level, "timestamp": true },
        "dns": { "servers": [{ "type": "local", "tag": "system" }] },
        "inbounds": inbounds,
        "outbounds": outbounds,
        "route": {
            "rules": rules,
            "final": TAG_PROXY,
            "auto_detect_interface": true,
            "default_domain_resolver": "system"
        }
    });

    if let Some(api_port) = lease.api {
        // sing-box exposes throughput over a Clash-compatible HTTP API.
        root["experimental"] = json!({
            "clash_api": { "external_controller": format!("127.0.0.1:{api_port}") }
        });
    }

    Ok(SingBoxRender { json: root, socks })
}

fn main_outbound(spec: &EngineSpec, cfg: &NeutralConfig) -> Result<Value> {
    let kind = singbox_protocol(spec.protocol).ok_or(Error::UnsupportedProtocol {
        engine: EngineId::SingBox,
        protocol: spec.protocol,
    })?;

    let mut ob = json!({
        "type": kind,
        "tag": TAG_PROXY,
        "server": cfg.addr,
        "server_port": cfg.port
    });

    match spec.protocol {
        Protocol::Hysteria2 => {
            ob["password"] = cfg.pass.clone().into();
            if let Some(kind) = &cfg.obfs {
                ob["obfs"] = json!({ "type": kind, "password": cfg.obfs_password });
            }
            if let Some(ports) = &cfg.server_ports {
                let ranges: Vec<_> = ports.split(',').map(|range| {
                    let range = range.trim().replace('-', ":");
                    if range.contains(':') { range } else { format!("{range}:{range}") }
                }).collect();
                ob.as_object_mut().expect("outbound is an object").remove("server_port");
                ob["server_ports"] = json!(ranges);
                if let Some(interval) = &cfg.hop_interval {
                    ob["hop_interval"] = if interval.chars().all(|c| c.is_ascii_digit()) {
                        format!("{interval}s").into()
                    } else {
                        interval.clone().into()
                    };
                }
            }
        }
        Protocol::Hysteria => {
            ob["auth_str"] = cfg.pass.clone().into();
            if let Some(password) = &cfg.obfs_password {
                ob["obfs"] = password.clone().into();
            }
        }
        Protocol::AnyTls => {
            ob["password"] = cfg.pass.clone().into();
        }
        Protocol::Tuic => {
            // TUIC v5 takes "uuid:password"; the design's sample stores it as
            // one string, so split when the separator is present.
            let (uuid, password) = match cfg.pass.split_once(':') {
                Some((u, p)) => (u.to_string(), p.to_string()),
                None => (cfg.pass.clone(), String::new()),
            };
            ob["uuid"] = uuid.into();
            ob["password"] = password.into();
            ob["congestion_control"] = cfg.congestion_control.as_deref().unwrap_or("bbr").into();
            if let Some(mode) = &cfg.udp_relay_mode {
                ob["udp_relay_mode"] = mode.clone().into();
            }
        }
        Protocol::ShadowTls => {
            ob["version"] = cfg.shadow_tls_version.as_deref().and_then(|v| v.parse::<u8>().ok()).unwrap_or(3).into();
            ob["password"] = cfg.pass.clone().into();
        }
        Protocol::Vless => {
            ob["uuid"] = cfg.pass.clone().into();
            if let Some(flow) = cfg.flow.xray_value() {
                ob["flow"] = flow.into();
            }
        }
        Protocol::Trojan => {
            ob["password"] = cfg.pass.clone().into();
        }
        Protocol::Shadowsocks => {
            let (method, password) = match (&cfg.method, cfg.pass.split_once(':')) {
                (Some(m), _) => (m.clone(), cfg.pass.clone()),
                (None, Some((m, p))) => (m.to_string(), p.to_string()),
                _ => ("2022-blake3-aes-128-gcm".to_string(), cfg.pass.clone()),
            };
            ob["method"] = method.into();
            ob["password"] = password.into();
            if let Some((name, options)) = cfg.ss_plugin.as_deref().filter(|plugin| !plugin.is_empty())
                .map(|plugin| plugin.split_once(';').unwrap_or((plugin, "")))
            {
                let name = if name == "simple-obfs" { "obfs-local" } else { name };
                if !matches!(name, "obfs-local" | "v2ray-plugin") {
                    return Err(Error::BadParams { engine: spec.engine, reason: format!("Unsupported Shadowsocks plugin: {name}") });
                }
                ob["plugin"] = name.into();
                ob["plugin_opts"] = options.into();
            }
        }
        other => {
            return Err(Error::UnsupportedProtocol {
                engine: EngineId::SingBox,
                protocol: other,
            })
        }
    }

    // Hysteria2 and TUIC are QUIC-based and always encrypted; sing-box rejects
    // an explicit `tls` block being absent for them.
    if matches!(spec.protocol, Protocol::Hysteria | Protocol::Hysteria2) {
        for (field, speed) in [("up_mbps", &cfg.up_mbps), ("down_mbps", &cfg.down_mbps)] {
            if let Some(speed) = speed.as_deref().and_then(|value| value.parse::<u32>().ok()) {
                ob[field] = speed.into();
            }
        }
    }
    let force_tls = matches!(spec.protocol, Protocol::Hysteria | Protocol::Hysteria2 | Protocol::Tuic | Protocol::ShadowTls | Protocol::AnyTls);
    if cfg.is_tls() || force_tls {
        if cfg.certificate_pin.is_some() {
            return Err(Error::BadParams {
                engine: spec.engine,
                reason: "this sing-box version cannot verify the certificate pin in this link".into(),
            });
        }
        ob["tls"] = tls_block(cfg);
    }

    if cfg.mux && matches!(spec.protocol, Protocol::Vless | Protocol::Trojan | Protocol::Shadowsocks) {
        ob["multiplex"] = json!({ "enabled": true, "protocol": "h2mux", "max_streams": 8 });
    }

    Ok(ob)
}

fn tls_block(cfg: &NeutralConfig) -> Value {
    let mut tls = json!({
        "enabled": true,
        "server_name": cfg.effective_sni(),
        "insecure": cfg.allow_insecure
    });

    let alpn = cfg.alpn_list();
    if !alpn.is_empty() {
        tls["alpn"] = alpn.into();
    }

    if let Some(fp) = &cfg.fingerprint {
        tls["utls"] = json!({ "enabled": true, "fingerprint": fp });
    }

    if cfg.tls == TlsMode::Reality {
        let mut reality = json!({
            "enabled": true,
            "public_key": cfg.public_key.clone().unwrap_or_default()
        });
        if let Some(sid) = &cfg.short_id {
            reality["short_id"] = sid.clone().into();
        }
        tls["reality"] = reality;
    }

    tls
}

fn upstream_outbound(up: &UpstreamProxy) -> Value {
    match up.kind {
        UpstreamKind::Socks5 => json!({
            "type": "socks",
            "tag": TAG_UPSTREAM,
            "server": up.host,
            "server_port": up.port,
            "version": "5"
        }),
        UpstreamKind::Http => json!({
            "type": "http",
            "tag": TAG_UPSTREAM,
            "server": up.host,
            "server_port": up.port
        }),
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

    fn spec(protocol: Protocol, params: Value) -> EngineSpec {
        EngineSpec {
            engine: EngineId::SingBox,
            protocol,
            params,
            modifiers: vec![],
            upstream: None,
        }
    }

    /// The design's Istanbul-Hy2 sample.
    #[test]
    fn hysteria2_gets_tls_even_without_the_tls_flag() {
        let s = spec(
            Protocol::Hysteria2,
            json!({
                "addr": "tktktk.dc01subcmd.tr", "port": 8081,
                "pass": "5VAUiVP8vu+WBXoQeKzrIb", "sni": "dc01subcmd.tr"
            }),
        );
        let r = build(&s, &lease(), "warn").unwrap();
        let ob = &r.json["outbounds"][0];
        assert_eq!(ob["type"], "hysteria2");
        assert_eq!(ob["tls"]["enabled"], true);
        assert_eq!(ob["tls"]["server_name"], "dc01subcmd.tr");
    }

    #[test]
    fn tuic_splits_uuid_and_password() {
        let s = spec(
            Protocol::Tuic,
            json!({ "addr": "sgp.betrnet.io", "port": 8443, "pass": "3f81-92aa:secret", "tls": "tls" }),
        );
        let ob = build(&s, &lease(), "warn").unwrap().json["outbounds"][0].clone();
        assert_eq!(ob["uuid"], "3f81-92aa");
        assert_eq!(ob["password"], "secret");
    }

    /// sing-box chains with `detour`, not a dialer graph.
    #[test]
    fn an_upstream_becomes_a_detour() {
        let mut s = spec(
            Protocol::Hysteria2,
            json!({ "addr": "h.io", "port": 443, "pass": "p" }),
        );
        s.upstream = Some(UpstreamProxy {
            host: "127.0.0.1".into(),
            port: 5300,
            kind: UpstreamKind::Socks5,
        });

        let r = build(&s, &lease(), "warn").unwrap();
        assert_eq!(r.json["outbounds"][0]["detour"], TAG_UPSTREAM);

        let up = r.json["outbounds"]
            .as_array()
            .unwrap()
            .iter()
            .find(|o| o["tag"] == TAG_UPSTREAM)
            .unwrap()
            .clone();
        assert_eq!(up["server_port"], 5300);
    }

    #[test]
    fn shadowtls_is_v3() {
        let s = spec(
            Protocol::ShadowTls,
            json!({ "addr": "osa.betrnet.io", "port": 443, "pass": "stls", "tls": "tls", "sni": "apple.com" }),
        );
        let ob = build(&s, &lease(), "warn").unwrap().json["outbounds"][0].clone();
        assert_eq!(ob["version"], 3);
        assert_eq!(ob["tls"]["server_name"], "apple.com");
    }

    #[test]
    fn xray_only_protocols_are_refused() {
        let s = spec(Protocol::VMess, json!({ "addr": "x.io", "port": 1, "pass": "p" }));
        assert!(matches!(
            build(&s, &lease(), "warn"),
            Err(Error::UnsupportedProtocol { .. })
        ));
    }
}
