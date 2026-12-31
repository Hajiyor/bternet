//! `NeutralConfig` → Xray JSON.
//!
//! Two things here carry the multi-core design:
//!
//! - **`upstream`** — when Xray is not the first link, its outbound dials
//!   through the previous link's SOCKS instead of the internet. That is the
//!   `proxySettings` / dialer chain at the bottom of this file, and it is what
//!   makes `DNSTT → SSH → Xray` a real path rather than three unrelated
//!   processes.
//! - **`fragment`** — the design's TLS Fragment card. Xray implements it as a
//!   *separate outbound* that the real outbound dials through, so turning the
//!   card on rewires the outbound graph rather than setting a flag.
//!
//! Both can apply at once, which is exactly the "freely combined" claim.

use serde_json::{json, Value};

use super::neutral::{xray_protocol, Camouflage, NeutralConfig, Network, TlsMode};
use crate::engine::ports::PortLease;
use crate::engine::{EngineId, EngineSpec, Protocol, UpstreamKind, UpstreamProxy};
use crate::error::{Error, Result};

/// Tags for the outbound graph. Xray wires outbounds together by name.
const TAG_PROXY: &str = "proxy";
const TAG_FRAGMENT: &str = "fragment";
const TAG_UPSTREAM: &str = "upstream";
const TAG_DIRECT: &str = "direct";
const TAG_BLOCK: &str = "block";

pub struct XrayRender {
    pub json: Value,
    /// The SOCKS inbound this instance exposes.
    pub socks: UpstreamProxy,
}

pub fn build(spec: &EngineSpec, lease: &PortLease, log_level: &str) -> Result<XrayRender> {
    let cfg = NeutralConfig::from_spec(spec)?;

    // `Protocol::CustomJson` means the user pasted a full Xray config. Honour it
    // verbatim — rewriting someone's hand-tuned JSON is the fastest way to break
    // a config that was working.
    if spec.protocol == Protocol::CustomJson {
        let raw = cfg.raw_json.clone().ok_or(Error::MissingParam {
            engine: EngineId::Xray,
            field: "rawJson",
        })?;
        let socks = socks_from(lease)?;
        return Ok(XrayRender { json: raw, socks });
    }

    let socks = socks_from(lease)?;

    let sniffing = spec.params["sniffing"].as_bool().unwrap_or(true);
    let log_level = match spec.params["coreLogLevel"].as_str() {
        Some(level @ ("none" | "error" | "warning" | "info" | "debug")) => level,
        _ => log_level,
    };
    let mut inbounds = vec![json!({
        "tag": "socks-in",
        "listen": "127.0.0.1",
        "port": socks.port,
        "protocol": "socks",
        "settings": { "auth": "noauth", "udp": true },
        "sniffing": { "enabled": sniffing, "destOverride": ["http", "tls", "quic"] }
    })];

    if let Some(http_port) = lease.http {
        inbounds.push(json!({
            "tag": "http-in",
            "listen": "127.0.0.1",
            "port": http_port,
            "protocol": "http",
            "sniffing": { "enabled": sniffing, "destOverride": ["http", "tls"] }
        }));
    }

    let mut outbounds = vec![main_outbound(spec, &cfg)?];

    // The outbound graph is built inside-out. `proxy` dials through `fragment`
    // if fragmentation is on, and `fragment` (or `proxy`) dials through
    // `upstream` if this is not the first link.
    let mut innermost = TAG_PROXY.to_string();

    if let Some(frag) = &cfg.fragment {
        outbounds.push(json!({
            "tag": TAG_FRAGMENT,
            "protocol": "freedom",
            "settings": {
                "domainStrategy": "AsIs",
                "fragment": {
                    "packets": frag.packets,
                    "length": frag.length,
                    "interval": frag.interval
                }
            }
        }));
        chain_through(&mut outbounds, &innermost, TAG_FRAGMENT)?;
        innermost = TAG_FRAGMENT.to_string();
    }

    if let Some(up) = &spec.upstream {
        outbounds.push(upstream_outbound(up));
        chain_through(&mut outbounds, &innermost, TAG_UPSTREAM)?;
    }

    outbounds.push(json!({ "tag": TAG_DIRECT, "protocol": "freedom" }));
    outbounds.push(json!({ "tag": TAG_BLOCK, "protocol": "blackhole" }));

    let rules = vec![json!({ "type": "field", "ip": ["geoip:private"], "outboundTag": TAG_DIRECT })];
    let mut root = json!({
        "log": { "loglevel": log_level },
        "inbounds": inbounds,
        "outbounds": outbounds,
        "routing": {
            "domainStrategy": "AsIs",
            "rules": rules
        }
    });

    if let Some(api_port) = lease.api {
        add_stats_api(&mut root, api_port);
    }

    Ok(XrayRender { json: root, socks })
}

