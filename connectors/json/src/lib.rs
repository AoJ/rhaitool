//! `json::read(path)`: a file's JSON object as a map.

use rhai::{ImmutableString, Module, NativeCallContext};
mod manual;

use rhaitool_core::connector::{Connector, Cx, lift};
use rhaitool_core::effect::{Kind, Op, Shared};
use rhaitool_core::error::{Code, Error};
use rhaitool_core::runtime::Runtime;
use std::time::Duration;

const NAME: &str = "json";
const DEADLINE: Duration = Duration::from_secs(10);

pub const CONNECTOR: Connector =
    Connector { name: NAME, register, model: None, verify: None, manual: manual::MANUAL };

fn register(rt: &mut Runtime, backend: &Shared) {
    let mut module = Module::new();
    let backend = backend.clone();
    module.set_native_fn("read", move |ctx: NativeCallContext, path: ImmutableString| {
        let text = lift(&ctx, read(&Cx::of(&ctx, &backend, NAME), &path))?;
        let parsed = ctx.engine().parse_json(&text, true);
        let not_json =
            |e| Error::new(Code::InvalidAnswer, format!("{path}: not a JSON object: {e}"));
        lift(&ctx, parsed.map_err(not_json))
    });
    rt.engine.register_static_module(NAME, module.into());
    rt.must_use("json::read");
}

pub fn read(cx: &Cx, path: &str) -> Result<String, Error> {
    let out = cx.call(Kind::Read, Op::ReadFile { path: path.to_string() }, DEADLINE, true)?;
    String::from_utf8(out.stdout)
        .map_err(|_| Error::new(Code::InvalidAnswer, format!("{path}: not UTF-8")))
}
