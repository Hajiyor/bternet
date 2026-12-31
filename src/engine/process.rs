//! Spawning core binaries.
//!
//! Two things every adapter needs and none should re-implement:
//!
//! 1. **No console window.** Without `CREATE_NO_WINDOW`, every core spawned on
//!    Windows flashes a black console. With a three-link chain that is three
//!    flashes per connect.
//! 2. **Log pumping.** Each core's stdout and stderr are read line by line on
//!    background tasks and pushed into the shared [`LogBus`], so the Logs modal
//!    shows all links interleaved.

use std::path::Path;
use std::process::Stdio;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, Command};

use super::logbus::{LogBus, LogLevel};
use super::EngineId;
use crate::error::{Error, Result};

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub fn command(program: &Path) -> Command {
    let mut command = Command::new(program);
    #[cfg(windows)]
    command.creation_flags(CREATE_NO_WINDOW);
    command
}

pub struct Spawned {
    pub child: Child,
    pub pid: Option<u32>,
}

/// Spawn a core with its stdio piped into the log bus.
pub async fn spawn(
    engine: EngineId,
    program: &Path,
    args: &[String],
    workdir: Option<&Path>,
    logs: &LogBus,
) -> Result<Spawned> {
    let mut cmd = command(program);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    if let Some(dir) = workdir {
        cmd.current_dir(dir);
    }

    logs.app(
        LogLevel::Debug,
        format!("spawning {}", program.display()),
    );

    let mut child = cmd.spawn().map_err(|e| Error::StartupFailed {
        engine,
        reason: format!("spawn failed: {e}"),
    })?;

    let pid = child.id();

    if let Some(out) = child.stdout.take() {
        pump(engine, out, logs.clone());
    }
    if let Some(err) = child.stderr.take() {
        pump(engine, err, logs.clone());
    }

    Ok(Spawned { child, pid })
}

/// Read a pipe line by line into the log bus until EOF.
fn pump<R>(engine: EngineId, reader: R, logs: LogBus)
where
    R: tokio::io::AsyncRead + Unpin + Send + 'static,
{
    tokio::spawn(async move {
        let mut lines = BufReader::new(reader).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            let line = line.trim_end();
            if !line.is_empty() {
                logs.engine(engine, line);
            }
        }
    });
}

/// Ask a child to exit, then make sure it did.
///
/// Windows has no SIGTERM, so `kill()` is a hard terminate. That is acceptable
/// for proxy cores — they hold no state worth flushing — but it means a stopped
/// chain must not leave orphans, hence the `wait` afterwards.
pub async fn stop(mut child: Child, engine: EngineId, logs: &LogBus) -> Result<()> {
    match child.start_kill() {
        Ok(()) => {}
        // Already gone. Fine — `stop` is required to be idempotent.
        Err(e) if e.kind() == std::io::ErrorKind::InvalidInput => return Ok(()),
        Err(e) => {
            logs.app(LogLevel::Warn, format!("{engine}: kill failed: {e}"));
        }
    }

    match tokio::time::timeout(std::time::Duration::from_secs(5), child.wait()).await {
        Ok(Ok(status)) => {
            logs.app(LogLevel::Debug, format!("{engine} exited: {status}"));
            Ok(())
        }
        Ok(Err(e)) => {
            logs.app(LogLevel::Warn, format!("{engine}: wait failed: {e}"));
            Ok(())
        }
        Err(_) => {
            logs.app(
                LogLevel::Warn,
                format!("{engine} did not exit within 5s; abandoning the handle"),
            );
            Ok(())
        }
    }
}

/// Wait for a local port to accept connections — the readiness signal for every
/// core that exposes an inbound.
///
/// Parsing each core's "I am ready" log line would need a parser per core and
/// would break on every upstream format change. The port either accepts or it
/// does not, and that is what the next link actually needs.
pub async fn wait_for_port(
    engine: EngineId,
    port: u16,
    timeout_ms: u64,
) -> Result<()> {
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(timeout_ms);
    let address = std::net::SocketAddr::from(([127, 0, 0, 1], port));

    loop {
        let dial = tokio::task::spawn_blocking(move || {
            std::net::TcpStream::connect_timeout(&address, std::time::Duration::from_millis(250))
        })
        .await
        .map_err(|error| Error::StartupFailed { engine, reason: error.to_string() })?;
        match dial {
            Ok(_) => return Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied => {
                return Err(Error::StartupFailed {
                    engine,
                    reason: format!("cannot access the local proxy at {address}: {error}"),
                });
            }
            Err(_) => {}
        };
        if std::time::Instant::now() >= deadline {
            return Err(Error::StartupTimeout { engine, timeout_ms });
        }
        tokio::time::sleep(std::time::Duration::from_millis(60)).await;
    }
}
