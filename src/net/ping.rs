//! Latency probing — the one piece of real networking in this pass.
//!
//! The design pings in three places: the Home screen's active-server card, the
//! "test all" buttons on config groups, and the DNS resolver list. All three
//! want the same thing — a number in milliseconds, or a dash.
//!
//! ICMP is not used. It needs a raw socket (so, elevation) and is filtered on
//! exactly the networks this app exists for, which would make every server look
//! dead. A TCP connect to the port the config actually uses measures the path
//! that actually matters.

use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tokio::net::TcpStream;

/// Per-attempt ceiling. Above this a server is unusable anyway, and the UI has
/// to stay responsive while testing a list.
const TIMEOUT: Duration = Duration::from_millis(3000);

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PingResult {
    /// Best round trip in milliseconds, or `None` if every attempt failed.
    pub ms: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub connect_ms: Option<u32>,
    /// Percentage of attempts that failed, 0–100.
    pub loss_pct: u8,
    /// Spread between fastest and slowest successful attempt, in milliseconds.
    pub jitter_ms: u32,
}

impl PingResult {
    pub fn failed() -> Self {
        PingResult {
            ms: None,
            connect_ms: None,
            loss_pct: 100,
            jitter_ms: 0,
        }
    }
}

/// Time a single TCP connect.
pub async fn tcp_once(host: &str, port: u16) -> Option<u32> {
    let started = Instant::now();
    match tokio::time::timeout(TIMEOUT, TcpStream::connect((host, port))).await {
        Ok(Ok(_stream)) => Some(started.elapsed().as_millis() as u32),
        // Connection refused or DNS failure — both mean "not reachable here".
        Ok(Err(_)) => None,
        Err(_) => None,
    }
}

/// Probe several times and summarise.
///
/// Several attempts, because a single connect on a congested link is noise. The
/// design's DNS test strip shows response time *and* packet loss, which needs
/// more than one sample to mean anything.
pub async fn tcp(host: &str, port: u16, attempts: u8) -> PingResult {
    let attempts = attempts.max(1);
    let mut samples: Vec<u32> = Vec::with_capacity(attempts as usize);
    let mut failures = 0u32;

    for _ in 0..attempts {
        match tcp_once(host, port).await {
            Some(ms) => samples.push(ms),
            None => failures += 1,
        }
    }

    if samples.is_empty() {
        return PingResult::failed();
    }

    let min = *samples.iter().min().unwrap_or(&0);
    let max = *samples.iter().max().unwrap_or(&0);

    PingResult {
        ms: Some(min),
        connect_ms: None,
        loss_pct: ((failures * 100) / attempts as u32) as u8,
        jitter_ms: max - min,
    }
}

/// Probe through the active connection.
///
/// The Home screen's ping is meaningless measured directly — it must go through
/// the tunnel, or it reports the latency to the proxy rather than the latency
/// the user experiences.
///
/// TODO: implement a SOCKS5 CONNECT handshake against `socks_port` and time the
/// round trip to `target`. The handshake is short enough to hand-roll (greeting,
/// method selection, CONNECT, reply) and avoids pulling in a SOCKS client crate
/// for one call. Until then, callers get a direct measurement, which is honest
/// but not what the design's "measured through the active connection" label
/// promises — so the UI should not claim otherwise while this is unimplemented.
pub async fn through_socks(socks_port: u16, target_host: &str, target_port: u16) -> PingResult {
    let _ = (socks_port, target_host, target_port);
    PingResult::failed()
}

/// The design's connectivity check URL, from `state.pingUrl`.
pub const DEFAULT_PING_TARGET: (&str, u16) = ("www.google.com", 80);

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn an_unroutable_address_reports_full_loss() {
        // TEST-NET-1 (RFC 5737) — reserved for documentation, never routed.
        let r = tcp("192.0.2.1", 80, 1).await;
        assert_eq!(r.ms, None);
        assert_eq!(r.loss_pct, 100);
    }

    #[tokio::test]
    async fn a_local_listener_is_reachable() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            let _ = listener.accept().await;
        });

        let r = tcp("127.0.0.1", port, 1).await;
        assert!(r.ms.is_some());
        assert_eq!(r.loss_pct, 0);
    }

    #[test]
    fn a_failed_result_is_unambiguous() {
        let r = PingResult::failed();
        assert!(r.ms.is_none());
        assert_eq!(r.loss_pct, 100);
    }
}
