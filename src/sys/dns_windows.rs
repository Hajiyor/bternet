//! Windows interface enumeration and native DNS changes.

use std::{
    io,
    mem::{self, size_of},
    net::{IpAddr, Ipv4Addr, Ipv6Addr},
    os::windows::{ffi::OsStrExt, process::CommandExt},
    ptr,
};
use uuid::Uuid;
use windows_sys::{
    core::GUID,
    Win32::{
        Foundation::{
            CloseHandle, ERROR_BUFFER_OVERFLOW, ERROR_CANCELLED, ERROR_ELEVATION_REQUIRED,
            ERROR_INVALID_PARAMETER, ERROR_NOT_SUPPORTED, ERROR_NO_DATA, ERROR_WRITE_FAULT,
            WAIT_OBJECT_0,
        },
        NetworkManagement::IpHelper::*,
        Networking::WinSock::{AF_INET, AF_INET6, AF_UNSPEC, SOCKADDR_IN, SOCKADDR_IN6},
        System::{
            LibraryLoader::{GetModuleHandleW, GetProcAddress},
            Threading::{GetExitCodeProcess, WaitForSingleObject, INFINITE},
        },
        UI::{
            Shell::{
                ShellExecuteExW, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW,
            },
            WindowsAndMessaging::SW_HIDE,
        },
    },
};
use winreg::{enums::HKEY_LOCAL_MACHINE, RegKey};

use super::{AdapterScope, Change, DnsAdapter};
use crate::error::{Error, Result};

const WORKER: &str = "--dns-change";

pub(super) fn adapters(scope: AdapterScope) -> Result<Vec<DnsAdapter>> {
    let flags = GAA_FLAG_INCLUDE_ALL_INTERFACES
        | GAA_FLAG_SKIP_UNICAST
        | GAA_FLAG_SKIP_ANYCAST
        | GAA_FLAG_SKIP_MULTICAST;
    let mut buffer = vec![0u64; 2048];
    loop {
        let mut bytes = (buffer.len() * size_of::<u64>()) as u32;
        let head = buffer.as_mut_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
        let status =
            unsafe { GetAdaptersAddresses(AF_UNSPEC as u32, flags, ptr::null(), head, &mut bytes) };
        match status {
            0 => return read_adapters(head, scope),
            ERROR_NO_DATA => return Ok(Vec::new()),
            ERROR_BUFFER_OVERFLOW
                if bytes as usize > buffer.len() * size_of::<u64>() && bytes <= 1024 * 1024 =>
            {
                buffer.resize((bytes as usize).div_ceil(size_of::<u64>()), 0);
            }
            status => return Err(io::Error::from_raw_os_error(status as i32).into()),
        }
    }
}

fn read_adapters(
    mut head: *const IP_ADAPTER_ADDRESSES_LH,
    scope: AdapterScope,
) -> Result<Vec<DnsAdapter>> {
    let mut adapters = Vec::new();
    // Windows owns the linked list inside the caller's aligned buffer.
    while let Some(adapter) = unsafe { head.as_ref() } {
        head = adapter.Next;
        let mut row: MIB_IF_ROW2 = unsafe { mem::zeroed() };
        row.InterfaceLuid = adapter.Luid;
        // The first InterfaceAndOperStatusFlags bit is HardwareInterface.
        if unsafe { GetIfEntry2(&mut row) } != 0
            || row.InterfaceAndOperStatusFlags._bitfield & 1 == 0
        {
            continue;
        }
        let index = row.InterfaceIndex;
        let matches = match scope {
            AdapterScope::All => true,
            AdapterScope::Wifi => row.Type == IF_TYPE_IEEE80211,
            AdapterScope::Ethernet => row.Type == IF_TYPE_ETHERNET_CSMACD,
            AdapterScope::Adapter(selected) => index == selected,
        };
        if !matches {
            continue;
        }
        let end = row
            .Alias
            .iter()
            .position(|&n| n == 0)
            .unwrap_or(row.Alias.len());
        let guid = interface_id(row.InterfaceGuid).braced().to_string();
        let mut ipv4 = Vec::new();
        let mut ipv6 = Vec::new();
        let mut server = adapter.FirstDnsServerAddress;
        while let Some(item) = unsafe { server.as_ref() } {
            server = item.Next;
            let address = item.Address;
            let ip = address.lpSockaddr;
            if ip.is_null() || address.iSockaddrLength < size_of::<u16>() as i32 {
                continue;
            }
            match unsafe { (*ip).sa_family } {
                AF_INET if address.iSockaddrLength >= size_of::<SOCKADDR_IN>() as i32 => {
                    let bytes =
                        unsafe { (*ip.cast::<SOCKADDR_IN>()).sin_addr.S_un.S_addr }.to_ne_bytes();
                    ipv4.push(Ipv4Addr::from(bytes).to_string());
                }
                AF_INET6 if address.iSockaddrLength >= size_of::<SOCKADDR_IN6>() as i32 => {
                    let address = unsafe { &*ip.cast::<SOCKADDR_IN6>() };
                    let ip = Ipv6Addr::from(unsafe { address.sin6_addr.u.Byte });
                    let scope = unsafe { address.Anonymous.sin6_scope_id };
                    ipv6.push(if scope == 0 {
                        ip.to_string()
                    } else {
                        format!("{ip}%{scope}")
                    });
                }
                _ => {}
            }
        }
        adapters.push(DnsAdapter {
            index,
            name: String::from_utf16_lossy(&row.Alias[..end]),
            static4: static_addresses(&guid, false)?,
            static6: static_addresses(&guid, true)?,
            guid,
            ipv4,
            ipv6,
        });
    }
    Ok(adapters)
}

