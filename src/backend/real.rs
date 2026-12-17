//! The backend that touches the machine: forks with a deadline, reads files.

use crate::effect::{Backend, Call, Failure, Op, Output};
use std::io::{ErrorKind, Read};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct RealBackend {
    pub verbose: bool,
}

impl Backend for RealBackend {
    fn call(&mut self, call: &Call) -> Result<Output, Failure> {
        let started = Instant::now();
        let result = match &call.op {
            Op::Exec { argv } => exec(argv, call.deadline),
            Op::ReadFile { path } => std::fs::read(path).map(Output::ok).map_err(io_failure),
        };
        if self.verbose {
            let outcome = match &result {
                Ok(out) => format!("exit {}", out.status),
                Err(failure) => failure.to_string(),
            };
            eprintln!("rhaitool: {call} -> {outcome} ({} ms)", started.elapsed().as_millis());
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

fn exec(argv: &[String], deadline: Duration) -> Result<Output, Failure> {
    let (program, args) = argv.split_first().ok_or(Failure::Other("empty argv".into()))?;
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(io_failure)?;

    let mut stdout = child.stdout.take().expect("stdout is piped");
    let mut stderr = child.stderr.take().expect("stderr is piped");
    let out_reader = thread::spawn(move || {
        let mut buf = Vec::new();
        stdout.read_to_end(&mut buf).map(|_| buf)
    });
    let err_reader = thread::spawn(move || {
        let mut buf = Vec::new();
        stderr.read_to_end(&mut buf).map(|_| buf)
    });

    let started = Instant::now();
    let status = loop {
        match child.try_wait().map_err(io_failure)? {
            Some(status) => break status,
            None if started.elapsed() >= deadline => {
                // Kills the child only. A grandchild that holds the pipes open keeps the readers
                // below waiting; a process group or cgroup kill is what closes that gap.
                child.kill().map_err(io_failure)?;
                child.wait().map_err(io_failure)?;
                return Err(Failure::Timeout);
            }
            None => thread::sleep(Duration::from_millis(5)),
        }
    };

    let stdout = out_reader.join().expect("reader thread").map_err(io_failure)?;
    let stderr = err_reader.join().expect("reader thread").map_err(io_failure)?;
    match status.code() {
        Some(status) => Ok(Output { status, stdout, stderr }),
        None => Err(Failure::Interrupted),
    }
}
