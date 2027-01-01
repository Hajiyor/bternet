//! Measure configured DNS resolvers by issuing DNS queries.

use std::{
    net::IpAddr,
    time::{Duration, Instant},
};

pub async fn probe_address(address: &str) -> crate::net::ping::PingResult {
    use crate::net::ping::PingResult;

    let Ok(ip) = address.trim().parse::<IpAddr>() else {
        return PingResult::failed();
    };
    let endpoint = (ip, 53).into();
    let mut samples = Vec::with_capacity(3);
    let mut prefer_tcp = false;
    for _ in 0..3 {
        let request = make_query("example.com");
        let mut elapsed = None;
        if !prefer_tcp {
            elapsed = timed_dns_probe(query_udp(endpoint, &request), &request, 900).await;
        }
        if elapsed.is_none() {
            elapsed = timed_dns_probe(query_tcp(endpoint, &request), &request, 1300).await;
            prefer_tcp = elapsed.is_some();
        }
        if let Some(elapsed) = elapsed {
            samples.push(elapsed);
        }
    }
    let mut result = PingResult::failed();
    result.loss_pct = (100 * (3 - samples.len()) / 3) as _;
    if let Some(min) = samples.iter().min().copied() {
        result.ms = Some(samples.iter().sum::<u32>() / samples.len() as u32);
        result.jitter_ms = samples.iter().max().copied().unwrap_or(min) - min;
    }
    result
}

pub(crate) async fn check_resolver(endpoint: std::net::SocketAddr, timeout_ms: u64) -> bool {
    let request = make_query("example.com");
    timed_dns_probe(query_udp(endpoint, &request), &request, timeout_ms)
        .await
        .is_some()
}

async fn timed_dns_probe(
    query: impl std::future::Future<Output = Option<Vec<u8>>>,
    request: &[u8],
    timeout_ms: u64,
) -> Option<u32> {
    let start = Instant::now();
    let response = tokio::time::timeout(Duration::from_millis(timeout_ms), query)
        .await
        .ok()??;
    let (_, _, rcode) = inspect_reply(&response, request)?;
    let answer_count = u16::from_be_bytes([response[6], response[7]]);
    (rcode == 0 && answer_count != 0).then(|| start.elapsed().as_millis().max(1) as u32)
}

fn make_query(domain: &str) -> Vec<u8> {
    let transaction = uuid::Uuid::new_v4();
    let mut request = transaction.as_bytes()[..2].to_vec();
    request.extend_from_slice(b"\x01\x20\0\x01\0\0\0\0\0\0");
    for label in domain.split('.') {
        request.push(label.len() as u8);
        request.extend_from_slice(label.as_bytes());
    }
    request.extend_from_slice(b"\0\0\x01\0\x01");
    request
}

async fn query_udp(address: std::net::SocketAddr, request: &[u8]) -> Option<Vec<u8>> {
    let socket = tokio::net::UdpSocket::bind(bind_addr(address.ip()))
        .await
        .ok()?;
    socket.connect(address).await.ok()?;
    socket.send(request).await.ok()?;
    let mut reply = vec![0; 4096];
    let size = socket.recv(&mut reply).await.ok()?;
    reply.truncate(size);
    if reply.get(..2) == request.get(..2) && reply.get(2).is_some_and(|flags| flags & 2 != 0) {
        return query_tcp(address, request).await;
    }
    Some(reply)
}

async fn query_tcp(address: std::net::SocketAddr, request: &[u8]) -> Option<Vec<u8>> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let mut stream = tokio::net::TcpStream::connect(address).await.ok()?;
    stream.write_u16(request.len() as u16).await.ok()?;
    stream.write_all(request).await.ok()?;
    let mut reply = vec![0; stream.read_u16().await.ok()? as usize];
    stream.read_exact(&mut reply).await.ok()?;
    Some(reply)
}

fn bind_addr(ip: IpAddr) -> std::net::SocketAddr {
    if ip.is_ipv4() {
        (std::net::Ipv4Addr::UNSPECIFIED, 0).into()
    } else {
        (std::net::Ipv6Addr::UNSPECIFIED, 0).into()
    }
}

