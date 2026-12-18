//! The one shape every failure has, from a connector to the command line: a code from a small
//! fixed set, for whatever sorts and counts failures, and a message, for whoever reads them.

use crate::effect::{Failure, Site};
use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[non_exhaustive]
pub enum Code {
    /// The script does not pass the compile-time checks.
    Compile,
    /// The script itself failed: a `throw`, a missing property, a type, the operation limit.
    Script,
    /// A connector refused an argument before making any call.
    InvalidArgument,
    /// Something the operation needs is not there.
    NotFound,
    /// The system or the tool said the caller may not.
    Denied,
    /// The call did not end within its deadline.
    Timeout,
    /// The call was ended by a signal.
    Interrupted,
    /// The call ended and its answer is not one the connector can read.
    InvalidAnswer,
    /// The tool ran and said no.
    Refused,
    /// The call could not be made or completed for a reason none of the above names.
    Failed,
}

impl Code {
    pub const ALL: [Self; 10] = [
        Self::Compile,
        Self::Script,
        Self::InvalidArgument,
        Self::NotFound,
        Self::Denied,
        Self::Timeout,
        Self::Interrupted,
        Self::InvalidAnswer,
        Self::Refused,
        Self::Failed,
    ];

    /// `not_found` to [`Code::NotFound`].
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|code| code.as_str() == text)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Compile => "compile",
            Self::Script => "script",
            Self::InvalidArgument => "invalid_argument",
            Self::NotFound => "not_found",
            Self::Denied => "denied",
            Self::Timeout => "timeout",
            Self::Interrupted => "interrupted",
            Self::InvalidAnswer => "invalid_answer",
            Self::Refused => "refused",
            Self::Failed => "failed",
        }
    }
}

impl fmt::Display for Code {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl From<&Failure> for Code {
    fn from(failure: &Failure) -> Self {
        match failure {
            Failure::NotFound => Self::NotFound,
            Failure::PermissionDenied => Self::Denied,
            Failure::Timeout => Self::Timeout,
            Failure::Interrupted => Self::Interrupted,
            Failure::TooLarge(_) => Self::InvalidAnswer,
            Failure::Other(_) => Self::Failed,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error {
    pub code: Code,
    pub message: String,
    /// Where in the script it surfaced. Line 0 is "not known".
    pub site: Site,
}

impl Error {
    pub fn new(code: Code, message: impl Into<String>) -> Self {
        Self { code, message: message.into(), site: Site::default() }
    }

    pub fn at(mut self, site: Site) -> Self {
        self.site = site;
        self
    }
}

/// `3:6: timeout: zfs list -H -o name tank: timed out`
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.site.line > 0 {
            write!(f, "{}:{}: ", self.site.line, self.site.column)?;
        }
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for Error {}
