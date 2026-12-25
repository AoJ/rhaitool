//! The witness of a check as Markdown: what the script calls, what each run was put through, and
//! how each ended.

use crate::changes::Step;
use crate::check::{CallReport, Outcome, Report, WorldReport};
use crate::effect::{Fault, Kind};
use std::collections::BTreeMap;
use std::fmt::Write;

const BROKEN: &str = "**BROKEN**";
const NOT_APPLICABLE: &str = "–";
const RECOVERED: &str = "recovered";
const UNANSWERED: &str = "**UNANSWERED**";

pub fn witness(script: &str, report: &Report) -> String {
    let mut out = String::new();
    let violations = report.violations();
    let verdict = if report.passed() { "PASS" } else { "FAIL" };
    let faulted: usize =
        report.worlds.iter().flat_map(|w| &w.calls).map(CallReport::faults_injected).sum();
    let unexplored: usize = report.worlds.iter().map(|world| world.unexplored).sum();
    let executed = report.nodes - report.uncovered.len();

    // Writing to a String cannot fail; the results are discarded for that reason alone.
    let _ = writeln!(out, "# Witness: {script}\n");
    let _ = writeln!(out, "**{verdict}**\n");
    let _ = writeln!(out, "| | |\n|---|---|");
    let _ = writeln!(out, "| worlds | {} |", report.worlds.len());
    let _ = writeln!(out, "| runs | {} |", report.runs);
    let _ = writeln!(out, "| faults injected | {faulted} |");
    let _ = writeln!(out, "| runs with a fault on a recovery call left out | {unexplored} |");
    let _ = writeln!(out, "| violations | {} |", violations.len());
    let _ = writeln!(out, "| script nodes executed | {executed} of {} |", report.nodes);
    let killed = report.mutants.iter().filter(|mutant| mutant.killed_by.is_some()).count();
    let _ = writeln!(
        out,
        "| conditions changed and told apart | {killed} of {} |",
        report.mutants.len()
    );

    let _ = writeln!(out, "\n## What the script calls\n");
    let _ = writeln!(out, "| connector | function | at line |\n|---|---|---|");
    for (name, sites) in &report.connector_calls {
        let (connector, function) = name.split_once("::").unwrap_or(("", name));
        let lines: Vec<String> = sites.iter().map(|site| site.line.to_string()).collect();
        let _ = writeln!(out, "| {connector} | {function} | {} |", lines.join(", "));
    }
    for name in report.connector_calls.keys() {
        let promise = report.promises.get(name).map_or("No promise.", String::as_str);
        let _ = writeln!(out, "\n**{name}**: {promise} (`rhaitool man {name}`)");
    }

    for world in &report.worlds {
        world_section(&mut out, world, "");
    }

    if !report.mutants.is_empty() {
        let _ = writeln!(out, "\n## Conditions changed\n");
        let _ =
            writeln!(out, "| line:column | source | change | told apart by |\n|---|---|---|---|");
        for mutant in &report.mutants {
            let to = if mutant.to.is_empty() { "nothing" } else { mutant.to };
            let by = mutant.killed_by.as_deref().unwrap_or(BROKEN);
            let _ = writeln!(
                out,
                "| {}:{} | {} | {} → {} | {by} |",
                mutant.site.line,
                mutant.site.column,
                cell_code(&mutant.line),
                cell_code(mutant.from),
                cell_code(to)
            );
        }
    }

    if !report.uncovered.is_empty() {
        let _ = writeln!(out, "\n## Not executed by any run\n");
        let _ = writeln!(out, "| line:column | source |\n|---|---|");
        for (site, text) in &report.uncovered {
            let _ = writeln!(out, "| {}:{} | `{text}` |", site.line, site.column);
        }
    }

    violations_section(&mut out, &violations);
    out.push_str(&legend());
    out
}

fn violations_section(out: &mut String, violations: &[String]) {
    if !violations.is_empty() {
        let _ = writeln!(out, "\n## Violations\n");
        for violation in violations {
            let _ = writeln!(out, "- {violation}");
        }
    }
}

/// What the cells of a witness mean.
pub fn legend() -> String {
    let mut out = String::new();
    let _ = writeln!(out, "\n## What a cell means\n");
    let _ = writeln!(
        out,
        "A code: with that fault in place of the call's answer, the script failed with that code, \
         which is the code the fault calls for; it made no mutating call after a failed read; \
         and the next run without faults succeeded and ended in the same state as a run that \
         never saw the fault. `{RECOVERED}`: the script succeeded in spite of the fault, after \
         reading again what the call left behind, in the state a run without the fault ends in. \
         `{BROKEN}`: one of these did not hold, see Violations. `{UNANSWERED}`: the run, or the \
         run after it, made a call no model answers, so how it would have ended is not known, \
         see Violations. A run that failed or recovered \
         as it should is run again for each call the connector function made after the fault, \
         with a second fault on that call: those are the faults while recovering, held to the \
         same rules, where either fault's code is the right one. `{NOT_APPLICABLE}`: the fault \
         does not apply to the call. A fault that applies to no call of a world has no column.\n\n\
         Faults: the call does not run and the answer is permission denied, empty output, \
         garbled output, a timeout, an unexpected exit status, a failure, or the script being \
         interrupted; or the call takes effect and then fails or times out; or it takes part of \
         its effect and fails, where the program's model has a partial effect.\n\n\
         Conditions changed: each comparison, `&&`, `||`, `!` and boolean constant of the script \
         is changed in turn, and the changed script is run without faults in every world. The \
         world named is the first in which it called, printed, failed or left something \
         differently. `{BROKEN}`: no world did, so nothing tests that condition, or it differed \
         only by a call no model answers.\n\n\
         What each connector function changed: the state the models hold, compared before and \
         after each connector function the script called, in the run without faults. A change \
         to something no model holds is not shown, and neither is what a tool derives from the \
         state it holds, such as a value a child inherits."
    );
    out
}

