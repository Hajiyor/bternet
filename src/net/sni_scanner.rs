//! Cloudflare / Fake SNI Scanner for SNI-Spoofing profiles.
//!
//! Resolves candidate hostnames, detects whether they are fronted by official
//! Cloudflare IPv4 ranges, performs real TCP + TLS handshakes (and optional HTTP
//! probe) from the user's own line, and ranks working targets fastest-first.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::{Duration, Instant};

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

#[derive(Debug, Clone)]
pub struct SniScanResult {
    pub hostname: String,
    pub ip: String,
    pub is_cloudflare: bool,
    pub ms: Option<u32>,
    pub http_status: Option<u16>,
    pub ok: bool,
}

/// Official Cloudflare IPv4 CIDR ranges (https://www.cloudflare.com/ips-v4).
const CLOUDFLARE_CIDRS: &[(Ipv4Addr, u8)] = &[
    (Ipv4Addr::new(173, 245, 48, 0), 20),
    (Ipv4Addr::new(103, 21, 244, 0), 22),
    (Ipv4Addr::new(103, 22, 200, 0), 22),
    (Ipv4Addr::new(103, 31, 4, 0), 22),
    (Ipv4Addr::new(141, 101, 64, 0), 18),
    (Ipv4Addr::new(108, 162, 192, 0), 18),
    (Ipv4Addr::new(190, 93, 240, 0), 20),
    (Ipv4Addr::new(188, 114, 96, 0), 20),
    (Ipv4Addr::new(197, 234, 240, 0), 22),
    (Ipv4Addr::new(198, 41, 128, 0), 17),
    (Ipv4Addr::new(162, 158, 0, 0), 15),
    (Ipv4Addr::new(104, 16, 0, 0), 13),
    (Ipv4Addr::new(104, 24, 0, 0), 14),
    (Ipv4Addr::new(172, 64, 0, 0), 13),
    (Ipv4Addr::new(131, 0, 72, 0), 22),
];

pub fn is_cloudflare_ipv4(ip: Ipv4Addr) -> bool {
    let raw = u32::from(ip);
    CLOUDFLARE_CIDRS.iter().any(|&(net, prefix)| {
        let mask = if prefix == 0 {
            0
        } else {
            !0u32 << (32 - prefix)
        };
        (raw & mask) == (u32::from(net) & mask)
    })
}

