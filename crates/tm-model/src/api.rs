//! The backend contract.
//!
//! The frontend talks to the reconstruction/analysis engine **only** through
//! [`Backend`]. Two transports are supported by the frontend without any
//! frontend change:
//!
//! 1. **In-process** — a Rust type implementing [`Backend`] is registered in
//!    `tm-app/src/backend.rs` (`create_backend`). This is the preferred final
//!    integration.
//! 2. **Out-of-process** — an executable that speaks the JSON protocol in
//!    [`crate::wire`]. Point the app at it with `--backend <path>` or the
//!    `TM_BACKEND` environment variable.
//!
//! All calls are synchronous and are invoked from a worker thread, never from
//! the UI thread, so a backend may block. Progress is reported through
//! [`Progress`]; cancellation is cooperative through [`Progress::cancelled`].

use crate::net::*;
use serde::{Deserialize, Serialize};

/// What a backend can do. The frontend greys out or labels as "fixture"
/// every capability that is `false`.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct BackendInfo {
    pub name: String,
    pub version: String,
    /// True for the temporary fixture backend. Shown in the status bar.
    pub is_fixture: bool,
    pub capabilities: Capabilities,
    /// Vendor/OS families the parsers support, e.g. ["ios-xe", "junos"].
    pub supported_os: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Capabilities {
    pub import: bool,
    pub path_trace: bool,
    pub what_if: bool,
    pub diff: bool,
    pub analyze: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum BackendError {
    /// Request was malformed or referenced unknown objects.
    InvalidRequest(String),
    /// Capability not implemented by this backend.
    Unsupported(String),
    /// Cancelled through [`Progress::cancelled`].
    Cancelled,
    /// Anything else.
    Internal(String),
}

impl std::fmt::Display for BackendError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BackendError::InvalidRequest(s) => write!(f, "invalid request: {s}"),
            BackendError::Unsupported(s) => write!(f, "unsupported: {s}"),
            BackendError::Cancelled => write!(f, "cancelled"),
            BackendError::Internal(s) => write!(f, "internal error: {s}"),
        }
    }
}
impl std::error::Error for BackendError {}

pub type BackendResult<T> = Result<T, BackendError>;

/// Progress sink handed to long-running calls.
pub trait Progress: Send + Sync {
    /// `fraction` in 0..=1, `message` is shown in the status bar.
    fn report(&self, fraction: f32, message: &str);
    /// The user pressed Cancel; return [`BackendError::Cancelled`] soon.
    fn cancelled(&self) -> bool;
}

/// A no-op progress sink.
pub struct NoProgress;
impl Progress for NoProgress {
    fn report(&self, _: f32, _: &str) {}
    fn cancelled(&self) -> bool {
        false
    }
}

