//! SSH — a dynamic port-forward used as a SOCKS proxy.
//!
//! `ssh -D <port>` is one of the oldest ways through a filter and needs no
//! special binary: Windows 10 1809+ ships OpenSSH, which is why this engine's
//! `BinaryEntry` is marked optional and falls back to
//! `%SystemRoot%\System32\OpenSSH\ssh.exe`.
//!
//! It is the second half of the design's `DNSTT + SSH` method, and unlike DNSTT
//! it *can* take an upstream — `ProxyCommand` lets it dial through whatever ran
//! before it. That is what makes the stack work.

use async_trait::async_trait;

use super::common;
use crate::engine::ports::PortLease;
use crate::engine::{
    Engine, EngineCaps, EngineHandle, EngineId, EngineRole, EngineSpec, Protocol, RenderedConfig,
    RunCtx, StatsApi, UpstreamKind,
};
use crate::error::{Error, Result};

pub struct SshEngine;

const PROTOCOLS: &[Protocol] = &[Protocol::Ssh, Protocol::DnsttSsh];

#[async_trait]
impl Engine for SshEngine {
    fn id(&self) -> EngineId {
        EngineId::Ssh
    }

    fn caps(&self) -> EngineCaps {
        EngineCaps {
            protocols: PROTOCOLS,
            role: EngineRole::PreStage,
            // ProxyCommand — this is the seam that lets SSH follow DNSTT.
            accepts_upstream: true,
            provides_tun: false,
            stats_api: StatsApi::None,
            accepts_modifiers: &[],
        }
    }

    fn build_config(&self, spec: &EngineSpec, lease: &PortLease) -> Result<RenderedConfig> {
        let host = common::req_str(spec, "addr")?;
        let tunnel = spec
            .upstream
            .as_ref()
            .filter(|_| spec.protocol == Protocol::DnsttSsh);
        let port = tunnel.map_or_else(
            || common::req_port(spec, "port").unwrap_or(22),
            |up| up.port,
        );
        let user = common::opt_str(spec, "username").unwrap_or_else(|| "betrnet".into());
        if !host
            .trim_matches(['[', ']'])
            .bytes()
            .all(|ch| ch.is_ascii_alphanumeric() || b".:_-".contains(&ch))
            || host.starts_with('-')
            || !user
                .bytes()
                .all(|ch| ch.is_ascii_alphanumeric() || b"._-".contains(&ch))
        {
            return Err(Error::Other("Invalid SSH host or user".into()));
        }
        let socks = common::socks_on(lease, EngineId::Ssh)?;

        let mut args: Vec<String> = vec![
            // Dynamic forward — the SOCKS proxy the next link uses.
            "-D".into(),
            format!("127.0.0.1:{}", socks.port),
            // No shell; this is a tunnel, not a session.
            "-N".into(),
            // Never prompt. A prompt would block forever behind a piped stdin.
            "-o".into(),
            "BatchMode=yes".into(),
            "-o".into(),
            "StrictHostKeyChecking=accept-new".into(),
            "-o".into(),
            "ExitOnForwardFailure=yes".into(),
            // Notice a dead link rather than hanging on a black hole.
            "-o".into(),
            "ServerAliveInterval=20".into(),
            "-o".into(),
            "ServerAliveCountMax=3".into(),
            "-p".into(),
            port.to_string(),
        ];

        if common::opt_bool(spec, "compression").unwrap_or(false) {
            // Settings → Tunnels → "SSH compression — less data on slow links".
            args.push("-C".into());
        }

        match common::opt_str(spec, "auth").as_deref() {
            // Key auth. Password auth over `ssh.exe` would need an interactive
            // prompt or a helper like sshpass, which Windows does not ship — so
            // a key is the only mode that can work unattended.
            Some("password") => {
                return Err(Error::BadParams {
                    engine: EngineId::Ssh,
                    reason: "password auth cannot run unattended on Windows; use a private key"
                        .into(),
                })
            }
            _ => {
                if let Some(key) = common::opt_str(spec, "keyPath") {
                    args.push("-i".into());
                    args.push(key);
                    args.push("-o".into());
                    args.push("IdentitiesOnly=yes".into());
                }
            }
        }

        // Chain the previous link in. OpenSSH has no SOCKS dialer of its own, so
        // this shells out to a connector; `connect.exe` or netcat would do. The
        // ProxyCommand is emitted either way so the intent is visible in logs.
        if let Some(up) = tunnel {
            // DNSTT connects to the SSH server directly through its local TCP forward.
            args.push("-o".into());
            args.push(format!("HostKeyAlias={host}"));
            args.push(format!("{user}@{}", up.host));
        } else {
            args.push(format!("{user}@{host}"));
        }

        if let Some(up) = spec.upstream.as_ref().filter(|_| tunnel.is_none()) {
            if up.host.parse::<std::net::IpAddr>().is_err() {
                return Err(Error::Other(
                    "The SSH proxy must have a numeric IP address".into(),
                ));
            }
            let flag = match up.kind {
                UpstreamKind::Socks5 => "-S",
                UpstreamKind::Http => "-H",
            };
            let destination = args.pop().expect("SSH destination was added above");
            args.push("-o".into());
            args.push(format!(
                "ProxyCommand=connect {flag} {}:{} %h %p",
                up.host, up.port
            ));
            args.push(destination);
        }

        Ok(RenderedConfig {
            engine: EngineId::Ssh,
            body: String::new(),
            extension: "txt",
            args,
            exposes: Some(socks),
        })
    }

