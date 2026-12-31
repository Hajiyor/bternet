//! `NeutralConfig` → OpenVPN `.ovpn`.
//!
//! Like WireGuard, OpenVPN is a `FullTunnel`. Settings exposes only protocol
//! (`udp|tcp`) and LZ4 compression — matching the design's `ovpnProto` and
//! `ovpnComp` — so that is what this emits on top of the inline certificate
//! blocks.
//!
//! Most real `.ovpn` files arrive as a complete profile the user imported. When
//! `inlineProfile` is present it wins outright: rewriting a profile a provider
//! handed out is a reliable way to break a working connection.

use crate::engine::{EngineSpec, Protocol};
use crate::error::{Error, Result};

use super::neutral::NeutralConfig;

pub struct OvpnRender {
    pub conf: String,
    /// True when the user supplied a complete profile and we passed it through.
    pub passthrough: bool,
}

pub fn build(spec: &EngineSpec) -> Result<OvpnRender> {
    if spec.protocol != Protocol::OpenVpn {
        return Err(Error::UnsupportedProtocol {
            engine: spec.engine,
            protocol: spec.protocol,
        });
    }

    if let Some(profile) = opt(spec, "inlineProfile") {
        validate_client_profile(&profile, spec)?;
        return Ok(OvpnRender {
            conf: profile,
            passthrough: true,
        });
    }

    let cfg = NeutralConfig::from_spec(spec)?;
    let proto = opt(spec, "proto").unwrap_or_else(|| "udp".into());
    if !matches!(proto.as_str(), "udp" | "tcp") {
        return Err(Error::BadParams {
            engine: spec.engine,
            reason: format!("proto must be udp or tcp, got `{proto}`"),
        });
    }

    let ca = opt(spec, "ca").ok_or(Error::MissingParam {
        engine: spec.engine,
        field: "ca",
    })?;

    let mut conf = String::new();
    conf.push_str("client\n");
    conf.push_str("dev tun\n");
    conf.push_str(&format!("proto {proto}\n"));
    conf.push_str(&format!("remote {} {}\n", cfg.addr, cfg.port));
    conf.push_str("resolv-retry infinite\n");
    conf.push_str("nobind\n");
    conf.push_str("persist-key\n");
    conf.push_str("persist-tun\n");
    conf.push_str("remote-cert-tls server\n");
    conf.push_str("verb 3\n");

    if opt_bool(spec, "compression").unwrap_or(false) {
        // The design's card says "LZ4 — helps on slow links".
        conf.push_str("compress lz4-v2\n");
    }

    if cfg.allow_insecure {
        conf.push_str("verify-x509-name none\n");
    }

    if let Some(user) = opt(spec, "username") {
        if user.contains(['\r', '\n']) || cfg.pass.contains(['\r', '\n']) {
            return Err(Error::Other(
                "OpenVPN username and password must each occupy one line".into(),
            ));
        }
        conf.push_str(&inline_block(
            "auth-user-pass",
            &format!("{user}\n{}", cfg.pass),
        ));
    }

    conf.push_str(&inline_block("ca", &ca));
    if let Some(cert) = opt(spec, "cert") {
        conf.push_str(&inline_block("cert", &cert));
    }
    if let Some(key) = opt(spec, "key") {
        conf.push_str(&inline_block("key", &key));
    }
    if let Some(ta) = opt(spec, "tlsAuth") {
        conf.push_str(&inline_block("tls-auth", &ta));
        conf.push_str("key-direction 1\n");
    } else if let Some(tc) = opt(spec, "tlsCrypt") {
        conf.push_str(&inline_block("tls-crypt", &tc));
    }

    validate_client_profile(&conf, spec)?;
    Ok(OvpnRender {
        conf,
        passthrough: false,
    })
}

