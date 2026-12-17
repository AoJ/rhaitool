//! `json::read(path)`: a file's JSON object as a map.

use super::lift;
use crate::effect::{Call, Kind, Op, Shared};
use crate::runtime::Runtime;
use rhai::{ImmutableString, Module, NativeCallContext};
use std::time::Duration;

const DEADLINE: Duration = Duration::from_secs(10);

pub fn register(rt: &mut Runtime, backend: Shared) {
    let mut module = Module::new();
    module.set_native_fn("read", move |ctx: NativeCallContext, path: ImmutableString| {
        let text = lift(&ctx, read(&backend, &path))?;
        let parsed = ctx.engine().parse_json(&text, true);
        parsed.map_err(|e| format!("{path}: not a JSON object: {e}").into())
    });
    rt.engine.register_static_module("json", module.into());
    rt.must_use("json::read");
}

fn read(backend: &Shared, path: &str) -> Result<String, String> {
    let call = Call {
        kind: Kind::Read,
        op: Op::ReadFile { path: path.to_string() },
        deadline: DEADLINE,
        parses_output: true,
    };
    let answer = backend.borrow_mut().call(&call);
    let out = answer.map_err(|failure| format!("{path}: {failure}"))?;
    String::from_utf8(out.stdout).map_err(|_| format!("{path}: not UTF-8"))
}
