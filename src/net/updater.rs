//! Self-updater backed by GitHub Releases (`Hajiyor/bternet`).
//!
//! Supports both Inno Setup installations (`unins000.exe` next to `BterNet.exe`)
//! and portable `.zip` / `.exe` distributions, optional SHA-256 verification,
//! and routing through the active BterNet SOCKS proxy when connected.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::error::{Error, Result};
use crate::net::http;

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const REPO_RELEASES_API: &str =
    "https://api.github.com/repos/Hajiyor/bternet/releases?per_page=10";
pub const REPO_RELEASES_URL: &str = "https://github.com/Hajiyor/bternet/releases";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallKind {
    Installer,
    Portable,
}

#[derive(Debug, Clone)]
pub struct UpdateAsset {
    pub name: String,
    pub download_url: String,
    pub size: u64,
    pub is_installer: bool,
    pub is_zip: bool,
}

#[derive(Debug, Clone)]
pub struct UpdateInfo {
    pub version: String,
    pub tag: String,
    pub title: String,
    pub notes: String,
    pub html_url: String,
    pub is_prerelease: bool,
    pub asset: Option<UpdateAsset>,
    pub checksums_url: Option<String>,
}

#[derive(Debug, Clone)]
pub enum UpdateCheckOutcome {
    UpToDate(String),
    Available(UpdateInfo),
}

#[derive(Debug, Deserialize)]
struct GhRelease {
    tag_name: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    body: Option<String>,
    html_url: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

#[derive(Debug, Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
}

/// Detects whether the running binary was installed by Inno Setup (`unins000.exe`
/// present in the same folder) or is running in portable mode.
pub fn detect_install_kind() -> InstallKind {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            if dir.join("unins000.exe").exists() {
                return InstallKind::Installer;
            }
        }
    }
    InstallKind::Portable
}

fn parse_version(raw: &str) -> Option<semver::Version> {
    let trimmed = raw.trim().trim_start_matches(['v', 'V']);
    semver::Version::parse(trimmed).ok()
}

fn is_installer_name(lower: &str) -> bool {
    lower.ends_with(".exe") && (lower.contains("setup") || lower.contains("installer"))
}

fn is_portable_exe_name(lower: &str) -> bool {
    lower.ends_with(".exe") && !is_installer_name(lower)
}

fn is_checksum_name(lower: &str) -> bool {
    lower.contains("sha256") || lower.contains("checksum")
}

fn pick_asset(assets: &[GhAsset], kind: InstallKind) -> (Option<UpdateAsset>, Option<String>) {
    let checksums_url = assets
        .iter()
        .find(|a| is_checksum_name(&a.name.to_ascii_lowercase()))
        .map(|a| a.browser_download_url.clone());

    let installer = assets
        .iter()
        .find(|a| is_installer_name(&a.name.to_ascii_lowercase()));

    let portable_zip = assets
        .iter()
        .find(|a| {
            let l = a.name.to_ascii_lowercase();
            l.ends_with(".zip") && (l.contains("win") || l.contains("portable") || l.contains("x64"))
        })
        .or_else(|| {
            assets
                .iter()
                .find(|a| a.name.to_ascii_lowercase().ends_with(".zip"))
        });

    let portable_exe = assets
        .iter()
        .find(|a| is_portable_exe_name(&a.name.to_ascii_lowercase()));

    let chosen = match kind {
        InstallKind::Installer => installer.or(portable_zip).or(portable_exe),
        InstallKind::Portable => portable_zip.or(portable_exe).or(installer),
    };

    let asset = chosen.map(|a| {
        let lower = a.name.to_ascii_lowercase();
        UpdateAsset {
            name: a.name.clone(),
            download_url: a.browser_download_url.clone(),
            size: a.size,
            is_installer: is_installer_name(&lower),
            is_zip: lower.ends_with(".zip"),
        }
    });

    (asset, checksums_url)
}

