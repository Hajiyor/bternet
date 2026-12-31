//! One file per core.
//!
//! Every adapter is the same shape: declare `caps()`, render a config in
//! `build_config()`, spawn in `start()`. Nothing else in the codebase knows
//! which cores exist — [`super::registry::Registry`] is the only other place
//! that names them.
//!
//! Adapters fall into three groups by how complete they are today:
//!
//! - **Fully implemented config, real spawn**: `xray`, `singbox`, `dnstt`,
//!   `ssh`. These have public, documented CLIs.
//! - **Config implemented, spawn documented but unverified**: `wireguard`,
//!   `openvpn`. Their CLIs are public but the exact flags
//!   depend on which build you bundle, so `start()` is written and flagged.
//! - **Contract complete, `start()` is a `todo!()`**: `masterdns`,
//!   `vaydns`, `slipstream`, `mhrv` — proprietary cores whose binaries do not
//!   exist yet. Their `caps()`, parameter structs and `build_config()` are real,
//!   so wiring one up later is a single function body.

pub mod common;

pub mod dnstt;
pub mod masterdns;
pub mod mhrv;
pub mod openvpn;
pub mod singbox;
pub mod slipstream;
pub mod ssh;
pub mod vaydns;
pub mod wireguard;
pub mod xray;
pub mod zurvan;
