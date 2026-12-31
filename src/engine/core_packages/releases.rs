use std::{
    io::{Read, Seek, SeekFrom},
    path::Path,
    time::Duration,
};

use serde::Deserialize;

use super::{
    ps_path, publish, receipt, sha256_file, system32, verify, verify_hash, version_dir, Receipt,
};
use crate::{
    engine::{binaries::BinaryManager, process, EngineId},
    error::{Error, Result},
};

const MAX_PACKAGE: usize = 160 * 1024 * 1024;

fn repositories(id: EngineId) -> &'static [&'static str] {
    match id {
        EngineId::Xray => &["XTLS/Xray-core"],
        EngineId::SingBox => &["SagerNet/sing-box"],
        EngineId::Zurvan => &["Zurvan-Core/Zurvan"],
        EngineId::MasterDns => &["masterking32/MasterDnsVPN"],
        EngineId::VayDns => &["net2share/vaydns"],
        EngineId::Slipstream => &["Mygod/slipstream-rust", "SireJeff/slipstreamGUI"],
        _ => &[],
    }
}

fn winget_package(id: EngineId) -> Option<&'static str> {
    match id {
        EngineId::WireGuard => Some("WireGuard.WireGuard"),
        EngineId::OpenVpn => Some("OpenVPNTechnologies.OpenVPN"),
        _ => None,
    }
}

pub fn system_managed(id: EngineId) -> bool {
    winget_package(id).is_some() || id == EngineId::Ssh
}

pub fn supported(id: EngineId) -> bool {
    system_managed(id) || id == EngineId::Dnstt || !repositories(id).is_empty()
}

#[derive(Deserialize)]
struct GithubRelease {
    tag_name: String,
    assets: Vec<GithubAsset>,
}

#[derive(Deserialize)]
struct GithubAsset {
    name: String,
    browser_download_url: String,
    digest: Option<String>,
}

struct Package {
    version: String,
    url: String,
    hash: String,
    zip: bool,
}

fn expected_asset(id: EngineId, name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    match id {
        EngineId::Xray => name == "xray-windows-64.zip",
        EngineId::SingBox => {
            name.starts_with("sing-box-")
                && name.ends_with("-windows-amd64.zip")
                && !name.contains("legacy")
        }
        EngineId::Zurvan => matches!(
            name.as_str(),
            "zurvan-windows-amd64.zip"
                | "zurvan-windows-x86_64.zip"
                | "zurvan-windows-amd64.exe"
                | "zurvan-windows-x86_64.exe"
        ),
        EngineId::MasterDns => name == "masterdnsvpn_client_windows_amd64.zip",
        EngineId::VayDns => matches!(
            name.as_str(),
            "vaydns-client-windows-amd64.exe" | "vaydns-client-windows-amd64.zip"
        ),
        EngineId::Slipstream => matches!(
            name.as_str(),
            "slipstream-client-windows-amd64.exe"
                | "slipstream-client-windows-amd64.zip"
                | "slipstream-client-x86_64-pc-windows-msvc.zip"
        ),
        _ => false,
    }
}

fn trusted_redirects() -> reqwest::redirect::Policy {
    reqwest::redirect::Policy::custom(|attempt| {
        let url = attempt.url();
        if attempt.previous().len() > 4 || url.scheme() != "https" {
            return attempt.stop();
        }
        match url.host_str() {
            Some(
                "github.com"
                | "release-assets.githubusercontent.com"
                | "objects.githubusercontent.com"
                | "dnstt.network"
                | "dnstt-server-client.s3.amazonaws.com",
            ) => attempt.follow(),
            _ => attempt.stop(),
        }
    })
}

