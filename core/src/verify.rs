//! A model against the real program: the same commands to both, answers compared exactly.

use crate::connector::{Model, Verification};
use crate::effect::{Backend, Call, Kind, Op, Output, Site};
use std::fmt::Write;
use std::time::Duration;

const DEADLINE: Duration = Duration::from_secs(60);

fn show(out: &Output) -> String {
    let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).trim_end().to_string();
    format!("exit {} | stdout {:?} | stderr {:?}", out.status, text(&out.stdout), text(&out.stderr))
}

/// The Markdown table of every step, and how many steps the model got wrong or could not answer.
pub fn compare(real: &mut dyn Backend, model: Model, verify: Verification) -> (String, usize) {
    let Verification { mut state, steps } = verify;
    let mut table = String::from("| # | command | real | model | |\n|---|---|---|---|---|\n");
    let mut details = String::new();
    let mut wrong = 0;

    for (number, args) in steps.iter().enumerate() {
        let number = number + 1;
        let argv: Vec<String> =
            std::iter::once(model.program.to_string()).chain(args.iter().cloned()).collect();
        let call = Call {
            connector: model.program,
            function: String::new(),
            invocation: 0,
            subject: String::new(),
            site: Site::default(),
            kind: Kind::Mutate,
            op: Op::Exec { argv },
            deadline: DEADLINE,
            parses_output: true,
        };
        let command = call.to_string();
        let real_answer = real.call(&call);
        let model_answer = (model.answer)(&mut state, args);
        let real_text = match &real_answer {
            Ok(out) => format!("exit {}", out.status),
            Err(failure) => failure.to_string(),
        };
        let (model_text, verdict) = match (&real_answer, &model_answer) {
            (_, Err(why)) => (format!("unreadable state: {why}"), "NO MODEL"),
            (_, Ok(None)) => ("no answer".to_string(), "NO MODEL"),
            (Ok(real), Ok(Some(model))) if real == model => {
                (format!("exit {}", model.status), "same")
            }
            (_, Ok(Some(model))) => (format!("exit {}", model.status), "DIFFERENT"),
        };
        // Writing to a String cannot fail.
        let _ = writeln!(
            table,
            "| {number} | {} | {real_text} | {model_text} | {verdict} |",
            crate::report::cell_code(&command)
        );
        if verdict != "same" {
            wrong += 1;
            let real_shown = real_answer.as_ref().map_or_else(ToString::to_string, show);
            let model_shown = match &model_answer {
                Ok(Some(out)) => show(out),
                _ => model_text,
            };
            let _ = writeln!(
                details,
                "\n{number}. `{command}`\n   - real: {real_shown}\n   - model: {model_shown}"
            );
        }
    }
    (format!("{table}{details}"), wrong)
}
