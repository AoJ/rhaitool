//! The real backend against real processes and files.

use rhaitool::backend::real::RealBackend;
use rhaitool::effect::{Backend, Call, Failure, Kind, Op};
use std::time::{Duration, Instant};

fn exec(argv: &[&str], deadline: Duration) -> Call {
    let argv = argv.iter().map(|a| a.to_string()).collect();
    Call { kind: Kind::Read, op: Op::Exec { argv }, deadline, parses_output: true }
}

#[test]
fn output_and_status_come_back() {
    let mut backend = RealBackend::default();
    let out = backend.call(&exec(&["printf", "a\\nb"], Duration::from_secs(10))).unwrap();
    assert_eq!((out.status, out.stdout.as_slice()), (0, b"a\nb".as_slice()));
    let out = backend.call(&exec(&["false"], Duration::from_secs(10))).unwrap();
    assert_eq!(out.status, 1);
}

#[test]
fn a_command_past_its_deadline_is_killed() {
    let started = Instant::now();
    let result = RealBackend::default().call(&exec(&["sleep", "30"], Duration::from_millis(100)));
    assert_eq!(result, Err(Failure::Timeout));
    assert!(started.elapsed() < Duration::from_secs(5));
}

#[test]
fn a_missing_program_and_a_missing_file_are_not_found() {
    let mut backend = RealBackend::default();
    let call = exec(&["rhaitool-no-such-program"], Duration::from_secs(1));
    assert_eq!(backend.call(&call), Err(Failure::NotFound));
    let call = Call {
        kind: Kind::Read,
        op: Op::ReadFile { path: "/rhaitool/no/such/file".into() },
        deadline: Duration::from_secs(1),
        parses_output: true,
    };
    assert_eq!(backend.call(&call), Err(Failure::NotFound));
}