fn valid_digest(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

async fn package(client: &reqwest::Client, id: EngineId) -> Result<Package> {
    if id == EngineId::Dnstt {
        const NAME: &str = "dnstt-client-windows-amd64.exe";
        let sums = bytes(client, "https://dnstt.network/SHA256SUMS", 64 * 1024).await?;
        let sums = String::from_utf8(sums)
            .map_err(|_| Error::Other("Invalid DNSTT checksum list".into()))?;
        let hash = sums
            .lines()
            .find_map(|line| {
                let mut parts = line.split_whitespace();
                let hash = parts.next()?;
                (parts.next()?.trim_start_matches('*') == NAME && valid_digest(hash))
                    .then(|| hash.to_owned())
            })
            .ok_or_else(|| {
                Error::Other("The DNSTT Windows package has no published SHA-256".into())
            })?;
        return Ok(Package {
            version: format!("SHA256 {}", &hash[..12]),
            url: format!("https://dnstt.network/{NAME}"),
            hash,
            zip: false,
        });
    }
    let mut failure = None;
    for &repo in repositories(id) {
        match github_package(client, id, repo).await {
            Ok(package) => return Ok(package),
            Err(error) => failure = Some(error),
        }
    }
    Err(failure.unwrap_or_else(|| Error::Other("No compatible published core package".into())))
}

async fn github_package(client: &reqwest::Client, id: EngineId, repo: &str) -> Result<Package> {
    let metadata = bytes(
        client,
        &format!("https://api.github.com/repos/{repo}/releases/latest"),
        2 * 1024 * 1024,
    )
    .await?;
    let release: GithubRelease = serde_json::from_slice(&metadata)?;
    let asset = release
        .assets
        .iter()
        .find(|asset| expected_asset(id, &asset.name))
        .ok_or_else(|| {
            Error::Other(format!(
                "{repo} has no Windows x64 client in its latest release"
            ))
        })?;
    let url = release_url(repo, asset)?;
    let hash = if let Some(hash) = asset
        .digest
        .as_deref()
        .and_then(|digest| digest.strip_prefix("sha256:"))
        .filter(|digest| valid_digest(digest))
    {
        hash.to_owned()
    } else {
        published_digest(client, repo, asset, &release.assets).await?
    };
    Ok(Package {
        version: release.tag_name,
        url: url.to_string(),
        hash,
        zip: asset.name.ends_with(".zip"),
    })
}

fn release_url(repo: &str, asset: &GithubAsset) -> Result<reqwest::Url> {
    let prefix = format!("https://github.com/{repo}/releases/download/");
    let url = reqwest::Url::parse(&asset.browser_download_url)
        .map_err(|_| Error::Other("Invalid release URL".into()))?;
    if url
        .as_str()
        .to_ascii_lowercase()
        .starts_with(&prefix.to_ascii_lowercase())
        && url.path().ends_with(&format!("/{}", asset.name))
    {
        return Ok(url);
    }
    Err(Error::Other(
        "The core download is outside its release repository".into(),
    ))
}

async fn published_digest(
    client: &reqwest::Client,
    repo: &str,
    asset: &GithubAsset,
    assets: &[GithubAsset],
) -> Result<String> {
    let sha256 = format!("{}.sha256", asset.name);
    let dgst = format!("{}.dgst", asset.name);
    for checksum in assets.iter().filter(|candidate| {
        candidate.name == sha256
            || candidate.name == dgst
            || candidate
                .name
                .to_ascii_lowercase()
                .ends_with("checksums.txt")
    }) {
        let url = release_url(repo, checksum)?;
        let contents = bytes(client, url.as_str(), 128 * 1024).await?;
        let contents = String::from_utf8_lossy(&contents);
        let individual = checksum.name == sha256 || checksum.name == dgst;
        if let Some(hash) = extract_digest(&contents, &asset.name, individual) {
            return Ok(hash.to_owned());
        }
    }
    Err(Error::Other(format!(
        "{repo} did not publish an SHA-256 for the Windows asset"
    )))
}

fn extract_digest<'a>(contents: &'a str, filename: &str, individual: bool) -> Option<&'a str> {
    contents.lines().find_map(|line| {
        let line = line.trim();
        if individual {
            if let Some(hash) = line
                .strip_prefix("SHA2-256=")
                .or_else(|| line.strip_prefix("SHA256="))
            {
                return valid_digest(hash.trim()).then_some(hash.trim());
            }
        }
        let mut fields = line.split_whitespace();
        let hash = fields.next()?;
        let listed = fields.next().map(|name| name.trim_start_matches('*'));
        (valid_digest(hash) && (listed == Some(filename) || (individual && listed.is_none())))
            .then_some(hash)
    })
}

