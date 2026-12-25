//! Generated tests: replay a script against the in-memory backend under each kind of failure each
//! of its calls can meet, and a second one on each call made while recovering from the first, and
//! hold every replay to the same few properties.

use crate::changes::{self, Step};
use crate::connector::{Connector, Model, runtime};
use crate::effect::{Call, Fault, Kind, Shared, Site};
use crate::error::{Code, Error};
use crate::manual::{self, Guarantee};
use crate::mem::{Entry, MemBackend, World};
use crate::mutate::{Mutant, mutants};
use crate::runtime::site_of;
use rhai::debugger::DebuggerCommand;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

type Hits = Rc<RefCell<BTreeSet<Site>>>;

/// Runs with a second fault, on a call made while recovering from the first, per world. What is
/// over it is counted and shown, not run.
pub const RECOVERY_BUDGET: usize = 2000;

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
    /// What the success of each connector function rests on, where its doc comment says.
    pub guarantees: BTreeMap<String, Guarantee>,
    /// Connector functions that made a mutating call in some run without faults.
    pub mutating: BTreeSet<String>,
    /// Successful changes by a function whose success is observed, with no read back after them.
    pub unobserved: Vec<String>,
}

#[derive(Debug)]
pub struct MutantReport {
    pub site: Site,
    pub from: &'static str,
    pub to: &'static str,
    pub line: String,
    /// `None`: no world's run without faults differs from the script's.
    pub killed_by: Option<String>,
    /// A call no model answered in the changed script's runs, where it differed only so.
    pub unanswered: Option<String>,
}

#[derive(Debug)]
pub struct WorldReport {
    pub name: String,
    /// What is wrong with the runs without faults. Faults are generated only when this is empty.
    pub base: Vec<String>,
    pub calls: Vec<CallReport>,
    /// What each connector function changed in the run without faults.
    pub changes: Vec<Step>,
    /// Runs with a fault on a recovery call that the budget left out.
    pub unexplored: usize,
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
    /// Calls no model answered, in the faulted run or the run after it: what the run would have
    /// shown is not known.
    pub unanswered: Vec<String>,
    /// The calls made after the fault by the same connector function, while it found out how
    /// the faulted call ended, each under each fault that applies to it. Only for a first fault.
    pub recovery: Vec<CallReport>,
}

impl CallReport {
    /// Every problem under this call, with what led to it.
    fn problems(&self, at: &str, all: &mut Vec<String>) {
        for (fault, outcome) in &self.faults {
            let at = format!("{at} `{}`, {}", self.call, fault.name());
            all.extend(outcome.problems.iter().map(|problem| format!("{at}: {problem}")));
            let unanswered = outcome.unanswered.iter();
            all.extend(unanswered.map(|why| format!("{at}: the model does not answer: {why}")));
            for recovery in &outcome.recovery {
                recovery.problems(&format!("{at}, then"), all);
            }
        }
    }

    pub fn faults_injected(&self) -> usize {
        let recovery = |outcome: &Outcome| -> usize {
            outcome.recovery.iter().map(CallReport::faults_injected).sum()
        };
        self.faults.iter().map(|(_, outcome)| 1 + recovery(outcome)).sum()
    }
}

