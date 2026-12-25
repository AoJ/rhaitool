//! Manual pages, made from the connector functions themselves: the doc comment of each says what
//! it promises and shows it in ```` ```rhai ```` examples, and the page runs them.
//!
//! An example is a script. Its leading comments may give the world it starts in and the code it
//! fails with; without `fails`, it has to pass `check` under every generated fault.
//!
//! ````text
//! /// A parent that is not there:
//! /// ```rhai
//! /// // world: { "zfs": { "tank": {} } }
//! /// // fails: not_found
//! /// zfs::ensure_dataset("tank/a/b", #{});
//! /// ```
//! ````

use crate::check::check;
use crate::connector::{Connector, runtime};
use crate::effect::Shared;
use crate::error::Code;
use crate::mem::{MemBackend, World};
use crate::report;
use crate::runtime::Runtime;
use std::cell::RefCell;
use std::fmt::Write;
use std::rc::Rc;

/// A connector function as the engine describes it.
#[derive(Clone, Debug)]
pub struct Function {
    /// `zfs::ensure_dataset`
    pub name: String,
    pub params: Vec<String>,
    /// Whether it answers something; one that does is `must_use`.
    pub answers: bool,
    /// The doc comment, without the `///`.
    pub doc: Vec<String>,
}

/// What a function's success rests on, as its doc comment says in a sentence that begins
/// `Success is acknowledged` or `Success is observed`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Guarantee {
    /// The tool said the change was made, and that is taken at its word.
    Acknowledged,
    /// The change was read back after the tool said it was made.
    Observed,
}

impl Guarantee {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Acknowledged => "acknowledged",
            Self::Observed => "observed",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Example {
    pub title: String,
    pub script: String,
    pub world: String,
    pub fails_with: Option<String>,
}

impl Function {
    /// The text before the first example's title.
    pub fn promise(&self) -> String {
        let end = self.examples_start().unwrap_or(self.doc.len());
        let text: Vec<&str> = self.doc.iter().take(end).map(String::as_str).collect();
        text.join("\n").trim().to_string()
    }

    pub fn guarantee(&self) -> Option<Guarantee> {
        let promise = self.promise().replace('\n', " ");
        let said = |guarantee: Guarantee| {
            let sentence = format!("Success is {}", guarantee.as_str());
            promise.find(&sentence).map(|at| (at, guarantee))
        };
        [Guarantee::Acknowledged, Guarantee::Observed]
            .into_iter()
            .filter_map(said)
            .min_by_key(|(at, _)| *at)
            .map(|(_, guarantee)| guarantee)
    }

    pub fn usage(&self) -> String {
        format!("{}({})", self.name, self.params.join(", "))
    }

    /// The line where the first example's title is.
    fn examples_start(&self) -> Option<usize> {
        let fence = self.doc.iter().position(|line| line.trim() == "```rhai")?;
        let mut before = self.doc.iter().take(fence);
        Some(before.rposition(|line| !line.trim().is_empty()).unwrap_or(fence))
    }