async fn bytes(client: &reqwest::Client, url: &str, limit: usize) -> Result<Vec<u8>> {
    let fail = |error: reqwest::Error| {
        Error::Other(format!(
            "Core download from {}: {}",
            reqwest::Url::parse(url)
                .ok()
                .and_then(|u| u.host_str().map(str::to_owned))
                .unwrap_or_default(),
            error.without_url()
        ))
    };
    let mut response = client
        .get(url)
        .send()
        .await
        .map_err(&fail)?
        .error_for_status()
        .map_err(&fail)?;
    if !response.status().is_success()
        || response
            .content_length()
            .is_some_and(|size| size > limit as u64)
    {
        return Err(Error::Other(
            "Invalid core download response or package size".into(),
        ));
    }
    let mut content = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(&fail)? {
        if chunk.len() > limit.saturating_sub(content.len()) {
            return Err(Error::Other("Core download exceeds its size limit".into()));
        }
        content.extend_from_slice(&chunk);
    }
    Ok(content)
}

/// Query the latest published version tag for a manageable core without downloading it.
pub async fn check_latest(
    id: EngineId,
    socks: Option<u16>,
    use_windows_proxy: bool,
) -> Result<String> {
    if system_managed(id) {
        return Err(Error::Other("Managed by Windows / WinGet".into()));
    }
    let client = crate::net::http::client(
        Duration::from_secs(20),
        socks,
        use_windows_proxy,
        trusted_redirects(),
    )?;
    if id == EngineId::Dnstt {
        return Ok(package(&client, id).await?.version);
    }
    let repos = repositories(id);
    if repos.is_empty() {
        return Err(Error::Other("No release repository configured".into()));
    }
    let mut failure = None;
    for &repo in repos {
        match bytes(
            &client,
            &format!("https://api.github.com/repos/{repo}/releases/latest"),
            2 * 1024 * 1024,
        )
        .await
        {
            Ok(metadata) => {
                if let Ok(release) = serde_json::from_slice::<GithubRelease>(&metadata) {
                    return Ok(release.tag_name);
                }
            }
            Err(error) => failure = Some(error),
        }
    }
    Err(failure.unwrap_or_else(|| Error::Other("Could not check latest release".into())))
}

pub async fn install(
    binaries: &BinaryManager,
    id: EngineId,
    update: bool,
    socks: Option<u16>,
    use_windows_proxy: bool,
) -> Result<()> {
    if system_managed(id) {
        return install_system(binaries, id, update).await;
    }
    let core = binaries
        .path_for(id)
        .ok_or_else(|| Error::Other("Unknown core".into()))?;
    let filename = core
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| Error::Other("Invalid core filename".into()))?;
    let client = crate::net::http::client(
        Duration::from_secs(110),
        socks,
        use_windows_proxy,
        trusted_redirects(),
    )?;
    let package = package(&client, id).await?;
    if update
        && receipt(id).is_some_and(|current| current.version == package.version)
        && verify(binaries, id).is_ok()
    {
        return Ok(());
    }
    let content = bytes(&client, &package.url, MAX_PACKAGE).await?;
    let directory = uuid::Uuid::new_v4();
    let destination = version_dir(id, directory);
    std::fs::create_dir_all(&destination)?;
    let result = async {
        let archive = destination.join("package.download");
        std::fs::write(&archive, content)?;
        verify_hash(&archive, &package.hash)?;
        let mut files = vec![filename];
        if package.zip {
            extract_package(id, &archive, &destination, filename, &mut files).await?;
            std::fs::remove_file(&archive)?;
        } else {
            std::fs::rename(&archive, destination.join(filename))?;
        }
        check_executable(&destination.join(filename))?;
        if id == EngineId::SingBox {
            let dll = binaries.root().join("singbox/wintun.dll");
            verify_hash(
                &dll,
                "e5da8447dc2c320edc0fc52fa01885c103de8c118481f683643cacc3220dafce",
            )?;
            std::fs::copy(&dll, destination.join("wintun.dll"))?;
            files.push("wintun.dll");
        }
        let hashes = files
            .into_iter()
            .map(|name| Ok((name.to_owned(), sha256_file(&destination.join(name))?)))
            .collect::<Result<_>>()?;
        publish(
            id,
            &Receipt {
                directory,
                version: package.version,
                hashes,
            },
        )
    }
    .await;
    if result.is_err() {
        // This is a uniquely allocated staging directory below managed-cores.
        let _ = std::fs::remove_dir_all(&destination);
    }
    result
}

