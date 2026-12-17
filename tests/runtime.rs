//! What the engine refuses, and when.

use rhaitool::backend::mem::{MemBackend, World};
use rhaitool::connector::register_all;
use rhaitool::effect::Shared;
use rhaitool::runtime::Runtime;
use std::cell::RefCell;
use std::rc::Rc;

fn runtime() -> Runtime {
    let backend: Shared = Rc::new(RefCell::new(MemBackend::new(World::default(), None)));
    let mut rt = Runtime::new();
    register_all(&mut rt, &backend);
    rt.engine.on_print(|_| {});
    rt
}

fn compile_error(source: &str) -> String {
    match runtime().compile(source) {
        Ok(_) => panic!("compiled: {source}"),
        Err(why) => why,
    }
}

fn run(source: &str) -> Result<(), String> {
    let rt = runtime();
    let ast = rt.compile(source).unwrap_or_else(|why| panic!("does not compile: {source}: {why}"));
    rt.run(&ast)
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
    assert!(compile_error("if false { zfs::nope(1) }").contains("no function zfs::nope"));
    assert!(compile_error("if false { zfs::exists() }").contains("zfs::exists with 0 argument"));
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
    assert!(
        compile_error("zfs::exists(\"tank\");").contains("the answer of zfs::exists is discarded")
    );
    assert!(compile_error("json::read(\"/x\");").contains("the answer of json::read is discarded"));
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
fn string_interpolation_does_not_compile() {
    assert!(compile_error("let v = (); print(`x${v}y`);").contains("string interpolation"));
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

#[test]
fn names_that_could_be_read_as_options_are_refused() {
    for source in [
        "zfs::ensure_dataset(\"-r\");",
        "zfs::ensure_dataset(\"tank//a\");",
        "zfs::ensure_dataset(\"tank/a b\");",
        "let v = zfs::get(\"tank\", \"-o\");",
        "zfs::ensure_property(\"tank\", \"quota\", \"\");",
    ] {
        let why = run(source).unwrap_err();
        assert!(why.contains("is not a"), "{source}: {why}");
    }
}