/// Checks GitHub Releases for a newer version than `CURRENT_VERSION`.
pub async fn check_for_updates(socks: Option<u16>) -> Result<UpdateCheckOutcome> {
    let current = parse_version(CURRENT_VERSION)
        .unwrap_or_else(|| semver::Version::new(0, 0, 0));
    let client = http::client(
        Duration::from_secs(20),
        socks,
        socks.is_none(),
        reqwest::redirect::Policy::limited(5),
    )?;

    let resp = client
        .get(REPO_RELEASES_API)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(http::http_error)?;

    if !resp.status().is_success() {
        return Err(Error::Other(format!(
            "GitHub API returned HTTP {}",
            resp.status().as_u16()
        )));
    }

    let body = resp.text().await.map_err(http::http_error)?;
    let releases: Vec<GhRelease> =
        serde_json::from_str(&body).map_err(|e| Error::Other(format!("Invalid GitHub JSON: {e}")))?;
    let kind = detect_install_kind();

    let mut best: Option<(semver::Version, GhRelease)> = None;
    for rel in releases {
        if rel.draft {
            continue;
        }
        let Some(ver) = parse_version(&rel.tag_name) else {
            continue;
        };
        if best.as_ref().is_none_or(|(b, _)| ver > *b) {
            best = Some((ver, rel));
        }
    }

    let Some((latest_ver, rel)) = best else {
        return Ok(UpdateCheckOutcome::UpToDate(CURRENT_VERSION.to_owned()));
    };

    if latest_ver <= current {
        return Ok(UpdateCheckOutcome::UpToDate(CURRENT_VERSION.to_owned()));
    }

    let (asset, checksums_url) = pick_asset(&rel.assets, kind);
    let notes = rel
        .body
        .unwrap_or_default()
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .take(4)
        .collect::<Vec<_>>()
        .join("\n");

    let title = rel
        .name
        .filter(|n| !n.trim().is_empty())
        .unwrap_or_else(|| rel.tag_name.clone());

    Ok(UpdateCheckOutcome::Available(UpdateInfo {
        version: latest_ver.to_string(),
        tag: rel.tag_name,
        title,
        notes,
        html_url: rel.html_url,
        is_prerelease: rel.prerelease,
        asset,
        checksums_url,
    }))
}

fn sanitize_filename(name: &str) -> String {
    let base = Path::new(name)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("BterNet-Update.bin");
    base.chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
        .collect()
}

fn expected_sha256(checksums_text: &str, asset_name: &str) -> Option<String> {
    let target = asset_name.to_ascii_lowercase();
    for line in checksums_text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let Some(hash) = parts.next() else {
            continue;
        };
        let Some(file_part) = parts.next() else {
            continue;
        };
        let cleaned = file_part.trim_start_matches('*').to_ascii_lowercase();
        let fname = Path::new(&cleaned)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(&cleaned);
        if fname == target && hash.len() == 64 && hash.chars().all(|c| c.is_ascii_hexdigit()) {
            return Some(hash.to_ascii_lowercase());
        }
    }
    None
}

/// Downloads the update asset into `%TEMP%\BterNet-Update\` with streaming progress
/// callbacks (`downloaded_bytes`, `total_bytes`) and verifies SHA-256 if a checksum
/// file was published alongside the release.
pub async fn download_update_with_progress<F>(
    info: &UpdateInfo,
    socks: Option<u16>,
    mut on_progress: F,
) -> Result<(PathBuf, UpdateAsset)>
where
    F: FnMut(u64, u64) + Send,
{
    let asset = info
        .asset
        .clone()
        .ok_or_else(|| Error::Other("No compatible Windows asset found in this release.".into()))?;

    let client = http::client(
        Duration::from_secs(300),
        socks,
        socks.is_none(),
        reqwest::redirect::Policy::limited(10),
    )?;

    let mut resp = client
        .get(&asset.download_url)
        .send()
        .await
        .map_err(http::http_error)?;

    if !resp.status().is_success() {
        return Err(Error::Other(format!(
            "Download failed with HTTP {}",
            resp.status().as_u16()
        )));
    }

    let total = resp.content_length().unwrap_or(asset.size);
    let mut bytes: Vec<u8> = if total > 0 && total < 256 * 1024 * 1024 {
        Vec::with_capacity(total as usize)
    } else {
        Vec::new()
    };

    let mut downloaded: u64 = 0;
    let mut last_emit = std::time::Instant::now() - Duration::from_secs(1);
    on_progress(0, total);

    while let Some(chunk) = resp.chunk().await.map_err(http::http_error)? {
        bytes.extend_from_slice(&chunk);
        downloaded = bytes.len() as u64;
        if last_emit.elapsed() >= Duration::from_millis(60) || (total > 0 && downloaded >= total) {
            on_progress(downloaded, total);
            last_emit = std::time::Instant::now();
        }
    }

    if bytes.is_empty() {
        return Err(Error::Other("Downloaded update file is empty.".into()));
    }
    on_progress(downloaded, total.max(downloaded));

    // Optional SHA-256 verification when a checksums file exists in the release.
    if let Some(cs_url) = &info.checksums_url {
        if let Ok(cs_resp) = client.get(cs_url).send().await {
            if cs_resp.status().is_success() {
                if let Ok(cs_text) = cs_resp.text().await {
                    if let Some(expected) = expected_sha256(&cs_text, &asset.name) {
                        let actual = format!("{:x}", Sha256::digest(&bytes));
                        if actual != expected {
                            return Err(Error::Other(
                                "SHA-256 checksum mismatch for downloaded update.".into(),
                            ));
                        }
                    }
                }
            }
        }
    }

    let update_dir = std::env::temp_dir().join("BterNet-Update");
    let _ = std::fs::create_dir_all(&update_dir);
    let dest = update_dir.join(sanitize_filename(&asset.name));
    std::fs::write(&dest, &bytes).map_err(|e| Error::Other(format!("Failed to write update: {e}")))?;

    Ok((dest, asset))
}