// ---------------------------------------------------------------------------
// The real outbound
// ---------------------------------------------------------------------------

fn main_outbound(spec: &EngineSpec, cfg: &NeutralConfig) -> Result<Value> {
    let proto = xray_protocol(spec.protocol).ok_or(Error::UnsupportedProtocol {
        engine: EngineId::Xray,
        protocol: spec.protocol,
    })?;

    let settings = match spec.protocol {
        Protocol::Vless => {
            let mut user = json!({ "id": cfg.pass, "encryption": cfg.encryption.as_deref().unwrap_or("none") });
            if let Some(flow) = cfg.flow.xray_value() {
                user["flow"] = flow.into();
            }
            json!({ "vnext": [{ "address": cfg.addr, "port": cfg.port, "users": [user] }] })
        }
        Protocol::VMess => json!({
            "vnext": [{
                "address": cfg.addr,
                "port": cfg.port,
                "users": [{
                    "id": cfg.pass,
                    "alterId": cfg.vmess_alter_id.as_deref().and_then(|value| value.parse::<u16>().ok()).unwrap_or(0),
                    "security": cfg.vmess_security.clone().filter(|s| !s.is_empty()).unwrap_or_else(|| "auto".into())
                }]
            }]
        }),
        Protocol::Trojan => json!({
            "servers": [{ "address": cfg.addr, "port": cfg.port, "password": cfg.pass }]
        }),
        Protocol::Shadowsocks => {
            // The design's Tokyo-SS sample stores the method in `pass` as
            // "2022-blake3-aes-128-gcm". Split "method:password" when present.
            let (method, password) = match (&cfg.method, cfg.pass.split_once(':')) {
                (Some(m), _) if !m.is_empty() => (m.clone(), cfg.pass.clone()),
                (_, Some((m, p))) => (m.to_string(), p.to_string()),
                _ => ("2022-blake3-aes-128-gcm".to_string(), cfg.pass.clone()),
            };
            json!({
                "servers": [{
                    "address": cfg.addr, "port": cfg.port,
                    "method": method, "password": password
                }]
            })
        }
        Protocol::SocksHttp => {
            let mut server = json!({ "address": cfg.addr, "port": cfg.port });
            if let Some((user, pass)) = cfg.pass.split_once(':') {
                server["users"] = json!([{ "user": user, "pass": pass }]);
            } else if !cfg.pass.is_empty() && cfg.pass != "-" {
                server["users"] = json!([{ "user": cfg.pass, "pass": "" }]);
            }
            json!({ "servers": [server] })
        }
        Protocol::WireGuard => wireguard_settings(spec, cfg)?,
        other => {
            return Err(Error::UnsupportedProtocol {
                engine: EngineId::Xray,
                protocol: other,
            })
        }
    };

    if let Some(plugin) = &cfg.ss_plugin {
        return Err(Error::BadParams {
            engine: spec.engine,
            reason: format!("Shadowsocks plugin {plugin} requires its own transport"),
        });
    }
    let stream = stream_settings(cfg)?;
    let proto = if spec.protocol == Protocol::SocksHttp && cfg.proxy_type.as_deref() == Some("http") {
        "http"
    } else {
        proto
    };
    Ok(json!({
        "tag": TAG_PROXY,
        "protocol": proto,
        "settings": settings,
        "streamSettings": stream,
        "mux": { "enabled": cfg.mux, "concurrency": if cfg.mux { 8 } else { -1 } }
    }))
}

