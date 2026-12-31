//! One log stream for every core at once.
//!
//! The design's Logs modal shows mono lines coloured by level — INFO green,
//! DEBUG blue, WARN orange, ERROR red — with a copy button. With a chain of
//! three engines running, those lines come from three different processes'
//! stdout/stderr, and the user needs to see them interleaved in real time to
//! tell *which* link is failing.
//!
//! So every adapter writes here instead of owning its own log file. Lines carry
//! the engine tag, get a level parsed out of the core's own prefix, and land in
//! a bounded ring buffer that the UI reads and subscribes to.

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tokio::sync::broadcast;

use super::EngineId;

/// Keep the last N lines. Enough to cover a failed connect attempt end to end
/// without letting a chatty core at debug level grow without bound.
const CAPACITY: usize = 2000;
const LOW_RESOURCE_CAPACITY: usize = 32;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LogLevel {
    Debug,
    Info,
    Warn,
    Error,
}

impl LogLevel {
    /// Guess a level from a core's own line prefix.
    ///
    /// Every core formats differently — Xray writes `[Info]`, sing-box writes
    /// `INFO[0001]`, OpenVPN writes plain prose. Rather than a parser per core,
    /// a scan for the level word covers all of them, and anything unrecognised
    /// is Info so it still shows up.
    fn sniff(line: &str) -> LogLevel {
        let head: String = line.chars().take(64).collect::<String>().to_ascii_lowercase();
        if head.contains("error") || head.contains("fatal") || head.contains("panic") {
            LogLevel::Error
        } else if head.contains("warn") {
            LogLevel::Warn
        } else if head.contains("debug") || head.contains("trace") {
            LogLevel::Debug
        } else {
            LogLevel::Info
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogLine {
    /// Milliseconds since the Unix epoch.
    pub ts: u64,
    pub level: LogLevel,
    /// Engine slug, or `"app"` for the supervisor's own lines.
    pub tag: String,
    pub text: String,
}

#[derive(Clone)]
pub struct LogBus {
    ring: Arc<Mutex<VecDeque<LogLine>>>,
    tx: broadcast::Sender<LogLine>,
    low_resource: Arc<AtomicBool>,
}

impl Default for LogBus {
    fn default() -> Self {
        Self::new()
    }
}

impl LogBus {
    pub fn new() -> Self {
        let (tx, _) = broadcast::channel(256);
        LogBus {
            ring: Arc::new(Mutex::new(VecDeque::new())),
            tx,
            low_resource: Arc::new(AtomicBool::new(false)),
        }
    }

    /// Keep diagnostic levels and known readiness markers. A sidecar can
    /// print profile credentials or subscription links in arbitrary formats.
    pub fn engine(&self, engine: EngineId, text: impl Into<String>) {
        let text = text.into();
        let level = LogLevel::sniff(&text);
        let safe_text = match (engine, text.trim(), level) {
            (EngineId::OpenVpn, line, _) if line.ends_with("Initialization Sequence Completed") =>
                "Initialization Sequence Completed",
            (_, "ready", _) => "ready",
            (_, _, LogLevel::Error) => "Core reported an error",
            (_, _, LogLevel::Warn) => "Core reported a warning",
            (_, _, LogLevel::Debug) => "Core emitted debug output",
            _ => "Core emitted diagnostic output",
        };
        self.push(level, engine.slug().to_string(), safe_text.into());
    }

    /// A line from the supervisor itself.
    pub fn app(&self, level: LogLevel, text: impl Into<String>) {
        self.push(level, "app".to_string(), text.into());
    }

    fn push(&self, level: LogLevel, tag: String, text: String) {
        let line = LogLine {
            ts: now_ms(),
            level,
            tag,
            text,
        };

        {
            let mut ring = self.ring.lock();
            let low_resource = self.low_resource();
            if !low_resource || level >= LogLevel::Warn {
                let limit = if low_resource { LOW_RESOURCE_CAPACITY } else { CAPACITY };
                if ring.len() >= limit {
                    ring.pop_front();
                }
                ring.push_back(line.clone());
            }
        }

        // No receivers is the normal case (Logs modal closed) — not an error.
        let _ = self.tx.send(line);
    }

    pub fn low_resource(&self) -> bool {
        self.low_resource.load(Ordering::Relaxed)
    }

    pub fn set_low_resource(&self, enabled: bool) {
        let mut ring = self.ring.lock();
        self.low_resource.store(enabled, Ordering::Relaxed);
        if enabled {
            ring.retain(|line| line.level >= LogLevel::Warn);
            let discard = ring.len().saturating_sub(LOW_RESOURCE_CAPACITY);
            ring.drain(..discard);
            ring.shrink_to_fit();
        }
    }

    /// Everything buffered, oldest first. Feeds the modal when it opens.
    pub fn snapshot(&self) -> Vec<LogLine> {
        self.ring.lock().iter().cloned().collect()
    }

    /// Only lines at or above `min`. Mirrors the Settings "Log level" select.
    pub fn snapshot_at(&self, min: LogLevel) -> Vec<LogLine> {
        self.ring
            .lock()
            .iter()
            .filter(|l| l.level >= min)
            .cloned()
            .collect()
    }

    pub fn subscribe(&self) -> broadcast::Receiver<LogLine> {
        self.tx.subscribe()
    }

    pub fn clear(&self) {
        self.ring.lock().clear();
    }
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_are_sniffed_across_core_formats() {
        assert_eq!(LogLevel::sniff("[Error] xray: failed"), LogLevel::Error);
        assert_eq!(LogLevel::sniff("WARN[0003] retry"), LogLevel::Warn);
        assert_eq!(LogLevel::sniff("DEBUG dialing"), LogLevel::Debug);
        assert_eq!(LogLevel::sniff("connection established"), LogLevel::Info);
    }

    #[test]
    fn ring_is_bounded() {
        let bus = LogBus::new();
        for i in 0..(CAPACITY + 50) {
            bus.app(LogLevel::Info, format!("line {i}"));
        }
        let snap = bus.snapshot();
        assert_eq!(snap.len(), CAPACITY);
        assert_eq!(snap[0].text, format!("line {}", 50));
    }

    /// The whole point: lines from several cores land in one ordered stream.
    #[test]
    fn multiple_engines_interleave_with_tags() {
        let bus = LogBus::new();
        bus.engine(EngineId::Dnstt, "tunnel up");
        bus.engine(EngineId::Ssh, "authenticated");
        bus.engine(EngineId::Xray, "[Warning] no geoip");

        let snap = bus.snapshot();
        assert_eq!(
            snap.iter().map(|l| l.tag.as_str()).collect::<Vec<_>>(),
            ["dnstt", "ssh", "xray"]
        );
        assert_eq!(snap[2].level, LogLevel::Warn);
    }

    #[test]
    fn game_mode_bounds_history_without_hiding_engine_readiness_from_listeners() {
        let bus = LogBus::new();
        let mut listener = bus.subscribe();
        bus.app(LogLevel::Info, "starting");
        bus.set_low_resource(true);
        assert!(bus.snapshot().is_empty());

        bus.engine(EngineId::Xray, "ready");
        assert_eq!(listener.try_recv().unwrap().text, "starting");
        assert_eq!(listener.try_recv().unwrap().text, "ready");

        for i in 0..LOW_RESOURCE_CAPACITY + 1 {
            bus.app(LogLevel::Warn, format!("warning {i}"));
        }
        let history = bus.snapshot();
        assert_eq!(history.len(), LOW_RESOURCE_CAPACITY);
        assert_eq!(history[0].text, "warning 1");

        bus.set_low_resource(false);
        bus.app(LogLevel::Info, "normal mode");
        assert_eq!(bus.snapshot().last().unwrap().text, "normal mode");
    }

    #[test]
    fn level_filter_matches_settings_select() {
        let bus = LogBus::new();
        bus.engine(EngineId::Xray, "DEBUG noisy");
        bus.engine(EngineId::Xray, "[Error] boom");
        assert_eq!(bus.snapshot_at(LogLevel::Warn).len(), 1);
    }

    #[test]
    fn raw_core_lines_do_not_reach_the_log() {
        let bus = LogBus::new();
        bus.engine(EngineId::Xray, "[Error] profile https://test.invalid/private-token");
        bus.engine(EngineId::OpenVpn, "2026-01-01 Initialization Sequence Completed");
        let entries = bus.snapshot();
        assert_eq!(entries[0].text, "Core reported an error");
        assert_eq!(entries[1].text, "Initialization Sequence Completed");
    }
}
