//! Opt-in TCP forwarding from a physical LAN interface to the active SOCKS proxy.

use std::io;
use std::net::{Ipv4Addr, SocketAddrV4};

use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinSet;

#[derive(Clone, Copy)]
struct LanInterface {
    ip: Ipv4Addr,
    prefix: u8,
}

impl LanInterface {
    fn allows_peer(self, ip: Ipv4Addr) -> bool {
        let mask = u32::MAX << (32 - self.prefix);
        (ip.is_private() || ip.is_link_local()) && (u32::from(self.ip) & mask) == (u32::from(ip) & mask)
    }
}

pub(crate) struct LanShare {
    pub(crate) addresses: Vec<String>,
    listeners: JoinSet<()>,
}

impl LanShare {
    pub(crate) async fn start(upstream: SocketAddrV4) -> io::Result<Self> {
        let interfaces = tokio::task::spawn_blocking(lan_interfaces).await??;
        if interfaces.is_empty() {
            return Err(io::Error::new(io::ErrorKind::AddrNotAvailable, "No active LAN IPv4 address"));
        }

        let mut share = Self { addresses: Vec::new(), listeners: JoinSet::new() };
        let mut last_error = None;
        for interface in interfaces {
            let address = SocketAddrV4::new(interface.ip, upstream.port());
            // A custom core may already own the port on a wildcard socket.
            let listener = match TcpListener::bind(address).await {
                Ok(listener) => Ok(listener),
                Err(error) if matches!(error.kind(), io::ErrorKind::AddrInUse | io::ErrorKind::PermissionDenied) => {
                    TcpListener::bind(SocketAddrV4::new(interface.ip, 0)).await
                }
                Err(error) => Err(error),
            };
            match listener {
                Ok(listener) => {
                    share.addresses.push(listener.local_addr()?.to_string());
                    share.listeners.spawn(relay(listener, interface, upstream));
                }
                Err(error) => last_error = Some(error),
            }
        }
        if share.addresses.is_empty() {
            return Err(last_error.expect("each LAN bind failed"));
        }
        Ok(share)
    }

    pub(crate) async fn stop(mut self) {
        self.listeners.shutdown().await;
    }
}

async fn relay(listener: TcpListener, interface: LanInterface, upstream: SocketAddrV4) {
    const MAX_CLIENTS: usize = 128;
    let mut connections = JoinSet::new();
    loop {
        tokio::select! {
            result = listener.accept() => {
                let Ok((mut client, std::net::SocketAddr::V4(peer))) = result else { break };
                if connections.len() >= MAX_CLIENTS || !interface.allows_peer(*peer.ip()) {
                    continue;
                }
                connections.spawn(async move {
                    if let Ok(mut proxy) = TcpStream::connect(upstream).await {
                        let _ = tokio::io::copy_bidirectional(&mut client, &mut proxy).await;
                    }
                });
            }
            _ = connections.join_next(), if !connections.is_empty() => {}
        }
    }
}

#[cfg(windows)]
fn lan_interfaces() -> io::Result<Vec<LanInterface>> {
    use std::{mem::{size_of, zeroed}, ptr};
    use windows_sys::Win32::{
        Foundation::{ERROR_BUFFER_OVERFLOW, ERROR_NO_DATA},
        NetworkManagement::{IpHelper::*, Ndis::IfOperStatusUp},
        Networking::WinSock::{AF_INET, SOCKADDR_IN},
    };

    let flags = GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
    let mut buffer = vec![0u64; 2048];
    let mut adapter = loop {
        let mut bytes = (buffer.len() * size_of::<u64>()) as u32;
        let head = buffer.as_mut_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
        let status = unsafe { GetAdaptersAddresses(AF_INET.into(), flags, ptr::null(), head, &mut bytes) };
        match status {
            0 => break head,
            ERROR_NO_DATA => return Ok(Vec::new()),
            ERROR_BUFFER_OVERFLOW if bytes as usize > buffer.len() * size_of::<u64>() && bytes <= 1024 * 1024 => {
                buffer.resize((bytes as usize).div_ceil(size_of::<u64>()), 0);
            }
            status => return Err(io::Error::from_raw_os_error(status as i32)),
        }
    };

    let mut interfaces: Vec<LanInterface> = Vec::new();
    // Windows stores both linked lists inside the aligned buffer above.
    while let Some(item) = unsafe { adapter.as_ref() } {
        adapter = item.Next;
        if item.OperStatus != IfOperStatusUp || !matches!(item.IfType, IF_TYPE_ETHERNET_CSMACD | IF_TYPE_IEEE80211) {
            continue;
        }
        let mut row: MIB_IF_ROW2 = unsafe { zeroed() };
        row.InterfaceLuid = item.Luid;
        // HardwareInterface is the low bit. Virtual Ethernet adapters include TUNs and VMs.
        if unsafe { GetIfEntry2(&mut row) } != 0 || row.InterfaceAndOperStatusFlags._bitfield & 1 == 0 {
            continue;
        }
        let mut unicast = item.FirstUnicastAddress;
        while let Some(entry) = unsafe { unicast.as_ref() } {
            unicast = entry.Next;
            let address = entry.Address;
            let prefix = entry.OnLinkPrefixLength;
            if address.lpSockaddr.is_null() || address.iSockaddrLength < size_of::<SOCKADDR_IN>() as i32
                || unsafe { (*address.lpSockaddr).sa_family } != AF_INET || !(1..32).contains(&prefix)
            {
                continue;
            }
            let raw = unsafe { (*address.lpSockaddr.cast::<SOCKADDR_IN>()).sin_addr.S_un.S_addr };
            let ip = Ipv4Addr::from(raw.to_ne_bytes());
            if (ip.is_private() || ip.is_link_local()) && !interfaces.iter().any(|entry| entry.ip == ip) {
                interfaces.push(LanInterface { ip, prefix });
            }
        }
    }
    Ok(interfaces)
}

#[cfg(not(windows))]
fn lan_interfaces() -> io::Result<Vec<LanInterface>> {
    Ok(Vec::new())
}