// ------------------------------------------------------------------ import

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct ImportRequest {
    /// Files chosen by the user. Directories are expanded by the frontend;
    /// archives are passed as-is for the backend to unpack.
    pub files: Vec<ImportFile>,
    pub options: ImportOptions,
    /// The model currently open, when re-importing. The backend should reuse
    /// ids for unchanged objects so manual layout survives.
    pub previous: Option<NetworkModel>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct ImportFile {
    /// Absolute path on disk.
    pub path: String,
    /// Path relative to the import root (used for display and `SourceFile.path`).
    pub relative_path: String,
    /// Optional user override of OS detection, e.g. "junos".
    pub os_override: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct ImportOptions {
    /// Remove secrets (passwords, keys, communities, PSKs). Default true.
    pub redact_secrets: bool,
    /// Embed (redacted) source text in the model for the evidence viewer.
    pub embed_sources: bool,
    /// Create inferred devices for unresolved neighbours.
    pub infer_missing: bool,
    pub network_name: String,
    pub snapshot_label: String,
}

impl Default for ImportOptions {
    fn default() -> Self {
        Self {
            redact_secrets: true,
            embed_sources: true,
            infer_missing: true,
            network_name: String::new(),
            snapshot_label: String::new(),
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct ImportResult {
    pub model: NetworkModel,
    pub log: Vec<LogEntry>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct LogEntry {
    pub level: Severity,
    pub source: Option<SourceId>,
    pub line: Option<u32>,
    pub message: String,
}

// ------------------------------------------------------------- path trace

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct PathTraceRequest {
    pub src_ip: String,
    pub dst_ip: String,
    /// "tcp", "udp", "icmp" or empty for any.
    pub protocol: String,
    pub dst_port: Option<u16>,
    /// Ingress VRF; `None` = let the backend find the source.
    pub vrf: Option<String>,
    /// Optional ingress device when the source IP is ambiguous.
    pub ingress_device: Option<DeviceId>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct PathTraceResult {
    pub disposition: Disposition,
    /// Equal-cost alternatives; the frontend draws `paths[selected]`.
    pub paths: Vec<TracePath>,
    pub summary: String,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Disposition {
    #[default]
    Delivered,
    Denied,
    NoRoute,
    Loop,
    ExitsNetwork,
    Unknown,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct TracePath {
    pub hops: Vec<TraceHop>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct TraceHop {
    pub device: DeviceId,
    pub ingress: Option<String>,
    pub egress: Option<String>,
    /// Link used to leave this hop (for highlighting), if known.
    pub egress_link: Option<LinkId>,
    pub vrf: Option<String>,
    /// Human summary, e.g. "CORP · eBGP AS64510".
    pub decision: String,
    /// True when the backend cannot see inside this hop (carrier cloud).
    pub opaque: bool,
    pub evidence: Vec<Evidence>,
}

// ------------------------------------------------------------------ what-if

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct WhatIfRequest {
    pub fail_devices: Vec<DeviceId>,
    pub fail_links: Vec<LinkId>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct WhatIfResult {
    /// Devices that lose reachability to the rest of the network.
    pub isolated_devices: Vec<DeviceId>,
    /// Links that carry no traffic any more.
    pub dead_links: Vec<LinkId>,
    /// Sessions that would go down.
    pub sessions_down: Vec<SessionId>,
    pub summary: String,
}

// --------------------------------------------------------------------- diff

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct DiffRequest {
    pub before: NetworkModel,
    pub after: NetworkModel,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct SnapshotDiff {
    pub added: Vec<ObjectRef>,
    pub removed: Vec<ObjectRef>,
    pub changed: Vec<DiffChange>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct DiffChange {
    pub object: Option<ObjectRef>,
    pub summary: String,
    /// Unified-diff style lines ("+...", "-...").
    pub lines: Vec<String>,
}

// -------------------------------------------------------------------- trait

/// The integration point. Implement this for the real backend.
///
/// Every method except [`Backend::info`] has a default that returns
/// [`BackendError::Unsupported`], so a backend can be brought up one
/// capability at a time.
pub trait Backend: Send {
    fn info(&self) -> BackendInfo;

    /// Parse files and reconstruct the topology.
    fn import(&mut self, _req: &ImportRequest, _progress: &dyn Progress) -> BackendResult<ImportResult> {
        Err(BackendError::Unsupported("import".into()))
    }

    /// Run the backend's checks on a model and return findings. The frontend
    /// calls this after import and whenever the user presses "Re-analyze".
    fn analyze(&mut self, _model: &NetworkModel, _progress: &dyn Progress) -> BackendResult<Vec<Finding>> {
        Err(BackendError::Unsupported("analyze".into()))
    }

    fn path_trace(&mut self, _model: &NetworkModel, _req: &PathTraceRequest) -> BackendResult<PathTraceResult> {
        Err(BackendError::Unsupported("path_trace".into()))
    }

    fn what_if(&mut self, _model: &NetworkModel, _req: &WhatIfRequest) -> BackendResult<WhatIfResult> {
        Err(BackendError::Unsupported("what_if".into()))
    }

    fn diff(&mut self, _req: &DiffRequest) -> BackendResult<SnapshotDiff> {
        Err(BackendError::Unsupported("diff".into()))
    }
}
