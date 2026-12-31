//! The chain supervisor — one state machine for the whole connection.
//!
//! This is where "multi-core" stops being a diagram and becomes behaviour. Its
//! job:
//!
//! 1. **Validate** a chain before touching a process. Roles constrain where an
//!    engine may sit, and catching a bad arrangement here means the user sees
//!    "WireGuard must be the only link" instead of a half-started connection.
//! 2. **Bring links up in order**, threading each one's local SOCKS into the
//!    next one's [`UpstreamProxy`]. That threading *is* the chain.
//! 3. **Tear down in reverse**, always — including on a mid-chain failure, so a
//!    failed connect never strands a running core.
//! 4. **Report progress** as `Starting { link, of }` so the Home screen can show
//!    which link is coming up rather than an opaque spinner.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tokio::sync::{broadcast, Mutex};

use super::logbus::{LogBus, LogLevel};
use super::modifiers;
use super::ports::{PortAllocator, PortWish};
use super::registry::Registry;
use super::{
    EngineHandle, EngineId, EngineRole, EngineSpec, RunCtx, TrafficStats, UpstreamProxy,
};
use crate::error::{Error, Result};

// ---------------------------------------------------------------------------
// Chain description
// ---------------------------------------------------------------------------

/// One link: an engine, its parameters, and any modifiers riding on it.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkSpec {
    pub engine: EngineId,
    pub protocol: super::Protocol,
    pub params: serde_json::Value,
    #[serde(default)]
    pub modifiers: Vec<modifiers::ModifierSpec>,
}

/// A full connection: one or more links, first is closest to the network.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChainSpec {
    pub links: Vec<LinkSpec>,
    /// User-pinned SOCKS port for the last link (Settings → Local ports).
    #[serde(default)]
    pub socks_port: Option<u16>,
    /// User-pinned HTTP port for the last link.
    #[serde(default)]
    pub http_port: Option<u16>,
}

// ---------------------------------------------------------------------------
// State
// ---------------------------------------------------------------------------

/// What the UI renders. Mirrors `conn.status` in the design's state model, with
/// the extra detail a chain needs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ConnState {
    Idle,
    /// Validating and checking binaries.
    Preflight,
    /// Link `link` of `of` is coming up. 1-based, for display.
    Starting {
        link: usize,
        of: usize,
        engine: EngineId,
    },
    /// Every link is up.
    Running { engines: Vec<EngineId> },
    /// Running, but a link reported trouble. Kept distinct from `Running` so the
    /// UI can warn without claiming the connection dropped.
    Degraded { engine: EngineId, reason: String },
    Stopping,
    #[serde(rename_all = "camelCase")]
    Failed {
        /// 1-based index of the link that failed, if a specific one did.
        link: Option<usize>,
        code: String,
        message: String,
    },
}

impl ConnState {
    pub fn is_busy(&self) -> bool {
        matches!(
            self,
            ConnState::Preflight | ConnState::Starting { .. } | ConnState::Stopping
        )
    }

    pub fn is_up(&self) -> bool {
        matches!(self, ConnState::Running { .. } | ConnState::Degraded { .. })
    }
}

/// Where the system proxy should point once a chain is up: the last link's
/// local inbound.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChainEndpoints {
    pub socks: Option<UpstreamProxy>,
    pub http_port: Option<u16>,
    pub tun_active: bool,
    #[serde(default)]
    pub lan_addresses: Vec<String>,
}

// ---------------------------------------------------------------------------
// Supervisor
// ---------------------------------------------------------------------------

pub struct Supervisor {
    lifecycle: Mutex<()>,
    registry: Arc<Registry>,
    ports: PortAllocator,
    logs: LogBus,
    ctx_template: RunCtx,

    inner: Mutex<Inner>,
    state_tx: broadcast::Sender<ConnState>,

