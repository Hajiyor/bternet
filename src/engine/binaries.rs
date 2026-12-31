//! Where each core's binary lives, and whether it is actually there.
//!
//! Cores ship inside the installer (see `resources/cores/README.md`) — an
//! anti-censorship client cannot download its cores on first run, because first
//! run is exactly when the user has no free internet.
//!
//! `require()` is called from `Engine::preflight`, so a missing core surfaces as
//! a clear "binary not found" *before* anything is spawned, instead of a chain
//! that half-starts and dies.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use super::EngineId;
use crate::error::{Error, Result};

#[derive(Debug, Clone)]
pub struct BinaryEntry {
    /// Path relative to the cores root, e.g. `xray/xray.exe`.
    pub rel_path: &'static str,
    /// Expected SHA-256, lowercase hex. `None` skips verification.
    ///
    /// TODO: fill these in once the binaries are pinned to specific releases.
    /// Shipping unverified cores means a tampered `resources/` directory is
    /// undetectable, which matters more here than in most apps.
    pub sha256: Option<&'static str>,
    /// If true, a missing binary is not an error — the engine can fall back to
    /// something already on the system.
    pub optional: bool,
}

#[derive(Debug)]
pub struct BinaryManager {
    root: PathBuf,
    table: HashMap<EngineId, BinaryEntry>,
    verified: parking_lot::Mutex<HashMap<EngineId, VerifiedFile>>,
}

#[derive(Debug, PartialEq, Eq)]
struct VerifiedFile {
    path: PathBuf,
    file_stamps: Vec<(std::time::SystemTime, u64)>,
}

impl BinaryManager {
    /// `root` is the bundled `resources/cores/` directory. In dev that resolves
    /// under `src-tauri/`; in a build it is next to the installed exe.
    pub fn new(root: PathBuf) -> Self {
        BinaryManager {
            root,
            table: default_table(),
            verified: parking_lot::Mutex::new(HashMap::new()),
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Absolute path for an engine's binary, whether or not it exists.
    pub fn path_for(&self, engine: EngineId) -> Option<PathBuf> {
        self.table.get(&engine).map(|e| self.root.join(e.rel_path))
    }

    /// Is this engine ready to run?
    pub fn is_available(&self, engine: EngineId) -> bool {
        self.locate(engine).is_some()
            && match engine {
                EngineId::MasterDns => self.asset(engine, "client_resolvers.txt").is_some(),
                _ => true,
            }
    }

    /// The locally managed release takes precedence over the packaged version.
    pub fn locate(&self, engine: EngineId) -> Option<PathBuf> {
        let entry = self.table.get(&engine)?;
        let bundled = self.root.join(entry.rel_path);
        let name = bundled.file_name()?.to_str()?;
        if let Some(managed) = super::core_packages::managed_path(engine, name) {
            return Some(managed);
        }
        if bundled.is_file() {
            return Some(bundled);
        }
        entry
            .optional
            .then(|| self.system_fallback(engine))
            .flatten()
    }

    pub fn require(&self, engine: EngineId) -> Result<PathBuf> {
        let path = self.locate(engine).ok_or_else(|| Error::BinaryMissing {
            engine,
            path: self
                .path_for(engine)
                .map(|p| p.display().to_string())
                .unwrap_or_default(),
        })?;
        let managed = path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| {
                super::core_packages::managed_path(engine, name).as_ref() == Some(&path)
            });
        let bundled = super::core_packages::bundled(engine)
            .filter(|_| self.path_for(engine).as_ref() == Some(&path));
        if managed || bundled.is_some() {
            let names: Vec<_> = if let Some((_, files)) = bundled {
                files.iter().map(|(name, _)| path.with_file_name(name)).collect()
            } else {
                let receipt = super::core_packages::receipt(engine)
                    .ok_or_else(|| Error::Other("Missing core receipt".into()))?;
                let mut files = vec![path.clone()];
                for (name, _) in receipt.hashes {
                    if Path::new(&name).file_name().and_then(|value| value.to_str()) != Some(&name) {
                        return Err(Error::Other("Invalid core receipt".into()));
                    }
                    files.push(path.with_file_name(&name));
                }
                files
            };
            let file_stamps = names.iter().map(|file| {
                let metadata = file.metadata()?;
                Ok((metadata.modified()?, metadata.len()))
            }).collect::<Result<_>>()?;
            let stamp = VerifiedFile {
                path: path.clone(),
                file_stamps,
            };
            let mut verified = self.verified.lock();
            if verified.get(&engine) != Some(&stamp) {
                super::core_packages::verify(self, engine)?;
                verified.insert(engine, stamp);
            }
        }
        Ok(path)
    }

    /// Sibling file in an engine's directory — `geoip.dat` next to `xray.exe`.
    pub fn asset(&self, engine: EngineId, filename: &str) -> Option<PathBuf> {
        if let Some(path) = super::core_packages::managed_path(engine, filename) {
            return Some(path);
        }
        let entry = self.table.get(&engine)?;
        let dir = self.root.join(entry.rel_path).parent()?.to_path_buf();
        let p = dir.join(filename);
        p.is_file().then_some(p)
    }

    /// A copy already present on the machine.
    fn system_fallback(&self, engine: EngineId) -> Option<PathBuf> {
        match engine {
            // Windows 10 1809+ ships OpenSSH client in the box.
            EngineId::Ssh => {
                let p = PathBuf::from(
                    std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into()),
                )
                .join("System32")
                .join("OpenSSH")
                .join("ssh.exe");
                p.is_file().then_some(p)
            }
            EngineId::WireGuard => installed_program(&["WireGuard/wireguard.exe"]),
            EngineId::OpenVpn => installed_program(&[
                "OpenVPN/bin/openvpn.exe",
                "Windscribe/windscribeopenvpn.exe",
            ]),
            _ => None,
        }
    }

