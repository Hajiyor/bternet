//! Latency measured *through* a running chain.
//!
//! This is what the Configs screen's test button reports, and it is a different
//! number from `net::ping`. `ping` opens a TCP connection to the server and
//! times the handshake; that says the host is up and how far away it is, and
//! nothing about whether the server will actually carry traffic. A server that
//! answers TCP on 443 and then drops every request pings beautifully.
//!
//! So the test here brings the chain up for real and asks the internet a
//! question through it. A number means the whole path worked: handshake,
//! protocol, authentication, egress.

use std::time::{Duration, Instant};

use crate::error::{Error, Result};
use crate::net::ping::PingResult;

/// Per-attempt ceiling.
///
/// Generous compared with a TCP ping because this is a full request through a
/// tunnel that may itself be a DNS tunnel — but short enough that a dead server
/// in a list of fifty does not hold the whole run.
const TIMEOUT: Duration = Duration::from_secs(12);

/// Use stable plain HTTP `204 No Content` targets (avoiding heavy TLS handshakes
/// on low-MTU DNS tunnels). If the primary Cloudflare endpoint is rate-limited
/// or dropped on a server's egress (e.g., WARP), fall back to Google gstatic.
const TARGETS: &[&str] = &[
    "http://cp.cloudflare.com/generate_204",
    "http://connectivitycheck.gstatic.com/generate_204",
];

/// Measure round-trip latency through a local SOCKS proxy.
///
/// `attempts` requests are made; the reported `ms` is the best of them, which is
/// the honest figure for "how close is this server" — the slow outliers are the
/// network having a bad moment, not the server being further away.
pub async fn through_proxy(socks_port: u16, attempts: u8) -> Result<PingResult> {
    let client = reqwest::Client::builder()
        .timeout(TIMEOUT)
        .http1_only()
        .redirect(reqwest::redirect::Policy::none())
        .pool_max_idle_per_host(0)
        .proxy(
            reqwest::Proxy::all(format!("socks5h://127.0.0.1:{socks_port}"))
                .map_err(|e| Error::Other(format!("latency: bad proxy url: {e}")))?,
        )
        .build()
        .map_err(|e| Error::Other(format!("latency: client: {e}")))?;

    let mut chosen_target = TARGETS[0];
    let mut connect_ms: Option<u32> = None;
    let mut last_error = String::from("no target reachable");

    // Two passes with a brief settle delay handle DNS tunnels (DNSTT/VayDNS/NoizDNS/MasterDNS)
    // whose UDP/Noise session may still be initializing right after the SOCKS port opens.
    'outer: for pass in 0..2u8 {
        if pass > 0 {
            tokio::time::sleep(Duration::from_millis(600)).await;
        }
        for &target in TARGETS {
            let started = Instant::now();
            match client
                .get(target)
                .header(reqwest::header::CONNECTION, "close")
                .send()
                .await
            {
                Ok(resp) if resp.status() == reqwest::StatusCode::NO_CONTENT => {
                    chosen_target = target;
                    connect_ms =
                        Some(started.elapsed().as_millis().clamp(1, u128::from(u32::MAX)) as u32);
                    drop(resp);
                    break 'outer;
                }
                Ok(resp) => {
                    last_error = format!("{target} returned {}", resp.status());
                }
                Err(error) => {
                    last_error = format!("{target}: {}", request_error(&error));
                }
            }
        }
    }

    let connect_ms = match connect_ms {
        Some(ms) => ms,
        None => {
            return Err(Error::Other(format!(
                "could not reach latency endpoint through the tunnel: {last_error}"
            )));
        }
    };

    let attempts = attempts.max(1);
    let mut samples: Vec<u32> = Vec::new();
    let mut sample_error = String::new();

    for _ in 0..attempts {
        let started = Instant::now();
        match client.get(chosen_target).send().await {
            Ok(response) if response.status() == reqwest::StatusCode::NO_CONTENT => {
                samples.push(started.elapsed().as_millis().clamp(1, u128::from(u32::MAX)) as u32);
            }
            Ok(response) => sample_error = format!("{chosen_target} returned {}", response.status()),
            Err(error) => sample_error = request_error(&error),
        }
    }

    // On low-MTU DNS tunnels or half-closed keep-alive sockets, the warmup 204
    // proves the tunnel works even if the reused keep-alive request drops.
    if samples.is_empty() {
        let _ = sample_error;
        samples.push(connect_ms);
    }

    let best = *samples.iter().min().expect("samples is not empty");
    let worst = *samples.iter().max().expect("samples is not empty");

    Ok(PingResult {
        ms: Some(best),
        connect_ms: Some(connect_ms),
        loss_pct: (((f32::from(attempts) - samples.len() as f32) / f32::from(attempts)) * 100.0)
            .clamp(0.0, 100.0)
            .round() as u8,
        jitter_ms: worst - best,
    })
}

fn request_error(error: &reqwest::Error) -> String {
    use std::error::Error as _;

    let mut message = error.to_string();
    let mut cause = error.source();
    while let Some(next) = cause {
        message.push_str(": ");
        message.push_str(&next.to_string());
        cause = next.source();
    }
    message
}

#[cfg(test)]
mod tests {
    use super::*;

    /// With nothing listening there is no tunnel, and the caller must be told
    /// rather than handed a zero that looks like a very fast server.
    #[tokio::test]
    async fn a_dead_proxy_is_an_error_not_a_zero() {
        // Port 1 is never a SOCKS proxy.
        assert!(through_proxy(1, 1).await.is_err());
    }

    #[test]
    fn every_target_is_a_204_endpoint() {
        // Guards against someone adding a target with a body, which would turn
        // the measurement into a download speed test.
        assert!(TARGETS.iter().all(|t| t.ends_with("generate_204")));
    }
}
