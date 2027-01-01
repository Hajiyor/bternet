//! Networking that is not an engine: latency probes, throughput measurement,
//! and DNS resolver tests.

pub mod batchtest;
pub mod dns_probe;
pub mod extension_installer;
pub mod http;
pub mod latency;
pub mod ping;
pub mod publicip;
pub mod sni_scanner;
pub mod speedtest;
pub mod subscription;
pub mod updater;
pub(crate) mod lan;
