//! WinINet proxy settings for the LAN and active dial-up/VPN connections.

use std::mem::size_of;
use std::ptr::{null, null_mut};

use serde::{Deserialize, Serialize};
use windows_sys::Win32::Foundation::GlobalFree;
use windows_sys::Win32::NetworkManagement::Rras::{RasEnumConnectionsW, RASCONNW};
use windows_sys::Win32::Networking::WinInet::*;

use crate::error::{Error, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ProxyMode {
    Set,
    Clear,
    Noset,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviousProxy {
    pub enabled: bool,
    pub server: Option<String>,
    pub override_list: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ConnectionProxy {
    connection: Option<String>,
    flags: u32,
    server: Option<String>,
    bypass: Option<String>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Backup {
    Current(Vec<ConnectionProxy>),
    Legacy(PreviousProxy),
}

pub const DEFAULT_BYPASS: &str = "localhost;127.*;10.*;172.16.*;172.17.*;172.18.*;172.19.*;\
172.20.*;172.21.*;172.22.*;172.23.*;172.24.*;172.25.*;172.26.*;172.27.*;172.28.*;172.29.*;\
172.30.*;172.31.*;192.168.*;<local>";

const BACKUP_FILE: &str = "proxy-backup.json";
const MODE_FLAGS: u32 =
    PROXY_TYPE_DIRECT | PROXY_TYPE_PROXY | PROXY_TYPE_AUTO_PROXY_URL | PROXY_TYPE_AUTO_DETECT;
static SAVED: parking_lot::Mutex<Vec<ConnectionProxy>> = parking_lot::Mutex::new(Vec::new());

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

fn active_connections() -> Result<Vec<Option<String>>> {
    const RAS_BUFFER_TOO_SMALL: u32 = 603;
    let mut entry: RASCONNW = unsafe { std::mem::zeroed() };
    entry.dwSize = size_of::<RASCONNW>() as u32;
    let mut connections = vec![entry];
    loop {
        let mut size = (connections.len() * size_of::<RASCONNW>()) as u32;
        let mut count = 0;
        let result =
            unsafe { RasEnumConnectionsW(connections.as_mut_ptr(), &mut size, &mut count) };
        match result {
            0 => {
                let mut names = vec![None]; // WinINet uses NULL for the LAN connection.
                for entry in connections.iter().take(count as usize) {
                    let end = entry
                        .szEntryName
                        .iter()
                        .position(|&character| character == 0)
                        .unwrap_or(entry.szEntryName.len());
                    let name = Some(String::from_utf16_lossy(&entry.szEntryName[..end]));
                    if end > 0 && !names.contains(&name) {
                        names.push(name);
                    }
                }
                return Ok(names);
            }
            RAS_BUFFER_TOO_SMALL => {
                let required = (size as usize).div_ceil(size_of::<RASCONNW>());
                if required <= connections.len() {
                    return Err(Error::Other(
                        "Windows returned an invalid RAS connection list size".into(),
                    ));
                }
                connections.resize(required, entry);
            }
            code => {
                return Err(Error::Other(format!(
                    "cannot enumerate Windows VPN connections: {code}"
                )))
            }
        }
    }
}

fn option_list(
    connection: &mut Option<Vec<u16>>,
    options: &mut [INTERNET_PER_CONN_OPTIONW],
) -> INTERNET_PER_CONN_OPTION_LISTW {
    INTERNET_PER_CONN_OPTION_LISTW {
        dwSize: size_of::<INTERNET_PER_CONN_OPTION_LISTW>() as u32,
        pszConnection: connection.as_mut().map_or(null_mut(), Vec::as_mut_ptr),
        dwOptionCount: options.len() as u32,
        dwOptionError: 0,
        pOptions: options.as_mut_ptr(),
    }
}

fn query(connection: Option<String>, flag_option: u32) -> Result<ConnectionProxy> {
    let mut name = connection.as_deref().map(wide);
    let mut options = [
        flag_option,
        INTERNET_PER_CONN_PROXY_SERVER,
        INTERNET_PER_CONN_PROXY_BYPASS,
    ]
    .map(|option| INTERNET_PER_CONN_OPTIONW {
        dwOption: option,
        Value: INTERNET_PER_CONN_OPTIONW_0 {
            pszValue: null_mut(),
        },
    });
    let mut list = option_list(&mut name, &mut options);
    let mut size = list.dwSize;
    let success = unsafe {
        InternetQueryOptionW(
            null(),
            INTERNET_OPTION_PER_CONNECTION_OPTION,
            (&mut list as *mut INTERNET_PER_CONN_OPTION_LISTW).cast(),
            &mut size,
        )
    };
    let error = (success == 0).then(std::io::Error::last_os_error);
    let [flags, server, bypass] = options;
    let server = unsafe { take_wininet_string(server.Value.pszValue) };
    let bypass = unsafe { take_wininet_string(bypass.Value.pszValue) };
    if let Some(error) = error {
        return Err(Error::Other(format!(
            "cannot read Windows proxy settings: {error}"
        )));
    }
    Ok(ConnectionProxy {
        connection,
        flags: unsafe { flags.Value.dwValue },
        server,
        bypass,
    })
}

// WinINet allocates queried strings with GlobalAlloc, including on partial failure.
unsafe fn take_wininet_string(value: *mut u16) -> Option<String> {
    if value.is_null() {
        return None;
    }
    let length = (0..)
        .find(|&offset| unsafe { *value.add(offset) == 0 })
        .unwrap();
    let text = String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(value, length) });
    unsafe { GlobalFree(value.cast()) };
    (!text.is_empty()).then_some(text)
}

fn read(connection: Option<String>) -> Result<ConnectionProxy> {
    query(connection.clone(), INTERNET_PER_CONN_FLAGS_UI)
        .or_else(|_| query(connection, INTERNET_PER_CONN_FLAGS))
}

fn write(settings: &ConnectionProxy) -> Result<()> {
    let mut name = settings.connection.as_deref().map(wide);
    let mut server = wide(settings.server.as_deref().unwrap_or_default());
    let mut bypass = wide(settings.bypass.as_deref().unwrap_or_default());
    let mut options = [
        INTERNET_PER_CONN_OPTIONW {
            dwOption: INTERNET_PER_CONN_PROXY_SERVER,
            Value: INTERNET_PER_CONN_OPTIONW_0 {
                pszValue: server.as_mut_ptr(),
            },
        },
        INTERNET_PER_CONN_OPTIONW {
            dwOption: INTERNET_PER_CONN_PROXY_BYPASS,
            Value: INTERNET_PER_CONN_OPTIONW_0 {
                pszValue: bypass.as_mut_ptr(),
            },
        },
        INTERNET_PER_CONN_OPTIONW {
            dwOption: INTERNET_PER_CONN_FLAGS,
            Value: INTERNET_PER_CONN_OPTIONW_0 {
                dwValue: settings.flags,
            },
        },
    ];
    let list = option_list(&mut name, &mut options);
    let success = unsafe {
        InternetSetOptionW(
            null(),
            INTERNET_OPTION_PER_CONNECTION_OPTION,
            (&list as *const INTERNET_PER_CONN_OPTION_LISTW).cast(),
            list.dwSize,
        )
    };
    if success == 0 {
        return Err(Error::Other(format!(
            "cannot apply Windows proxy settings: {}",
            std::io::Error::last_os_error()
        )));
    }
    Ok(())
}

fn notify_changed() {
    for option in [
        INTERNET_OPTION_SETTINGS_CHANGED,
        INTERNET_OPTION_REFRESH,
        INTERNET_OPTION_PROXY_SETTINGS_CHANGED,
    ] {
        unsafe { InternetSetOptionW(null(), option, null(), 0) };
    }
}

pub fn read_current() -> Result<PreviousProxy> {
    let settings = read(None)?;
    Ok(PreviousProxy {
        enabled: settings.flags & PROXY_TYPE_PROXY != 0,
        server: settings.server,
        override_list: settings.bypass,
    })
}

pub fn server_string(http_port: Option<u16>) -> Option<String> {
    http_port.map(|port| format!("127.0.0.1:{port}"))
}

pub fn apply(mode: ProxyMode, http_port: Option<u16>) -> Result<()> {
    let manual_server = match mode {
        ProxyMode::Noset => return revert(),
        ProxyMode::Clear => None,
        ProxyMode::Set => Some(
            server_string(http_port)
                .ok_or_else(|| Error::Other("the connection exposes no HTTP proxy port".into()))?,
        ),
    };

    let mut saved = SAVED.lock();
    let current = active_connections()?
        .into_iter()
        .map(read)
        .collect::<Result<Vec<_>>>()?;
    let mut snapshot = saved.clone();
    for settings in &current {
        if !snapshot
            .iter()
            .any(|entry| entry.connection == settings.connection)
        {
            snapshot.push(settings.clone());
        }
    }
    if snapshot.len() != saved.len() {
        crate::storage::save(BACKUP_FILE, &snapshot)?;
        *saved = snapshot;
    }

    let result = current.iter().try_for_each(|settings| {
        let mut desired = settings.clone();
        desired.flags = PROXY_TYPE_DIRECT;
        if let Some(server) = &manual_server {
            desired.flags |= PROXY_TYPE_PROXY;
            desired.server = Some(server.clone());
            desired.bypass = Some(DEFAULT_BYPASS.into());
        }
        write(&desired)?;
        let applied = read(desired.connection.clone())?;
        if applied.flags & MODE_FLAGS != desired.flags
            || (manual_server.is_some() && applied.server != desired.server)
        {
            return Err(Error::Other(
                "Windows did not activate the requested proxy mode".into(),
            ));
        }
        Ok(())
    });
    if result.is_err() {
        let _ = restore_all(&current);
    }
    notify_changed();
    result
}

fn restore_all(previous: &[ConnectionProxy]) -> Result<()> {
    let mut result = Ok(());
    for settings in previous {
        result = result.and(write(settings));
    }
    notify_changed();
    result
}

fn remove_backup() -> Result<()> {
    match std::fs::remove_file(crate::storage::data_dir().join(BACKUP_FILE)) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into()),
    }
}

