//! The engine registry.
//!
//! One place that knows every core, so adding a fourteenth means writing one
//! adapter file and one line here.
//!
//! It also owns the piece of translation that is easy to get wrong: the design
//! lists **`DNSTT + SSH` as a single protocol** in `PROTOS`, and shows it as a
//! single card in the Methods tab — but it is two processes. [`chain_for`] is
//! where a user-facing protocol becomes the list of engines that actually have
//! to run, so the rest of the codebase never has to special-case it.

use std::collections::HashMap;
use std::sync::Arc;

use super::adapters;
use super::{Engine, EngineCaps, EngineId, EngineRole, Protocol};

pub struct Registry {
    engines: HashMap<EngineId, Arc<dyn Engine>>,
}

impl Default for Registry {
    fn default() -> Self {
        Self::new()
    }
}

impl Registry {
    pub fn new() -> Self {
        let mut engines: HashMap<EngineId, Arc<dyn Engine>> = HashMap::new();

        let mut add = |e: Arc<dyn Engine>| {
            engines.insert(e.id(), e);
        };

        // proxy cores
        add(Arc::new(adapters::xray::XrayEngine));
        add(Arc::new(adapters::singbox::SingBoxEngine));
        add(Arc::new(adapters::zurvan::ZurvanEngine));
        // full tunnels
        add(Arc::new(adapters::wireguard::WireGuardEngine));
        add(Arc::new(adapters::openvpn::OpenVpnEngine));
        // pre-stage tunnels
        add(Arc::new(adapters::dnstt::DnsttEngine));
        add(Arc::new(adapters::ssh::SshEngine));
        add(Arc::new(adapters::masterdns::MasterDnsEngine));
        add(Arc::new(adapters::slipstream::SlipstreamEngine));
        add(Arc::new(adapters::vaydns::VayDnsEngine));
        add(Arc::new(adapters::mhrv::MhrvEngine));

        Registry { engines }
    }

    pub fn get(&self, id: EngineId) -> Option<Arc<dyn Engine>> {
        self.engines.get(&id).cloned()
    }

    pub fn caps(&self, id: EngineId) -> Option<EngineCaps> {
        self.engines.get(&id).map(|e| e.caps())
    }

    /// Every registered engine's capabilities. Sent to the UI at startup so the
    /// Methods tab can render cards without hardcoding what each core can do.
    pub fn all_caps(&self) -> Vec<(EngineId, EngineCaps)> {
        let mut v: Vec<_> = self
            .engines
            .iter()
            .map(|(&id, e)| (id, e.caps()))
            .collect();
        // HashMap order is not stable; the UI wants a fixed order.
        v.sort_by_key(|(id, _)| EngineId::ALL.iter().position(|x| x == id).unwrap_or(usize::MAX));
        v
    }

    /// Which engines a user-facing protocol expands to, in chain order (first
    /// element is closest to the network).
    ///
    /// Almost every protocol maps to exactly one engine. `DnsttSsh` is the
    /// exception the design asks for by name: a DNS tunnel carrying an SSH
    /// tunnel. Modelling it as one engine would mean an adapter that secretly
    /// spawns two processes and hides the failure of either.
    pub fn chain_for(protocol: Protocol) -> Vec<EngineId> {
        match protocol {
            Protocol::Vless
            | Protocol::VMess
            | Protocol::Trojan
            | Protocol::Shadowsocks
            | Protocol::SocksHttp
            | Protocol::CustomJson => vec![EngineId::Xray],

            Protocol::ShadowTls | Protocol::Hysteria2 | Protocol::Hysteria | Protocol::AnyTls | Protocol::Tuic => {
                vec![EngineId::SingBox]
            }

            Protocol::WireGuard => vec![EngineId::WireGuard],
            Protocol::OpenVpn => vec![EngineId::OpenVpn],

            Protocol::Dnstt => vec![EngineId::Dnstt],
            Protocol::Ssh => vec![EngineId::Ssh],
            // The stacked method, spelled out.
            Protocol::DnsttSsh => vec![EngineId::Dnstt, EngineId::Ssh],

            Protocol::MasterDns => vec![EngineId::MasterDns],
            Protocol::VayDns => vec![EngineId::VayDns],
            Protocol::Slipstream => vec![EngineId::Slipstream],
            Protocol::Mhrv => vec![EngineId::Mhrv],
        }
    }

    /// The engine that would terminate a chain for this protocol, if any.
    pub fn terminal_for(&self, protocol: Protocol) -> Option<EngineId> {
        Self::chain_for(protocol)
            .into_iter()
            .rev()
            .find(|&id| matches!(self.caps(id).map(|c| c.role), Some(EngineRole::Terminal)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_engine_id_is_registered() {
        let r = Registry::new();
        for id in EngineId::ALL {
            assert!(r.get(id).is_some(), "{id} is not registered");
        }
    }

    #[test]
    fn an_adapter_reports_the_id_it_was_registered_under() {
        let r = Registry::new();
        for id in EngineId::ALL {
            assert_eq!(r.get(id).unwrap().id(), id);
        }
    }

    /// The design's own example of a stacked method.
    #[test]
    fn dnstt_ssh_expands_to_two_links() {
        assert_eq!(
            Registry::chain_for(Protocol::DnsttSsh),
            vec![EngineId::Dnstt, EngineId::Ssh]
        );
    }

    #[test]
    fn every_protocol_expands_to_a_non_empty_chain() {
        let all = [
            Protocol::Vless, Protocol::VMess, Protocol::Trojan, Protocol::Shadowsocks,
            Protocol::ShadowTls, Protocol::Hysteria2, Protocol::Tuic, Protocol::WireGuard,
            Protocol::OpenVpn, Protocol::Ssh, Protocol::SocksHttp, Protocol::Dnstt,
            Protocol::DnsttSsh, Protocol::MasterDns, Protocol::VayDns, Protocol::Slipstream,
            Protocol::Mhrv, Protocol::CustomJson,
        ];
        for p in all {
            assert!(!Registry::chain_for(p).is_empty(), "{p:?} expands to nothing");
        }
    }

    /// Each expanded chain must be runnable: every engine in it must claim the
    /// protocol. Catches a `chain_for` entry drifting away from an adapter's
    /// `caps().protocols`.
    #[test]
    fn expanded_chains_are_supported_by_their_engines() {
        let r = Registry::new();
        for p in [Protocol::Vless, Protocol::Hysteria2, Protocol::DnsttSsh, Protocol::Mhrv] {
            for id in Registry::chain_for(p) {
                let caps = r.caps(id).unwrap();
                assert!(
                    caps.protocols.contains(&p),
                    "{id} is in the chain for {p:?} but does not claim it"
                );
            }
        }
    }
}
