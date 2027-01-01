//! Companion browser extension installer for BterNet Proxy Switcher.
//!
//! Downloads the latest Chrome/Chromium or Firefox package from
//! `Hajiyor/bternet-proxy-extension`, extracts it to `%LOCALAPPDATA%\BterNet\extension\`,
//! copies the folder path to clipboard, reveals it in Explorer, and opens the
//! target browser's extensions page so installation takes one click.

use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::error::{Error, Result};
use crate::net::http;

pub const EXT_REPO_URL: &str = "https://github.com/Hajiyor/bternet-proxy-extension";
pub const EXT_CHROME_ZIP_URL: &str =
    "https://github.com/Hajiyor/bternet-proxy-extension/releases/latest/download/BterNet-Proxy-Chrome.zip";
pub const EXT_FIREFOX_ZIP_URL: &str =
    "https://github.com/Hajiyor/bternet-proxy-extension/releases/latest/download/BterNet-Proxy-Firefox.zip";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrowserKind {
    Chrome,
    Edge,
    Brave,
    Opera,
    Vivaldi,
    Firefox,
}

#[derive(Debug, Clone)]
pub struct DetectedBrowser {
    pub kind: BrowserKind,
    pub name: &'static str,
    pub exe_path: PathBuf,
    pub is_firefox: bool,
    pub extensions_url: &'static str,
}

/// Scans standard Windows installation directories for supported browsers.
pub fn detect_installed_browsers() -> Vec<DetectedBrowser> {
    let pf = std::env::var("ProgramFiles").unwrap_or_else(|_| r"C:\Program Files".into());
    let pf86 =
        std::env::var("ProgramFiles(x86)").unwrap_or_else(|_| r"C:\Program Files (x86)".into());
    let local = std::env::var("LOCALAPPDATA").unwrap_or_default();

    let candidates: &[(BrowserKind, &'static str, bool, &'static str, &[String])] = &[
        (
            BrowserKind::Chrome,
            "Google Chrome",
            false,
            "chrome://extensions",
            &[
                format!(r"{pf}\Google\Chrome\Application\chrome.exe"),
                format!(r"{pf86}\Google\Chrome\Application\chrome.exe"),
                format!(r"{local}\Google\Chrome\Application\chrome.exe"),
            ],
        ),
        (
            BrowserKind::Edge,
            "Microsoft Edge",
            false,
            "edge://extensions",
            &[
                format!(r"{pf86}\Microsoft\Edge\Application\msedge.exe"),
                format!(r"{pf}\Microsoft\Edge\Application\msedge.exe"),
            ],
        ),
        (
            BrowserKind::Brave,
            "Brave",
            false,
            "brave://extensions",
            &[
                format!(r"{pf}\BraveSoftware\Brave-Browser\Application\brave.exe"),
                format!(r"{pf86}\BraveSoftware\Brave-Browser\Application\brave.exe"),
                format!(r"{local}\BraveSoftware\Brave-Browser\Application\brave.exe"),
            ],
        ),
        (
            BrowserKind::Firefox,
            "Mozilla Firefox",
            true,
            "about:debugging#/runtime/this-firefox",
            &[
                format!(r"{pf}\Mozilla Firefox\firefox.exe"),
                format!(r"{pf86}\Mozilla Firefox\firefox.exe"),
            ],
        ),
        (
            BrowserKind::Opera,
            "Opera",
            false,
            "opera://extensions",
            &[
                format!(r"{local}\Programs\Opera\opera.exe"),
                format!(r"{local}\Programs\Opera GX\opera.exe"),
                format!(r"{pf}\Opera\opera.exe"),
            ],
        ),
        (
            BrowserKind::Vivaldi,
            "Vivaldi",
            false,
            "vivaldi://extensions",
            &[
                format!(r"{local}\Vivaldi\Application\vivaldi.exe"),
                format!(r"{pf}\Vivaldi\Application\vivaldi.exe"),
            ],
        ),
    ];

    let mut found = Vec::new();
    for &(kind, name, is_firefox, extensions_url, paths) in candidates {
        if let Some(exe) = paths.iter().map(PathBuf::from).find(|p| p.is_file()) {
            found.push(DetectedBrowser {
                kind,
                name,
                exe_path: exe,
                is_firefox,
                extensions_url,
            });
        }
    }
    found
}