/// Curated built-in Cloudflare-fronted SNI candidates for fast scanning.
pub const BUILTIN_CF_DOMAINS: &[&str] = &[
    "www.hcaptcha.com",
    "www.cloudflare.com",
    "cdnjs.cloudflare.com",
    "workers.cloudflare.com",
    "dash.cloudflare.com",
    "discord.com",
    "cdn.jsdelivr.net",
    "unpkg.com",
    "www.udemy.com",
    "www.canva.com",
    "www.shopify.com",
    "www.notion.so",
    "www.figma.com",
    "www.gitlab.com",
    "www.digitalocean.com",
    "www.coinbase.com",
    "www.okx.com",
    "www.kraken.com",
    "www.coursera.org",
    "www.khanacademy.org",
    "www.medium.com",
    "www.substack.com",
    "www.patreon.com",
    "www.producthunt.com",
    "www.crunchbase.com",
    "www.trustpilot.com",
    "www.glassdoor.com",
    "www.indeed.com",
    "www.goodreads.com",
    "www.letterboxd.com",
    "www.rottentomatoes.com",
    "www.ign.com",
    "www.nexusmods.com",
    "www.curseforge.com",
    "modrinth.com",
    "www.speedtest.net",
    "uptimerobot.com",
    "www.zendesk.com",
    "www.intercom.com",
    "www.freshdesk.com",
    "www.hubspot.com",
    "www.mailchimp.com",
    "www.twilio.com",
    "www.plaid.com",
    "wise.com",
    "www.revolut.com",
    "linear.app",
    "vercel.com",
    "www.netlify.com",
    "supabase.com",
    "neon.tech",
    "render.com",
    "fly.io",
    "railway.app",
    "www.algolia.com",
    "sentry.io",
    "grafana.com",
    "www.mongodb.com",
    "redis.io",
    "www.npmjs.com",
    "crates.io",
    "www.kaggle.com",
    "huggingface.co",
    "replicate.com",
    "www.perplexity.ai",
    "www.anthropic.com",
    "www.cursor.com",
    "replit.com",
    "codesandbox.io",
    "stackblitz.com",
    "codepen.io",
    "leetcode.com",
    "codeforces.com",
    "www.geeksforgeeks.org",
    "www.w3schools.com",
    "www.freecodecamp.org",
    "www.codecademy.com",
    "www.pluralsight.com",
    "www.skillshare.com",
    "dribbble.com",
    "www.awwwards.com",
    "unsplash.com",
    "www.pexels.com",
    "pixabay.com",
    "www.freepik.com",
    "www.flaticon.com",
    "fontawesome.com",
    "iconify.design",
    "www.bitwarden.com",
    "1password.com",
    "www.namecheap.com",
    "www.porkbun.com",
    "www.gandi.net",
    "www.ovhcloud.com",
    "www.hetzner.com",
    "www.vultr.com",
    "www.linode.com",
    "www.backblaze.com",
    "www.bunny.net",
    "www.fastly.com",
    "www.gcore.com",
    "www.gitbook.com",
    "www.miro.com",
    "www.loom.com",
    "www.calendly.com",
    "www.typeform.com",
    "www.airtable.com",
    "www.clickup.com",
    "www.asana.com",
    "www.monday.com",
    "www.trello.com",
    "www.zapier.com",
    "www.make.com",
    "n8n.io",
    "www.postman.com",
    "www.insomnia.rest",
    "www.jetbrains.com",
    "www.rust-lang.org",
    "www.python.org",
    "nodejs.org",
    "go.dev",
    "www.typescriptlang.org",
    "tailwindcss.com",
    "react.dev",
    "vuejs.org",
    "svelte.dev",
    "nextjs.org",
    "astro.build",
    "vitejs.dev",
];

async fn resolve_ipv4(host: &str) -> Option<Ipv4Addr> {
    if let Ok(ip) = host.parse::<Ipv4Addr>() {
        return Some(ip);
    }
    // Try OS lookup first (fast)
    if let Ok(Ok(addrs)) =
        tokio::time::timeout(Duration::from_millis(1200), tokio::net::lookup_host((host, 443))).await
    {
        for sa in addrs {
            if let IpAddr::V4(v4) = sa.ip() {
                if !v4.is_private() && !v4.is_loopback() && v4.octets()[0] != 10 {
                    return Some(v4);
                }
            }
        }
    }
    // Fallback: direct UDP A query to 1.1.1.1:53 (works even if OS DNS is 127.0.0.1!)
    crate::net::dns_probe::resolve_a_via(host, SocketAddr::from(([1, 1, 1, 1], 53)), 1500).await
}

