//! The multi-core engine layer.
//!
//! BterNet is a *multi-core* client in the strong sense: a single connection is
//! a **chain** of one or more engines, and the design says so explicitly —
//! `xrayNote` in the handoff reads "all the methods above run on the Xray core
//! and can be freely combined (e.g. DNSTT + SSH, SNI Spoof + Fragment)".
//!
//! That sentence drives this whole module:
//!
//! - Engines that *terminate* a chain (Xray, sing-box) expose a local SOCKS/HTTP
//!   inbound that the system proxy or TUN points at.
//! - Engines that are a *pre-stage* (DNSTT, SSH, MasterDNS, Slipstream, VayDNS,
//!   MHRV) expose a local SOCKS that the *next link* dials out through.
//! - Engines that are a *full tunnel* (WireGuard, OpenVPN) own the whole route
//!   and cannot have a link after them.
//! - `SNI Spoof` and `TLS Fragment` are not engines at all — they are
//!   [`SpecModifier`]s that rewrite another engine's spec before its config is
//!   rendered. See [`modifiers`].
//!
//! A three-link chain therefore looks like:
//!
//! ```text
//! DNSTT ──socks:5300──▶ SSH ──socks:1080──▶ Xray[+Fragment,+SNISpoof] ──socks:10808──▶ system
//! ```
//!
//! [`supervisor::Supervisor`] brings links up in order and tears them down in
//! reverse; [`ports::PortAllocator`] hands out the local ports so concurrent
//! links never collide.

pub mod adapters;
pub mod binaries;
pub mod core_packages;
pub mod logbus;
pub mod modifiers;
pub mod ports;
pub mod process;
pub mod registry;
pub mod sni_spoof;
pub mod supervisor;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use std::fmt;

use crate::error::Result;
use ports::PortLease;

// ---------------------------------------------------------------------------
// Identity
// ---------------------------------------------------------------------------

/// Every engine BterNet can drive.
///
/// The names mirror the cards in the prototype's "VPN client → Methods" tab and
/// the `PROTOS` / `AUTOM` tables in the design script, so a UI string and an
/// engine can always be lined up by eye.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum EngineId {
    // proxy cores
    Xray,
    SingBox,
    Zurvan,
    // full tunnels
    WireGuard,
    OpenVpn,
    // pre-stage tunnels — each one exposes a local SOCKS for the next link
    Dnstt,
    Ssh,
    MasterDns,
    Slipstream,
    VayDns,
    Mhrv,
}

impl EngineId {
    /// Stable lowercase slug. Used for binary directory names, log tags and the
    /// wire format shared with the TypeScript side.
    pub const fn slug(self) -> &'static str {
        match self {
            EngineId::Xray => "xray",
            EngineId::SingBox => "singbox",
            EngineId::Zurvan => "zurvan",
            EngineId::WireGuard => "wireguard",
            EngineId::OpenVpn => "openvpn",
            EngineId::Dnstt => "dnstt",
            EngineId::Ssh => "ssh",
            EngineId::MasterDns => "masterdns",
            EngineId::Slipstream => "slipstream",
            EngineId::VayDns => "vaydns",
            EngineId::Mhrv => "mhrv",
        }
    }

    /// Human-facing name exactly as the design writes it.
    pub const fn display_name(self) -> &'static str {
        match self {
            EngineId::Xray => "Xray",
            EngineId::SingBox => "sing-box",
            EngineId::Zurvan => "Zurvan",
            EngineId::WireGuard => "WireGuard",
            EngineId::OpenVpn => "OpenVPN",
            EngineId::Dnstt => "DNSTT",
            EngineId::Ssh => "SSH",
            EngineId::MasterDns => "MasterDNS",
            EngineId::Slipstream => "Slipstream",
            EngineId::VayDns => "VayDNS",
            EngineId::Mhrv => "MasterHttpRelayVPN",
        }
    }

    pub const ALL: [EngineId; 11] = [
        EngineId::Xray,
        EngineId::SingBox,
        EngineId::Zurvan,
        EngineId::WireGuard,
        EngineId::OpenVpn,
        EngineId::Dnstt,
        EngineId::Ssh,
        EngineId::MasterDns,
        EngineId::Slipstream,
        EngineId::VayDns,
        EngineId::Mhrv,
    ];
}

