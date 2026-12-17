//! The in-memory `zfs` against the real one: the same commands to both, answers compared.

use crate::real::RealBackend;
use rhaitool_core::connector::zfs;
use rhaitool_core::effect::{Backend, Call, Kind, Op, Output, Site};
use std::fmt::Write;
use std::time::Duration;

const DEADLINE: Duration = Duration::from_secs(60);

fn steps(pool: &str) -> Vec<Vec<String>> {
    let a = format!("{pool}/conformance");
    let b = format!("{a}/child");
    let orphan = format!("{pool}/conformance-missing/child");
    let c = format!("{pool}/conformance-bogus");
    let elsewhere = "rhaitool-no-such-pool/x".to_string();
    fn get<'a>(prop: &'a str, ds: &'a str) -> Vec<&'a str> {
        vec!["get", "-Hp", "-o", "value", prop, ds]
    }
    fn list(ds: &str) -> Vec<&str> {
        vec!["list", "-H", "-o", "name", ds]
    }
    let steps: Vec<Vec<&str>> = vec![
        list(pool),
        list(&a),
        get("mountpoint", &a),
        get("mountpoint", pool),
        vec!["create", "-o", "mountpoint=none", &orphan],
        vec!["create", "-o", "mountpoint=none", "-o", "quota=1G", &a],
        vec!["create", "-o", "mountpoint=none", &a],
        list(&a),
        get("mountpoint", &a),
        get("quota", &a),
        get("refquota", &a),
        get("reservation", &a),
        get("refreservation", &a),
        get("canmount", &a),
        get("readonly", &a),
        get("managed:volume", &a),
        vec!["set", "quota=2G", &a],
        get("quota", &a),
        vec!["set", "quota=none", &a],
        get("quota", &a),
        vec!["set", "managed:volume=photos", &a],
        get("managed:volume", &a),
        vec!["create", &b],
        get("mountpoint", &b),
        vec!["set", "mountpoint=/mnt/rhaitool-conformance", &a],
        get("mountpoint", &a),
        get("mountpoint", &b),
        vec!["set", "mountpoint=/mnt/rhaitool-conformance", &a],
        vec!["set", "quota=bogus", &a],
        vec!["create", "-o", "quota=bogus", &c],
        list(&c),
        list("rhaitool-no-such-pool"),
        vec!["create", "-o", "mountpoint=none", &elsewhere],
        list(&elsewhere),
        get("quota", &elsewhere),
        vec!["set", "quota=1G", &elsewhere],
    ];
    steps.into_iter().map(|step| step.into_iter().map(str::to_string).collect()).collect()
}

fn show(out: &Output) -> String {
    let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).trim_end().to_string();
    format!("exit {} | stdout {:?} | stderr {:?}", out.status, text(&out.stdout), text(&out.stderr))
}

/// The Markdown table of every step, and how many steps the model got wrong or could not answer.
pub fn zfs(pool: &str) -> (String, usize) {
    let mut real = RealBackend::default();
    let mut datasets = zfs::Datasets::from([(pool.to_string(), zfs::Properties::new())]);
    let mut table = String::from("| # | command | real | model | |\n|---|---|---|---|---|\n");
    let mut details = String::new();
    let mut wrong = 0;

    for (number, args) in steps(pool).iter().enumerate() {
        let number = number + 1;
        let argv: Vec<String> = std::iter::once("zfs".to_string()).chain(args.clone()).collect();
        let command = argv.join(" ");
        let call = Call {
            connector: "zfs",
            site: Site::default(),
            kind: Kind::Mutate,
            op: Op::Exec { argv },
            deadline: DEADLINE,
            parses_output: true,
        };
        let real_answer = real.call(&call);
        let model_answer = zfs::model(&mut datasets, args);
        let real_text = match &real_answer {
            Ok(out) => format!("exit {}", out.status),
            Err(failure) => failure.to_string(),
        };
        let (model_text, verdict) = match (&real_answer, &model_answer) {
            (_, None) => ("no answer".to_string(), "NO MODEL"),
            (Ok(real), Some(model)) if real == model => (format!("exit {}", model.status), "same"),
            (_, Some(model)) => (format!("exit {}", model.status), "DIFFERENT"),
        };
        // Writing to a String cannot fail.
        let _ =
            writeln!(table, "| {number} | `{command}` | {real_text} | {model_text} | {verdict} |");
        if verdict != "same" {
            wrong += 1;
            let real_shown = real_answer.as_ref().map_or_else(ToString::to_string, show);
            let model_shown = model_answer.as_ref().map_or("no answer".to_string(), show);
            let _ = writeln!(
                details,
                "\n{number}. `{command}`\n   - real: {real_shown}\n   - model: {model_shown}"
            );
        }
    }
    (format!("{table}{details}"), wrong)
}
