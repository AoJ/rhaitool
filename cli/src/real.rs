//! The backend that touches the machine: forks with a deadline, reads files, reads the clock.

use rhaitool_core::effect::{Backend, Call, Failure, Op, Output};
use rustix::process::{Pid, Signal, kill_process_group};
use std::io::{ErrorKind, Read};
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const POLL: Duration = Duration::from_millis(5);

/// How long a killed command has to end before it is left behind. A process in uninterruptible
/// sleep, such as a zfs command on a suspended pool, does not end on SIGKILL until the kernel lets
/// it.
const REAP: Duration = Duration::from_secs(1);

/// The most of a command's stdout or stderr, or of a file, that is kept. A larger answer is
/// `invalid_answer`: the part kept would be read as all of it.
pub const ANSWER_LIMIT: usize = 16 << 20;

#[derive(Debug, Default)]
pub struct RealBackend {
    /// Told every call and how it ended.
    pub log: Option<fn(&str)>,
}

impl Backend for RealBackend {
    fn call(&mut self, call: &Call) -> Result<Output, Failure> {
        let started = Instant::now();
        let result = match &call.op {
            Op::Exec { argv } => exec(argv, call.deadline),
            Op::ReadFile { path } => read_file(path),
            Op::Clock => match SystemTime::now().duration_since(UNIX_EPOCH) {
                Ok(since) => Ok(Output::ok(since.as_secs().to_string())),
                Err(_) => Err(Failure::Other("the clock is before 1970".into())),
            },
        };
        if let Some(log) = self.log {
            let outcome = match &result {
                Ok(out) => format!("exit {}", out.status),
                Err(failure) => failure.to_string(),
            };
            let millis = started.elapsed().as_millis();
            log(&format!("{} {call} -> {outcome} ({millis} ms)", call.kind));
        }
        result
    }
}

fn io_failure(e: std::io::Error) -> Failure {
    match e.kind() {
        ErrorKind::NotFound => Failure::NotFound,
        ErrorKind::PermissionDenied => Failure::PermissionDenied,
        ErrorKind::Interrupted => Failure::Interrupted,
        _ => Failure::Other(e.to_string()),
    }
}

fn read_file(path: &str) -> Result<Output, Failure> {
    let file = std::fs::File::open(path).map_err(io_failure)?;
    bounded(file).map(Output::ok)
}

/// All of `source`, when it is no larger than [`ANSWER_LIMIT`]. A larger one is read to its end
/// and dropped, so a command writing it is not left blocked on a full pipe.
fn bounded(mut source: impl Read) -> Result<Vec<u8>, Failure> {
    let mut kept = Vec::new();
    let limit = u64::try_from(ANSWER_LIMIT).unwrap_or(u64::MAX);
    source.by_ref().take(limit + 1).read_to_end(&mut kept).map_err(io_failure)?;
    if kept.len() <= ANSWER_LIMIT {
        return Ok(kept);
    }
    std::io::copy(&mut source, &mut std::io::sink()).map_err(io_failure)?;
    Err(Failure::TooLarge(ANSWER_LIMIT))
}

fn exec(argv: &[String], deadline: Duration) -> Result<Output, Failure> {
    let (program, args) = argv.split_first().ok_or(Failure::Other("empty argv".into()))?;
    // LC_ALL=C: a connector tells replies apart by their text. A group of its own: a timeout
    // has to take the command's children with it, and they are found by the group.
    let mut child = Command::new(program)
        .args(args)
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0)
        .spawn()
        .map_err(io_failure)?;

    let outcome = finish(&mut child, Instant::now() + deadline);
    if outcome == Err(Failure::Timeout) {
        kill_group(&mut child);
    }
    outcome
}

fn finish(child: &mut Child, until: Instant) -> Result<Output, Failure> {
    let stdout = collect(child.stdout.take())?;
    let stderr = collect(child.stderr.take())?;

    let status = loop {
        match child.try_wait().map_err(io_failure)? {
            Some(status) => break status,
            None if Instant::now() >= until => return Err(Failure::Timeout),
            None => thread::sleep(POLL),
        }
    };

    // A descendant that outlives the command keeps the pipes open; the deadline covers that too.
    let stdout = receive(&stdout, until)?;
    let stderr = receive(&stderr, until)?;
    match status.code() {
        Some(status) => Ok(Output { status, stdout, stderr }),
        None => Err(Failure::Interrupted),
    }
}

type Collected = Receiver<Result<Vec<u8>, Failure>>;

fn collect(pipe: Option<impl Read + Send + 'static>) -> Result<Collected, Failure> {
    let pipe = pipe.ok_or(Failure::Other("the command's output is not a pipe".into()))?;
    let (sender, receiver) = channel();
    thread::spawn(move || {
        let read = bounded(pipe);
        // The receiver is gone when the deadline passed first; there is nobody left to tell.
        let _ = sender.send(read);
    });
    Ok(receiver)
}

fn receive(collected: &Collected, until: Instant) -> Result<Vec<u8>, Failure> {
    let left = until.saturating_duration_since(Instant::now());
    match collected.recv_timeout(left) {
        Ok(read) => read,
        Err(_) => Err(Failure::Timeout),
    }
}

/// Kills the command and everything still in its process group, and reaps the command if it ends
/// within [`REAP`]. A descendant that moved itself to another group or session is not reached;
/// only a cgroup holds those.
fn kill_group(child: &mut Child) {
    if let Some(group) = Pid::from_child(child).into() {
        // ESRCH is the only expected error: the group is already gone.
        let _ = kill_process_group(group, Signal::KILL);
    }
    let until = Instant::now() + REAP;
    while matches!(child.try_wait(), Ok(None)) && Instant::now() < until {
        thread::sleep(POLL);
    }
}