impl fmt::Display for EngineId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.display_name())
    }
}

// ---------------------------------------------------------------------------
// Protocols
// ---------------------------------------------------------------------------

/// The protocol a config speaks. Mirrors `PROTOS` in the design script.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Protocol {
    Vless,
    VMess,
    Trojan,
    Shadowsocks,
    ShadowTls,
    Hysteria2,
    Hysteria,
    AnyTls,
    Tuic,
    WireGuard,
    OpenVpn,
    Ssh,
    SocksHttp,
    Dnstt,
    DnsttSsh,
    MasterDns,
    VayDns,
    Slipstream,
    Mhrv,
    CustomJson,
}

// ---------------------------------------------------------------------------
// Capabilities
// ---------------------------------------------------------------------------

/// Where an engine can sit in a chain.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum EngineRole {
    /// Terminates the chain: exposes the SOCKS/HTTP the system proxy points at.
    /// Xray and sing-box. Must be the last link.
    Terminal,
    /// Exposes a local SOCKS for the *next* link to dial through. DNSTT, SSH,
    /// MasterDNS, Slipstream, VayDNS, MHRV. Cannot be last.
    PreStage,
    /// Owns the whole route via a virtual adapter. WireGuard, OpenVPN, and the
    /// self-configuring methods in their tunnel modes. Must be the only link.
    FullTunnel,
}

/// How an engine reports live throughput.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum StatsApi {
    /// Xray's gRPC stats service.
    XrayGrpc,
    /// sing-box's Clash-compatible HTTP API.
    ClashApi,
    /// Throughput is inferred from the OS adapter counters.
    AdapterCounters,
    /// No throughput reporting.
    None,
}

/// What an engine can do. Consulted by [`supervisor::Supervisor`] when it
/// validates a chain, and surfaced to the UI so unavailable options can be
/// greyed out rather than failing at connect time.
///
/// `Serialize` only: the fields are `&'static` slices, which cannot be
/// deserialized into, and capabilities only ever travel Rust → UI anyway.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineCaps {
    pub protocols: &'static [Protocol],
    pub role: EngineRole,
    /// Can this engine accept an *upstream* SOCKS — i.e. sit after another link?
    pub accepts_upstream: bool,
    /// Does this engine provide a TUN inbound of its own?
    pub provides_tun: bool,
    pub stats_api: StatsApi,
    /// Modifiers this engine understands. Empty means "no modifiers apply".
    pub accepts_modifiers: &'static [modifiers::ModifierId],
}

// ---------------------------------------------------------------------------
// Spec — what to run
// ---------------------------------------------------------------------------

/// One link's input: which engine, with what parameters, wearing which
/// modifiers.
///
/// `params` stays a `serde_json::Value` on purpose. Each adapter owns its own
/// typed parameter struct and deserializes `params` into it; that keeps the
/// thirteen wildly different parameter shapes out of this shared type, and lets
/// the TypeScript side send one uniform envelope.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineSpec {
    pub engine: EngineId,
    pub protocol: Protocol,
    pub params: serde_json::Value,
    #[serde(default)]
    pub modifiers: Vec<modifiers::ModifierSpec>,
    /// Set by the supervisor: the SOCKS address of the previous link, if any.
    /// `None` for the first link in a chain.
    #[serde(default)]
    pub upstream: Option<UpstreamProxy>,
}

/// Where a link sends its own traffic. This is the seam that makes chaining
/// work at all.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpstreamProxy {
    pub host: String,
    pub port: u16,
    pub kind: UpstreamKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum UpstreamKind {
    Socks5,
    Http,
}

