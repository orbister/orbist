use serde::{Deserialize, Serialize};

/// Structured, secret-free diagnostic explaining why an integration is not ready.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Diagnostic {
    /// The configured local executable path does not exist on this computer.
    MissingExecutable,
    /// The local executable exists but lacks execute permission or a required runtime dependency.
    MissingDependency,
    /// The service rejected the current credentials or token as expired/unauthorized.
    AuthExpired,
    /// The MCP server configuration exists (for example synced), but is not yet authorized on this computer.
    NeedsAuthorization,

    /// The service did not respond or failed the MCP handshake.
    Unreachable,
}

impl Diagnostic {
    #[must_use]
    pub const fn as_trace_str(self) -> &'static str {
        orbist_trace::skip!("Pure enum-to-label mapping for safe trace fields");
        match self {
            Self::MissingExecutable => "missing_executable",
            Self::MissingDependency => "missing_dependency",
            Self::AuthExpired => "auth_expired",
            Self::NeedsAuthorization => "needs_authorization",

            Self::Unreachable => "unreachable",
        }
    }
}

/// Local availability of a coordinator-launched MCP executable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExecutableState {
    /// Executable file exists and is runnable on this computer.
    Available,
    /// Configured executable path does not exist on this computer.
    MissingFile,
    /// Executable path exists but is not executable on this computer.
    NotExecutable,
}
