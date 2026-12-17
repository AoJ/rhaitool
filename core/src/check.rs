//! Generated tests: replay a script against the in-memory backend under every failure each of its
//! calls can meet, and hold every replay to the same few properties.

use crate::connector::{Connector, Model, runtime};
use crate::effect::{Call, Fault, Kind, Shared, Site};
use crate::error::{Code, Error};
use crate::manual;
use crate::mem::{Entry, MemBackend, World};
use crate::mutate::{Mutant, mutants};
use crate::runtime::site_of;
use rhai::debugger::DebuggerCommand;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

type Hits = Rc<RefCell<BTreeSet<Site>>>;

/// Everything `check` did and found: the evidence, not only the verdict.
#[derive(Debug, Default)]
pub struct Report {
    pub runs: usize,
    /// Every connector function the script calls, with where.
    pub connector_calls: BTreeMap<String, Vec<Site>>,
    pub worlds: Vec<WorldReport>,
    pub nodes: usize,
    /// Nodes no run executed, with their source line.
    pub uncovered: Vec<(Site, String)>,
    /// Every changed condition, and the world that told it apart from the script.
    pub mutants: Vec<MutantReport>,
    /// What each connector function promises, from its doc comment.
    pub promises: BTreeMap<String, String>,
}

#[derive(Debug)]
pub struct MutantReport {
    pub site: Site,
    pub from: &'static str,
    pub to: &'static str,
    pub line: String,
    /// `None`: no world's run without faults differs from the script's.
    pub killed_by: Option<String>,
}

#[derive(Debug)]
pub struct WorldReport {
    pub name: String,
    /// What is wrong with the runs without faults. Faults are generated only when this is empty.
    pub base: Vec<String>,
    pub calls: Vec<CallReport>,
}

#[derive(Debug)]
pub struct CallReport {
    pub call: Call,
    /// One entry per fault that applies to the call.
    pub faults: Vec<(Fault, Outcome)>,
}

/// How a faulted run ended.
#[derive(Debug)]
pub struct Outcome {
    /// The code the script failed with; `None` when it reported success.
    pub code: Option<Code>,
    /// What the run, or the run after it, got wrong.
    pub problems: Vec<String>,
}

impl Report {
    pub fn violations(&self) -> Vec<String> {
        let mut all = Vec::new();
        for world in &self.worlds {
            all.extend(world.base.iter().map(|problem| format!("{}: {problem}", world.name)));
            for (number, call) in world.calls.iter().enumerate() {
                for (fault, Outcome { problems, .. }) in &call.faults {
                    let at = format!(
                        "{}, call {} `{}`, {}",
                        world.name,
                        number + 1,
                        call.call,
                        fault.name()
                    );
                    all.extend(problems.iter().map(|problem| format!("{at}: {problem}")));
                }
            }
        }
        let unpromised =
            self.connector_calls.keys().filter(|name| !self.promises.contains_key(*name));
        all.extend(unpromised.map(|name| format!("{name} does not say what it promises")));
        for mutant in self.mutants.iter().filter(|mutant| mutant.killed_by.is_none()) {
            let (site, from, to) = (mutant.site, mutant.from, mutant.to);
            let to = if to.is_empty() { "nothing".to_string() } else { format!("`{to}`") };
            all.push(format!(
                "{}:{}: `{from}` changed to {to} gives the same runs in every world: `{}`",
                site.line, site.column, mutant.line
            ));
        }
        all
    }

    pub fn passed(&self) -> bool {
        self.violations().is_empty() && self.uncovered.is_empty()
    }
}

struct Run {
    result: Result<(), Error>,
    world: World,
    trace: Vec<Entry>,
    unsupported: Vec<String>,
    printed: Vec<String>,
}

impl Run {
    /// What a mutant has to differ in to be told apart from the script.
    fn observed(&self) -> (Option<Code>, Vec<String>, &World, &[String]) {
        let code = self.result.as_ref().err().map(|error| error.code);
        let calls = self.trace.iter().map(|entry| entry.call.to_string()).collect();
        (code, calls, &self.world, &self.printed)
    }
}