    /// Suppresses state broadcasts while a config test drives the chain.
    ///
    /// Testing fifty configs means fifty start/stop cycles. Without this the
    /// Home screen's connect button would strobe through `connecting` and
    /// `running` for each one, and the user — who is on the Configs screen
    /// watching a list fill in — would come back to a UI that looked possessed.
    /// Internal state still advances; only the announcement is withheld.
    quiet: std::sync::atomic::AtomicBool,
}

#[derive(Default)]
struct Inner {
    state: ConnStateCell,
    /// Live handles, in start order. Torn down in reverse.
    handles: Vec<EngineHandle>,
    tun: Option<EngineHandle>,
    http_bridge: Option<EngineHandle>,
    lan_share: Option<crate::net::lan::LanShare>,
    requested_http_port: Option<u16>,
    server_hosts: Vec<String>,
    endpoints: Option<ChainEndpoints>,
}

/// Newtype so `Inner` can derive Default with a sensible initial state.
struct ConnStateCell(ConnState);

impl Default for ConnStateCell {
    fn default() -> Self {
        ConnStateCell(ConnState::Idle)
    }
}

impl Supervisor {
    pub fn new(registry: Arc<Registry>, logs: LogBus, ctx_template: RunCtx) -> Self {
        let (state_tx, _) = broadcast::channel(64);
        Supervisor {
            lifecycle: Mutex::new(()),
            registry,
            ports: PortAllocator::new(),
            logs,
            ctx_template,
            inner: Mutex::new(Inner::default()),
            state_tx,
            quiet: std::sync::atomic::AtomicBool::new(false),
        }
    }

    /// Silence state broadcasts. See the `quiet` field.
    pub fn set_quiet(&self, quiet: bool) {
        self.quiet
            .store(quiet, std::sync::atomic::Ordering::Relaxed);
    }

    pub fn subscribe(&self) -> broadcast::Receiver<ConnState> {
        self.state_tx.subscribe()
    }

    pub async fn state(&self) -> ConnState {
        self.inner.lock().await.state.0.clone()
    }



    pub async fn detect_core_exit(&self) -> Option<EngineId> {
        let _operation = self.lifecycle.lock().await;
        let (index, engine) = {
            let inner = self.inner.lock().await;
            if !inner.state.0.is_up() { return None }
            inner.handles.iter().enumerate()
                .find(|(_, handle)| handle.pid.is_some() && !super::adapters::common::handle_running(handle))
                .map(|(index, handle)| (index, handle.engine))?
        };
        self.teardown().await;
        self.set_state(ConnState::Failed {
            link: Some(index + 1),
            code: "coreExited".into(),
            message: format!("{engine} exited unexpectedly"),
        }).await;
        Some(engine)
    }

    pub async fn endpoints(&self) -> Option<ChainEndpoints> {
        let inner = self.inner.lock().await;
        let mut endpoints = inner.endpoints.clone()?;
        endpoints.tun_active = endpoints.socks.is_none()
            || (inner.tun.as_ref().is_some_and(super::adapters::common::handle_running)
                && crate::sys::tun::routes_through_adapter());
        Some(endpoints)
    }

    pub(crate) async fn set_lan(&self, enabled: bool) -> Result<Vec<String>> {
        let _operation = self.lifecycle.lock().await;
        let mut inner = self.inner.lock().await;
        if !enabled {
            if let Some(share) = inner.lan_share.take() {
                share.stop().await;
            }
            if let Some(endpoints) = inner.endpoints.as_mut() {
                endpoints.lan_addresses.clear();
            }
            return Ok(Vec::new());
        }
        if let Some(share) = &inner.lan_share {
            return Ok(share.addresses.clone());
        }
        let Some(socks) = inner.endpoints.as_ref().and_then(|endpoints| endpoints.socks.as_ref())
            .filter(|socks| socks.kind == super::UpstreamKind::Socks5) else {
            return Ok(Vec::new());
        };
        let upstream = std::net::SocketAddrV4::new(std::net::Ipv4Addr::LOCALHOST, socks.port);
        let share = crate::net::lan::LanShare::start(upstream).await?;
        let addresses = share.addresses.clone();
        inner.lan_share = Some(share);
        if let Some(endpoints) = inner.endpoints.as_mut() {
            endpoints.lan_addresses.clone_from(&addresses);
        }
        Ok(addresses)
    }

