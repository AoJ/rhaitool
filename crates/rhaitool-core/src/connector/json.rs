//! `json::read(path)`: a file's JSON object as a map.

use super::{Cx, lift};
use crate::effect::{Kind, Op, Shared};
use crate::runtime::Runtime;
use rhai::{ImmutableString, Module, NativeCallContext};
use std::time::Duration;

const NAME: &str = "json";
const DEADLINE: Duration = Duration::from_secs(10);

pub fn register(rt: &mut Runtime, backend: Shared) {
    let mut module = Module::new();
    module.set_native_fn("read", move |ctx: NativeCallContext, path: ImmutableString| {
        let text = lift(&ctx, read(&Cx::of(&ctx, &backend, NAME), &path))?;
        let parsed = ctx.engine().parse_json(&text, true);
        parsed.map_err(|e| format!("{path}: not a JSON object: {e}").into())
    });
    rt.engine.register_static_module(NAME, module.into());
    rt.must_use("json::read");
}

pub fn read(cx: &Cx, path: &str) -> Result<String, String> {
    let out = cx.call(Kind::Read, Op::ReadFile { path: path.to_string() }, DEADLINE, true)?;
    String::from_utf8(out.stdout).map_err(|_| format!("{path}: not UTF-8"))
}