fn wireguard_settings(spec: &EngineSpec, cfg: &NeutralConfig) -> Result<Value> {
    use crate::engine::adapters::common::{opt_str, opt_u32, req_str};

    let endpoint = if cfg.addr.contains(':') {
        format!("[{}]:{}", cfg.addr, cfg.port)
    } else {
        format!("{}:{}", cfg.addr, cfg.port)
    };
    let address = req_str(spec, "localAddress")?;
    let allowed = opt_str(spec, "allowedIps").unwrap_or_else(|| "0.0.0.0/0,::/0".into());
    let mut peer = json!({
        "endpoint": endpoint,
        "publicKey": req_str(spec, "peerPublicKey")?,
        "allowedIPs": allowed.split(',').map(str::trim).collect::<Vec<_>>(),
    });
    if let Some(key) = opt_str(spec, "presharedKey") {
        peer["preSharedKey"] = key.into();
    }
    if let Some(interval) = opt_u32(spec, "keepAlive") {
        peer["keepAlive"] = interval.into();
    }
    let mut settings = json!({
        "secretKey": req_str(spec, "pass")?,
        "address": address.split(',').map(str::trim).collect::<Vec<_>>(),
        "peers": [peer],
        "mtu": opt_u32(spec, "mtu").unwrap_or(1420),
    });
    if let Some(reserved) = opt_str(spec, "reserved") {
        let bytes = reserved.split(',').map(|part| part.trim().parse::<u8>())
            .collect::<std::result::Result<Vec<_>, _>>()
            .ok().filter(|bytes| bytes.len() == 3)
            .ok_or_else(|| Error::BadParams { engine: spec.engine, reason: "WireGuard reserved must contain three bytes".into() })?;
        settings["reserved"] = json!(bytes);
    }
    Ok(settings)
}

