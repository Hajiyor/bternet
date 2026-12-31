use std::collections::{BTreeMap, BTreeSet};
use std::net::IpAddr;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use serde_json::json;

use crate::engine::adapters::common;
use crate::engine::ports::{PortAllocator, PortWish};
use crate::engine::supervisor::ChainSpec;
use crate::engine::{EngineHandle, EngineId, RenderedConfig, RunCtx, UpstreamProxy};
use crate::error::{Error, Result};

pub(crate) const INTERFACE_IPV4: &str = "172.29.246.1";
const INTERFACE_NAME: &str = "BterNet TUN";
const DNS_IPV4: &str = "172.29.246.2";
const DNS_IPV6: &str = "fdfe:dcba:9876::2";

#[cfg(windows)]
pub fn is_admin() -> bool {
    unsafe { windows_sys::Win32::UI::Shell::IsUserAnAdmin() != 0 }
}

#[cfg(not(windows))]
pub fn is_admin() -> bool {
    false
}

#[cfg(windows)]
pub fn request_elevation(profile_id: Option<uuid::Uuid>) -> Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::Shell::ShellExecuteW;

    let executable: Vec<u16> = std::env::current_exe()?
        .as_os_str()
        .encode_wide()
        .chain(Some(0))
        .collect();
    let verb: Vec<u16> = "runas".encode_utf16().chain(Some(0)).collect();
    let mut arguments = format!("--tun-elevated --tun-parent={}", std::process::id());
    if let Some(id) = profile_id {
        arguments.push_str(&format!(" --tun-profile={id}"));
    }
    let args: Vec<u16> = arguments.encode_utf16().chain(Some(0)).collect();
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            executable.as_ptr(),
            args.as_ptr(),
            std::ptr::null(),
            1,
        )
    };
    if result as isize <= 32 {
        return Err(Error::Other(
            "Windows did not grant administrator access for TUN".into(),
        ));
    }
    std::process::exit(0);
}

#[cfg(not(windows))]
pub fn request_elevation(_: Option<uuid::Uuid>) -> Result<()> {
    Err(Error::Other("TUN is available on Windows".into()))
}

#[cfg(windows)]
pub fn wait_for_previous_instance() {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{
        OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE,
    };

    if let Some(pid) =
        std::env::args().find_map(|arg| arg.strip_prefix("--tun-parent=")?.parse::<u32>().ok())
    {
        unsafe {
            let parent = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
            if !parent.is_null() {
                WaitForSingleObject(parent, 15_000);
                CloseHandle(parent);
            }
        }
    }
}

#[cfg(windows)]
fn interface_index() -> Option<u32> {
    use windows_sys::Win32::NetworkManagement::IpHelper::{
        GetIpAddrTable, MIB_IPADDRROW_XP, MIB_IPADDRTABLE,
    };

    let wanted = u32::from_ne_bytes(INTERFACE_IPV4.parse::<std::net::Ipv4Addr>().ok()?.octets());
    let mut size = 0;
    unsafe { GetIpAddrTable(std::ptr::null_mut(), &mut size, 0) };
    if !(4..=1024 * 1024).contains(&size) {
        return None;
    }
    let mut buffer = vec![0u32; (size as usize + 3) / 4];
    let table = buffer.as_mut_ptr().cast::<MIB_IPADDRTABLE>();
    if unsafe { GetIpAddrTable(table, &mut size, 0) } != 0 {
        return None;
    }
    let count = unsafe { (*table).dwNumEntries as usize };
    let capacity = (size as usize).saturating_sub(std::mem::size_of::<u32>())
        / std::mem::size_of::<MIB_IPADDRROW_XP>();
    if count > capacity {
        return None;
    }
    let rows = unsafe {
        std::slice::from_raw_parts(
            std::ptr::addr_of!((*table).table).cast::<MIB_IPADDRROW_XP>(),
            count,
        )
    };
    rows.iter()
        .filter(|row| row.dwAddr == wanted)
        .map(|row| row.dwIndex)
        .find(|&index| adapter_guid(index).is_some())
}

