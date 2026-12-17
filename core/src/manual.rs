//! Manual pages: what a connector function promises, and the witness of the cases that show it.

use crate::check::check;
use crate::connector::{Case, Connector, Function, runtime};
use crate::effect::Shared;
use crate::mem::{MemBackend, World};
use crate::report;
use crate::runtime::name_and_arity;
use std::cell::RefCell;
use std::collections::BTreeSet;
use std::fmt::Write;
use std::rc::Rc;

/// The page of `function` as its cases make it now, and what is wrong with the cases.
pub fn page(function: &Function, connectors: &[Connector]) -> (String, Vec<String>) {
    let mut out = String::new();
    let mut problems = Vec::new();
    // Writing to a String cannot fail; the results are discarded for that reason alone.
    let _ = writeln!(out, "# {}\n\n`{}`\n\n{}", function.name, function.usage, function.promise);
    for case in function.cases {
        let preamble = format!(
            "```rhai\n{}\n```\n\nWorld:\n\n```json\n{}\n```\n\n",
            case.script.trim(),
            case.world.trim()
        );
        match shown(case, &preamble, connectors) {
            Ok(text) => out.push_str(&text),
            Err(problem) => {
                let _ = writeln!(out, "\n## {}\n\n{preamble}**BROKEN**: {problem}", case.title);
                problems.push(format!("{}: {}: {problem}", function.name, case.title));
            }
        }
    }
    out.push_str(&report::legend());
    (out, problems)
}

fn shown(case: &Case, preamble: &str, connectors: &[Connector]) -> Result<String, String> {
    let world: World = serde_json::from_str(case.world).map_err(|e| format!("the world: {e}"))?;
    let Some(code) = case.fails_with else {
        let worlds = [(case.title.to_string(), world)];
        let report = check(case.script, &worlds, connectors).map_err(|e| e.to_string())?;
        let violations = report.violations();
        return match violations.is_empty() {
            true => Ok(report::world(&report, preamble)),
            false => Err(violations.join("; ")),
        };
    };
    let models: Vec<_> = connectors.iter().filter_map(|connector| connector.model).collect();
    let mem = Rc::new(RefCell::new(MemBackend::new(world, &models, None)));
    let shared: Shared = mem.clone();
    let rt = runtime(connectors, &shared);
    let error = match rt.compile(case.script).and_then(|script| rt.run(&script)) {
        Ok(()) => return Err(format!("succeeded, where it should fail with {code}")),
        Err(error) if error.code != code => return Err(format!("failed with {error}")),
        Err(error) => error,
    };
    let mut out = format!("\n## {}\n\n{preamble}It fails with `{error}`, after:\n\n", case.title);
    let mem = mem.borrow();
    let _ = writeln!(out, "| # | kind | call |\n|---|---|---|");
    for (number, entry) in mem.trace.iter().enumerate() {
        let _ = writeln!(out, "| {} | {} | `{}` |", number + 1, entry.call.kind, entry.call);
    }
    Ok(out)
}

/// Functions the connector registers without a page, and pages for functions it does not have.
pub fn unmatched(connector: &Connector) -> Vec<String> {
    let scratch: Shared = Rc::new(RefCell::new(MemBackend::new(World::default(), &[], None)));
    let rt = runtime(&[*connector], &scratch);
    let prefix = format!("{}::", connector.name);
    let registered: BTreeSet<String> = rt
        .engine
        .gen_fn_signatures(true)
        .iter()
        .filter_map(|signature| name_and_arity(signature))
        .map(|(name, _)| name)
        .filter(|name| name.starts_with(&prefix))
        .collect();
    let paged: BTreeSet<String> =
        connector.manual.iter().map(|function| function.name.to_string()).collect();
    let mut problems = Vec::new();
    problems.extend(registered.difference(&paged).map(|name| format!("{name} has no page")));
    problems.extend(paged.difference(&registered).map(|name| format!("{name} is not a function")));
    problems
}

/// Every problem with the connector's manual: a function without a page, a case that does not
/// show what it says, a committed page that is not the page its cases make.
pub fn problems(connector: &Connector) -> Vec<String> {
    let mut all = unmatched(connector);
    for function in connector.manual {
        let (fresh, problems) = page(function, &[*connector]);
        all.extend(problems);
        if fresh != function.page {
            all.push(format!(
                "the committed page of {} is stale; it is now:\n{fresh}",
                function.name
            ));
        }
    }
    all
}
