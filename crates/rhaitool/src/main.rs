#![allow(clippy::print_stdout, clippy::print_stderr)] // a command-line program's two outputs

use rhaitool::CONNECTORS;
use rhaitool::real::RealBackend;
use rhaitool_core::check::check;
use rhaitool_core::conformance::compare;
use rhaitool_core::connector::runtime;
use rhaitool_core::effect::Shared;
use rhaitool_core::error::Error;
use rhaitool_core::mem::World;
use rhaitool_core::report::witness;
use std::cell::RefCell;
use std::path::Path;
use std::process::ExitCode;
use std::rc::Rc;

const USAGE: &str = "usage: rhaitool run [-v] <script>
       rhaitool check <script> --world <world.json>...
       rhaitool conformance <connector> <target>";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let outcome = match args.as_slice() {
        ["run", "-v", script] => run_script(script, true),
        ["run", script] => run_script(script, false),
        ["check", script, worlds @ ..] if !worlds.is_empty() => check_script(script, worlds),
        ["conformance", connector, target] => conformance(connector, target),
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

fn name_of(path: &str) -> String {
    let name = Path::new(path).file_name().and_then(|name| name.to_str());
    name.unwrap_or(path).to_string()
}

/// `volumes.rhai:3:6: timeout: zfs list -H -o name tank: timed out`
fn located(path: &str, error: &Error) -> String {
    match error.site.line {
        0 => format!("{path}: {error}"),
        _ => format!("{path}:{error}"),
    }
}

fn run_script(path: &str, verbose: bool) -> Result<(), String> {
    let source = read(path)?;
    let log: Option<fn(&str)> = verbose.then_some(|line| eprintln!("rhaitool: {line}"));
    let backend: Shared = Rc::new(RefCell::new(RealBackend { log }));
    let rt = runtime(&CONNECTORS, &backend);
    let script = rt.compile(&source).map_err(|e| located(path, &e))?;
    rt.run(&script).map_err(|e| located(path, &e))
}

fn check_script(path: &str, args: &[&str]) -> Result<(), String> {
    let source = read(path)?;
    let mut worlds = Vec::new();
    for pair in args.chunks(2) {
        let ["--world", world_path] = pair else { return Err(USAGE.to_string()) };
        let world: World =
            serde_json::from_str(&read(world_path)?).map_err(|e| format!("{world_path}: {e}"))?;
        worlds.push((name_of(world_path), world));
    }

    let report = check(&source, &worlds, &CONNECTORS).map_err(|e| located(path, &e))?;
    print!("{}", witness(&name_of(path), &report));
    let summary = format!(
        "{path}: {} run(s), {} violation(s), {} node(s) not executed",
        report.runs,
        report.violations().len(),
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

fn conformance(name: &str, target: &str) -> Result<(), String> {
    let connector = CONNECTORS.iter().find(|connector| connector.name == name);
    let connector = connector.ok_or_else(|| format!("no connector {name}"))?;
    let (Some(model), Some(steps)) = (connector.model, connector.conformance) else {
        return Err(format!("the {name} connector has no model to hold to the real program"));
    };
    let (table, wrong) = compare(&mut RealBackend::default(), model, steps(target));
    print!("{table}");
    match wrong {
        0 => Ok(()),
        _ => Err(format!(
            "the {name} model differs from {} on {target} in {wrong} step(s)",
            model.program
        )),
    }
}
