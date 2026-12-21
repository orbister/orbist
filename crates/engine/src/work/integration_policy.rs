use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Diagnostic {
    MissingExecutable,
    MissingDependency,
    AuthExpired,
    NeedsAuthorization,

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExecutableState {
    Available,
    MissingFile,
    NotExecutable,
}
