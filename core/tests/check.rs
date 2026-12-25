//! The properties `check` holds a run to, each shown failing on a connector that breaks it.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use rhai::{EvalAltResult, FuncRegistration, Map, Module, NativeCallContext};
use rhaitool_core::check::{Report, check};
use rhaitool_core::connector::{Connector, Cx, Model, lift};
use rhaitool_core::effect::{Fault, Kind, Op, Output};
use rhaitool_core::error::{Code, Error};
use rhaitool_core::mem::{World, typed};
use rhaitool_core::runtime::Runtime;
use serde_json::Value;
use std::collections::BTreeMap;
use std::time::Duration;

type Pairs = BTreeMap<String, String>;

/// `kv set k v k v…` sets every pair; stopped part way, it has set the first. `kv get k` answers
/// the value.
fn answer(state: &mut Value, args: &[String]) -> Result<Option<Output>, String> {
    set(state, args, usize::MAX)
}

fn partial(state: &mut Value, args: &[String]) -> Result<Option<Output>, String> {
    if args.len() < 5 {
        return Ok(None);
    }
    set(state, args, 1)
}

fn set(state: &mut Value, args: &[String], pairs: usize) -> Result<Option<Output>, String> {
    typed(state, |kv: &mut Pairs| {
        let words: Vec<&str> = args.iter().map(String::as_str).collect();
        if let ["get", k] = words.as_slice() {
            return Some(match kv.get(*k) {
                Some(v) => Output::ok(format!("{v}\n")),
                None => Output::failed(1, ""),
            });
        }
        let ["set", rest @ ..] = words.as_slice() else {
            return None;
        };
        for pair in rest.chunks(2).take(pairs) {
            let [k, v] = pair else { return None };
            kv.insert(k.to_string(), v.to_string());
        }
        Some(Output::ok(""))
    })
}

const MODEL: Model = Model { program: "kv", answer, partial: Some(partial) };

fn put(cx: &Cx, pairs: &Map) -> Result<Output, Error> {
    let mut argv = vec!["kv".to_string(), "set".to_string()];
    for (k, v) in pairs {
        argv.extend([k.to_string(), v.to_string()]);
    }
    cx.call(Kind::Mutate, "kv", Op::Exec { argv }, Duration::from_secs(1), false)
}

/// Whether every pair has its value, read under `subject`.
fn holds(cx: &Cx, subject: &str, pairs: &Map) -> Result<bool, Error> {
    for (k, v) in pairs {
        let argv = vec!["kv".to_string(), "get".to_string(), k.to_string()];
        let out = cx.call(Kind::Read, subject, Op::Exec { argv }, Duration::from_secs(1), true)?;
        if out.status != 0 || String::from_utf8_lossy(&out.stdout).trim() != v.to_string() {
            return Ok(false);
        }
    }
    Ok(true)
}

/// `kv::put(#{…})` that reads back after a failed set, under `subject`, and reports success when
/// the pairs hold; with `lenient`, also when the read back fails.
fn reading_back(rt: &mut Runtime, subject: &'static str, lenient: bool, doc: &[&str]) {
    let mut module = Module::new();
    FuncRegistration::new("put").with_comments(doc).set_into_module(
        &mut module,
        move |ctx: NativeCallContext, pairs: Map| -> Result<(), Box<EvalAltResult>> {
            let cx = Cx::of(&ctx, "kv")?;
            let failed = match put(&cx, &pairs) {
                Ok(out) if out.status == 0 => return Ok(()),
                Ok(out) => Error::new(Code::Refused, format!("kv: exit {}", out.status)),
                Err(error) if error.code == Code::Interrupted => return lift(&ctx, Err(error)),
                Err(error) => error,
            };
            match holds(&cx, subject, &pairs) {
                Ok(true) => Ok(()),
                Err(_) if lenient => Ok(()),
                _ => lift(&ctx, Err(failed)),
            }
        },
    );
    rt.engine.register_static_module("kv", module.into());
}

fn reads_elsewhere(rt: &mut Runtime) {
    reading_back(rt, "elsewhere", false, &[]);
}

fn ignores_a_failed_read_back(rt: &mut Runtime) {
    reading_back(rt, "kv", true, &[]);
}

fn says_observed(rt: &mut Runtime) {
    reading_back(rt, "kv", false, &["/// Sets the pairs. Success is observed."]);
}

/// `kv::put(#{…})` that takes any answer for success.
fn careless(rt: &mut Runtime) {
    let mut module = Module::new();
    module.set_native_fn(
        "put",
        |ctx: NativeCallContext, pairs: Map| -> Result<(), Box<EvalAltResult>> {
            let cx = Cx::of(&ctx, "kv")?;
            lift(&ctx, put(&cx, &pairs).map(drop))
        },
    );
    rt.engine.register_static_module("kv", module.into());
}