    pub fn examples(&self) -> Vec<Example> {
        let mut found = Vec::new();
        let mut lines = self.doc.iter().enumerate();
        while let Some((at, line)) = lines.next() {
            if line.trim() != "```rhai" {
                continue;
            }
            let title = self.doc.iter().take(at).rev().find(|line| !line.trim().is_empty());
            let title = title.map_or("", |line| line.trim().trim_end_matches(':'));
            let body: Vec<&str> = lines
                .by_ref()
                .map(|(_, line)| line.as_str())
                .take_while(|l| l.trim() != "```")
                .collect();
            let field = |key: &str| {
                let prefix = format!("// {key}:");
                body.iter().find_map(|line| {
                    line.trim().strip_prefix(&prefix).map(|v| v.trim().to_string())
                })
            };
            found.push(Example {
                title: title.to_string(),
                script: body.join("\n"),
                world: field("world").unwrap_or_else(|| "{}".to_string()),
                fails_with: field("fails"),
            });
        }
        found
    }
}

/// Every function of every module registered in the runtime.
pub fn functions(rt: &Runtime) -> Vec<Function> {
    let Ok(json) = rt.engine.gen_fn_metadata_to_json(false) else {
        return Vec::new();
    };
    let Ok(json) = serde_json::from_str::<serde_json::Value>(&json) else {
        return Vec::new();
    };
    let mut all = Vec::new();
    let modules = json.get("modules").and_then(|m| m.as_object()).into_iter().flatten();
    for (module, content) in modules {
        let functions = content.get("functions").and_then(|f| f.as_array()).into_iter().flatten();
        for function in functions {
            let text = |key: &str| function.get(key).and_then(|v| v.as_str()).unwrap_or_default();
            let params = function.get("params").and_then(|p| p.as_array()).into_iter().flatten();
            let comments =
                function.get("docComments").and_then(|d| d.as_array()).into_iter().flatten();
            let returns = text("returnType");
            all.push(Function {
                name: format!("{module}::{}", text("name")),
                params: params
                    .filter_map(|p| p.get("name").and_then(|n| n.as_str()).map(str::to_string))
                    .collect(),
                answers: !matches!(returns, "" | "()") && !returns.starts_with("Result<()"),
                doc: comments
                    .filter_map(|c| c.as_str())
                    .flat_map(str::lines)
                    .map(|line| {
                        let line = line.trim_start();
                        let line = line.strip_prefix("///").unwrap_or(line);
                        line.strip_prefix(' ').unwrap_or(line).to_string()
                    })
                    .collect(),
            });
        }
    }
    all.sort_by(|a, b| a.name.cmp(&b.name));
    all
}

/// The functions of these connectors.
pub fn of(connectors: &[Connector]) -> Vec<Function> {
    let scratch: Shared = Rc::new(RefCell::new(MemBackend::new(World::default(), &[], &[])));
    functions(&runtime(connectors, &scratch))
}

/// The page of `function`, its examples run now, and what is wrong with it.
pub fn page(function: &Function, connectors: &[Connector]) -> (String, Vec<String>) {
    let mut out = String::new();
    let mut problems = Vec::new();
    let promise = function.promise();
    let examples = function.examples();
    if promise.is_empty() {
        problems.push(format!("{}: the doc comment does not say what it promises", function.name));
    }
    if examples.is_empty() {
        problems.push(format!("{}: the doc comment has no ```rhai example", function.name));
    }
    // Writing to a String cannot fail; the results are discarded for that reason alone.
    let _ = writeln!(out, "# {}\n\n`{}`\n\n{promise}", function.name, function.usage());
    for example in &examples {
        let preamble = format!("```rhai\n{}\n```\n\n", example.script.trim());
        match shown(example, &preamble, connectors) {
            Ok(text) => out.push_str(&text),
            Err(problem) => {
                let _ = writeln!(out, "\n## {}\n\n{preamble}**BROKEN**: {problem}", example.title);
                problems.push(format!("{}: {}: {problem}", function.name, example.title));
            }
        }
    }
    out.push_str(&report::legend());
    (out, problems)
}

fn shown(example: &Example, preamble: &str, connectors: &[Connector]) -> Result<String, String> {
    let world: World =
        serde_json::from_str(&example.world).map_err(|e| format!("the world: {e}"))?;
    let Some(code) = &example.fails_with else {
        let worlds = [(example.title.clone(), world)];
        let report = check(&example.script, &worlds, connectors).map_err(|e| e.to_string())?;
        let violations = report.violations();
        return match violations.is_empty() {
            true => Ok(report::world(&report, preamble)),
            false => Err(violations.join("; ")),
        };
    };
    let code = Code::parse(code).ok_or_else(|| format!("`fails: {code}` is not a code"))?;
    let models: Vec<_> = connectors.iter().filter_map(|connector| connector.model).collect();
    let mem = Rc::new(RefCell::new(MemBackend::new(world, &models, &[])));
    let shared: Shared = mem.clone();
    let rt = runtime(connectors, &shared);
    let error = match rt.compile(&example.script).and_then(|script| rt.run(&script)) {
        Ok(()) => return Err(format!("succeeded, where it should fail with {code}")),
        Err(error) if error.code != code => return Err(format!("failed with {error}")),
        Err(error) => error,
    };
    let mut out =
        format!("\n## {}\n\n{preamble}It fails with `{error}`, after:\n\n", example.title);
    let mem = mem.borrow();
    let _ = writeln!(out, "| # | kind | call |\n|---|---|---|");
    for (number, entry) in mem.trace.iter().enumerate() {
        let call = report::cell_code(&entry.call.to_string());
        let _ = writeln!(out, "| {} | {} | {call} |", number + 1, entry.call.kind);
    }
    Ok(out)
}

/// What is wrong with the documentation of every function of these connectors.
pub fn problems(connectors: &[Connector]) -> Vec<String> {
    of(connectors).iter().flat_map(|function| page(function, connectors).1).collect()
}
