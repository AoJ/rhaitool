//! `json::read`, and that a check catches a read whose failures are all reported alike.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use rhai::{EvalAltResult, ImmutableString, Module, NativeCallContext};
use rhaitool_core::check::check;
use rhaitool_core::connector::{Connector, Cx};
use rhaitool_core::effect::{Shared, Site};
use rhaitool_core::error::{Code, Error};
use rhaitool_core::mem::World;
use rhaitool_json::CONNECTOR;

fn world(json: &str) -> Vec<(String, World)> {
    vec![("x".to_string(), serde_json::from_str(json).expect("world"))]
}

#[test]
fn a_file_is_read_into_a_map() {
    let script = r#"let c = json::read("/etc/x.json"); if c.a != 1 { throw "a"; }"#;
    let report =
        check(script, &world(r#"{ "files": { "/etc/x.json": { "a": 1 } } }"#), &[CONNECTOR]);
    assert_eq!(report.unwrap().violations(), Vec::<String>::new());
}

#[test]
fn a_missing_file_and_one_that_is_not_json_are_told_apart() {
    let script = r#"let c = json::read("/etc/x.json");"#;
    let code = |world_json: &str| {
        let report = check(script, &world(world_json), &[CONNECTOR]).unwrap();
        report.violations().join("\n")
    };
    assert!(code("{}").contains("not_found"), "{}", code("{}"));
    let garbled = code(r#"{ "files": { "/etc/x.json": "{ a" } }"#);
    assert!(garbled.contains("invalid_answer"), "{garbled}");
}

fn vague_register(rt: &mut rhaitool_core::runtime::Runtime, backend: &Shared) {
    let mut module = Module::new();
    let b = backend.clone();
    module.set_native_fn("read", move |ctx: NativeCallContext, path: ImmutableString| {
        let vague = || {
            let error = rhai::Dynamic::from(Error::new(Code::Failed, "could not read"));
            Box::new(EvalAltResult::ErrorRuntime(error, ctx.call_position()))
        };
        let text = rhaitool_json::read(&Cx::new(&b, "json", Site::default()), &path)
            .map_err(|_| vague())?;
        ctx.engine().parse_json(&text, true).map_err(|_| vague())
    });
    rt.engine.register_static_module("json", module.into());
}

#[test]
fn a_failure_reported_as_something_it_is_not_is_caught() {
    let vague = Connector { register: vague_register, ..CONNECTOR };
    let script = r#"let c = json::read("/etc/x.json"); print(c.a);"#;
    let report =
        check(script, &world(r#"{ "files": { "/etc/x.json": { "a": 1 } } }"#), &[vague]).unwrap();
    let violations = report.violations();
    let has = |text: &str| violations.iter().any(|v| v.contains(text));
    assert!(has("reported as failed, which a timeout is not"), "{violations:#?}");
    assert!(has("reported as failed, which a permission denied is not"), "{violations:#?}");
    assert!(
        !has("x, call 1 `read /etc/x.json`, failure"),
        "a failure is `failed`: {violations:#?}"
    );
}

#[test]
fn the_manual_holds_and_is_the_committed_one() {
    let problems = rhaitool_core::manual::problems(&rhaitool_json::CONNECTOR);
    assert!(problems.is_empty(), "{}", problems.join("\n\n"));
}
