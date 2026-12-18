//! The real backend against real processes and files.
#![allow(clippy::unwrap_used)]

use rhaitool::real::RealBackend;
use rhaitool_core::effect::{Backend, Call, Failure, Kind, Op, Site};
use std::time::{Duration, Instant};

fn call(op: Op, deadline: Duration) -> Call {
    Call {
        connector: "test",
        function: String::new(),
        invocation: 0,
        subject: String::new(),
        site: Site::default(),
        kind: Kind::Read,
        op,
        deadline,
        parses_output: true,
    }
}

fn exec(argv: &[&str], deadline: Duration) -> Call {
    call(Op::Exec { argv: argv.iter().map(|a| a.to_string()).collect() }, deadline)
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
fn an_answer_larger_than_the_limit_is_not_cut_short() {
    let mut backend = RealBackend::default();
    let size = (rhaitool::real::ANSWER_LIMIT + 1).to_string();
    let result = backend.call(&exec(&["head", "-c", &size, "/dev/zero"], Duration::from_secs(30)));
    assert_eq!(result, Err(Failure::TooLarge(rhaitool::real::ANSWER_LIMIT)));
    let size = rhaitool::real::ANSWER_LIMIT.to_string();
    let out = backend.call(&exec(&["head", "-c", &size, "/dev/zero"], Duration::from_secs(30)));
    assert_eq!(out.map(|out| out.stdout.len()), Ok(rhaitool::real::ANSWER_LIMIT));
}

#[test]
fn a_command_past_its_deadline_is_killed() {
    let started = Instant::now();
    let result = RealBackend::default().call(&exec(&["sleep", "30"], Duration::from_millis(100)));
    assert_eq!(result, Err(Failure::Timeout));
    assert!(started.elapsed() < Duration::from_secs(5));
}

#[test]
fn a_timeout_takes_the_commands_children_with_it() {
    let marker = format!("rhaitool-test-{}", std::process::id());
    let script = format!("sleep 300 & exec -a {marker} sleep 300");
    let result =
        RealBackend::default().call(&exec(&["sh", "-c", &script], Duration::from_millis(200)));
    assert_eq!(result, Err(Failure::Timeout));

    std::thread::sleep(Duration::from_millis(200));
    let listing = RealBackend::default()
        .call(&exec(&["ps", "-eo", "pgid,args"], Duration::from_secs(10)))
        .unwrap();
    let listing = String::from_utf8_lossy(&listing.stdout).to_string();
    let survivors: Vec<&str> = listing.lines().filter(|line| line.contains("sleep 300")).collect();
    assert!(survivors.is_empty(), "left behind: {survivors:?}");
}

#[test]
fn a_child_that_outlives_the_command_and_holds_its_output_is_a_timeout() {
    let started = Instant::now();
    let result = RealBackend::default()
        .call(&exec(&["sh", "-c", "sleep 300 &"], Duration::from_millis(300)));
    assert_eq!(result, Err(Failure::Timeout));
    assert!(started.elapsed() < Duration::from_secs(5));
}

#[test]
fn replies_are_in_the_c_locale() {
    let out = RealBackend::default()
        .call(&exec(&["sh", "-c", "printf %s \"$LC_ALL\""], Duration::from_secs(10)));
    assert_eq!(out.unwrap().stdout, b"C");
}

#[test]
fn a_missing_program_and_a_missing_file_are_not_found() {
    let mut backend = RealBackend::default();
    let missing = exec(&["rhaitool-no-such-program"], Duration::from_secs(1));
    assert_eq!(backend.call(&missing), Err(Failure::NotFound));
    let file = call(Op::ReadFile { path: "/rhaitool/no/such/file".into() }, Duration::from_secs(1));
    assert_eq!(backend.call(&file), Err(Failure::NotFound));
}

#[test]
fn the_clock_is_after_2025() {
    let out = RealBackend::default().call(&call(Op::Clock, Duration::from_secs(1))).unwrap();
    let seconds: u64 = String::from_utf8(out.stdout).unwrap().parse().unwrap();
    assert!(seconds > 1_735_689_600);
}