    pub async fn ensure_http_proxy(&self) -> Result<ChainEndpoints> {
        let _operation = self.lifecycle.lock().await;
        let mut inner = self.inner.lock().await;
        let mut endpoints = inner.endpoints.clone().ok_or(Error::NotRunning)?;

        if let Some(bridge) = inner.http_bridge.as_ref() {
            if super::adapters::common::handle_running(bridge) {
                return Ok(endpoints);
            }
        } else if let Some(port) = endpoints.http_port {
            super::process::wait_for_port(EngineId::SingBox, port, 1500).await?;
            return Ok(endpoints);
        }
        if let Some(bridge) = inner.http_bridge.take() {
            super::adapters::common::stop_handle(&bridge, &self.ctx_template).await?;
        }

        let socks = endpoints.socks.as_ref().ok_or(Error::NotRunning)?;
        let lease = self.ports.lease(
            PortWish::None,
            inner.requested_http_port.map_or(PortWish::Ephemeral, PortWish::Pinned),
            PortWish::None,
        )?;
        let http = lease.http.expect("HTTP bridge port was leased");
        let bridge = super::adapters::singbox::start_http_bridge(
            socks, http, lease, self.ctx_template.clone(),
        ).await?;
        endpoints.http_port = Some(http);
        inner.http_bridge = Some(bridge);
        inner.endpoints = Some(endpoints.clone());
        Ok(endpoints)
    }

    pub async fn set_tun(&self, enabled: bool) -> Result<ChainEndpoints> {
        let _operation = self.lifecycle.lock().await;
        let mut inner = self.inner.lock().await;
        let mut endpoints = inner.endpoints.clone().ok_or(Error::NotRunning)?;
        if endpoints.socks.is_none() {
            if enabled { return Ok(endpoints); }
            return Err(Error::Other("Disconnect the current profile to turn off its system tunnel".into()));
        }
        if enabled && endpoints.tun_active
            && inner.tun.as_ref().is_some_and(super::adapters::common::handle_running)
            && crate::sys::tun::routes_through_adapter()
        {
            endpoints.tun_active = true;
            return Ok(endpoints);
        }
        if let Some(tun) = inner.tun.take() {
            super::adapters::common::stop_handle(&tun, &self.ctx_template).await?;
            crate::sys::tun::wait_for_route_release().await?;
        }
        endpoints.tun_active = false;
        inner.endpoints = Some(endpoints.clone());
        if enabled {
            self.start_tun(&mut inner, &mut endpoints).await?;
            inner.endpoints = Some(endpoints.clone());
        }
        Ok(endpoints)
    }

    async fn start_tun(&self, inner: &mut Inner, endpoints: &mut ChainEndpoints) -> Result<()> {
        let socks = endpoints.socks.as_ref().ok_or_else(|| Error::Other("this profile has no SOCKS endpoint for TUN".into()))?;
        let paths = inner.handles.iter().map(|handle| self.ctx_template.binaries.require(handle.engine)
            .and_then(|path| Ok(std::path::absolute(path)?))).collect::<Result<Vec<_>>>()?;
        inner.tun = Some(crate::sys::tun::start(&self.ctx_template, &self.ports, socks, paths, &inner.server_hosts).await?);
        endpoints.tun_active = true;
        Ok(())
    }

    async fn set_state(&self, state: ConnState) {
        self.inner.lock().await.state.0 = state.clone();

        if !self.quiet.load(std::sync::atomic::Ordering::Relaxed) {
            let _ = self.state_tx.send(state);
        }
    }

    // -----------------------------------------------------------------------
    // Validation
    // -----------------------------------------------------------------------