/// Returns `%LOCALAPPDATA%\BterNet\extension\chrome` or `...\firefox`.
pub fn extension_dir(is_firefox: bool) -> PathBuf {
    let base = std::env::var("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|_| std::env::temp_dir())
        .join("BterNet")
        .join("extension");
    base.join(if is_firefox { "firefox" } else { "chrome" })
}

pub fn is_extension_downloaded(is_firefox: bool) -> bool {
    extension_dir(is_firefox).join("manifest.json").is_file()
}

/// Downloads the latest extension ZIP from GitHub Releases (trying direct first,
/// then falling back to the active local proxy if provided) and extracts it.
pub async fn download_and_extract(is_firefox: bool, socks_port: Option<u16>) -> Result<PathBuf> {
    let url = if is_firefox {
        EXT_FIREFOX_ZIP_URL
    } else {
        EXT_CHROME_ZIP_URL
    };

    let bytes = fetch_zip_bytes(url, socks_port).await?;
    let target_dir = extension_dir(is_firefox);
    let zip_path = target_dir
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join(if is_firefox {
            "BterNet-Proxy-Firefox.zip"
        } else {
            "BterNet-Proxy-Chrome.zip"
        });

    if let Some(parent) = zip_path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| Error::Other(e.to_string()))?;
    }
    std::fs::write(&zip_path, &bytes).map_err(|e| Error::Other(e.to_string()))?;

    if target_dir.exists() {
        let _ = std::fs::remove_dir_all(&target_dir);
    }
    std::fs::create_dir_all(&target_dir).map_err(|e| Error::Other(e.to_string()))?;

    extract_zip(&zip_path, &target_dir)?;
    Ok(target_dir)
}

async fn fetch_zip_bytes(url: &str, socks_port: Option<u16>) -> Result<Vec<u8>> {
    // 1) Try direct first
    let direct_res = async {
        let client = http::client(
            Duration::from_secs(20),
            None,
            false,
            reqwest::redirect::Policy::limited(10),
        )?;
        let resp = client.get(url).send().await.map_err(http::http_error)?;
        if !resp.status().is_success() {
            return Err(Error::Other(format!("HTTP {}", resp.status())));
        }
        Ok::<Vec<u8>, Error>(resp.bytes().await.map_err(http::http_error)?.to_vec())
    }
    .await;

    if direct_res.is_ok() {
        return direct_res;
    }

    // 2) Fallback to active proxy if available
    if let Some(port) = socks_port {
        let client = http::client(
            Duration::from_secs(25),
            Some(port),
            false,
            reqwest::redirect::Policy::limited(10),
        )?;
        let resp = client.get(url).send().await.map_err(http::http_error)?;
        if !resp.status().is_success() {
            return Err(Error::Other(format!("HTTP {}", resp.status())));
        }
        return Ok(resp.bytes().await.map_err(http::http_error)?.to_vec());
    }

    direct_res
}

fn extract_zip(zip_path: &Path, dest_dir: &Path) -> Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let z = zip_path.to_string_lossy().replace('\'', "''");
        let d = dest_dir.to_string_lossy().replace('\'', "''");
        let ps = format!(
            "Add-Type -AssemblyName System.IO.Compression.FileSystem; [System.IO.Compression.ZipFile]::ExtractToDirectory('{z}', '{d}')"
        );
        let out = std::process::Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command", &ps])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|e| Error::Other(format!("extract failed: {e}")))?;
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr);
            return Err(Error::Other(format!("extract failed: {err}")));
        }
    }
    Ok(())
}

/// Copies the extracted extension directory to clipboard, opens Explorer on it,
/// and launches the chosen browser directly to its extensions page.
pub fn launch_browser_install(browser: &DetectedBrowser, ext_dir: &Path) -> Result<()> {
    let copy_target = if browser.is_firefox {
        ext_dir.join("manifest.json")
    } else {
        ext_dir.to_path_buf()
    };
    let _ = clipboard_win::set_clipboard_string(&copy_target.to_string_lossy());

    #[cfg(windows)]
    {
        // Reveal folder / manifest in Explorer
        if browser.is_firefox {
            let _ = std::process::Command::new("explorer.exe")
                .arg(format!("/select,{}", copy_target.to_string_lossy()))
                .spawn();
        } else {
            let _ = std::process::Command::new("explorer.exe")
                .arg(ext_dir)
                .spawn();
        }

        // Open browser directly to its extensions / debugging page
        let _ = std::process::Command::new(&browser.exe_path)
            .arg(browser.extensions_url)
            .spawn();
    }

    Ok(())
}

pub fn open_extension_folder(is_firefox: bool) {
    let dir = extension_dir(is_firefox);
    let _ = std::fs::create_dir_all(&dir);
    #[cfg(windows)]
    {
        let _ = std::process::Command::new("explorer.exe").arg(&dir).spawn();
    }
}