struct Checker<'a> {
    source: &'a str,
    connectors: &'a [Connector],
    models: Vec<Model>,
    hits: Hits,
    runs: usize,
}

impl Checker<'_> {
    fn run(&mut self, world: &World, inject: Option<(usize, Fault)>) -> Run {
        let source = self.source;
        self.run_source(source, true, world, inject)
    }

    /// A mutant's runs count no coverage: a node only a mutant reaches is not tested.
    fn run_source(
        &mut self,
        source: &str,
        covers: bool,
        world: &World,
        inject: Option<(usize, Fault)>,
    ) -> Run {
        self.runs += 1;
        let mem = Rc::new(RefCell::new(MemBackend::new(world.clone(), &self.models, inject)));
        let shared: Shared = mem.clone();
        let mut rt = runtime(self.connectors, &shared);
        let printed: Rc<RefCell<Vec<String>>> = Rc::default();
        let into = printed.clone();
        rt.engine.on_print(move |text| into.borrow_mut().push(text.to_string()));
        rt.engine.on_debug(|_, _, _| {});
        if covers {
            let seen = self.hits.clone();
            #[allow(deprecated)] // rhai marks the debugger interface volatile, not deprecated
            rt.engine.register_debugger(
                |_, debugger| debugger,
                move |_, _, _, _, pos| {
                    seen.borrow_mut().extend(site_of(pos));
                    Ok(DebuggerCommand::StepInto)
                },
            );
        }
        let result = rt.compile(source).and_then(|script| rt.run(&script));
        drop(rt);
        let mem = mem.borrow();
        let printed = printed.borrow().clone();
        Run {
            result,
            world: mem.world.clone(),
            trace: mem.trace.clone(),
            unsupported: mem.unsupported.clone(),
            printed,
        }
    }

    /// The first world whose run without faults tells the mutant apart, if any does.
    fn kill(&mut self, mutant: &Mutant, originals: &[(&str, &World, Run)]) -> Option<String> {
        for (name, world, original) in originals {
            let mutated = self.run_source(&mutant.source, false, world, None);
            if original.observed() != mutated.observed() {
                return Some((*name).to_string());
            }
        }
        None
    }

    fn world(&mut self, name: &str, world: &World) -> WorldReport {
        let mut report =
            WorldReport { name: name.to_string(), base: Vec::new(), calls: Vec::new() };
        let owned = |program: &&String| self.models.iter().any(|m| m.program == program.as_str());
        let unowned = world.programs.keys().filter(|program| !owned(program));
        report.base.extend(unowned.map(|program| format!("no model owns `{program}`")));
        if !report.base.is_empty() {
            return report;
        }
        let clean = self.run(world, None);
        report.base.extend(clean.unsupported.iter().cloned());
        if let Err(why) = &clean.result {
            report.base.push(format!("the run without faults failed: {why}"));
        }
        if !report.base.is_empty() {
            return report;
        }

        let again = self.run(&clean.world, None);
        report.base.extend(not_converged(&again, &clean.world));

        for (index, entry) in clean.trace.iter().enumerate() {
            let mut faults = Vec::new();
            let applies = |fault: &Fault| {
                fault.applies_to(&entry.call)
                    && (*fault != Fault::PartlyApplied || entry.can_be_partial)
            };
            for fault in Fault::ALL.into_iter().filter(applies) {
                let faulted = self.run(world, Some((index, fault)));
                let recovered = self.run(&faulted.world, None);
                faults
                    .push((fault, judge(index, &entry.call, fault, &faulted, &recovered, &clean)));
            }
            report.calls.push(CallReport { call: entry.call.clone(), faults });
        }
        report
    }
}