    /// Check a chain's shape before anything runs.
    ///
    /// Kept as a free-standing function so it is testable without a live
    /// supervisor, and so the UI can call it to grey out invalid combinations.
    pub fn validate(registry: &Registry, chain: &ChainSpec) -> Result<()> {
        if chain.links.is_empty() {
            return Err(Error::EmptyChain);
        }

        let last = chain.links.len() - 1;

        for (i, link) in chain.links.iter().enumerate() {
            let caps = registry
                .caps(link.engine)
                .ok_or_else(|| Error::Other(format!("{} is not registered", link.engine)))?;

            if !caps.protocols.contains(&link.protocol) {
                return Err(Error::UnsupportedProtocol {
                    engine: link.engine,
                    protocol: link.protocol,
                });
            }

            match caps.role {
                EngineRole::FullTunnel => {
                    // It owns the route; sharing a chain with anything is
                    // meaningless.
                    if chain.links.len() > 1 {
                        return Err(Error::FullTunnelNotAlone {
                            engine: link.engine,
                        });
                    }
                }
                EngineRole::Terminal => {
                    if i != last {
                        return Err(Error::TerminalNotLast {
                            engine: link.engine,
                            index: i,
                        });
                    }
                }
                EngineRole::PreStage => {
                    // A pre-stage exposes a SOCKS for someone else. Being last
                    // means nothing would use it.
                    if i == last && !matches!(link.engine,
                        EngineId::Ssh | EngineId::MasterDns | EngineId::VayDns | EngineId::Slipstream | EngineId::Mhrv
                    ) {
                        return Err(Error::PreStageIsLast {
                            engine: link.engine,
                        });
                    }
                }
            }

            // Anything after the first link is handed an upstream.
            if i > 0 && !caps.accepts_upstream {
                return Err(Error::NoUpstreamAccepted {
                    engine: link.engine,
                });
            }

            // Modifiers must be understood by the engine carrying them.
            for m in &link.modifiers {
                if !caps.accepts_modifiers.contains(&m.id) {
                    return Err(Error::ModifierNotApplicable {
                        modifier: m.id,
                        engine: link.engine,
                    });
                }
            }
        }

        Ok(())
    }

    // -----------------------------------------------------------------------
    // Start
    // -----------------------------------------------------------------------

    pub async fn start(&self, chain: ChainSpec) -> Result<ChainEndpoints> {
        self.start_with_tun(chain, false).await
    }

    pub async fn start_with_tun(&self, chain: ChainSpec, tun: bool) -> Result<ChainEndpoints> {
        let _operation = self.lifecycle.lock().await;
        {
            let inner = self.inner.lock().await;
            if inner.state.0.is_up() || inner.state.0.is_busy() {
                return Err(Error::AlreadyRunning);
            }
        }

        self.set_state(ConnState::Preflight).await;

        let start = async {
            let mut endpoints = self.start_inner(&chain).await?;
            let mut inner = self.inner.lock().await;
            inner.server_hosts = crate::sys::tun::server_hosts(&chain);
            if tun {
                self.start_tun(&mut inner, &mut endpoints).await?;
            }
            let engines = inner.handles.iter().map(|handle| handle.engine).collect();
            inner.endpoints = Some(endpoints.clone());
            inner.requested_http_port = chain.http_port;
            Ok::<_, Error>((endpoints, engines))
        }.await;

        match start {
            Ok((endpoints, engines)) => {
                self.set_state(ConnState::Running { engines }).await;
                Ok(endpoints)
            }
            Err(e) => {
                let link = match self.state().await {
                    ConnState::Starting { link, .. } => Some(link),
                    _ => None,
                };
                self.teardown().await;

                self.logs
                    .app(LogLevel::Error, format!("chain failed ({})", e.code()));
                self.set_state(ConnState::Failed {
                    link,
                    code: e.code().to_string(),
                    message: e.to_string(),
                })
                .await;
                Err(e)
            }
        }
    }