fn static_addresses(guid: &str, ipv6: bool) -> Result<Vec<IpAddr>> {
    let service = if ipv6 { "Tcpip6" } else { "Tcpip" };
    let path = format!(r"SYSTEM\CurrentControlSet\Services\{service}\Parameters\Interfaces\{guid}");
    let result = RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey(path)
        .and_then(|key| key.get_value::<String, _>("NameServer"));
    match result {
        Ok(value) => Ok(value
            .split(|c: char| c == ',' || c.is_whitespace())
            .filter_map(|token| token.parse::<IpAddr>().ok())
            .collect()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(error.into()),
    }
}

fn interface_id(guid: GUID) -> Uuid {
    Uuid::from_fields(guid.data1, guid.data2, guid.data3, &guid.data4)
}

fn encode_wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(Some(0)).collect()
}

pub(in crate::sys) fn write_dns(guid: Uuid, ipv6: bool, addresses: &[IpAddr]) -> u32 {
    // Resolve the API at use time so older Windows builds can still launch.
    type SetDns = unsafe extern "system" fn(GUID, *const DNS_INTERFACE_SETTINGS) -> u32;
    let module = unsafe { GetModuleHandleW(encode_wide("iphlpapi.dll").as_ptr()) };
    let symbol = if module.is_null() {
        None
    } else {
        unsafe { GetProcAddress(module, c"SetInterfaceDnsSettings".as_ptr().cast()) }
    };
    let Some(symbol) = symbol else {
        return ERROR_NOT_SUPPORTED;
    };
    let set_dns: SetDns = unsafe { mem::transmute(symbol) };
    let mut names = encode_wide(&address_list(addresses));
    let mut settings: DNS_INTERFACE_SETTINGS = unsafe { mem::zeroed() };
    settings.Version = DNS_INTERFACE_SETTINGS_VERSION1;
    settings.Flags = u64::from(DNS_SETTING_NAMESERVER | if ipv6 { DNS_SETTING_IPV6 } else { 0 });
    settings.NameServer = names.as_mut_ptr();
    let (data1, data2, data3, data4) = guid.as_fields();
    unsafe {
        set_dns(
            GUID {
                data1,
                data2,
                data3,
                data4: *data4,
            },
            &settings,
        )
    }
}

fn address_list(addresses: &[IpAddr]) -> String {
    addresses
        .iter()
        .map(IpAddr::to_string)
        .collect::<Vec<_>>()
        .join(",")
}

fn write_batch(ipv6: bool, changes: &[Change]) -> u32 {
    for (index, change) in changes.iter().enumerate() {
        let status = write_dns(change.guid, ipv6, &change.after);
        if status != 0 {
            let mut rollback_failed = false;
            for completed in changes[..index].iter().rev() {
                rollback_failed |= write_dns(completed.guid, ipv6, &completed.before) != 0;
            }
            return if rollback_failed {
                ERROR_WRITE_FAULT
            } else {
                status
            };
        }
    }
    0
}

pub(super) fn apply(ipv6: bool, changes: &[Change]) -> Result<()> {
    let status = if super::super::tun::is_admin() {
        write_batch(ipv6, changes)
    } else {
        let family = if ipv6 { 6 } else { 4 };
        let mut args = format!("{WORKER} {family}");
        for change in changes {
            args.push_str(&format!(
                " {}|{}|{}",
                change.guid,
                address_list(&change.before),
                address_list(&change.after)
            ));
        }
        elevate(&args)?
    };
    match status {
        0 => Ok(()),
        ERROR_CANCELLED => Err(Error::Other(
            "Windows DNS permission request was cancelled".into(),
        )),
        ERROR_NOT_SUPPORTED => Err(Error::Other(
            "Changing DNS requires Windows 10 version 2004 or later".into(),
        )),
        ERROR_WRITE_FAULT => Err(Error::Other(
            "Windows DNS changes could not be rolled back completely".into(),
        )),
        status => Err(io::Error::from_raw_os_error(status as i32).into()),
    }
}

