//! Config rendering: BterNet's neutral config shape, and one builder per core
//! that speaks a config file format.
//!
//! Engines whose configuration is entirely command-line flags — DNSTT, SSH, and
//! the proprietary pre-stage tunnels — have no module here; their adapters
//! build argv directly.

pub mod neutral;
pub mod ovpn;
pub mod singbox;
pub mod wg;
pub mod xray;
pub mod zurvan;