    async fn start_inner(&self, chain: &ChainSpec) -> Result<ChainEndpoints> {
        Self::validate(&self.registry, chain)?;

        let total = chain.links.len();
        let last = total - 1;

        // Threaded from link to link — this is the chain.
        let mut upstream: Option<UpstreamProxy> = None;
        let mut endpoints = ChainEndpoints {
            socks: None,
            http_port: None,
            tun_active: false,
            lan_addresses: Vec::new(),
        };

        for (i, link) in chain.links.iter().enumerate() {
            let engine = self
                .registry
                .get(link.engine)
                .ok_or_else(|| Error::Other(format!("{} is not registered", link.engine)))?;

            self.set_state(ConnState::Starting {
                link: i + 1,
                of: total,
                engine: link.engine,
            })
            .await;

            let mut spec = EngineSpec {
                engine: link.engine,
                protocol: link.protocol,
                params: link.params.clone(),
                modifiers: link.modifiers.clone(),
                upstream: upstream.clone(),
            };

            // Modifiers rewrite the spec before the config is rendered.
            modifiers::apply_all(&mut spec)?;

            let caps = engine.caps();
            let is_last = i == last;

            // Only the last link honours the user's pinned ports; intermediate
            // links are plumbing the user never sees.
            let native_http = matches!(link.engine, EngineId::Xray | EngineId::SingBox | EngineId::Zurvan)
                && link.protocol != super::Protocol::CustomJson;
            let (socks_wish, http_wish) = if is_last {
                (
                    chain.socks_port.map_or(PortWish::Ephemeral, PortWish::Pinned),
                    if native_http {
                        chain.http_port.map_or(PortWish::None, PortWish::Pinned)
                    } else {
                        PortWish::None
                    },
                )
            } else {
                (PortWish::Ephemeral, PortWish::None)
            };

            // A stats API port only matters for engines that have one.
            let api_wish = match caps.stats_api {
                super::StatsApi::XrayGrpc | super::StatsApi::ClashApi
                    if !self.logs.low_resource() => PortWish::Ephemeral,
                _ => PortWish::None,
            };

            // FullTunnel engines expose nothing locally.
            let lease = if caps.role == EngineRole::FullTunnel {
                self.ports.lease(PortWish::None, PortWish::None, PortWish::None)?
            } else {
                self.ports.lease(socks_wish, http_wish, api_wish)?
            };

            engine.preflight(&spec, &self.ctx_template).await?;

            let cfg = engine.build_config(&spec, &lease)?;
            let exposes = cfg.exposes.clone();
            let custom_http = if is_last && link.protocol == super::Protocol::CustomJson {
                serde_json::from_str::<serde_json::Value>(&cfg.body).ok().and_then(|config| {
                    config["inbounds"].as_array()?.iter().find_map(|inbound| {
                        let port = u16::try_from(inbound["port"].as_u64()?).ok()?;
                        let explicit_http = inbound["protocol"].as_str() == Some("http")
                            && inbound["listen"].as_str() == Some("127.0.0.1");
                        (explicit_http && chain.http_port.map_or(true, |requested| requested == port)).then_some(port)
                    })
                })
            } else {
                None
            };

            let handle = engine.start(cfg, lease, self.ctx_template.clone()).await?;

            self.logs.app(
                LogLevel::Info,
                format!("link {}/{} up: {}", i + 1, total, link.engine),
            );

            // The seam: this link's inbound becomes the next link's upstream.
            upstream = exposes.clone();

            if is_last {
                endpoints.socks = exposes;
                endpoints.tun_active = caps.role == EngineRole::FullTunnel;
                endpoints.http_port = handle.lease.http.or(custom_http);
            }

            self.inner.lock().await.handles.push(handle);
        }

        Ok(endpoints)
    }

    // -----------------------------------------------------------------------
    // Stop
    // -----------------------------------------------------------------------

    pub async fn stop(&self) -> Result<()> {
        let _operation = self.lifecycle.lock().await;
        {
            let inner = self.inner.lock().await;
            if matches!(inner.state.0, ConnState::Idle) && inner.handles.is_empty() {
                return Err(Error::NotRunning);
            }
        }

        self.set_state(ConnState::Stopping).await;
        self.teardown().await;
        self.set_state(ConnState::Idle).await;
        Ok(())
    }