fn validate_client_profile(profile: &str, spec: &EngineSpec) -> Result<()> {
    let allowed = [
        "client",
        "tls-client",
        "dev",
        "dev-type",
        "dev-node",
        "proto",
        "remote",
        "remote-random",
        "remote-random-hostname",
        "port",
        "rport",
        "nobind",
        "persist-key",
        "persist-tun",
        "resolv-retry",
        "connect-retry",
        "connect-retry-max",
        "connect-timeout",
        "verb",
        "mute",
        "mute-replay-warnings",
        "auth",
        "auth-nocache",
        "auth-retry",
        "remote-cert-tls",
        "verify-x509-name",
        "peer-fingerprint",
        "cipher",
        "data-ciphers",
        "data-ciphers-fallback",
        "ncp-ciphers",
        "tls-version-min",
        "tls-version-max",
        "tls-cipher",
        "tls-ciphersuites",
        "key-direction",
        "reneg-sec",
        "tun-mtu",
        "mssfix",
        "sndbuf",
        "rcvbuf",
        "ping",
        "ping-restart",
        "ping-exit",
        "keepalive",
        "explicit-exit-notify",
        "comp-lzo",
        "compress",
        "allow-compression",
        "disable-dco",
        "windows-driver",
        "redirect-gateway",
        "route",
        "route-ipv6",
        "route-nopull",
        "pull",
        "pull-filter",
        "dhcp-option",
        "block-outside-dns",
        "setenv",
        "setenv-safe",
    ];
    let inline = [
        "ca",
        "cert",
        "key",
        "tls-auth",
        "tls-crypt",
        "tls-crypt-v2",
        "auth-user-pass",
        "peer-fingerprint",
    ];
    if profile.contains('\0') {
        return Err(Error::Other(
            "OpenVPN profiles cannot contain NUL bytes".into(),
        ));
    }
    let mut block = None;
    for line in profile.lines().map(str::trim) {
        if let Some(name) = block {
            if line == format!("</{name}>") {
                block = None;
            }
            continue;
        }
        if line.is_empty() || line.starts_with(['#', ';']) {
            continue;
        }
        if let Some(name) = line
            .strip_prefix('<')
            .and_then(|line| line.strip_suffix('>'))
        {
            if inline.contains(&name) {
                block = Some(name);
                continue;
            }
            if matches!(name, "connection" | "/connection") {
                continue;
            }
        }
        let directive = line.split_ascii_whitespace().next().unwrap_or_default();
        if directive.contains(['\'', '"', '\\'])
            || line.ends_with('\\')
            || !allowed.contains(&directive)
        {
            return Err(Error::BadParams { engine: spec.engine,
                reason: format!("unsupported OpenVPN option: {directive}. Embed certificates and credentials in the client profile") });
        }
    }
    if block.is_some() {
        return Err(Error::Other("Unclosed inline OpenVPN section".into()));
    }
    Ok(())
}

fn inline_block(tag: &str, body: &str) -> String {
    format!("<{tag}>\n{}\n</{tag}>\n", body.trim())
}

fn opt(spec: &EngineSpec, field: &str) -> Option<String> {
    spec.params
        .get(field)
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn opt_bool(spec: &EngineSpec, field: &str) -> Option<bool> {
    spec.params.get(field).and_then(|v| v.as_bool())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::EngineId;

    fn spec(params: serde_json::Value) -> EngineSpec {
        EngineSpec {
            engine: EngineId::OpenVpn,
            protocol: Protocol::OpenVpn,
            params,
            modifiers: vec![],
            upstream: None,
        }
    }

    /// The design's London-OVPN sample.
    #[test]
    fn renders_a_profile() {
        let r = build(&spec(serde_json::json!({
            "addr": "lon.betrnet.io", "port": 1194, "pass": "x",
            "proto": "udp", "ca": "-----BEGIN CERTIFICATE-----\nabc\n-----END CERTIFICATE-----"
        })))
        .unwrap();

        assert!(!r.passthrough);
        assert!(r.conf.contains("remote lon.betrnet.io 1194"));
        assert!(r.conf.contains("proto udp"));
        assert!(r.conf.contains("<ca>"));
        assert!(!r.conf.contains("compress"));
    }

    #[test]
    fn compression_matches_the_settings_toggle() {
        let r = build(&spec(serde_json::json!({
            "addr": "l.io", "port": 1194, "pass": "x", "ca": "CERT", "compression": true
        })))
        .unwrap();
        assert!(r.conf.contains("compress lz4-v2"));
    }

    /// An imported profile must survive untouched.
    #[test]
    fn an_inline_profile_wins() {
        let raw = "client\nremote example.org 443\n# hand tuned";
        let r = build(&spec(serde_json::json!({
            "addr": "ignored", "port": 1, "inlineProfile": raw
        })))
        .unwrap();
        assert!(r.passthrough);
        assert_eq!(r.conf, raw);
    }

    #[test]
    fn a_bad_proto_is_refused() {
        let e = build(&spec(serde_json::json!({
            "addr": "l.io", "port": 1194, "pass": "x", "ca": "C", "proto": "sctp"
        })));
        assert!(matches!(e, Err(Error::BadParams { .. })));
    }
}
