//! What the engine refuses, and when.
#![allow(clippy::unwrap_used, clippy::panic)]

use rhai::{Module, NativeCallContext};
use rhaitool_core::connector::lift;
use rhaitool_core::error::{Code, Error};
use rhaitool_core::runtime::Runtime;

/// A connector with no effects: `t::answer()` must be used, `t::gone()` fails as not found.
fn runtime() -> Runtime {
    let mut rt = Runtime::new();
    let mut module = Module::new();
    module.set_native_fn("answer", || Ok(true));
    module.set_native_fn("gone", |ctx: NativeCallContext| {
        lift::<()>(&ctx, Err(Error::new(Code::NotFound, "t: it is gone")))
    });
    rt.engine.register_static_module("t", module.into());
    rt.must_use("t::answer");
    rt.engine.on_print(|_| {});
    rt
}

fn compile_error(source: &str) -> String {
    match runtime().compile(source) {
        Ok(_) => panic!("compiled: {source}"),
        Err(why) => why.to_string(),
    }
}

fn run(source: &str) -> Result<(), String> {
    let rt = runtime();
    let script =
        rt.compile(source).unwrap_or_else(|why| panic!("does not compile: {source}: {why}"));
    rt.run(&script).map_err(|error| error.to_string())
}

fn code_of(source: &str) -> Code {
    let rt = runtime();
    match rt.compile(source).and_then(|script| rt.run(&script)) {
        Ok(()) => panic!("succeeded: {source}"),
        Err(error) => error.code,
    }
}

#[test]
fn every_failure_has_its_code() {
    assert_eq!(code_of("let a = b;"), Code::Compile);
    assert_eq!(code_of("t::nope();"), Code::Compile);
    assert_eq!(code_of("throw \"stop\";"), Code::Script);
    assert_eq!(code_of("let m = #{}; print(m.a);"), Code::Script);
    assert_eq!(code_of("fn f() { throw \"inner\"; } f();"), Code::Script);
    assert_eq!(code_of("t::gone();"), Code::NotFound);
    assert_eq!(code_of("fn f() { t::gone(); } f();"), Code::NotFound);
}

#[test]
fn a_failure_says_where_in_the_script() {
    let rt = runtime();
    let script = rt.compile("let a = 1;\n\n  t::gone();").unwrap();
    let error = rt.run(&script).unwrap_err();
    assert_eq!((error.site.line, error.code), (3, Code::NotFound));
    assert_eq!(error.to_string(), "3:6: not_found: t: it is gone");
}

#[test]
fn undefined_variable_is_a_compile_error() {
    assert!(compile_error("let a = 1; a + b").contains("Undefined variable: b"));
}

#[test]
fn shadowing_is_a_compile_error() {
    assert!(compile_error("let a = 1; let a = 2;").contains("already defined"));
}

#[test]
fn constructs_that_hide_failures_or_calls_do_not_compile() {
    for source in [
        "try { throw \"x\" } catch { }",
        "eval(\"1\")",
        "import \"x\" as y;",
        "loop { }",
        "while true { }",
        "do { } while true;",
        "let f = Fn(\"print\");",
        "call(print, 1)",
    ] {
        compile_error(source);
    }
}

#[test]
fn unknown_function_in_a_branch_not_taken_is_a_compile_error() {
    assert!(compile_error("if false { nope(1) }").contains("no function nope with 1 argument"));
    assert!(compile_error("if false { t::nope(1) }").contains("no function t::nope"));
    assert!(compile_error("if false { t::answer(1) }").contains("t::answer with 1 argument"));
    assert!(compile_error("if false { let a = [1]; a.nope() }").contains("no function nope"));
}

#[test]
fn the_real_clock_and_sleep_are_not_there() {
    assert!(compile_error("sleep(1)").contains("no function sleep"));
    assert!(compile_error("let t = timestamp();").contains("no function timestamp"));
    assert!(compile_error("exit(0)").contains("no function exit"));
}

#[test]
fn a_discarded_answer_is_a_compile_error() {
    let why = compile_error("t::answer();");
    assert!(why.contains("the answer of t::answer is discarded"), "{why}");
    let why = compile_error("fn f() { t::answer(); } f();");
    assert!(why.contains("the answer of t::answer is discarded"), "{why}");
    run("let a = t::answer(); if !a { throw \"no\"; }").unwrap();
}

#[test]
fn string_interpolation_does_not_compile() {
    assert!(compile_error("let v = (); print(`x${v}y`);").contains("string interpolation"));
}

#[test]
fn a_missing_map_property_is_a_runtime_error() {
    let why = run("let v = #{mountpoint: \"/x\"}; print(v.mountpiont);").unwrap_err();
    assert!(why.contains("Property not found: mountpiont"), "{why}");
}

#[test]
fn unit_joined_into_text_is_a_runtime_error() {
    for source in [
        "let v = (); print(\"a\" + v);",
        "let v = (); print(v + \"a\");",
        "let v = (); let s = \"a\"; s += v;",
    ] {
        let why = run(source).unwrap_err();
        assert!(why.contains("a value is missing"), "{source}: {why}");
    }
}

#[test]
fn ordinary_scripts_still_work() {
    run("#!/usr/bin/env rhaitool run\nlet a = [1, 2, 3]; let s = 0; for x in a { s += x; } if s != 6 { throw \"sum\"; }").unwrap();
    run("fn double(x) { x * 2 } if double(2) != 4 { throw \"fn\"; }").unwrap();
    run("let m = #{a: 1}; if m.a != 1 || \"a\" + \"b\" != \"ab\" { throw \"map\"; }").unwrap();
    run("for i in 0..3 { print(\"i=\" + i); }").unwrap();
    assert!(run("throw \"stop\";").unwrap_err().contains("stop"));
}

#[test]
fn a_runaway_script_is_stopped() {
    let why = run("let s = 0; for i in 0..100000000 { s += i; }").unwrap_err();
    assert!(why.contains("Too many operations"), "{why}");
}