impl Report {
    pub fn violations(&self) -> Vec<String> {
        let mut all = Vec::new();
        for world in &self.worlds {
            all.extend(world.base.iter().map(|problem| format!("{}: {problem}", world.name)));
            for (number, call) in world.calls.iter().enumerate() {
                call.problems(&format!("{}, call {}", world.name, number + 1), &mut all);
            }
        }
        all.extend(self.unobserved.iter().cloned());
        for name in self.mutating.iter().filter(|name| !self.guarantees.contains_key(*name)) {
            all.push(format!(
                "{name} changes something and does not say what its success rests on \
                 (`Success is acknowledged` or `Success is observed`)"
            ));
        }
        let unpromised =
            self.connector_calls.keys().filter(|name| !self.promises.contains_key(*name));
        all.extend(unpromised.map(|name| format!("{name} does not say what it promises")));
        for mutant in self.mutants.iter().filter(|mutant| mutant.killed_by.is_none()) {
            let (site, from, to) = (mutant.site, mutant.from, mutant.to);
            let to = if to.is_empty() { "nothing".to_string() } else { format!("`{to}`") };
            let told = match &mutant.unanswered {
                None => "gives the same runs in every world".to_string(),
                Some(why) => format!("differs only where the model does not answer: {why}"),
            };
            all.push(format!(
                "{}:{}: `{from}` changed to {to} {told}: `{}`",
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
    starts: Vec<(Call, World)>,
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
    guarantees: BTreeMap<String, Guarantee>,
    mutating: BTreeSet<String>,
    unobserved: Vec<String>,
}

impl Checker<'_> {
    fn run(&mut self, world: &World, inject: &[(usize, Fault)]) -> Run {
        let source = self.source;
        self.run_source(source, true, world, inject, false)
    }

    /// A mutant's runs count no coverage: a node only a mutant reaches is not tested.
    fn run_source(
        &mut self,
        source: &str,
        covers: bool,
        world: &World,
        inject: &[(usize, Fault)],
        changes: bool,
    ) -> Run {
        self.runs += 1;
        let mem = MemBackend::new(world.clone(), &self.models, inject);
        let mem = Rc::new(RefCell::new(if changes { mem.recording_changes() } else { mem }));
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
            starts: mem.starts.clone().unwrap_or_default(),
            printed,
        }
    }

    /// The first world whose run without faults tells the mutant apart, if any does; else the
    /// first call no model answered in the mutant's runs, if any.
    fn kill(
        &mut self,
        mutant: &Mutant,
        originals: &[(&str, &World, Run)],
    ) -> (Option<String>, Option<String>) {
        let mut unanswered = None;
        for (name, world, original) in originals {
            let mutated = self.run_source(&mutant.source, false, world, &[], false);
            if let Some(why) = mutated.unsupported.first() {
                unanswered.get_or_insert_with(|| format!("{name}: {why}"));
                continue;
            }
            if original.observed() != mutated.observed() {
                return (Some((*name).to_string()), None);
            }
        }
        (None, unanswered)
    }

    fn world(&mut self, name: &str, world: &World) -> WorldReport {
        let mut report = WorldReport {
            name: name.to_string(),
            base: Vec::new(),
            calls: Vec::new(),
            changes: Vec::new(),
            unexplored: 0,
        };
        let owned = |program: &&String| self.models.iter().any(|m| m.program == program.as_str());
        let unowned = world.programs.keys().filter(|program| !owned(program));
        report.base.extend(unowned.map(|program| format!("no model owns `{program}`")));
        if !report.base.is_empty() {
            return report;
        }
        let source = self.source;
        let clean = self.run_source(source, true, world, &[], true);
        report.base.extend(clean.unsupported.iter().cloned());
        if let Err(why) = &clean.result {
            report.base.push(format!("the run without faults failed: {why}"));
        }
        if !report.base.is_empty() {
            return report;
        }

        report.changes = changes::steps(&clean.starts, &clean.world);
        let again = self.run(&clean.world, &[]);
        report.base.extend(again.unsupported.iter().map(|why| format!("a second run: {why}")));
        report.base.extend(not_converged(&again, &clean.world));
        self.observe(name, &clean);

        let mut budget = Budget { left: RECOVERY_BUDGET, over: 0 };
        for (index, entry) in clean.trace.iter().enumerate() {
            let faults = self.faults_at(world, &clean, &[], index, entry, &mut budget);
            report.calls.push(CallReport { call: entry.call.clone(), faults });
        }
        report.unexplored = budget.over;
        report
    }

    /// Each fault that applies to `entry`, the call at `index`, after the faults `earlier`.
    fn faults_at(
        &mut self,
        world: &World,
        clean: &Run,
        earlier: &[Injected],
        index: usize,
        entry: &Entry,
        budget: &mut Budget,
    ) -> Vec<(Fault, Outcome)> {
        let mut faults = Vec::new();
        for fault in applicable(entry) {
            let mut injected = earlier.to_vec();
            injected.push(Injected { index, fault, call: entry.call.clone() });
            let at: Vec<(usize, Fault)> = injected.iter().map(|i| (i.index, i.fault)).collect();
            let faulted = self.run(world, &at);
            let recovered = self.run(&faulted.world, &[]);
            let mut outcome = judge(&injected, &faulted, &recovered, clean);
            if earlier.is_empty() && outcome.problems.is_empty() && outcome.unanswered.is_empty() {
                outcome.recovery = self.recovery(world, clean, &injected, &faulted, budget);
            }
            faults.push((fault, outcome));
        }
        faults
    }

    /// The calls the faulted run made after the fault in the same invocation, each faulted in
    /// turn, as far as the budget goes.
    fn recovery(
        &mut self,
        world: &World,
        clean: &Run,
        injected: &[Injected],
        faulted: &Run,
        budget: &mut Budget,
    ) -> Vec<CallReport> {
        let Some(first) = injected.last() else {
            return Vec::new();
        };
        let mut reports = Vec::new();
        let after = faulted.trace.iter().enumerate().skip(first.index + 1);
        for (index, entry) in after.take_while(|(_, e)| e.call.invocation == first.call.invocation)
        {
            let runs = applicable(entry).count();
            if runs > budget.left {
                budget.over += runs;
                continue;
            }
            budget.left -= runs;
            let faults = self.faults_at(world, clean, injected, index, entry, budget);
            reports.push(CallReport { call: entry.call.clone(), faults });
        }
        reports
    }

    /// Holds every function that says its success is observed to a read of what it changed.
    fn observe(&mut self, world: &str, clean: &Run) {
        for (index, entry) in clean.trace.iter().enumerate() {
            let call = &entry.call;
            if call.kind != Kind::Mutate {
                continue;
            }
            let name = format!("{}::{}", call.connector, call.function);
            self.mutating.insert(name.clone());
            if self.guarantees.get(&name) != Some(&Guarantee::Observed) {
                continue;
            }
            let later = clean.trace.iter().skip(index + 1);
            let mut same = later.take_while(|e| e.call.invocation == call.invocation);
            if !same.any(|e| e.call.kind == Kind::Read && e.call.subject == call.subject) {
                self.unobserved.push(format!(
                    "{world}: {name} says its success is observed, and `{call}` was not read back"
                ));
            }
        }
    }
}

struct Budget {
    left: usize,
    over: usize,
}

#[derive(Clone)]
struct Injected {
    index: usize,
    fault: Fault,
    call: Call,
}

fn applicable(entry: &Entry) -> impl Iterator<Item = Fault> + '_ {
    Fault::ALL.into_iter().filter(|fault| {
        fault.applies_to(&entry.call) && (*fault != Fault::PartlyApplied || entry.can_be_partial)
    })
}

fn judge(injected: &[Injected], faulted: &Run, recovered: &Run, clean: &Run) -> Outcome {
    let code = faulted.result.as_ref().err().map(|error| error.code);
    let mut problems = Vec::new();
    let next = recovered.unsupported.iter().map(|why| format!("the next run: {why}"));
    let unanswered: Vec<String> = faulted.unsupported.iter().cloned().chain(next).collect();
    let outcome =
        |problems| Outcome { code, problems, unanswered: unanswered.clone(), recovery: Vec::new() };
    for Injected { index, call, .. } in injected {
        if faulted.trace.get(*index).map(|entry| &entry.call) != Some(call) {
            return outcome(vec!["the run is not deterministic".into()]);
        }
    }
    let after = |index: usize| faulted.trace.iter().skip(index + 1);
    let unread = injected.iter().find(|Injected { index, call, .. }| {
        !after(*index).take_while(|entry| entry.call.invocation == call.invocation).any(|entry| {
            entry.call.kind == Kind::Read
                && entry.call.connector == call.connector
                && entry.call.subject == call.subject
        })
    });
    let wanted: Vec<Code> = injected.iter().map(|i| i.fault.code(&i.call)).collect();
    match code {
        None if unread.is_some() => {
            problems.push(
                "the script reported success without reading again what the failed call was about"
                    .into(),
            );
        }
        None if !faulted.world.same_state(&clean.world) => {
            problems
                .push("the script reported success, and the state is not the one wanted".into());
        }
        None => {}
        Some(code) if !wanted.contains(&code) => {
            let names: Vec<&str> = injected.iter().map(|i| i.fault.name()).collect();
            problems.push(format!("reported as {code}, which a {} is not", names.join(" or a ")));
        }
        Some(_) => {}
    }
    for Injected { index, fault, call } in injected {
        if let (Fault::Interrupted, Some(next)) = (fault, after(*index).next()) {
            problems.push(format!("went on to `{}` after being interrupted", next.call));
        }
        let mutation = after(*index).find(|entry| entry.call.kind == Kind::Mutate);
        if let (Kind::Read, Some(mutation)) = (call.kind, mutation) {
            problems.push(format!("went on to `{}` after the read failed", mutation.call));
        }
    }
    match &recovered.result {
        Err(why) => problems.push(format!("the next run failed: {why}")),
        Ok(()) if !recovered.world.same_state(&clean.world) => {
            problems.push("the next run ends in a different state".into());
        }
        Ok(()) => {}
    }
    outcome(problems)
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
    let scratch: Shared = Rc::new(RefCell::new(MemBackend::new(World::default(), &models, &[])));
    let script = runtime(connectors, &scratch).compile(source)?;

    let functions = manual::of(connectors);
    let guarantees = functions
        .iter()
        .filter_map(|function| Some((function.name.clone(), function.guarantee()?)))
        .collect();
    let mut checker = Checker {
        source,
        connectors,
        models,
        hits: Hits::default(),
        runs: 0,
        guarantees,
        mutating: BTreeSet::new(),
        unobserved: Vec::new(),
    };
    let reports: Vec<WorldReport> =
        worlds.iter().map(|(name, world)| checker.world(name, world)).collect();

    let sound = worlds.iter().zip(&reports).filter(|(_, report)| report.base.is_empty());
    let sound: Vec<(&str, &World)> =
        sound.map(|((name, world), _)| (name.as_str(), world)).collect();
    let originals: Vec<(&str, &World, Run)> =
        sound.iter().map(|(name, world)| (*name, *world, checker.run(world, &[]))).collect();
    let mut changed = Vec::new();
    for mutant in mutants(&script.ast, source) {
        let (killed_by, unanswered) = checker.kill(&mutant, &originals);
        changed.push((mutant, killed_by, unanswered));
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
        promises: functions
            .iter()
            .map(|function| (function.name.clone(), function.promise()))
            .filter(|(_, promise)| !promise.is_empty())
            .collect(),
        guarantees: checker.guarantees.clone(),
        mutating: checker.mutating.clone(),
        unobserved: checker.unobserved.clone(),
        mutants: changed
            .into_iter()
            .map(|(Mutant { site, from, to, .. }, killed_by, unanswered)| MutantReport {
                site,
                from,
                to,
                line: line_of(&site),
                killed_by,
                unanswered,
            })
            .collect(),
    })
}