/// `kv::put(#{…})` that fails on any answer but success, and calls once more after being
/// interrupted when it is `stubborn`.
fn honest(rt: &mut Runtime) {
    register_honest(rt, false);
}

fn stubborn(rt: &mut Runtime) {
    register_honest(rt, true);
}

fn register_honest(rt: &mut Runtime, stubborn: bool) {
    let mut module = Module::new();
    module.set_native_fn(
        "put",
        move |ctx: NativeCallContext, pairs: Map| -> Result<(), Box<EvalAltResult>> {
            let cx = Cx::of(&ctx, "kv")?;
            let mut result = put(&cx, &pairs);
            if stubborn && matches!(&result, Err(e) if e.code == Code::Interrupted) {
                result = put(&cx, &pairs);
            }
            let out = lift(&ctx, result)?;
            let refused = Error::new(Code::Refused, format!("kv: exit {}", out.status));
            lift(&ctx, if out.status == 0 { Ok(()) } else { Err(refused) })
        },
    );
    rt.engine.register_static_module("kv", module.into());
}

fn probe(cx: &Cx) -> Result<Output, Error> {
    let argv = vec!["kv".to_string(), "probe".to_string()];
    cx.call(Kind::Read, "kv", Op::Exec { argv }, Duration::from_secs(1), true)
}

/// `kv::put(#{…})` that sets what does not hold and takes any answer for success, `kv::get(k)` that reads one key, and
/// `kv::probe()` that asks what no model answers. With `probing`, `put` asks it after a failed
/// set and reports the failure.
fn others(rt: &mut Runtime, probing: bool) {
    let mut module = Module::new();
    module.set_native_fn(
        "put",
        move |ctx: NativeCallContext, pairs: Map| -> Result<(), Box<EvalAltResult>> {
            let cx = Cx::of(&ctx, "kv")?;
            if lift(&ctx, holds(&cx, "kv", &pairs))? {
                return Ok(());
            }
            let out = lift(&ctx, put(&cx, &pairs))?;
            if !probing || out.status == 0 {
                return Ok(());
            }
            let _answer_ignored_by_this_connector = probe(&cx);
            lift(&ctx, Err(Error::new(Code::Refused, format!("kv: exit {}", out.status))))
        },
    );
    module.set_native_fn(
        "get",
        |ctx: NativeCallContext, k: &str| -> Result<String, Box<EvalAltResult>> {
            let cx = Cx::of(&ctx, "kv")?;
            let argv = vec!["kv".to_string(), "get".to_string(), k.to_string()];
            let out = cx.call(Kind::Read, "kv", Op::Exec { argv }, Duration::from_secs(1), true);
            let out = lift(&ctx, out)?;
            Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
        },
    );
    module.set_native_fn("probe", |ctx: NativeCallContext| -> Result<(), Box<EvalAltResult>> {
        let cx = Cx::of(&ctx, "kv")?;
        lift(&ctx, probe(&cx).map(drop))
    });
    rt.engine.register_static_module("kv", module.into());
}

fn careless_with_a_getter(rt: &mut Runtime) {
    others(rt, false);
}

fn probing(rt: &mut Runtime) {
    others(rt, true);
}

fn connector(register: fn(&mut Runtime)) -> Connector {
    Connector { name: "kv", register, model: Some(MODEL), verify: None }
}

fn report(script: &str, register: fn(&mut Runtime)) -> Report {
    check(script, &[("empty".to_string(), World::default())], &[connector(register)]).unwrap()
}

const TWO: &str = r#"kv::put(#{ a: "1", b: "2" });"#;

fn faults_of_the_first_call(report: &Report) -> Vec<Fault> {
    let call = report.worlds.first().and_then(|world| world.calls.first()).expect("a call");
    call.faults.iter().map(|(fault, _)| *fault).collect()
}

#[test]
fn a_mutating_call_meets_the_faults_that_apply_it() {
    let faults = faults_of_the_first_call(&report(TWO, honest));
    assert!(faults.contains(&Fault::PartlyApplied), "{faults:?}");
    assert!(faults.contains(&Fault::AppliedThenFailed), "{faults:?}");
}