#[cfg(windows)]
fn adapter_guid(index: u32) -> Option<uuid::Uuid> {
    use windows_sys::Win32::NetworkManagement::IpHelper::{GetIfEntry2, MIB_IF_ROW2};

    let mut row: MIB_IF_ROW2 = unsafe { std::mem::zeroed() };
    row.InterfaceIndex = index;
    if unsafe { GetIfEntry2(&mut row) } != 0 {
        return None;
    }
    let end = row
        .Alias
        .iter()
        .position(|&n| n == 0)
        .unwrap_or(row.Alias.len());
    if !row.Alias[..end]
        .iter()
        .copied()
        .eq(INTERFACE_NAME.encode_utf16())
    {
        return None;
    }
    let guid = row.InterfaceGuid;
    Some(uuid::Uuid::from_fields(
        guid.data1,
        guid.data2,
        guid.data3,
        &guid.data4,
    ))
}

#[cfg(windows)]
fn best_interface(address: IpAddr) -> Option<u32> {
    use windows_sys::Win32::NetworkManagement::IpHelper::GetBestInterfaceEx;
    use windows_sys::Win32::Networking::WinSock::*;

    let mut index = 0;
    let status = match address {
        IpAddr::V4(ip) => {
            let address = SOCKADDR_IN {
                sin_family: AF_INET,
                sin_port: 0,
                sin_addr: IN_ADDR {
                    S_un: IN_ADDR_0 {
                        S_addr: u32::from_ne_bytes(ip.octets()),
                    },
                },
                sin_zero: [0; 8],
            };
            unsafe { GetBestInterfaceEx((&address as *const SOCKADDR_IN).cast(), &mut index) }
        }
        IpAddr::V6(ip) => {
            let address = SOCKADDR_IN6 {
                sin6_family: AF_INET6,
                sin6_port: 0,
                sin6_flowinfo: 0,
                sin6_addr: IN6_ADDR {
                    u: IN6_ADDR_0 { Byte: ip.octets() },
                },
                Anonymous: SOCKADDR_IN6_0 { sin6_scope_id: 0 },
            };
            unsafe { GetBestInterfaceEx((&address as *const SOCKADDR_IN6).cast(), &mut index) }
        }
    };
    (status == 0).then_some(index)
}

#[cfg(windows)]
pub(crate) fn routes_through_adapter() -> bool {
    let Some(index) = interface_index() else {
        return false;
    };
    ["1.12.2.3", "203.0.113.1", "2001:db8::1"]
        .into_iter()
        .all(|address| {
            best_interface(address.parse().expect("valid TUN route probe")) == Some(index)
        })
}

#[cfg(windows)]
fn prioritize_adapter(index: u32) -> Result<()> {
    use windows_sys::Win32::NetworkManagement::IpHelper::{
        GetIpInterfaceEntry, InitializeIpInterfaceEntry, SetIpInterfaceEntry, MIB_IPINTERFACE_ROW,
    };
    use windows_sys::Win32::Networking::WinSock::{AF_INET, AF_INET6};
    for family in [AF_INET, AF_INET6] {
        let mut row: MIB_IPINTERFACE_ROW = unsafe { std::mem::zeroed() };
        unsafe { InitializeIpInterfaceEntry(&mut row) };
        row.Family = family;
        row.InterfaceIndex = index;
        let status = unsafe { GetIpInterfaceEntry(&mut row) };
        if status != 0 {
            return Err(Error::Other(format!(
                "cannot read BterNet's adapter settings: Windows error {status}"
            )));
        }
        if row.DisableDefaultRoutes != 0 || row.UseAutomaticMetric != 0 || row.Metric > 1 {
            row.DisableDefaultRoutes = 0;
            row.UseAutomaticMetric = 0;
            row.Metric = 1;
            let status = unsafe { SetIpInterfaceEntry(&mut row) };
            if status != 0 {
                return Err(Error::Other(format!(
                    "cannot prioritize BterNet's adapter: Windows error {status}"
                )));
            }
        }
    }
    Ok(())
}

#[cfg(windows)]
fn configure_adapter(index: u32) -> Result<()> {
    let guid = adapter_guid(index)
        .ok_or_else(|| Error::Other("BterNet TUN adapter disappeared".into()))?;
    if !routes_through_adapter() {
        prioritize_adapter(index)?;
    }
    // The pinned sing-box build filters DNS on other adapters in strict mode.
    // Register the tunnel's DNS addresses before testing resolver readiness.
    for (ipv6, address) in [(false, DNS_IPV4), (true, DNS_IPV6)] {
        let address = address.parse().expect("valid TUN resolver address");
        let status = super::dns::windows::write_dns(guid, ipv6, &[address]);
        if status != 0 {
            return Err(Error::Other(format!(
                "Cannot configure DNS on BterNet TUN: Windows error {status}"
            )));
        }
    }
    Ok(())
}

#[cfg(not(windows))]
fn interface_index() -> Option<u32> {
    None
}