    /// Stop every live link, last first.
    ///
    /// Reverse order matters: tearing down link 1 while link 2 still routes
    /// through it produces a burst of connection errors in the logs and, worse,
    /// can leave link 2 retrying against a dead upstream.
    ///
    /// Errors are logged, never propagated — a failure to stop one core must not
    /// prevent stopping the rest.
    async fn teardown(&self) {
        let (lan, tun, bridge, handles) = {
            let mut inner = self.inner.lock().await;
            inner.endpoints = None;
            inner.server_hosts.clear();
            (inner.lan_share.take(), inner.tun.take(), inner.http_bridge.take(), std::mem::take(&mut inner.handles))
        };

        if let Some(lan) = lan {
            lan.stop().await;
        }
        if let Some(tun) = tun {
            let _ = super::adapters::common::stop_handle(&tun, &self.ctx_template).await;
        }
        if let Some(bridge) = bridge {
            let _ = super::adapters::common::stop_handle(&bridge, &self.ctx_template).await;
        }
        for handle in handles.into_iter().rev() {
            if let Some(engine) = self.registry.get(handle.engine) {
                if let Err(e) = engine.stop(&handle, &self.ctx_template).await {
                    self.logs
                        .app(LogLevel::Warn, format!("stopping {} failed ({})", handle.engine, e.code()));
                }
            }
            // Dropping the handle releases its port lease.
        }
    }

    // -----------------------------------------------------------------------
    // Stats
    // -----------------------------------------------------------------------