fn elevate(arguments: &str) -> Result<u32> {
    let args = encode_wide(arguments);
    if args.len() > 30_000 {
        return Err(Error::Other(
            "Too many DNS settings for one operation".into(),
        ));
    }
    let exe: Vec<u16> = std::env::current_exe()?
        .as_os_str()
        .encode_wide()
        .chain(Some(0))
        .collect();
    let verb = encode_wide("runas");
    let mut info: SHELLEXECUTEINFOW = unsafe { mem::zeroed() };
    info.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
    info.fMask = SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC;
    info.lpFile = exe.as_ptr();
    info.lpVerb = verb.as_ptr();
    info.lpParameters = args.as_ptr();
    info.nShow = SW_HIDE;
    if unsafe { ShellExecuteExW(&mut info) } == 0 {
        return Ok(io::Error::last_os_error().raw_os_error().unwrap_or(1) as u32);
    }
    let mut status = 0;
    let waited = !info.hProcess.is_null()
        && unsafe { WaitForSingleObject(info.hProcess, INFINITE) } == WAIT_OBJECT_0;
    let read = waited && unsafe { GetExitCodeProcess(info.hProcess, &mut status) } != 0;
    let error = io::Error::last_os_error();
    if !info.hProcess.is_null() {
        unsafe { CloseHandle(info.hProcess) };
    }
    if read {
        Ok(status)
    } else {
        Err(error.into())
    }
}

pub(super) fn worker(mut args: impl Iterator<Item = String>) -> Option<u32> {
    if args.next().as_deref() != Some(WORKER) {
        return None;
    }
    let Some((ipv6, changes)) = parse_changes(args) else {
        return Some(ERROR_INVALID_PARAMETER);
    };
    if !super::super::tun::is_admin() {
        return Some(ERROR_ELEVATION_REQUIRED);
    }
    Some(write_batch(ipv6, &changes))
}

fn parse_changes(mut args: impl Iterator<Item = String>) -> Option<(bool, Vec<Change>)> {
    let ipv6 = match args.next()?.as_str() {
        "4" => false,
        "6" => true,
        _ => return None,
    };
    let parse = |text: &str| -> Option<Vec<IpAddr>> {
        if text.is_empty() {
            return Some(Vec::new());
        }
        text.split(',')
            .map(|value| {
                let address = value.parse::<IpAddr>().ok()?;
                (address.is_ipv6() == ipv6).then_some(address)
            })
            .collect()
    };
    let mut changes = Vec::<Change>::new();
    for arg in args {
        let mut fields = arg.split('|');
        let guid: Uuid = fields.next()?.parse().ok()?;
        let before = parse(fields.next()?)?;
        let after = parse(fields.next()?)?;
        if fields.next().is_some() || changes.iter().any(|change| change.guid == guid) {
            return None;
        }
        changes.push(Change {
            guid,
            before,
            after,
        });
    }
    (!changes.is_empty()).then_some((ipv6, changes))
}

pub(super) fn flush_cache() -> Result<()> {
    let root = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    let exe = std::path::PathBuf::from(root).join("System32/ipconfig.exe");
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let status = std::process::Command::new(exe)
        .creation_flags(CREATE_NO_WINDOW)
        .arg("/flushdns")
        .output()?
        .status;
    if status.success() {
        Ok(())
    } else {
        Err(Error::Other("Windows could not flush the DNS cache".into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_typed_dns_changes_cross_the_elevation_boundary() {
        let id = Uuid::nil();
        let input =
            |family: &str, value: &str| [family.to_owned(), format!("{id}|{value}")].into_iter();
        let (ipv6, changes) = parse_changes(input("4", "1.1.1.1|9.9.9.9,8.8.8.8")).unwrap();
        assert!(!ipv6);
        assert_eq!(address_list(&changes[0].after), "9.9.9.9,8.8.8.8");
        assert!(parse_changes(input("6", "|")).unwrap().1[0]
            .after
            .is_empty());
        assert!(parse_changes(input("6", "|1.1.1.1")).is_none());
        assert!(parse_changes(input("4", "|9.9.9.9|extra")).is_none());
    }
}
