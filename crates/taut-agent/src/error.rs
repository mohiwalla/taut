use taut_protocol::{AgentHarnessKind, ApprovalStatus};
use thiserror::Error;

/// Unified error type for `taut-agent` harnesses, protocol clients, and daemon operations.
#[derive(Debug, Error)]
pub enum AgentError {
    #[error("no harness registered for kind {0:?}")]
    HarnessNotFound(AgentHarnessKind),

    #[error("agent '{0}' is not configured")]
    AgentNotConfigured(String),

    #[error("agent run '{0}' not found")]
    RunNotFound(String),

    #[error("approval '{approval_id}' not found on run '{run_id}'")]
    ApprovalNotFound { run_id: String, approval_id: String },

    #[error("approval '{approval_id}' on run '{run_id}' is already in state {status:?}")]
    InvalidApprovalState {
        run_id: String,
        approval_id: String,
        status: ApprovalStatus,
    },

    #[error("invalid agent configuration: {0}")]
    InvalidConfig(String),

    #[error("failed to spawn process '{command}': {source}")]
    ProcessSpawn {
        command: String,
        #[source]
        source: std::io::Error,
    },

    #[error("process '{command}' failed (exit code {code:?}): {stderr}")]
    ProcessFailed {
        command: String,
        code: Option<i32>,
        stderr: String,
    },

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("HTTP request error: {0}")]
    Http(#[from] reqwest::Error),

    #[error("JSON serialization error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("JSON-RPC error ({code}): {message}")]
    Rpc { code: i64, message: String },

    #[error("protocol error: {0}")]
    Protocol(String),

    #[error("operation timed out: {0}")]
    Timeout(String),
}