pub fn revert() -> Result<()> {
    let mut saved = SAVED.lock();
    if !saved.is_empty() {
        restore_all(&saved)?;
        remove_backup()?;
        saved.clear();
    }
    Ok(())
}

pub fn recover_after_crash() -> Result<()> {
    let Some(backup) = crate::storage::load::<Option<Backup>>(BACKUP_FILE)? else {
        return Ok(());
    };
    match backup {
        Backup::Current(snapshot) => {
            *SAVED.lock() = snapshot;
            revert()
        }
        Backup::Legacy(previous) => {
            let mut settings = read(None)?;
            settings.flags &= !PROXY_TYPE_PROXY;
            if previous.enabled {
                settings.flags |= PROXY_TYPE_PROXY;
            }
            settings.server = previous.server;
            settings.bypass = previous.override_list;
            restore_all(&[settings])?;
            remove_backup()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proxies_http_and_https_using_one_http_endpoint() {
        assert_eq!(
            server_string(Some(10809)).as_deref(),
            Some("127.0.0.1:10809")
        );
        assert_eq!(server_string(None), None);
        assert!(DEFAULT_BYPASS.contains("127.*"));
    }

    #[test]
    fn windows_can_read_the_active_proxy_profiles() {
        for connection in active_connections().unwrap() {
            read(connection).unwrap();
        }
    }

    #[test]
    fn modes_serialize_as_the_ui_expects() {
        assert_eq!(
            serde_json::to_string(&ProxyMode::Noset).unwrap(),
            "\"noset\""
        );
    }
}