async fn extract_package<'a>(
    id: EngineId,
    archive: &Path,
    destination: &Path,
    filename: &'a str,
    files: &mut Vec<&'a str>,
) -> Result<()> {
    let tar = system32("tar.exe");
    let list = run(
        &tar,
        &[std::ffi::OsStr::new("-tf"), archive.as_os_str()],
        Duration::from_secs(10),
    )
    .await?;
    let list = String::from_utf8_lossy(&list.stdout);
    if id == EngineId::Xray {
        files.extend(["geoip.dat", "geosite.dat"]);
    } else if id == EngineId::MasterDns {
        files.push("client_resolvers.txt");
    }
    for &file in files.iter() {
        let member = list
            .lines()
            .find(|line| {
                let stem = line
                    .rsplit('/')
                    .next()
                    .unwrap_or_default()
                    .to_ascii_lowercase();
                let direct = file.eq_ignore_ascii_case(&stem);
                let alternate = file == filename
                    && match id {
                        EngineId::Zurvan => {
                            stem.starts_with("zurvan") && stem.ends_with(".exe")
                        }
                        EngineId::MasterDns => {
                            stem.starts_with("masterdnsvpn_client_") && stem.ends_with(".exe")
                        }
                        EngineId::Slipstream => stem == "slipstream-client.exe",
                        EngineId::VayDns => {
                            stem.starts_with("vaydns-client") && stem.ends_with(".exe")
                        }
                        _ => false,
                    };
                (direct || alternate)
                    && !line.starts_with('-')
                    && line
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || b"/_-.+".contains(&byte))
            })
            .ok_or_else(|| Error::Other(format!("The Windows package does not contain {file}")))?;
        let data = run(
            &tar,
            &[
                std::ffi::OsStr::new("-xOf"),
                archive.as_os_str(),
                std::ffi::OsStr::new(member),
            ],
            Duration::from_secs(18),
        )
        .await?;
        if data.stdout.is_empty() || data.stdout.len() > MAX_PACKAGE {
            return Err(Error::Other(format!("Invalid package member: {file}")));
        }
        std::fs::write(destination.join(file), &data.stdout)?;
    }
    Ok(())
}

fn check_executable(path: &Path) -> Result<()> {
    let mut file = std::fs::File::open(path)?;
    let mut header = [0; 64];
    file.read_exact(&mut header)?;
    let offset = u32::from_le_bytes(header[60..64].try_into().unwrap());
    file.seek(SeekFrom::Start(u64::from(offset)))?;
    let mut pe = [0; 6];
    file.read_exact(&mut pe)?;
    if &header[..2] != b"MZ" || &pe != b"PE\0\0\x64\x86" {
        return Err(Error::Other(
            "The downloaded core is not a Windows x64 executable".into(),
        ));
    }
    Ok(())
}

