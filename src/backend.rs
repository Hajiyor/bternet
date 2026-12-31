//! Real multi-core Rust backend for BterNet Native (zero Tauri, zero IPC).

use std::path::PathBuf;
use std::sync::Arc;

use crate::engine::binaries::BinaryManager;
use crate::engine::logbus::{LogBus, LogLevel};
use crate::engine::registry::Registry;
use crate::engine::supervisor::Supervisor;
use crate::engine::{EngineId, RunCtx};
use crate::{storage, sys};

#[derive(Clone)]
pub struct CoreRuntime {
    pub supervisor: Arc<Supervisor>,
    pub binaries: Arc<BinaryManager>,
    pub logs: LogBus,
}

impl CoreRuntime {
    pub fn init() -> Self {
        let _ = storage::ensure_dirs();
        storage::clean_run_dir();

        let cores_root = resolve_cores_root();
        let binaries = Arc::new(BinaryManager::new(cores_root));
        let logs = LogBus::new();
        let registry = Arc::new(Registry::new());
        let ctx = RunCtx {
            binaries: binaries.clone(),
            logs: logs.clone(),
            run_dir: storage::run_dir(),
        };
        let supervisor = Arc::new(Supervisor::new(registry, logs.clone(), ctx));

        if let Err(err) = sys::proxy::recover_after_crash() {
            logs.app(LogLevel::Warn, format!("بازیابی پروکسی ویندوز: {err}"));
        }

        let present: Vec<&str> = binaries
            .availability()
            .into_iter()
            .filter(|(_, ok)| *ok)
            .map(|(id, _)| id.display_name())
            .collect();
        logs.app(
            LogLevel::Info,
            if present.is_empty() {
                "هیچ هسته‌ای در resources/cores پیدا نشد".into()
            } else {
                format!("هسته‌های آماده: {}", present.join("، "))
            },
        );

        Self {
            supervisor,
            binaries,
            logs,
        }
    }

    pub fn is_core_available(&self, id: EngineId) -> bool {
        self.binaries.is_available(id)
    }

    pub async fn shutdown(&self) {
        let _ = self.supervisor.stop().await;
        let _ = sys::proxy::revert();
        storage::clean_run_dir();
    }
}

fn resolve_cores_root() -> PathBuf {
    let mut candidates = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("resources").join("cores"));
            // When running from native/target/{debug,release}/betrnet-native.exe
            if let Some(root) = dir.parent().and_then(|p| p.parent()).and_then(|p| p.parent()) {
                candidates.push(root.join("BterNet-Final").join("resources").join("cores"));
                candidates.push(root.join("app").join("src-tauri").join("resources").join("cores"));
            }
        }
    }
    candidates.push(PathBuf::from("resources/cores"));
    candidates.push(PathBuf::from("../BterNet-Final/resources/cores"));
    candidates.push(PathBuf::from("../app/src-tauri/resources/cores"));

    candidates
        .iter()
        .find(|p| p.join("zurvan").join("zurvan.exe").is_file())
        .or_else(|| {
            candidates
                .iter()
                .find(|p| p.join("xray").join("xray.exe").is_file() || p.is_dir())
        })
        .cloned()
        .unwrap_or_else(|| PathBuf::from("resources/cores"))
}
