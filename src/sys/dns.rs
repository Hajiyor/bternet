//! Windows resolver settings and DNS profile management.

use serde::{Deserialize, Serialize};
use std::net::IpAddr;

use crate::error::{Error, Result};

const BACKUP_FILE: &str = "dns-backup.json";
static DNS_WRITE: parking_lot::Mutex<()> = parking_lot::Mutex::new(());

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AdapterScope {
    All,
    Wifi,
    Ethernet,
    Adapter(u32),
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DnsAdapter {
    index: u32,
    name: String,
    guid: String,
    ipv4: Vec<String>,
    ipv6: Vec<String>,
    static4: Vec<IpAddr>,
    static6: Vec<IpAddr>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DnsProfile {
    pub name: String,
    pub d1: String,
    #[serde(default)]
    pub d2: String,
}

pub fn is_valid_address(s: &str) -> bool {
    s.trim().parse::<IpAddr>().is_ok()
}

pub fn address_family(s: &str) -> Option<&'static str> {
    let ip = s.trim().parse::<IpAddr>().ok()?;
    Some(if ip.is_ipv4() { "ipv4" } else { "ipv6" })
}

#[cfg(windows)]
#[path = "dns_windows.rs"]
pub(super) mod windows;

#[cfg(windows)]
pub fn worker_exit_code() -> Option<u32> {
    windows::worker(std::env::args().skip(1))
}

pub fn adapters(scope: AdapterScope) -> Result<Vec<DnsAdapter>> {
    #[cfg(windows)]
    return windows::adapters(scope);
    #[cfg(not(windows))]
    {
        let _ = scope;
        Err(Error::NotImplemented("system DNS is available on Windows"))
    }
}

pub fn current(scope: AdapterScope) -> Result<Vec<String>> {
    let mut seen = std::collections::HashSet::new();
    Ok(adapters(scope)?
        .into_iter()
        .flat_map(|a| a.static4.into_iter().chain(a.static6))
        .map(|ip| ip.to_string())
        .filter(|ip| seen.insert(ip.clone()))
        .collect())
}

pub fn apply(scope: AdapterScope, d1: &str, d2: Option<&str>) -> Result<()> {
    let parse = |value: &str| {
        value
            .trim()
            .parse::<IpAddr>()
            .map_err(|_| Error::Other(format!("'{value}' is not a valid DNS address")))
    };
    let first = parse(d1)?;
    let mut addresses = vec![first];
    if let Some(second) = d2.filter(|s| !s.trim().is_empty()).map(parse).transpose()? {
        if first.is_ipv4() != second.is_ipv4() {
            return Err(Error::Other(
                "Both DNS addresses must use the same address family".into(),
            ));
        }
        if second != first {
            addresses.push(second);
        }
    }
    change(scope, first.is_ipv6(), Some(&addresses))
}

pub fn reset(scope: AdapterScope, ipv6: bool) -> Result<()> {
    change(scope, ipv6, Some(&[]))
}

pub fn restore(scope: AdapterScope, ipv6: bool) -> Result<()> {
    change(scope, ipv6, None)
}

struct Change {
    guid: uuid::Uuid,
    before: Vec<IpAddr>,
    after: Vec<IpAddr>,
}

fn change(scope: AdapterScope, ipv6: bool, setting: Option<&[IpAddr]>) -> Result<()> {
    let _operation = DNS_WRITE.lock();
    let current = adapters(scope)?;
    let mut backup: Vec<DnsAdapter> = crate::storage::load(BACKUP_FILE)?;
    let previous_backup = backup.clone();
    let update_backup = setting.is_some();
    let mut changes = Vec::new();
    let mut matched = false;

    for adapter in current {
        let saved = backup
            .iter_mut()
            .find(|saved| saved.guid.eq_ignore_ascii_case(&adapter.guid));
        let addresses = setting.or_else(|| {
            saved
                .as_deref()
                .map(|saved| saved.static_dns(ipv6).as_slice())
        });
        let Some(addresses) = addresses.map(<[IpAddr]>::to_vec) else {
            continue;
        };
        matched = true;
        let before = adapter.static_dns(ipv6).clone();
        if addresses == before {
            continue;
        }
        let guid = adapter
            .guid
            .parse()
            .map_err(|_| Error::Other("Windows reported an invalid adapter identifier".into()))?;
        if update_backup {
            if let Some(saved) = saved {
                *saved.static_dns_mut(ipv6) = before.clone();
            } else {
                backup.push(adapter);
            }
        }
        changes.push(Change {
            guid,
            before,
            after: addresses,
        });
    }
    if !matched {
        let message = if update_backup {
            "No matching Windows network adapter"
        } else {
            "No DNS backup for the selected adapter"
        };
        return Err(Error::Other(message.into()));
    }
    if changes.is_empty() {
        return Ok(());
    }
    if update_backup {
        crate::storage::save(BACKUP_FILE, &backup)?;
    }
    if let Err(error) = apply_changes(ipv6, &changes) {
        if update_backup
            && adapters(scope)
                .is_ok_and(|list| matches_settings(&list, ipv6, &changes, |change| &change.before))
        {
            crate::storage::save(BACKUP_FILE, &previous_backup)?;
        }
        return Err(error);
    }
    if !matches_settings(&adapters(scope)?, ipv6, &changes, |change| &change.after) {
        return Err(Error::Other(
            "Windows did not report the requested DNS setting".into(),
        ));
    }
    Ok(())
}

impl DnsAdapter {
    fn static_dns(&self, ipv6: bool) -> &Vec<IpAddr> {
        if ipv6 {
            &self.static6
        } else {
            &self.static4
        }
    }

    fn static_dns_mut(&mut self, ipv6: bool) -> &mut Vec<IpAddr> {
        if ipv6 {
            &mut self.static6
        } else {
            &mut self.static4
        }
    }
}

fn matches_settings(
    adapters: &[DnsAdapter],
    ipv6: bool,
    changes: &[Change],
    addresses: fn(&Change) -> &Vec<IpAddr>,
) -> bool {
    changes.iter().all(|change| {
        adapters.iter().any(|adapter| {
            adapter.guid.parse::<uuid::Uuid>().ok() == Some(change.guid)
                && adapter.static_dns(ipv6) == addresses(change)
        })
    })
}

fn apply_changes(ipv6: bool, changes: &[Change]) -> Result<()> {
    #[cfg(windows)]
    return windows::apply(ipv6, changes);
    #[cfg(not(windows))]
    {
        let _ = (ipv6, changes);
        Err(Error::NotImplemented("system DNS is available on Windows"))
    }
}

pub fn flush_cache() -> Result<()> {
    #[cfg(windows)]
    return windows::flush_cache();
    #[cfg(not(windows))]
    Err(Error::NotImplemented("system DNS is available on Windows"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn real_resolver_addresses_validate() {
        // From the design's own preset list.
        for ip in [
            "178.22.122.100",
            "1.1.1.1",
            "8.8.8.8",
            "2606:4700:4700::1111",
        ] {
            assert!(is_valid_address(ip), "{ip} was rejected");
        }
    }

    /// The prototype's loose regex would accept this; the real gate must not.
    #[test]
    fn an_out_of_range_octet_is_rejected() {
        assert!(!is_valid_address("999.999.999.999"));
        assert!(!is_valid_address("1.1.1"));
        assert!(!is_valid_address("not an ip"));
        assert!(!is_valid_address(""));
    }

    #[test]
    fn family_detection_drives_the_ui_dot() {
        assert_eq!(address_family("1.1.1.1"), Some("ipv4"));
        assert_eq!(address_family("2606:4700:4700::1111"), Some("ipv6"));
        assert_eq!(address_family("nope"), None);
    }

    #[test]
    fn apply_validates_before_reaching_the_helper() {
        // A bad address must fail on validation, not on the missing helper —
        // otherwise the user gets the wrong error message.
        match apply(AdapterScope::All, "999.1.1.1", None) {
            Err(Error::Other(msg)) => assert!(msg.contains("999.1.1.1")),
            other => panic!("expected a validation error, got {other:?}"),
        }
    }
}
