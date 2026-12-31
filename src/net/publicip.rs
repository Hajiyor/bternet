//! The user's public IP — the chip at the top of the Home screen.
//!
//! The design shows this always: your real address when disconnected, the exit
//! server's once connected (`chipIp: conn ? '45.128.207.34' : '2.187.44.19'`).
//!
//! **This must go through the tunnel when one is up.** If it queried directly
//! while connected, the chip would show the user's real IP and they would think
//! the tunnel had failed — or worse, it would show a tunnelled address while
//! traffic was actually going direct, and they would believe they were hidden
//! when they were not. That is the single most dangerous thing this app could
//! get wrong, so the proxy is threaded in explicitly rather than left to the
//! system default.

use std::net::{IpAddr, Ipv4Addr};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};

/// Per-request timeout. Short: this is a small text response, and a stalled
/// lookup should fall through to the next endpoint rather than hang the chip.
const TIMEOUT: Duration = Duration::from_secs(8);

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PublicIp {
    pub ip: String,
    /// Two-letter country code when the endpoint reports one.
    pub country: Option<String>,
    /// True when the answer came through the active tunnel.
    pub via_proxy: bool,
}

/// The shape of an endpoint's answer.
#[derive(Clone, Copy, Debug)]
enum Format {
    /// Cloudflare's `key=value` trace body.
    Trace,
    /// JSON carrying `ip` and a two-letter `country`.
    Json,
    /// The address alone, nothing else.
    Plain,
}

/// Direct lookup endpoints (bound to IPv4 on the primary pass).
///
/// Cloudflare first: its `/cdn-cgi/trace` returns the country too, and it is
/// among the last things to be blocked in the places this app is for. The two
/// JSON services behind it also name a country, because the chip draws that
/// country's flag — falling straight through to a bare address would leave the
/// flag empty for the whole session. The plain IPv4-only endpoints are the last
/// resort, where an address with no flag still beats nothing.
const DIRECT_ENDPOINTS: &[(&str, Format)] = &[
    ("https://www.cloudflare.com/cdn-cgi/trace", Format::Trace),
    ("https://api.country.is/", Format::Json),
    ("https://ipinfo.io/json", Format::Json),
    ("https://api4.ipify.org", Format::Plain),
    ("https://ipv4.icanhazip.com", Format::Plain),
];

/// Proxied lookup endpoints (`socks5h://`).
///
/// Because `socks5h://` resolves hostnames on the exit server, a local IPv4
/// bind cannot force the remote connection to IPv4. Trying Cloudflare's IPv4
/// literal `1.1.1.1` first guarantees an IPv4 exit lookup with a country code
/// in one request; dual-stack and IPv4-only plain endpoints follow as fallbacks.
const PROXY_ENDPOINTS: &[(&str, Format)] = &[
    ("https://1.1.1.1/cdn-cgi/trace", Format::Trace),
    ("https://www.cloudflare.com/cdn-cgi/trace", Format::Trace),
    ("https://api.country.is/", Format::Json),
    ("https://ipinfo.io/json", Format::Json),
    ("https://api4.ipify.org", Format::Plain),
    ("https://ipv4.icanhazip.com", Format::Plain),
];

/// Fallback endpoints when a direct IPv4-bound lookup fails completely (e.g.
/// an IPv6-only network).
const FALLBACK_ENDPOINTS: &[(&str, Format)] = &[
    ("https://www.cloudflare.com/cdn-cgi/trace", Format::Trace),
    ("https://api.country.is/", Format::Json),
    ("https://ipinfo.io/json", Format::Json),
    ("https://api.ipify.org", Format::Plain),
    ("https://icanhazip.com", Format::Plain),
];

/// Look up the public IP, preferring IPv4 and falling back to IPv6 only if
/// IPv4 is unavailable.
///
/// `socks_port` is the terminal link's local SOCKS when a chain is running.
/// Pass `None` to query directly.
pub async fn lookup(socks_port: Option<u16>) -> Result<PublicIp> {
    if socks_port.is_some() {
        lookup_route(socks_port, None, true, TIMEOUT, PROXY_ENDPOINTS).await
    } else {
        // Force IPv4 on the primary pass so dual-stack endpoints do not prefer
        // AAAA records over IPv4 when the ISP provides IPv6.
        match lookup_route(
            None,
            Some(IpAddr::V4(Ipv4Addr::UNSPECIFIED)),
            false,
            TIMEOUT,
            DIRECT_ENDPOINTS,
        )
        .await
        {
            Ok(found) => Ok(found),
            Err(ipv4_err) => {
                tracing::debug!(error = %ipv4_err, "direct IPv4 public ip lookup failed; falling back to default stack");
                lookup_route(None, None, false, TIMEOUT, FALLBACK_ENDPOINTS).await
            }
        }
    }
}