#[cfg(windows)]
fn ps_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

/// Spawns a detached Windows updater helper that waits for the current BterNet
/// process to exit, installs/replaces the app, and relaunches BterNet.
#[cfg(windows)]
pub fn launch_apply_helper(downloaded_path: &Path, asset: &UpdateAsset) -> Result<()> {
    use std::os::windows::process::CommandExt;

    let current_exe = std::env::current_exe()
        .map_err(|e| Error::Other(format!("Cannot locate current executable: {e}")))?;
    let install_dir = current_exe
        .parent()
        .ok_or_else(|| Error::Other("Cannot locate executable directory.".into()))?;
    let pid = std::process::id();

    let exe_str = ps_quote(&current_exe.to_string_lossy());
    let dir_str = ps_quote(&install_dir.to_string_lossy());
    let dl_str = ps_quote(&downloaded_path.to_string_lossy());

    let script = if asset.is_installer {
        format!(
            "$ErrorActionPreference='SilentlyContinue'; \
             Wait-Process -Id {pid} -Timeout 20; \
             Start-Sleep -Milliseconds 400; \
             $p = Start-Process -FilePath {dl_str} -ArgumentList '/SILENT','/CLOSEAPPLICATIONS','/NORESTART' -Wait -PassThru; \
             if ($p -and $p.ExitCode -eq 0 -and (Test-Path -LiteralPath {exe_str})) {{ \
               Start-Process -FilePath {exe_str} -ArgumentList '--updated' \
             }}"
        )
    } else if asset.is_zip {
        let stage_dir = std::env::temp_dir().join(format!("BterNet-Stage-{pid}"));
        let stage_str = ps_quote(&stage_dir.to_string_lossy());
        format!(
            "$ErrorActionPreference='Stop'; \
             Wait-Process -Id {pid} -Timeout 20 -ErrorAction SilentlyContinue; \
             Start-Sleep -Milliseconds 500; \
             if (Test-Path -LiteralPath {stage_str}) {{ Remove-Item -LiteralPath {stage_str} -Recurse -Force }}; \
             Expand-Archive -LiteralPath {dl_str} -DestinationPath {stage_str} -Force; \
             $found = Get-ChildItem -LiteralPath {stage_str} -Filter 'BterNet.exe' -Recurse | Select-Object -First 1; \
             if (-not $found) {{ $found = Get-ChildItem -LiteralPath {stage_str} -Filter 'betrnet-native.exe' -Recurse | Select-Object -First 1 }}; \
             $src = if ($found) {{ $found.DirectoryName }} else {{ {stage_str} }}; \
             Copy-Item -Path (Join-Path $src '*') -Destination {dir_str} -Recurse -Force; \
             Remove-Item -LiteralPath {stage_str} -Recurse -Force -ErrorAction SilentlyContinue; \
             Remove-Item -LiteralPath {dl_str} -Force -ErrorAction SilentlyContinue; \
             Start-Process -FilePath {exe_str} -ArgumentList '--updated'"
        )
    } else {
        format!(
            "$ErrorActionPreference='Stop'; \
             Wait-Process -Id {pid} -Timeout 20 -ErrorAction SilentlyContinue; \
             Start-Sleep -Milliseconds 500; \
             Move-Item -LiteralPath {dl_str} -Destination {exe_str} -Force; \
             Start-Process -FilePath {exe_str} -ArgumentList '--updated'"
        )
    };

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const DETACHED_PROCESS: u32 = 0x0000_0008;

    std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-WindowStyle", "Hidden", "-Command", &script])
        .creation_flags(CREATE_NO_WINDOW | DETACHED_PROCESS)
        .spawn()
        .map_err(|e| Error::Other(format!("Failed to launch updater helper: {e}")))?;

    Ok(())
}

#[cfg(not(windows))]
pub fn launch_apply_helper(_downloaded_path: &Path, _asset: &UpdateAsset) -> Result<()> {
    Err(Error::Other("Self-update is only supported on Windows.".into()))
}