fn stream_settings(cfg: &NeutralConfig) -> Result<Value> {
    let mut ss = json!({
        "network": cfg.network.xray_name(),
        "security": match cfg.tls {
            TlsMode::None => "none",
            TlsMode::Tls => "tls",
            TlsMode::Reality => "reality",
        }
    });

    match cfg.tls {
        TlsMode::Tls => {
            let mut tls = json!({
                "serverName": cfg.effective_sni(),
            });
            if let Some(pin) = &cfg.cert_sha256 {
                tls["pinnedPeerCertSha256"] = pin.clone().into();
            } else if cfg.allow_insecure {
                return Err(Error::BadParams {
                    engine: EngineId::Xray,
                    reason: "Xray requires a certificate pin for this profile's insecure TLS setting".into(),
                });
            }
            if let Some(names) = &cfg.verify_peer_name {
                tls["verifyPeerCertByName"] = json!(names.split(',').map(str::trim).collect::<Vec<_>>());
            }
            let alpn = cfg.alpn_list();
            if !alpn.is_empty() {
                tls["alpn"] = alpn.into();
            }
            if let Some(fp) = &cfg.fingerprint {
                tls["fingerprint"] = fp.clone().into();
            }
            if let Some(ech) = &cfg.ech {
                tls["echConfigList"] = ech.clone().into();
            }
            ss["tlsSettings"] = tls;
        }
        TlsMode::Reality => {
            let mut reality = json!({
                "serverName": cfg.effective_sni(),
                "password": cfg.public_key.clone().unwrap_or_default(),
                "fingerprint": cfg.fingerprint.clone().unwrap_or_else(|| "chrome".into()),
            });
            if let Some(sid) = &cfg.short_id {
                reality["shortId"] = sid.clone().into();
            }
            if let Some(spx) = cfg.spider_x.as_ref().filter(|s| !s.is_empty()) {
                reality["spiderX"] = spx.clone().into();
            }
            if let Some(pqv) = &cfg.pqv {
                reality["mldsa65Verify"] = pqv.clone().into();
            }
            ss["realitySettings"] = reality;
        }
        TlsMode::None => {}
    }

    match cfg.network {
        Network::Ws => {
            let mut ws = json!({ "path": cfg.path });
            if let Some(host) = cfg.host.as_ref().filter(|h| !h.is_empty()) {
                ws["headers"] = json!({ "Host": host });
            }
            ss["wsSettings"] = ws;
        }
        Network::Grpc => {
            ss["grpcSettings"] = json!({
                "serviceName": cfg.path.trim_start_matches('/'),
                "multiMode": cfg.xhttp_mode.as_deref() == Some("multi"),
                "authority": cfg.authority.as_ref().or(cfg.host.as_ref()).map(String::as_str).unwrap_or_default()
            });
        }
        Network::Xhttp => {
            let mode = cfg.xhttp_mode.clone().filter(|m| !m.is_empty()).unwrap_or_else(|| "auto".into());
            let mut xh = json!({ "path": cfg.path, "mode": mode });
            if let Some(host) = cfg.host.as_ref().filter(|h| !h.is_empty()) {
                xh["host"] = host.clone().into();
            }
            if let Some(extra) = &cfg.xhttp_extra {
                xh["extra"] = json_object(extra, "XHTTP extra")?;
            }
            ss["xhttpSettings"] = xh;
        }
        Network::HttpUpgrade => {
            ss["httpupgradeSettings"] = json!({
                "path": cfg.path,
                "host": cfg.host.as_deref().unwrap_or_default()
            });
        }
        Network::Kcp => {
            let mut kcp = json!({});
            if cfg.final_mask.is_none() {
                let legacy_mask = match &cfg.seed {
                    Some(seed) => json!({ "type": "mkcp-aes128gcm", "settings": { "password": seed } }),
                    None => json!({ "type": "mkcp-original" }),
                };
                let mut masks = vec![legacy_mask];
                if let Some(header) = cfg.header_type.as_deref().filter(|header| *header != "none") {
                    let kind = format!("header-{header}");
                    let mut mask = json!({ "type": kind });
                    if header == "dns" {
                        mask["settings"] = json!({ "domain": cfg.host.as_deref().unwrap_or("www.baidu.com") });
                    }
                    masks.push(mask);
                }
                ss["finalmask"] = json!({ "udp": masks });
            }
            for (field, value) in [("mtu", &cfg.mtu), ("tti", &cfg.tti)] {
                if let Some(value) = value.as_deref().and_then(|value| value.parse::<u16>().ok()) {
                    kcp[field] = value.into();
                }
            }
            ss["kcpSettings"] = kcp;
        }
        Network::Raw => {
            // Header camouflage only exists on raw TCP.
            if cfg.camouflage == Camouflage::Http {
                let host = cfg.host.clone().unwrap_or_else(|| cfg.addr.clone());
                ss["rawSettings"] = json!({
                    "header": {
                        "type": "http",
                        "request": {
                            "path": [cfg.path],
                            "headers": { "Host": [host] }
                        }
                    }
                });
            }
        }
    }

    if let Some(mask) = &cfg.final_mask {
        ss["finalmask"] = json_object(mask, "FinalMask")?;
    }
    Ok(ss)
}

fn json_object(text: &str, field: &str) -> Result<Value> {
    match serde_json::from_str::<Value>(text) {
        Ok(value) if value.is_object() => Ok(value),
        _ => Err(Error::BadParams {
            engine: EngineId::Xray,
            reason: format!("{field} must be a JSON object"),
        }),
    }
}

// ---------------------------------------------------------------------------
// Chaining
// ---------------------------------------------------------------------------