/// Verify the exit address with a request sourced from the active adapter.
pub async fn lookup_tun() -> Result<PublicIp> {
    let address: Ipv4Addr = crate::sys::tun::INTERFACE_IPV4
        .parse()
        .expect("valid TUN address");
    lookup_route(
        None,
        Some(address.into()),
        true,
        Duration::from_secs(4),
        DIRECT_ENDPOINTS,
    )
    .await
}

async fn lookup_route(
    socks_port: Option<u16>,
    bind: Option<IpAddr>,
    via_proxy: bool,
    timeout: Duration,
    endpoints: &[(&str, Format)],
) -> Result<PublicIp> {
    let mut builder = reqwest::Client::builder()
        .timeout(timeout)
        // A default UA is a fingerprint; a common browser one is not.
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36");

    if let Some(port) = socks_port {
        let proxy = reqwest::Proxy::all(format!("socks5h://127.0.0.1:{port}"))
            .map_err(|e| Error::Other(format!("public ip: bad proxy url: {e}")))?;
        builder = builder.proxy(proxy);
    } else {
        // Explicitly ignore any system proxy. We may have set it ourselves, and
        // a direct lookup that silently went through our own tunnel would
        // report the wrong thing.
        builder = builder.no_proxy();
    }
    if let Some(address) = bind {
        builder = builder.local_address(address);
    }

    let client = builder
        .build()
        .map_err(|e| Error::Other(format!("public ip: client: {e}")))?;

    let mut last_error = String::new();
    let mut ipv4_only: Option<PublicIp> = None;
    let mut ipv6_best: Option<PublicIp> = None;
    let mut known_country: Option<String> = None;

    for (url, format) in endpoints {
        match fetch(&client, url, *format).await {
            Ok(mut found) => {
                found.via_proxy = via_proxy;
                if known_country.is_none() {
                    known_country = found.country.clone();
                }
                if is_ipv4(&found.ip) {
                    if found.country.is_none() {
                        found.country = known_country.clone();
                    }
                    if found.country.is_some() {
                        return Ok(found);
                    }
                    ipv4_only.get_or_insert(found);
                } else if ipv6_best
                    .as_ref()
                    .is_none_or(|best| best.country.is_none() && found.country.is_some())
                {
                    ipv6_best = Some(found);
                }
            }
            Err(e) => {
                last_error = e.to_string();
                tracing::debug!(url, error = %last_error, "public ip endpoint failed");
            }
        }
    }

    if let Some(mut found) = ipv4_only {
        if found.country.is_none() {
            found.country = known_country;
        }
        return Ok(found);
    }
    if let Some(found) = ipv6_best {
        return Ok(found);
    }

    Err(Error::Other(format!(
        "could not determine the public IP: {last_error}"
    )))
}

async fn fetch(client: &reqwest::Client, url: &str, format: Format) -> Result<PublicIp> {
    let body = client
        .get(url)
        .send()
        .await
        .map_err(|e| Error::Other(e.to_string()))?
        .error_for_status()
        .map_err(|e| Error::Other(e.to_string()))?
        .text()
        .await
        .map_err(|e| Error::Other(e.to_string()))?;

    match format {
        Format::Trace => parse_trace(&body),
        Format::Json => parse_json(&body),
        Format::Plain => {
            let ip = body.trim().to_string();
            validate(&ip)?;
            Ok(PublicIp {
                ip,
                country: None,
                via_proxy: false,
            })
        }
    }
}

/// Parse a `{"ip": "…", "country": "IR"}` body.
///
/// Written against the two services above, which agree on those key names.
/// Anything else in the object is ignored rather than rejected — `ipinfo.io`
/// adds a city and an ASN, and a stricter parser would break the day it adds
/// one more.
fn parse_json(body: &str) -> Result<PublicIp> {
    let value: serde_json::Value =
        serde_json::from_str(body).map_err(|e| Error::Other(format!("not JSON: {e}")))?;

    let ip = value
        .get("ip")
        .and_then(|v| v.as_str())
        .ok_or_else(|| Error::Other("JSON body had no ip field".into()))?
        .trim()
        .to_string();
    validate(&ip)?;

    // Two letters or nothing: the chip looks the flag up by code, and a full
    // country name would silently never match.
    let country = value
        .get("country")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|c| c.len() == 2 && c.chars().all(|ch| ch.is_ascii_alphabetic()))
        .map(|c| c.to_ascii_uppercase());

    Ok(PublicIp {
        ip,
        country,
        via_proxy: false,
    })
}