fn inspect_reply(reply: &[u8], request: &[u8]) -> Option<(bool, bool, u8)> {
    let question = request.get(12..)?;
    let flags = *reply.get(2)?;
    if reply.get(..2)? != request.get(..2)?
        || flags & 0x82 != 0x80
        || reply.get(12..12 + question.len())? != question
    {
        return None;
    }
    let mut at = 12 + question.len();
    let mut answers = Vec::new();
    let answer_count = u16::from_be_bytes([*reply.get(6)?, *reply.get(7)?]);
    for _ in 0..answer_count {
        loop {
            let length = *reply.get(at)? as usize;
            at += 1;
            if length == 0 {
                break;
            }
            if length & 0xc0 == 0xc0 {
                at += 1;
                break;
            }
            if length > 63 {
                return None;
            }
            at += length;
        }
        let header = reply.get(at..at + 10)?;
        at += 10;
        let length = u16::from_be_bytes([header[8], header[9]]) as usize;
        let answer = reply.get(at..at + length)?;
        if header[..4] == [0, 1, 0, 1] && length == 4 {
            answers.push(answer);
        }
        at += length;
    }
    let code = *reply.get(3)?;
    let expected = code & 0xf == 0
        && !answers.is_empty()
        && answers
            .iter()
            .all(|answer| *answer == [192, 0, 0, 170] || *answer == [192, 0, 0, 171]);
    Some((expected, code & 0x20 != 0, code & 0xf))
}

/// Extended bulk DNS resolver list (7,600+ community & ISP IPv4 resolvers) bundled for scanning.
pub const BULK_DNS_RESOLVERS: &str = include_str!("../../assets/dns_resolvers.txt");

/// Total number of unique built-in resolvers in the scanner pool.
pub fn total_resolver_pool_count() -> usize {
    TUNNEL_RESOLVER_CANDIDATES.len()
        + BULK_DNS_RESOLVERS
            .lines()
            .filter(|l| !l.trim().is_empty())
            .count()
}

/// Resolve an IPv4 A record via a specific UDP DNS resolver (used by SNI Scanner when OS DNS is 127.0.0.1).
pub async fn resolve_a_via(
    domain: &str,
    resolver: std::net::SocketAddr,
    timeout_ms: u64,
) -> Option<std::net::Ipv4Addr> {
    let req = make_query_type(domain, 1);
    let reply = tokio::time::timeout(Duration::from_millis(timeout_ms), query_udp(resolver, &req))
        .await
        .ok()??;
    let (rcode, ips) = extract_a_records(&reply, &req)?;
    if rcode != 0 {
        return None;
    }
    ips.into_iter()
        .map(std::net::Ipv4Addr::from)
        .find(|ip| !is_censorship_hijack_ipv4(&ip.octets()))
}

/// Curated Iranian ISP recursive + clean global UDP-53 resolvers for DNS tunneling.
/// Anti-sanction resolvers (Shecan, Electro, 403, Radar, Begzar) are intentionally excluded
/// because they hijack/filter queries and are unsuitable for DNS tunnel forwarding.
pub const TUNNEL_RESOLVER_CANDIDATES: &[(&str, &str)] = &[
    // Iranian ISP recursive resolvers (stay reachable inside national network)
    ("217.218.127.127", "مخابرات (TCI)"),
    ("217.218.155.155", "مخابرات 2 (TCI)"),
    ("85.15.1.14", "شاتل (Shatel)"),
    ("85.15.1.15", "شاتل 2 (Shatel)"),
    ("194.36.174.161", "آسیاتک (Asiatech)"),
    ("91.99.101.12", "پارس‌آنلاین"),
    ("5.202.100.100", "پیشگامان"),
    ("185.231.182.126", "هاست‌ایران"),
    ("80.191.40.41", "تیک‌نت / مخابرات"),
    ("2.189.44.44", "افرانت"),
    ("185.8.172.14", "رسپینا"),
    ("37.152.182.112", "شلتر"),
    // Clean global recursive resolvers
    ("1.1.1.1", "Cloudflare"),
    ("1.0.0.1", "Cloudflare 2"),
    ("8.8.8.8", "Google"),
    ("8.8.4.4", "Google 2"),
    ("9.9.9.9", "Quad9"),
    ("149.112.112.112", "Quad9 2"),
    ("208.67.222.222", "OpenDNS"),
    ("208.67.220.220", "OpenDNS 2"),
    ("94.140.14.14", "AdGuard"),
    ("76.76.2.0", "ControlD"),
    ("4.2.2.1", "Level3"),
    ("4.2.2.4", "Level3 2"),
    ("77.88.8.8", "Yandex"),
    ("84.200.69.80", "DNS.WATCH"),
];

#[derive(Debug, Clone)]
pub struct ResolverScanResult {
    pub endpoint: String, // e.g. "1.1.1.1:53"
    pub label: String,
    pub ms: Option<u32>,
    pub txt_ok: bool,
    pub hijacked: bool,
}