    /// One-line availability report for every engine — feeds the UI so the
    /// Methods tab can grey out cores that were not bundled.
    pub fn availability(&self) -> Vec<(EngineId, bool)> {
        EngineId::ALL
            .iter()
            .map(|&e| (e, self.is_available(e)))
            .collect()
    }
}

pub fn installed_program(paths: &[&str]) -> Option<PathBuf> {
    #[cfg(windows)]
    {
        // Use the OS program installation roots. This can be executed elevated,
        // so never resolve a VPN executable via the working directory or PATH.
        ["ProgramW6432", "ProgramFiles", "ProgramFiles(x86)"]
            .into_iter()
            .filter_map(std::env::var_os)
            .flat_map(|root| {
                paths
                    .iter()
                    .map(move |path| PathBuf::from(&root).join(path))
            })
            .find(|path| path.is_file())
    }
    #[cfg(not(windows))]
    {
        let _ = paths;
        None
    }
}

fn default_table() -> HashMap<EngineId, BinaryEntry> {
    use EngineId::*;
    let mut m = HashMap::new();

    let mut add = |id: EngineId, rel_path: &'static str, optional: bool| {
        m.insert(
            id,
            BinaryEntry {
                rel_path,
                sha256: None,
                optional,
            },
        );
    };

    add(Xray, "xray/xray.exe", false);
    add(SingBox, "singbox/sing-box.exe", false);
    add(Zurvan, "zurvan/zurvan.exe", false);
    add(WireGuard, "wireguard/wireguard.exe", true);
    add(OpenVpn, "openvpn/openvpn.exe", true);
    add(Dnstt, "dnstt/dnstt-client.exe", false);
    // SSH is optional: Windows ships one.
    add(Ssh, "ssh/ssh.exe", true);
    // Proprietary cores — not supplied yet.
    add(MasterDns, "masterdns/masterdns.exe", false);
    add(VayDns, "vaydns/vaydns.exe", false);
    add(Slipstream, "slipstream/slipstream.exe", false);
    add(Mhrv, "mhrv/mhrv.exe", false);

    m
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_engine_has_an_entry() {
        let t = default_table();
        for e in EngineId::ALL {
            assert!(t.contains_key(&e), "{e} has no binary entry");
        }
    }

    #[test]
    fn missing_binary_names_the_path() {
        let bm = BinaryManager::new(PathBuf::from("/nonexistent"));
        match bm.require(EngineId::Xray) {
            Err(Error::BinaryMissing { engine, path }) => {
                assert_eq!(engine, EngineId::Xray);
                assert!(path.contains("xray"));
            }
            other => panic!("expected BinaryMissing, got {other:?}"),
        }
    }
}