    /// Traffic totals across the chain.
    ///
    /// Only the terminal link is counted. Summing every link would double-count:
    /// in `DNSTT → SSH → Xray` the same bytes pass through all three.
    pub async fn stats(&self) -> Result<TrafficStats> {
        let handle = {
            let inner = self.inner.lock().await;
            let terminal = inner.handles.last();
            let has_stats = terminal.and_then(|handle| self.registry.caps(handle.engine))
                .is_some_and(|caps| matches!(caps.stats_api, super::StatsApi::XrayGrpc | super::StatsApi::ClashApi));
            if has_stats { terminal.cloned() } else { inner.tun.as_ref().or(terminal).cloned() }
        };

        let Some(handle) = handle else {
            return Ok(TrafficStats::default());
        };
        let Some(engine) = self.registry.get(handle.engine) else {
            return Ok(TrafficStats::default());
        };

        engine.stats(&handle, &self.ctx_template).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::modifiers::{ModifierId, ModifierSpec};
    use crate::engine::Protocol;

    fn link(engine: EngineId, protocol: Protocol) -> LinkSpec {
        LinkSpec {
            engine,
            protocol,
            params: serde_json::json!({}),
            modifiers: vec![],
        }
    }

    fn chain(links: Vec<LinkSpec>) -> ChainSpec {
        ChainSpec {
            links,
            socks_port: None,
            http_port: None,
        }
    }

    #[test]
    fn an_empty_chain_is_refused() {
        let r = Registry::new();
        assert!(matches!(
            Supervisor::validate(&r, &chain(vec![])),
            Err(Error::EmptyChain)
        ));
    }

    #[test]
    fn a_lone_terminal_is_valid() {
        let r = Registry::new();
        Supervisor::validate(&r, &chain(vec![link(EngineId::Xray, Protocol::Vless)])).unwrap();
    }

    /// The design's stacked method must validate.
    #[test]
    fn dnstt_then_ssh_then_xray_is_valid() {
        let r = Registry::new();
        Supervisor::validate(
            &r,
            &chain(vec![
                link(EngineId::Dnstt, Protocol::DnsttSsh),
                link(EngineId::Ssh, Protocol::DnsttSsh),
                link(EngineId::Xray, Protocol::Vless),
            ]),
        )
        .unwrap();
    }

    #[test]
    fn a_pre_stage_cannot_be_last() {
        let r = Registry::new();
        assert!(matches!(
            Supervisor::validate(&r, &chain(vec![link(EngineId::Dnstt, Protocol::Dnstt)])),
            Err(Error::PreStageIsLast { .. })
        ));
    }

    #[test]
    fn a_terminal_cannot_be_first_of_two() {
        let r = Registry::new();
        assert!(matches!(
            Supervisor::validate(
                &r,
                &chain(vec![
                    link(EngineId::Xray, Protocol::Vless),
                    link(EngineId::SingBox, Protocol::Hysteria2),
                ])
            ),
            Err(Error::TerminalNotLast { .. })
        ));
    }

    #[test]
    fn two_proxy_profiles_are_no_longer_chainable() {
        let r = Registry::new();
        let profile = || link(EngineId::Xray, Protocol::Vless);
        assert!(Supervisor::validate(&r, &chain(vec![profile(), profile()])).is_err());
    }

    #[test]
    fn a_full_tunnel_must_be_alone() {
        let r = Registry::new();
        assert!(matches!(
            Supervisor::validate(
                &r,
                &chain(vec![
                    link(EngineId::Dnstt, Protocol::Dnstt),
                    link(EngineId::WireGuard, Protocol::WireGuard),
                ])
            ),
            Err(Error::FullTunnelNotAlone { .. })
        ));

        // Alone, it is fine.
        Supervisor::validate(&r, &chain(vec![link(EngineId::WireGuard, Protocol::WireGuard)]))
            .unwrap();
    }

    /// DNSTT talks to a resolver directly, so it can only ever be first.
    #[test]
    fn an_engine_that_refuses_upstream_cannot_be_second() {
        let r = Registry::new();
        assert!(matches!(
            Supervisor::validate(
                &r,
                &chain(vec![
                    link(EngineId::Mhrv, Protocol::Mhrv),
                    link(EngineId::Dnstt, Protocol::Dnstt),
                    link(EngineId::Xray, Protocol::Vless),
                ])
            ),
            Err(Error::NoUpstreamAccepted { .. })
        ));
    }

    #[test]
    fn a_modifier_on_the_wrong_engine_is_caught_at_validation() {
        let r = Registry::new();
        let mut l = link(EngineId::SingBox, Protocol::Hysteria2);
        l.modifiers = vec![ModifierSpec {
            id: ModifierId::TlsFragment,
            params: serde_json::json!({}),
        }];

        assert!(matches!(
            Supervisor::validate(&r, &chain(vec![l])),
            Err(Error::ModifierNotApplicable { .. })
        ));
    }

    #[test]
    fn both_modifiers_on_xray_validate() {
        let r = Registry::new();
        let mut l = link(EngineId::Xray, Protocol::Vless);
        l.modifiers = vec![
            ModifierSpec {
                id: ModifierId::SniSpoof,
                params: serde_json::json!({ "sniHost": "www.speedtest.net" }),
            },
            ModifierSpec {
                id: ModifierId::TlsFragment,
                params: serde_json::json!({
                    "packets": "1-3", "length": "10-20", "interval": "10-20"
                }),
            },
        ];
        Supervisor::validate(&r, &chain(vec![l])).unwrap();
    }

    #[test]
    fn a_protocol_the_engine_does_not_speak_is_refused() {
        let r = Registry::new();
        assert!(matches!(
            Supervisor::validate(&r, &chain(vec![link(EngineId::Xray, Protocol::Hysteria2)])),
            Err(Error::UnsupportedProtocol { .. })
        ));
    }

    #[test]
    fn busy_and_up_are_distinct() {
        assert!(ConnState::Preflight.is_busy());
        assert!(!ConnState::Preflight.is_up());
        assert!(ConnState::Running { engines: vec![] }.is_up());
        assert!(!ConnState::Running { engines: vec![] }.is_busy());
        // Degraded is still a live connection.
        assert!(ConnState::Degraded {
            engine: EngineId::Xray,
            reason: "x".into()
        }
        .is_up());
    }
}