/// One world of a report, for a manual page: `preamble` comes right under its heading.
pub fn world(report: &Report, preamble: &str) -> String {
    let mut out = String::new();
    for world in &report.worlds {
        world_section(&mut out, world, preamble);
    }
    violations_section(&mut out, &report.violations());
    out
}

fn world_section(out: &mut String, world: &WorldReport, preamble: &str) {
    let _ = writeln!(out, "\n## {}\n", world.name);
    out.push_str(preamble);
    if !world.base.is_empty() {
        if !world.changes.is_empty() {
            changes_section(out, &world.changes);
        }
        let _ = writeln!(out, "No faults were generated:\n");
        for problem in &world.base {
            let _ = writeln!(out, "- {problem}");
        }
        return;
    }
    let _ = writeln!(out, "The run without faults succeeded, and a second run changed nothing.\n");
    changes_section(out, &world.changes);

    let mut by_connector: BTreeMap<(&str, Kind), usize> = BTreeMap::new();
    for call in &world.calls {
        *by_connector.entry((call.call.connector, call.call.kind)).or_default() += 1;
    }
    let _ = writeln!(out, "| connector | kind | calls |\n|---|---|---|");
    for ((connector, kind), count) in &by_connector {
        let _ = writeln!(out, "| {connector} | {kind} | {count} |");
    }

    let faults = used(world.calls.iter());
    let names: Vec<&str> = faults.iter().map(|fault| fault.name()).collect();
    let _ = writeln!(out, "\n| # | line | kind | call | {} |", names.join(" | "));
    let _ = writeln!(out, "|---|---|---|---|{}", "---|".repeat(names.len()));
    for (number, call) in world.calls.iter().enumerate() {
        let _ = writeln!(
            out,
            "| {} | {} | {} | {} | {} |",
            number + 1,
            call.call.site.line,
            call.call.kind,
            cell_code(&call.call.to_string()),
            cells(call, &faults)
        );
    }

    let mut recovering: Vec<(String, &CallReport)> = Vec::new();
    for (number, call) in world.calls.iter().enumerate() {
        for (fault, outcome) in &call.faults {
            let after = format!("{} {}", number + 1, fault.name());
            recovering.extend(outcome.recovery.iter().map(|recovery| (after.clone(), recovery)));
        }
    }
    if !recovering.is_empty() {
        let faults = used(recovering.iter().map(|(_, call)| *call));
        let names: Vec<&str> = faults.iter().map(|fault| fault.name()).collect();
        let _ = writeln!(out, "\nFaults while recovering:\n");
        let _ = writeln!(out, "| after | kind | call | {} |", names.join(" | "));
        let _ = writeln!(out, "|---|---|---|{}", "---|".repeat(names.len()));
        for (after, call) in &recovering {
            let (kind, cells) = (call.call.kind, cells(call, &faults));
            let call = cell_code(&call.call.to_string());
            let _ = writeln!(out, "| {after} | {kind} | {call} | {cells} |");
        }
    }
    if world.unexplored > 0 {
        let _ = writeln!(
            out,
            "\n{} runs with a fault on a recovery call were left out: the budget is {} per world.",
            world.unexplored,
            crate::check::RECOVERY_BUDGET
        );
    }
}

fn changes_section(out: &mut String, steps: &[Step]) {
    let _ = writeln!(out, "What each connector function changed, as the models hold it:\n");
    let _ = writeln!(out, "| # | line | function | what | before | after |");
    let _ = writeln!(out, "|---|---|---|---|---|---|");
    let shown = |value: &Option<serde_json::Value>| {
        value.as_ref().map_or(NOT_APPLICABLE.to_string(), |value| cell_code(&value.to_string()))
    };
    for (number, step) in steps.iter().enumerate() {
        let (number, line, function) = (number + 1, step.site.line, &step.function);
        if step.changes.is_empty() {
            let _ = writeln!(out, "| {number} | {line} | {function} | nothing | | |");
        }
        for change in &step.changes {
            let (what, before, after) =
                (cell_code(&change.path.join(" ")), shown(&change.before), shown(&change.after));
            let _ =
                writeln!(out, "| {number} | {line} | {function} | {what} | {before} | {after} |");
        }
    }
    let _ = writeln!(out);
}

/// `text` as code in a Markdown table cell, where a `|` would end the cell.
pub fn cell_code(text: &str) -> String {
    format!("`{}`", text.replace('|', "\\|"))
}

/// The faults that apply to at least one of the calls, in the order of [`Fault::ALL`].
fn used<'a>(calls: impl Iterator<Item = &'a CallReport> + Clone) -> Vec<Fault> {
    let applied = |fault: &Fault| calls.clone().any(|c| c.faults.iter().any(|(f, _)| f == fault));
    Fault::ALL.into_iter().filter(applied).collect()
}

fn cells(call: &CallReport, faults: &[Fault]) -> String {
    let cell = |fault: &Fault| match call.faults.iter().find(|(applied, _)| applied == fault) {
        None => NOT_APPLICABLE,
        Some((_, Outcome { unanswered, .. })) if !unanswered.is_empty() => UNANSWERED,
        Some((_, Outcome { code: Some(code), problems, .. })) if problems.is_empty() => {
            code.as_str()
        }
        Some((_, Outcome { code: None, problems, .. })) if problems.is_empty() => RECOVERED,
        Some(_) => BROKEN,
    };
    faults.iter().map(cell).collect::<Vec<_>>().join(" | ")
}