#[cfg(not(windows))]
pub(crate) fn routes_through_adapter() -> bool {
    false
}

pub(crate) fn server_hosts(chain: &ChainSpec) -> Vec<String> {
    let mut hosts = Vec::new();
    for link in &chain.links {
        for key in [
            "addr",
            "host",
            "endpoint",
            "relay",
            "nameserver",
            "resolver",
        ] {
            if let Some(value) = link.params.get(key).and_then(serde_json::Value::as_str) {
                let value = value.trim();
                if value.is_empty() {
                    continue;
                }
                let host = value
                    .parse::<std::net::SocketAddr>()
                    .ok()
                    .map(|address| address.ip().to_string())
                    .or_else(|| {
                        reqwest::Url::parse(value)
                            .ok()
                            .and_then(|url| url.host_str().map(str::to_owned))
                    })
                    .unwrap_or_else(|| value.trim_matches(['[', ']']).to_owned());
                if !hosts.contains(&host) {
                    hosts.push(host);
                }
            }
        }
    }
    hosts
}

#[derive(Default)]
struct Bootstrap {
    routes: BTreeSet<String>,
    domains: BTreeMap<String, BTreeSet<IpAddr>>,
}

async fn resolve_server_routes(hosts: &[String]) -> Bootstrap {
    let mut lookups = tokio::task::JoinSet::new();
    for host in hosts {
        let host = host.trim_matches(['[', ']']).to_owned();
        lookups.spawn(async move {
            if let Ok(address) = host.parse::<IpAddr>() {
                return (None, vec![address]);
            }
            let addresses = tokio::net::lookup_host((host.as_str(), 0))
                .await
                .map(|addresses| addresses.map(|address| address.ip()).collect())
                .unwrap_or_default();
            (Some(host.to_ascii_lowercase()), addresses)
        });
    }
    let deadline = tokio::time::Instant::now() + Duration::from_secs(3);
    let mut bootstrap = Bootstrap::default();
    while let Ok(Some(Ok((domain, addresses)))) =
        tokio::time::timeout_at(deadline, lookups.join_next()).await
    {
        for address in addresses {
            if !address.is_loopback() && !address.is_unspecified() {
                let prefix = if address.is_ipv4() { 32 } else { 128 };
                bootstrap.routes.insert(format!("{address}/{prefix}"));
            }
            if let Some(domain) = &domain {
                bootstrap
                    .domains
                    .entry(domain.clone())
                    .or_default()
                    .insert(address);
            }
        }
    }
    bootstrap
}