/// Parse Cloudflare's `key=value` trace body.
fn parse_trace(body: &str) -> Result<PublicIp> {
    let mut ip = None;
    let mut country = None;

    for line in body.lines() {
        match line.split_once('=') {
            Some(("ip", v)) => ip = Some(v.trim().to_string()),
            Some(("loc", v)) => {
                let v = v.trim();
                // `XX` is Cloudflare's placeholder for "unknown".
                if v.len() == 2 && v != "XX" && v.bytes().all(|byte| byte.is_ascii_alphabetic()) {
                    country = Some(v.to_ascii_uppercase());
                }
            }
            _ => {}
        }
    }

    let ip = ip.ok_or_else(|| Error::Other("trace body had no ip= line".into()))?;
    validate(&ip)?;

    Ok(PublicIp {
        ip,
        country,
        via_proxy: false,
    })
}

fn is_ipv4(ip: &str) -> bool {
    ip.parse::<IpAddr>().is_ok_and(|addr| addr.is_ipv4())
}

/// Make sure the answer is actually an address.
///
/// Without this, a captive portal or an error page would end up rendered in the
/// chip as though it were the user's IP.
fn validate(ip: &str) -> Result<()> {
    if ip.parse::<std::net::IpAddr>().is_ok() {
        Ok(())
    } else {
        Err(Error::Other(format!("`{ip}` is not an IP address")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_a_cloudflare_trace() {
        let body = "fl=123abc\nh=www.cloudflare.com\nip=2.187.44.19\nts=1700000000\nloc=IR\n";
        let got = parse_trace(body).unwrap();
        assert_eq!(got.ip, "2.187.44.19");
        assert_eq!(got.country.as_deref(), Some("IR"));
    }

    #[test]
    fn ipv6_is_accepted() {
        let got = parse_trace("ip=2606:4700:4700::1111\nloc=US\n").unwrap();
        assert_eq!(got.ip, "2606:4700:4700::1111");
    }

    #[test]
    fn unknown_location_becomes_none() {
        let got = parse_trace("ip=1.1.1.1\nloc=XX\n").unwrap();
        assert_eq!(got.country, None);
    }

    /// A captive portal returning an HTML error page must not end up in the
    /// chip looking like an address.
    #[test]
    fn a_non_address_body_is_rejected() {
        assert!(parse_trace("ip=<html>Access Denied</html>\n").is_err());
        assert!(validate("not an ip").is_err());
        assert!(validate("").is_err());
    }

    #[test]
    fn a_trace_without_an_ip_line_is_rejected() {
        assert!(parse_trace("fl=abc\nloc=IR\n").is_err());
    }

    #[test]
    fn parses_a_json_body() {
        let got = parse_json(r#"{"ip":"164.215.163.241","country":"IR"}"#).unwrap();
        assert_eq!(got.ip, "164.215.163.241");
        assert_eq!(got.country.as_deref(), Some("IR"));
    }

    /// `ipinfo.io` sends a good deal more than these two keys, and will send
    /// more still in a year's time.
    #[test]
    fn extra_json_fields_are_ignored() {
        let body = r#"{"ip":"45.128.207.34","city":"Frankfurt","country":"de","org":"AS1234"}"#;
        let got = parse_json(body).unwrap();
        assert_eq!(got.ip, "45.128.207.34");
        // Upper-cased, because the flag table is keyed that way.
        assert_eq!(got.country.as_deref(), Some("DE"));
    }

    /// A country name where a code was expected would never match a flag, so it
    /// is dropped rather than carried through.
    #[test]
    fn a_non_code_country_becomes_none() {
        let got = parse_json(r#"{"ip":"1.1.1.1","country":"Germany"}"#).unwrap();
        assert_eq!(got.country, None);

        let got = parse_json(r#"{"ip":"1.1.1.1"}"#).unwrap();
        assert_eq!(got.country, None);
    }

    #[test]
    fn a_json_body_without_an_address_is_rejected() {
        assert!(parse_json(r#"{"country":"IR"}"#).is_err());
        assert!(parse_json(r#"{"ip":"<html>blocked</html>"}"#).is_err());
        assert!(parse_json("<html>captive portal</html>").is_err());
    }

    #[test]
    fn detects_ipv4_vs_ipv6() {
        assert!(is_ipv4("2.187.44.19"));
        assert!(is_ipv4("255.255.255.255"));
        assert!(!is_ipv4("2a05:1a00:1e01:cc00:c4b2:b5eb:8008:770a"));
        assert!(!is_ipv4("2606:4700::1111"));
        assert!(!is_ipv4("not-an-ip"));
    }
}