/// The previous link, as an Xray outbound.
fn upstream_outbound(up: &UpstreamProxy) -> Value {
    match up.kind {
        UpstreamKind::Socks5 => json!({
            "tag": TAG_UPSTREAM,
            "protocol": "socks",
            "settings": { "servers": [{ "address": up.host, "port": up.port }] }
        }),
        UpstreamKind::Http => json!({
            "tag": TAG_UPSTREAM,
            "protocol": "http",
            "settings": { "servers": [{ "address": up.host, "port": up.port }] }
        }),
    }
}

/// Make the outbound tagged `from` dial through the one tagged `to`.
fn chain_through(outbounds: &mut [Value], from: &str, to: &str) -> Result<()> {
    let target = outbounds
        .iter_mut()
        .find(|o| o.get("tag").and_then(|t| t.as_str()) == Some(from))
        .ok_or_else(|| Error::Other(format!("xray: no outbound tagged `{from}` to chain")))?;

    if let Some(obj) = target.as_object_mut() {
        let ss = obj
            .entry("streamSettings")
            .or_insert_with(|| json!({}));
        if let Some(ss_obj) = ss.as_object_mut() {
            ss_obj.insert("sockopt".into(), json!({ "dialerProxy": to }));
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Stats
// ---------------------------------------------------------------------------

/// Xray reports throughput over a gRPC stats service. The Home screen's traffic
/// box reads it.
fn add_stats_api(root: &mut Value, api_port: u16) {
    root["stats"] = json!({});
    root["api"] = json!({ "tag": "api", "services": ["StatsService"] });
    root["policy"] = json!({
        "system": {
            "statsInboundUplink": true,
            "statsInboundDownlink": true,
            "statsOutboundUplink": true,
            "statsOutboundDownlink": true
        }
    });

    if let Some(inbounds) = root["inbounds"].as_array_mut() {
        inbounds.push(json!({
            "tag": "api-in",
            "listen": "127.0.0.1",
            "port": api_port,
            "protocol": "dokodemo-door",
            "settings": { "address": "127.0.0.1" }
        }));
    }

    if let Some(rules) = root["routing"]["rules"].as_array_mut() {
        rules.insert(
            0,
            json!({ "type": "field", "inboundTag": ["api-in"], "outboundTag": "api" }),
        );
    }
}

fn socks_from(lease: &PortLease) -> Result<UpstreamProxy> {
    Ok(UpstreamProxy {
        host: "127.0.0.1".into(),
        port: lease.socks_port()?,
        kind: UpstreamKind::Socks5,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::modifiers::{self, ModifierId, ModifierSpec};
    use crate::engine::ports::{PortAllocator, PortWish};

    fn lease() -> PortLease {
        PortAllocator::new()
            .lease(PortWish::Ephemeral, PortWish::None, PortWish::None)
            .unwrap()
    }

    fn vless_spec() -> EngineSpec {
        EngineSpec {
            engine: EngineId::Xray,
            protocol: Protocol::Vless,
            params: json!({
                "addr": "fra01.betrnet.io", "port": 443,
                "pass": "8f2c1d90-4b7a-4e11-9a02",
                "flow": "vision", "network": "raw", "tls": "reality",
                "sni": "www.speedtest.net", "publicKey": "kQx2"
            }),
            modifiers: vec![],
            upstream: None,
        }
    }

    fn tag<'a>(json: &'a Value, tag: &str) -> Option<&'a Value> {
        json["outbounds"].as_array()?.iter().find(|o| o["tag"] == tag)
    }

    #[test]
    fn reality_vision_lands_in_the_right_places() {
        let r = build(&vless_spec(), &lease(), "warning").unwrap();
        let proxy = tag(&r.json, TAG_PROXY).unwrap();
        assert_eq!(proxy["protocol"], "vless");
        assert_eq!(proxy["settings"]["vnext"][0]["users"][0]["flow"], "xtls-rprx-vision");
        assert_eq!(proxy["streamSettings"]["security"], "reality");
        assert_eq!(proxy["streamSettings"]["realitySettings"]["serverName"], "www.speedtest.net");
    }

    #[test]
    fn the_socks_inbound_matches_the_lease() {
        let l = lease();
        let want = l.socks.unwrap();
        let r = build(&vless_spec(), &l, "warning").unwrap();
        assert_eq!(r.json["inbounds"][0]["port"], want);
        assert_eq!(r.socks.port, want);
    }

    /// An upstream link rewires the outbound graph — this is chaining.
    #[test]
    fn an_upstream_becomes_a_dialer_proxy() {
        let mut s = vless_spec();
        s.upstream = Some(UpstreamProxy {
            host: "127.0.0.1".into(),
            port: 1080,
            kind: UpstreamKind::Socks5,
        });

        let r = build(&s, &lease(), "warning").unwrap();

        let up = tag(&r.json, TAG_UPSTREAM).expect("upstream outbound missing");
        assert_eq!(up["settings"]["servers"][0]["port"], 1080);

        let proxy = tag(&r.json, TAG_PROXY).unwrap();
        assert_eq!(proxy["streamSettings"]["sockopt"]["dialerProxy"], TAG_UPSTREAM);
    }


    /// The design's headline: SNI Spoof and Fragment stacked on one Xray, with a
    /// chained upstream underneath. All three must show up together.
    #[test]
    fn modifiers_and_upstream_compose() {
        let mut s = vless_spec();
        s.upstream = Some(UpstreamProxy {
            host: "127.0.0.1".into(),
            port: 1080,
            kind: UpstreamKind::Socks5,
        });
        s.modifiers = vec![
            ModifierSpec {
                id: ModifierId::SniSpoof,
                params: json!({ "sniHost": "www.speedtest.net", "fakeDomain": "cdn.jsdelivr.net" }),
            },
            ModifierSpec {
                id: ModifierId::TlsFragment,
                params: json!({ "packets": "1-3", "length": "10-20", "interval": "10-20" }),
            },
        ];
        modifiers::apply_all(&mut s).unwrap();

        let r = build(&s, &lease(), "warning").unwrap();

        // Fragment became its own outbound...
        let frag = tag(&r.json, TAG_FRAGMENT).expect("fragment outbound missing");
        assert_eq!(frag["settings"]["fragment"]["packets"], "1-3");

        // ...the real outbound dials through it...
        assert_eq!(
            tag(&r.json, TAG_PROXY).unwrap()["streamSettings"]["sockopt"]["dialerProxy"],
            TAG_FRAGMENT
        );
        // ...and fragment itself dials through the upstream link.
        assert_eq!(
            frag["streamSettings"]["sockopt"]["dialerProxy"],
            TAG_UPSTREAM
        );
    }

    #[test]
    fn ws_carries_path_and_host() {
        let mut s = vless_spec();
        s.params = json!({
            "addr": "ams02.betrnet.io", "port": 2087, "pass": "a41f",
            "network": "ws", "tls": "tls", "path": "/ray", "host": "cdn.example"
        });
        s.protocol = Protocol::VMess;

        let r = build(&s, &lease(), "warning").unwrap();
        let ss = &tag(&r.json, TAG_PROXY).unwrap()["streamSettings"];
        assert_eq!(ss["wsSettings"]["path"], "/ray");
        assert_eq!(ss["wsSettings"]["headers"]["Host"], "cdn.example");
    }

    #[test]
    fn custom_json_is_passed_through_untouched() {
        let mut s = vless_spec();
        s.protocol = Protocol::CustomJson;
        s.params = json!({
            "addr": "x.io", "port": 1,
            "rawJson": { "outbounds": [{ "tag": "mine", "protocol": "freedom" }] }
        });

        let r = build(&s, &lease(), "warning").unwrap();
        assert_eq!(r.json["outbounds"][0]["tag"], "mine");
    }

    #[test]
    fn an_unsupported_protocol_is_refused() {
        let mut s = vless_spec();
        s.protocol = Protocol::Hysteria2;
        assert!(matches!(
            build(&s, &lease(), "warning"),
            Err(Error::UnsupportedProtocol { .. })
        ));
    }
}