pub async fn wait_for_route_release() -> Result<()> {
    let deadline = Instant::now() + Duration::from_secs(5);
    while interface_index().is_some() {
        if Instant::now() >= deadline {
            return Err(Error::Other(
                "Windows is still releasing the previous BterNet adapter".into(),
            ));
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    Ok(())
}

pub async fn start(
    ctx: &RunCtx,
    ports: &PortAllocator,
    socks: &UpstreamProxy,
    core_paths: Vec<PathBuf>,
    server_hosts: &[String],
) -> Result<EngineHandle> {
    if !is_admin() {
        return Err(Error::TunAdminRequired);
    }
    if ctx
        .binaries
        .asset(EngineId::SingBox, "wintun.dll")
        .is_none()
    {
        return Err(Error::Other(
            "wintun.dll is missing from the bundled resources".into(),
        ));
    }

    wait_for_route_release().await?;
    let lease = ports.lease(PortWish::None, PortWish::None, PortWish::Ephemeral)?;
    let api = lease.api.expect("TUN readiness port was leased");
    let bootstrap = resolve_server_routes(server_hosts).await;
    let mut config = render(
        socks,
        core_paths,
        &bootstrap.domains,
        &bootstrap.routes,
        api,
    );
    if let Ok(settings) = crate::storage::load::<serde_json::Value>(crate::state::SETTINGS_FILE) {
        if let Some(stack @ ("mixed" | "system" | "gvisor")) = settings["tunStack"].as_str() {
            config["inbounds"][0]["stack"] = json!(stack);
        }
        if let Some(mtu) = settings["tunMtu"]
            .as_str()
            .and_then(|text| text.parse::<u16>().ok())
            .filter(|mtu| (1280..=9000).contains(mtu))
        {
            config["inbounds"][0]["mtu"] = json!(mtu);
        }
    } else if let Ok(settings) =
        crate::storage::load::<serde_json::Value>(crate::storage::files::SETTINGS)
    {
        if let Some(stack @ ("mixed" | "system" | "gvisor")) =
            settings["selects"]["tunNetworkStack"].as_str()
        {
            config["inbounds"][0]["stack"] = json!(stack);
        }
        if let Some(mtu) = settings["texts"]["tunNetworkMtu"]
            .as_str()
            .and_then(|text| text.parse::<u16>().ok())
            .filter(|mtu| (1280..=9000).contains(mtu))
        {
            config["inbounds"][0]["mtu"] = json!(mtu);
        }
    }
    let rendered = RenderedConfig {
        engine: EngineId::SingBox,
        body: serde_json::to_string(&config)?,
        extension: "json",
        args: vec![],
        // The Clash port opens as sing-box starts its TUN service.
        exposes: Some(UpstreamProxy {
            port: api,
            ..socks.clone()
        }),
    };
    let handle = common::spawn_with_config(
        EngineId::SingBox,
        rendered,
        lease,
        ctx.clone(),
        common::READY_TIMEOUT_MS,
        |path| vec!["run".into(), "-c".into(), path.display().to_string()],
    )
    .await?;

    let deadline = Instant::now() + Duration::from_secs(8);
    let mut configured = false;
    while common::handle_running(&handle) && Instant::now() < deadline {
        #[cfg(windows)]
        if let Some(index) = interface_index().filter(|_| !configured) {
            match configure_adapter(index) {
                Ok(()) => configured = true,
                Err(error) => {
                    let _ = common::stop_handle(&handle, ctx).await;
                    return Err(error);
                }
            }
        }
        if configured && routes_through_adapter() {
            let dns = (
                DNS_IPV4.parse::<IpAddr>().expect("valid TUN DNS address"),
                53,
            )
                .into();
            if crate::net::dns_probe::check_resolver(dns, 2500).await
                || crate::net::dns_probe::check_resolver(dns, 4000).await
            {
                return Ok(handle);
            }
            let _ = common::stop_handle(&handle, ctx).await;
            return Err(Error::Other(
                "The TUN adapter was routed but DNS did not respond through the selected profile"
                    .into(),
            ));
        }
        tokio::time::sleep(Duration::from_millis(75)).await;
    }
    let _ = common::stop_handle(&handle, ctx).await;
    Err(Error::Other(
        "Windows did not route traffic through the BterNet TUN adapter".into(),
    ))
}

pub fn render(
    socks: &UpstreamProxy,
    core_paths: Vec<PathBuf>,
    domains: &BTreeMap<String, BTreeSet<IpAddr>>,
    server_routes: &BTreeSet<String>,
    api: u16,
) -> serde_json::Value {
    let dns_rules = if domains.is_empty() {
        vec![]
    } else {
        vec![json!({ "domain": domains.keys().collect::<Vec<_>>(), "server": "bootstrap" })]
    };
    json!({
        "log": { "level": "warn", "timestamp": true },
        "dns": {
            "servers": [
                { "type": "https", "tag": "tunnel-dns", "server": "1.1.1.1", "path": "/dns-query", "detour": "core", "tls": { "enabled": true, "server_name": "cloudflare-dns.com" } },
                { "type": "hosts", "tag": "bootstrap", "predefined": domains }
            ],
            "rules": dns_rules,
            "final": "tunnel-dns"
        },
        "inbounds": [{
            "type": "tun", "tag": "tun-in", "interface_name": INTERFACE_NAME,
            "address": [format!("{INTERFACE_IPV4}/30"), "fdfe:dcba:9876::1/126"],
            "mtu": 1500, "auto_route": true, "strict_route": true, "stack": "mixed",
            "route_address": ["0.0.0.0/1", "128.0.0.0/1", "::/1", "8000::/1"],
            "route_exclude_address": server_routes
        }],
        "outbounds": [
            { "type": "socks", "tag": "core", "server": socks.host, "server_port": socks.port, "version": "5" },
            { "type": "direct", "tag": "direct" }
        ],
        "route": {
            "auto_detect_interface": true,
            "find_process": true,
            "default_domain_resolver": "tunnel-dns",
            "rules": [
                { "port": 53, "action": "hijack-dns" },
                { "process_path": core_paths, "outbound": "direct" },
                { "action": "sniff" },
                { "protocol": "dns", "action": "hijack-dns" },
                { "ip_is_private": true, "outbound": "direct" }
            ],
            "final": "core"
        },
        "experimental": { "clash_api": { "external_controller": format!("127.0.0.1:{api}") } }
    })
}
