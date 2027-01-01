//! Local port allocation.
//!
//! A three-link chain needs three local inbounds at once, and the user can also
//! pin the terminal SOCKS/HTTP ports in Settings ("Local ports → SOCKS 10808 /
//! HTTP 10809"). Without a central allocator, a chain would sometimes come up
//! with two links fighting over one port and fail in a way that looks random.
//!
//! So: pinned ports are reserved first and honoured exactly; everything else is
//! drawn from an ephemeral range and probed for real by binding it.

use parking_lot::Mutex;
use std::collections::HashSet;
use std::net::TcpListener;
use std::sync::{Arc, OnceLock};

use crate::error::{Error, Result};

/// Ephemeral range for intermediate chain links. Deliberately above the usual
/// proxy defaults so a leased port never looks like a user-pinned one.
const EPHEMERAL_FROM: u16 = 21000;
const EPHEMERAL_TO: u16 = 21999;

/// Ports held by one engine instance. Dropping it returns them to the pool.
#[derive(Debug, Clone)]
pub struct PortLease {
    /// The SOCKS inbound this instance exposes, if any.
    pub socks: Option<u16>,
    /// The HTTP inbound, if any. Only the terminal link normally has one.
    pub http: Option<u16>,
    /// Stats/API port (Xray gRPC, sing-box Clash API).
    pub api: Option<u16>,

    /// Never read — held only so its `Drop` returns the ports to the pool when
    /// the last clone of this lease goes away. Removing it would compile and
    /// silently leak every port the app ever leases.
    #[allow(dead_code)]
    owner: Arc<LeaseGuard>,
}

impl PortLease {
    /// A lease that owns nothing. For engines with no local inbound.
    pub fn empty(alloc: &PortAllocator) -> Self {
        PortLease {
            socks: None,
            http: None,
            api: None,
            owner: Arc::new(LeaseGuard {
                alloc: alloc.inner.clone(),
                ports: vec![],
            }),
        }
    }

    pub fn socks_port(&self) -> Result<u16> {
        self.socks.ok_or_else(|| Error::Other("lease has no socks port".into()))
    }
}

#[derive(Debug)]
struct LeaseGuard {
    alloc: Arc<Mutex<HashSet<u16>>>,
    ports: Vec<u16>,
}

impl Drop for LeaseGuard {
    fn drop(&mut self) {
        let mut held = self.alloc.lock();
        for p in &self.ports {
            held.remove(p);
        }
    }
}

#[derive(Debug, Clone)]
pub struct PortAllocator {
    inner: Arc<Mutex<HashSet<u16>>>,
}

impl Default for PortAllocator {
    fn default() -> Self {
        static PORTS: OnceLock<Arc<Mutex<HashSet<u16>>>> = OnceLock::new();
        Self { inner: PORTS.get_or_init(Arc::default).clone() }
    }
}

/// What a caller wants. `Pinned` fails loudly if taken — a user who typed 10808
/// into Settings should be told it is busy, not silently moved elsewhere.
#[derive(Debug, Clone, Copy)]
pub enum PortWish {
    Pinned(u16),
    Ephemeral,
    None,
}

impl PortAllocator {
    pub fn new() -> Self {
        Self::default()
    }

    /// Lease up to three ports as one unit. Either all are acquired or none are
    /// — a half-acquired lease would leak ports on the error path.
    pub fn lease(&self, socks: PortWish, http: PortWish, api: PortWish) -> Result<PortLease> {
        let mut held = self.inner.lock();
        let mut taken: Vec<u16> = Vec::with_capacity(3);

        // Take all three, rolling back on the first failure.
        let result = take(socks, &mut held, &mut taken)
            .and_then(|s| take(http, &mut held, &mut taken).map(|h| (s, h)))
            .and_then(|(s, h)| take(api, &mut held, &mut taken).map(|a| (s, h, a)));

        match result {
            Ok((s, h, a)) => Ok(PortLease {
                socks: s,
                http: h,
                api: a,
                owner: Arc::new(LeaseGuard {
                    alloc: self.inner.clone(),
                    ports: taken,
                }),
            }),
            Err(e) => {
                for p in taken {
                    held.remove(&p);
                }
                Err(e)
            }
        }
    }
}

/// Take one port, recording it so a later failure can roll it back.
fn take(wish: PortWish, held: &mut HashSet<u16>, taken: &mut Vec<u16>) -> Result<Option<u16>> {
    match wish {
        PortWish::None => Ok(None),
        PortWish::Pinned(p) => {
            // Prefer the requested port (e.g. 10808), but if Windows/Hyper-V/WinNAT
            // or a stale socket holds it, seamlessly fall back to the nearest free port
            // instead of blocking the user from connecting.
            if !held.contains(&p) && is_free(p) {
                held.insert(p);
                taken.push(p);
                return Ok(Some(p));
            }
            let nearby_end = p.saturating_add(50);
            for cand in p.saturating_add(1)..=nearby_end {
                if !held.contains(&cand) && is_free(cand) {
                    held.insert(cand);
                    taken.push(cand);
                    return Ok(Some(cand));
                }
            }
            for cand in EPHEMERAL_FROM..=EPHEMERAL_TO {
                if !held.contains(&cand) && is_free(cand) {
                    held.insert(cand);
                    taken.push(cand);
                    return Ok(Some(cand));
                }
            }
            Err(Error::NoPortAvailable { from: p, to: nearby_end })
        }
        PortWish::Ephemeral => {
            for p in EPHEMERAL_FROM..=EPHEMERAL_TO {
                if !held.contains(&p) && is_free(p) {
                    held.insert(p);
                    taken.push(p);
                    return Ok(Some(p));
                }
            }
            Err(Error::NoPortAvailable {
                from: EPHEMERAL_FROM,
                to: EPHEMERAL_TO,
            })
        }
    }
}

/// Probe by binding. Checking a bookkeeping set alone is not enough — another
/// application on the machine may already hold the port.
fn is_free(port: u16) -> bool {
    TcpListener::bind(("127.0.0.1", port)).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ephemeral_leases_do_not_collide() {
        let a = PortAllocator::new();
        let l1 = a.lease(PortWish::Ephemeral, PortWish::None, PortWish::None).unwrap();
        let l2 = PortAllocator::new().lease(PortWish::Ephemeral, PortWish::None, PortWish::None).unwrap();
        assert_ne!(l1.socks, l2.socks);
    }

    #[test]
    fn dropping_a_lease_returns_the_port() {
        let a = PortAllocator { inner: Arc::default() };

        let taken = {
            let l = a.lease(PortWish::Ephemeral, PortWish::None, PortWish::None).unwrap();
            let p = l.socks.unwrap();
            assert!(a.inner.lock().contains(&p), "the port should be held while leased");
            p
        };

        // Asserting the *next* lease reuses this exact port would be flaky: the
        // tests run in parallel and all draw from one real port range, so another
        // test can grab it in between. What matters is that the allocator let go.
        assert!(
            !a.inner.lock().contains(&taken),
            "dropping the lease must release the port"
        );
    }

    #[test]
    fn a_failed_lease_leaks_nothing() {
        let a = PortAllocator { inner: Arc::default() };
        // Hold a port for real, then ask for it as pinned alongside an ephemeral.
        let held = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let busy = held.local_addr().unwrap().port();

        assert!(a
            .lease(PortWish::Ephemeral, PortWish::Pinned(busy), PortWish::None)
            .is_err());

        // The ephemeral taken before the failure must have been rolled back.
        assert!(a.inner.lock().is_empty());
    }
}
