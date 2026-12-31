//! One error type for the whole backend.
//!
//! Everything crossing the IPC boundary serializes to `{ code, message }` so the
//! TypeScript side can branch on `code` and still show `message` verbatim. The
//! UI never assembles error text from parts — the design's error strings are
//! translated in `src/i18n/`, keyed by `code`.

use serde::{Serialize, Serializer};

use crate::engine::{modifiers::ModifierId, EngineId, Protocol};

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    // --- engine layer -------------------------------------------------------
    #[error("{engine} does not support {protocol:?}")]
    UnsupportedProtocol {
        engine: EngineId,
        protocol: Protocol,
    },

    #[error("core binary for {engine} not found at {path}")]
    BinaryMissing { engine: EngineId, path: String },

    #[error("core binary for {engine} failed its checksum")]
    BinaryChecksum { engine: EngineId },

    #[error("{engine} needs parameter `{field}`")]
    MissingParam {
        engine: EngineId,
        field: &'static str,
    },

    #[error("bad parameters for {engine}: {reason}")]
    BadParams { engine: EngineId, reason: String },

    #[error("{modifier:?} cannot be applied to {engine}")]
    ModifierNotApplicable {
        modifier: ModifierId,
        engine: EngineId,
    },

    // --- chain validation ---------------------------------------------------
    #[error("the chain is empty")]
    EmptyChain,

    #[error("{engine} terminates a chain and must be the last link (it is link {index})")]
    TerminalNotLast { engine: EngineId, index: usize },

    #[error("{engine} is a pre-stage and cannot be the last link")]
    PreStageIsLast { engine: EngineId },

    #[error("{engine} owns the whole route and must be the only link")]
    FullTunnelNotAlone { engine: EngineId },

    #[error("{engine} cannot sit after another link")]
    NoUpstreamAccepted { engine: EngineId },

    // --- runtime ------------------------------------------------------------
    #[error("{engine} exited during startup: {reason}")]
    StartupFailed { engine: EngineId, reason: String },

    #[error("{engine} did not become ready within {timeout_ms} ms")]
    StartupTimeout { engine: EngineId, timeout_ms: u64 },

    #[error("no local port available in range {from}-{to}")]
    NoPortAvailable { from: u16, to: u16 },

    #[error("a connection is already running")]
    AlreadyRunning,

    #[error("no connection is running")]
    NotRunning,

    // --- platform / io ------------------------------------------------------
    #[error("not implemented yet: {0}")]
    NotImplemented(&'static str),

    #[error("TUN requires administrator access on Windows")]
    TunAdminRequired,

    #[error("needs the elevated helper, which is not installed")]
    HelperUnavailable,

    #[error("io error: {0}")]
    Io(#[from] std::io::Error),

    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("{0}")]
    Other(String),
}

impl Error {
    /// Stable machine-readable code. The TypeScript side switches on this to
    /// pick a translated message; `message` is the fallback.
    pub fn code(&self) -> &'static str {
        match self {
            Error::UnsupportedProtocol { .. } => "unsupportedProtocol",
            Error::BinaryMissing { .. } => "binaryMissing",
            Error::BinaryChecksum { .. } => "binaryChecksum",
            Error::MissingParam { .. } => "missingParam",
            Error::BadParams { .. } => "badParams",
            Error::ModifierNotApplicable { .. } => "modifierNotApplicable",
            Error::EmptyChain => "emptyChain",
            Error::TerminalNotLast { .. } => "terminalNotLast",
            Error::PreStageIsLast { .. } => "preStageIsLast",
            Error::FullTunnelNotAlone { .. } => "fullTunnelNotAlone",
            Error::NoUpstreamAccepted { .. } => "noUpstreamAccepted",
            Error::StartupFailed { .. } => "startupFailed",
            Error::StartupTimeout { .. } => "startupTimeout",
            Error::NoPortAvailable { .. } => "noPortAvailable",
            Error::AlreadyRunning => "alreadyRunning",
            Error::NotRunning => "notRunning",
            Error::NotImplemented(_) => "notImplemented",
            Error::TunAdminRequired => "tunAdminRequired",
            Error::HelperUnavailable => "helperUnavailable",
            Error::Io(_) => "io",
            Error::Json(_) => "json",
            Error::Other(_) => "other",
        }
    }
}

impl Serialize for Error {
    fn serialize<S: Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let mut st = s.serialize_struct("Error", 2)?;
        st.serialize_field("code", self.code())?;
        st.serialize_field("message", &self.to_string())?;
        st.end()
    }
}

impl From<anyhow::Error> for Error {
    fn from(e: anyhow::Error) -> Self {
        Error::Other(e.to_string())
    }
}