/// Probe a single hostname: resolve IPv4, check Cloudflare CIDR, perform raw TCP + TLS ClientHello
/// with that SNI (detects SNI-based DPI drops/resets), and optionally verify HTTP/80 response.
async fn probe_sni_host(hostname: String, verify_http: bool) -> SniScanResult {
    let Some(ip) = resolve_ipv4(&hostname).await else {
        return SniScanResult {
            hostname,
            ip: String::new(),
            is_cloudflare: false,
            ms: None,
            http_status: None,
            ok: false,
        };
    };
    let is_cf = is_cloudflare_ipv4(ip);

    // Real TCP + TLS ClientHello probe carrying `hostname` as SNI
    let started = Instant::now();
    let stream = match tokio::time::timeout(
        Duration::from_millis(2500),
        TcpStream::connect(SocketAddr::new(IpAddr::V4(ip), 443)),
    )
    .await
    {
        Ok(Ok(s)) => s,
        _ => {
            return SniScanResult {
                hostname,
                ip: ip.to_string(),
                is_cloudflare: is_cf,
                ms: None,
                http_status: None,
                ok: false,
            };
        }
    };

    let mut stream = stream;
    let hello = crate::engine::sni_spoof::build_fake_client_hello(&hostname);
    let tls_ok = match tokio::time::timeout(Duration::from_millis(2500), async {
        stream.write_all(&hello).await?;
        let mut resp = [0u8; 5];
        stream.read_exact(&mut resp).await?;
        // 0x16 = TLS Handshake (ServerHello), 0x03 = TLS record major version
        Ok::<bool, std::io::Error>(resp[0] == 0x16 && resp[1] == 0x03)
    })
    .await
    {
        Ok(Ok(true)) => true,
        _ => false,
    };

    let ms = if tls_ok {
        Some(started.elapsed().as_millis().max(1) as u32)
    } else {
        None
    };

    let mut http_status = None;
    if tls_ok && verify_http {
        if let Ok(Ok(mut s80)) = tokio::time::timeout(
            Duration::from_millis(2200),
            TcpStream::connect(SocketAddr::new(IpAddr::V4(ip), 80)),
        )
        .await
        {
            let req = format!(
                "HEAD / HTTP/1.1\r\nHost: {hostname}\r\nUser-Agent: curl/8.0\r\nConnection: close\r\n\r\n"
            );
            let mut buf = [0u8; 64];
            if let Ok(Ok(n)) = tokio::time::timeout(Duration::from_millis(2200), async {
                s80.write_all(req.as_bytes()).await?;
                s80.read(&mut buf).await
            })
            .await
            {
                if n >= 12 {
                    let line = String::from_utf8_lossy(&buf[..n]);
                    if let Some(code_str) = line.split_whitespace().nth(1) {
                        http_status = code_str.parse::<u16>().ok();
                    }
                }
            }
        }
    }

    let ok = tls_ok && (!verify_http || http_status.is_some());
    SniScanResult {
        hostname,
        ip: ip.to_string(),
        is_cloudflare: is_cf,
        ms,
        http_status,
        ok,
    }
}

/// Concurrently scan custom + optional built-in Cloudflare SNI targets.
pub async fn scan_sni_targets(
    custom_raw: String,
    include_builtin_cf: bool,
    verify_http: bool,
) -> Vec<SniScanResult> {
    use std::collections::HashSet;

    let mut seen = HashSet::new();
    let mut hosts = Vec::new();

    for line in custom_raw.lines() {
        let h = line
            .trim()
            .trim_start_matches("https://")
            .trim_start_matches("http://")
            .split('/')
            .next()
            .unwrap_or("")
            .split(':')
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        if !h.is_empty() && h.contains('.') && seen.insert(h.clone()) {
            hosts.push(h);
        }
    }

    if include_builtin_cf || hosts.is_empty() {
        for &d in BUILTIN_CF_DOMAINS {
            if seen.insert(d.to_string()) {
                hosts.push(d.to_string());
            }
        }
    }

    let sem = Arc::new(tokio::sync::Semaphore::new(28));
    let mut handles = Vec::with_capacity(hosts.len());
    for h in hosts {
        let sem = sem.clone();
        handles.push(tokio::spawn(async move {
            let _permit = sem.acquire_owned().await;
            probe_sni_host(h, verify_http).await
        }));
    }

    let mut out = Vec::with_capacity(handles.len());
    for h in handles {
        if let Ok(r) = h.await {
            out.push(r);
        }
    }

    // Sort: working Cloudflare first (fastest), then working non-CF (fastest), then failed.
    out.sort_by_key(|r| {
        let rank = if r.ok && r.is_cloudflare {
            0u8
        } else if r.ok {
            1u8
        } else if r.is_cloudflare {
            2u8
        } else {
            3u8
        };
        (rank, r.ms.unwrap_or(u32::MAX))
    });
    out
}