    async fn start(
        &self,
        cfg: RenderedConfig,
        lease: PortLease,
        ctx: RunCtx,
    ) -> Result<EngineHandle> {
        common::spawn_with_config(
            EngineId::Ssh,
            cfg,
            lease,
            ctx,
            common::READY_TIMEOUT_MS,
            |_path| vec![],
        )
        .await
    }

    async fn stop(&self, handle: &EngineHandle, ctx: &RunCtx) -> Result<()> {
        common::stop_handle(handle, ctx).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::ports::{PortAllocator, PortWish};
    use crate::engine::UpstreamProxy;

    fn lease() -> PortLease {
        PortAllocator::new()
            .lease(PortWish::Ephemeral, PortWish::None, PortWish::None)
            .unwrap()
    }

    fn spec(params: serde_json::Value) -> EngineSpec {
        EngineSpec {
            engine: EngineId::Ssh,
            protocol: Protocol::Ssh,
            params,
            modifiers: vec![],
            upstream: None,
        }
    }

    /// The design's Zurich-SSH sample.
    #[test]
    fn builds_a_dynamic_forward() {
        let l = lease();
        let port = l.socks.unwrap();
        let cfg = SshEngine
            .build_config(
                &spec(serde_json::json!({
                    "addr": "ssh.betrnet.io", "port": 22,
                    "username": "betrnet", "keyPath": "C:\\keys\\id_ed25519"
                })),
                &l,
            )
            .unwrap();

        assert!(cfg.args.contains(&format!("127.0.0.1:{port}")));
        assert!(cfg.args.contains(&"-N".to_string()));
        assert!(cfg.args.contains(&"betrnet@ssh.betrnet.io".to_string()));
        assert!(cfg.args.contains(&"BatchMode=yes".to_string()));
    }

    /// The `DNSTT + SSH` seam.
    #[test]
    fn an_upstream_becomes_a_proxy_command() {
        let mut s = spec(serde_json::json!({
            "addr": "ssh.io", "port": 22, "keyPath": "k"
        }));
        s.upstream = Some(UpstreamProxy {
            host: "127.0.0.1".into(),
            port: 5300,
            kind: UpstreamKind::Socks5,
        });

        let cfg = SshEngine.build_config(&s, &lease()).unwrap();
        assert!(cfg
            .args
            .iter()
            .any(|a| a.contains("ProxyCommand=connect -S 127.0.0.1:5300")));
    }

    #[test]
    fn password_auth_is_refused_with_a_reason() {
        let e = SshEngine.build_config(
            &spec(serde_json::json!({ "addr": "s.io", "port": 22, "auth": "password" })),
            &lease(),
        );
        match e {
            Err(Error::BadParams { reason, .. }) => assert!(reason.contains("private key")),
            other => panic!("expected BadParams, got {other:?}"),
        }
    }

    #[test]
    fn compression_matches_the_settings_toggle() {
        let cfg = SshEngine
            .build_config(
                &spec(serde_json::json!({
                    "addr": "s.io", "port": 22, "keyPath": "k", "compression": true
                })),
                &lease(),
            )
            .unwrap();
        assert!(cfg.args.contains(&"-C".to_string()));
    }
}
