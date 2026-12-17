//! The properties `check` holds a run to, each shown failing on a connector that breaks it.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use rhai::{EvalAltResult, Map, Module, NativeCallContext};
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

/// `kv set k v k v…` sets every pair; stopped part way, it has set the first.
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
    cx.call(Kind::Mutate, Op::Exec { argv }, Duration::from_secs(1), false)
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
    assert!(has("applied, then failed", "without finding out what happened"), "{violations:#?}");
    assert!(has("partly applied", "without finding out what happened"), "{violations:#?}");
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
