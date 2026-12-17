use rhaitool::backend::mem::World;
use rhaitool::backend::real::RealBackend;
use rhaitool::check::check;
use rhaitool::connector::register_all;
use rhaitool::effect::Shared;
use rhaitool::runtime::Runtime;
use std::cell::RefCell;
use std::process::ExitCode;
use std::rc::Rc;

const USAGE: &str =
    "usage: rhaitool run [-v] <script>\n       rhaitool check <script> --world <world.json>...";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let outcome = match args.as_slice() {
        ["run", "-v", script] => run_script(script, true),
        ["run", script] => run_script(script, false),
        ["check", script, worlds @ ..] if !worlds.is_empty() => check_script(script, worlds),
        _ => Err(USAGE.to_string()),
    };
    match outcome {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("rhaitool: {why}");
            ExitCode::FAILURE
        }
    }
}

fn read(path: &str) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))
}

fn run_script(script: &str, verbose: bool) -> Result<(), String> {
    let source = read(script)?;
    let backend: Shared = Rc::new(RefCell::new(RealBackend { verbose }));
    let mut rt = Runtime::new();
    register_all(&mut rt, &backend);
    let ast = rt.compile(&source).map_err(|e| format!("{script}: {e}"))?;
    rt.run(&ast).map_err(|e| format!("{script}: {e}"))
}

fn check_script(script: &str, args: &[&str]) -> Result<(), String> {
    let source = read(script)?;
    let mut worlds = Vec::new();
    for pair in args.chunks(2) {
        let [flag, path] = pair else { return Err(USAGE.to_string()) };
        if *flag != "--world" {
            return Err(USAGE.to_string());
        }
        let world: World =
            serde_json::from_str(&read(path)?).map_err(|e| format!("{path}: {e}"))?;
        worlds.push(world);
    }

    let report = check(&source, &worlds, &register_all).map_err(|e| format!("{script}: {e}"))?;
    for violation in &report.violations {
        eprintln!("violation: {violation}");
    }
    for node in &report.uncovered {
        eprintln!("not executed: {script}:{node}");
    }
    let summary = format!(
        "{script}: {} run(s) over {} world(s), {} call(s) faulted, {} violation(s), {} node(s) not executed",
        report.runs,
        worlds.len(),
        report.calls,
        report.violations.len(),
        report.uncovered.len()
    );
    match report.passed() {
        true => {
            eprintln!("rhaitool: {summary}");
            Ok(())
        }
        false => Err(summary),
    }
}
