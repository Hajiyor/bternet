//! Maintains trusted core versions without replacing executables in use.

use std::{
    collections::BTreeMap,
    io::Read,
    path::{Path, PathBuf},
    time::Duration,
};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::{binaries::BinaryManager, EngineId};
use crate::error::{Error, Result};

pub mod releases;

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Receipt {
    pub directory: uuid::Uuid,
    pub version: String,
    pub hashes: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CoreStatus {
    pub id: EngineId,
    pub installed: bool,
    pub version: Option<String>,
    pub can_manage: bool,
    pub needs_config: bool,
}

pub fn receipt(id: EngineId) -> Option<Receipt> {
    crate::storage::load(&receipt_file(id)).ok().flatten()
}

fn receipt_file(id: EngineId) -> String {
    format!("core-{}.json", id.slug())
}

pub fn version_dir(id: EngineId, directory: uuid::Uuid) -> PathBuf {
    crate::storage::data_dir()
        .join("managed-cores")
        .join(id.slug())
        .join(directory.to_string())
}

pub fn managed_path(id: EngineId, filename: &str) -> Option<PathBuf> {
    let receipt = receipt(id)?;
    let path = version_dir(id, receipt.directory).join(filename);
    (receipt.hashes.contains_key(filename) && path.is_file()).then_some(path)
}

pub fn publish(id: EngineId, receipt: &Receipt) -> Result<()> {
    crate::storage::save(&receipt_file(id), receipt)
}

pub fn status(binaries: &BinaryManager, id: EngineId) -> CoreStatus {
    let path = binaries.locate(id);
    let version = path.as_ref().and_then(|path| {
        if let Some((known, _)) = bundled(id).filter(|(_, files)| {
            binaries.path_for(id).as_deref() == Some(path.as_path())
                && sha256_file(path).ok().as_deref() == Some(files[0].1)
        }) {
            return Some(known.to_owned());
        }
        let name = path.file_name()?.to_str()?;
        if managed_path(id, name).as_ref() == Some(path) {
            return receipt(id).map(|r| r.version);
        }
        file_version(path)
    });
    CoreStatus {
        id,
        installed: path.is_some(),
        version,
        can_manage: releases::supported(id),
        needs_config: path.is_some() && !binaries.is_available(id),
    }
}

pub fn verify(binaries: &BinaryManager, id: EngineId) -> Result<()> {
    let path = binaries
        .locate(id)
        .ok_or_else(|| Error::Other("The core is not installed".into()))?;
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default();
    if managed_path(id, name).as_ref() == Some(&path) {
        let receipt = receipt(id).ok_or_else(|| Error::Other("Missing core receipt".into()))?;
        let dir = version_dir(id, receipt.directory);
        for (filename, expected) in &receipt.hashes {
            if Path::new(filename)
                .file_name()
                .and_then(|name| name.to_str())
                != Some(filename)
            {
                return Err(Error::Other("Invalid core receipt".into()));
            }
            verify_hash(&dir.join(filename), expected)?;
        }
        return Ok(());
    }
    if let Some((_, files)) = bundled(id).filter(|_| binaries.path_for(id).as_ref() == Some(&path))
    {
        let dir = path.parent().expect("core binary is in a directory");
        for (name, expected) in files {
            verify_hash(&dir.join(name), expected)?;
        }
        return Ok(());
    }
    let publishers: &[&str] = match id {
        EngineId::WireGuard => &["WireGuard LLC"],
        EngineId::OpenVpn => &["OpenVPN Inc.", "Windscribe Limited"],
        EngineId::Ssh => &["Microsoft Windows", "Microsoft Corporation"],
        _ => {
            return Err(Error::Other(
                "No trusted checksum is recorded for this core".into(),
            ))
        }
    };
    let script = format!("$s = Get-AuthenticodeSignature -LiteralPath '{}'; \
        if ($s.Status -ne 'Valid') {{ exit 1 }}; \
        $s.SignerCertificate.GetNameInfo([Security.Cryptography.X509Certificates.X509NameType]::SimpleName, $false)", ps_path(&path));
    let signer = powershell(&script, Duration::from_secs(20))?;
    if publishers.iter().any(|expected| signer.trim() == *expected) {
        Ok(())
    } else {
        Err(Error::Other(format!(
            "Unexpected core publisher: {}",
            signer.trim()
        )))
    }
}

pub fn verify_hash(path: &Path, expected: &str) -> Result<()> {
    if sha256_file(path)?.eq_ignore_ascii_case(expected) {
        return Ok(());
    }
    Err(Error::Other(format!(
        "SHA-256 verification failed for {}",
        path.file_name().unwrap_or_default().to_string_lossy()
    )))
}

pub fn sha256_file(path: &Path) -> Result<String> {
    let mut file = std::fs::File::open(path)?;
    let mut hash = Sha256::new();
    let mut buffer = [0; 65_536];
    loop {
        let count = file.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        hash.update(&buffer[..count]);
    }
    Ok(format!("{:x}", hash.finalize()))
}

fn file_version(path: &Path) -> Option<String> {
    let script = format!(
        "(Get-Item -LiteralPath '{}').VersionInfo.ProductVersion",
        ps_path(path)
    );
    powershell(&script, Duration::from_secs(5))
        .ok()
        .map(|version| version.trim().to_owned())
        .filter(|version| !version.is_empty())
}

pub fn ps_path(path: &Path) -> String {
    path.to_string_lossy().replace('\'', "''")
}

pub fn system32(program: &str) -> PathBuf {
    PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into()))
        .join("System32")
        .join(program)
}