fn make_query_type(domain: &str, qtype: u16) -> Vec<u8> {
    let transaction = uuid::Uuid::new_v4();
    let mut request = transaction.as_bytes()[..2].to_vec();
    request.extend_from_slice(b"\x01\x20\0\x01\0\0\0\0\0\0");
    for label in domain.split('.') {
        request.push(label.len() as u8);
        request.extend_from_slice(label.as_bytes());
    }
    request.push(0);
    request.extend_from_slice(&qtype.to_be_bytes());
    request.extend_from_slice(&1u16.to_be_bytes()); // IN
    request
}

fn is_censorship_hijack_ipv4(ip: &[u8]) -> bool {
    if ip.len() != 4 {
        return false;
    }
    // Known Iranian DPI sinkhole IPs (10.10.34.34–36) or loopback/unspecified for public domains
    (ip[0] == 10 && ip[1] == 10 && ip[2] == 34 && (34..=36).contains(&ip[3]))
        || ip[0] == 0
        || ip[0] == 127
}

fn extract_a_records(reply: &[u8], request: &[u8]) -> Option<(u8, Vec<[u8; 4]>)> {
    let question = request.get(12..)?;
    let flags = *reply.get(2)?;
    if reply.get(..2)? != request.get(..2)? || flags & 0x80 == 0 {
        return None;
    }
    let rcode = *reply.get(3)? & 0x0f;
    let answer_count = u16::from_be_bytes([*reply.get(6)?, *reply.get(7)?]);
    let mut at = 12 + question.len();
    let mut ips = Vec::new();
    for _ in 0..answer_count {
        loop {
            let length = *reply.get(at)? as usize;
            at += 1;
            if length == 0 {
                break;
            }
            if length & 0xc0 == 0xc0 {
                at += 1;
                break;
            }
            if length > 63 {
                return None;
            }
            at += length;
        }
        let header = reply.get(at..at + 10)?;
        at += 10;
        let rdlen = u16::from_be_bytes([header[8], header[9]]) as usize;
        let rdata = reply.get(at..at + rdlen)?;
        if header[..4] == [0, 1, 0, 1] && rdlen == 4 {
            ips.push([rdata[0], rdata[1], rdata[2], rdata[3]]);
        }
        at += rdlen;
    }
    Some((rcode, ips))
}

fn parse_endpoint(raw: &str) -> Option<(std::net::SocketAddr, String)> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    if let Ok(sa) = s.parse::<std::net::SocketAddr>() {
        return Some((sa, sa.to_string()));
    }
    if let Ok(ip) = s.parse::<IpAddr>() {
        let sa = std::net::SocketAddr::new(ip, 53);
        return Some((sa, sa.to_string()));
    }
    None
}

