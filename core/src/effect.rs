//! The effect boundary: what a connector may ask of the world, and what the world may answer.

use crate::error::Code;
use std::cell::RefCell;
use std::fmt;
use std::rc::Rc;
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Read,
    Mutate,
}

impl fmt::Display for Kind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Read => "read",
            Self::Mutate => "mutate",
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Op {
    Exec {
        argv: Vec<String>,
    },
    ReadFile {
        path: String,
    },
    /// Seconds since the Unix epoch, as decimal text.
    Clock,
}

/// Where in the script the call comes from. Line 0 is "not known".
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Site {
    pub line: usize,
    pub column: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Call {
    pub connector: &'static str,
    /// The connector function that made it, `ensure_dataset`; empty for a call no script made.
    pub function: String,
    /// Which call of a connector function made it, counted per run: every call that one script
    /// call causes has the same number.
    pub invocation: u64,
    /// What the call is about, named by the connector: `tank/a`, `tank/a quota`. Only a read of
    /// the same subject can find out how a failed change on it ended.
    pub subject: String,
    pub site: Site,
    pub kind: Kind,
    pub op: Op,
    pub deadline: Duration,
    /// Whether the caller interprets the bytes that come back. A call whose output is ignored
    /// cannot notice invalid data, so none is generated for it.
    pub parses_output: bool,
}

impl fmt::Display for Call {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.op {
            Op::Exec { argv } => {
                let shown: Vec<String> = argv.iter().map(|arg| argument(arg)).collect();
                f.write_str(&shown.join(" "))
            }
            Op::ReadFile { path } => write!(f, "read {path}"),
            Op::Clock => f.write_str("clock"),
        }
    }
}

/// An argument as a command line shows it: as it is where it cannot be mistaken for anything
/// else, quoted and escaped otherwise.
fn argument(arg: &str) -> String {
    let plain = |c: char| c.is_ascii_alphanumeric() || "-_./=:,@%+".contains(c);
    match !arg.is_empty() && arg.chars().all(plain) {
        true => arg.to_string(),
        false => format!("{arg:?}"),
    }
}

/// What came back from a call that ran to its end. For [`Op::ReadFile`] and [`Op::Clock`] the
/// answer is `stdout` and `status` is 0.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Output {
    pub status: i32,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

impl Output {
    pub fn ok(stdout: impl Into<Vec<u8>>) -> Self {
        Self { status: 0, stdout: stdout.into(), stderr: Vec::new() }
    }

    pub fn failed(status: i32, stderr: impl Into<Vec<u8>>) -> Self {
        Self { status, stdout: Vec::new(), stderr: stderr.into() }
    }
}

/// A call that did not run to its end.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    NotFound,
    PermissionDenied,
    Timeout,
    Interrupted,
    /// The answer is larger than the backend keeps; what it kept would be read as all of it.
    TooLarge(usize),
    Other(String),
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound => f.write_str("not found"),
            Self::PermissionDenied => f.write_str("permission denied"),
            Self::Timeout => f.write_str("timed out"),
            Self::Interrupted => f.write_str("interrupted"),
            Self::TooLarge(limit) => write!(f, "the answer is larger than {limit} bytes"),
            Self::Other(why) => f.write_str(why),
        }
    }
}

pub trait Backend {
    fn call(&mut self, call: &Call) -> Result<Output, Failure>;
}

pub type Shared = Rc<RefCell<dyn Backend>>;

/// The situations generated for every call a script makes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Fault {
    PermissionDenied,
    EmptyOutput,
    GarbledOutput,
    Timeout,
    UnexpectedStatus,
    Failure,
    Interrupted,
    AppliedThenFailed,
    AppliedThenTimeout,
    PartlyApplied,
}

impl Fault {
    pub const ALL: [Self; 10] = [
        Self::PermissionDenied,
        Self::EmptyOutput,
        Self::GarbledOutput,
        Self::Timeout,
        Self::UnexpectedStatus,
        Self::Failure,
        Self::Interrupted,
        Self::AppliedThenFailed,
        Self::AppliedThenTimeout,
        Self::PartlyApplied,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::PermissionDenied => "permission denied",
            Self::EmptyOutput => "empty output",
            Self::GarbledOutput => "garbled output",
            Self::Timeout => "timeout",
            Self::UnexpectedStatus => "unexpected status",
            Self::Failure => "failure",
            Self::Interrupted => "interrupted",
            Self::AppliedThenFailed => "applied, then failed",
            Self::AppliedThenTimeout => "applied, then timed out",
            Self::PartlyApplied => "partly applied",
        }
    }

    /// Whether the call took effect, wholly or in part, before the fault.
    pub fn applies_the_call(self) -> bool {
        matches!(self, Self::AppliedThenFailed | Self::AppliedThenTimeout | Self::PartlyApplied)
    }

    /// The code a script's failure must carry when this fault is what stopped it.
    pub fn code(self, call: &Call) -> Code {
        let exec = matches!(call.op, Op::Exec { .. });
        match self {
            Self::PermissionDenied => Code::Denied,
            Self::EmptyOutput | Self::GarbledOutput => Code::InvalidAnswer,
            Self::Timeout | Self::AppliedThenTimeout => Code::Timeout,
            Self::UnexpectedStatus | Self::AppliedThenFailed | Self::PartlyApplied => Code::Refused,
            Self::Failure if exec => Code::Refused,
            Self::Failure => Code::Failed,
            Self::Interrupted => Code::Interrupted,
        }
    }

    pub fn applies_to(self, call: &Call) -> bool {
        match (&call.op, self) {
            // Reading the clock is not a call that fails; what a test varies is its answer.
            (Op::Clock, _) => false,
            (_, Self::EmptyOutput | Self::GarbledOutput) => call.parses_output,
            (op, Self::UnexpectedStatus) => matches!(op, Op::Exec { .. }),
            (op, Self::AppliedThenFailed | Self::PartlyApplied) => {
                call.kind == Kind::Mutate && matches!(op, Op::Exec { .. })
            }
            (_, Self::AppliedThenTimeout) => call.kind == Kind::Mutate,
            _ => true,
        }
    }

    /// What the world answers instead of the call's own answer. A fault that
    /// [applies the call](Self::applies_the_call) leaves the effect to the backend, which makes
    /// it before answering this.
    pub fn answer(self, call: &Call) -> Result<Output, Failure> {
        let exec = matches!(call.op, Op::Exec { .. });
        match self {
            Self::PermissionDenied if exec => Ok(Output::failed(1, "permission denied\n")),
            Self::PermissionDenied => Err(Failure::PermissionDenied),
            Self::EmptyOutput => Ok(Output::ok("")),
            Self::GarbledOutput => Ok(Output::ok(b"\xff\xfe\x00garbled\n\n\x1b[0m".to_vec())),
            Self::Timeout | Self::AppliedThenTimeout => Err(Failure::Timeout),
            Self::UnexpectedStatus => Ok(Output::failed(42, "")),
            Self::AppliedThenFailed | Self::PartlyApplied => Ok(Output::failed(1, "")),
            Self::Failure if exec => Ok(Output::failed(1, "")),
            Self::Failure => Err(Failure::Other("input/output error".into())),
            Self::Interrupted => Err(Failure::Interrupted),
        }
    }
}