fn powershell(script: &str, timeout: Duration) -> Result<String> {
    use std::{
        os::windows::process::CommandExt,
        process::{Command, Stdio},
        time::Instant,
    };

    let start = Instant::now();
    let mut child = Command::new(system32("WindowsPowerShell/v1.0/powershell.exe"))
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(0x0800_0000)
        .spawn()?;
    loop {
        if let Some(status) = child.try_wait()? {
            if !status.success() {
                return Err(Error::Other(
                    "Windows could not verify the core signature".into(),
                ));
            }
            let mut output = String::new();
            child
                .stdout
                .take()
                .ok_or_else(|| Error::Other("Windows returned no core metadata".into()))?
                .take(8192)
                .read_to_string(&mut output)?;
            return Ok(output);
        }
        if start.elapsed() >= timeout {
            let _ = child.kill();
            let _ = child.wait();
            return Err(Error::Other("Windows core metadata query timed out".into()));
        }
        std::thread::sleep(Duration::from_millis(30));
    }
}

type FileDigests = &'static [(&'static str, &'static str)];
pub(super) fn bundled(id: EngineId) -> Option<(&'static str, FileDigests)> {
    match id {
        EngineId::Xray => Some((
            "26.5.9",
            &[
                (
                    "xray.exe",
                    "95fbcda5603fb2dc4fcf13d9106a77b45defc9fdd1681000f8b10031966c2b6a",
                ),
                (
                    "geoip.dat",
                    "a77d8659cbca2e500f7c21a69fcf759f97c815bebe4e04f599af813cd8b78846",
                ),
                (
                    "geosite.dat",
                    "e54ef5376aeb0e1b22fbbe24e766e6e522017cb0d34eeee7c1eacf4f87e58dcd",
                ),
            ],
        )),
        EngineId::SingBox => Some((
            "1.13.11",
            &[
                (
                    "sing-box.exe",
                    "d8ef05b096347b1dc22b22d9b19808f7d20b518422b7e1bc3ff10afb64418470",
                ),
                (
                    "wintun.dll",
                    "e5da8447dc2c320edc0fc52fa01885c103de8c118481f683643cacc3220dafce",
                ),
            ],
        )),
        EngineId::Zurvan => Some((
            "0.1.1",
            &[(
                "zurvan.exe",
                "a6d14ae63a34a8c87efd68c6167d64b7c89aae87b27f751a8f04807e938d9193",
            )],
        )),
        _ => None,
    }
}