async fn probe_tunnel_resolver(
    endpoint: std::net::SocketAddr,
    ep_str: String,
    label: String,
) -> ResolverScanResult {
    // 1) UDP A query for example.com (checks reachability + anti-hijack)
    let req_a = make_query_type("example.com", 1);
    let started = Instant::now();
    let reply_a = tokio::time::timeout(Duration::from_millis(650), query_udp(endpoint, &req_a))
        .await
        .ok()
        .flatten();

    let Some(bytes_a) = reply_a else {
        return ResolverScanResult {
            endpoint: ep_str,
            label,
            ms: None,
            txt_ok: false,
            hijacked: false,
        };
    };
    let ms = started.elapsed().as_millis().max(1) as u32;
    let Some((rcode, ips)) = extract_a_records(&bytes_a, &req_a) else {
        return ResolverScanResult {
            endpoint: ep_str,
            label,
            ms: None,
            txt_ok: false,
            hijacked: false,
        };
    };
    if rcode != 0 || ips.is_empty() {
        return ResolverScanResult {
            endpoint: ep_str,
            label,
            ms: None,
            txt_ok: false,
            hijacked: false,
        };
    }
    if ips.iter().any(|ip| is_censorship_hijack_ipv4(ip)) {
        return ResolverScanResult {
            endpoint: ep_str,
            label,
            ms: Some(ms),
            txt_ok: false,
            hijacked: true,
        };
    }

    // 2) NXDOMAIN anti-hijack check: query a random nonexistent subdomain.
    // Resolvers that answer with an IP instead of NXDOMAIN (rcode=3) are hijacking queries.
    let rand_tag = &uuid::Uuid::new_v4().simple().to_string()[..8];
    let nx_domain = format!("bt-{rand_tag}.invalid");
    let req_nx = make_query_type(&nx_domain, 1);
    let nx_hijacked = tokio::time::timeout(Duration::from_millis(650), query_udp(endpoint, &req_nx))
        .await
        .ok()
        .flatten()
        .and_then(|reply| extract_a_records(&reply, &req_nx))
        .is_some_and(|(rc, nx_ips)| rc == 0 && !nx_ips.is_empty());

    if nx_hijacked {
        return ResolverScanResult {
            endpoint: ep_str,
            label,
            ms: Some(ms),
            txt_ok: false,
            hijacked: true,
        };
    }

    // 3) UDP TXT query for cloudflare.com (verifies TXT forwarding required by DNSTT/VayDNS/MasterDNS/NoizDNS)
    let req_txt = make_query_type("cloudflare.com", 16);
    let txt_ok = tokio::time::timeout(Duration::from_millis(900), query_udp(endpoint, &req_txt))
        .await
        .ok()
        .flatten()
        .and_then(|reply| {
            let rcode = *reply.get(3)? & 0x0f;
            let ans = u16::from_be_bytes([*reply.get(6)?, *reply.get(7)?]);
            Some(rcode == 0 && ans > 0)
        })
        .unwrap_or(false);

    ResolverScanResult {
        endpoint: ep_str,
        label,
        ms: Some(ms),
        txt_ok,
        hijacked: false,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ResolverScanSource {
    #[default]
    Curated,
    CustomOnly,
    Bulk,
}

/// Concurrently scans selected UDP-53 resolvers (Curated / CustomOnly / Bulk),
/// detects DNS hijacking (NXDOMAIN test), verifies TXT forwarding, and returns results fastest-first.
pub async fn scan_tunnel_resolvers(
    custom_raw: String,
    source: ResolverScanSource,
) -> Vec<ResolverScanResult> {
    use std::collections::HashSet;
    use std::sync::Arc;

    let mut seen = HashSet::new();
    let mut targets: Vec<(std::net::SocketAddr, String, String)> = Vec::new();

    for token in custom_raw.split(|c: char| c == ',' || c == ';' || c.is_whitespace()) {
        if let Some((sa, ep)) = parse_endpoint(token) {
            if seen.insert(ep.clone()) {
                targets.push((sa, ep, "دلخواه".into()));
            }
        }
    }
    if source != ResolverScanSource::CustomOnly {
        for &(ip, label) in TUNNEL_RESOLVER_CANDIDATES {
            if let Some((sa, ep)) = parse_endpoint(ip) {
                if seen.insert(ep.clone()) {
                    targets.push((sa, ep, label.to_owned()));
                }
            }
        }
    }
    if source == ResolverScanSource::Bulk {
        for line in BULK_DNS_RESOLVERS.lines() {
            if let Some((sa, ep)) = parse_endpoint(line) {
                if seen.insert(ep.clone()) {
                    targets.push((sa, ep, "DNS Resolver".into()));
                }
            }
        }
    }

    let sem = Arc::new(tokio::sync::Semaphore::new(128));
    let mut handles = Vec::with_capacity(targets.len());
    for (sa, ep, label) in targets {
        let sem = sem.clone();
        handles.push(tokio::spawn(async move {
            let _permit = sem.acquire_owned().await;
            probe_tunnel_resolver(sa, ep, label).await
        }));
    }

    let mut out = Vec::with_capacity(handles.len());
    for h in handles {
        if let Ok(res) = h.await {
            out.push(res);
        }
    }

    out.sort_by_key(|r| {
        let rank = if r.hijacked {
            3u8
        } else if r.ms.is_some() && r.txt_ok {
            0u8
        } else if r.ms.is_some() {
            1u8
        } else {
            2u8
        };
        (rank, r.ms.unwrap_or(u32::MAX))
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn truncated_udp_replies_retry_over_tcp() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let socket = tokio::net::UdpSocket::bind(addr).await.unwrap();

        let server = tokio::spawn(async move {
            let mut request = [0; 32];
            let (_, peer) = socket.recv_from(&mut request).await.unwrap();
            socket.send_to(&[1, 2, 0x82], peer).await.unwrap();
            let (mut stream, _) = listener.accept().await.unwrap();
            let length = stream.read_u16().await.unwrap() as usize;
            stream.read_exact(&mut request[..length]).await.unwrap();
            assert_eq!(&request[..length], &[1, 2, 3, 4]);
            stream.write_u16(4).await.unwrap();
            stream.write_all(&[1, 2, 0x80, 0]).await.unwrap();
        });

        let reply = tokio::time::timeout(Duration::from_secs(2), query_udp(addr, &[1, 2, 3, 4]))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(reply, [1, 2, 0x80, 0]);
        server.await.unwrap();
    }
}