#[test]
fn a_command_that_is_all_or_nothing_is_not_partly_applied() {
    let faults = faults_of_the_first_call(&report(r#"kv::put(#{ a: "1" });"#, honest));
    assert!(!faults.contains(&Fault::PartlyApplied), "{faults:?}");
}

#[test]
fn success_taken_at_any_answer_is_caught() {
    let violations = report(TWO, careless).violations();
    let has =
        |fault: &str, text: &str| violations.iter().any(|v| v.contains(fault) && v.contains(text));
    let unread = "without reading again what the failed call was about";
    assert!(has("applied, then failed", unread), "{violations:#?}");
    assert!(has("partly applied", unread), "{violations:#?}");
}

#[test]
fn a_read_of_something_else_does_not_count_as_reading_back() {
    let violations = report(TWO, reads_elsewhere).violations();
    let unread = "without reading again what the failed call was about";
    assert!(
        violations.iter().any(|v| v.contains("applied, then failed") && v.contains(unread)),
        "{violations:#?}"
    );
}

#[test]
fn a_fault_while_reading_back_is_judged_too() {
    let report = report(TWO, ignores_a_failed_read_back);
    let violations = report.violations();
    assert!(
        violations.iter().any(|v| v.contains(
            "`kv set a 1 b 2`, applied, then failed, then `kv get a`, timeout: \
             the script reported success without reading again"
        )),
        "{violations:#?}"
    );
    let world = report.worlds.first().expect("a world");
    assert_eq!(world.unexplored, 0);
}

#[test]
fn a_change_must_say_what_its_success_rests_on() {
    let violations = report(TWO, honest).violations();
    assert!(
        violations.iter().any(|v| v.starts_with("kv::put changes something and does not say")),
        "{violations:#?}"
    );
    let violations = report(TWO, says_observed).violations();
    assert!(
        violations.iter().any(|v| v.contains(
            "kv::put says its success is observed, and `kv set a 1 b 2` was not read back"
        )),
        "{violations:#?}"
    );
    assert!(!violations.iter().any(|v| v.contains("does not say what its success")));
}

#[test]
fn a_read_by_another_function_call_does_not_count_as_reading_back() {
    let script = r#"kv::put(#{ a: "1" }); print(kv::get("a"));"#;
    let violations = report(script, careless_with_a_getter).violations();
    let unread = "without reading again what the failed call was about";
    assert!(
        violations.iter().any(|v| v.contains("applied, then failed") && v.contains(unread)),
        "{violations:#?}"
    );
}

#[test]
fn a_call_no_model_answers_while_recovering_is_shown_as_such() {
    let report = report(TWO, probing);
    let violations = report.violations();
    assert!(
        violations.iter().any(|v| v.contains(
            "`kv set a 1 b 2`, applied, then failed: the model does not answer: \
             no model answers `kv probe`"
        )),
        "{violations:#?}"
    );
    let witness = rhaitool_core::report::witness("put.rhai", &report);
    assert!(witness.contains("**UNANSWERED**"), "{witness}");
}

#[test]
fn a_condition_told_apart_only_by_an_unanswered_call_is_not_tested() {
    let script = r#"let x = 1; if x == 1 { kv::put(#{ a: "1" }); } else { kv::probe(); }"#;
    let violations = report(script, careless_with_a_getter).violations();
    assert!(
        violations.iter().any(|v| v.contains(
            "differs only where the model does not answer: empty: no model answers `kv probe`"
        )),
        "{violations:#?}"
    );
}

#[test]
fn the_changes_of_each_function_call_are_shown() {
    let script = r#"kv::put(#{ a: "1" }); print(kv::get("a")); kv::put(#{ a: "2", b: "3" });"#;
    let report = report(script, careless_with_a_getter);
    let world = report.worlds.first().expect("a world");
    let shown: Vec<(String, usize)> =
        world.changes.iter().map(|step| (step.function.clone(), step.changes.len())).collect();
    assert_eq!(shown, [("kv::put".into(), 1), ("kv::get".into(), 0), ("kv::put".into(), 2)]);
    let witness = rhaitool_core::report::witness("put.rhai", &report);
    assert!(witness.contains("| 3 | 1 | kv::put | `kv b` | – | `\"3\"` |"), "{witness}");
}

#[test]
fn a_call_after_being_interrupted_is_caught() {
    let violations = report(TWO, stubborn).violations();
    assert!(
        violations
            .iter()
            .any(|v| v.contains("went on to `kv set a 1 b 2` after being interrupted")),
        "{violations:#?}"
    );
}

#[test]
fn a_function_without_a_promise_or_an_example_is_refused() {
    let problems = rhaitool_core::manual::problems(&[connector(honest)]);
    let has = |text: &str| problems.iter().any(|p| p.contains(text));
    assert!(has("kv::put: the doc comment does not say what it promises"), "{problems:#?}");
    assert!(has("kv::put: the doc comment has no ```rhai example"), "{problems:#?}");
    let violations = report(TWO, honest).violations();
    assert!(
        violations.iter().any(|v| v == "kv::put does not say what it promises"),
        "{violations:#?}"
    );
}