/// A rendered, engine-specific config, ready to hand to the binary.
#[derive(Debug, Clone)]
pub struct RenderedConfig {
    pub engine: EngineId,
    /// File contents. Xray/sing-box get JSON; WireGuard/OpenVPN get their own
    /// text formats; SSH gets an empty body and passes everything via `args`.
    pub body: String,
    /// Extension for the temp file, e.g. `json`, `conf`, `ovpn`.
    pub extension: &'static str,
    /// Extra command-line arguments beyond the config-file flag.
    pub args: Vec<String>,
    /// The local inbound this link will expose once running. The supervisor
    /// turns this into the next link's [`UpstreamProxy`].
    pub exposes: Option<UpstreamProxy>,
}

// ---------------------------------------------------------------------------
// Handle — what is running
// ---------------------------------------------------------------------------

/// A live engine instance.
#[derive(Debug, Clone)]
pub struct EngineHandle {
    pub engine: EngineId,
    pub instance: uuid::Uuid,
    pub pid: Option<u32>,
    /// The inbound this instance actually exposes.
    pub exposes: Option<UpstreamProxy>,
    /// Ports leased for this instance; released when the handle is dropped by
    /// the supervisor.
    pub lease: PortLease,
}

/// Cumulative traffic for one engine instance.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrafficStats {
    pub down_bytes: u64,
    pub up_bytes: u64,
}

/// Context handed to an engine at start time.
#[derive(Clone)]
pub struct RunCtx {
    pub binaries: std::sync::Arc<binaries::BinaryManager>,
    pub logs: logbus::LogBus,
    /// Directory for generated config files (`%APPDATA%\BterNet\run\`).
    pub run_dir: std::path::PathBuf,
}

// ---------------------------------------------------------------------------
// The trait
// ---------------------------------------------------------------------------

/// The contract every core implements.
///
/// Adapters live in [`adapters`]. Adding a new core means writing one file
/// there and one line in [`registry`] — nothing else in the codebase changes.
#[async_trait]
pub trait Engine: Send + Sync {
    fn id(&self) -> EngineId;

    fn caps(&self) -> EngineCaps;

    /// Render `spec` into this engine's own config format.
    ///
    /// Called *after* modifiers have been applied, so implementations see an
    /// already-rewritten spec.
    fn build_config(&self, spec: &EngineSpec, lease: &PortLease) -> Result<RenderedConfig>;

    /// Cheap checks before anything is spawned: does the binary exist, are the
    /// required parameters present, is the protocol supported.
    ///
    /// The default implementation checks the binary and the protocol, which is
    /// right for most adapters.
    async fn preflight(&self, spec: &EngineSpec, ctx: &RunCtx) -> Result<()> {
        let caps = self.caps();
        if !caps.protocols.contains(&spec.protocol) {
            return Err(crate::error::Error::UnsupportedProtocol {
                engine: self.id(),
                protocol: spec.protocol,
            });
        }
        // The path is discarded here — `start` resolves it again. This call is
        // for the error it raises when the binary is absent.
        let _binary = ctx.binaries.require(self.id())?;
        Ok(())
    }

    /// Spawn the core and return a handle once it reports ready.
    ///
    /// `lease` is the same one passed to [`Engine::build_config`], moved in so
    /// the resulting [`EngineHandle`] keeps the ports held for as long as the
    /// instance lives. Re-leasing here would drop the original and let another
    /// link grab a port this core is already listening on.
    async fn start(
        &self,
        cfg: RenderedConfig,
        lease: PortLease,
        ctx: RunCtx,
    ) -> Result<EngineHandle>;

    /// Stop the instance. Must be idempotent — the supervisor may call it on a
    /// handle whose process already exited.
    async fn stop(&self, handle: &EngineHandle, ctx: &RunCtx) -> Result<()>;

    /// Cumulative counters for the current connection.
    async fn stats(&self, _handle: &EngineHandle, _ctx: &RunCtx) -> Result<TrafficStats> {
        Err(crate::error::Error::Other("traffic counters are unavailable for this engine".into()))
    }

}
