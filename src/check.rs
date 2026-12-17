//! Generated tests: replay a script against the in-memory backend under every failure each of its
//! calls can meet, and hold every replay to the same few properties.

use crate::backend::mem::{Entry, MemBackend, World};
use crate::effect::{Fault, Kind, Shared};
use crate::runtime::Runtime;
use rhai::debugger::DebuggerCommand;
use std::cell::RefCell;
use std::collections::BTreeSet;
use std::rc::Rc;

/// Registers the connectors a script may use.
pub type Setup<'a> = &'a dyn Fn(&mut Runtime, &Shared);

type Hits = Rc<RefCell<BTreeSet<(usize, usize)>>>;

#[derive(Debug, Default)]
pub struct Report {
    pub runs: usize,
    pub calls: usize,
    pub violations: Vec<String>,
    /// `line:column` and source line of every node no run executed.
    pub uncovered: Vec<String>,
}

impl Report {
    pub fn passed(&self) -> bool {
        self.violations.is_empty() && self.uncovered.is_empty()
    }
}

struct Run {
    result: Result<(), String>,
    world: World,
    trace: Vec<Entry>,
    unsupported: Vec<String>,
}

fn run(
    source: &str,
    world: &World,
    inject: Option<(usize, Fault)>,
    setup: Setup,
    hits: &Hits,
) -> Run {
    let mem = Rc::new(RefCell::new(MemBackend::new(world.clone(), inject)));
    let shared: Shared = mem.clone();
    let mut rt = Runtime::new();
    setup(&mut rt, &shared);
    rt.engine.on_print(|_| {});
    rt.engine.on_debug(|_, _, _| {});
    let seen = hits.clone();
    #[allow(deprecated)] // rhai marks the debugger interface volatile, not deprecated
    rt.engine.register_debugger(
        |_, debugger| debugger,
        move |_, _, _, _, pos| {
            if let (Some(line), Some(column)) = (pos.line(), pos.position()) {
                seen.borrow_mut().insert((line, column));
            }
            Ok(DebuggerCommand::StepInto)
        },
    );
    let result = rt.compile(source).and_then(|ast| rt.run(&ast));
    drop(rt);
    let mem = mem.borrow();
    Run {
        result,
        world: mem.world.clone(),
        trace: mem.trace.clone(),
        unsupported: mem.unsupported.clone(),
    }
}

/// `Err` when the script does not compile; otherwise the report of every generated run.
pub fn check(source: &str, worlds: &[World], setup: Setup) -> Result<Report, String> {
    let nodes = nodes_of(source, setup)?;
    let hits: Hits = Hits::default();
    let mut report = Report::default();

    for (number, world) in worlds.iter().enumerate() {
        let world_name = format!("world {}", number + 1);
        let clean = run(source, world, None, setup, &hits);
        report.runs += 1;
        report.calls += clean.trace.len();
        for call in &clean.unsupported {
            report.violations.push(format!("{world_name}: no model answers `{call}`"));
        }
        if let Err(why) = &clean.result {
            report.violations.push(format!("{world_name}: the run without faults failed: {why}"));
            continue;
        }

        let again = run(source, &clean.world, None, setup, &hits);
        report.runs += 1;
        if let Some(problem) = not_converged(&again, &clean.world) {
            report.violations.push(format!("{world_name}: a second run is not a no-op: {problem}"));
        }

        for (index, entry) in clean.trace.iter().enumerate() {
            for fault in Fault::ALL.into_iter().filter(|fault| fault.applies_to(&entry.call)) {
                let label = format!("{world_name}, call {} `{}`, {fault:?}", index + 1, entry.call);
                let faulted = run(source, world, Some((index, fault)), setup, &hits);
                let recovered = run(source, &faulted.world, None, setup, &hits);
                report.runs += 2;

                if faulted.trace.get(index).map(|e| &e.call) != Some(&entry.call) {
                    report.violations.push(format!("{label}: the run is not deterministic"));
                    continue;
                }
                if faulted.result.is_ok() {
                    report.violations.push(format!("{label}: the script reported success"));
                }
                let later = &faulted.trace[index + 1..];
                let mutation = later.iter().find(|e| e.call.kind == Kind::Mutate);
                if let (Kind::Read, Some(mutation)) = (entry.call.kind, mutation) {
                    let call = &mutation.call;
                    report
                        .violations
                        .push(format!("{label}: went on to `{call}` after the read failed"));
                }
                if let Err(why) = &recovered.result {
                    report.violations.push(format!("{label}: the next run failed: {why}"));
                } else if recovered.world != clean.world {
                    let found = format!("{label}: the next run ends in a different state");
                    report.violations.push(found);
                }
            }
        }
    }

    let hits = hits.borrow();
    let lines: Vec<&str> = source.lines().collect();
    for (line, column) in nodes.iter().filter(|node| !hits.contains(node)) {
        let text = lines.get(line - 1).map_or("", |l| l.trim());
        report.uncovered.push(format!("{line}:{column}: {text}"));
    }
    Ok(report)
}

fn not_converged(again: &Run, end: &World) -> Option<String> {
    if let Err(why) = &again.result {
        return Some(format!("it failed: {why}"));
    }
    if let Some(entry) = again.trace.iter().find(|e| e.call.kind == Kind::Mutate) {
        return Some(format!("it ran `{}`", entry.call));
    }
    (again.world != *end).then(|| "the state changed".to_string())
}

fn nodes_of(source: &str, setup: Setup) -> Result<BTreeSet<(usize, usize)>, String> {
    let scratch: Shared = Rc::new(RefCell::new(MemBackend::new(World::default(), None)));
    let mut rt = Runtime::new();
    setup(&mut rt, &scratch);
    let ast = rt.compile(source)?;
    let mut nodes = BTreeSet::new();
    ast.walk(&mut |path| {
        let pos = path.last().map(|node| node.position());
        if let Some((Some(line), Some(column))) = pos.map(|p| (p.line(), p.position())) {
            nodes.insert((line, column));
        }
        true
    });
    Ok(nodes)
}