async fn run(
    program: &Path,
    args: &[&std::ffi::OsStr],
    timeout: Duration,
) -> Result<std::process::Output> {
    let output = tokio::time::timeout(
        timeout,
        process::command(program)
            .args(args)
            .kill_on_drop(true)
            .output(),
    )
    .await
    .map_err(|_| Error::Other("The core installer timed out".into()))??;
    if !output.status.success() {
        let error = String::from_utf8_lossy(&output.stderr);
        let report = if error.trim().is_empty() {
            String::from_utf8_lossy(&output.stdout)
        } else {
            error
        };
        let tail = report
            .lines()
            .rev()
            .find(|line| !line.trim().is_empty())
            .unwrap_or_default();
        return Err(Error::Other(format!(
            "{}: {}",
            output.status,
            tail.chars().take(240).collect::<String>()
        )));
    }
    Ok(output)
}

async fn install_system(binaries: &BinaryManager, id: EngineId, update: bool) -> Result<()> {
    if id == EngineId::Ssh && update {
        process::command(&system32("../explorer.exe"))
            .arg("ms-settings:windowsupdate")
            .spawn()?;
        return Ok(());
    }
    let script = if id == EngineId::Ssh {
        format!("$p = Start-Process -FilePath '{}' -ArgumentList '/Online','/Add-Capability','/CapabilityName:OpenSSH.Client~~~~0.0.1.0' -Verb RunAs -PassThru -Wait; exit $p.ExitCode",
            ps_path(&system32("dism.exe")))
    } else {
        let package =
            winget_package(id).ok_or_else(|| Error::Other("Missing Windows package".into()))?;
        // An existing Windscribe fallback is distinct from the WinGet package.
        let in_windscribe = id == EngineId::OpenVpn
            && binaries
                .locate(id)
                .and_then(|path| path.file_name().map(|name| name == "windscribeopenvpn.exe"))
                .unwrap_or(false);
        let action = if update && !in_windscribe {
            "upgrade"
        } else {
            "install"
        };
        format!("$pkg = Get-AppxPackage -Name Microsoft.DesktopAppInstaller | Select-Object -First 1; \
            if (-not $pkg) {{ throw 'Microsoft App Installer (WinGet) is unavailable' }}; \
            & (Join-Path $pkg.InstallLocation 'winget.exe') {action} --exact --id {package} --source winget --disable-interactivity; \
            if ($LASTEXITCODE -eq -1978335189 -and '{action}' -eq 'upgrade') {{ exit 0 }}; exit $LASTEXITCODE")
    };
    let program = system32("WindowsPowerShell/v1.0/powershell.exe");
    let args = ["-NoProfile", "-NonInteractive", "-Command", &script].map(std::ffi::OsStr::new);
    run(&program, &args, Duration::from_secs(220)).await?;
    verify(binaries, id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checksums_are_bound_to_the_requested_file() {
        let digest = "a".repeat(64);
        let listing = format!("{digest}  another.exe");
        assert_eq!(extract_digest(&listing, "client.exe", false), None);
        let listing = format!("{digest} *client.exe");
        assert_eq!(
            extract_digest(&listing, "client.exe", false),
            Some(digest.as_str())
        );
        let listing = format!("SHA2-256= {digest}");
        assert_eq!(
            extract_digest(&listing, "client.exe", true),
            Some(digest.as_str())
        );
    }

    #[test]
    fn recognizes_only_the_requested_platform_and_product() {
        assert!(expected_asset(
            EngineId::MasterDns,
            "MasterDnsVPN_Client_Windows_AMD64.zip"
        ));
        assert!(!expected_asset(
            EngineId::MasterDns,
            "MasterDnsVPN_Server_Windows_AMD64.zip"
        ));
        assert!(expected_asset(
            EngineId::SingBox,
            "sing-box-1.13.11-windows-amd64.zip"
        ));
        assert!(!expected_asset(
            EngineId::SingBox,
            "sing-box-1.13.11-windows-amd64-legacy.zip"
        ));
        assert!(!expected_asset(
            EngineId::Xray,
            "Xray-windows-arm64-v8a.zip"
        ));
    }
}