fn judge(
    index: usize,
    call: &Call,
    fault: Fault,
    faulted: &Run,
    recovered: &Run,
    clean: &Run,
) -> Outcome {
    let code = faulted.result.as_ref().err().map(|error| error.code);
    let mut problems = Vec::new();
    let (before, after) = faulted.trace.split_at(faulted.trace.len().min(index + 1));
    if before.last().map(|entry| &entry.call) != Some(call) || before.len() != index + 1 {
        return Outcome { code, problems: vec!["the run is not deterministic".into()] };
    }
    let verified = after
        .iter()
        .any(|entry| entry.call.kind == Kind::Read && entry.call.connector == call.connector);
    match code {
        None if !verified => {
            problems.push("the script reported success without finding out what happened".into());
        }
        None if !faulted.world.same_state(&clean.world) => {
            problems
                .push("the script reported success, and the state is not the one wanted".into());
        }
        None => {}
        Some(code) if code != fault.code(call) => {
            problems.push(format!("reported as {code}, which a {} is not", fault.name()));
        }
        Some(_) => {}
    }
    if let (Fault::Interrupted, Some(next)) = (fault, after.first()) {
        problems.push(format!("went on to `{}` after being interrupted", next.call));
    }
    let mutation = after.iter().find(|entry| entry.call.kind == Kind::Mutate);
    if let (Kind::Read, Some(mutation)) = (call.kind, mutation) {
        problems.push(format!("went on to `{}` after the read failed", mutation.call));
    }
    match &recovered.result {
        Err(why) => problems.push(format!("the next run failed: {why}")),
        Ok(()) if !recovered.world.same_state(&clean.world) => {
            problems.push("the next run ends in a different state".into());
        }
        Ok(()) => {}
    }
    Outcome { code, problems }
}

fn not_converged(again: &Run, end: &World) -> Option<String> {
    if let Err(why) = &again.result {
        return Some(format!("a second run failed: {why}"));
    }
    if let Some(entry) = again.trace.iter().find(|entry| entry.call.kind == Kind::Mutate) {
        return Some(format!("a second run is not a no-op: it ran `{}`", entry.call));
    }
    (!again.world.same_state(end)).then(|| "a second run changed the state".to_string())
}

/// `Err` when the script does not compile; otherwise the report of every generated run.
pub fn check(
    source: &str,
    worlds: &[(String, World)],
    connectors: &[Connector],
) -> Result<Report, Error> {
    let models: Vec<Model> = connectors.iter().filter_map(|connector| connector.model).collect();
    let scratch: Shared = Rc::new(RefCell::new(MemBackend::new(World::default(), &models, None)));
    let script = runtime(connectors, &scratch).compile(source)?;

    let mut checker = Checker { source, connectors, models, hits: Hits::default(), runs: 0 };
    let reports: Vec<WorldReport> =
        worlds.iter().map(|(name, world)| checker.world(name, world)).collect();

    let sound = worlds.iter().zip(&reports).filter(|(_, report)| report.base.is_empty());
    let sound: Vec<(&str, &World)> =
        sound.map(|((name, world), _)| (name.as_str(), world)).collect();
    let originals: Vec<(&str, &World, Run)> =
        sound.iter().map(|(name, world)| (*name, *world, checker.run(world, None))).collect();
    let mut changed = Vec::new();
    for mutant in mutants(&script.ast, source) {
        let killed_by = checker.kill(&mutant, &originals);
        changed.push((mutant, killed_by));
    }

    let hits = checker.hits.borrow();
    let lines: Vec<&str> = source.lines().collect();
    let line_of = |site: &Site| {
        let text = site.line.checked_sub(1).and_then(|index| lines.get(index));
        text.map_or(String::new(), |line| line.trim().to_string())
    };
    let missed = script.nodes.iter().filter(|site| !hits.contains(site));
    Ok(Report {
        runs: checker.runs,
        connector_calls: script.connector_calls,
        worlds: reports,
        nodes: script.nodes.len(),
        uncovered: missed.map(|site| (*site, line_of(site))).collect(),
        promises: manual::of(connectors)
            .iter()
            .map(|function| (function.name.clone(), function.promise()))
            .filter(|(_, promise)| !promise.is_empty())
            .collect(),
        mutants: changed
            .into_iter()
            .map(|(Mutant { site, from, to, .. }, killed_by)| MutantReport {
                site,
                from,
                to,
                line: line_of(&site),
                killed_by,
            })
            .collect(),
    })
}
